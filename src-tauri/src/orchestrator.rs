use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Notify;

pub struct TaskControl {
    pub task_id: String,
    pub project_id: String,
    pub paused: Arc<AtomicBool>,
    pub stopped: Arc<AtomicBool>,
    pub notify: Arc<Notify>,
}

static ACTIVE_TASKS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Arc<TaskControl>>>> = std::sync::OnceLock::new();
static IDLE_PREEMPTED: AtomicBool = AtomicBool::new(false);
static LAST_AI_ACTIVITY_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn current_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn notify_active_ai_started() {
    IDLE_PREEMPTED.store(true, Ordering::SeqCst);
    LAST_AI_ACTIVITY_SECS.store(current_epoch_secs(), Ordering::SeqCst);
}

pub fn clear_idle_preemption() {
    IDLE_PREEMPTED.store(false, Ordering::SeqCst);
}

pub fn is_idle_worker_preempted() -> bool {
    IDLE_PREEMPTED.load(Ordering::SeqCst) || has_any_active_task()
}

pub fn seconds_since_last_ai_activity() -> u64 {
    let last = LAST_AI_ACTIVITY_SECS.load(Ordering::SeqCst);
    if last == 0 {
        return 3600;
    }
    current_epoch_secs().saturating_sub(last)
}

pub fn has_any_active_task() -> bool {
    !get_active_tasks().lock().unwrap().is_empty()
}

fn get_active_tasks() -> &'static std::sync::Mutex<std::collections::HashMap<String, Arc<TaskControl>>> {
    ACTIVE_TASKS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn register_task_control(task_id: &str, project_id: &str) -> Arc<TaskControl> {
    notify_active_ai_started();
    let control = Arc::new(TaskControl {
        task_id: task_id.to_string(),
        project_id: project_id.to_string(),
        paused: Arc::new(AtomicBool::new(false)),
        stopped: Arc::new(AtomicBool::new(false)),
        notify: Arc::new(Notify::new()),
    });
    let mut map = get_active_tasks().lock().unwrap();
    map.insert(task_id.to_string(), Arc::clone(&control));
    map.insert(format!("proj:{}", project_id), Arc::clone(&control));
    control
}

pub fn unregister_task_control(task_id: &str, project_id: &str) {
    let mut map = get_active_tasks().lock().unwrap();
    map.remove(task_id);
    map.remove(&format!("proj:{}", project_id));
}

pub fn find_task_control(id: &str) -> Option<Arc<TaskControl>> {
    let map = get_active_tasks().lock().unwrap();
    if let Some(c) = map.get(id) {
        return Some(Arc::clone(c));
    }
    if let Some(c) = map.get(&format!("proj:{}", id)) {
        return Some(Arc::clone(c));
    }
    None
}

pub fn get_checkpoint_path(proj_dir: &std::path::Path) -> std::path::PathBuf {
    proj_dir.join(".axon").join("generation_state.json")
}

pub fn load_generation_checkpoint(proj_dir: &std::path::Path) -> Option<Value> {
    let path = get_checkpoint_path(proj_dir);
    let bak_path = proj_dir.join(".axon").join("generation_state.json.bak");

    for cand in [&path, &bak_path] {
        if cand.exists() {
            if let Ok(bytes) = fs::read(cand) {
                // Reject zero-byte or null-byte NTFS power-outage corrupt files
                if !bytes.is_empty() && bytes.iter().any(|&b| b != 0) {
                    if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                        return Some(val);
                    }
                }
            }
        }
    }
    None
}

pub fn save_generation_checkpoint(proj_dir: &std::path::Path, checkpoint: &Value) {
    let path = get_checkpoint_path(proj_dir);
    let parent = match path.parent() {
        Some(p) => p,
        None => proj_dir,
    };
    let _ = fs::create_dir_all(parent);

    let Ok(content) = serde_json::to_string_pretty(checkpoint) else { return };
    let tmp_path = parent.join("generation_state.json.tmp");
    let bak_path = parent.join("generation_state.json.bak");

    // Write atomically: write to tmp file, sync to disk, backup current state, then rename
    if let Ok(mut f) = fs::File::create(&tmp_path) {
        use std::io::Write;
        if f.write_all(content.as_bytes()).is_ok() && f.sync_all().is_ok() {
            drop(f);
            if path.exists() {
                if let Ok(m) = fs::metadata(&path) {
                    if m.len() > 0 {
                        let _ = fs::copy(&path, &bak_path);
                    }
                }
            }
            let _ = fs::rename(&tmp_path, &path);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GenerationPhase {
    Config = 1,
    DatabaseOrMain = 2,
    ApiOrState = 3,
    LogicOrHooks = 4,
    ShellOrWidgets = 5,
    PagesOrUi = 6,
}

pub fn get_generation_phase(file_path: &str, project_type: &str) -> GenerationPhase {
    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let is_root_json = !path_lower.contains('/') && path_lower.ends_with(".json");
    let is_config_location = path_lower.starts_with("config/")
        || path_lower.contains("/config/")
        || path_lower.contains(".config.");

    let is_app_route = crate::sanitizer::is_app_router_route_file(file_path);
    let is_api_path = path_lower.starts_with("api/") || path_lower.contains("/api/");

    match project_type {
        "expo" | "react_native" | "react-native" => {
            let is_layout_or_html = path_lower.ends_with("/_layout.tsx")
                || path_lower.ends_with("/_layout.jsx")
                || path_lower == "_layout.tsx"
                || path_lower == "+html.tsx"
                || path_lower.ends_with("/+html.tsx");
            if path_lower == "package.json"
                || path_lower == "app.json"
                || path_lower == "babel.config.js"
                || path_lower == "metro.config.js"
                || path_lower == "tsconfig.json"
                || path_lower == "src/theme.ts"
                || path_lower == "theme.ts"
                || is_config_location
                || is_root_json
            {
                GenerationPhase::Config
            } else if path_lower.contains("types/") || path_lower.starts_with("types/") || path_lower.contains("models/") || path_lower.starts_with("models/") {
                GenerationPhase::DatabaseOrMain
            } else if path_lower.contains("store/")
                || path_lower.starts_with("store/")
                || path_lower.contains("hooks/")
                || path_lower.starts_with("hooks/")
                || path_lower.contains("utils/")
                || path_lower.starts_with("utils/")
                || path_lower.contains("lib/")
            {
                GenerationPhase::ApiOrState
            } else if path_lower.contains("components/") || path_lower.starts_with("components/") {
                GenerationPhase::LogicOrHooks
            } else if is_layout_or_html {
                GenerationPhase::ShellOrWidgets
            } else {
                GenerationPhase::PagesOrUi
            }
        }
        "nextjs" | "mern" | "electron" | "tauri" | "rust" | "rust-desktop" | "rust_desktop" | "tauri-v2" | "tauri2" => {
            if path_lower == "package.json"
                || path_lower == "tsconfig.json"
                || path_lower == "components.json"
                || path_lower == "tailwind.config.js"
                || path_lower == "postcss.config.js"
                || path_lower == "next.config.js"
                || path_lower.ends_with("cargo.toml")
                || path_lower.ends_with("tauri.conf.json")
                || path_lower.ends_with("build.rs")
                || is_config_location
                || is_root_json
            {
                GenerationPhase::Config
            } else if path_lower.contains("schema.prisma")
                || path_lower.contains("prisma")
                || path_lower.contains("database")
                || path_lower.contains("main.js")
                || path_lower.contains("main.ts")
                || path_lower.contains("main/index.")
                || path_lower.contains("preload.js")
                || path_lower.contains("preload.ts")
                || path_lower.ends_with(".rs")
                || path_lower.contains("commands")
                || (!is_app_route && !is_api_path && (path_lower.contains("models/") || path_lower.contains("types/")))
            {
                GenerationPhase::DatabaseOrMain
            } else if !is_app_route
                && !is_api_path
                && (path_lower.contains("hooks/")
                    || path_lower.contains("services/")
                    || path_lower.contains("utils/")
                    || path_lower.contains("lib/"))
            {
                GenerationPhase::LogicOrHooks
            } else if is_api_path || path_lower.contains("api/") || (!is_app_route && (path_lower.contains("auth") || path_lower.contains("router"))) {
                GenerationPhase::ApiOrState
            } else if path_lower.contains("layout.tsx")
                || path_lower.contains("layout.jsx")
                || path_lower.contains("layout.js")
                || path_lower.contains("_layout.tsx")
                || path_lower.contains("globals.css")
                || path_lower.contains("styles/")
                || path_lower.contains("navigation")
            {
                GenerationPhase::ShellOrWidgets
            } else {
                GenerationPhase::PagesOrUi
            }
        }
        "flutter" => {
            if path_lower.contains("pubspec.yaml") || is_config_location {
                GenerationPhase::Config
            } else if path_lower.contains("models/") || path_lower.contains("sqlite") || path_lower.contains("db") || 
                      path_lower.contains("api") || path_lower.contains("bloc") || path_lower.contains("provider") {
                GenerationPhase::DatabaseOrMain
            } else {
                GenerationPhase::PagesOrUi
            }
        }
        _ => {
            if path_lower.contains("package.json") || path_lower.contains("cargo.toml") || path_lower.ends_with(".json") {
                GenerationPhase::Config
            } else if path_lower.contains("server") || path_lower.contains("db") || path_lower.contains("api") || path_lower.contains("lib") {
                GenerationPhase::DatabaseOrMain
            } else {
                GenerationPhase::PagesOrUi
            }
        }
    }
}

pub fn get_context_files_for(file_path: &str, proj_dir: &std::path::Path) -> String {
    get_context_files_for_with_desc(file_path, "", proj_dir)
}

/// Slices `prisma/schema.prisma` down to ONLY the models (plus 1-hop relation neighbors and
/// referenced enums) relevant to a specific API route path & description, keeping 7B prompts in Safe zone.
pub fn slice_prisma_schema_for_route(schema_src: &str, file_path: &str, file_desc: &str) -> String {
    let mut models: Vec<(String, String)> = Vec::new();
    let mut enums: Vec<(String, String)> = Vec::new();

    let lines: Vec<&str> = schema_src.lines().collect();
    let mut idx = 0usize;
    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        let kind_and_name = if let Some(rest) = trimmed.strip_prefix("model ") {
            rest.split_whitespace().next().map(|n| ("model", n.trim_end_matches('{').to_string()))
        } else if let Some(rest) = trimmed.strip_prefix("enum ") {
            rest.split_whitespace().next().map(|n| ("enum", n.trim_end_matches('{').to_string()))
        } else {
            None
        };
        if let Some((kind, name)) = kind_and_name {
            let mut block = String::new();
            let mut depth: i32 = 0;
            let mut started = false;
            while idx < lines.len() {
                let l = lines[idx];
                block.push_str(l);
                block.push('\n');
                for ch in l.chars() {
                    if ch == '{' {
                        depth += 1;
                        started = true;
                    } else if ch == '}' {
                        depth -= 1;
                    }
                }
                idx += 1;
                if started && depth <= 0 {
                    break;
                }
            }
            if kind == "model" {
                models.push((name, block));
            } else {
                enums.push((name, block));
            }
            continue;
        }
        idx += 1;
    }

    if models.len() <= 2 {
        return schema_src.to_string();
    }

    let haystack = format!("{} {}", file_path.replace('\\', "/"), file_desc).to_lowercase();
    let mut selected_models: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for (name, _) in &models {
        let low = name.to_lowercase();
        let stem = if low.ends_with("ies") && low.len() > 4 {
            format!("{}y", &low[..low.len() - 3])
        } else if low.ends_with('y') && low.len() > 3 {
            format!("{}ies", &low[..low.len() - 1])
        } else {
            format!("{}s", low)
        };
        if haystack.contains(&low) || haystack.contains(&stem) {
            selected_models.insert(name.clone());
        }
    }

    if selected_models.is_empty() {
        return schema_src.to_string();
    }

    // Add 1-hop related models referenced inside selected models (so FK creates/includes stay exact)
    let mut expanded = selected_models.clone();
    let all_model_names: Vec<String> = models.iter().map(|(n, _)| n.clone()).collect();
    for (name, body) in &models {
        if !selected_models.contains(name) {
            continue;
        }
        for cand in &all_model_names {
            if cand != name && body.contains(cand.as_str()) {
                expanded.insert(cand.clone());
            }
        }
    }

    let mut out = String::new();
    let combined_selected_bodies: String = models
        .iter()
        .filter(|(n, _)| expanded.contains(n))
        .map(|(_, b)| b.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    for (ename, eblock) in &enums {
        if combined_selected_bodies.contains(ename.as_str()) || haystack.contains(&ename.to_lowercase()) {
            out.push_str(eblock);
            out.push('\n');
        }
    }
    for (mname, mblock) in &models {
        if expanded.contains(mname) {
            out.push_str(mblock);
            out.push('\n');
        }
    }
    if out.trim().is_empty() {
        schema_src.to_string()
    } else {
        out
    }
}

pub fn get_context_files_for_with_desc(file_path: &str, file_desc: &str, proj_dir: &std::path::Path) -> String {
    let mut context = String::new();
    let path_lower = file_path.to_lowercase().replace('\\', "/");

    if crate::templates_expo::is_expo_project_dir(proj_dir) {
        let is_theme_self = path_lower == "src/theme.ts" || path_lower == "theme.ts";
        let is_types_self = path_lower == "src/types/index.ts" || path_lower == "types/index.ts";
        let is_code = path_lower.ends_with(".ts")
            || path_lower.ends_with(".tsx")
            || path_lower.ends_with(".js")
            || path_lower.ends_with(".jsx");
        if is_code && !is_theme_self {
            for rel_theme in ["src/theme.ts", "theme.ts"] {
                let tp = proj_dir.join(rel_theme);
                if tp.is_file() {
                    if let Ok(tc) = std::fs::read_to_string(&tp) {
                        context.push_str(&format!(
                            "\nReference: Theme tokens ({}) — use ONLY these exact keys:\n```typescript\n{}\n```\n",
                            rel_theme, tc
                        ));
                        break;
                    }
                }
            }
        }
        if is_code && !is_types_self {
            for rel_types in ["src/types/index.ts", "types/index.ts"] {
                let tp = proj_dir.join(rel_types);
                if tp.is_file() {
                    if let Ok(tc) = std::fs::read_to_string(&tp) {
                        let snippet: String = tc.chars().take(2500).collect();
                        context.push_str(&format!(
                            "\nReference: Shared TypeScript types ({}):\n```typescript\n{}\n```\n",
                            rel_types, snippet
                        ));
                        break;
                    }
                }
            }
        }
        let is_screen_or_component = path_lower.starts_with("app/") || path_lower.contains("/components/");
        if is_screen_or_component {
            let mut store_count = 0usize;
            for dir_rel in ["src/store", "store", "src/hooks", "hooks"] {
                let dir_abs = proj_dir.join(dir_rel);
                if let Ok(entries) = std::fs::read_dir(&dir_abs) {
                    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                    paths.sort();
                    for p in paths {
                        let p_norm = p.strip_prefix(proj_dir).ok().map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                        if p_norm.eq_ignore_ascii_case(&path_lower) || p_norm.ends_with("/index.ts") {
                            continue;
                        }
                        if let Ok(c) = std::fs::read_to_string(&p) {
                            let snippet: String = c.chars().take(2500).collect();
                            context.push_str(&format!(
                                "\nReference: State / Hook ({}) — match exact export names, parameters & return fields:\n```typescript\n{}\n```\n",
                                p_norm, snippet
                            ));
                            store_count += 1;
                            if store_count >= 3 {
                                break;
                            }
                        }
                    }
                }
                if store_count >= 3 {
                    break;
                }
            }
        }
        if path_lower.starts_with("app/") && !path_lower.ends_with("+html.tsx") {
            let mut comp_count = 0usize;
            for dir_rel in ["src/components", "components"] {
                let dir_abs = proj_dir.join(dir_rel);
                if let Ok(entries) = std::fs::read_dir(&dir_abs) {
                    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                    paths.sort();
                    for p in paths {
                        let p_norm = p.strip_prefix(proj_dir).ok().map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                        if let Ok(c) = std::fs::read_to_string(&p) {
                            let header: String = c.lines().take(35).collect::<Vec<_>>().join("\n");
                            context.push_str(&format!(
                                "\nReference: Component signature ({}) — match exact props:\n```typescript\n{}\n```\n",
                                p_norm, header
                            ));
                            comp_count += 1;
                            if comp_count >= 4 {
                                break;
                            }
                        }
                    }
                }
                if comp_count >= 4 {
                    break;
                }
            }
        }
        return context;
    }

    let desc_low = file_desc.to_lowercase();
    let is_app_route = crate::sanitizer::is_app_router_route_file(file_path);
    let is_tsx_or_jsx = path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx");

    let is_non_ui_ts_js = (path_lower.ends_with(".ts") || path_lower.ends_with(".js"))
        && !path_lower.ends_with(".d.ts")
        && !path_lower.contains("/hooks/")
        && !path_lower.starts_with("hooks/")
        && !path_lower.contains("/components/")
        && !path_lower.starts_with("components/")
        && !path_lower.contains("/types/")
        && !path_lower.starts_with("types/")
        && !path_lower.contains("/styles/");

    let desc_mentions_db = desc_low.contains("prisma")
        || desc_low.contains("database")
        || desc_low.contains("postgres")
        || desc_low.contains("sqlite")
        || desc_low.contains("crud")
        || desc_low.contains("upsert")
        || desc_low.contains("repository")
        || desc_low.contains("db query")
        || desc_low.contains("database query");

    let is_backend_helper_name = path_lower.ends_with("/api.ts")
        || path_lower.ends_with("/api.js")
        || path_lower.ends_with("/db.ts")
        || path_lower.ends_with("/db.js")
        || path_lower.ends_with("/queries.ts")
        || path_lower.ends_with("/queries.js")
        || path_lower.contains("/engine/")
        || path_lower.starts_with("engine/")
        || path_lower.contains("/services/")
        || path_lower.starts_with("services/");

    let is_backend_or_db = path_lower.contains("/api/")
        || path_lower.ends_with("route.ts")
        || path_lower.ends_with("route.js")
        || path_lower.contains("prisma")
        || path_lower.contains("server.")
        || (!is_app_route && (path_lower.contains("/models/") || path_lower.starts_with("models/")))
        || path_lower.contains("seed.")
        || (is_non_ui_ts_js && (desc_mentions_db || is_backend_helper_name));

    let is_auth_file = path_lower.contains("/login")
        || path_lower.contains("/register")
        || path_lower.contains("/signup")
        || path_lower.contains("useauth")
        || path_lower.contains("/api/auth")
        || (!is_app_route && path_lower.contains("auth"));

    // 1. Database Schema & Prisma Singleton: strictly isolated to backend/API/database files.
    // Never leak raw Prisma schemas into UI components or client pages!
    if is_backend_or_db {
        let prisma_path = proj_dir.join("prisma/schema.prisma");
        let prisma_path_alt = proj_dir.join("schema.prisma");
        let actual_prisma = if prisma_path.exists() {
            Some(prisma_path)
        } else if prisma_path_alt.exists() {
            Some(prisma_path_alt)
        } else {
            None
        };

        if let Some(p_path) = actual_prisma {
            if path_lower != "prisma/schema.prisma" && path_lower != "schema.prisma" {
                if let Ok(content) = std::fs::read_to_string(&p_path) {
                    let is_api_like = path_lower.contains("/api/")
                        || path_lower.ends_with("route.ts")
                        || path_lower.ends_with("route.js");
                    let schema_block = if is_api_like {
                        let sliced = slice_prisma_schema_for_route(&content, file_path, file_desc);
                        if sliced.chars().count() > 1600 {
                            let capped: String = sliced.chars().take(1600).collect();
                            format!("{}...", capped)
                        } else {
                            sliced
                        }
                    } else if content.chars().count() > 2600 {
                        let capped: String = content.chars().take(2600).collect();
                        format!("{}...", capped)
                    } else {
                        content
                    };
                    context.push_str(&format!(
                        "\nReference: Database Schema (schema.prisma — scoped slice):\n```prisma\n{}\n```\n",
                        schema_block
                    ));
                }
            }
        }

        let prisma_lib = proj_dir.join("src/lib/prisma.ts");
        let prisma_lib_alt = proj_dir.join("src/lib/prisma.js");
        let actual_prisma_lib = if prisma_lib.exists() {
            Some(prisma_lib)
        } else if prisma_lib_alt.exists() {
            Some(prisma_lib_alt)
        } else {
            None
        };
        if let Some(pl_path) = actual_prisma_lib {
            if !path_lower.contains("prisma") && !path_lower.contains("/models/") && !path_lower.starts_with("models/") {
                if let Ok(content) = std::fs::read_to_string(&pl_path) {
                    context.push_str(&format!(
                        "\nReference: Prisma client export (src/lib/prisma.ts):\n```typescript\n{}\n```\n",
                        content
                    ));
                }
            }
        }
    }

    // 2. NextAuth configuration: strictly isolated to authentication files (/login, /register, useAuth).
    // Never inject NextAuth server config into general UI components or dashboard/analytics pages!
    if is_auth_file && !path_lower.contains("[...nextauth]") {
        let auth_route = proj_dir.join("src/app/api/auth/[...nextauth]/route.ts");
        let auth_route_alt = proj_dir.join("src/app/api/auth/[...nextauth]/route.js");
        let actual_auth_route = if auth_route.exists() {
            Some(auth_route)
        } else if auth_route_alt.exists() {
            Some(auth_route_alt)
        } else {
            None
        };
        if let Some(ar_path) = actual_auth_route {
            if let Ok(content) = std::fs::read_to_string(&ar_path) {
                context.push_str(&format!(
                    "\nReference ONLY (NEVER import /api/**/route or authOptions directly in 'use client' files or hooks — use next-auth/react or fetch('/api/auth/...') instead): NextAuth configuration (src/app/api/auth/[...nextauth]/route.ts):\n```typescript\n{}\n```\n",
                    content
                ));
            }
        }
    }

    // 3. Custom hooks reference: feature screens/components across Web, Mobile (`app/(tabs)/*.tsx`), and Desktop (`src/renderer/...`)
    // excluding shell Chrome (`components/ui/*`, Footer, Navbar, RootLayout, error/loading boundaries).
    let file_name_low = path_lower.rsplit('/').next().unwrap_or(&path_lower);
    let is_shell_or_special = path_lower.contains("components/ui/")
        || path_lower.contains("footer")
        || path_lower.contains("navbar")
        || matches!(
            file_name_low,
            "layout.tsx"
                | "layout.jsx"
                | "loading.tsx"
                | "loading.jsx"
                | "error.tsx"
                | "error.jsx"
                | "not-found.tsx"
                | "not-found.jsx"
                | "_app.tsx"
                | "_app.jsx"
                | "_document.tsx"
                | "_document.jsx"
        );
    let is_feature_ui = is_tsx_or_jsx && !is_shell_or_special;

    if is_feature_ui {
        let mut hook_candidates: Vec<(usize, String, String, String)> = Vec::new();
        for rel_dir in ["src/hooks", "hooks"] {
            let hooks_dir = proj_dir.join(rel_dir);
            if hooks_dir.exists() {
                if let Ok(entries) = std::fs::read_dir(hooks_dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_file() {
                            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                                if let Ok(content) = std::fs::read_to_string(&path) {
                                    let stem_low = path
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("")
                                        .trim_start_matches("use")
                                        .to_lowercase();
                                    let relevance = if !stem_low.is_empty()
                                        && (path_lower.contains(&stem_low) || desc_low.contains(&stem_low))
                                    {
                                        1
                                    } else {
                                        0
                                    };
                                    hook_candidates.push((
                                        relevance,
                                        rel_dir.to_string(),
                                        name.to_string(),
                                        content,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        hook_candidates.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let mut hook_chars = 0usize;
        for (_, rel_dir, name, content) in hook_candidates {
            if hook_chars >= 5500 {
                break;
            }
            let capped: String = content.chars().take(1500).collect();
            let block = format!(
                "\nReference: Hook ({}/{}):\n```typescript\n{}\n```\n",
                rel_dir, name, capped
            );
            hook_chars += block.len();
            context.push_str(&block);
        }
    }

    // 4. Compact shared `@/types` reference so pages/components/APIs import existing domain contracts
    // instead of redeclaring duplicate local interfaces.
    let is_types_or_models_file = path_lower.contains("/types/")
        || path_lower.starts_with("types/")
        || path_lower.contains("/models/")
        || path_lower.starts_with("models/");
    if (is_feature_ui || is_backend_or_db) && !is_types_or_models_file {
        let mut type_files: Vec<(String, String, String)> = Vec::new();
        for rel_dir in ["src/types", "types"] {
            let tdir = proj_dir.join(rel_dir);
            if !tdir.is_dir() {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&tdir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
                    let nl = name.to_ascii_lowercase();
                    if nl.ends_with(".d.ts") || (!nl.ends_with(".ts") && !nl.ends_with(".tsx")) {
                        continue;
                    }
                    if let Ok(content) = std::fs::read_to_string(&path) {
                        type_files.push((rel_dir.to_string(), name.to_string(), content));
                    }
                }
            }
        }
        type_files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut types_chars = 0usize;
        let mut emitted_types_note = false;
        for (rel_dir, name, content) in type_files {
            if types_chars >= 2500 {
                break;
            }
            let remaining = 2500 - types_chars;
            let capped: String = content.chars().take(remaining).collect();
            if capped.trim().is_empty() {
                continue;
            }
            let header = if !emitted_types_note {
                emitted_types_note = true;
                " (Import shared domain types from '@/types' instead of redeclaring duplicate local interfaces!)"
            } else {
                ""
            };
            let block = format!(
                "\nReference: Shared Types ({}/{}){}:\n```typescript\n{}\n```\n",
                rel_dir, name, header, capped
            );
            types_chars += capped.len();
            context.push_str(&block);
        }
    }

    // 5. Component-First Props Contract Injection: when generating a page or layout, expose the
    // exact import paths, exported Props interfaces, and export forms of existing child components
    // under `src/components/**` so parent pages compose them cleanly without TS2322/TS2739 prop drift.
    let is_page_or_nested_layout = path_lower.ends_with("/page.tsx")
        || path_lower.ends_with("/page.jsx")
        || (path_lower.ends_with("/layout.tsx") && path_lower != "src/app/layout.tsx" && path_lower != "app/layout.tsx");
    if is_page_or_nested_layout {
        let mut comp_files: Vec<(usize, String, String)> = Vec::new();
        let page_parent_seg = path_lower
            .trim_end_matches("/page.tsx")
            .trim_end_matches("/page.jsx")
            .trim_end_matches("/layout.tsx")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();

        fn collect_child_components(
            dir: &std::path::Path,
            root: &std::path::Path,
            page_parent_seg: &str,
            desc_low: &str,
            out: &mut Vec<(usize, String, String)>,
        ) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    collect_child_components(&p, root, page_parent_seg, desc_low, out);
                } else if p.is_file() {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                    if ext != "tsx" && ext != "jsx" {
                        continue;
                    }
                    let Ok(rel) = p.strip_prefix(root) else { continue };
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    let rel_low = rel_str.to_lowercase();
                    // Skip only the root barrel `src/components/index.tsx`, NEVER folder-components like `src/components/AppointmentList/index.tsx`!
                    if rel_low == "src/components/index.tsx"
                        || rel_low == "src/components/index.jsx"
                        || rel_low == "components/index.tsx"
                        || rel_low == "components/index.jsx"
                    {
                        continue;
                    }
                    let raw_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    let effective_name = if raw_stem.eq_ignore_ascii_case("index") {
                        p.parent()
                            .and_then(|par| par.file_name())
                            .and_then(|n| n.to_str())
                            .unwrap_or("Component")
                    } else {
                        raw_stem
                    };
                    let stem_low = effective_name.to_lowercase();
                    if matches!(
                        stem_low.as_str(),
                        "navbar" | "footer" | "providers" | "brandlogo"
                    ) || stem_low.starts_with("compliance")
                        || stem_low.starts_with("agegate")
                        || stem_low.starts_with("cookieconsent")
                    {
                        continue;
                    }
                    let Ok(content) = std::fs::read_to_string(&p) else { continue };
                    let sig = extract_component_props_contract(&content, effective_name);
                    if sig.is_empty() {
                        continue;
                    }
                    let stripped_ext = rel_str
                        .strip_prefix("src/")
                        .unwrap_or(&rel_str)
                        .trim_end_matches(".tsx")
                        .trim_end_matches(".jsx");
                    let import_path = if let Some(folder_only) = stripped_ext.strip_suffix("/index") {
                        format!("@/{}", folder_only)
                    } else {
                        format!("@/{}", stripped_ext)
                    };
                    let mut score = 1usize;
                    if !page_parent_seg.is_empty() && rel_low.contains(&format!("/{}/", page_parent_seg)) {
                        score += 3;
                    }
                    if !stem_low.is_empty() && desc_low.contains(&stem_low) {
                        score += 4;
                    }
                    if rel_low.contains("/ui/") {
                        score = 0; // Keep domain widgets ahead of low-level ui atoms
                    }
                    out.push((score, import_path, sig));
                }
            }
        }

        for base_comp in ["src/components", "components"] {
            let cdir = proj_dir.join(base_comp);
            if cdir.is_dir() {
                collect_child_components(&cdir, proj_dir, &page_parent_seg, &desc_low, &mut comp_files);
            }
        }

        comp_files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut comp_chars = 0usize;
        let mut comp_blocks = Vec::new();
        for (_, import_path, sig) in comp_files.into_iter().take(10) {
            if comp_chars >= 3200 {
                break;
            }
            let entry = format!("// Import from '{}':\n{}", import_path, sig);
            comp_chars += entry.len();
            comp_blocks.push(entry);
        }
        if !comp_blocks.is_empty() {
            context.push_str(&format!(
                "\nReference: Available Child Components (Compose these directly into this page using their EXACT import paths and prop contracts!):\n```typescript\n{}\n```\n",
                comp_blocks.join("\n\n")
            ));
        }
    }

    context
}

/// Extracts a compact TypeScript contract (exported `Props` interface/type + component export signatures)
/// from a child React component so parent pages import and invoke it with 100% accurate prop names.
pub fn extract_component_props_contract(content: &str, fallback_name: &str) -> String {
    let mut lines_out: Vec<String> = Vec::new();
    let src_lines: Vec<&str> = content.lines().collect();
    let mut i = 0usize;
    while i < src_lines.len() {
        let trimmed = src_lines[i].trim();
        let is_props_decl = (trimmed.starts_with("export interface ")
            || trimmed.starts_with("interface ")
            || trimmed.starts_with("export type ")
            || trimmed.starts_with("type "))
            && trimmed.contains("Props");
        if is_props_decl {
            let mut block = Vec::new();
            let mut brace_depth: i32 = 0;
            let mut seen_brace = false;
            while i < src_lines.len() && block.len() < 16 {
                let l = src_lines[i];
                block.push(l.trim_end());
                for ch in l.chars() {
                    if ch == '{' {
                        brace_depth += 1;
                        seen_brace = true;
                    } else if ch == '}' {
                        brace_depth -= 1;
                    }
                }
                i += 1;
                if (seen_brace && brace_depth <= 0) || (!seen_brace && l.trim_end().ends_with(';')) {
                    break;
                }
            }
            lines_out.push(block.join("\n"));
            continue;
        }
        if trimmed.starts_with("export default ")
            || trimmed.starts_with("export function ")
            || (trimmed.starts_with("export const ") && (trimmed.contains("= (") || trimmed.contains(": React.FC") || trimmed.contains(": FC")))
            || (trimmed.starts_with("const ")
                && trimmed
                    .strip_prefix("const ")
                    .and_then(|s| s.chars().next())
                    .map_or(false, |c| c.is_ascii_uppercase())
                && (trimmed.contains("= (") || trimmed.contains(": React.FC") || trimmed.contains(": FC")))
            || (trimmed.starts_with("function ")
                && trimmed
                    .strip_prefix("function ")
                    .and_then(|s| s.chars().next())
                    .map_or(false, |c| c.is_ascii_uppercase()))
            || trimmed.starts_with("export {")
        {
            let sig: String = trimmed.chars().take(160).collect();
            lines_out.push(sig);
        }
        i += 1;
    }

    if lines_out.is_empty() {
        return format!("export default function {}(): JSX.Element;", fallback_name);
    }
    let joined = lines_out.join("\n");
    joined.chars().take(420).collect()
}

fn strip_ts_js_comments_preserving_strings(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;
    let mut escaped = false;

    while i < chars.len() {
        let ch = chars[i];
        if escaped {
            out.push(ch);
            escaped = false;
            i += 1;
            continue;
        }
        if (in_single || in_double || in_tick) && ch == '\\' {
            out.push(ch);
            escaped = true;
            i += 1;
            continue;
        }
        if ch == '\'' && !in_double && !in_tick {
            in_single = !in_single;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '"' && !in_single && !in_tick {
            in_double = !in_double;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '`' && !in_single && !in_double {
            in_tick = !in_tick;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_single && !in_double && !in_tick && ch == '/' {
            if chars.get(i + 1) == Some(&'/') {
                i += 2;
                while i < chars.len() && chars[i] != '\n' {
                    out.push(' ');
                    i += 1;
                }
                continue;
            }
            if chars.get(i + 1) == Some(&'*') {
                i += 2;
                while i < chars.len() {
                    if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        i += 2;
                        out.push(' ');
                        break;
                    }
                    out.push(if chars[i] == '\n' { '\n' } else { ' ' });
                    i += 1;
                }
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn find_matching_brace_end(chars: &[char], open_idx: usize) -> Option<usize> {
    if chars.get(open_idx) != Some(&'{') {
        return None;
    }
    let mut depth = 0isize;
    let mut i = open_idx;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;
    let mut escaped = false;
    while i < chars.len() {
        let ch = chars[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if (in_single || in_double || in_tick) && ch == '\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if ch == '\'' && !in_double && !in_tick {
            in_single = !in_single;
        } else if ch == '"' && !in_single && !in_tick {
            in_double = !in_double;
        } else if ch == '`' && !in_single && !in_double {
            in_tick = !in_tick;
        } else if !in_single && !in_double && !in_tick {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn model_to_prisma_delegate(model_name: &str) -> String {
    let mut chars = model_name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

pub fn extract_planned_api_routes_summary(files: &[Value]) -> String {
    let mut routes: Vec<String> = Vec::new();
    for f in files {
        let Some(raw_path) = f.get("path").and_then(|p| p.as_str()) else { continue };
        let norm = raw_path.replace('\\', "/");
        let lower = norm.to_lowercase();
        if (lower.contains("/api/") || lower.starts_with("api/"))
            && (lower.ends_with("/route.ts") || lower.ends_with("/route.js"))
        {
            let ep = if let Some(idx) = lower.find("/api/") {
                norm[idx..].trim_end_matches("/route.ts").trim_end_matches("/route.js")
            } else {
                norm.trim_end_matches("/route.ts").trim_end_matches("/route.js")
            };
            let desc = f
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<&str>>()
                .join(" ");
            let desc_short: String = desc.chars().take(140).collect();
            if desc_short.is_empty() {
                routes.push(format!("- {}", ep));
            } else {
                routes.push(format!("- {}: {}", ep, desc_short));
            }
        }
    }
    routes.sort();
    routes.dedup();
    if routes.is_empty() {
        String::new()
    } else {
        format!(
            "\nPLANNED API ROUTES REQUIRING DATABASE SCHEMA SUPPORT:\n{}\nEnsure EVERY model, enum, and scalar field referenced by these planned API routes is declared in schema.prisma.\n",
            routes.join("\n")
        )
    }
}

/// Returns `true` if a Next.js Edge `middleware.ts`/`middleware.js` uses a catch-all matcher
/// and redirects unauthenticated requests to `/login`/`/signin` without scoping auth to
/// protected prefixes or explicitly allowing public landing `'/'`.
pub fn middleware_blocks_public_root(content: &str) -> bool {
    let clean = strip_ts_js_comments_preserving_strings(content);
    let clean_low = clean.to_lowercase();

    let redirects_to_auth = (clean_low.contains("nextresponse.redirect")
        && (clean_low.contains("/login") || clean_low.contains("/signin") || clean_low.contains("/auth")))
        || clean_low.contains("withauth");
    if !redirects_to_auth {
        return false;
    }

    // Check if `config.matcher` is strictly scoped to private/protected prefixes (never matching `/`)
    if let Ok(matcher_re) = regex::Regex::new(r#"(?s)\bmatcher\s*:\s*\[([^\]]+)\]"#) {
        if let Some(cap) = matcher_re.captures(&clean) {
            let block = cap.get(1).map_or("", |m| m.as_str());
            if let Ok(lit_re) = regex::Regex::new(r#"['"]([^'"]+)['"]"#) {
                let entries: Vec<&str> = lit_re
                    .captures_iter(block)
                    .filter_map(|c| c.get(1).map(|m| m.as_str().trim()))
                    .collect();
                if !entries.is_empty()
                    && entries.iter().all(|e| {
                        let el = e.to_lowercase();
                        (el.starts_with("/dashboard")
                            || el.starts_with("/admin")
                            || el.starts_with("/account")
                            || el.starts_with("/profile")
                            || el.starts_with("/settings")
                            || el.starts_with("/app"))
                            && !el.contains("((")
                    })
                {
                    return false;
                }
            }
        }
    }

    // Check if middleware body guards auth redirect strictly inside protected-prefix branches
    let guards_protected_prefixes = [
        "startswith('/dashboard",
        "startswith(\"/dashboard",
        "startswith('/admin",
        "startswith(\"/admin",
        "startswith('/account",
        "startswith(\"/account",
        "startswith('/profile",
        "startswith(\"/profile",
        "startswith('/settings",
        "startswith(\"/settings",
        "protectedpaths",
        "protectedroutes",
        "isprotected",
    ]
    .iter()
    .any(|kw| clean_low.contains(kw));
    if guards_protected_prefixes {
        return false;
    }

    // Check if middleware body explicitly bypasses root `/` (direct equality or public route array)
    let allows_root_eq = regex::Regex::new(r#"pathname\s*===?\s*['"]/['"]"#)
        .ok()
        .map_or(false, |re| re.is_match(&clean));
    let allows_root_array = regex::Regex::new(r#"(?:\[|,)\s*['"]/['"]"#)
        .ok()
        .map_or(false, |re| re.is_match(&clean));
    if allows_root_eq || allows_root_array {
        return false;
    }

    true
}

/// Returns `true` if a Next.js Edge `middleware.ts`/`middleware.js` uses a catch-all matcher
/// and redirects unauthenticated requests to `/login`/`/signin` without exempting `/login` and `/register`
/// (which causes an infinite `ERR_TOO_MANY_REDIRECTS` loop when visiting `/login` or `/register`).
pub fn middleware_blocks_auth_routes(content: &str) -> bool {
    let clean = strip_ts_js_comments_preserving_strings(content);
    let clean_low = clean.to_lowercase();

    let redirects_to_auth = (clean_low.contains("nextresponse.redirect")
        && (clean_low.contains("/login") || clean_low.contains("/signin")))
        || clean_low.contains("withauth");
    if !redirects_to_auth {
        return false;
    }

    // Scoped matchers that only match private prefixes never match `/login` or `/register`
    if let Ok(matcher_re) = regex::Regex::new(r#"(?s)\bmatcher\s*:\s*\[([^\]]+)\]"#) {
        if let Some(cap) = matcher_re.captures(&clean) {
            let block = cap.get(1).map_or("", |m| m.as_str());
            let block_low = block.to_lowercase();
            // Negative lookahead explicitly excluding login & register
            if block_low.contains("login") && block_low.contains("register") {
                return false;
            }
            if let Ok(lit_re) = regex::Regex::new(r#"['"]([^'"]+)['"]"#) {
                let entries: Vec<&str> = lit_re
                    .captures_iter(block)
                    .filter_map(|c| c.get(1).map(|m| m.as_str().trim()))
                    .collect();
                if !entries.is_empty()
                    && entries.iter().all(|e| {
                        let el = e.to_lowercase();
                        (el.starts_with("/dashboard")
                            || el.starts_with("/admin")
                            || el.starts_with("/account")
                            || el.starts_with("/profile")
                            || el.starts_with("/settings")
                            || el.starts_with("/app"))
                            && !el.contains("((")
                    })
                {
                    return false;
                }
            }
        }
    }

    // Protected-prefix-only checks inside handler body never trigger on `/login` or `/register`
    let guards_protected_prefixes = [
        "startswith('/dashboard",
        "startswith(\"/dashboard",
        "startswith('/admin",
        "startswith(\"/admin",
        "startswith('/account",
        "startswith(\"/account",
        "startswith('/profile",
        "startswith(\"/profile",
        "startswith('/settings",
        "startswith(\"/settings",
        "protectedpaths",
        "protectedroutes",
        "isprotected",
    ]
    .iter()
    .any(|kw| clean_low.contains(kw));
    if guards_protected_prefixes {
        return false;
    }

    // Explicit pathname bypass for both `/login` and `/register`
    let bypasses_login = regex::Regex::new(
        r#"(?i)(?:pathname\s*(?:===?|\.\s*startsWith\s*\()\s*['"]/login|['"]/login['"]\s*(?:,|\]|\)))"#,
    )
    .ok()
    .map_or(false, |re| re.is_match(&clean));
    let bypasses_register = regex::Regex::new(
        r#"(?i)(?:pathname\s*(?:===?|\.\s*startsWith\s*\()\s*['"]/register|['"]/register['"]\s*(?:,|\]|\)))"#,
    )
    .ok()
    .map_or(false, |re| re.is_match(&clean));

    !(bypasses_login && bypasses_register)
}

pub async fn validate_file_with_project_context(
    proj_dir: &std::path::Path,
    file_path: &str,
    content: &str,
    model_id: &str,
) -> Result<(), String> {
    validate_file_with_abstract_rules(file_path, content, model_id).await?;

    let path_lower = file_path.replace('\\', "/").to_lowercase();
    if path_lower.starts_with("spec/") && path_lower.ends_with(".json") {
        crate::deeptech_validator::validate_deeptech_file(proj_dir, file_path, content)?;
        return Ok(());
    }
    if path_lower.ends_with(".py") {
        crate::deeptech_validator::validate_deeptech_file(proj_dir, file_path, content)?;
        return Ok(());
    }
    if path_lower.ends_with(".rs") {
        if path_lower.contains("src-tauri/") || path_lower.starts_with("src-tauri/") {
            if content.contains("unimplemented!(") || content.contains("todo!(") {
                return Err(format!(
                    "Rust Tauri backend file `{}` must NOT contain `unimplemented!()` or `todo!()` macros. Implement concrete pure-Rust domain logic returning `Ok(...)` or `Err(...)`.",
                    file_path
                ));
            }
            return Ok(());
        }
        crate::deeptech_validator::validate_deeptech_file(proj_dir, file_path, content)?;
        return Ok(());
    }
    if path_lower.starts_with("src/lib/engine/") && (path_lower.ends_with(".ts") || path_lower.ends_with(".js")) {
        crate::deeptech_validator::validate_deeptech_file(proj_dir, file_path, content)?;
    }
    let is_ts_js = path_lower.ends_with(".ts")
        || path_lower.ends_with(".tsx")
        || path_lower.ends_with(".js")
        || path_lower.ends_with(".jsx");
    if !is_ts_js {
        return Ok(());
    }

    // 5e2. Multi-Role Dashboard Overview awareness when Prisma `enum Role` has 2+ variants
    if !path_lower.contains("/api/")
        && (path_lower.ends_with("/dashboard/page.tsx")
            || path_lower.ends_with("/dashboard/page.jsx")
            || path_lower == "dashboard/page.tsx"
            || path_lower == "dashboard/page.jsx")
    {
        let trimmed = content.trim();
        let (slug, roles) = crate::sanitizer::get_project_role_meta(proj_dir);
        if roles.len() >= 2 {
            let roles_mentioned = roles.iter().filter(|r| trimmed.contains(r.as_str())).count();
            let has_role_wiring = trimmed.contains("useState")
                && trimmed.contains("useEffect")
                && trimmed.contains("axon-role-change");
            if roles_mentioned < 2 || !has_role_wiring {
                let roles_csv = roles.join(", ");
                return Err(format!(
                    "Dashboard overview `{}` must implement reactive multi-role perspective switching for Prisma roles `[{}]`. Store `activeRole` in `useState`, load/listen for `'axon-role-change'` / `localStorage` `'axon_active_role_{}'` inside `useEffect` (never read `localStorage` synchronously during render), render interactive role switcher tabs, and show distinct role-scoped KPIs/panels for EACH role (`{}`).",
                    file_path, roles_csv, slug, roles_csv
                ));
            }
        }
    }

    let is_expo_proj = crate::templates_expo::is_expo_project_dir(proj_dir)
        || path_lower.starts_with("app/(tabs)/")
        || path_lower == "app/_layout.tsx"
        || path_lower == "app/+html.tsx";
    if is_expo_proj {
        if path_lower != "app/+html.tsx" && (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) {
            let code_check = strip_ts_js_comments_preserving_strings(content);
            for html_tag in ["<div", "</div>", "<span", "</span>", "<button", "</button>", "<h1", "<p ", "<p>"] {
                if code_check.contains(html_tag) {
                    return Err(format!(
                        "Expo React Native screen/component `{}` must NEVER use web HTML DOM tags (`{}`). Use React Native core primitives (`View`, `Text`, `Pressable`, `ScrollView`, `TextInput`).",
                        file_path, html_tag
                    ));
                }
            }
            for bad_pkg in ["next/link", "next/navigation", "next/router", "next-auth", "@prisma/client", "lucide-react", "react-icons"] {
                if code_check.contains(bad_pkg) {
                    return Err(format!(
                        "Expo React Native file `{}` must NEVER import `{}`. Use `expo-router`, `@expo/vector-icons`, and `@react-native-async-storage/async-storage`.",
                        file_path, bad_pkg
                    ));
                }
            }
        }
        return Ok(());
    }

    if path_lower.ends_with("middleware.ts") || path_lower.ends_with("middleware.js") {
        let has_public_root_page = [
            "src/app/page.tsx",
            "src/app/page.jsx",
            "app/page.tsx",
            "app/page.jsx",
        ]
        .iter()
        .any(|p| proj_dir.join(p).is_file());
        if has_public_root_page && middleware_blocks_public_root(content) {
            return Err(
                "Next.js middleware must NOT unconditionally redirect the public landing page `/` (or `/pricing`, `/about`, `/legal`, `/login`, `/register`) to `/login`. Scope auth checks strictly to protected route prefixes (e.g. `pathname.startsWith('/dashboard') || pathname.startsWith('/admin') || pathname.startsWith('/account') || pathname.startsWith('/settings')`), or explicitly allow `pathname === '/'`, `/login`, `/register`, `/api/auth`, and all public marketing routes."
                    .to_string(),
            );
        }
        if middleware_blocks_auth_routes(content) {
            return Err(
                "Next.js middleware redirects unauthenticated requests to `/login` without exempting `/login` and `/register`, which causes an infinite ERR_TOO_MANY_REDIRECTS loop. Always exempt `/login`, `/register`, and `/api/auth` (in `config.matcher` or `pathname.startsWith('/login') || pathname.startsWith('/register')`) or scope auth checks strictly to protected prefixes like `/dashboard`."
                    .to_string(),
            );
        }
    }

    // Registration page contract: if `/api/register` exists, `register/page.tsx` must call `/api/register`
    if path_lower.ends_with("/register/page.tsx") || path_lower.ends_with("/register/page.jsx") {
        let has_register_api = [
            "src/app/api/register/route.ts",
            "src/app/api/register/route.js",
            "app/api/register/route.ts",
            "app/api/register/route.js",
        ]
        .iter()
        .any(|p| proj_dir.join(p).is_file());
        if has_register_api && content.contains("signIn(") && !content.contains("/api/register") {
            return Err(
                "Registration page (`register/page.tsx`) calls `signIn(...)` directly without first sending `POST /api/register` to create the user account. Always `await fetch('/api/register', { method: 'POST', ... })`, check `res.ok`, and only then call `signIn('credentials', ...)`."
                    .to_string(),
            );
        }
    }

    // 5h. Top-level domain list pages must fetch live API/hook data when a backing API route or hook exists on disk,
    // instead of remaining stuck on static `useState(INITIAL_MOCK_...)` arrays across reloads.
    if let Some(slug) = regex::Regex::new(r"^(?:src/)?app/([a-z0-9_-]+)/page\.(?:tsx|jsx)$")
        .ok()
        .and_then(|re| re.captures(path_lower.trim_start_matches("./")))
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_string()))
    {
        if !matches!(
            slug.as_str(),
            "dashboard"
                | "about"
                | "pricing"
                | "account"
                | "settings"
                | "blog"
                | "login"
                | "register"
                | "legal"
                | "contact"
                | "terms"
                | "privacy"
                | "admin"
                | "profile"
                | "checkout"
        ) {
            let has_live_api = [
                format!("src/app/api/{}/route.ts", slug),
                format!("src/app/api/{}/route.js", slug),
                format!("app/api/{}/route.ts", slug),
                format!("app/api/{}/route.js", slug),
            ]
            .iter()
            .any(|p| proj_dir.join(p).is_file());

            let slug_norm = slug.replace(['-', '_'], "");
            let singular = if slug_norm.ends_with("ies") && slug_norm.len() > 3 {
                format!("{}y", &slug_norm[..slug_norm.len() - 3])
            } else if (slug_norm.ends_with("ses")
                || slug_norm.ends_with("xes")
                || slug_norm.ends_with("zes")
                || slug_norm.ends_with("ches")
                || slug_norm.ends_with("shes"))
                && slug_norm.len() > 3
            {
                slug_norm[..slug_norm.len() - 2].to_string()
            } else if slug_norm.ends_with('s') && slug_norm.len() > 1 {
                slug_norm[..slug_norm.len() - 1].to_string()
            } else {
                slug_norm.clone()
            };
            let target_hooks = [format!("use{}", slug_norm), format!("use{}", singular)];
            let has_matching_hook = ["src/hooks", "hooks"].iter().any(|dir_rel| {
                let d = proj_dir.join(dir_rel);
                std::fs::read_dir(&d)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|entry| {
                        let p = entry.path();
                        p.is_file()
                            && p.file_stem()
                                .and_then(|s| s.to_str())
                                .map(|stem| target_hooks.contains(&stem.to_ascii_lowercase()))
                                .unwrap_or(false)
                    })
            });

            if has_live_api || has_matching_hook {
                let code_only = strip_ts_js_comments_preserving_strings(content);
                let has_local_state = regex::Regex::new(r"\buseState\s*(?:<[^>]*>)?\s*\(")
                    .map(|re| re.is_match(&code_only))
                    .unwrap_or(false);
                const STD_HOOKS: &[&str] = &[
                    "useState",
                    "useEffect",
                    "useMemo",
                    "useCallback",
                    "useRef",
                    "useContext",
                    "useReducer",
                    "useId",
                    "useTransition",
                    "useDeferredValue",
                    "useRouter",
                    "usePathname",
                    "useSearchParams",
                    "useParams",
                    "useSession",
                    "useUserTier",
                    "useForm",
                    "useFieldArray",
                    "useWatch",
                    "useController",
                    "useTheme",
                    "useQuery",
                    "useMutation",
                ];
                let calls_domain_hook = regex::Regex::new(r"\b(use[A-Z][A-Za-z0-9]*)\s*(?:<[^>]*>)?\s*\(")
                    .map(|re| {
                        re.captures_iter(&code_only).any(|cap| {
                            cap.get(1)
                                .map(|m| !STD_HOOKS.contains(&m.as_str()))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
                let has_live_fetch = code_only.contains("fetch(")
                    || code_only.contains("axios.")
                    || code_only.contains("prisma.")
                    || calls_domain_hook;

                let has_mock_array = regex::Regex::new(
                    r"(?:\bINITIAL_[A-Z0-9_]+\b|\bMOCK_[A-Z0-9_]+\b|\bmock[A-Z][A-Za-z0-9]*\b|\binitial[A-Z][A-Za-z0-9]*\b|\buseState\s*(?:<[^>]*>)?\s*\(\s*\[)",
                )
                .map(|re| re.is_match(&code_only))
                .unwrap_or(false);

                let imports_domain_component = regex::Regex::new(r#"from\s+['"](@/components/[^'"]+)['"]"#)
                    .map(|re| {
                        re.captures_iter(&code_only).any(|cap| {
                            cap.get(1)
                                .map(|m| !m.as_str().starts_with("@/components/ui/"))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);

                if has_local_state && !has_live_fetch && (has_mock_array || !imports_domain_component) {
                    return Err(format!(
                        "Domain list page `{}` uses local `useState(...)` without fetching live data even though `/api/{}` or a matching `@/hooks/use*` hook exists. Never hardcode `INITIAL_*`/`MOCK_*` arrays on entity list pages — call the project's `@/hooks/use*` hook or `fetch('/api/{}')` so created records appear immediately and persist after page reload.",
                        file_path, slug, slug
                    ));
                }
            }
        }
    }

    // Extended 5h: Entity list/table/grid/card components (`DoctorList.tsx`, `AppointmentTable.tsx`, etc.)
    // must NOT hardcode static mock arrays in `useState` when `/api/<slug>` exists on disk unless they
    // either fetch live data OR receive records via parent props.
    if let Some(raw_ent) = regex::Regex::new(
        r"^(?:src/)?components/(?:[a-z0-9_-]+/)?([a-z0-9_-]+?)(?:list|table|grid|cards?)\.(?:tsx|jsx)$",
    )
    .ok()
    .and_then(|re| re.captures(path_lower.trim_start_matches("./")))
    .and_then(|caps| caps.get(1).map(|m| m.as_str().trim_end_matches(['-', '_']).to_string()))
    {
        let is_ui_primitive =
            path_lower.contains("/ui/") || path_lower.starts_with("components/ui/");
        let is_generic_widget = matches!(
            raw_ent.as_str(),
            "" | "operations"
                | "urgent"
                | "alert"
                | "alerts"
                | "kpi"
                | "metric"
                | "metrics"
                | "stat"
                | "stats"
                | "activity"
                | "recent"
                | "pricing"
                | "feature"
                | "features"
                | "testimonial"
                | "testimonials"
                | "faq"
                | "faqs"
                | "summary"
                | "overview"
        );
        if !is_ui_primitive && !is_generic_widget {
            let ent_norm = raw_ent.replace(['-', '_'], "");
            let mut candidates = vec![
                ent_norm.clone(),
                format!("{}s", ent_norm),
                format!("{}es", ent_norm),
            ];
            if ent_norm.ends_with('y') && ent_norm.len() > 1 {
                candidates.push(format!("{}ies", &ent_norm[..ent_norm.len() - 1]));
            }
            let matched_slug = ["src/app/api", "app/api"].iter().find_map(|api_rel| {
                std::fs::read_dir(proj_dir.join(api_rel))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .find_map(|entry| {
                        let ep = entry.path();
                        if !ep.is_dir()
                            || (!ep.join("route.ts").is_file() && !ep.join("route.js").is_file())
                        {
                            return None;
                        }
                        let folder = ep.file_name()?.to_str()?.to_string();
                        let norm = folder.to_ascii_lowercase().replace(['-', '_'], "");
                        if candidates.contains(&norm) {
                            Some(folder)
                        } else {
                            None
                        }
                    })
            });
            if let Some(matched_slug) = matched_slug {
                let code_only = strip_ts_js_comments_preserving_strings(content);
                let has_mock_array = regex::Regex::new(
                    r"(?:\bINITIAL_[A-Z0-9_]+\b|\bMOCK_[A-Z0-9_]+\b|\bmock[A-Z][A-Za-z0-9]*\b|\binitial[A-Z][A-Za-z0-9]*\b|\buseState\s*(?:<[^>]*>)?\s*\(\s*\[\s*\{)",
                )
                .map(|re| re.is_match(&code_only))
                .unwrap_or(false);
                const STD_HOOKS: &[&str] = &[
                    "useState",
                    "useEffect",
                    "useMemo",
                    "useCallback",
                    "useRef",
                    "useContext",
                    "useReducer",
                    "useId",
                    "useTransition",
                    "useDeferredValue",
                    "useRouter",
                    "usePathname",
                    "useSearchParams",
                    "useParams",
                    "useSession",
                    "useUserTier",
                    "useForm",
                    "useFieldArray",
                    "useWatch",
                    "useController",
                    "useTheme",
                    "useQuery",
                    "useMutation",
                ];
                let calls_domain_hook =
                    regex::Regex::new(r"\b(use[A-Z][A-Za-z0-9]*)\s*(?:<[^>]*>)?\s*\(")
                        .map(|re| {
                            re.captures_iter(&code_only).any(|cap| {
                                cap.get(1)
                                    .map(|m| !STD_HOOKS.contains(&m.as_str()))
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                let has_live_fetch = code_only.contains("fetch(")
                    || code_only.contains("axios.")
                    || code_only.contains("prisma.")
                    || calls_domain_hook;
                let matched_norm = matched_slug.to_ascii_lowercase().replace(['-', '_'], "");
                let code_no_imports: String = code_only
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("import "))
                    .collect::<Vec<_>>()
                    .join("\n");
                let props_pattern = format!(
                    r"(?:\(\s*\{{[^}}]*\b(?:data|items|rows|records|list|{ent_norm}|{matched_norm})\b|\bprops\??\.|=\s*props\b)",
                    ent_norm = regex::escape(&ent_norm),
                    matched_norm = regex::escape(&matched_norm)
                );
                let accepts_array_props = regex::Regex::new(&props_pattern)
                    .map(|re| re.is_match(&code_no_imports))
                    .unwrap_or(false);
                if has_mock_array && !has_live_fetch && !accepts_array_props {
                    return Err(format!(
                        "Entity list component `{}` hardcodes static mock data inside `useState(...)` without fetching live records from `/api/{}` or receiving them via props. Fetch live records via `fetch('/api/{}')` in `useEffect` (or a `@/hooks/use*` hook) so real PostgreSQL records render.",
                        file_path, matched_slug, matched_slug
                    ));
                }
            }
        }
    }

    // Prevent duplicate `<Navbar />` / `<Footer />` in sub-pages when RootLayout (`layout.tsx`) already renders them
    if regex::Regex::new(r"^(?:src/)?app/.+/page\.(?:tsx|jsx)$")
        .map(|re| re.is_match(path_lower.trim_start_matches("./")))
        .unwrap_or(false)
    {
        let layout_src_opt = [
            "src/app/layout.tsx",
            "src/app/layout.jsx",
            "app/layout.tsx",
            "app/layout.jsx",
        ]
        .iter()
        .filter_map(|p| std::fs::read_to_string(proj_dir.join(p)).ok())
        .next();
        let has_global_navbar = layout_src_opt
            .as_deref()
            .map_or(false, |s| s.contains("<Navbar"))
            || [
                "src/components/Navbar.tsx",
                "src/components/Navbar.jsx",
                "components/Navbar.tsx",
                "components/Navbar.jsx",
            ]
            .iter()
            .any(|p| proj_dir.join(p).is_file());
        let has_global_footer = layout_src_opt
            .as_deref()
            .map_or(false, |s| s.contains("<Footer"))
            || [
                "src/components/Footer.tsx",
                "src/components/Footer.jsx",
                "components/Footer.tsx",
                "components/Footer.jsx",
            ]
            .iter()
            .any(|p| proj_dir.join(p).is_file());
        let code_only = strip_ts_js_comments_preserving_strings(content);
        let dup_navbar = has_global_navbar && code_only.contains("<Navbar");
        let dup_footer = has_global_footer && code_only.contains("<Footer");
        if dup_navbar || dup_footer {
            return Err(format!(
                "Page `{}` renders `<Navbar />` or `<Footer />`, but RootLayout (`layout.tsx`) ALREADY renders the global Navbar and Footer. Remove duplicate `<Navbar />` and `<Footer />` from this page.",
                file_path
            ));
        }
    }

    // Reject uninstalled `'swr'` import unless `'swr'` is present in package.json
    if content.contains("from 'swr'") || content.contains("from \"swr\"") {
        if let Ok(pkg_src) = std::fs::read_to_string(proj_dir.join("package.json")) {
            if !pkg_src.contains("\"swr\"") {
                return Err(
                    "Package `'swr'` is NOT installed in `package.json`. Use native `fetch('/api/...')` inside React `useState`/`useEffect` instead of `useSWR`."
                        .to_string(),
                );
            }
        }
    }

    // Login page contract: NextAuth v4 `signIn(..., { redirect: false })` does not throw on invalid credentials;
    // it returns `{ ok, error }`, so the page must inspect the result and redirect to `/dashboard` on success.
    if (path_lower.ends_with("/login/page.tsx") || path_lower.ends_with("/login/page.jsx"))
        && content.contains("signIn(")
        && content.contains("redirect: false")
    {
        let checks_result = content.contains("?.error")
            || content.contains(".error")
            || content.contains("?.ok")
            || content.contains(".ok");
        let redirects_on_success = content.contains("router.push")
            || content.contains("router.replace")
            || content.contains("window.location");
        if !checks_result || !redirects_on_success {
            return Err(
                "Login page (`login/page.tsx`) calls `signIn('credentials', { ..., redirect: false })` without checking `result?.error` / `result?.ok` and redirecting on success (`router.push('/dashboard')`). NextAuth `signIn` with `redirect: false` does NOT throw on wrong password — capture `const result = await signIn(...)`, check `if (result?.error)`, and redirect to `/dashboard` on success."
                    .to_string(),
            );
        }
    }

    // Data hook mount-hydration contract: if a custom hook defines a GET fetch/axios call inside `useCallback`
    // without invoking it in `useEffect`, pages stay permanently stuck on initial mock data.
    if (path_lower.contains("/hooks/use") || path_lower.starts_with("hooks/use"))
        && !path_lower.contains("/api/")
        && content.contains("useCallback(")
        && !content.contains("useEffect(")
        && (content.contains("fetch(") || content.contains("axios.get("))
        && !content.contains("method: 'POST'")
        && !content.contains("method: \"POST\"")
    {
        return Err(
            "Custom data hook defines an async GET fetcher inside `useCallback` but NEVER invokes it inside `useEffect`. Always add `useEffect(() => { fetchFn(); }, [fetchFn]);` so live API data loads automatically on mount while keeping fallback mock state on error."
                .to_string(),
        );
    }

    // 5j. Domain data hooks (`src/hooks/use<Model>.ts`) MUST call `fetch(...)` / `axios.` when a backing
    // `/api/<slug>/route.{ts,js}` endpoint exists on disk — never emit `// Replace with actual API call` stubs.
    if (path_lower.contains("/hooks/use") || path_lower.starts_with("hooks/use"))
        && !path_lower.contains("/api/")
        && (path_lower.ends_with(".ts")
            || path_lower.ends_with(".tsx")
            || path_lower.ends_with(".js")
            || path_lower.ends_with(".jsx"))
    {
        let stem = std::path::Path::new(&path_lower)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        const NON_API_HOOKS: &[&str] = &[
            "useusertier",
            "usetoast",
            "usetheme",
            "usedebounce",
            "usemediaquery",
            "uselocalstorage",
            "useauth",
            "usesession",
            "useuser",
            "usemodal",
            "usepagination",
            "usefilter",
        ];
        if !NON_API_HOOKS.contains(&stem) {
            if let Some(base) = stem.strip_prefix("use").filter(|b| !b.is_empty()) {
                let mut candidates = vec![
                    base.to_string(),
                    format!("{}s", base),
                    format!("{}es", base),
                ];
                if base.ends_with('y') && base.len() > 1 {
                    candidates.push(format!("{}ies", &base[..base.len() - 1]));
                }
                let matched_slug = ["src/app/api", "app/api"].iter().find_map(|api_rel| {
                    let api_dir = proj_dir.join(api_rel);
                    std::fs::read_dir(&api_dir)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .find_map(|entry| {
                            let ep = entry.path();
                            if !ep.is_dir()
                                || (!ep.join("route.ts").is_file() && !ep.join("route.js").is_file())
                            {
                                return None;
                            }
                            let folder = ep.file_name()?.to_str()?.to_string();
                            let norm = folder.to_ascii_lowercase().replace(['-', '_'], "");
                            if candidates.contains(&norm) {
                                Some(folder)
                            } else {
                                None
                            }
                        })
                });
                if let Some(matched_slug) = matched_slug {
                    let code_only = strip_ts_js_comments_preserving_strings(content);
                    if !code_only.contains("fetch(") && !code_only.contains("axios.") {
                        return Err(format!(
                            "Custom data hook `{}` does NOT fetch live data from `/api/{}` (no `fetch(` or `axios.` call found). Never stub a data hook with `// Replace with actual API call` or local mock state only — fetch from `/api/{}` inside `useEffect`, and accept either `{{ fallbackData = [] }}` or an optional fallback array safely.",
                            file_path, matched_slug, matched_slug
                        ));
                    }
                }
            }
        }
    }

    let is_api_route = (path_lower.contains("/api/") || path_lower.starts_with("api/"))
        && (path_lower.ends_with("/route.ts")
            || path_lower.ends_with("/route.js")
            || path_lower == "route.ts"
            || path_lower == "route.js");

    // Next.js App Router route.ts contract: NEVER `export default` (fails `next build` with TS2344/TS2559);
    // MUST export named HTTP handler(s) (`GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`).
    // Specifically, `api/register/route.ts` MUST export `POST` (not a NextAuth handler).
    if is_api_route {
        let has_export_default = regex::Regex::new(r"(?m)^\s*export\s+default\b")
            .map(|re| re.is_match(content))
            .unwrap_or(false);
        let has_named_http_export = regex::Regex::new(
            r"(?m)^\s*export\s+(?:(?:async\s+)?function|const|let|var)\s+(?:GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\b|^\s*export\s*\{[^}]*\b(?:GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\b",
        )
        .map(|re| re.is_match(content))
        .unwrap_or(false);
        if has_export_default || !has_named_http_export {
            return Err(
                "Next.js App Router API route (`route.ts`) MUST NOT use `export default` (causes fatal `next build` TS2344/TS2559 error). Export named HTTP verb handlers instead (`export async function GET/POST/PUT/PATCH/DELETE(req: NextRequest)`)."
                    .to_string(),
            );
        }
        if path_lower.ends_with("/api/register/route.ts") || path_lower.ends_with("/api/register/route.js") {
            let has_post_export = regex::Regex::new(
                r"(?m)^\s*export\s+(?:(?:async\s+)?function|const|let|var)\s+POST\b|^\s*export\s*\{[^}]*\bPOST\b",
            )
            .map(|re| re.is_match(content))
            .unwrap_or(false);
            if !has_post_export || content.contains("NextAuth(") {
                return Err(
                    "`api/register/route.ts` MUST export `export async function POST(req: NextRequest)` that validates email/password, hashes password with `bcryptjs`, and creates the user via `prisma.user.create` — NEVER put `NextAuth(...)` inside `api/register/route.ts`."
                        .to_string(),
                );
            }
        }
    }

    let trimmed = content.trim_start();
    let is_client_file = trimmed.starts_with("\"use client\"")
        || trimmed.starts_with("'use client'")
        || trimmed.lines().take(5).any(|l| {
            let t = l.trim();
            t == "\"use client\";" || t == "\"use client\"" || t == "'use client';" || t == "'use client'"
        });
    let is_hook_file = (path_lower.contains("/hooks/") || path_lower.starts_with("hooks/")) && !path_lower.contains("/api/");

    // 1-hop Client -> Server Prisma boundary guard (prevents `"use client"` components from importing
    // server DB helpers like `src/shared/database.js` that import `@/lib/prisma` or `@prisma/client`).
    if (is_client_file || is_hook_file) && !is_api_route {
        if let Ok(imp_re) = regex::Regex::new(r#"(?m)^[ \t]*import\s+([^;\n]*?)\bfrom\s+['"]([^'"]+)['"]"#) {
            let file_dir = proj_dir.join(file_path).parent().map(|p| p.to_path_buf()).unwrap_or_else(|| proj_dir.to_path_buf());
            for cap in imp_re.captures_iter(content) {
                let clause = cap.get(1).map_or("", |m| m.as_str()).trim();
                if clause.starts_with("type ") || clause.starts_with("type{") {
                    continue;
                }
                let spec = cap.get(2).map_or("", |m| m.as_str()).trim();
                let candidate_base = if let Some(rest) = spec.strip_prefix("@/") {
                    proj_dir.join("src").join(rest)
                } else if spec.starts_with("./") || spec.starts_with("../") {
                    file_dir.join(spec)
                } else {
                    continue;
                };
                let resolved_target = [
                    candidate_base.clone(),
                    candidate_base.with_extension("ts"),
                    candidate_base.with_extension("tsx"),
                    candidate_base.with_extension("js"),
                    candidate_base.with_extension("jsx"),
                    candidate_base.join("index.ts"),
                    candidate_base.join("index.js"),
                ]
                .into_iter()
                .find(|p| p.is_file());
                if let Some(target_path) = resolved_target {
                    if let Ok(target_src) = std::fs::read_to_string(&target_path) {
                        let imports_server_prisma = target_src.contains("from '@/lib/prisma'")
                            || target_src.contains("from \"@/lib/prisma\"")
                            || target_src.contains("require('@/lib/prisma')")
                            || (target_src.contains("from '@prisma/client'") && !target_src.contains("import type"));
                        if imports_server_prisma {
                            return Err(format!(
                                "Client Component / hook must NOT import server-only database module '{}' (which imports Prisma). Fetch data via `fetch('/api/...')` instead.",
                                spec
                            ));
                        }
                    }
                }
            }
        }
    }
    let uses_server_prisma = !is_client_file
        && !is_hook_file
        && (content.contains("prisma.")
            || content.contains("@prisma/client")
            || content.contains("/lib/prisma"));

    if !is_api_route && !uses_server_prisma {
        return Ok(());
    }

    let clean_code = strip_ts_js_comments_preserving_strings(content);

    // 1. Validate Prisma delegates and Enum references against actual prisma/schema.prisma on disk
    let schema_path = [
        proj_dir.join("prisma/schema.prisma"),
        proj_dir.join("schema.prisma"),
    ]
    .into_iter()
    .find(|p| p.is_file());

    if let Some(sp) = schema_path {
        if let Ok(prisma_src) = std::fs::read_to_string(&sp) {
            let contract = extract_prisma_schema_contract(&prisma_src);
            if let Some(models_obj) = contract.get("models").and_then(|m| m.as_object()) {
                if !models_obj.is_empty() {
                    let valid_delegates: Vec<String> = models_obj
                        .keys()
                        .map(|m| model_to_prisma_delegate(m))
                        .collect();

                    if let Ok(del_re) = regex::Regex::new(
                        r"\bprisma\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*(findMany|findUnique|findFirst|findUniqueOrThrow|findFirstOrThrow|create|createMany|update|updateMany|upsert|delete|deleteMany|count|aggregate|groupBy)\s*\(",
                    ) {
                        for cap in del_re.captures_iter(&clean_code) {
                            if let Some(del_m) = cap.get(1) {
                                let del_name = del_m.as_str();
                                if !del_name.starts_with('$') && !valid_delegates.iter().any(|vd| vd == del_name) {
                                    return Err(format!(
                                        "Invalid Prisma delegate `prisma.{}` in {}: model does not exist in prisma/schema.prisma (declared delegates: {}).",
                                        del_name,
                                        file_path,
                                        valid_delegates.join(", ")
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            if let Some(enums_obj) = contract.get("enums").and_then(|e| e.as_object()) {
                for enum_name in enums_obj.keys() {
                    let prisma_ns_pat = format!(r"\bPrisma\s*\.\s*{}\b", regex::escape(enum_name));
                    if regex::Regex::new(&prisma_ns_pat).ok().map_or(false, |re| re.is_match(&clean_code)) {
                        return Err(format!(
                            "Invalid Prisma v5 enum reference `Prisma.{}` in {}: import `{}` directly from '@prisma/client' instead of `Prisma.{}`.",
                            enum_name, file_path, enum_name, enum_name
                        ));
                    }

                    let usage_pat = format!(r"\b{}\.[A-Z][A-Z0-9_]*\b", regex::escape(enum_name));
                    let used = regex::Regex::new(&usage_pat)
                        .ok()
                        .map_or(false, |re| re.is_match(&clean_code));
                    if used {
                        let decl_pat = format!(
                            r#"(?s)(?:\bimport\s+(?:type\s+)?(?:\{{[^}}]*\b{}\b[^}}]*\}}|{}\b)|\b(?:enum|const|let|var|type|interface)\s+{}\b)"#,
                            regex::escape(enum_name),
                            regex::escape(enum_name),
                            regex::escape(enum_name)
                        );
                        let declared_or_imported = regex::Regex::new(&decl_pat)
                            .ok()
                            .map_or(false, |re| re.is_match(&clean_code));
                        if !declared_or_imported {
                            return Err(format!(
                                "Prisma enum `{}` is referenced in {} without importing it from '@prisma/client' or declaring it.",
                                enum_name, file_path
                            ));
                        }
                    }
                }

                // Reject fabricated `Prisma.<UnknownEnum>.<UPPER_MEMBER>` namespace lookups
                if let Ok(phantom_ns_re) = regex::Regex::new(r"\bPrisma\s*\.\s*([A-Z][A-Za-z0-9_]*)\s*\.\s*([A-Z][A-Z0-9_]+)\b") {
                    for cap in phantom_ns_re.captures_iter(&clean_code) {
                        if let (Some(ns_m), Some(mem_m)) = (cap.get(1), cap.get(2)) {
                            let ns_name = ns_m.as_str();
                            let mem_name = mem_m.as_str();
                            let declared_list: Vec<&str> = enums_obj.keys().map(|s| s.as_str()).collect();
                            return Err(format!(
                                "Invalid Prisma namespace enum `Prisma.{}.{}` in {}. In Prisma v5+, enums are imported directly from '@prisma/client' (declared enums: {}).",
                                ns_name,
                                mem_name,
                                file_path,
                                if declared_list.is_empty() { "none".to_string() } else { declared_list.join(", ") }
                            ));
                        }
                    }
                }
            }
        }
    }

    if !is_api_route {
        return Ok(());
    }

    // 2. Validate URLSearchParams property access (`searchParams.id` instead of `searchParams.get('id')`)
    let uses_url_search_params = (clean_code.contains("new URL(")
        || clean_code.contains(".searchParams")
        || clean_code.contains("URLSearchParams"))
        && !clean_code.contains("searchParams: {")
        && !clean_code.contains("searchParams:{");
    if uses_url_search_params {
        const VALID_SEARCH_PARAMS_PROPS: &[&str] = &[
            "get",
            "getAll",
            "has",
            "set",
            "append",
            "delete",
            "keys",
            "values",
            "entries",
            "forEach",
            "sort",
            "toString",
            "size",
            "valueOf",
            "constructor",
            "hasOwnProperty",
        ];
        if let Ok(sp_re) = regex::Regex::new(r"\bsearchParams\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)") {
            for cap in sp_re.captures_iter(&clean_code) {
                if let Some(prop_m) = cap.get(1) {
                    let prop = prop_m.as_str();
                    if !VALID_SEARCH_PARAMS_PROPS.contains(&prop) {
                        return Err(format!(
                            "Invalid URLSearchParams access `searchParams.{}` in {}: use `searchParams.get('{}')` instead.",
                            prop, file_path, prop
                        ));
                    }
                }
            }
        }
    }

    // 3. Detect double req.json() read or `try`-scoped `body` referenced in paired `catch`
    if let Ok(try_re) = regex::Regex::new(r"\btry\s*\{") {
        let code_chars: Vec<char> = clean_code.chars().collect();
        let req_json_re = regex::Regex::new(r"\b(?:req|request)\s*\.\s*json\s*\(").unwrap();
        let body_decl_re = regex::Regex::new(
            r"\b(?:const|let|var)\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?::[^=\n]+)?=\s*(?:await\s+)?(?:req|request)\s*\.\s*json\s*\(",
        )
        .unwrap();

        for m in try_re.find_iter(&clean_code) {
            let try_open_char_idx = clean_code[..m.end() - 1].chars().count();
            let Some(try_close_char_idx) = find_matching_brace_end(&code_chars, try_open_char_idx) else {
                continue;
            };
            let try_body: String = code_chars[try_open_char_idx + 1..try_close_char_idx].iter().collect();

            // Check immediately following `catch (...) { ... }`
            let mut k = try_close_char_idx + 1;
            while k < code_chars.len() && code_chars[k].is_whitespace() {
                k += 1;
            }
            let after_try: String = code_chars[k..].iter().collect();
            let catch_re = regex::Regex::new(r"^catch\s*(?:\([^)]*\))?\s*\{").unwrap();
            let Some(catch_m) = catch_re.find(&after_try) else {
                continue;
            };
            let catch_open_char_idx = k + after_try[..catch_m.end() - 1].chars().count();
            let Some(catch_close_char_idx) = find_matching_brace_end(&code_chars, catch_open_char_idx) else {
                continue;
            };
            let catch_body: String = code_chars[catch_open_char_idx + 1..catch_close_char_idx].iter().collect();

            if req_json_re.is_match(&try_body) && req_json_re.is_match(&catch_body) {
                return Err(format!(
                    "Invalid request body handling in {}: `request.json()` is called in both `try` and `catch` (stream already consumed). Parse body before `try` if needed in fallback.",
                    file_path
                ));
            }

            for cap in body_decl_re.captures_iter(&try_body) {
                if let Some(v_m) = cap.get(1) {
                    let var_name = v_m.as_str();
                    // Check if catch redeclares it
                    let redecl_pat = format!(r"\b(?:const|let|var)\s+{}\b", regex::escape(var_name));
                    let redeclared_in_catch = regex::Regex::new(&redecl_pat)
                        .ok()
                        .map_or(false, |re| re.is_match(&catch_body));
                    if redeclared_in_catch {
                        continue;
                    }
                    // Check standalone reference in catch_body (not preceded by `.` or `:` property key)
                    let ref_pat = format!(r"\b{}\b", regex::escape(var_name));
                    if let Ok(ref_re) = regex::Regex::new(&ref_pat) {
                        for r_m in ref_re.find_iter(&catch_body) {
                            let prev_ch = catch_body[..r_m.start()].trim_end().chars().next_back();
                            if prev_ch != Some('.') {
                                return Err(format!(
                                    "Out-of-scope variable `{}` in {}: declared inside `try` and referenced inside `catch` (causes TS2304). Hoist declaration before `try`.",
                                    var_name, file_path
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

pub async fn validate_file_with_abstract_rules(
    file_path: &str,
    content: &str,
    _model_id: &str,
) -> Result<(), String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("Generated file content is empty.".to_string());
    }

    let path_lower = file_path.replace('\\', "/").to_lowercase();
    let is_code_file = path_lower.ends_with(".ts")
        || path_lower.ends_with(".tsx")
        || path_lower.ends_with(".js")
        || path_lower.ends_with(".jsx");
    let is_css_file = path_lower.ends_with(".css") || path_lower.ends_with(".scss");
    let is_prisma_file = path_lower.ends_with(".prisma");

    // 1. Reject residual markdown fences or prose explanations outside JSON/Markdown
    if (is_code_file || is_css_file || is_prisma_file) && trimmed.starts_with("```") {
        return Err("File contains raw markdown code fences instead of pure source code.".to_string());
    }

    if is_code_file || is_css_file {
        let lower_sample = trimmed.chars().take(1500).collect::<String>().to_lowercase();
        let has_prose_leak = trimmed.contains("The error indicates")
            || trimmed.contains("Here is the corrected")
            || trimmed.contains("To fix this")
            || (lower_sample.contains("1. ensure") && lower_sample.contains("2. "));
        if has_prose_leak {
            return Err("Output contains explanatory prose or numbered steps mixed into code.".to_string());
        }
    }

    // 2. Repeating CSS block loop, stray `}`, & invalid @apply CSS function check
    if is_css_file {
        let deduped = crate::sanitizer::deduplicate_repeated_css_blocks(trimmed);
        if trimmed.len() > 256 && deduped.len() * 2 < trimmed.len() {
            return Err("CSS file contains repeating duplicate rule blocks (generation loop).".to_string());
        }
        let mut css_depth: isize = 0;
        for ch in trimmed.chars() {
            if ch == '{' {
                css_depth += 1;
            } else if ch == '}' {
                css_depth -= 1;
                if css_depth < 0 {
                    return Err("CSS file contains an unexpected unmatched closing brace `}`.".to_string());
                }
            }
        }
        if css_depth > 0 {
            return Err(format!("CSS file has {} unclosed '{{' block(s).", css_depth));
        }
        if let Ok(bad_apply_re) = regex::Regex::new(r"(?im)@apply\s+[^;\n{}]*\b(?:translate[XYZ3d]*|scale[XYZ3d]*|rotate[XYZ3d]*|skew[XY]?|matrix(?:3d)?|perspective)\s*\(") {
            if bad_apply_re.is_match(trimmed) {
                return Err("CSS `@apply` cannot take raw CSS transform functions like `translateX(100%)`. Use native CSS `transform: translateX(100%);` or Tailwind utility classes (`translate-x-full`).".to_string());
            }
        }
        return Ok(());
    }

    if !is_code_file {
        return Ok(());
    }

    let is_app_route = crate::sanitizer::is_app_router_route_file(file_path);

    // 3. Domain model isolation: never instantiate PrismaClient or import @/lib/prisma in src/models/*
    if !is_app_route && (path_lower.contains("/models/") || path_lower.starts_with("models/")) && !path_lower.contains("/api/") {
        if trimmed.contains("new PrismaClient") || trimmed.contains("@/lib/prisma") {
            return Err("Files under src/models/ must define pure TypeScript types/interfaces ONLY. Do NOT import @/lib/prisma or instantiate new PrismaClient().".to_string());
        }
        if (trimmed.contains("'@prisma/client'") || trimmed.contains("\"@prisma/client\""))
            && !trimmed.contains("import type")
        {
            return Err("Files under src/models/ must NOT import runtime symbols from '@prisma/client'. Use pure TypeScript interfaces.".to_string());
        }
    }

    // 4. Next.js Edge Middleware validation
    if path_lower.ends_with("middleware.ts") || path_lower.ends_with("middleware.js") {
        if trimmed.contains("'express'") || trimmed.contains("\"express\"") || trimmed.contains("NextFunction") {
            return Err("Next.js middleware must use NextRequest/NextResponse from 'next/server', never Express.".to_string());
        }
        let has_valid_export = trimmed.contains("export function middleware")
            || trimmed.contains("export async function middleware")
            || trimmed.contains("export default")
            || trimmed.contains("withAuth");
        if !has_valid_export {
            return Err("Next.js middleware must export function `middleware` or default middleware.".to_string());
        }
        // Reject unnamed glob wildcards like '/dashboard/*' or '/**' (path-to-regexp crashes at runtime)
        if let Ok(bad_glob_re) = regex::Regex::new(r#"['"][^'"]*?/(\*\*|\*)['"]"#) {
            if let Some(m) = bad_glob_re.find(trimmed) {
                let lit = m.as_str();
                if !lit.contains("((") && !lit.contains(":path*") {
                    return Err(format!(
                        "Next.js middleware `config.matcher` entry {} uses invalid glob wildcard syntax (`/*`). Use named catch-all `/:path*` or regex negative lookahead `/((?!api|_next|_vercel|.*\\..*).*)'`.",
                        lit
                    ));
                }
            }
        }
    }

    // 5. Client component & hook boundary validation
    let is_client_file = trimmed.starts_with("\"use client\"")
        || trimmed.starts_with("'use client'")
        || trimmed.lines().take(5).any(|l| {
            let t = l.trim();
            t == "\"use client\";" || t == "\"use client\"" || t == "'use client';" || t == "'use client'"
        });
    let is_hook_file = !is_app_route && (path_lower.contains("/hooks/") || path_lower.starts_with("hooks/")) && !path_lower.contains("/api/");
    let is_route_handler = path_lower.ends_with("route.ts") || path_lower.ends_with("route.js");
    if (is_client_file || is_hook_file) && !is_route_handler {
        if is_client_file && trimmed.contains("export default async function") {
            return Err("Client Component ('use client') cannot be declared as `export default async function`.".to_string());
        }
        if trimmed.contains("new PrismaClient") {
            return Err("Client Component / hook must NOT instantiate PrismaClient.".to_string());
        }
        let clean_client_code = strip_ts_js_comments_preserving_strings(trimmed);
        if let Ok(client_prisma_re) = regex::Regex::new(
            r"\bprisma\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*(findMany|findUnique|findFirst|findUniqueOrThrow|findFirstOrThrow|create|createMany|update|updateMany|upsert|delete|deleteMany|count|aggregate|groupBy)\s*\(",
        ) {
            if let Some(cap) = client_prisma_re.captures(&clean_client_code) {
                let del_name = cap.get(1).map_or("model", |m| m.as_str());
                return Err(format!(
                    "Client Component / hook must NOT call `prisma.{}` directly; fetch from '/api/...' endpoints instead.",
                    del_name
                ));
            }
        }
        let raw_lines: Vec<&str> = trimmed.lines().collect();
        let mut idx_l = 0usize;
        while idx_l < raw_lines.len() {
            let t = raw_lines[idx_l].trim();
            if t.starts_with("import ") || t.starts_with("import{") {
                let mut end_l = idx_l;
                let mut stmt = raw_lines[idx_l].to_string();
                let is_side_effect = t.starts_with("import '") || t.starts_with("import \"");
                if !is_side_effect {
                    while !stmt.contains(" from ") && !stmt.contains("from'") && !stmt.contains("from\"") && !stmt.trim_end().ends_with(';') && end_l + 1 < raw_lines.len() {
                        end_l += 1;
                        stmt.push('\n');
                        stmt.push_str(raw_lines[end_l]);
                    }
                }
                let flat = stmt.replace('\n', " ");
                let flat_trim = flat.trim();
                let is_explicit_type = flat_trim.starts_with("import type ") || flat_trim.starts_with("import type{");
                let is_inline_all_types = if !is_explicit_type && flat_trim.contains('{') && flat_trim.contains('}') {
                    if let (Some(ob), Some(cb)) = (flat_trim.find('{'), flat_trim.find('}')) {
                        if ob < cb {
                            let inner = &flat_trim[ob + 1..cb];
                            let items: Vec<&str> = inner.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                            !items.is_empty() && items.iter().all(|it| it.starts_with("type "))
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };
                let is_type_only = is_explicit_type || is_inline_all_types;
                if !is_type_only {
                    if let Some(spec) = crate::sanitizer::extract_import_specifier(flat_trim) {
                        let s_low = spec.to_lowercase();
                        let is_server_mod = s_low == "@prisma/client"
                            || s_low == "@/lib/prisma"
                            || s_low == "~/lib/prisma"
                            || s_low.ends_with("/lib/prisma");
                        let is_api_route_import = s_low.starts_with("@/app/api/")
                            || s_low.starts_with("~/app/api/")
                            || s_low.starts_with("src/app/api/")
                            || s_low.starts_with("app/api/")
                            || (s_low.contains("/api/")
                                && (s_low.ends_with("/route")
                                    || s_low.ends_with("/route.ts")
                                    || s_low.ends_with("/route.js")));
                        if is_server_mod {
                            return Err("Client Component / hook must NOT import @/lib/prisma or runtime symbols from @prisma/client.".to_string());
                        }
                        if is_api_route_import {
                            return Err("Client Component / hook must NOT import Next.js API route handlers (/api/**/route); call fetch('/api/...') instead.".to_string());
                        }
                    }
                }
                idx_l = end_l + 1;
                continue;
            }
            idx_l += 1;
        }
    }

    // 5b. App Router route boundary: forbid importing App Router page/layout route modules from any non-test TS/JS file
    let is_test_file = path_lower.contains(".test.")
        || path_lower.contains(".spec.")
        || path_lower.contains("__tests__");
    if !is_test_file {
        let is_app_router_route_import_spec = |spec: &str| -> bool {
            let raw = spec.split(['?', '#']).next().unwrap_or(spec).trim().replace('\\', "/");
            let s_low = raw.to_lowercase();
            let resolved_opt = if let Some(sub) = s_low.strip_prefix("@/app/") {
                Some(format!("src/app/{}", sub))
            } else if let Some(sub) = s_low.strip_prefix("~/app/") {
                Some(format!("src/app/{}", sub))
            } else if s_low.starts_with("src/app/") || s_low.starts_with("app/") {
                Some(s_low.clone())
            } else if s_low.starts_with("./") || s_low.starts_with("../") {
                let norm_cur = path_lower.trim_start_matches("./");
                let parent = std::path::Path::new(norm_cur).parent().unwrap_or_else(|| std::path::Path::new(""));
                let joined = parent.join(&s_low);
                let mut parts: Vec<String> = Vec::new();
                for comp in joined.components() {
                    match comp {
                        std::path::Component::Normal(c) => parts.push(c.to_string_lossy().to_string()),
                        std::path::Component::ParentDir => {
                            parts.pop();
                        }
                        _ => {}
                    }
                }
                let joined_str = parts.join("/");
                if joined_str.starts_with("src/app/") || joined_str.starts_with("app/") {
                    Some(joined_str)
                } else {
                    None
                }
            } else {
                None
            };
            let Some(resolved) = resolved_opt else {
                return false;
            };
            let last_seg = resolved.rsplit('/').next().unwrap_or("");
            let stem = last_seg
                .strip_suffix(".tsx")
                .or_else(|| last_seg.strip_suffix(".ts"))
                .or_else(|| last_seg.strip_suffix(".jsx"))
                .or_else(|| last_seg.strip_suffix(".js"))
                .unwrap_or(last_seg);
            matches!(
                stem,
                "page" | "layout" | "loading" | "error" | "not-found" | "template" | "default" | "global-error" | "route"
            )
        };

        let raw_lines: Vec<&str> = trimmed.lines().collect();
        let mut idx_l = 0usize;
        while idx_l < raw_lines.len() {
            let t = raw_lines[idx_l].trim();
            if t.starts_with("import ") || t.starts_with("import{") || (t.starts_with("export ") && t.contains(" from ")) {
                let mut end_l = idx_l;
                let mut stmt = raw_lines[idx_l].to_string();
                let is_side_effect = t.starts_with("import '") || t.starts_with("import \"");
                if !is_side_effect {
                    while !stmt.contains(" from ") && !stmt.contains("from'") && !stmt.contains("from\"") && !stmt.trim_end().ends_with(';') && end_l + 1 < raw_lines.len() {
                        end_l += 1;
                        stmt.push('\n');
                        stmt.push_str(raw_lines[end_l]);
                    }
                }
                let flat = stmt.replace('\n', " ");
                if let Some(spec) = crate::sanitizer::extract_import_specifier(flat.trim()) {
                    if is_app_router_route_import_spec(&spec) {
                        return Err(format!(
                            "Forbidden import from Next.js App Router route module `{}`. Move shared types/components into `src/types/` or `src/components/` and import from there.",
                            spec
                        ));
                    }
                }
                idx_l = end_l + 1;
                continue;
            }
            idx_l += 1;
        }
    }

    // 5c. App Router page/layout/error/loading files MUST export a default React Component
    if is_app_route && !is_route_handler {
        let uncommented = strip_ts_js_comments_preserving_strings(trimmed);
        let has_default_export = regex::Regex::new(r"(?m)(?:^\s*|\b)export\s+default\b")
            .map(|re| re.is_match(&uncommented))
            .unwrap_or_else(|_| uncommented.contains("export default"))
            || regex::Regex::new(r"(?m)^\s*export\s*\{[^}]*\bdefault\b")
                .map(|re| re.is_match(&uncommented))
                .unwrap_or(false);
        if !has_default_export {
            return Err(format!(
                "Next.js App Router route `{}` MUST export a default React Component (`export default function ...`). Never put standalone interfaces/types/logic without a default component export; move shared types into `src/types/`.",
                file_path
            ));
        }
        if let Ok(re_non_comp_default) = regex::Regex::new(
            r#"(?m)^\s*export\s+default\s*(\{|\[|null\b|undefined\b|true\b|false\b|['"`\d])"#,
        ) {
            if re_non_comp_default.is_match(&uncommented) {
                return Err(format!(
                    "Next.js App Router route `{}` default export must be a React Component function/class, not a plain object, array, or literal.",
                    file_path
                ));
            }
        }
        let is_layout_route = path_lower == "layout.tsx"
            || path_lower == "layout.jsx"
            || path_lower.ends_with("/layout.tsx")
            || path_lower.ends_with("/layout.jsx");
        if is_layout_route {
            let has_children = if let Ok(r) = regex::Regex::new(r"\{\s*children\s*\}") {
                r.find_iter(&uncommented).any(|m| {
                    let next_ch = uncommented[m.end()..].chars().find(|c| !c.is_whitespace());
                    !matches!(next_ch, Some(':') | Some(',') | Some('=') | Some(')'))
                })
            } else {
                uncommented.contains("{children}")
            };
            if !has_children {
                return Err(format!(
                    "Next.js App Router layout `{}` MUST render `{{children}}` inside its JSX layout wrapper (`<main>{{children}}</main>`).",
                    file_path
                ));
            }
            if (path_lower == "src/app/layout.tsx"
                || path_lower == "src/app/layout.jsx"
                || path_lower == "app/layout.tsx"
                || path_lower == "app/layout.jsx"
                || path_lower == "layout.tsx"
                || path_lower == "layout.jsx")
                && (uncommented.to_lowercase().contains("<table")
                    || uncommented.contains("from '@/hooks/")
                    || uncommented.contains("from \"@/hooks/"))
            {
                return Err(format!(
                    "RootLayout `{}` must contain ONLY global shell (Navbar/Footer/Providers/`{{children}}`) — NEVER embed `<table>`, page dashboards, or domain data hooks (`@/hooks/*`) inside RootLayout.",
                    file_path
                ));
            }
        }
    }

    // 5d. Reject unimplemented JSX placeholder/TODO comments on UI routes & components so the LLM renders real JSX
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !is_route_handler {
        if let Ok(re_empty_jsx_comment) = regex::Regex::new(
            r"(?s)\b[A-Za-z_$][A-Za-z0-9_$]*\s*=\s*\{\s*/\*[^*]*\*+(?:[^/*][^*]*\*+)*/\s*\}",
        ) {
            if let Some(m) = re_empty_jsx_comment.find(trimmed) {
                return Err(format!(
                    "UI file `{}` contains an empty comment-only JSX attribute (`{}`), which causes TS17000 / SWC syntax errors. Replace it with a real JavaScript expression, state variable, or array/object value.",
                    file_path,
                    m.as_str().trim()
                ));
            }
        }
        if let Ok(re_jsx_stub) = regex::Regex::new(
            r"(?i)\{/\*\s*(?:(?:TODO|FIXME|TBD)\b[^*]*|(?:Render|Insert|Add|Include|Implement|Place|Display|Show|Put)\s+[^*\n]{2,80}\bhere\b[^*]*|[A-Za-z0-9 _/\-]{2,60}\bhere\b\s*|Placeholder\s+for\b[^*]*|(?:[A-Za-z0-9_-]+\s+){0,3}(?:Form|Modal|Dialog|Drawer|Table|Chart|List|Card|Section|Panel|Body|Fields?)\s+(?:content|body|fields?|controls?|inputs?)\s*)\*/\}",
        ) {
            if let Some(m) = re_jsx_stub.find(trimmed) {
                return Err(format!(
                    "UI file `{}` contains an unimplemented JSX placeholder comment (`{}`). Replace every placeholder comment with real rendered JSX/components and live interactive state.",
                    file_path,
                    m.as_str().trim()
                ));
            }
        }
        if let Ok(re_line_stub) = regex::Regex::new(
            r"(?im)//\s*(?:Modal|Drawer|Dialog|Form|Table|Chart)(?:\s*/\s*(?:Modal|Drawer|Dialog|Form))?\s+for\s+[^\n]{2,60}\s+goes\s+here\b",
        ) {
            if let Some(m) = re_line_stub.find(trimmed) {
                return Err(format!(
                    "UI file `{}` contains an unimplemented placeholder comment (`{}`). Implement real JSX state/components instead of leaving a placeholder comment.",
                    file_path,
                    m.as_str().trim()
                ));
            }
        }
        // Reject literal wireframe placeholder boxes (e.g. `<div>GuestListTable</div>`, `<section>InteractiveRoomByDayTimeline</section>`)
        if (path_lower.starts_with("src/app/") || path_lower.starts_with("app/"))
            && (path_lower.ends_with("/page.tsx") || path_lower.ends_with("/page.jsx"))
            && !path_lower.contains("/login/")
            && !path_lower.contains("/register/")
        {
            if let Ok(re_wireframe) = regex::Regex::new(r">([A-Z][a-z0-9]+(?:[A-Z][a-z0-9]+)+)<") {
                let wf_hits: Vec<String> = re_wireframe
                    .captures_iter(trimmed)
                    .map(|c| c[1].to_string())
                    .filter(|s| {
                        let low = s.to_lowercase();
                        low.ends_with("table")
                            || low.ends_with("timeline")
                            || low.ends_with("menu")
                            || low.ends_with("header")
                            || low.ends_with("widget")
                            || low.ends_with("board")
                            || low.ends_with("chart")
                            || low.ends_with("list")
                            || low.ends_with("panel")
                    })
                    .collect();
                if wf_hits.len() >= 2 && !trimmed.contains(".map(") {
                    return Err(format!(
                        "UI page `{}` renders literal wireframe placeholder box labels ({}) instead of real UI markup or `.map(...)` data rows. Render real tables/cards over fetched API data or import and mount actual JSX components `<{} />`.",
                        file_path,
                        wf_hits.join(", "),
                        wf_hits[0]
                    ));
                }
            }
            if path_lower == "src/app/page.tsx" || path_lower == "app/page.tsx" {
                let low = trimmed.to_lowercase();
                let dummy_hits = ["step one", "item one", "feature one", "question one?", "kpi1", "price: $99"]
                    .iter()
                    .filter(|m| low.contains(*m))
                    .count();
                if dummy_hits >= 2 {
                    return Err(format!(
                        "Landing page `{}` contains generic placeholder text (`Step One` / `Feature One` / `Question One?` / `kpi1`). Replace all placeholders with rich domain-authentic copy, styled pricing cards, and an interactive FAQ accordion.",
                        file_path
                    ));
                }
            }
        }
        // Reject dead Edit/Delete buttons that lack both an `onClick`/`type="submit"` handler and a wrapping `<Link>/<a>`
        let code_no_comments = strip_ts_js_comments_preserving_strings(trimmed);
        if let Ok(re_dead_btn) = regex::Regex::new(r"(?is)<button\b([^>]*)>\s*(Edit|Delete)\s*</button>") {
            for cap in re_dead_btn.captures_iter(&code_no_comments) {
                let m = cap.get(0).unwrap();
                let attrs_low = cap[1].to_ascii_lowercase();
                if attrs_low.contains("onclick")
                    || attrs_low.contains("type=\"submit\"")
                    || attrs_low.contains("type='submit'")
                {
                    continue;
                }
                let win_start = m.start().saturating_sub(140);
                let prefix = &code_no_comments[win_start..m.start()];
                let in_link = prefix
                    .rfind("<Link")
                    .map_or(false, |pos| prefix[pos..].rfind("</Link>").is_none())
                    || prefix
                        .rfind("<a")
                        .map_or(false, |pos| prefix[pos..].rfind("</a>").is_none());
                if !in_link {
                    let label = &cap[2];
                    return Err(format!(
                        "UI file `{}` renders a non-functional `<button>{}</button>` without an `onClick` handler or wrapping `<Link href={{...}}>`. Wire every `{}` control either to `<Link href={{`/<resource>/${{item.id}}/edit`}}>` or a working `onClick` handler calling `PATCH`/`PUT`/`DELETE /api/<resource>/${{item.id}}`.",
                        file_path, label, label
                    ));
                }
            }
        }
    }

    // 5e. Recharts series components MUST be wrapped in a matching Recharts *Chart container + ResponsiveContainer
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx"))
        && !is_route_handler
        && (trimmed.contains("from 'recharts'") || trimmed.contains("from \"recharts\"") || trimmed.contains("<Recharts"))
    {
        if trimmed.contains("<Recharts") {
            return Err(format!(
                "Chart file `{}` uses non-existent JSX tag `<Recharts>`. Use real Recharts chart primitives (`<BarChart>`, `<LineChart>`, `<AreaChart>`, `<PieChart>`) inside `<ResponsiveContainer width=\"100%\" height=\"100%\">`.",
                file_path
            ));
        }
        if let Ok(re_series) = regex::Regex::new(r"<(?:Line|Bar|Area|Pie|Radar|Scatter)\b") {
            let has_container = [
                "<LineChart",
                "<BarChart",
                "<AreaChart",
                "<PieChart",
                "<ComposedChart",
                "<RadarChart",
                "<ScatterChart",
            ]
            .iter()
            .any(|tag| trimmed.contains(tag));
            if re_series.is_match(trimmed) && !has_container {
                return Err(format!(
                    "Chart file `{}` renders a Recharts series (`<Line>`/`<Bar>`/`<Area>`/`<Pie>`) without a Recharts chart container. Wrap it inside `<ResponsiveContainer width=\"100%\" height=\"100%\"><AreaChart|BarChart|LineChart data={{...}}>...</AreaChart></ResponsiveContainer>`.",
                    file_path
                ));
            }
            if has_container && !trimmed.contains("<ResponsiveContainer") {
                return Err(format!(
                    "Chart file `{}` renders a Recharts `*Chart` without `<ResponsiveContainer>`. Wrap every `*Chart` inside `<div className=\"h-72 w-full\"><ResponsiveContainer width=\"100%\" height=\"100%\">...</ResponsiveContainer></div>` so SSR and client layouts match without hydration mismatches or fixed-width overflow.",
                    file_path
                ));
            }
            if has_container && !re_series.is_match(trimmed) {
                return Err(format!(
                    "Chart file `{}` renders an empty Recharts `*Chart` container with no data series inside. Render at least one `<Bar>`, `<Line>`, `<Area>`, or `<Pie>` inside the `*Chart`.",
                    file_path
                ));
            }
        }
    }

    // 5e3. Tree-sitter AST syntax guard for TS/TSX/JS/JSX (catches missing `=` in JSX attributes, unclosed tags, etc. early)
    if path_lower.ends_with(".ts")
        || path_lower.ends_with(".tsx")
        || path_lower.ends_with(".js")
        || path_lower.ends_with(".jsx")
    {
        if let Some(tree) = crate::ast_engine::parse_source(file_path, trimmed) {
            if tree.root_node().has_error() {
                fn first_syntax_err_line(node: tree_sitter::Node) -> usize {
                    if node.is_error() || node.is_missing() {
                        return node.start_position().row + 1;
                    }
                    let mut c = node.walk();
                    for ch in node.children(&mut c) {
                        if ch.has_error() || ch.is_error() || ch.is_missing() {
                            return first_syntax_err_line(ch);
                        }
                    }
                    node.start_position().row + 1
                }
                let err_line = first_syntax_err_line(tree.root_node());
                return Err(format!(
                    "TypeScript/JSX syntax error in `{}` near line {}. Fix malformed JSX attributes (e.g. missing `=`), unclosed braces/tags, or invalid tokens.",
                    file_path, err_line
                ));
            }
        }
    }

    // 5f. Never mix React client hooks with direct `prisma.` database queries in UI files
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !is_route_handler {
        let code_only = strip_ts_js_comments_preserving_strings(trimmed);
        if code_only.contains("prisma.") {
            let uses_client_hooks = regex::Regex::new(
                r"\b(?:useState|useEffect|useQuery|useMutation|useRouter|usePathname|useSearchParams|useSession)\s*\(",
            )
            .map(|re| re.is_match(&code_only))
            .unwrap_or(false);
            if uses_client_hooks {
                return Err(format!(
                    "UI file `{}` calls React client hooks AND accesses `prisma.` directly. Client components/pages must NEVER call Prisma in the browser; fetch data from `/api/...` routes instead.",
                    file_path
                ));
            }
        }
    }

    // 5g. KPI / Metric / Stats / Summary components calling a domain data hook must compute real aggregates
    // (`.length`, `.filter(...)`, `.reduce(...)`) instead of blindly mapping raw rows as `{ label, value, trend }`.
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !is_route_handler {
        let stem = std::path::Path::new(&path_lower)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let is_kpi_component = stem.contains("kpi")
            || stem.contains("metric")
            || stem.contains("stat")
            || stem.contains("summary")
            || stem.contains("overview");
        if is_kpi_component || path_lower.contains("/dashboard/") {
            let code_only = strip_ts_js_comments_preserving_strings(trimmed);
            if regex::Regex::new(r"(?is)return\s*\(?\s*<[^>]+>\s*(?:No data available|No metrics available)\s*</")
                .map(|re| re.is_match(&code_only))
                .unwrap_or(false)
            {
                return Err(format!(
                    "Dashboard/KPI component `{}` returns a static 'No data available' placeholder when optional props are omitted. Provide computed/initial defaults or fetch live `/api/...` telemetry via `useEffect` so KPI cards and charts always render rich telemetry cleanly.",
                    file_path
                ));
            }
        }
        if is_kpi_component {
            let code_only = strip_ts_js_comments_preserving_strings(trimmed);
            const STD_HOOKS: &[&str] = &[
                "useState",
                "useEffect",
                "useMemo",
                "useCallback",
                "useRef",
                "useContext",
                "useReducer",
                "useId",
                "useTransition",
                "useDeferredValue",
                "useRouter",
                "usePathname",
                "useSearchParams",
                "useParams",
                "useSession",
                "useUserTier",
                "useForm",
                "useFieldArray",
                "useWatch",
                "useController",
                "useTheme",
                "useQuery",
                "useMutation",
            ];
            let calls_domain_hook = regex::Regex::new(r"\b(use[A-Z][A-Za-z0-9]*)\s*\(")
                .map(|re| {
                    re.captures_iter(&code_only).any(|cap| {
                        cap.get(1)
                            .map(|m| !STD_HOOKS.contains(&m.as_str()))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            let maps_raw_kpi_fields = code_only.contains(".map(")
                && code_only.contains(".label")
                && (code_only.contains(".value") || code_only.contains(".trend"));
            let computes_aggregate = code_only.contains(".length")
                || code_only.contains(".filter(")
                || code_only.contains(".reduce(");
            if calls_domain_hook && maps_raw_kpi_fields && !computes_aggregate {
                return Err(format!(
                    "KPI/Metric component `{}` calls a domain data hook and maps raw rows directly reading `.label`/`.value`/`.trend` without computing aggregates. Database records do NOT have `.label`/`.value`/`.trend` — compute real aggregate KPI cards (`Total`, status counts, averages via `.length`, `.filter(...).length`, `.reduce(...)`) from the hook's `data` array.",
                    file_path
                ));
            }
        }
    }

    // 5k. Reject undeclared `queryFn: <ident>` callbacks in TanStack React Query `useQuery(...)` calls (`TS2304`)
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx") || path_lower.ends_with(".ts"))
        && !is_route_handler
        && trimmed.contains("queryFn")
    {
        let code_only = strip_ts_js_comments_preserving_strings(trimmed);
        if let Ok(re_qf) = regex::Regex::new(r"\bqueryFn\s*:\s*([A-Za-z_$][A-Za-z0-9_$]*)\b") {
            for cap in re_qf.captures_iter(&code_only) {
                let Some(id_m) = cap.get(1) else { continue };
                let ident = id_m.as_str();
                if matches!(ident, "async" | "function" | "null" | "undefined" | "true" | "false") {
                    continue;
                }
                let next_ch = code_only[id_m.end()..].chars().find(|c| !c.is_whitespace());
                if matches!(next_ch, Some('(') | Some('.') | Some(':')) {
                    continue;
                }
                if !crate::sanitizer::is_ident_declared_or_imported(&code_only, ident) {
                    return Err(format!(
                        "UI file `{}` passes undeclared `queryFn: {}` to `useQuery`. Either import/declare `{}` or use an inline callback `queryFn: async () => {{ const res = await fetch('/api/...'); return res.ok ? res.json() : []; }}`.",
                        file_path, ident, ident
                    ));
                }
            }
        }
    }

    // 5i. Enforce React Rules of Hooks: no React hook call after an early conditional `return` in a component body
    if (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !is_route_handler {
        if let Some(tree) = crate::ast_engine::parse_source(file_path, trimmed) {
            const REACT_HOOKS: &[&str] = &[
                "useState",
                "useEffect",
                "useLayoutEffect",
                "useMemo",
                "useCallback",
                "useRef",
                "useContext",
                "useReducer",
            ];
            let subtree_has_jsx = |root: tree_sitter::Node| -> bool {
                let mut stack = vec![root];
                while let Some(n) = stack.pop() {
                    if matches!(
                        n.kind(),
                        "jsx_element" | "jsx_self_closing_element" | "jsx_fragment"
                    ) {
                        return true;
                    }
                    let mut c = n.walk();
                    for ch in n.named_children(&mut c) {
                        stack.push(ch);
                    }
                }
                false
            };
            let stmt_has_early_return = |stmt: tree_sitter::Node| -> bool {
                if stmt.kind() != "if_statement" {
                    return false;
                }
                let mut stack = vec![stmt];
                while let Some(n) = stack.pop() {
                    if n.kind() == "return_statement" {
                        return true;
                    }
                    if matches!(
                        n.kind(),
                        "arrow_function" | "function_expression" | "function_declaration" | "method_definition"
                    ) {
                        continue;
                    }
                    let mut c = n.walk();
                    for ch in n.named_children(&mut c) {
                        stack.push(ch);
                    }
                }
                false
            };
            let stmt_find_react_hook_call = |stmt: tree_sitter::Node| -> Option<String> {
                let mut stack = vec![stmt];
                while let Some(n) = stack.pop() {
                    if n != stmt
                        && matches!(
                            n.kind(),
                            "arrow_function"
                                | "function_expression"
                                | "function_declaration"
                                | "method_definition"
                        )
                    {
                        continue;
                    }
                    if n.kind() == "call_expression" {
                        if let Some(callee) = n
                            .child_by_field_name("function")
                            .or_else(|| n.named_child(0))
                        {
                            let callee_name = if callee.kind() == "identifier" {
                                trimmed.get(callee.start_byte()..callee.end_byte()).unwrap_or("")
                            } else if callee.kind() == "member_expression" {
                                callee
                                    .child_by_field_name("property")
                                    .and_then(|p| trimmed.get(p.start_byte()..p.end_byte()))
                                    .unwrap_or("")
                            } else {
                                ""
                            };
                            if REACT_HOOKS.contains(&callee_name) {
                                return Some(callee_name.to_string());
                            }
                        }
                    }
                    let mut c = n.walk();
                    for ch in n.named_children(&mut c) {
                        stack.push(ch);
                    }
                }
                None
            };

            let mut fn_stack = vec![tree.root_node()];
            while let Some(node) = fn_stack.pop() {
                if matches!(
                    node.kind(),
                    "function_declaration" | "arrow_function" | "function_expression"
                ) {
                    if let Some(body) = node.child_by_field_name("body") {
                        if body.kind() == "statement_block" && subtree_has_jsx(body) {
                            let mut seen_early_return = false;
                            let mut body_cursor = body.walk();
                            for stmt in body.named_children(&mut body_cursor) {
                                if stmt_has_early_return(stmt) {
                                    seen_early_return = true;
                                } else if seen_early_return {
                                    if let Some(hook_name) = stmt_find_react_hook_call(stmt) {
                                        return Err(format!(
                                            "React component in `{}` calls hook `{}` AFTER a conditional early `return` statement, which violates the Rules of Hooks and causes a runtime crash ('Rendered fewer/more hooks than expected'). Move ALL React hooks (`useState`, `useEffect`, `useMemo`, `useCallback`, `useRef`) to the top of the component before any `if (...) return` statements.",
                                            file_path, hook_name
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                let mut c = node.walk();
                for ch in node.named_children(&mut c) {
                    fn_stack.push(ch);
                }
            }
        }
    }

    // 6. globals.css restriction & bare imports check
    let is_layout = path_lower.ends_with("layout.tsx") || path_lower.ends_with("layout.jsx") || path_lower.ends_with("_app.tsx") || path_lower.ends_with("_app.jsx");
    if !is_layout && (trimmed.contains("globals.css'") || trimmed.contains("globals.css\"")) {
        return Err("Only root layout files may import globals.css.".to_string());
    }
    if trimmed.contains("from 'react-icons'") || trimmed.contains("from \"react-icons\"") {
        return Err("Never import from bare 'react-icons'; use a family subpath like 'react-icons/hi'.".to_string());
    }
    if regex::Regex::new(r#"from\s+['"]react-icons/[a-z0-9]+/[^'"]+['"]"#)
        .map(|re| re.is_match(trimmed))
        .unwrap_or(false)
    {
        return Err("Never import deep per-icon subpaths from 'react-icons/<pack>/<Icon>'; import named icons from the pack root instead (e.g. `import { HiOutlinePlusCircle } from 'react-icons/hi2';`).".to_string());
    }
    if trimmed.contains("from 'src/") || trimmed.contains("from \"src/") {
        return Err("Never use bare 'src/...' module specifiers; always use '@/...' alias.".to_string());
    }
    if trimmed.contains("from 'next-auth/providers'")
        || trimmed.contains("from \"next-auth/providers\"")
        || trimmed.contains("from 'next-auth/client'")
        || trimmed.contains("from \"next-auth/client\"")
    {
        return Err("Deprecated NextAuth v3 import (`next-auth/providers` or `next-auth/client`). Use NextAuth v4 subpaths (e.g. `CredentialsProvider` from `'next-auth/providers/credentials'`, `useSession` from `'next-auth/react'`).".to_string());
    }

    // Reject foreign frontend frameworks and invalid Next.js/NextAuth named imports in TS/JS files
    let foreign_import_re = regex::Regex::new(
        r#"(?m)^\s*import\s+[\s\S]*?\s+from\s+['"](vue|vue-i18n|vue-router|pinia|vuex|nuxt|svelte|@sveltejs/kit|@angular/core|@angular/common)(?:/[^'"]*)?['"]"#,
    );
    if let Ok(re_foreign) = foreign_import_re {
        if let Some(cap) = re_foreign.captures(trimmed) {
            let pkg = cap.get(1).map_or("unknown", |m| m.as_str());
            return Err(format!(
                "Foreign framework package `{}` cannot be imported in a Next.js / React project. Implement with React/Next.js primitives only.",
                pkg
            ));
        }
    }
    if let Ok(re_named_link) = regex::Regex::new(r#"(?m)^\s*import\s+\{[^}]*\bLink\b[^}]*\}\s+from\s+['"]next/link['"]"#) {
        if re_named_link.is_match(trimmed) {
            return Err("`next/link` has NO named export `{ Link }`; use default import `import Link from 'next/link';`.".to_string());
        }
    }
    if let Ok(re_na_prov_named) = regex::Regex::new(
        r#"(?m)^\s*import\s+(?:[A-Za-z_$][A-Za-z0-9_$]*\s*,\s*)?\{[^}]*\b(CredentialsProvider|GoogleProvider|GitHubProvider|GithubProvider|EmailProvider|DiscordProvider)\b[^}]*\}\s+from\s+['"]next-auth['"]"#,
    ) {
        if let Some(cap) = re_na_prov_named.captures(trimmed) {
            let prov = cap.get(1).map_or("CredentialsProvider", |m| m.as_str());
            return Err(format!(
                "`{}` is NOT a named export of `'next-auth'`; import it via its provider subpath (e.g. `import CredentialsProvider from 'next-auth/providers/credentials';`).",
                prov
            ));
        }
    }

    // 7. Basic bracket balance check to catch mid-stream truncation
    let mut open_curly = 0isize;
    let mut close_curly = 0isize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;
    let mut escape = false;
    for ch in trimmed.chars() {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' && (in_single || in_double || in_tick) {
            escape = true;
            continue;
        }
        if ch == '\'' && !in_double && !in_tick {
            in_single = !in_single;
        } else if ch == '"' && !in_single && !in_tick {
            in_double = !in_double;
        } else if ch == '`' && !in_single && !in_double {
            in_tick = !in_tick;
        } else if !in_single && !in_double && !in_tick {
            if ch == '{' {
                open_curly += 1;
            } else if ch == '}' {
                close_curly += 1;
            }
        }
    }
    if open_curly > close_curly + 2 {
        return Err(format!("Generated code appears truncated: {} unclosed '{{' block(s).", open_curly - close_curly));
    }

    if let Some(degen_reason) = crate::ast_engine::detect_truncated_or_degenerate_ts_js(file_path, trimmed) {
        return Err(degen_reason);
    }

    // 8. Pure `.ts` files (not `.tsx`/`.d.ts`) cannot parse JSX tags under TS `jsx: preserve`
    if path_lower.ends_with(".ts") && !path_lower.ends_with(".d.ts") {
        let uncommented = strip_ts_js_comments_preserving_strings(trimmed);
        let has_jsx_closing = regex::Regex::new(r"</[A-Za-z_$][A-Za-z0-9_$.]*\s*>|</>")
            .map(|re| re.is_match(&uncommented))
            .unwrap_or(false);
        let has_jsx_return_self_closing = regex::Regex::new(r"(?s)\breturn\s*\(?\s*<[A-Za-z_$][A-Za-z0-9_$.]*(?:\s+[^>]*?)?/>")
            .map(|re| re.is_match(&uncommented))
            .unwrap_or(false);
        if has_jsx_closing || has_jsx_return_self_closing {
            return Err(format!(
                "Pure `.ts` file `{}` contains JSX syntax (`<Tag>...</Tag>`). Convert JSX to `React.createElement(...)` (with `import React from 'react';`) or avoid returning JSX from `.ts` files.",
                file_path
            ));
        }
    }

    // 9. Semantic & Format Review Service (delimiter integrity, App Router handler form, Edge Middleware safety)
    for issue in crate::reviewer::review_generated_file(file_path, trimmed) {
        if issue.severity == crate::reviewer::ReviewSeverity::Error {
            return Err(format!("[{}] {} {}", issue.rule_id, issue.message, issue.repair_directive));
        }
    }

    Ok(())
}

pub fn resolve_app_router_route(rel_path: &str) -> Option<String> {
    let normalized = rel_path.replace('\\', "/");
    let lower = normalized.to_lowercase();
    
    let subpath = if lower.starts_with("src/app/") {
        &normalized["src/app/".len()..]
    } else if lower.starts_with("app/") {
        &normalized["app/".len()..]
    } else {
        return None;
    };

    let sub_lower = subpath.to_lowercase();
    let is_page = sub_lower == "page.tsx" 
        || sub_lower == "page.jsx" 
        || sub_lower == "page.js" 
        || sub_lower == "page.ts"
        || sub_lower.ends_with("/page.tsx")
        || sub_lower.ends_with("/page.jsx")
        || sub_lower.ends_with("/page.js")
        || sub_lower.ends_with("/page.ts");

    if !is_page {
        return None;
    }

    let parts: Vec<&str> = subpath.split('/').collect();
    let dir_parts = if parts.len() > 1 {
        &parts[..parts.len() - 1]
    } else {
        &[] as &[&str]
    };

    let mut route_segments = Vec::new();
    for seg in dir_parts {
        let seg_trimmed = seg.trim();
        if seg_trimmed.is_empty() {
            continue;
        }
        // Next.js Route groups e.g. (marketing), (auth), (dashboard) do not affect URL path
        if seg_trimmed.starts_with('(') && seg_trimmed.ends_with(')') {
            continue;
        }
        // Parallel routes e.g. @modal or private folders _components
        if seg_trimmed.starts_with('@') || seg_trimmed.starts_with('_') {
            continue;
        }
        route_segments.push(seg_trimmed);
    }

    if route_segments.is_empty() {
        Some("/".to_string())
    } else {
        Some(format!("/{}", route_segments.join("/")))
    }
}

pub fn get_project_routes_from_dir(proj_dir: &std::path::Path) -> Vec<(String, String)> {
    let mut routes = Vec::new();
    
    // 1. Try reading axon-map.json first if it exists
    let axiom_map_path = proj_dir.join("axon-map.json");
    if axiom_map_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&axiom_map_path) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&content) {
                if let Some(routes_obj) = parsed.get("routes").and_then(|r| r.as_object()) {
                    for (route, meta) in routes_obj {
                        let file = meta.get("file").and_then(|f| f.as_str()).unwrap_or("");
                        routes.push((route.clone(), file.to_string()));
                    }
                    if !routes.is_empty() {
                        routes.sort_by(|a, b| a.0.cmp(&b.0));
                        return routes;
                    }
                }
            }
        }
    }

    // 2. Scan directory directly
    fn scan_pages(dir: &std::path::Path, base_dir: &std::path::Path, routes: &mut Vec<(String, String)>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name != "node_modules" && name != ".next" && name != "build" && name != "dist" {
                        scan_pages(&path, base_dir, routes);
                    }
                } else if path.is_file() {
                    if let Ok(rel_path) = path.strip_prefix(base_dir) {
                        let rel_str = rel_path.to_string_lossy().replace('\\', "/");
                        if let Some(route) = resolve_app_router_route(&rel_str) {
                            routes.push((route, rel_str));
                        }
                    }
                }
            }
        }
    }

    scan_pages(proj_dir, proj_dir, &mut routes);
    routes.sort_by(|a, b| a.0.cmp(&b.0));
    routes.dedup_by(|a, b| a.0 == b.0);
    routes
}

pub fn format_routes_prompt(routes: &[(String, String)]) -> String {
    if routes.is_empty() {
        return String::new();
    }
    let mut prompt = String::new();
    prompt.push_str("\n=== VERIFIED APPLICATION ROUTES (SINGLE SOURCE OF TRUTH) ===\n");
    prompt.push_str("The following routes are strictly defined and implemented in this Next.js App Router application.\n");
    prompt.push_str("All navigation components (<Navbar>, <Sidebar>, <Footer>, <Header>, links, buttons) MUST link exclusively to these exact routes:\n");
    for (route, file_path) in routes {
        prompt.push_str(&format!("  - Route '{}' -> maps to file '{}'\n", route, file_path));
    }
    prompt.push_str("\nROUTING RULES:\n");
    prompt.push_str("1. LINK TARGETS: Every `<Link href=\"...\">` MUST use one of the exact route paths listed above.\n");
    prompt.push_str("2. NEVER FLATTEN ROUTES: Never invent flat root URLs like `/data-grid` or `/settings` if the page is located in a nested folder (e.g. `src/app/dashboard/data-grid/page.tsx` -> route is `/dashboard/data-grid`). Flat URLs for nested routes cause fatal 404 Not Found errors!\n");
    prompt.push_str("3. CLEAN NEXT.JS LINKS: Always use `<Link href=\"...\" prefetch={false} className=\"...\">` with no nested <a> tag.\n");
    prompt.push_str("============================================================\n");
    prompt
}

pub fn generate_axiom_map(proj_dir: &std::path::Path) -> Result<(), String> {
    use std::fs;
    use std::path::{Path, PathBuf};

    let mut files_map = serde_json::Map::new();
    let mut methods_map = serde_json::Map::new();
    let mut routes_map = serde_json::Map::new();

    let mut source_files = Vec::new();

    fn scan_dir(dir: &Path, source_files: &mut Vec<PathBuf>) {
        if !dir.exists() {
            return;
        }
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name != "node_modules"
                        && name != ".next"
                        && name != "build"
                        && name != "dist"
                        && name != ".axon"
                        && name != ".git"
                        && name != "target"
                    {
                        scan_dir(&path, source_files);
                    }
                } else if path.is_file() {
                    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                        if ext == "ts" || ext == "tsx" || ext == "js" || ext == "jsx" || ext == "mjs" || ext == "mts" {
                            source_files.push(path);
                        }
                    }
                }
            }
        }
    }

    scan_dir(proj_dir, &mut source_files);
    source_files.sort();

    let import_from_re = regex::Regex::new(
        r#"(?ms)(?:^|;|\n)\s*import\s+(?:type\s+)?(?:[A-Za-z0-9_$\*]+(?:\s+as\s+[A-Za-z0-9_$]+)?(?:\s*,\s*\{[^}]*\})?|\{[^}]*\})\s+from\s+['"]([^'"]+)['"]"#,
    )
    .ok();
    let side_effect_import_re = regex::Regex::new(r#"(?m)^\s*import\s+['"]([^'"]+)['"]"#).ok();
    let reexport_re = regex::Regex::new(
        r#"(?ms)(?:^|;|\n)\s*export\s+(?:\*(?:\s+as\s+[A-Za-z0-9_$]+)?|\{[^}]*\})\s+from\s+['"]([^'"]+)['"]"#,
    )
    .ok();
    let require_or_dyn_re = regex::Regex::new(r#"(?:\brequire|import)\s*\(\s*['"]([^'"]+)['"]\s*\)"#).ok();

    let export_decl_re = regex::Regex::new(
        r"(?m)^\s*export\s+(?:async\s+)?(?:function|const|let|var|type|interface|class|enum)\s+([A-Za-z0-9_$]+)",
    )
    .ok();
    let export_list_re = regex::Regex::new(r"(?ms)^\s*export\s*\{([^}]+)\}").ok();
    let method_fn_re = regex::Regex::new(
        r"(?m)^(?:export\s+(?:default\s+)?)?(?:async\s+)?function\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>\n]*>)?\s*\(([^)\n]*)\)",
    )
    .ok();
    let method_arrow_re = regex::Regex::new(
        r"(?m)^(?:export\s+)?const\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?::[^=\n]+)?=\s*(?:async\s+)?(?:\(([^)\n]*)\)|([A-Za-z_][A-Za-z0-9_]*))\s*=>",
    )
    .ok();

    for file_path in &source_files {
        let Ok(content) = fs::read_to_string(file_path) else {
            continue;
        };
        let Ok(rel_path) = file_path.strip_prefix(proj_dir) else {
            continue;
        };
        let rel_path_str = rel_path.to_string_lossy().replace('\\', "/");

        if let Some(route) = resolve_app_router_route(&rel_path_str) {
            routes_map.insert(
                route,
                serde_json::json!({
                    "file": rel_path_str.clone()
                }),
            );
        }

        let mut imports = Vec::new();
        let mut exports = Vec::new();
        let mut local_deps = Vec::new();

        let mut push_import = |spec: &str| {
            let cleaned = spec.trim();
            if cleaned.is_empty() {
                return;
            }
            if !imports.contains(&cleaned.to_string()) {
                imports.push(cleaned.to_string());
            }

            let dep_base_opt: Option<PathBuf> = if let Some(rest) = cleaned.strip_prefix("@/").or_else(|| cleaned.strip_prefix("~/")) {
                Some(proj_dir.join("src").join(rest))
            } else if cleaned.starts_with("./") || cleaned.starts_with("../") {
                file_path.parent().map(|p| p.join(cleaned))
            } else {
                None
            };

            if let Some(dep_base) = dep_base_opt {
                let mut candidates = Vec::new();
                if dep_base.extension().is_some() {
                    candidates.push(dep_base.clone());
                } else {
                    for ext in ["ts", "tsx", "js", "jsx", "mjs", "mts"] {
                        candidates.push(dep_base.with_extension(ext));
                    }
                    for ext in ["ts", "tsx", "js", "jsx"] {
                        candidates.push(dep_base.join(format!("index.{}", ext)));
                    }
                }
                for cand in candidates {
                    if cand.is_file() {
                        if let Ok(canon) = std::fs::canonicalize(&cand) {
                            if let Ok(canon_root) = std::fs::canonicalize(proj_dir) {
                                if let Ok(dep_rel) = canon.strip_prefix(&canon_root) {
                                    let rel_s = dep_rel.to_string_lossy().replace('\\', "/");
                                    if !local_deps.contains(&rel_s) {
                                        local_deps.push(rel_s);
                                    }
                                    break;
                                }
                            }
                        }
                        if let Ok(dep_rel) = cand.strip_prefix(proj_dir) {
                            let rel_s = dep_rel.to_string_lossy().replace('\\', "/");
                            if !local_deps.contains(&rel_s) {
                                local_deps.push(rel_s);
                            }
                            break;
                        }
                    }
                }
            }
        };

        for re_opt in [&import_from_re, &side_effect_import_re, &reexport_re, &require_or_dyn_re] {
            if let Some(re) = re_opt {
                for cap in re.captures_iter(&content) {
                    if let Some(m) = cap.get(1) {
                        push_import(m.as_str());
                    }
                }
            }
        }

        if content.contains("export default") {
            exports.push("default".to_string());
        }
        if let Some(ref re) = export_decl_re {
            for cap in re.captures_iter(&content) {
                if let Some(m) = cap.get(1) {
                    let name = m.as_str().trim();
                    if !name.is_empty() && name != "default" && !exports.contains(&name.to_string()) {
                        exports.push(name.to_string());
                    }
                }
            }
        }
        if let Some(ref re) = export_list_re {
            for cap in re.captures_iter(&content) {
                if let Some(list_m) = cap.get(1) {
                    for raw_item in list_m.as_str().split(',') {
                        let cleaned = raw_item
                            .split_whitespace()
                            .last()
                            .unwrap_or("")
                            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '$');
                        if !cleaned.is_empty() && cleaned != "type" && !exports.contains(&cleaned.to_string()) {
                            exports.push(cleaned.to_string());
                        }
                    }
                }
            }
        }

        let mut push_method = |name: &str, raw_params: &str| {
            let clean_name = name.trim();
            if clean_name.is_empty()
                || matches!(
                    clean_name,
                    "default" | "if" | "for" | "while" | "switch" | "catch" | "return" | "typeof" | "await"
                )
            {
                return;
            }
            let params: Vec<String> = raw_params
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            methods_map.insert(
                clean_name.to_string(),
                serde_json::json!({
                    "definedIn": rel_path_str.clone(),
                    "parameters": params,
                    "returns": "any"
                }),
            );
        };

        if let Some(ref re) = method_fn_re {
            for cap in re.captures_iter(&content) {
                if let Some(n) = cap.get(1) {
                    let params = cap.get(2).map(|m| m.as_str()).unwrap_or("");
                    push_method(n.as_str(), params);
                }
            }
        }
        if let Some(ref re) = method_arrow_re {
            for cap in re.captures_iter(&content) {
                if let Some(n) = cap.get(1) {
                    let params = cap
                        .get(2)
                        .or_else(|| cap.get(3))
                        .map(|m| m.as_str())
                        .unwrap_or("");
                    push_method(n.as_str(), params);
                }
            }
        }

        files_map.insert(
            rel_path_str,
            serde_json::json!({
                "exports": exports,
                "imports": imports,
                "dependencies": local_deps
            }),
        );
    }

    let axiom_map = serde_json::json!({
        "routes": routes_map,
        "files": files_map,
        "methods": methods_map
    });

    if let Ok(pretty) = serde_json::to_string_pretty(&axiom_map) {
        let _ = fs::write(proj_dir.join("axon-map.json"), pretty);
    }

    Ok(())
}

pub fn get_project_routes_prompt(files: &[Value]) -> String {
    let mut routes = Vec::new();
    for file in files {
        if let Some(path_str) = file.get("path").and_then(|p| p.as_str()) {
            if let Some(route) = resolve_app_router_route(path_str) {
                routes.push((route, path_str.to_string()));
            }
        }
    }
    routes.sort_by(|a, b| a.0.cmp(&b.0));
    routes.dedup_by(|a, b| a.0 == b.0);
    format_routes_prompt(&routes)
}

pub const NEXTJS_REACT_RULEPACK: &str = r#"REACT JSX SYNTAX, HOOKS & STYLING RULES:
1. NEVER USE STRING STYLE ATTRIBUTES: In React/JSX, the 'style' attribute MUST NEVER be a string like style="color: yellow;". Passing a string throws a fatal runtime crash ('The `style` prop expects a mapping from style properties to values, not a string'). ALWAYS use Tailwind CSS utility classes via `className="..."` (e.g., `className="text-yellow-400 font-bold"`) or, if strictly necessary, a JS style object (e.g., `style={{ color: 'yellow' }}`).
2. PREFER TAILWIND CSS CLASSES: When fulfilling styling requests (colors, typography, spacing, padding, margins, flex, grid, hover states), ALWAYS apply Tailwind CSS classes to `className`. Never write inline style strings.
3. TAILWIND DYNAMIC CLASSES: NEVER construct Tailwind classes using runtime string interpolation like className={"text-" + color + "-500"}. Tailwind's compiler statically scans source files; dynamic fragments are stripped in production builds. Always use complete class names or a static mapping object.
4. JSX ATTRIBUTE CONVENTIONS: In JSX, never use pure HTML attribute names: use `className` instead of `class`, `htmlFor` instead of `for`, and camelCase for event handlers (`onClick`, `onChange`, `onSubmit`). Void tags (<img />, <input />, <br />, <hr />, <meta />, <link />) MUST self-close with '/>'.
5. NEVER CALL HOOKS AT MODULE SCOPE: React hooks (e.g., useTranslations, useState, useEffect, useContext, useRef, useSession, useRouter, useParams, etc.) MUST ONLY be called directly inside the body of a React Function Component or a custom hook (a function starting with 'use'). NEVER invoke any hook outside of a component body or in global/module scope.
6. NO CONDITIONAL HOOKS: Hooks must be placed unconditionally at the top level of the component function. Never invoke hooks inside 'if' branches, loops, nested callbacks, or after early returns.
7. 'use client' DIRECTIVE: Any component that uses React hooks, event listeners (e.g. onClick, onChange, onSubmit), or browser APIs (window, localStorage, document) MUST have 'use client' as the very first line of the file. Server Components (default, no directive) may be async and fetch data directly.
8. SERVER-ONLY IMPORT LEAKAGE: Never import @prisma/client, fs, path, crypto, or server secrets into files containing 'use client'. Pass serialized data as props from Server Components or fetch via Route Handlers.
9. NO FAKE CONTEXT BYPASS: Never attempt to bypass a missing React Context by defining mock objects or passing illegal second arguments to context-consuming hooks in the component file. If context is missing, the component must be wrapped by its parent Provider in a layout or parent component.
10. HYDRATION INTEGRITY: NEVER generate different initial markup on server vs client using Date.now(), Math.random(), or unguarded browser-only state. Perform browser-dependent updates after mount inside useEffect to prevent hydration mismatch crashes.
11. IMAGE OPTIMIZATION: Always use `import Image from 'next/image';` with required `width`, `height`, and `alt` props. Never use unoptimized `<img>` tags for static assets.
12. DYNAMIC ROUTE PARAMS: In Next.js 14 App Router, dynamic route params are synchronous objects: type them as `{ params }: { params: { id: string } }`. Do not await params.
13. ROUTE HANDLER SIGNATURES: In `app/api/**/route.ts`, export named async functions per HTTP method (`export async function GET(request: Request) { return NextResponse.json({...}); }`). Never use Pages Router default export `handler(req, res)`. Always validate incoming bodies with Zod before database operations.
14. ENVIRONMENT VARIABLE EXPOSURE: Client components can only read variables prefixed with `NEXT_PUBLIC_` (e.g. `process.env.NEXT_PUBLIC_API_URL`). Server secrets (DATABASE_URL, JWT_SECRET) must remain unprefixed and server-only.
15. SERVER ACTIONS DIRECTIVE: Mutating server actions must have `'use server'` as the first line of their file or function body. Pass actions to `<form action={myAction}>` or invoke via import.
16. CLIENT-ONLY DYNAMIC IMPORTS: `dynamic(() => import('./Chart'), { ssr: false })` is only valid inside `'use client'` files. Never use `ssr: false` directly in Server Components.
17. NEXT.JS APP ROUTER NAVIGATION IMPORTS: In Next.js App Router (`src/app/` or `app/`), NEVER import `useRouter`, `usePathname`, or `useSearchParams` from `'next/router'`. Importing from `'next/router'` throws a fatal runtime crash: "NextRouter was not mounted". ALWAYS import from `'next/navigation'`.
18. NEXTAUTH CREDENTIALS PROVIDER IMPORT: In NextAuth configuration files, `CredentialsProvider` MUST be imported from `'next-auth/providers/credentials'`. NEVER import from `'next-auth'` directly (which imports the NextAuth initialization function instead of the credentials provider factory).
19. APP ROUTER API ISOLATION: In App Router projects, all API routes MUST live under `src/app/api/**/route.ts`. NEVER create parallel duplicate endpoints in `src/pages/api/**` (e.g. `pages/api/register.ts` alongside `app/api/register/route.ts`). Having both causes a fatal Next.js build error: "Conflicting app and page files were found".
20. REACT-ICONS ROOT BAN & SUBPATH SPECIFICATION: In `react-icons`, NOTHING is exported from the root package `'react-icons'`. NEVER write `import { ... } from 'react-icons'`. This causes a fatal compilation error: "Attempted import error: '...' is not exported from 'react-icons'". Icons MUST ALWAYS be imported from their specific family subpath: 'Hi...' from `'react-icons/hi'` (or `'react-icons/hi2'`), 'Fa...' from `'react-icons/fa'`, 'Fi...' from `'react-icons/fi'`, 'Md...' from `'react-icons/md'`, 'Io...' from `'react-icons/io5'`, 'Ai...' from `'react-icons/ai'`, 'Bs...' from `'react-icons/bs'`, 'Ri...' from `'react-icons/ri'`, 'Bi...' from `'react-icons/bi'`. Alternatively, use `'lucide-react'` for unified imports.
21. PRISMA SINGLETON PATTERN: In `src/lib/prisma.ts`, `prisma` MUST be an instantiated singleton of `PrismaClient`, NOT a function or type. Always export a ready-to-use instance: `import { PrismaClient } from '@prisma/client'; const globalForPrisma = globalThis as unknown as { prisma: PrismaClient | undefined }; export const prisma = globalForPrisma.prisma ?? new PrismaClient(); if (process.env.NODE_ENV !== 'production') globalForPrisma.prisma = prisma; export default prisma;`.
22. MANDATORY DEFAULT EXPORT IN APP ROUTER (LAYOUTS & PAGES): Every file in `src/app/**/layout.tsx` (or `.jsx`) and `src/app/**/page.tsx` (or `.jsx`) MUST have an `export default function` (e.g. `export default function RootLayout({ children }: { children: React.ReactNode })`). NEVER omit `export default` or define only a local `const Layout = ...` without default export. If a file marked with 'use client' lacks a default export, the React Server Components runtime fails to resolve `module.default` through its client proxy and crashes fatally with: "Error: Cannot access default.then on the server. You cannot dot into a client module from a server component."
23. ROOT LAYOUT DOM HIERARCHY & PROVIDER PLACEMENT: In `src/app/layout.tsx`, `<html lang="en">` and `<body>` MUST be the outermost tags returned by `RootLayout`. Global Context Providers (such as `<SessionProvider>`, `<ThemeProvider>`, `<QueryClientProvider>`) MUST ALWAYS be placed INSIDE the `<body>` tag wrapping `{children}`: `return (<html lang="en"><body><SessionProvider>{children}</SessionProvider></body></html>);`. NEVER wrap any Provider outside the `<html>` tag! Wrapping `<html>` inside a Provider or component produces an invalid DOM hierarchy and causes fatal Next.js hydration and server-rendering crashes.
24. CLIENT COMPONENTS CANNOT BE ASYNC: Any component marked with 'use client' MUST NEVER be declared as an async function (e.g. `export default async function Component()`). In React 18 / Next.js 14, only Server Components can be async. Declaring an async client component causes it to return a Promise, prompting the RSC compiler to access `.then` on the client module proxy and throwing "Error: Cannot access default.then on the server". For asynchronous data fetching in client components, always use `useEffect` or standard state hooks with synchronous component signatures.
25. NEXT.JS MIDDLEWARE MATCHER SYNTAX: In `src/middleware.ts` or `src/middleware.js`, route matchers use `path-to-regexp` syntax. Wildcards MUST use named parameters (e.g., `'/dashboard/:path*'`, `'/profile/:path*'`, `'/admin/:path*'`) or regex filters (e.g. `'/((?!api|_next|_vercel|.*\\..*).*)'`). NEVER use glob wildcards like `'/dashboard/*'` or `'/profile/*'`. Glob syntax (`/*`) throws a fatal route parsing crash: "Error parsing `/.../*` Reason: Unexpected MODIFIER, expected END".
26. AUTH-GATED CLIENT COMPONENTS & PREVIEW RESILIENCE: In client components that check session state (e.g. `useSession()` from 'next-auth/react') or fetch from internal API routes (e.g. `/api/kpi`, `/api/stats`), NEVER leave a `loading` state permanently stuck at `true` when `session` is null, unauthenticated, or when API fetch fails. Always initialize state with realistic mock data items (e.g. 5-10 realistic KPI or table records) and ALWAYS ensure `setLoading(false)` is reached unconditionally (e.g. in a `finally` block or `else` branch). If `!session`, render the page using the initial mock data or redirect to `/login`—NEVER leave the user stuck on an infinite pulsing icon or blank screen in development preview mode.
27. TANSTACK REACT QUERY V5 OBJECT SIGNATURE: When using `@tanstack/react-query` (v5+), NEVER pass positional arguments to `useQuery`, `useMutation`, or query functions. The old v4 positional signature `useQuery('key', fetchFn)` or `useQuery(['key'], fetchFn)` is STRICTLY FORBIDDEN and throws fatal runtime error: "Bad argument type. Starting with v5, only the Object form is allowed". ALWAYS pass a single configuration object:
- FORBIDDEN (v4): `useQuery('metrics', fetchMetrics)`
- MANDATORY (v5): `useQuery({ queryKey: ['metrics'], queryFn: fetchMetrics })`
- FORBIDDEN (v4): `useMutation(postTodo)`
- MANDATORY (v5): `useMutation({ mutationFn: postTodo })`
28. NEXT.JS 14 & REACT 18 PEER COMPATIBILITY: Projects are pinned to `next@14.2.35` and `react@18.2.0`. NEVER install or import Next.js 15/16-only or React 19-only framework adapters (such as `@polar-sh/nextjs`, `next-auth@5`, or `next-intl@4`). For payments and third-party services, use framework-agnostic SDKs (`@polar-sh/sdk`, `stripe`) inside standard Next.js 14 App Router `route.ts` handlers."#;

pub const CONFIG_FILES_RULEPACK: &str = r#"CONFIGURATION & TSCONFIG RULES:
1. TSCONFIG.JSON CONCISENESS & VALIDITY: `tsconfig.json` MUST be a valid, compact, non-redundant JSON object (maximum 30 lines). NEVER repeat compilerOptions flags or output duplicate keys (`strictNullChecks`, `noImplicitAny`). Redundant repetition loops corrupt the file and crash compilers.
2. TSCONFIG COMPILER OPTIONS SPECIFICATION: Always include: "lib": ["dom", "dom.iterable", "esnext"], "allowJs": true, "skipLibCheck": true, "strict": false, "noEmit": true, "esModuleInterop": true, "module": "esnext", "moduleResolution": "bundler", "resolveJsonModule": true, "isolatedModules": true, "jsx": "preserve", "paths": { "@/*": ["./src/*"] }.
3. TSCONFIG INCLUDES & EXCLUDES: Include array MUST strictly be `["next-env.d.ts", "**/*.ts", "**/*.tsx", ".next/types/**/*.ts"]` and exclude MUST be `["node_modules"]`.
4. NEXT.CONFIG.JS FORMAT: Always export `module.exports = nextConfig;` where `nextConfig` is a plain JavaScript object. Never use ES6 `export default` in `.js` config files unless `type: "module"` is set.
5. TAILWIND.CONFIG.JS CONTENT ARRAY: The `content` array must explicitly include `./src/**/*.{js,ts,jsx,tsx,mdx}`."#;

pub const NEXT_INTL_RULEPACK: &str = r#"NEXT-INTL (INTERNATIONALIZATION) RULES:
1. useTranslations SIGNATURE ENFORCEMENT: 'useTranslations' takes only an optional namespace string, e.g. useTranslations('Header') or useTranslations(). NEVER pass an object, dictionary, or message map as a second argument (e.g., `useTranslations('Header', messages)` is STRICTLY INVALID and will crash).
2. TRANSLATIONS STORAGE: Translation key-value pairs must be defined inside JSON files under the messages directory (e.g., src/messages/en.json). Do not declare inline translation message maps inside component code.
3. CLIENT PROVIDER REQUIREMENT: In client components, 'useTranslations' requires NextIntlClientProvider to be mounted in the component tree."#;

pub const NEXT_LINK_RULEPACK: &str = r#"NEXT.JS LINK COMPONENT RULES:
1. NO NESTED ANCHOR TAGS: In Next.js 13+, do NOT place <a> tags inside <Link href="...">. Place className and styling directly on the <Link> component (e.g. `<Link href="/about" className="...">About</Link>`).
2. PREFETCH OPTIMIZATION: Always add `prefetch={false}` to <Link> components (e.g. `<Link href="/dashboard" prefetch={false}>`) to prevent aggressive edge request amplification on Vercel.
3. ROUTE INTEGRITY & NO PATH FLATTENING: In Next.js App Router, the `href` attribute in `<Link>` MUST match the exact folder structure under `src/app/` (or `app/`). If a page file is located at `src/app/dashboard/data-grid/page.tsx`, the link MUST be `<Link href="/dashboard/data-grid">`. NEVER flatten nested routes to the root (e.g. NEVER write `<Link href="/data-grid">` when the page is in `src/app/dashboard/data-grid/`). Root-flattened links result in fatal 404 (Not Found) runtime errors. Always include the full parent folder prefix (e.g. `/dashboard/...`) for all nested subpages. Route groups in parentheses (e.g. `(auth)` or `(marketing)`) do not appear in the URL path, but all regular directory folders MUST be preserved."#;

pub const NEXTJS_MIDDLEWARE_RULEPACK: &str = r#"NEXT.JS MIDDLEWARE & EDGE ROUTING RULES (TWO-LAYER METACOGNITIVE HANDBOOK):
LAYER A — ALWAYS IGNORE IN `config.matcher` (ZERO BODY DUPLICATION):
1. PATH-TO-REGEXP MATCHERS: `config.matcher` strictly parses paths using `path-to-regexp`. Wildcards MUST use named catch-alls (`'/dashboard/:path*'`) or negative lookahead regex (`'/((?!api|_next/static|_next/image|_vercel|favicon\\.ico|robots\\.txt|sitemap\\.xml|.*\\..*).*)'`). NEVER write unnamed globs (`'/dashboard/*'`, `'/**'`) which crash at startup.
2. STATIC ASSETS AT MATCHER LEVEL ONLY: Exclude `/_next/static`, `/_next/image`, `/_vercel`, `favicon.ico`, `robots.txt`, `sitemap.xml`, and dotted static files (`.*\\..*`) strictly inside `config.matcher`. Once excluded in `config.matcher`, do NOT repeat redundant `pathname.includes('/_next/')` or `pathname.includes('.')` branches in the `middleware()` body — keeping Edge CPU/latency minimal.
3. SINGLE ROOT/SRC MIDDLEWARE FILE & EDGE RUNTIME BOUNDARY: Next.js allows strictly ONE middleware file at `src/middleware.ts` (or root `middleware.ts`). NEVER import Node core packages (`fs`, `path`, `child_process`, `crypto`) or PrismaClient inside middleware.

LAYER B — SERVICE-SPECIFIC {metakognitivan_spisak_pravila}:
4. NEXT-AUTH SESSIONS: Inspect JWT via `withAuth` or `getToken({ req: request, secret: process.env.NEXTAUTH_SECRET })`. Run auth ONLY on protected prefixes (`/dashboard`, `/admin`, `/profile`, `/settings`) and explicitly allow public/auth routes (`/login`, `/register`, `/api/auth`).
5. PAYMENT WEBHOOK BYPASS (STRIPE / PADDLE): When webhooks are present, NEVER redirect, rewrite, or inject auth walls on `/api/stripe/webhook` or `/api/webhooks` — webhooks require unauthenticated POSTs with untouched raw request bodies for HMAC signature verification.
6. MULTI-LANGUAGE & MULTI-TENANT OPTIMIZATION: Check fast env gates (`MAINTENANCE_MODE`, `WAITLIST_MODE`) BEFORE expensive auth checks; strip or resolve locale/tenant prefixes once; if internal `/api/` translation/rewrite is needed across locale or tenant subdomains, use `NextResponse.rewrite(...)` — NEVER `NextResponse.redirect(...)` (redirects break API methods & CORS preflights). Set only lightweight routing headers (`x-locale` / `x-tenant`) without gratuitous cookies on non-HTML fetches."#;

/// Builds dynamic Layer-B middleware rules (`{metakognitivan_spisak_pravila}`) tailored to
/// services and files actually detected in the current workspace or prompt context.
pub fn get_middleware_metacognitive_rules(proj_dir: Option<&std::path::Path>, context_text: &str) -> String {
    let mut pkg_json = String::new();
    let mut has_translations_dir = false;
    let mut has_stripe_webhook = false;
    if let Some(dir) = proj_dir {
        if let Ok(raw) = std::fs::read_to_string(dir.join("package.json")) {
            pkg_json = raw.to_lowercase();
        }
        has_translations_dir = dir.join("src/i18n").is_dir()
            || dir.join("src/messages").is_dir()
            || dir.join("src/translations").is_dir()
            || dir.join("messages").is_dir();
        has_stripe_webhook = dir.join("src/app/api/stripe").is_dir()
            || dir.join("src/app/api/webhooks").is_dir()
            || dir.join("app/api/stripe").is_dir();
    }

    let ctx_low = context_text.to_lowercase();
    let has_nextauth = pkg_json.contains("\"next-auth\"") || ctx_low.contains("next-auth") || ctx_low.contains("withauth") || ctx_low.contains("gettoken");
    let has_stripe = has_stripe_webhook || pkg_json.contains("\"stripe\"") || ctx_low.contains("stripe") || ctx_low.contains("webhook");
    let has_i18n = has_translations_dir
        || pkg_json.contains("\"next-intl\"")
        || pkg_json.contains("\"next-i18next\"")
        || ctx_low.contains("next-intl")
        || ctx_low.contains("locale")
        || ctx_low.contains("tenant");

    let mut rules = Vec::new();
    rules.push("- Layer A (Always Ignore via `config.matcher`): exclude `/api` (unless scoped webhook/i18n API routing is needed), `/_next/static`, `/_next/image`, `/_vercel`, `favicon.ico`, `robots.txt`, `sitemap.xml`, and `.*\\..*` directly in `export const config = { matcher: [...] }`. Keep the `middleware()` function body free of duplicate static-extension checks.".to_string());

    if has_nextauth {
        rules.push("- Service Detected (`next-auth`): Protect dashboard/admin/profile prefixes while keeping `/login`, `/register`, `/api/auth`, and public marketing routes accessible without redirect loops.".to_string());
    }
    if has_stripe {
        rules.push("- Service Detected (`stripe` / webhooks): Ensure `/api/stripe/webhook` and `/api/webhooks` bypass auth/locale middleware completely so Stripe signatures verify cleanly.".to_string());
    }
    if has_i18n {
        rules.push("- Service Detected (`next-intl` / i18n / multi-tenant): Evaluate `process.env.MAINTENANCE_MODE` / `WAITLIST_MODE` env flags first, resolve locale or tenant host in O(1), and rewrite internal API calls with `NextResponse.rewrite` (never `NextResponse.redirect`).".to_string());
    }

    format!(
        "\nMETACOGNITIVE MIDDLEWARE CHECKLIST ({{metakognitivan_spisak_pravila}}):\n{}\n",
        rules.join("\n")
    )
}

pub const MERN_STACK_RULEPACK: &str = r#"MERN STACK (EXPRESS + MONGOOSE + VITE/REACT) RULES:
1. EXPRESS ASYNC ROUTE SAFETY: Wrap every async route handler body in try/catch. Always return explicit status codes: `res.status(200).json(data)` for success, `res.status(201).json(data)` for created, `res.status(400)` for invalid input, `res.status(404)` for missing resources, `res.status(500).json({ error: err.message })` in catch. Immediately return after sending response to prevent 'Cannot set headers after they are sent'.
2. MIDDLEWARE ORDER: Always register `app.use(cors())` and `app.use(express.json())` immediately after `const app = express();`, BEFORE registering any API routes. Never register body parsers after route endpoints.
3. RUNTIME SEPARATION: Never import React components into `server.js`, and never import Mongoose models, `fs`, or Node core modules into `client/src/`. Client communicates strictly via HTTP (`axios.get('/api/...')`).
4. REACT ROUTER DOM V6 STANDARDS: Never use React Router v5 syntax (<Switch>, `<Route component={Comp}>`, `useHistory()`). Use React Router v6: `<Routes><Route path="/..." element={<Component />} /></Routes>` and `const navigate = useNavigate(); navigate('/path')`.
5. DOTENV LOAD ORDER: `require('dotenv').config();` must be the absolute first line executed in `server.js`, before any other local module reads `process.env`.
6. MONGOOSE CONNECTION SINGLETON: Call `mongoose.connect(process.env.MONGO_URI)` once in `server.js` at startup before `app.listen(...)`. Never connect inside individual route files or per request.
7. PASSWORD HASHING BEFORE SAVE: Never store plaintext passwords or hash passwords inside route handlers. Always hash in a Mongoose pre-save hook: `userSchema.pre('save', async function(next) { if (!this.isModified('password')) return next(); this.password = await bcrypt.hash(this.password, 10); next(); });`.
8. JWT AUTH MIDDLEWARE: Centralize authorization in a `protect` middleware that verifies `req.headers.authorization?.split(' ')[1]` with `jwt.verify()`. Never duplicate inline token verification in every route.
9. CONTROLLED INPUT STATE BINDING: In React form controls, `<input value={name} />` MUST always be paired with `onChange={(e) => setName(e.target.value)}`. Never leave a value-bound input without an onChange handler.
10. FILE UPLOAD MIDDLEWARE: For `multipart/form-data` uploads, always use `multer` middleware (e.g. `upload.single('file')`). `express.json()` cannot parse multipart form payloads.
11. POPULATE VS MANUAL JOINS: Use Mongoose `.populate('author', 'name email')` on schema fields with `ref` types. Never perform manual joins using loops with secondary `.findById()` queries.
12. ENVIRONMENT VARIABLE ISOLATION: Client code uses `import.meta.env.VITE_API_URL` (Vite-injected); backend uses `process.env.MONGO_URI` (Node/dotenv). Never cross the two. Handle duplicate-key MongoDB errors (code 11000) with HTTP 409 Conflict."#;

pub const REACT_NATIVE_EXPO_RULEPACK: &str = r#"REACT NATIVE & EXPO MOBILE RULES:
1. ABSOLUTE WEB DOM ELEMENT BAN: NEVER use HTML/DOM tags (<div>, <span>, <p>, <a>, <button>, <h1>-<h6>, <input>, <form>, <ul>, <li>, <img>). Use React Native primitives exclusively: <View>, <Text>, <TouchableOpacity>, <Pressable>, <TextInput>, <ScrollView>, <FlatList>, <SafeAreaView>, <Image>.
2. MANDATORY TEXT WRAPPING: ALL textual content and string variables MUST be wrapped inside a `<Text>` component. Never place raw text strings directly inside `<View>` or other containers.
3. BAN OF BROWSER GLOBALS & STORAGE: Never use window, document, localStorage, sessionStorage, or window.location. Use `@react-native-async-storage/async-storage` for key-value persistence. Use Expo Router or `@react-navigation` for screen navigation.
4. STYLING ARCHITECTURE: Never pass CSS strings (style="display:flex; margin: 10px;") or use web units (px, rem, em, vh, vw). Use `StyleSheet.create({ container: { flex: 1, padding: 16 } })` with unitless numeric dimensions, or NativeWind `className` if configured.
5. NATIVE TOUCH & INPUT EVENTS: Never use onClick, onChange, or onMouseEnter. Use `onPress` for touchables/buttons and `onChangeText` for `<TextInput>` (which receives string value directly).
6. GESTURE HANDLER ROOT REQUIREMENT: The root of the application MUST be wrapped in `<GestureHandlerRootView style={{ flex: 1 }}>` from `react-native-gesture-handler` when using swipeable lists, bottom sheets, or Reanimated.
7. KEYBOARD-AWARE LAYOUT: For screens with form inputs, wrap content in `<KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : 'height'}>` to prevent the software keyboard from covering input fields.
8. IMAGE SOURCE SYNTAX: Use `source={require('./assets/logo.png')}` for local images and `source={{ uri: 'https://...' }}` for remote images. The web `src` prop is invalid in React Native.
9. PLATFORM-SPECIFIC BRANCHING: Use `Platform.OS === 'ios'` or `Platform.select({...})` for OS-specific behavior. Do not assume web navigator APIs exist.
10. ASYNC PERMISSIONS PATTERN: Hardware APIs (camera, location, media library) must always explicitly await permissions first: `const { status } = await Camera.requestCameraPermissionsAsync(); if (status !== 'granted') return;`.
11. FONT & SPLASH SCREEN LOADING: Call `SplashScreen.preventAutoHideAsync()` at module load and gate UI rendering on font load completion: `const [loaded] = useFonts({...}); if (!loaded) return null;`.
12. ICONS IMPORT SOURCE: Always import icons from `@expo/vector-icons` (e.g. `Ionicons`, `MaterialIcons`). Never import web icon packages (e.g. `react-icons`) which depend on the DOM.
13. LIST VIRTUALIZATION: Never render large arrays using ScrollView + .map(). Always use `<FlatList data={items} keyExtractor={(item) => item.id} renderItem={({item}) => <Row item={item} />} />` with a stable unique keyExtractor.
14. SAFE AREA AWARENESS: Wrap top-level screens in `<SafeAreaView style={{ flex: 1 }}>` (from `react-native-safe-area-context`) to avoid rendering behind the device notch, status bar, or home indicator.
15. NO COMPOSITE BORDER OR BOXSHADOW STRINGS: In React Native, `border: "1px solid #ccc"` and `boxShadow: "..."` are strictly INVALID and will crash the JavaScript runtime. Always split borders into individual numeric properties: `{ borderWidth: 1, borderColor: '#ccc', borderStyle: 'solid' }`. For shadows, use platform-specific styling: Android uses `{ elevation: 4 }`; iOS uses `{ shadowColor: '#000', shadowOffset: { width: 0, height: 2 }, shadowOpacity: 0.15, shadowRadius: 4 }`.
16. MANDATORY CONTENTCONTAINERSTYLE FOR SCROLLABLE CONTAINERS: Inside `<ScrollView>` and `<FlatList>`, internal padding, bottom margins, and item alignment MUST be applied via `contentContainerStyle={{ padding: 16, paddingBottom: 80 }}`. Applying padding to `style` clips content and prevents scrolling to the bottom.
17. ICONS IMPORT RESTRICTION (NO WEB LUCIDE OR REACT-ICONS): Never import from 'lucide-react' or 'react-icons'. They depend on browser SVG elements and crash React Native. Always import icons from '@expo/vector-icons' (e.g. `import { Ionicons } from '@expo/vector-icons'`) or 'lucide-react-native'.
18. EXPO ROUTER (V3/V4) NAVIGATION STANDARD: Modern Expo projects use file-based Expo Router under `app/`. Every route file must export a default component (`export default function Screen()`). Navigate using `import { useRouter } from 'expo-router'; const router = useRouter(); router.push('/details');`. Never wrap screens in `<NavigationContainer>` when using Expo Router.
19. OFFLINE-FIRST RESILIENCE & ERROR BOUNDARIES: All network requests (e.g. `fetch` or `axios`) must be wrapped in `try/catch`. On network failure, populate state with cached data from `@react-native-async-storage/async-storage` or render an informative offline fallback view with a retry action. Never leave screens blank on network failure."#;

pub const DESKTOP_RULEPACK: &str = r#"DESKTOP (ELECTRON & TAURI) RULES:
1. ELECTRON CONTEXT ISOLATION: Never call require('electron'), require('fs'), or use ipcRenderer directly inside renderer/React components. In `main.js`, configure `webPreferences: { contextIsolation: true, nodeIntegration: false, preload: path.join(__dirname, 'preload.js') }`.
2. PRELOAD BRIDGE CONTRACT: In `preload.js`, expose narrow allowlisted functions via `contextBridge.exposeInMainWorld('electronAPI', { getData: () => ipcRenderer.invoke('get-data') })`. The frontend invokes via `window.electronAPI.getData()`. Never expose raw Node modules or the entire ipcRenderer object.
3. IPC INVOCATION PAIRING: Use `ipcRenderer.invoke('channel', args)` paired with `ipcMain.handle('channel', async (event, args) => { ... })` for request/response operations. Never leave IPC listeners dangling on destroyed windows.
4. WINDOW LIFECYCLE MANAGEMENT: Always guard window operations with `if (mainWindow && !mainWindow.isDestroyed())`. Clean up IPC event listeners when windows close. Handle `window-all-closed` and `activate` lifecycle events appropriately.
5. FILESYSTEM PATH RESOLUTION: Always resolve OS-safe writable locations using `app.getPath('userData')`, `app.getPath('temp')`, or `app.getPath('documents')`. Never hardcode absolute paths like `C:\\...` or cwd-relative paths that fail in packaged installers.
6. NATIVE MENU CONSTRUCTION: Build application menus in the main process using `Menu.buildFromTemplate([{ label: 'File', submenu: [{ role: 'quit' }] }])` and `Menu.setApplicationMenu(menu)`. Never build HTML `<nav>` menus expecting native OS shortcuts.
7. TAURI COMMAND SIGNATURES: In Rust Tauri commands, never use `.unwrap()` or `panic!()`. Always annotate with `#[tauri::command]` and return `Result<T, String>` where errors are mapped with `.map_err(|e| e.to_string())`.
8. TAURI COMMAND REGISTRATION: Every `#[tauri::command]` function MUST be registered inside `tauri::generate_handler![cmd1, cmd2, ...]` during app builder setup.
9. TAURI STATE MANAGEMENT: Access shared state via `tauri::State<Mutex<AppState>>` registered with `.manage(Mutex::new(AppState::default()))`. Never block the UI thread with long-running synchronous operations.
10. TAURI V2 CAPABILITIES & PERMISSIONS: In Tauri v2, declare all plugin permissions (e.g. `"fs:allow-read-file"`) in `src-tauri/capabilities/*.json`. Calls to unlisted permissions will be rejected by ACL.
11. EVENT SYSTEM VS COMMAND INVOKE: Use `window.emit("channel", payload)` from backend and `listen("channel", callback)` from frontend for backend-pushed notifications (progress, file watchers). Use commands for frontend-initiated calls.
12. NO CROSS-PLATFORM POLLUTION: Never reference `window.electronAPI` inside Tauri applications, and never use Tauri `invoke` inside Electron.
13. NO MUTEXGUARD ACROSS .AWAIT (SEND TRAIT RULE): In async Rust code, NEVER hold a standard `std::sync::MutexGuard` across an `.await` boundary. Standard `MutexGuard` does not implement `Send`, causing fatal compiler error: "future cannot be sent between threads safely". Either use `tokio::sync::Mutex`, or acquire the lock, clone the needed value into a local variable, drop the guard (`drop(guard)`), and only then execute `.await`.
14. TAURI V2 EMITTER & EVENT SYSTEM: In Tauri v2, emitting events from backend requires the `tauri::Emitter` trait: always add `use tauri::Emitter;` at the top of the file when calling `window.emit("channel", payload)` or `app_handle.emit("channel", payload)`. Listening requires `use tauri::Listener;`.
15. SERDE DERIVE ON ALL IPC DATA STRUCTURES: Any struct, enum, or DTO sent to or received from frontend commands MUST implement `serde::Serialize` and `serde::Deserialize`: always annotate with `#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]`. Omitting these causes fatal trait bound errors in `#[tauri::command]`.
16. LIFETIME-SAFE ERROR CONVERSION: Never return static string slices `Result<T, &'static str>` or dangling references from Tauri commands. Always map errors into owned `String` instances using `.map_err(|e| e.to_string())`.
17. NON-BLOCKING TOKIO WORKERS: CPU-intensive operations (heavy computation, cryptographic operations like `bcrypt`) and blocking filesystem calls must be offloaded using `tokio::task::spawn_blocking(move || { ... }).await` to prevent starving the Tokio async worker pool and freezing the application window."#;

pub const PRISMA_DATABASE_RULEPACK: &str = r#"PRISMA ORM & DATABASE RULES:
1. SERVER-ONLY BOUNDARY: Prisma Client (`@prisma/client`) must NEVER be imported or instantiated in client components or files marked with `'use client'`. Database operations belong strictly in Server Components, Route Handlers (`app/api/**/route.ts`), or Server Actions (`'use server'`).
2. CONNECTION POOLING SINGLETON: In development and serverless environments, always cache the PrismaClient instance on `globalThis` to prevent connection pool exhaustion during hot reload: `const globalForPrisma = globalThis as unknown as { prisma: PrismaClient }; export const prisma = globalForPrisma.prisma ?? new PrismaClient(); if (process.env.NODE_ENV !== 'production') globalForPrisma.prisma = prisma;`.
3. RELATION FOREIGN-KEY PLACEMENT: In `schema.prisma`, the scalar foreign key (`authorId String`) and the `@relation(fields: [authorId], references: [id])` attribute MUST be defined on the model that stores the foreign key. For one-to-many relations, the parent defines only the back-relation array (`posts Post[]`). For one-to-one relations (where parent defines singular `profile Profile?`), the foreign key on the child MUST be marked `@unique` (`userId String @unique`). Between any two models, define exactly one clean relation pair unless multiple distinct foreign keys exist. Never define self-relations unless building an explicit hierarchical tree (`parent Model?` and `children Model[]`).
4. CASCADING DELETE BEHAVIOR: Always specify referential action on relations when child records should not outlive the parent: `@relation(fields: [authorId], references: [id], onDelete: Cascade)`.
5. OFFLINE & PREVIEW DEV RESILIENCE: Wrap database calls in Route Handlers in try/catch. In catch blocks, return realistic deterministic mock data matching the TypeScript interface so the application remains fully interactive in preview mode even if the database is offline or unmigrated.
6. SCHEMA SYNTAX VS TYPESCRIPT SYNTAX: In `schema.prisma`, optional fields use `name String?` (type first, `?` suffix). In TypeScript interfaces, optional fields use `name?: string` (`?` before colon, lowercase primitive). Never mix the two syntaxes.
7. QUERY KEY CONSTRAINTS: Fields used in `where` clauses of `findUnique`, `update`, or `delete` MUST be marked with `@id`, `@unique`, or part of `@@unique([...])` in `schema.prisma`.
8. ZOD VALIDATION & TYPE SYNC: Parse incoming request bodies with `schema.safeParse(body)` before invoking Prisma mutations. Keep Zod field optionality strictly synchronized with schema nullable fields.
9. ENUM DEFINITION SYNTAX: Define enums as top-level blocks without commas or quotes: `enum Role { ADMIN USER }` and use on fields as `role Role @default(USER)`. Never write TypeScript union strings (`role: "ADMIN" | "USER"`) in `.prisma` files.
10. SEED SCRIPT CONFIGURATION: Declare seed script in `package.json` under `"prisma": { "seed": "ts-node prisma/seed.ts" }` so `npx prisma db seed` locates it reliably.
11. TRANSACTIONAL MULTI-WRITE OPERATIONS: When performing multiple dependent mutations, always use `prisma.$transaction([prisma.order.create({...}), prisma.inventory.update({...})])` to guarantee atomic all-or-nothing execution.
12. INDEX DECLARATION FOR QUERY PERFORMANCE: Always add `@@index([status, createdAt])` at the model level for field combinations frequently used in `where` or `orderBy` clauses.
13. ROUTE HANDLER HTTP METHODS: App Router route handlers in `route.ts` must export named async functions per HTTP verb (`export async function GET(request: Request) { return NextResponse.json({...}); }`). Never use default export `handler(req, res)`."#;

pub const UI_DESIGN_FOUNDATION_RULEPACK: &str = r#"MOBILE-FIRST & RESPONSIVE UI DESIGN FOUNDATION RULES:
1. CONTAINER & SPACING DISCIPLINE: Wrap page content inside `<div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 py-8 w-full space-y-8">`. Never render raw unpadded content flush against the viewport edges.
2. PAGE HEADER FLEX ALIGNMENT: Every page header (containing a title/subtitle on the left and primary action button(s) on the right) MUST use `<div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 border-b border-slate-200/80 pb-6">`.
3. BUTTON & ICON INLINE-FLEX RULE: Every `<button>` or `<Link>` that contains an icon alongside text MUST include `inline-flex items-center justify-center gap-2` (e.g. `<button className="inline-flex items-center justify-center gap-2 bg-indigo-600 hover:bg-indigo-700 text-white font-semibold px-4 py-2.5 rounded-xl shadow-sm transition-colors">`). Without `inline-flex items-center`, SVG icons render as block elements and stack vertically above button text!
4. MOBILE-FIRST GRID CASCADE: Never use fixed multi-column grids (like bare `grid-cols-3`) without mobile breakpoints. Always cascade from 1 column on mobile: `grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6` (or `grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-6` for KPI stat cards).
5. RESPONSIVE TABLE WRAPPER: Always wrap `<table>` elements inside `<div className="w-full overflow-x-auto rounded-2xl border border-slate-200 bg-white shadow-sm">` so wide tables scroll horizontally on mobile devices without breaking page layout.
6. SAFE DATE FORMATTING: Dates in JSON responses or state may be ISO strings or Date objects. NEVER call `.toLocaleDateString()` directly on a property (e.g. `item.startDate.toLocaleDateString()` throws a TypeError when `startDate` is a string!). Always wrap with `new Date(item.startDate).toLocaleDateString()`."#;

pub const UI_NESTED_COLOR_CONTRAST_RULEPACK: &str = r#"SCOPED NESTED UI COLOR & SURFACE COMPATIBILITY RULES (ACTIVE ONLY WHEN STYLING/COLORING UI ELEMENTS):
1. PARENT-CHILD SURFACE CONTRAST CHECK: Whenever UI elements are nested inside one another (for example a card, panel, modal, table, badge, or input nested inside a dark or light container, OR a soft tinted box nested inside another card), explicitly inspect the color pair between parent background, child background, and child foreground text/icons/borders.
2. NEVER OVERLAP INCOMPATIBLE COLORS ON NESTED ELEMENTS: Never allow light or white text inherited from an outer dark container to render onto a light nested card, and never pair pale gray/muted text on a light/white surface or dark text on a dark surface.
3. EXPLICIT CONTRAST PAIRING: Whenever a nested UI container declares its own background surface (or uses semantic surface tokens such as `bg-surface` / `bg-muted`), explicitly pair it with an opposing, high-contrast foreground text color (`text-foreground` / `text-muted-foreground` or dark ink on light surfaces, light ink on dark surfaces) cohesive with the application's theme (>= 4.5:1 readability), including nested headings, body paragraphs, borders, placeholders, and interactive inputs (`<input>`, `<select>`, `<textarea>`)."#;

pub const METACOGNITIVE_ROLE_UI_AUDIT_RULEPACK: &str = r#"METACOGNITIVE ROLE-TO-UI AUDIT PROTOCOL (ACTIVE ONLY WHEN MULTIPLE USER ROLES EXIST OR ARE MODIFIED):
Before finalizing navigation, dashboards, or role-gated UI components, execute this 4-step audit:
1. ROLE INVENTORY: List every declared user role in the schema or specification (e.g. from Prisma `enum Role`).
2. CURRENT UI SUMMARY PER ROLE: Review what views, navigation items, KPIs, tables, forms, and action buttons currently exist for each role.
3. PER-ROLE CHANGE MATRIX (ADD / MODIFY / REMOVE-HIDE): Explicitly decide for EACH role:
   - ADD: missing role-dedicated sections, moderation/approval queues, admin/management panels, or self-service actions belonging to that role.
   - MODIFY: role-tailored metrics, labels, filters, and data visibility scopes fitting that role's responsibilities.
   - REMOVE / HIDE: privileged admin/financial/destructive controls or irrelevant panels that must NOT appear when operating as another role.
4. REACTIVE PERSPECTIVE SWITCHING: Synchronize the active role from `useSession()` and interactive Role Switcher events (`axon-role-change` + persisted local role key inside `useEffect`), so switching roles visibly updates the rendered UI rather than displaying one identical static view."#;

pub const METACOGNITIVE_UI_STATE_RULEPACK: &str = r#"METACOGNITIVE UI COMPONENT STATE & INTERACTION PROTOCOL (MANDATORY FOR ALL UI FILES):
You are writing a React UI component. Before emitting the JSX markup, you MUST follow this strict 3-phase cognitive sequence:

PHASE 1 — INTERACTIVE STATE & USER ACTION IDENTIFICATION:
Before writing the `return (...)` JSX block, systematically evaluate all interactive elements required by this component's specific domain logic (such as drawer or dialog toggles, navigation tabs, filter selections, text or numeric inputs, collection lists, and loading indicators). For every interactive element, determine its semantic category, exact type, and logical initial value:
- Binary toggles (visibility flags, open/closed controls, boolean switches): initialize with an explicit boolean (`false` or `true`).
- Discrete selectors (active tabs, category filters, text queries): initialize with an empty string or the first valid option.
- Ordered collections (data rows, selected identifier arrays, tag lists): initialize with a domain-realistic mock array or an empty array `[]`.
- Single records or nullable entities: initialize with `null` or a structured default object.

PHASE 2 — MANDATORY STATE DECLARATION (BEFORE ANY JSX):
Every single piece of reactive state MUST be explicitly declared via `useState(...)` at the very top of the component function body, immediately following external routing or session hooks, and strictly BEFORE any helper functions, event handlers, or JSX return statements.
Always ensure `import { useState } from 'react';` is present at the top of the file whenever local state is declared.

PHASE 3 — STRICT JSX USAGE ENFORCEMENT:
In the `return (...)` JSX block, every identifier referenced in an `onClick`, `onChange`, conditional expression, ternary condition, or property binding MUST strictly originate from one of these three explicit sources:
1. Declared in the component's props interface and destructured in the function signature.
2. Explicitly declared via a React hook (`useState`, `useMemo`, `useCallback`) in Phase 2.
3. Imported at the top of the file (components, icons, utilities).
NEVER emit JSX that references an undeclared identifier or an undeclared state setter. Every variable used in JSX conditions or handlers MUST exist in the component's local scope before the JSX return begins."#;

pub const UI_NAVBAR_RULEPACK: &str = r#"SCOPED NAVBAR, BRAND LOGO & HAMBURGER MENU RULES:
1. STICKY GLASSMORPHISM HEADER: Structure the navbar as `<header className="sticky top-0 z-50 w-full backdrop-blur-md bg-white/90 border-b border-slate-200/80 shadow-sm">` with an inner container `<div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 h-16 flex items-center justify-between gap-4">`.
2. INLINE SVG BRAND LOGO LOCKUP (NO BROKEN IMAGE FILES & NO HAMBURGER ICON IN BRAND BADGE):
   - NEVER use `<img src="/logo.png" />` or `<Image src="/logo.svg" />` (which cause 404 broken image icons), NEVER render plain unstyled text alone, and NEVER place a hamburger menu icon (`<HiMenu />`, `<FiMenu />`, `<HiOutlineMenu />`) inside the Brand Logo Mark Badge!
   - Always build a modern Brand Lockup inside `<Link href="/" prefetch={false} className="flex items-center gap-2.5 group shrink-0">`:
     a) Logo Mark Badge: `<div className="w-9 h-9 rounded-xl bg-gradient-to-br from-indigo-600 to-blue-600 flex items-center justify-center text-white shadow-md shadow-indigo-500/20">` containing a crisp inline `<svg className="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2"><path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" /></svg>`.
     b) Brand Wordmark: `<span className="text-lg font-extrabold tracking-tight text-slate-900">AppName</span>`.
3. DESKTOP NAVIGATION PILLS: Place desktop links inside `<div className="hidden md:flex items-center gap-1">`. Highlight the active route (`pathname === href` or `pathname?.startsWith(href)`) using pill styling `bg-indigo-50 text-indigo-600 font-semibold px-3.5 py-2 rounded-lg text-sm transition-colors`, and style inactive links with `text-slate-600 hover:text-slate-900 hover:bg-slate-100 px-3.5 py-2 rounded-lg text-sm font-medium transition-colors`.
4. STYLED AUTH / CTA ACTIONS: Place right-side actions inside `<div className="hidden md:flex items-center gap-3 shrink-0">`. Style Sign In as `<Link href="/login" prefetch={false} className="text-sm font-semibold text-slate-700 hover:text-indigo-600 px-3.5 py-2 rounded-lg transition-colors">` and Register / Primary CTA as `<Link href="/register" prefetch={false} className="inline-flex items-center justify-center bg-indigo-600 hover:bg-indigo-700 text-white text-sm font-semibold px-4 py-2 rounded-xl shadow-sm transition-colors">`.
5. FUNCTIONAL HAMBURGER MENU & MOBILE DRAWER:
   - Declare `const [isMobileMenuOpen, setIsMobileMenuOpen] = useState(false);`.
   - Render the mobile toggle button inside `<div className="flex md:hidden">`: `<button type="button" onClick={() => setIsMobileMenuOpen(!isMobileMenuOpen)} className="inline-flex items-center justify-center p-2 rounded-lg text-slate-600 hover:text-slate-900 hover:bg-slate-100 focus:outline-none" aria-label="Toggle Menu">` toggling between Hamburger and Close icons.
   - Immediately below the main header row, render the collapsible mobile drawer: `{isMobileMenuOpen && (<div className="md:hidden border-t border-slate-200 bg-white px-4 pt-3 pb-4 space-y-1.5 shadow-lg">...all navigation & auth <Link onClick={() => setIsMobileMenuOpen(false)} className="block px-3 py-2 rounded-lg text-base font-medium ...">...</div>)}`.
6. OPTIONAL PROPS FOR STANDALONE MOUNTING: `Navbar` is mounted in `RootLayout` as `<Navbar />` with no arguments. All props in `NavbarProps` MUST be optional (`user?: ... | null`) with safe default parameters (`const Navbar: React.FC<NavbarProps> = ({ user = null } = {}) =>`)."#;

pub const UI_FOOTER_RULEPACK: &str = r#"SCOPED FOOTER LAYOUT & COMPACTNESS RULES:
1. BAN TALL VERTICAL LINK STACKS & BAN BUTTON-STYLED LINKS: NEVER stack all footer links vertically in a single centered column (`flex-col items-center space-y-4` is STRICTLY FORBIDDEN), and NEVER style footer `<Link>` items as solid primary buttons (`bg-indigo-600`, `bg-teal-600`, `px-4 py-2.5`, `rounded-xl` are STRICTLY FORBIDDEN on footer links!).
2. COMPACT HORIZONTAL / MULTI-COLUMN FOOTER:
   - Use `<footer className="mt-auto w-full bg-slate-900 text-slate-400 border-t border-slate-800 py-8">`.
   - Inside `<div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 flex flex-col md:flex-row items-center justify-between gap-6">`:
     a) Left side: Compact Brand Lockup (small gradient rounded-lg icon + bold white brand name) and `<p className="text-xs text-slate-500 mt-1">&copy; {new Date().getFullYear()} Brand. All rights reserved.</p>`.
     b) Right side: `<nav className="flex flex-wrap items-center justify-center gap-x-6 gap-y-2 text-sm">` so all footer links sit horizontally in a single clean, compact row (`className="text-sm text-slate-400 hover:text-white transition-colors"`)."#;

pub const UI_PRIMITIVES_RULEPACK: &str = r#"SCOPED UI PRIMITIVES RULES (src/components/ui/*):
1. EXTEND NATIVE HTML ATTRIBUTES: Always extend standard React HTML interfaces (`export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement>`, `export interface CardProps extends React.HTMLAttributes<HTMLDivElement>`, `export interface InputProps extends React.InputHTMLAttributes<HTMLInputElement>`) and spread `{...props}` onto the underlying DOM element.
2. SAFE CLASSNAME DEFAULT & ASCHILD DESTRUCTURING: Always default `className = ''` in props destructuring (`({ className = '', children, ...props })`) so template literals never output `"undefined"`. In `button.tsx`, accept `asChild?: boolean` in `ButtonProps` and destructure it out (`{ asChild, variant = 'default', size = 'md', className = '', children, ...props }`) so `asChild` is never passed as an invalid DOM attribute to `<button>`.
3. POLISHED BASE CLASSES:
   - `Button`: `inline-flex items-center justify-center gap-2 rounded-xl font-semibold text-sm px-4 py-2.5 transition-all focus:outline-none disabled:opacity-50` with variants (`default`: `bg-indigo-600 text-white hover:bg-indigo-700 shadow-sm`, `outline`: `border border-slate-200 bg-white text-slate-700 hover:bg-slate-50`, `ghost`: `text-slate-600 hover:bg-slate-100`, `destructive`: `bg-rose-600 text-white hover:bg-rose-700`).
   - `Card`: `bg-white rounded-2xl border border-slate-200/80 shadow-sm` (`CardHeader`: `p-6 pb-3`, `CardTitle`: `text-lg font-bold text-slate-900`, `CardContent`: `p-6 pt-0`).
   - `Skeleton`: `animate-pulse rounded-xl bg-slate-200/80`.
4. MANDATORY DUAL EXPORTS: Export BOTH named and default exports (`export { Button }; export default Button;`)."#;

pub const UI_PAGE_AND_DASHBOARD_RULEPACK: &str = r#"SCOPED PAGE & DASHBOARD PREVIEW RESILIENCE RULES:
1. ZERO AUTH-WALL / ZERO INFINITE LOADING / ZERO LOGIN REDIRECT IN PREVIEW (CRITICAL):
   - NEVER block page rendering with `if (!session) return <div>Loading...</div>;` or `if (status === 'unauthenticated') return <Link href="/login">Log in</Link>;` or `if (loading) return <div>Loading...</div>;`, and NEVER redirect unauthenticated users away in `useEffect` (`if (!user) router.push('/login')` is STRICTLY FORBIDDEN)!
   - Users inspect and test all pages in Live Preview mode before logging in. Every page (`/dashboard`, `/courses`, `/mentorship`, `/employer`, `/pricing`, `/subscription`, etc.) MUST immediately render its complete, interactive UI with rich domain data even when `session` or `user` is null!
2. MANDATORY RICH INITIAL MOCK STATE (`INITIAL_MOCK_DATA`) IN PAGES AND HOOKS:
   - NEVER initialize domain lists, metrics, or cards with an empty array `useState([])` or `useState(null)` in either pages (`page.tsx`) or custom hooks (`src/hooks/use*.ts`)!
   - Always define a module-level constant (e.g. `const INITIAL_MOCK_ITEMS = [...]`) containing 4 to 6 realistic, domain-specific items (with realistic titles, descriptions, status badges, dates, and metrics tailored to the project's business domain) and initialize state with it: `const [items, setItems] = useState(INITIAL_MOCK_ITEMS);`.
3. UNCONDITIONAL FETCH WITH NON-EMPTY GUARD:
   - Inside `useEffect`, do NOT wrap `fetch('/api/...')` inside `if (session)`! Fetch unconditionally on mount with an empty dependency array `[]` (NEVER pass a non-memoized function or object into the `useEffect` dependency array, which causes an infinite re-render loop!), and only overwrite the initial mock state if `res.ok` and the API returns a non-empty array or valid object:
     ```tsx
     useEffect(() => {
       fetch('/api/projects')
         .then((res) => (res.ok ? res.json() : null))
         .then((data) => {
           if (Array.isArray(data) && data.length > 0) setProjects(data);
         })
         .catch(() => {});
     }, []);
     ```
4. INTERACTIVE OPTIMISTIC CRUD WORKFLOWS & BOOLEAN MODAL TOGGLES:
   - When the user clicks "New / Add / Create / Request", toggle a dedicated boolean state (`const [isFormOpen, setIsFormOpen] = useState(false);`) to open the modal/form (NEVER guard form visibility on non-empty input fields like `{newRequest.mentorId && (...)}` which prevents the form from ever opening!).
   - On form submit, perform an optimistic state update (`setItems((prev) => [newItem, ...prev])`) alongside the `fetch` call so the UI responds instantaneously in Live Preview!
5. DIRECT HOOK IMPORTS:
   - Import custom hooks directly from their module file (e.g. `import { useCourse } from '@/hooks/useCourse';`), NOT from a barrel `'@/hooks'`."#;

pub const UI_ANALYTICS_AND_CHARTS_RULEPACK: &str = r##"SCOPED ANALYTICS, KPI & DATA VISUALIZATION RULES:
1. PRE-POPULATED INTERACTIVE CHART STATE (NEVER EMPTY):
   - NEVER initialize chart state with empty arrays! Provide 6 to 12 realistic domain data points (time-series periods, categories, or status buckets) and interactive timeframe/segment filters (`7D`, `30D`, `90D`, `1Y`) plus breakdown controls that update KPI metrics and chart series together.
   - Prefer `recharts` (`ResponsiveContainer`, `AreaChart`, `Area`, `BarChart`, `Bar`, `PieChart`, `Pie`, `Cell`, `XAxis`, `YAxis`, `CartesianGrid`, `Tooltip`, `Legend`) inside an explicit-height container (`<div className="h-72 w-full">`) with subtle low-contrast dashed gridlines matching the active light or dark surface palette, rounded bar tops (`radius={[6, 6, 0, 0]}`), and distinct accent colors from the project's visual archetype.
   - HUMAN-READABLE CHART AXIS LABELS: NEVER render raw database CUIDs (`cmx0...`) on `XAxis` ticks! Always map X-axis keys to clean names/labels (e.g. `item.user?.name || item.name || item.title || ('Group #' + (i + 1))` or formatted short dates `'Nov 28'`).
   - NEVER hide a chart behind `if (error) return <div>Error...</div>` or invent unverified `/api/...` sub-endpoints!
2. HIGH-DENSITY EXECUTIVE ANALYTICS & BENTO VISUALIZATION STRUCTURE:
   - CLEAN ADAPTIVE KPI CARDS (NO SOLID ACCENT BLOCKS BEHIND NUMBERS): Top KPI Strip MUST use `grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4` inside themed surface cards matching the project's visual archetype (light or dark surface + crisp border + subtle shadow). NEVER apply solid saturated background fill classes onto KPI number `<p>`/`<h3>` elements! Render KPI values in crisp `tabular-nums` typography (`text-2xl sm:text-3xl font-extrabold tracking-tight tabular-nums`) alongside an archetype-tinted icon badge, compact percentage delta pill, and optional micro progress/comparison meter (`w-full h-1.5 rounded-full`).
   - Rich Multi-Widget Density: Pair the primary visualization (`lg:col-span-2`) alongside a secondary breakdown widget (`lg:col-span-1` — e.g. distribution bars, priority/status counts, queue list, or live activity feed) matching the features in the specification."##;

pub const UI_COMPONENT_COMPOSITION_RULEPACK: &str = r#"SCOPED COMPONENT-FIRST COMPOSITION & PROP SAFETY RULES:
1. CHILD COMPONENT DESIGN (under `src/components/**`):
   - Focus deeply on ONE rich, cohesive UI responsibility (e.g., an interactive chart widget, a sortable/filterable data table, a slide-over form drawer, or a custom domain workspace panel).
   - Export an explicit `export interface <ComponentName>Props { ... }` where ALL non-essential props are OPTIONAL with realistic domain defaults so parent pages never break with missing-prop TS2739 errors.
   - ALWAYS export BOTH a named export (`export function <ComponentName>`) AND a default export (`export default <ComponentName>`).
2. PAGE COMPOSITION (for `page.tsx` files):
   - NEVER cram an entire complex view into 3 plain text boxes and a bare `<ul>`, and NEVER restrict workspace dashboards to narrow `max-w-3xl` / `max-w-2xl` columns — ALWAYS use `w-full max-w-7xl mx-auto` or full container width!
   - Compose the available child components shown in PROJECT CONTEXT (using their EXACT import paths and prop names) into a dense, cohesive multi-section layout (header + full-width KPI strip + primary visualization/canvas row + interactive table/workflow + real working creation modal or `<Link href="/<resource>/new">`).
   - LAYOUT PROPORTIONS: NEVER nest a multi-card KPI/metrics component inside a narrow 1/3 column alongside charts; place the KPI summary strip in its own full-width row (`w-full`) above a 2-column visualization row (`grid-cols-1 lg:grid-cols-3 gap-6` where the primary chart spans `lg:col-span-2` and the secondary feed/breakdown spans `lg:col-span-1`).
   - NEVER render empty placeholder modals (`{/* Form fields here */}`): either render real working `<input>`/`<select>` fields wired to `POST /api/...`, or make `+ New ...` a `<Link href="/<resource>/new">`!
   - Wire shared filter state (search query, status tab, timeframe selector) cleanly from the page down into child components so the entire screen reacts cohesively."#;

pub const UI_DATA_TABLE_AND_FORMS_RULEPACK: &str = r#"SCOPED INTERACTIVE DATA TABLE & RICH FORM WORKFLOW RULES:
1. ACTIONABLE DATA TABLE:
   - Include a toolbar above the table with: live search input, status/category filter tabs with item count badges (`All (12)`, `Active (7)`, etc.), sort selector or clickable sortable column headers, and a primary `+ New ...` CTA button.
   - Render semantic status pills (color-coded badges), formatted currency/date/metric columns (`tabular-nums`), and an inline action column (e.g., View/Edit, quick status transition button, or Delete with optimistic update).
   - Wrap the table in `overflow-x-auto` and include clean pagination or row-count summary in the table footer.
2. RICH FORMS & DRAWERS:
   - Open creation/editing forms in a dedicated modal or right-side slide-over drawer controlled by a clean boolean state (`isDrawerOpen`), with logical field groups, inline validation feedback, loading/disabled submit state, and immediate optimistic UI update alongside the API call."#;

pub const UI_WORKSPACE_LAYOUT_RULEPACK: &str = r#"SCOPED NESTED WORKSPACE LAYOUT RULES (`src/app/dashboard/layout.tsx`):
1. TRUE APP WORKSPACE SHELL (NO `<html>` / `<body>` TAGS!):
   - NEVER render `<html>`, `<head>`, or `<body>` tags inside a nested layout (`src/app/dashboard/layout.tsx`) — only the root `src/app/layout.tsx` renders `<html>`/`<body>`!
   - Render a clean full-height workspace shell (`<div className="min-h-screen flex ...">`) with a collapsible left Sidebar (grouped navigation sections with icons, active link highlight via `usePathname()`, and ONLY verified routes from VERIFIED APPLICATION ROUTES) plus a sticky top Command Bar (page context/search input, quick action link/button, notification indicator, and account link).
   - Render `{children}` inside a full-width `<main className="flex-1 min-w-0 p-4 sm:p-6 lg:p-8">` container without redundant marketing footers.
   - Export ONLY `export default function DashboardLayout({ children }: { children: React.ReactNode })` (standard Next.js App Router layout)."#;

#[derive(Debug, Clone, Default)]
pub struct FileSemanticProfile {
    pub role: String,
    pub capabilities: Vec<String>,
    pub is_child_component: bool,
    pub is_page: bool,
    pub is_workspace_layout: bool,
    pub needs_charts_or_kpi: bool,
    pub needs_data_table: bool,
    pub needs_complex_form: bool,
    pub needs_nav_integrity: bool,
    pub is_footer: bool,
    pub is_ui_primitive: bool,
    pub is_auth_screen: bool,
}

/// Resolves semantic role & UI capabilities for a file using explicit Architect metadata first,
/// falling back cleanly to structural + description-level semantics (eliminating brittle filename-only rules).
pub fn resolve_file_semantic_profile(
    file_path: &str,
    desc: &str,
    explicit_role: Option<&str>,
    explicit_caps: &[String],
) -> FileSemanticProfile {
    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let desc_low = desc.to_lowercase();
    let role_low = explicit_role.unwrap_or("").trim().to_lowercase();
    let caps_low: Vec<String> = explicit_caps
        .iter()
        .map(|c| c.trim().to_lowercase())
        .filter(|c| !c.is_empty())
        .collect();
    let has_cap = |needle: &str| caps_low.iter().any(|c| c == needle || c.contains(needle));

    let is_page = path_lower.ends_with("/page.tsx")
        || path_lower.ends_with("/page.jsx")
        || path_lower == "page.tsx"
        || path_lower == "page.jsx";
    let is_layout = path_lower.ends_with("/layout.tsx") || path_lower.ends_with("/layout.jsx");
    let is_root_layout = path_lower == "src/app/layout.tsx"
        || path_lower == "app/layout.tsx"
        || path_lower == "src/app/layout.jsx"
        || path_lower == "app/layout.jsx";
    let is_workspace_layout = (is_layout && !is_root_layout)
        || role_low == "workspace_shell"
        || role_low == "workspace_layout";
    let is_child_component = !is_page
        && !is_layout
        && (path_lower.contains("/components/") || path_lower.starts_with("components/"));
    let is_ui_primitive = path_lower.contains("components/ui/") || role_low == "ui_primitive";
    let is_auth_screen = path_lower.contains("/login")
        || path_lower.contains("/register")
        || path_lower.contains("/signup")
        || role_low == "auth_screen";
    let is_marketing_static = path_lower.contains("/about")
        || path_lower.contains("/legal")
        || path_lower.contains("/blog")
        || role_low == "marketing_page";
    let is_footer = path_lower.ends_with("footer.tsx")
        || path_lower.ends_with("footer.jsx")
        || role_low == "footer";
    let needs_nav_integrity = is_workspace_layout
        || path_lower.contains("navbar")
        || path_lower.contains("sidebar")
        || path_lower.contains("header")
        || path_lower.contains("/nav")
        || role_low == "navigation";

    let is_dashboard_or_overview = role_low == "operational_overview"
        || role_low == "analytics_view"
        || role_low == "executive_overview"
        || role_low == "control_plane"
        || (is_page && path_lower.contains("/dashboard"))
        || (is_child_component && path_lower.contains("/dashboard/"));

    let needs_charts_or_kpi = !is_auth_screen
        && !is_marketing_static
        && !is_footer
        && !is_ui_primitive
        && (is_dashboard_or_overview
            || has_cap("interactive_charts")
            || has_cap("kpi_metrics")
            || has_cap("data_viz")
            || has_cap("analytics")
            || desc_low.contains("chart")
            || desc_low.contains("graph")
            || desc_low.contains("kpi")
            || desc_low.contains("analytics")
            || desc_low.contains("telemetry")
            || desc_low.contains("utilization")
            || desc_low.contains("forecast")
            || desc_low.contains("revenue")
            || path_lower.contains("analytics")
            || path_lower.contains("chart")
            || path_lower.contains("metric"));

    let needs_data_table = !is_auth_screen
        && !is_marketing_static
        && !is_footer
        && !is_ui_primitive
        && (role_low == "data_management_view"
            || role_low == "operational_overview"
            || has_cap("actionable_data_table")
            || has_cap("filterable_table")
            || has_cap("data_grid")
            || desc_low.contains("table")
            || desc_low.contains("grid")
            || desc_low.contains("filter")
            || desc_low.contains("management")
            || desc_low.contains("directory")
            || desc_low.contains("inventory")
            || desc_low.contains("schedule")
            || (is_page && !path_lower.ends_with("src/app/page.tsx") && !path_lower.ends_with("app/page.tsx") && !path_lower.contains("/pricing")));

    let needs_complex_form = !is_auth_screen
        && !is_marketing_static
        && !is_footer
        && !is_ui_primitive
        && (role_low == "complex_form_workflow"
            || has_cap("multi_step_form")
            || has_cap("form_drawer")
            || desc_low.contains("form")
            || desc_low.contains("drawer")
            || desc_low.contains("wizard")
            || desc_low.contains("create")
            || desc_low.contains("modal"));

    let resolved_role = if !role_low.is_empty() {
        role_low
    } else if is_workspace_layout {
        "workspace_shell".to_string()
    } else if is_dashboard_or_overview {
        "operational_overview".to_string()
    } else if is_child_component {
        "domain_component".to_string()
    } else if is_page {
        "domain_page".to_string()
    } else {
        "general_ui".to_string()
    };

    FileSemanticProfile {
        role: resolved_role,
        capabilities: caps_low,
        is_child_component,
        is_page,
        is_workspace_layout,
        needs_charts_or_kpi,
        needs_data_table,
        needs_complex_form,
        needs_nav_integrity,
        is_footer,
        is_ui_primitive,
        is_auth_screen,
    }
}

/// Mikro-Faza 2: Elastic Manifest Budget & Feature Ledger (`feature_ledger.json`).
/// Compiles user requirements (from `manifest.features`, `softwareSpecs`, or long A4 bulleted descriptions)
/// into trackable Feature IDs (`F01`..`FN`) and scales the Architect's file & token budget organically
/// without hardcoding domain templates or capping legitimate feature-rich specifications.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureLedgerItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub status: String,
    pub mapped_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElasticManifestPlan {
    pub complexity_tier: String,
    pub target_min_files: usize,
    pub target_max_files: usize,
    pub manifest_num_predict: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureLedger {
    pub project_name: String,
    pub complexity_tier: String,
    pub target_min_files: usize,
    pub target_max_files: usize,
    pub total_features: usize,
    pub mapped_features: usize,
    pub implemented_features: usize,
    pub coverage_pct: f64,
    pub items: Vec<FeatureLedgerItem>,
}

fn push_unique_ledger_feature(
    items: &mut Vec<FeatureLedgerItem>,
    seen: &mut std::collections::HashSet<String>,
    raw_title: &str,
    source: &str,
) {
    if items.len() >= 80 {
        return;
    }
    let cleaned = raw_title
        .trim()
        .trim_start_matches(|c: char| matches!(c, '-' | '*' | '•' | '–' | '—'))
        .trim();
    // Strip leading numbering like "1. " or "12) "
    let stripped = if let Some(pos) = cleaned.find(|c: char| c == '.' || c == ')') {
        if pos > 0 && pos <= 3 && cleaned[..pos].chars().all(|c| c.is_ascii_digit()) {
            cleaned[pos + 1..].trim()
        } else {
            cleaned
        }
    } else {
        cleaned
    };
    if stripped.chars().count() < 6 {
        return;
    }
    let title: String = if stripped.chars().count() > 140 {
        format!("{}...", stripped.chars().take(137).collect::<String>())
    } else {
        stripped.to_string()
    };
    let key = title.to_lowercase();
    if seen.insert(key) {
        let id = format!("F{:02}", items.len() + 1);
        items.push(FeatureLedgerItem {
            id,
            title,
            source: source.to_string(),
            status: "planned".to_string(),
            mapped_files: Vec::new(),
        });
    }
}

pub fn compile_feature_ledger(
    manifest: &Value,
    project_name: &str,
    project_description: &str,
    base_manifest_num_predict: u32,
    profile_tier: &str,
) -> (FeatureLedger, ElasticManifestPlan) {
    let mut items: Vec<FeatureLedgerItem> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. Explicit manifest.features (array of strings or objects)
    if let Some(arr) = manifest
        .get("features")
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("features")))
        .and_then(|v| v.as_array())
    {
        for entry in arr {
            if let Some(s) = entry.as_str() {
                push_unique_ledger_feature(&mut items, &mut seen, s, "manifest_feature");
            } else if let Some(obj) = entry.as_object() {
                let title = obj
                    .get("title")
                    .or_else(|| obj.get("name"))
                    .or_else(|| obj.get("description"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                push_unique_ledger_feature(&mut items, &mut seen, title, "manifest_feature");
            }
        }
    }

    // 2. softwareSpecs.dataViews & services
    let mut extra_spec_chars = 0usize;
    if let Some(specs) = manifest.get("softwareSpecs") {
        if let Some(views) = specs.get("dataViews").and_then(|v| v.as_array()) {
            for view in views {
                let entity = view.get("entityName").and_then(|v| v.as_str()).unwrap_or("").trim();
                let vtype = view.get("viewType").and_then(|v| v.as_str()).unwrap_or("view").trim();
                let vdesc = view.get("description").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !entity.is_empty() {
                    let label = if vdesc.is_empty() {
                        format!("{} ({})", entity, vtype)
                    } else {
                        format!("{} ({}): {}", entity, vtype, vdesc)
                    };
                    push_unique_ledger_feature(&mut items, &mut seen, &label, "data_view");
                }
            }
        }
        if let Some(services) = specs.get("services").and_then(|v| v.as_array()) {
            for svc in services {
                if let Some(s) = svc.as_str() {
                    if !s.trim().is_empty() {
                        push_unique_ledger_feature(
                            &mut items,
                            &mut seen,
                            &format!("Integration: {}", s.trim()),
                            "service",
                        );
                    }
                }
            }
        }
        if let Some(ci) = specs.get("customInstructions").and_then(|v| v.as_str()) {
            extra_spec_chars += ci.chars().count();
            let before_ci_len = items.len();
            let is_markdown_noise_line = |line: &str| -> bool {
                let t = line.trim();
                if t.is_empty() || t == "$$" || t.starts_with("$$") && t.ends_with("$$") {
                    return true;
                }
                if t.chars().all(|c| matches!(c, '-' | '*' | '_' | '=' | '|' | ' ')) {
                    return true;
                }
                if t.starts_with('|') && t.contains("---") {
                    return true;
                }
                if t.starts_with('|') {
                    let cells: Vec<&str> = t
                        .trim_matches('|')
                        .split('|')
                        .map(|c| c.trim())
                        .filter(|c| !c.is_empty())
                        .collect();
                    if !cells.is_empty() && cells.iter().all(|c| c.split_whitespace().count() <= 2 && c.chars().count() <= 18) {
                        return true;
                    }
                }
                let cleaned_heading = t.trim_start_matches(|c: char| c == '#' || c == ' ');
                if t.starts_with('#') && cleaned_heading.split_whitespace().count() < 3 {
                    return true;
                }
                false
            };
            let clean_ledger_markdown_line = |raw: &str| -> String {
                raw.trim()
                    .trim_start_matches(|c: char| matches!(c, '#' | '*' | '-' | '|' | ' '))
                    .replace("**", "")
                    .trim_end_matches('|')
                    .trim()
                    .to_string()
            };
            for line in ci.lines() {
                if items.len().saturating_sub(before_ci_len) >= 24 {
                    break;
                }
                let trimmed = line.trim();
                if is_markdown_noise_line(trimmed) {
                    continue;
                }
                for part in trimmed.split(';') {
                    if items.len().saturating_sub(before_ci_len) >= 24 {
                        break;
                    }
                    let cleaned = clean_ledger_markdown_line(part);
                    if cleaned.chars().count() >= 14 {
                        push_unique_ledger_feature(&mut items, &mut seen, &cleaned, "custom_instruction");
                    }
                }
            }
        }
    }

    // 3. Structured lines, bullets, or clauses from project_description (supports 2-page A4 specs!)
    let desc_lines: Vec<&str> = project_description
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if desc_lines.len() >= 3 {
        for line in desc_lines {
            push_unique_ledger_feature(&mut items, &mut seen, line, "spec_line");
        }
    } else if !project_description.trim().is_empty() {
        for clause in project_description.split(|c| c == ';' || c == '.' || c == '\n') {
            let trimmed = clause.trim();
            if trimmed.chars().count() >= 14 {
                push_unique_ledger_feature(&mut items, &mut seen, trimmed, "spec_clause");
            }
        }
    }

    let total_features = items.len();
    let total_spec_chars = project_description.chars().count() + extra_spec_chars;

    let explicit_tier = manifest
        .get("complexityTier")
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("complexityTier")))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase());

    let complexity_tier = match explicit_tier.as_deref() {
        Some("enterprise") | Some("enterprise_a4") | Some("a4") => "enterprise".to_string(),
        Some("professional") | Some("pro") => "professional".to_string(),
        Some("standard") | Some("basic") => "standard".to_string(),
        _ => {
            if total_features >= 22 || total_spec_chars >= 1800 {
                "enterprise".to_string()
            } else if total_features >= 9 || total_spec_chars >= 600 {
                "professional".to_string()
            } else {
                "standard".to_string()
            }
        }
    };

    let (target_min_files, target_max_files, manifest_num_predict) = match complexity_tier.as_str() {
        "enterprise" => {
            let num_predict = if profile_tier == "high-end-gpu" {
                base_manifest_num_predict.max(10240)
            } else {
                base_manifest_num_predict.max(8192)
            };
            (45usize, 90usize, num_predict)
        }
        "professional" => {
            let num_predict = if profile_tier == "high-end-gpu" {
                base_manifest_num_predict.max(8192)
            } else {
                base_manifest_num_predict.max(7168)
            };
            (30usize, 55usize, num_predict)
        }
        _ => (20usize, 38usize, base_manifest_num_predict),
    };

    let plan = ElasticManifestPlan {
        complexity_tier: complexity_tier.clone(),
        target_min_files,
        target_max_files,
        manifest_num_predict,
    };

    let ledger = FeatureLedger {
        project_name: project_name.to_string(),
        complexity_tier,
        target_min_files,
        target_max_files,
        total_features,
        mapped_features: 0,
        implemented_features: 0,
        coverage_pct: 0.0,
        items,
    };

    (ledger, plan)
}

pub fn format_feature_ledger_for_expansion(ledger: &FeatureLedger) -> String {
    if ledger.items.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\nFEATURE LEDGER CONTRACT ({} requested capabilities — Complexity Tier: {}):\n",
        ledger.total_features, ledger.complexity_tier
    );
    for item in ledger.items.iter().take(60) {
        out.push_str(&format!("- [{}] {}\n", item.id, item.title));
    }
    out.push_str(
        "TRACEABILITY RULE: For each domain file in your JSON array, optionally include `\"implementsFeatures\": [\"F01\", ...]` linking it to the Feature IDs above. Ensure EVERY Feature ID is backed by real pages, components, APIs, or Prisma models — never drop requested features due to artificial file limits.\n",
    );
    out
}

fn extract_feature_match_tokens(text: &str) -> std::collections::HashSet<String> {
    const STOPWORDS: &[&str] = &[
        "with", "from", "that", "this", "have", "will", "your", "into", "over", "each", "also",
        "only", "when", "where", "should", "must", "need", "needs", "using", "based", "support",
        "supports", "system", "platform", "application", "project", "feature", "features", "page",
        "pages", "view", "views", "data", "user", "users", "management", "manage", "integration",
    ];
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 4 && !STOPWORDS.contains(w))
        .map(|w| w.to_string())
        .collect()
}

pub fn reconcile_feature_ledger_with_files(
    ledger: &mut FeatureLedger,
    files: &[Value],
    proj_dir: Option<&std::path::Path>,
) {
    let mut explicit_by_fid: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let mut file_index: Vec<(String, std::collections::HashSet<String>)> = Vec::new();

    for f in files {
        let Some(raw_path) = f.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let norm_path = raw_path.trim().replace('\\', "/").trim_start_matches("./").to_string();
        if norm_path.is_empty() {
            continue;
        }
        if let Some(fids) = f.get("implementsFeatures").and_then(|v| v.as_array()) {
            for fid_val in fids {
                if let Some(fid) = fid_val.as_str() {
                    let key = fid.trim().to_uppercase();
                    if !key.is_empty() {
                        let entry = explicit_by_fid.entry(key).or_default();
                        if !entry.contains(&norm_path) {
                            entry.push(norm_path.clone());
                        }
                    }
                }
            }
        }
        let desc = f.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let ui_elems = f
            .get("uiElements")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let combined = format!("{} {} {}", norm_path, desc, ui_elems);
        file_index.push((norm_path, extract_feature_match_tokens(&combined)));
    }

    let mut mapped_count = 0usize;
    let mut implemented_count = 0usize;

    for item in &mut ledger.items {
        let mut matched: Vec<String> = explicit_by_fid
            .get(&item.id.to_uppercase())
            .cloned()
            .unwrap_or_default();

        if matched.is_empty() {
            let f_tokens = extract_feature_match_tokens(&item.title);
            let min_overlap = if f_tokens.len() <= 2 { 1 } else { 2 };
            if !f_tokens.is_empty() {
                let mut scored: Vec<(usize, String)> = file_index
                    .iter()
                    .filter_map(|(path, fset)| {
                        let overlap = f_tokens.intersection(fset).count();
                        if overlap >= min_overlap {
                            Some((overlap, path.clone()))
                        } else {
                            None
                        }
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                for (_, p) in scored.into_iter().take(4) {
                    if !matched.contains(&p) {
                        matched.push(p);
                    }
                }
            }
        }

        item.mapped_files = matched;
        if !item.mapped_files.is_empty() {
            mapped_count += 1;
            let on_disk = proj_dir.map_or(false, |dir| {
                item.mapped_files.iter().any(|rel| {
                    let full = dir.join(rel);
                    full.is_file()
                        && std::fs::metadata(&full).map(|m| m.len() > 20).unwrap_or(false)
                })
            });
            if on_disk {
                item.status = "implemented".to_string();
                implemented_count += 1;
            } else {
                item.status = "mapped".to_string();
            }
        } else {
            item.status = "planned".to_string();
        }
    }

    ledger.total_features = ledger.items.len();
    ledger.mapped_features = mapped_count;
    ledger.implemented_features = implemented_count;
    ledger.coverage_pct = if ledger.total_features == 0 {
        100.0
    } else {
        ((mapped_count as f64 / ledger.total_features as f64) * 1000.0).round() / 10.0
    };
}

pub fn save_feature_ledger(proj_dir: &std::path::Path, ledger: &FeatureLedger) {
    let axiom_dir = proj_dir.join(".axon");
    let _ = std::fs::create_dir_all(&axiom_dir);
    if let Ok(json_str) = serde_json::to_string_pretty(ledger) {
        let _ = std::fs::write(axiom_dir.join("feature_ledger.json"), json_str);
    }
}

pub fn format_assigned_features_for_file(
    ledger: &FeatureLedger,
    file_path: &str,
    file_spec: &Value,
) -> String {
    if ledger.items.is_empty() {
        return String::new();
    }
    let norm_owned = file_path.trim().replace('\\', "/");
    let norm = norm_owned.trim_start_matches("./");
    let explicit_ids: std::collections::HashSet<String> = file_spec
        .get("implementsFeatures")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_uppercase()))
                .collect()
        })
        .unwrap_or_default();

    let mut assigned: Vec<String> = Vec::new();
    for item in &ledger.items {
        let is_assigned = explicit_ids.contains(&item.id.to_uppercase())
            || item.mapped_files.iter().any(|p| p == norm);
        if is_assigned {
            assigned.push(format!("- [{}] {}", item.id, item.title));
            if assigned.len() >= 8 {
                break;
            }
        }
    }

    if assigned.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nAssigned Feature Requirements for THIS file (implement faithfully with real logic/UI):\n{}",
            assigned.join("\n")
        )
    }
}

pub fn resolve_design_archetype_by_domain(dom: &str) -> String {
    let (archetype_name, bg_surface, card_surface, primary_cta, badge_style, aesthetic_notes) = match dom {
        "iot" => (
            "Industrial, Field Engineering, IoT & Telemetry Command",
            "bg-slate-950 text-slate-100",
            "bg-slate-900/90 border border-amber-500/20 rounded-2xl p-6 shadow-xl hover:border-amber-400/50 transition-all",
            "inline-flex items-center justify-center gap-2 bg-amber-500 hover:bg-amber-400 text-slate-950 font-bold px-5 py-2.5 rounded-xl shadow-lg shadow-amber-500/20 transition-all",
            "bg-amber-500/10 text-amber-300 border border-amber-500/30 px-2.5 py-0.5 rounded-full text-xs font-mono font-semibold",
            "Design with field-command precision: dark slate telemetry surfaces, amber/cyan status indicators, monospace measurement values, tolerance gauges, and a 4-stage Field Ingestion -> Automated Check -> Dispatch -> Compliance workflow."
        ),
        "fintech" => (
            "FinTech, Ledger, Invoicing & Capital Precision",
            "bg-slate-950 text-slate-100",
            "bg-slate-900/80 backdrop-blur-md border border-slate-800 rounded-2xl p-6 shadow-xl hover:border-emerald-500/40 transition-all",
            "inline-flex items-center justify-center gap-2 bg-emerald-500 hover:bg-emerald-400 text-slate-950 font-semibold px-5 py-2.5 rounded-xl shadow-lg shadow-emerald-500/20 transition-all",
            "bg-emerald-500/10 text-emerald-400 border border-emerald-500/25 px-2.5 py-0.5 rounded-full text-xs font-semibold",
            "Emphasize institutional ledger clarity: high-contrast currency typography, reconciliation previews, audit-trail security badges (SOC2/ISO), and emerald/indigo accents."
        ),
        "devtools" => (
            "Developer Tools, Interop & Security Infrastructure",
            "bg-zinc-950 text-zinc-100",
            "bg-zinc-900/90 border border-zinc-800 rounded-2xl p-6 shadow-xl hover:border-violet-500/40 transition-all",
            "inline-flex items-center justify-center gap-2 bg-gradient-to-r from-violet-600 to-cyan-600 hover:from-violet-500 hover:to-cyan-500 text-white font-semibold px-5 py-2.5 rounded-xl shadow-lg shadow-violet-500/20 transition-all",
            "bg-cyan-500/10 text-cyan-300 border border-cyan-500/25 px-2.5 py-0.5 rounded-full text-xs font-mono font-semibold",
            "Use developer-native visual cues: interactive protocol/connector inspectors, latency badges, clean code/schema hierarchy, and violet/cyan accents."
        ),
        "ecommerce" => (
            "Conversion Marketplace, Commerce & Hospitality (Airbnb / Shopify Editorial Aesthetic)",
            "bg-stone-50 text-slate-900",
            "bg-white rounded-2xl border border-stone-200/90 shadow-sm hover:shadow-lg transition-all duration-200 overflow-hidden p-6",
            "inline-flex items-center justify-center gap-2 bg-rose-600 hover:bg-rose-700 text-white font-semibold px-5 py-2.5 rounded-xl shadow-sm transition-all",
            "bg-amber-50 text-amber-800 border border-amber-200 px-2.5 py-0.5 rounded-full text-xs font-semibold",
            "Emphasize warm editorial curation: listing/product cards, verified ratings, transparent pricing pills, category filters, and buyer-protection assurance."
        ),
        "health" => (
            "Calm & Trustworthy HealthTech / Clinical / EdTech System",
            "bg-slate-50 text-slate-900",
            "bg-white rounded-2xl border border-teal-100/90 shadow-sm hover:shadow-md transition-all p-6",
            "inline-flex items-center justify-center gap-2 bg-teal-600 hover:bg-teal-700 text-white font-semibold px-5 py-2.5 rounded-xl shadow-sm transition-all",
            "bg-teal-50 text-teal-700 border border-teal-200 px-2.5 py-0.5 rounded-full text-xs font-semibold",
            "Use calm clinical/academic clarity: teal/sky/emerald palettes, accessible typography, progression meters, and HIPAA/GDPR privacy trust assurances."
        ),
        _ => (
            "Executive B2B SaaS & Collaborative Workspace (Linear / Stripe / Vercel Aesthetic)",
            "bg-slate-50 text-slate-900",
            "bg-white rounded-2xl border border-slate-200/80 shadow-sm hover:shadow-md transition-all duration-200 p-6",
            "inline-flex items-center justify-center gap-2 bg-indigo-600 hover:bg-indigo-700 text-white font-semibold px-5 py-2.5 rounded-xl shadow-sm transition-colors",
            "bg-indigo-50 text-indigo-700 border border-indigo-200/60 px-2.5 py-0.5 rounded-full text-xs font-semibold",
            "Use crisp Bento surfaces over a slate-50 canvas, subtle borders, team KPI velocity badges, and structured editorial hierarchy."
        ),
    };

    format!(
        "APPLICATION DESIGN SYSTEM ARCHETYPE ({}):\n\
         - Page Canvas / Background: `{}`\n\
         - Card & Surface Style: `{}`\n\
         - Primary Action Button Style: `{}`\n\
         - Status / Tag Badge Style: `{}`\n\
         - Visual Direction: {}\n\n",
        archetype_name, bg_surface, card_surface, primary_cta, badge_style, aesthetic_notes
    )
}

pub fn resolve_design_archetype_prompt(project_name: &str, project_description: &str, category: &str) -> String {
    let dom = crate::variant_cache::detect_domain_key(project_name, project_description, category);
    resolve_design_archetype_by_domain(dom)
}

pub fn get_project_design_archetype_from_dir(proj_dir: &std::path::Path) -> String {
    let mut proj_name = String::new();
    let mut proj_desc = String::new();
    let mut category = String::new();

    let cp_path = proj_dir.join(".axon").join("generation_state.json");
    if cp_path.exists() {
        if let Ok(content) = fs::read_to_string(&cp_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                proj_name = val.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                proj_desc = val.get("projectDescription").and_then(|v| v.as_str()).unwrap_or("").to_string();
            }
        }
    }

    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    if lbg_path.exists() {
        if let Ok(content) = fs::read_to_string(&lbg_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(cat) = val.get("projectSpecification").and_then(|s| s.get("category")).and_then(|c| c.as_str()) {
                    category = cat.to_string();
                }
            }
        }
    }

    let dom = crate::variant_cache::resolve_project_domain_key(Some(proj_dir), &proj_name, &proj_desc, &category);
    resolve_design_archetype_by_domain(dom)
}

pub fn resolve_ux_flow_for_domain(dom: &str, project_type: &str, copy_voice: String) -> (String, String, bool) {
    let pt_low = project_type.trim().to_lowercase();
    let is_desktop = pt_low == "electron" || crate::templates_tauri::is_tauri_project_type(&pt_low);

    let flow_rules = if is_desktop {
        "DESKTOP WORKBENCH UX FLOW (NOT a Marketing Website!):\n\
         - Application launches directly into a native Desktop Workspace Shell with fixed left Tool/Module Rail, compact top Command Bar (quick search + status indicator + primary Run/New action), main interactive workspace canvas, and a thin bottom Status Bar.\n\
         - ZERO marketing landing hero banners, ZERO multi-column marketing footers, and ZERO marketing FAQ accordions on `/`.\n\
         - Prioritize density, keyboard-friendly actions, master-detail split panels, live inspection logs/tables, and native desktop controls."
            .to_string()
    } else {
        match dom {
            "ecommerce" => "DOMAIN WEB UX FLOW — COMMERCE / MARKETPLACE / BOOKING:\n\
                 - Root `/` opens with a curated Editorial Search & Category Filter Hero (destination/category pills, instant search input, trust assurance) followed directly by an interactive Featured Listings/Catalog Grid with pricing, availability badges, ratings, and a working Slide-over Cart / Booking Drawer.\n\
                 - Emphasize visual browsing, filter facets, comparison, and effortless checkout/reservation UX over generic SaaS KPI boxes.".to_string(),
            "health" => "DOMAIN WEB UX FLOW — HEALTHTECH / CLINICAL / EDTECH:\n\
                 - Root `/` opens with a calm Care/Learning Split Hero featuring a Quick Triage / Booking / Course Finder widget, verified specialist/instructor cards, transparent step-by-step intake journey, privacy compliance reassurance (HIPAA/GDPR), and patient/student portal entry.".to_string(),
            "fintech" => "DOMAIN WEB UX FLOW — FINTECH / LEDGER / CAPITAL:\n\
                 - Root `/` opens with high-contrast Executive Precision Hero featuring a live interactive Yield/Fee/Reconciliation Preview Card, real-time currency/ledger breakdown table, institutional compliance badges (SOC2/ISO), and multi-tier account capabilities.".to_string(),
            "iot" => "DOMAIN WEB UX FLOW — INDUSTRIAL / IOT / FIELD COMMAND:\n\
                 - Root `/` opens with an Operational Telemetry Overview: live node/device health map/grid, tolerance & threshold gauges, 4-stage Field Ingestion -> Automated Check -> Dispatch -> Compliance workflow, and alert triage console.".to_string(),
            "devtools" => "DOMAIN WEB UX FLOW — DEVTOOLS / PROTOCOL / INFRASTRUCTURE:\n\
                 - Root `/` opens with an Engineer-First Technical Hero featuring an interactive API/Schema/Latency Inspector Tabbed Panel, architecture flow diagram/nodes, deterministic benchmark comparison table, and SDK quickstart snippet.".to_string(),
            "editorial" => "DOMAIN WEB UX FLOW — EDITORIAL / MEDIA / COMMUNITY:\n\
                 - Root `/` opens with an Editorial Magazine Frontpage: Featured Cover Story Hero, topic channel tabs, multi-column curated story grid with reading-time & author pills, trending sidebar, and inline reader preview.".to_string(),
            _ => "DOMAIN WEB UX FLOW — EXECUTIVE B2B SAAS:\n\
                 - Root `/` opens with a Bento Product Hero (value proposition + live interactive workspace mini-preview on the right), measurable team outcomes strip, 3-step operational workflow, interactive module tabs, plan overview, and interactive FAQ accordion.".to_string(),
        }
    };

    (flow_rules, copy_voice, is_desktop)
}

pub fn resolve_ux_flow_and_copy_blueprint(
    project_name: &str,
    project_description: &str,
    category: &str,
    project_type: &str,
) -> (String, String, bool) {
    let dom = crate::variant_cache::detect_domain_key(project_name, project_description, category);
    let copy_voice = crate::variant_cache::format_copywriting_tone_prompt_for_domain(dom);
    resolve_ux_flow_for_domain(dom, project_type, copy_voice)
}

pub fn get_project_ux_blueprint_from_dir(proj_dir: &std::path::Path, project_type: &str) -> (String, String, bool) {
    let mut proj_name = String::new();
    let mut proj_desc = String::new();
    let mut category = String::new();

    let cp_path = proj_dir.join(".axon").join("generation_state.json");
    if let Ok(content) = fs::read_to_string(&cp_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&content) {
            proj_name = val.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            proj_desc = val.get("projectDescription").and_then(|v| v.as_str()).unwrap_or("").to_string();
        }
    }

    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    if let Ok(content) = fs::read_to_string(&lbg_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&content) {
            if let Some(cat) = val.get("projectSpecification").and_then(|s| s.get("category")).and_then(|c| c.as_str()) {
                category = cat.to_string();
            }
        }
    }

    let dom = crate::variant_cache::resolve_project_domain_key(Some(proj_dir), &proj_name, &proj_desc, &category);
    let copy_voice = crate::variant_cache::format_copywriting_tone_prompt_for_domain(dom);
    resolve_ux_flow_for_domain(dom, project_type, copy_voice)
}

pub fn resolve_scoped_rich_page_rules(path_lower: &str) -> String {
    let mut rules = Vec::new();
    if path_lower.contains("pricing") || path_lower.contains("checkout") || path_lower.contains("billing") || path_lower.contains("subscription") {
        rules.push(
            "SCOPED BILLING & PRICING UI RULES (ACTIVE ONLY FOR PRICING/SUBSCRIPTION FILES):\n\
             - Display a responsive 3-tier pricing comparison grid (`Starter`, `Pro / Business` highlighted with a `Most Popular` badge and `border-2 border-primary shadow-xl`, and `Enterprise`), a Monthly/Annual billing cycle toggle with discount pill, feature checklists with check icons, a full Feature Comparison Matrix table across tiers, an interactive Billing FAQ accordion, and an Enterprise contact CTA."
        );
    }
    if path_lower.contains("/about") || path_lower.ends_with("about/page.tsx") || path_lower.ends_with("about/page.jsx") {
        rules.push(
            "SCOPED ABOUT PAGE RICH CONTENT RULES:\n\
             - Render a complete story-driven page: 1) Mission & Origin Hero, 2) 4 measurable impact metrics strip, 3) 3-4 Core Operating Principles / Values cards, 4) Company Milestones Timeline, 5) 4-person Leadership & Engineering Grid with roles & avatars/initials, and 6) Contact / Partnerships CTA banner."
        );
    }
    if path_lower.contains("/blog") || path_lower.contains("/articles") || path_lower.contains("/news") {
        rules.push(
            "SCOPED BLOG / EDITORIAL RICH CONTENT RULES:\n\
             - Render a complete publication view: 1) Featured Cover Article card with read-time, author, and tag badge, 2) Live Search input + Category Filter tabs, 3) Responsive grid of 6 realistic domain articles (zero Lorem ipsum), 4) Interactive Article Reader Modal/Drawer displaying full multi-paragraph article content when clicking any post, and 5) Working Newsletter subscription form with confirmation feedback."
        );
    }
    if path_lower.contains("/account") || path_lower.contains("/profile") || path_lower.contains("/settings") {
        rules.push(
            "SCOPED ACCOUNT & SETTINGS WORKSPACE RULES:\n\
             - Render a structured multi-tab settings shell (`Profile`, `Security & Sessions`, `Notifications`, `Plan & Usage`) with realistic initial user/org fields, password/2FA controls, active session list, usage progress meters, notification toggles, and interactive Save actions with toast/inline confirmation feedback."
        );
    }
    rules.join("\n\n")
}

pub fn resolve_database_archetype_prompt(project_name: &str, project_description: &str, category: &str) -> String {
    let combined = format!("{} {} {}", project_name, project_description, category).to_lowercase();

    let (archetype_name, modeling_priority, relational_guidance, architectural_hints) = if combined.contains("crypto")
        || combined.contains("blockchain")
        || combined.contains("cyber")
        || combined.contains("security")
        || combined.contains("trading")
        || combined.contains("terminal")
        || combined.contains("wallet")
    {
        (
            "FinTech / Trading & Ledger Domain",
            "Derive core account, holding/balance, transaction, and audit-log entities strictly from the project's specification and contract.",
            "Link sub-accounts and ledger transactions to their owning account/identity via explicit foreign keys, using named `@relation` tags whenever a single child references multiple parent roles (e.g. source vs. destination).",
            "Use high-precision numeric types (`Float` or `Decimal @db.Decimal(18, 4)`), immutable timestamps (`createdAt`, `updatedAt`), and status/type enums matching the workflow."
        )
    } else if combined.contains("ecommerce")
        || combined.contains("e-commerce")
        || combined.contains("marketplace")
        || combined.contains("shop")
        || combined.contains("store")
        || combined.contains("booking")
        || combined.contains("hotel")
        || combined.contains("restaurant")
    {
        (
            "E-Commerce & Digital Marketplace Domain",
            "Derive catalog item, category, order/booking, line-item, and review entities strictly from the project's specification and contract.",
            "Normalize 1-to-many ownership from parent collections to line items/bookings using explicit scalar foreign keys on child records and matching opposite arrays on parent records.",
            "Include pricing, currency, stock/capacity scalars, and clean status/payment enums instead of hardcoding unrelated SaaS tables."
        )
    } else if combined.contains("health")
        || combined.contains("medical")
        || combined.contains("clinic")
        || combined.contains("patient")
        || combined.contains("wellness")
        || combined.contains("edtech")
        || combined.contains("education")
        || combined.contains("learning")
        || combined.contains("course")
        || combined.contains("school")
    {
        (
            "EdTech / HealthTech Care & Progression Domain",
            "Derive domain curriculum/care program, unit/session, participant/enrollment, and progression/record entities strictly from the project's specification and contract.",
            "Connect hierarchical structural levels downward via 1-to-many foreign keys and attach participant tracking records via composite or unique relations where needed.",
            "Include progress metrics, timestamps, optional role/status enums, and nullable personal credentials so local auth/seeding works reliably."
        )
    } else {
        (
            "Domain Operations & Workspace Platform",
            "Model ONLY the exact domain entities required by the project description and REQUIRED DATABASE MODELS CONTRACT (never inject generic placeholder entities that do not belong to the domain).",
            "Represent every relationship strictly with symmetric opposite fields and explicit foreign keys on the child side; mark 1-to-1 foreign keys `@unique`.",
            "Define role, status, and priority enums at the top of the schema when fixed choices apply, and include `createdAt` / `updatedAt` timestamps on persisted entities."
        )
    };

    format!(
        "APPLICATION DATABASE DOMAIN ARCHETYPE ({}):\n\
         - Domain Modeling Priority: {}\n\
         - Relational Topography Guidance: {}\n\
         - Production Architectural Hints: {}\n\n",
        archetype_name, modeling_priority, relational_guidance, architectural_hints
    )
}

pub fn get_project_database_archetype_from_dir(proj_dir: &std::path::Path) -> String {
    let mut proj_name = String::new();
    let mut proj_desc = String::new();
    let mut category = String::new();

    let cp_path = proj_dir.join(".axon").join("generation_state.json");
    if cp_path.exists() {
        if let Ok(content) = fs::read_to_string(&cp_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                proj_name = val.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                proj_desc = val.get("projectDescription").and_then(|v| v.as_str()).unwrap_or("").to_string();
            }
        }
    }

    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    if lbg_path.exists() {
        if let Ok(content) = fs::read_to_string(&lbg_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(cat) = val.get("projectSpecification").and_then(|s| s.get("category")).and_then(|c| c.as_str()) {
                    category = cat.to_string();
                }
            }
        }
    }

    resolve_database_archetype_prompt(&proj_name, &proj_desc, &category)
}

pub fn resolve_api_domain_archetype(category: &str) -> &'static str {
    let cat_lower = category.to_lowercase();
    if cat_lower.contains("fintech") || cat_lower.contains("trading") || cat_lower.contains("crypto") || cat_lower.contains("banking") || cat_lower.contains("finance") {
        "API DOMAIN ARCHETYPE: FinTech, Ledger & Transaction Management\n\
         - Target ONLY the financial/ledger models declared in ACTIVE DATABASE MODELS.\n\
         - Handlers deal with balances, currency amounts, status transitions, and audit trails.\n\
         - In GET handlers, return realistic domain records with formatted amounts and ISO timestamps.\n\
         - In POST mutations, validate positive numeric amounts and persist mutations safely."
    } else if cat_lower.contains("ecommerce") || cat_lower.contains("marketplace") || cat_lower.contains("store") || cat_lower.contains("retail") || cat_lower.contains("shop") {
        "API DOMAIN ARCHETYPE: E-Commerce, Product Catalog & Order Management\n\
         - Target ONLY the catalog, order, and customer models declared in ACTIVE DATABASE MODELS.\n\
         - Handlers deal with catalog attributes, prices, stock/availability, and fulfillment state.\n\
         - In GET handlers, return rich catalog/order records matching schema fields.\n\
         - In POST mutations, validate payloads with Zod and link created records cleanly."
    } else if cat_lower.contains("edtech") || cat_lower.contains("education") || cat_lower.contains("course") || cat_lower.contains("health") || cat_lower.contains("care") || cat_lower.contains("learning") {
        "API DOMAIN ARCHETYPE: EdTech, HealthCare & Progression Tracking\n\
         - Target ONLY the domain models declared in ACTIVE DATABASE MODELS.\n\
         - Handlers deal with participant registrations, progression metrics (0-100), schedules, and structured content.\n\
         - In GET handlers, return entities with related counts/metadata matching exact schema relation names.\n\
         - In POST mutations, record timestamps and update status/progression cleanly."
    } else {
        "API DOMAIN ARCHETYPE: Domain Operations, Resource & Collaborative Workflows\n\
         - Target ONLY the domain models and field names declared in ACTIVE DATABASE MODELS (never invent missing model delegates).\n\
         - Handlers deal with status transitions, priorities, assignments, and domain metrics.\n\
         - In GET handlers, return domain entities with exact relation inclusions and fallback sample data.\n\
         - In POST mutations, validate inputs with Zod using sensible `.optional().default(...)` fallbacks."
    }
}

pub const API_ROUTE_CHAIN_OF_THOUGHT: &str = r#"BACKEND API GENERATION CHAIN-OF-THOUGHT (Execute in strict sequence):
Step 1 [Imports & Core Bindings]:
       - Import { NextResponse, NextRequest } from 'next/server'.
       - Import { prisma } from '@/lib/prisma'.
       - Import Prisma Enum types/values actually used by the model from '@prisma/client' (when schema defines enums).
       - If validating request bodies, ALWAYS import { z } from 'zod'.
Step 2 [Schema Validation & Safe Defaults]:
       - Define Zod schema matching the target model's scalar fields (use ONLY fields present in ACTIVE DATABASE MODELS).
       - For Prisma enum fields, validate with `z.nativeEnum(EnumName)` (NEVER bare `z.string()`, which causes TS2322 against Prisma enum types).
       - For Prisma `DateTime` fields, use `z.coerce.date().optional().default(() => new Date())` so JSON ISO strings and missing dates both coerce cleanly.
       - Make optional/secondary fields `.optional().default(...)` so quick-create UI requests succeed without unnecessary 400 errors.
Step 3 [Typed Relational Queries]:
       - Target ONLY models declared in ACTIVE DATABASE MODELS.
       - Under tsconfig `"strict": false`, `z.infer<typeof schema>` produces optional properties (`{ field?: T }`), so passing `validatedBody` directly into `prisma.<model>.create({ data: validatedBody })` causes `TS2322` errors.
       - ALWAYS construct an EXPLICIT typed `data: { requiredField: parsed.requiredField, ... }` object in `.create(...)` / `.update(...)` (explicitly checking required inputs or providing safe defaults / `new Date(...)` / `parsed.enumField as EnumName`).
       - If the target model has required foreign-key scalar fields (e.g. `propertyId`, `doctorId`, `roomId`, `guestId`), ALWAYS include them in `prisma.<model>.create({ data: { ... } })`, falling back to `(await prisma.<parent>.findFirst())?.id` when omitted from the request body.
       - In GET handlers, call `prisma.<model>.findMany({ include: { ... } })` matching the exact relation names from the contract, including nested `{ user: { select: { id: true, name: true, email: true } } }` when a related entity (like `Doctor` or `Patient`) belongs to `User`, so frontend tables/charts receive real names instead of raw IDs.
Step 4 [Local Resilience & Status Gate]:
       - Wrap Prisma queries in try/catch blocks.
       - In GET handlers, return the real `prisma.<model>.findMany(...)` array (do NOT return hardcoded mock items instead of real database rows; only return fallback demo items inside `catch` if the database is unreachable).
       - In POST/PUT handlers, ALWAYS persist to Prisma: if a required foreign key (`*Id`) is missing or does not match an existing parent row, resolve a valid default parent record (`await prisma.<parent>.findFirst()`) before `.create(...)`. In `catch`, log the error and return HTTP `400` or `500` with `{ error: err?.message || 'Database error' }` — NEVER silently return fake `201 { id: 'mock-...' }` responses!"#;

pub const HOOK_CHAIN_OF_THOUGHT: &str = r#"CUSTOM REACT HOOK GENERATION CHAIN-OF-THOUGHT (Execute in strict sequence):
Step 1 [Signature & Parameter Safety]:
       - Accept an optional options object parameter with a safe default: `({ ...options }: HookOptions = {} as any)`.
       - NEVER require mandatory destructured parameters without defaults, to prevent fatal runtime TypeError crashes.
Step 2 [State Management]:
       - Declare state for data, loading, and error: `const [data, setData] = useState<T>(fallbackData);`, `const [isLoading, setIsLoading] = useState<boolean>(false);`, `const [error, setError] = useState<string | null>(null);`.
Step 3 [Data Fetching & Resilience]:
       - Define the async GET fetcher inside a memoized `useCallback` with empty/primitive dependencies (`[]` — NEVER put inline `fallbackData` default arrays/objects inside `useCallback` or `useEffect` dependency arrays, to avoid infinite fetch loops).
       - Invoke it once on mount inside `useEffect(() => { fetchData(); }, [fetchData]);` and expose `refetch: fetchData` in the returned hook object `{ ..., isLoading, error, refetch: fetchData }`.
       - Wrap fetch in try/catch/finally: in finally, ALWAYS set `setIsLoading(false);`.
       - In catch, log error and maintain realistic fallback mock data so preview UI is never broken or trapped in endless loading.
Step 4 [Dual Export Compatibility]:
       - Export the hook as BOTH named export (`export { useHookName }`) and default export (`export default useHookName`).
       - Do NOT render JSX markup or HTML tags inside hook files."#;

pub const UI_GENERATION_CHAIN_OF_THOUGHT: &str = r#"FRONTEND UI GENERATION CHAIN-OF-THOUGHT (Execute in strict sequence):
Step 1 [Client Boundary & Imports]:
       - Place 'use client'; at line 1 if the component uses hooks or interactivity.
       - Import icons ONLY from subpaths ('react-icons/hi', 'react-icons/fa', 'lucide-react'), NEVER from bare 'react-icons'.
       - Import verified hooks from '@/hooks' and UI primitives from '@/components/ui/*'.
Step 2 [Domain Mock State]:
       - Pre-populate state with 4-6 realistic domain mockup items matching the project archetype so the page renders rich visual content immediately.
Step 3 [Visual Hierarchy & Layout]:
       - Header: Prominent page title, descriptive subtitle, and primary CTA action button.
       - Metric Cards: Responsive grid (grid-cols-1 sm:grid-cols-2 lg:grid-cols-4) with KPI numbers, labels, trend badges.
       - Work Surface: Main interactive area with search input, status filter tabs, and responsive data cards or table.
Step 4 [Navigation & Dual Export]:
       - Every <Link> MUST point to a verified route from VERIFIED APPLICATION ROUTES.
       - Export component as BOTH named (`export { ComponentName }`) and default (`export default ComponentName`)."#;

pub const UI_ROUTE_PAGE_CHAIN_OF_THOUGHT: &str = r#"FRONTEND UI GENERATION CHAIN-OF-THOUGHT (Execute in strict sequence):
Step 1 [Client Boundary & Imports]:
       - Place 'use client'; at line 1 if the page/layout uses hooks or interactivity.
       - Import icons ONLY from subpaths ('react-icons/hi', 'react-icons/fa', 'lucide-react'), NEVER from bare 'react-icons'.
       - Import verified hooks from '@/hooks' and UI primitives from '@/components/ui/*'.
Step 2 [Domain Mock State]:
       - Pre-populate state with 4-6 realistic domain mockup items matching the project archetype so the page renders rich visual content immediately.
Step 3 [Visual Hierarchy & Layout]:
       - Header: Prominent page title, descriptive subtitle, and primary CTA action button.
       - Metric Cards: Responsive grid (grid-cols-1 sm:grid-cols-2 lg:grid-cols-4) with KPI numbers, labels, trend badges.
       - Work Surface: Main interactive area with search input, status filter tabs, and responsive data cards or table.
Step 4 [Navigation & Default Export Only]:
       - Every <Link> MUST point to a verified route from VERIFIED APPLICATION ROUTES.
       - Next.js App Router route files (`page.tsx`, `layout.tsx`, `loading.tsx`, `error.tsx`, `not-found.tsx`, `template.tsx`, `default.tsx`, `global-error.tsx`) MUST use ONLY `export default ComponentName` (and reserved Next.js exports such as `metadata` / `dynamic`); NEVER emit named component, function, or const exports."#;

pub fn is_ui_styling_file(file_path: &str) -> bool {
    let p = file_path.trim().replace('\\', "/").to_lowercase();
    let is_style_ext = p.ends_with(".tsx") || p.ends_with(".jsx") || p.ends_with(".css") || p.ends_with(".scss");
    if !is_style_ext {
        return false;
    }
    !(p.contains("/api/")
        || p.starts_with("api/")
        || p.ends_with("/route.ts")
        || p.ends_with("/route.js")
        || p.contains("/hooks/")
        || p.starts_with("hooks/")
        || p.contains("/models/")
        || p.starts_with("models/")
        || p.contains("/types/")
        || p.starts_with("types/")
        || p.contains("/lib/")
        || p.starts_with("lib/")
        || p.contains("/utils/")
        || p.starts_with("utils/"))
}

pub fn get_scoped_ui_rules(file_path: &str) -> String {
    let profile = resolve_file_semantic_profile(file_path, "", None, &[]);
    get_scoped_ui_rules_semantic(file_path, &profile)
}

pub fn get_scoped_ui_rules_semantic(file_path: &str, profile: &FileSemanticProfile) -> String {
    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let mut ui_rules = Vec::new();

    ui_rules.push(UI_DESIGN_FOUNDATION_RULEPACK);
    if is_ui_styling_file(file_path) {
        ui_rules.push(UI_NESTED_COLOR_CONTRAST_RULEPACK);
    }
    ui_rules.push(METACOGNITIVE_UI_STATE_RULEPACK);

    if profile.is_workspace_layout {
        ui_rules.push(UI_WORKSPACE_LAYOUT_RULEPACK);
    }

    if path_lower.contains("navbar") || path_lower.contains("header") || path_lower.contains("sidebar") || path_lower.contains("/nav") {
        ui_rules.push(UI_NAVBAR_RULEPACK);
    }

    if profile.is_footer {
        ui_rules.push(UI_FOOTER_RULEPACK);
    }

    if profile.is_ui_primitive {
        ui_rules.push(UI_PRIMITIVES_RULEPACK);
    }

    let is_page_or_domain_view = profile.is_page
        || path_lower.contains("hooks/")
        || path_lower.contains("dashboard")
        || path_lower.contains("project")
        || path_lower.contains("task")
        || path_lower.contains("integration")
        || path_lower.contains("team")
        || path_lower.contains("subscription")
        || path_lower.contains("pricing")
        || matches!(
            profile.role.as_str(),
            "operational_overview" | "analytics_view" | "data_management_view" | "interactive_canvas" | "consumer_storefront" | "control_plane"
        );

    if is_page_or_domain_view && !profile.is_auth_screen {
        ui_rules.push(UI_PAGE_AND_DASHBOARD_RULEPACK);
    }

    if profile.needs_charts_or_kpi {
        ui_rules.push(UI_ANALYTICS_AND_CHARTS_RULEPACK);
    }

    if profile.needs_data_table || profile.needs_complex_form {
        ui_rules.push(UI_DATA_TABLE_AND_FORMS_RULEPACK);
    }

    if (profile.is_child_component || profile.is_page)
        && !profile.is_auth_screen
        && !profile.is_footer
        && !profile.is_ui_primitive
        && !path_lower.contains("navbar")
    {
        ui_rules.push(UI_COMPONENT_COMPOSITION_RULEPACK);
    }

    ui_rules.join("\n\n")
}

pub fn get_stack_rulepacks(file_path: &str, file_content: &str, error_msg: Option<&str>) -> String {
    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let err_lower = error_msg.unwrap_or("").to_lowercase();
    let content_lower = file_content.to_lowercase();

    let mut rules = Vec::new();

    // 1. Mobile (React Native / Expo) - check first to avoid web DOM confusion
    let is_react_native = crate::sanitizer::path_targets_react_native(&path_lower)
        || content_lower.contains("from 'react-native'")
        || content_lower.contains("from \"react-native\"")
        || content_lower.contains("from 'expo")
        || content_lower.contains("stylesheet.create")
        || err_lower.contains("view config not found");

    if is_react_native {
        rules.push(REACT_NATIVE_EXPO_RULEPACK);
    } else {
        // 2. React & Next.js Web Stack
        let is_react_file = path_lower.ends_with(".tsx")
            || path_lower.ends_with(".jsx")
            || path_lower.contains("/app/")
            || path_lower.contains("/pages/")
            || path_lower.contains("/components/")
            || content_lower.contains("'use client'")
            || content_lower.contains("\"use client\"")
            || content_lower.contains("from 'react'")
            || content_lower.contains("from \"react\"")
            || content_lower.contains("usestate")
            || content_lower.contains("useeffect")
            || content_lower.contains("usecontext")
            || content_lower.contains("usetranslations")
            || content_lower.contains("usesession")
            || err_lower.contains("hook")
            || err_lower.contains("react context")
            || err_lower.contains("the `style` prop expects a mapping")
            || err_lower.contains("rendered more hooks");

        let is_api_or_route_handler = path_lower.contains("/api/")
            || path_lower.ends_with("route.ts")
            || path_lower.ends_with("route.js");

        if is_react_file && !is_api_or_route_handler {
            rules.push(NEXTJS_REACT_RULEPACK);
            rules.push(UI_DESIGN_FOUNDATION_RULEPACK);
            rules.push(METACOGNITIVE_UI_STATE_RULEPACK);

            if path_lower.contains("navbar") || path_lower.contains("header") || path_lower.contains("sidebar") || path_lower.contains("/nav") {
                rules.push(UI_NAVBAR_RULEPACK);
            }
            if path_lower.contains("footer") {
                rules.push(UI_FOOTER_RULEPACK);
            }
            if path_lower.contains("components/ui/") {
                rules.push(UI_PRIMITIVES_RULEPACK);
            }
            if path_lower.ends_with("page.tsx") || path_lower.ends_with("page.jsx") || path_lower.contains("dashboard") {
                rules.push(UI_PAGE_AND_DASHBOARD_RULEPACK);
            }
            if path_lower.contains("dashboard")
                || path_lower.contains("analytics")
                || path_lower.contains("chart")
                || path_lower.contains("metric")
                || content_lower.contains("recharts")
            {
                rules.push(UI_ANALYTICS_AND_CHARTS_RULEPACK);
            }
        }

        // 3. Next-Intl (Internationalization)
        let is_next_intl = path_lower.contains("i18n")
            || path_lower.contains("messages/")
            || content_lower.contains("next-intl")
            || content_lower.contains("usetranslations")
            || err_lower.contains("nextintl")
            || err_lower.contains("usetranslations");

        if is_next_intl {
            rules.push(NEXT_INTL_RULEPACK);
        }

        // 4. Next.js Link
        let is_next_link = content_lower.contains("from 'next/link'")
            || content_lower.contains("from \"next/link\"")
            || content_lower.contains("<link")
            || err_lower.contains("invalid <link>")
            || err_lower.contains("legacybehavior");

        if is_next_link {
            rules.push(NEXT_LINK_RULEPACK);
        }
    }

    // 5. MERN Stack (Express Backend + Vite / React Router)
    let is_nextjs_signal = (path_lower.starts_with("src/") && (path_lower.ends_with(".ts") || path_lower.ends_with(".tsx")))
        || path_lower.starts_with("app/")
        || path_lower.contains("/app/")
        || content_lower.contains("from 'next/")
        || content_lower.contains("from \"next/")
        || content_lower.contains("@prisma/client")
        || content_lower.contains("@/lib/prisma")
        || content_lower.contains("'use client'")
        || content_lower.contains("\"use client\"")
        || content_lower.contains("export interface ");

    let has_express_or_mongoose = content_lower.contains("express()")
        || content_lower.contains("from 'express'")
        || content_lower.contains("from \"express\"")
        || content_lower.contains("require('express')")
        || content_lower.contains("require(\"express\")")
        || content_lower.contains("from 'mongoose'")
        || content_lower.contains("require('mongoose')")
        || content_lower.contains("mongoose.schema")
        || content_lower.contains("from 'react-router-dom'")
        || content_lower.contains("from \"react-router-dom\"")
        || err_lower.contains("cannot set headers");

    let is_app_route_file = crate::sanitizer::is_app_router_route_file(file_path);
    let is_mern = has_express_or_mongoose
        || (!is_nextjs_signal
            && !is_app_route_file
            && (path_lower.ends_with("server.js")
                || ((path_lower.contains("/routes/") || path_lower.contains("/models/"))
                    && (path_lower.ends_with(".js") || path_lower.ends_with(".jsx")))));

    if is_mern {
        rules.push(MERN_STACK_RULEPACK);
    }

    // 6. Desktop (Electron & Tauri)
    let is_desktop = path_lower.contains("preload.js")
        || path_lower.contains("main.js")
        || path_lower.contains("electron")
        || path_lower.contains("src-tauri")
        || content_lower.contains("contextbridge")
        || content_lower.contains("ipcmain")
        || content_lower.contains("ipcrenderer")
        || content_lower.contains("#[tauri::command]")
        || err_lower.contains("contextisolation");

    if is_desktop {
        rules.push(DESKTOP_RULEPACK);
    }

    // 7. Prisma & Database Resiliency (strictly scoped to database/backend files or explicit prisma errors)
    let is_ui_component_or_page = (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !path_lower.contains("/api/");
    let is_prisma = path_lower.ends_with(".prisma")
        || path_lower.contains("/api/")
        || path_lower.contains("route.ts")
        || path_lower.contains("route.js")
        || (!is_ui_component_or_page && (content_lower.contains("@prisma/client") || content_lower.contains("prisma.")))
        || err_lower.contains("prisma");

    if is_prisma {
        rules.push(PRISMA_DATABASE_RULEPACK);
    }

    // 8. Configuration & Project Config Rules
    let config_basename = path_lower.rsplit('/').next().unwrap_or(path_lower.as_str());
    let is_config = path_lower.ends_with(".json")
        || matches!(
            config_basename,
            "tsconfig.json"
                | "next.config.js"
                | "next.config.mjs"
                | "next.config.ts"
                | "tailwind.config.js"
                | "tailwind.config.ts"
                | "postcss.config.js"
                | "postcss.config.mjs"
                | "package.json"
        )
        || err_lower.contains("tsconfig")
        || err_lower.contains("debug failure");

    if is_config {
        rules.push(CONFIG_FILES_RULEPACK);
    }

    // 9. Next.js Middleware & Edge Routing Rules
    let is_middleware = path_lower.contains("middleware.ts")
        || path_lower.contains("middleware.js")
        || content_lower.contains("nextrequest")
        || content_lower.contains("nextresponse")
        || content_lower.contains("withauth")
        || err_lower.contains("invalid middlewares found")
        || err_lower.contains("invalid-route-source")
        || err_lower.contains("unexpected modifier")
        || err_lower.contains("middleware");

    if is_middleware {
        rules.push(NEXTJS_MIDDLEWARE_RULEPACK);
    }

    if rules.is_empty() {
        String::new()
    } else {
        format!("\n\n=== STRICT STACK & LIBRARY CONSTRAINTS ===\n{}\n==========================================\n", rules.join("\n\n"))
    }
}

/// Extracts domain contracts (models, fields, relations, enums) from `schema.prisma` content.
pub fn extract_prisma_schema_contract(content: &str) -> Value {
    let mut models = serde_json::Map::new();
    let mut enums = serde_json::Map::new();

    // 1. Extract domain enums
    if let Ok(enum_re) = regex::Regex::new(r"(?ms)^enum\s+(\w+)\s*\{([^}]+)\}") {
        for cap in enum_re.captures_iter(content) {
            if let (Some(name_match), Some(body_match)) = (cap.get(1), cap.get(2)) {
                let enum_name = name_match.as_str().trim();
                let values: Vec<String> = body_match
                    .as_str()
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with("//"))
                    .map(|s| s.to_string())
                    .collect();
                if !values.is_empty() {
                    enums.insert(enum_name.to_string(), serde_json::json!(values));
                }
            }
        }
    }

    // 2. Extract model names first to distinguish relations from scalar columns
    let mut model_names = Vec::new();
    if let Ok(model_re) = regex::Regex::new(r"(?ms)^model\s+(\w+)\s*\{([^}]+)\}") {
        for cap in model_re.captures_iter(content) {
            if let Some(name_match) = cap.get(1) {
                model_names.push(name_match.as_str().trim().to_string());
            }
        }
    }

    // 3. Extract models with scalar fields and relation fields
    if let Ok(model_re) = regex::Regex::new(r"(?ms)^model\s+(\w+)\s*\{([^}]+)\}") {
        for cap in model_re.captures_iter(content) {
            if let (Some(name_match), Some(body_match)) = (cap.get(1), cap.get(2)) {
                let model_name = name_match.as_str().trim().to_string();
                let mut scalar_fields = Vec::new();
                let mut typed_fields = Vec::new();
                let mut required_fields = Vec::new();
                let mut unique_fields = Vec::new();
                let mut relation_fields = Vec::new();

                for line in body_match.as_str().lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with("//") {
                        continue;
                    }
                    if trimmed.starts_with("@@") {
                        if let Some(rest) = trimmed
                            .strip_prefix("@@unique")
                            .or_else(|| trimmed.strip_prefix("@@id"))
                        {
                            let rest_trim = rest.trim_start();
                            if rest_trim.starts_with('(') {
                                if let (Some(lb), Some(rb)) = (rest_trim.find('['), rest_trim.find(']')) {
                                    if lb < rb {
                                        let compound = format!("[{}]", rest_trim[lb + 1..rb].trim());
                                        if !unique_fields.contains(&compound) {
                                            unique_fields.push(compound);
                                        }
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    let parts: Vec<&str> = trimmed.split_whitespace().collect();
                    if parts.len() >= 2 {
                        let field_name = parts[0];
                        let field_type = parts[1];
                        let clean_type = field_type.replace(['?', '[', ']'], "");

                        if model_names.contains(&clean_type) || trimmed.contains("@relation") {
                            relation_fields.push(format!("{}: {}", field_name, field_type));
                        } else {
                            scalar_fields.push(field_name.to_string());
                            typed_fields.push(format!("{}: {}", field_name, field_type));
                            let is_unique = parts[2..]
                                .iter()
                                .any(|&t| t == "@id" || t == "@unique" || t.starts_with("@id(") || t.starts_with("@unique("));
                            if is_unique && !unique_fields.iter().any(|u| u == field_name) {
                                unique_fields.push(field_name.to_string());
                            }
                            let is_optional_or_list = field_type.ends_with('?') || field_type.ends_with("[]");
                            let has_auto_default = trimmed.contains("@default(") || trimmed.contains("@updatedAt");
                            if !is_optional_or_list && !has_auto_default {
                                required_fields.push(field_name.to_string());
                            }
                        }
                    }
                }

                let delegate = model_to_prisma_delegate(&model_name);
                models.insert(model_name, serde_json::json!({
                    "delegate": delegate,
                    "fields": scalar_fields,
                    "typedFields": typed_fields,
                    "requiredFields": required_fields,
                    "uniqueFields": unique_fields,
                    "relations": relation_fields
                }));
            }
        }
    }

    serde_json::json!({
        "models": models,
        "enums": enums
    })
}

/// Extracts API endpoint path and exported HTTP methods from route handler content.
pub fn extract_api_route_contract(file_path: &str, content: &str) -> Option<(String, Vec<String>)> {
    let norm_path = file_path.replace('\\', "/");
    let api_idx = norm_path.find("/api/")?;
    let without_file = norm_path[api_idx..].trim_end_matches("/route.ts").trim_end_matches("/route.js");
    let endpoint = if without_file.is_empty() { "/api".to_string() } else { without_file.to_string() };

    let mut methods = Vec::new();
    let method_candidates = ["GET", "POST", "PUT", "DELETE", "PATCH"];
    for method in &method_candidates {
        let pattern_func = format!(r"\bexport\s+(?:async\s+)?function\s+{}\b", method);
        let pattern_const = format!(r"\bexport\s+const\s+{}\b", method);
        let pattern_export = format!(r"\bhandler\s+as\s+{}\b", method);

        let matches = regex::Regex::new(&pattern_func).map(|r| r.is_match(content)).unwrap_or(false)
            || regex::Regex::new(&pattern_const).map(|r| r.is_match(content)).unwrap_or(false)
            || regex::Regex::new(&pattern_export).map(|r| r.is_match(content)).unwrap_or(false);

        if matches {
            methods.push(method.to_string());
        }
    }

    if methods.is_empty() {
        methods.push("GET".to_string());
    }

    Some((endpoint, methods))
}

/// Extracts custom hook names from a hook file.
pub fn extract_hook_contract(file_path: &str, content: &str) -> Vec<String> {
    let norm_path = file_path.replace('\\', "/");
    let mut hooks = Vec::new();

    if let Ok(hook_re) = regex::Regex::new(r"\bexport\s+(?:(?:async\s+)?function|const)\s+(use[A-Za-z0-9_]+)\b") {
        for cap in hook_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let name = m.as_str().to_string();
                if !hooks.contains(&name) {
                    hooks.push(name);
                }
            }
        }
    }

    if hooks.is_empty() {
        let path = std::path::Path::new(&norm_path);
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if stem.starts_with("use") && stem.len() > 3 {
                hooks.push(stem.to_string());
            }
        }
    }

    hooks
}

/// Harvests metadata from newly generated files into `.axon/live_builder_guide.json`.
pub fn harvest_file_contract_to_lbg(proj_dir: &std::path::Path, file_path: &str, content: &str) {
    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    let mut lbg: Value = if lbg_path.exists() {
        if let Ok(c) = std::fs::read_to_string(&lbg_path) {
            serde_json::from_str(&c).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        }
    } else {
        serde_json::json!({})
    };

    if !lbg.is_object() {
        lbg = serde_json::json!({});
    }

    if lbg.get("sharedContracts").is_none() {
        lbg["sharedContracts"] = serde_json::json!({
            "database": { "models": {}, "enums": {} },
            "api": { "endpoints": {} },
            "hooks": {}
        });
    }

    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let is_app_route = crate::sanitizer::is_app_router_route_file(file_path);

    // 1. Prisma schema
    if path_lower.ends_with("schema.prisma") {
        let db_contract = extract_prisma_schema_contract(content);
        if let Some(shared) = lbg.get_mut("sharedContracts") {
            shared["database"] = db_contract;
        }
    }
    // 2. API Route
    else if (path_lower.contains("/api/") || path_lower.starts_with("api/")) && (path_lower.ends_with("route.ts") || path_lower.ends_with("route.js")) {
        if let Some((endpoint, methods)) = extract_api_route_contract(file_path, content) {
            if let Some(shared) = lbg.get_mut("sharedContracts") {
                if let Some(api) = shared.get_mut("api") {
                    if let Some(endpoints) = api.get_mut("endpoints") {
                        if let Some(map) = endpoints.as_object_mut() {
                            map.insert(endpoint, serde_json::json!(methods));
                        }
                    } else {
                        api["endpoints"] = serde_json::json!({ endpoint: methods });
                    }
                }
            }
        }
    }
    // 3. Custom Hooks
    else if !is_app_route && (path_lower.contains("/hooks/") || path_lower.starts_with("hooks/")) && !path_lower.contains("/api/") && (path_lower.ends_with(".ts") || path_lower.ends_with(".tsx")) && !path_lower.ends_with("index.ts") {
        let hooks = extract_hook_contract(file_path, content);
        if let Some(shared) = lbg.get_mut("sharedContracts") {
            if let Some(hooks_obj) = shared.get_mut("hooks") {
                if let Some(map) = hooks_obj.as_object_mut() {
                    for h in hooks {
                        map.insert(h.clone(), serde_json::json!(format!("@/hooks/{}", h)));
                    }
                }
            }
        }
    }

    if let Ok(pretty) = serde_json::to_string_pretty(&lbg) {
        if let Some(parent) = lbg_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&lbg_path, pretty);
    }
}

/// Harvests and maintains the unified `.axon/axon-contracts.json` and `axon-contracts.json` in real time.
/// Dynamically extracts:
/// 1. Internal dependencies (imported project files with @/ or relative paths) and external npm packages.
/// 2. Role (ui-component, page-route, client-hook, api-route, database-schema, layout, config).
/// 3. Declared capabilities (exported components/functions/hooks/types, Prisma models, API methods).
/// 4. Declared UI states (useState hooks with inferred/declared types and default initializers).
/// 5. Consumed capabilities (API routes fetched, custom hooks called, Prisma models queried).
/// 6. Connected UI routes (<Link href="..."> or router.push(...)).
fn extract_use_state_contracts(content: &str) -> serde_json::Map<String, Value> {
    let mut state_contracts = serde_json::Map::new();
    let Ok(header_re) = regex::Regex::new(
        r#"const\s*\[\s*([a-zA-Z0-9_]+)\s*,\s*([a-zA-Z0-9_]+)\s*\]\s*=\s*useState(?:<([\s\S]*?)>)?\s*\("#,
    ) else {
        return state_contracts;
    };

    let bytes = content.as_bytes();
    for cap in header_re.captures_iter(content) {
        let Some(full_m) = cap.get(0) else { continue };
        let (Some(state_name), Some(setter_name)) = (cap.get(1), cap.get(2)) else { continue };
        let open_paren_end = full_m.end();

        // Walk balanced parentheses from the opening `(` of useState(...)
        let mut depth: i32 = 1;
        let mut i = open_paren_end;
        let mut in_single = false;
        let mut in_double = false;
        let mut in_tick = false;
        let mut close_idx = open_paren_end;
        while i < bytes.len() && depth > 0 {
            let ch = bytes[i] as char;
            let prev = if i > 0 { bytes[i - 1] as char } else { '\0' };
            if prev != '\\' {
                if ch == '\'' && !in_double && !in_tick {
                    in_single = !in_single;
                } else if ch == '"' && !in_single && !in_tick {
                    in_double = !in_double;
                } else if ch == '`' && !in_single && !in_double {
                    in_tick = !in_tick;
                }
            }
            if !in_single && !in_double && !in_tick {
                if ch == '(' {
                    depth += 1;
                } else if ch == ')' {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = i;
                        break;
                    }
                }
            }
            i += 1;
        }

        let default_raw = if close_idx >= open_paren_end && close_idx <= content.len() {
            content[open_paren_end..close_idx].trim()
        } else {
            ""
        };
        let default_val = if default_raw.chars().count() > 160 {
            format!("{}...", default_raw.chars().take(157).collect::<String>())
        } else {
            default_raw.to_string()
        };

        let type_param = cap
            .get(3)
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| !s.is_empty());

        let inferred_type = if let Some(tp) = type_param {
            tp
        } else if default_raw == "false" || default_raw == "true" {
            "boolean".to_string()
        } else if default_raw.starts_with('[') || default_raw.ends_with(']') {
            "array".to_string()
        } else if default_raw.starts_with('{') && default_raw.ends_with('}') {
            "object".to_string()
        } else if default_raw.starts_with('"') || default_raw.starts_with('\'') || default_raw.starts_with('`') {
            "string".to_string()
        } else if default_raw.parse::<f64>().is_ok() {
            "number".to_string()
        } else if default_raw == "null" {
            "nullable-object".to_string()
        } else {
            "any".to_string()
        };

        state_contracts.insert(
            state_name.as_str().to_string(),
            serde_json::json!({
                "setter": setter_name.as_str(),
                "type": inferred_type,
                "defaultValue": default_val
            }),
        );
    }

    state_contracts
}

fn ensure_axiom_contracts_root(contracts_root: &mut Value, project_id: &str) {
    if !contracts_root.is_object() {
        *contracts_root = serde_json::json!({});
    }
    if let Some(root_obj) = contracts_root.as_object_mut() {
        root_obj
            .entry("version".to_string())
            .or_insert_with(|| serde_json::json!("1.0"));
        root_obj
            .entry("projectId".to_string())
            .or_insert_with(|| serde_json::json!(project_id));
        if !root_obj.get("files").map_or(false, |f| f.is_array()) {
            root_obj.insert("files".to_string(), serde_json::json!([]));
        }
    }
}

fn upsert_file_contract_into_root(
    contracts_root: &mut Value,
    project_id: &str,
    file_path: &str,
    content: &str,
    files_list: &[Value],
) {
    ensure_axiom_contracts_root(contracts_root, project_id);

    let norm_path = file_path.replace('\\', "/");
    let path_lower = norm_path.to_lowercase();
    let is_app_route = crate::sanitizer::is_app_router_route_file(&norm_path);

    // Determine role
    let role = if path_lower.ends_with("schema.prisma") {
        "database-schema"
    } else if (path_lower.contains("/api/") || path_lower.starts_with("api/"))
        && (path_lower.ends_with("route.ts") || path_lower.ends_with("route.js"))
    {
        "api-route"
    } else if !is_app_route
        && !path_lower.contains("/components/")
        && !path_lower.starts_with("components/")
        && (path_lower.contains("/hooks/") || path_lower.starts_with("hooks/") || path_lower.ends_with("hook.ts") || path_lower.ends_with("hook.tsx") || path_lower.ends_with("hooks.ts") || path_lower.ends_with("hooks.tsx"))
    {
        "client-hook"
    } else if path_lower.ends_with("layout.tsx") || path_lower.ends_with("layout.jsx") {
        "layout"
    } else if is_app_route || path_lower.ends_with("page.tsx") || path_lower.ends_with("page.jsx") || path_lower.ends_with("page.js") {
        "page-route"
    } else if path_lower.contains("/components/") || path_lower.starts_with("components/") {
        "ui-component"
    } else if path_lower.contains("/models/") || path_lower.starts_with("models/") || path_lower.contains("/types/") || path_lower.starts_with("types/") {
        "domain-model"
    } else if path_lower.ends_with(".css") || path_lower.ends_with(".scss") {
        "stylesheet"
    } else if path_lower.ends_with(".config.js")
        || path_lower.ends_with(".config.mjs")
        || path_lower.ends_with(".config.ts")
        || path_lower == "tsconfig.json"
        || path_lower == "package.json"
    {
        "configuration"
    } else {
        "source-module"
    };

    // Extract dependencies: internal vs external
    let mut internal_deps = Vec::new();
    let mut external_deps = Vec::new();

    let node_builtins = [
        "fs", "path", "http", "https", "os", "crypto", "stream", "util", "events", "assert",
        "dns", "net", "tls", "querystring", "url", "zlib", "buffer", "child_process",
    ];

    if path_lower == "package.json" {
        if let Ok(pkg_val) = serde_json::from_str::<Value>(content) {
            for sec in ["dependencies", "devDependencies"] {
                if let Some(deps_obj) = pkg_val.get(sec).and_then(|d| d.as_object()) {
                    for dep_name in deps_obj.keys() {
                        if !crate::packages::is_local_import_specifier(dep_name) && !external_deps.contains(dep_name) {
                            external_deps.push(dep_name.clone());
                        }
                    }
                }
            }
        }
    } else if let Ok(import_re) = regex::Regex::new(
        r#"(?:import\s+(?:[^"';]+\s+from\s+)?|require\s*\(\s*|require\.resolve\s*\(\s*)['"]([^'"]+)['"]"#,
    ) {
        for cap in import_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let specifier = m.as_str().trim();
                if crate::packages::is_local_import_specifier(specifier) {
                    let resolved = if let Some(stripped) = specifier.strip_prefix("@/") {
                        format!("src/{}", stripped)
                    } else if let Some(stripped) = specifier.strip_prefix("~/") {
                        format!("src/{}", stripped)
                    } else if specifier.starts_with('.') {
                        if let Some(parent) = std::path::Path::new(&norm_path).parent() {
                            let res = parent.join(specifier);
                            let mut normalized_parts = Vec::new();
                            for comp in res.components() {
                                match comp {
                                    std::path::Component::Normal(c) => {
                                        if let Some(cs) = c.to_str() {
                                            normalized_parts.push(cs);
                                        }
                                    }
                                    std::path::Component::ParentDir => {
                                        normalized_parts.pop();
                                    }
                                    _ => {}
                                }
                            }
                            normalized_parts.join("/")
                        } else {
                            specifier.to_string()
                        }
                    } else {
                        specifier.trim_start_matches('/').to_string()
                    };

                    let mut matched_target = resolved.clone();
                    for f in files_list {
                        if let Some(p) = f.get("path").and_then(|p| p.as_str()) {
                            let p_norm = p.replace('\\', "/");
                            let p_no_ext = std::path::Path::new(&p_norm).with_extension("");
                            let p_no_ext_str = p_no_ext.to_str().unwrap_or("");
                            if p_norm == resolved
                                || p_no_ext_str == resolved
                                || p_norm == format!("{}.tsx", resolved)
                                || p_norm == format!("{}.ts", resolved)
                                || p_norm == format!("src/{}.tsx", resolved)
                                || p_norm == format!("src/{}.ts", resolved)
                            {
                                matched_target = p_norm;
                                break;
                            }
                        }
                    }
                    if !internal_deps.contains(&matched_target) {
                        internal_deps.push(matched_target);
                    }
                } else {
                    let clean_spec = specifier.strip_prefix("node:").unwrap_or(specifier);
                    let pkg_name = clean_spec.split('/').next().unwrap_or(clean_spec).to_string();
                    let full_pkg = if clean_spec.starts_with('@') {
                        let parts: Vec<&str> = clean_spec.split('/').collect();
                        if parts.len() > 1 {
                            format!("{}/{}", parts[0], parts[1])
                        } else {
                            pkg_name
                        }
                    } else {
                        pkg_name
                    };
                    if !node_builtins.contains(&full_pkg.as_str())
                        && !specifier.starts_with("node:")
                        && !external_deps.contains(&full_pkg)
                    {
                        external_deps.push(full_pkg);
                    }
                }
            }
        }
    }

    // Extract client/UI states (useState hooks) using balanced parentheses scanner
    let state_contracts = if role == "ui-component" || role == "page-route" || role == "layout" || role == "client-hook" {
        extract_use_state_contracts(content)
    } else {
        serde_json::Map::new()
    };

    // Extract called hooks (useXxx(...))
    let mut hook_calls = Vec::new();
    if let Ok(hook_call_re) = regex::Regex::new(r"\b(use[A-Z][a-zA-Z0-9_]*)\s*(?:<[^>]+>)?\s*\(") {
        for cap in hook_call_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let h = m.as_str().to_string();
                if !hook_calls.contains(&h) {
                    hook_calls.push(h);
                }
            }
        }
    }

    // Extract API endpoints (for api-route)
    let mut endpoints = Vec::new();
    if role == "api-route" {
        if let Some((_, detected_methods)) = extract_api_route_contract(&norm_path, content) {
            endpoints = detected_methods;
        }
    }

    // Extract Prisma models
    let mut prisma_models = Vec::new();
    let mut prisma_enums = Vec::new();
    if role == "database-schema" {
        if let Ok(model_re) = regex::Regex::new(r"(?m)^model\s+([a-zA-Z0-9_]+)\s*\{") {
            for cap in model_re.captures_iter(content) {
                if let Some(m) = cap.get(1) {
                    prisma_models.push(m.as_str().to_string());
                }
            }
        }
        if let Ok(enum_re) = regex::Regex::new(r"(?m)^enum\s+([a-zA-Z0-9_]+)\s*\{") {
            for cap in enum_re.captures_iter(content) {
                if let Some(e) = cap.get(1) {
                    prisma_enums.push(e.as_str().to_string());
                }
            }
        }
    }

    // Extract exported symbols
    let mut exports = Vec::new();
    if let Ok(export_re) = regex::Regex::new(
        r#"(?:export\s+(?:default\s+)?(?:async\s+)?(?:function|const|class|type|interface)\s+([a-zA-Z0-9_]+)|export\s*\{\s*([^}]+)\s*\}|export\s+default\s+([A-Za-z0-9_]+)\s*;)"#,
    ) {
        for cap in export_re.captures_iter(content) {
            if let Some(name) = cap.get(1).or_else(|| cap.get(3)) {
                let n = name.as_str().trim();
                if !n.is_empty() && n != "default" && n != "function" && n != "class" && !exports.contains(&n.to_string()) {
                    exports.push(n.to_string());
                }
            } else if let Some(list) = cap.get(2) {
                for item in list.as_str().split(',') {
                    let cleaned = item.trim().split_whitespace().next().unwrap_or("").trim();
                    if !cleaned.is_empty() && !exports.contains(&cleaned.to_string()) {
                        exports.push(cleaned.to_string());
                    }
                }
            }
        }
    }

    // Extract consumed API routes via fetch
    let mut api_calls = Vec::new();
    if let Ok(fetch_re) = regex::Regex::new(r#"fetch\s*\(\s*['"`](/api/[^'"`]+)['"`]"#) {
        for cap in fetch_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let url = m.as_str().to_string();
                if !api_calls.contains(&url) {
                    api_calls.push(url);
                }
            }
        }
    }

    // Extract connected routes via <Link href="..."> or router.push(...)
    let mut connected_routes = Vec::new();
    if let Ok(link_re) = regex::Regex::new(r#"href\s*=\s*['"](/[^'"]*)['"]"#) {
        for cap in link_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let r = m.as_str().to_string();
                if !connected_routes.contains(&r) && !r.starts_with("/api") && !r.starts_with("/_") {
                    connected_routes.push(r);
                }
            }
        }
    }
    if let Ok(push_re) = regex::Regex::new(r#"router\.push\s*\(\s*['"](/[^'"]*)['"]"#) {
        for cap in push_re.captures_iter(content) {
            if let Some(m) = cap.get(1) {
                let r = m.as_str().to_string();
                if !connected_routes.contains(&r) && !r.starts_with("/api") && !r.starts_with("/_") {
                    connected_routes.push(r);
                }
            }
        }
    }

    // Extract return keys for hooks & exported interface/type properties into capabilities.members
    let mut members = Vec::new();
    if role == "client-hook" {
        if let Ok(ret_re) = regex::Regex::new(r"(?s)return\s*\{([^}]+)\}\s*;?") {
            for cap in ret_re.captures_iter(content) {
                if let Some(body) = cap.get(1) {
                    for raw_line in body.as_str().split(',') {
                        let clean = raw_line
                            .lines()
                            .map(|l| l.split("//").next().unwrap_or("").trim())
                            .collect::<Vec<&str>>()
                            .join(" ");
                        let key = clean
                            .split(':')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
                        if !key.is_empty() && !members.contains(&key.to_string()) {
                            members.push(key.to_string());
                        }
                    }
                }
            }
        }
    }
    if let Ok(iface_re) = regex::Regex::new(r"(?s)export\s+(?:interface|type)\s+[A-Za-z0-9_]+\s*(?:=\s*)?\{([^}]+)\}") {
        for cap in iface_re.captures_iter(content) {
            if let Some(body) = cap.get(1) {
                for line in body.as_str().lines() {
                    let trimmed = line.split("//").next().unwrap_or("").trim();
                    if trimmed.is_empty() || trimmed.starts_with('[') || trimmed.starts_with('*') || trimmed.starts_with("/*") {
                        continue;
                    }
                    let prop = trimmed
                        .split(':')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .trim_end_matches('?')
                        .trim();
                    if !prop.is_empty()
                        && prop.chars().all(|c| c.is_alphanumeric() || c == '_')
                        && !members.contains(&prop.to_string())
                    {
                        members.push(prop.to_string());
                    }
                }
            }
        }
    }

    // AST-powered enrichment (Phase 3 tree-sitter engine): accurately extract exports,
    // hook return keys, hook call sites, and interface/type property shapes even across
    // nested braces/functions where regex heuristics truncate.
    if let Some(tree) = crate::ast_engine::parse_source(&norm_path, content) {
        let ast_exports = crate::ast_engine::extract_exports(&tree, content);
        for named in ast_exports.named {
            if !named.is_empty() && !exports.contains(&named) {
                exports.push(named);
            }
        }
        if let Some(def_id) = ast_exports.default_local {
            if !def_id.is_empty() && !exports.contains(&def_id) {
                exports.push(def_id);
            }
        }
        for call in crate::ast_engine::extract_hook_call_sites(&tree, content) {
            if !hook_calls.contains(&call.hook_name) {
                hook_calls.push(call.hook_name);
            }
        }
        for hook_sig in crate::ast_engine::extract_hook_signatures(&tree, content) {
            if !exports.contains(&hook_sig.name) {
                exports.push(hook_sig.name.clone());
            }
            for ro in &hook_sig.return_objects {
                for k in &ro.keys {
                    if !k.is_empty() && !members.contains(k) {
                        members.push(k.clone());
                    }
                }
            }
        }
        for shape in crate::ast_engine::extract_type_shapes(&tree, content) {
            if shape.exported && !exports.contains(&shape.name) {
                exports.push(shape.name.clone());
            }
            for prop in shape.properties {
                if !prop.name.is_empty() && !members.contains(&prop.name) {
                    members.push(prop.name);
                }
            }
        }
    }

    let file_entry = serde_json::json!({
        "path": norm_path,
        "role": role,
        "dependencies": {
            "internal": internal_deps,
            "external": external_deps
        },
        "capabilities": {
            "exports": exports,
            "members": members,
            "states": state_contracts,
            "endpoints": endpoints,
            "models": prisma_models,
            "enums": prisma_enums
        },
        "consumedContracts": {
            "apiCalls": api_calls,
            "hookCalls": hook_calls
        },
        "connectedRoutes": connected_routes
    });

    if let Some(files_arr) = contracts_root.get_mut("files").and_then(|f| f.as_array_mut()) {
        if let Some(pos) = files_arr
            .iter()
            .position(|f| f.get("path").and_then(|p| p.as_str()) == Some(&norm_path))
        {
            files_arr[pos] = file_entry;
        } else {
            files_arr.push(file_entry);
        }
    }
}

pub fn harvest_file_to_axiom_contracts(
    proj_dir: &std::path::Path,
    project_id: &str,
    file_path: &str,
    content: &str,
    files_list: &[Value],
) {
    let axiom_dir = proj_dir.join(".axon");
    let _ = std::fs::create_dir_all(&axiom_dir);
    let contracts_path = axiom_dir.join("axon-contracts.json");

    let mut contracts_root: Value = if contracts_path.exists() {
        if let Ok(c) = std::fs::read_to_string(&contracts_path) {
            serde_json::from_str(&c).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        }
    } else {
        serde_json::json!({})
    };

    upsert_file_contract_into_root(&mut contracts_root, project_id, file_path, content, files_list);

    contracts_root["lastUpdated"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
    contracts_root["totalFilesTracked"] = serde_json::json!(
        contracts_root
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| a.len())
            .unwrap_or(0)
    );

    if let Ok(pretty) = serde_json::to_string_pretty(&contracts_root) {
        let _ = std::fs::write(&contracts_path, &pretty);
        let _ = std::fs::write(proj_dir.join("axon-contracts.json"), &pretty);
    }
}

/// Scans all generated/healed project files on disk and writes the up-to-date
/// `.axon/axon-contracts.json` and root `axon-contracts.json` in a single pass.
pub fn refresh_axiom_contracts_for_project(
    proj_dir: &std::path::Path,
    project_id: &str,
    files_list: &[Value],
) {
    let axiom_dir = proj_dir.join(".axon");
    let _ = std::fs::create_dir_all(&axiom_dir);
    let contracts_path = axiom_dir.join("axon-contracts.json");

    let mut contracts_root = serde_json::json!({
        "version": "1.0",
        "projectId": project_id,
        "lastUpdated": chrono::Utc::now().to_rfc3339(),
        "files": []
    });

    fn collect_project_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if path.is_dir() {
                    if name != "node_modules"
                        && name != ".next"
                        && name != ".git"
                        && name != ".axon"
                        && name != "dist"
                        && name != "build"
                        && name != "target"
                    {
                        collect_project_files(&path, out);
                    }
                } else if path.is_file() {
                    let lower = name.to_lowercase();
                    if lower.ends_with(".ts")
                        || lower.ends_with(".tsx")
                        || lower.ends_with(".js")
                        || lower.ends_with(".jsx")
                        || lower.ends_with(".css")
                        || lower.ends_with(".scss")
                        || lower.ends_with(".prisma")
                        || lower == "package.json"
                        || lower == "tsconfig.json"
                        || lower.starts_with("next.config.")
                        || lower.starts_with("tailwind.config.")
                    {
                        out.push(path);
                    }
                }
            }
        }
    }

    let mut discovered_paths = Vec::new();
    collect_project_files(proj_dir, &mut discovered_paths);
    discovered_paths.sort();

    let mut all_file_specs: Vec<Value> = files_list.to_vec();
    for p in &discovered_paths {
        if let Ok(rel) = p.strip_prefix(proj_dir) {
            let rel_norm = rel.to_string_lossy().replace('\\', "/");
            if !all_file_specs.iter().any(|v| {
                v.get("path")
                    .and_then(|x| x.as_str())
                    .map_or(false, |s| s.replace('\\', "/") == rel_norm)
            }) {
                all_file_specs.push(serde_json::json!({ "path": rel_norm }));
            }
        }
    }

    for p in &discovered_paths {
        if let Ok(rel) = p.strip_prefix(proj_dir) {
            let rel_norm = rel.to_string_lossy().replace('\\', "/");
            if let Ok(content) = std::fs::read_to_string(p) {
                upsert_file_contract_into_root(&mut contracts_root, project_id, &rel_norm, &content, &all_file_specs);
            }
        }
    }

    contracts_root["lastUpdated"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
    contracts_root["totalFilesTracked"] = serde_json::json!(
        contracts_root
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| a.len())
            .unwrap_or(0)
    );

    if let Ok(pretty) = serde_json::to_string_pretty(&contracts_root) {
        let _ = std::fs::write(&contracts_path, &pretty);
        let _ = std::fs::write(proj_dir.join("axon-contracts.json"), &pretty);
    }
}

/// Formats cross-file dependency and capability contracts from `.axon/axon-contracts.json`
/// into a compact, dependency-prioritized context block for subsequent LLM generations.
pub fn format_axiom_contracts_prompt(proj_dir: &std::path::Path, current_file_path: &str) -> String {
    let contracts_path = proj_dir.join(".axon").join("axon-contracts.json");
    if !contracts_path.exists() {
        return String::new();
    }
    let Ok(content) = std::fs::read_to_string(&contracts_path) else {
        return String::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(&content) else {
        return String::new();
    };
    let Some(files) = root.get("files").and_then(|f| f.as_array()) else {
        return String::new();
    };
    if files.is_empty() {
        return String::new();
    }

    let cur_norm = current_file_path.replace('\\', "/");
    let mut direct_deps: std::collections::HashSet<String> = files
        .iter()
        .find(|entry| {
            entry
                .get("path")
                .and_then(|p| p.as_str())
                .map(|p| p.replace('\\', "/").eq_ignore_ascii_case(&cur_norm))
                .unwrap_or(false)
        })
        .and_then(|entry| entry.get("dependencies"))
        .and_then(|d| d.get("internal"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.replace('\\', "/").to_lowercase()))
                .collect()
        })
        .unwrap_or_default();

    if let Ok(map_raw) = std::fs::read_to_string(proj_dir.join("axon-map.json")) {
        if let Ok(map_val) = serde_json::from_str::<Value>(&map_raw) {
            if let Some(files_obj) = map_val.get("files").and_then(|f| f.as_object()) {
                for (p, info) in files_obj {
                    if p.replace('\\', "/").eq_ignore_ascii_case(&cur_norm) {
                        if let Some(deps) = info.get("dependencies").and_then(|d| d.as_array()) {
                            for d in deps.iter().filter_map(|v| v.as_str()) {
                                direct_deps.insert(d.replace('\\', "/").to_lowercase());
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    let mut ranked: Vec<((u8, String), String)> = Vec::new();
    for entry in files {
        let raw_path = entry.get("path").and_then(|p| p.as_str()).unwrap_or("");
        let path = raw_path.replace('\\', "/");
        if path.is_empty() || path.eq_ignore_ascii_case(&cur_norm) {
            continue;
        }
        let role = entry.get("role").and_then(|r| r.as_str()).unwrap_or("source-module");
        if role == "configuration" {
            continue;
        }
        let is_app_route_role = role == "page-route" || role == "layout";
        let exports: Vec<&str> = if is_app_route_role {
            Vec::new()
        } else {
            entry
                .get("capabilities")
                .and_then(|c| c.get("exports"))
                .and_then(|e| e.as_array())
                .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default()
        };
        let members: Vec<&str> = if is_app_route_role {
            Vec::new()
        } else {
            entry
                .get("capabilities")
                .and_then(|c| c.get("members"))
                .and_then(|e| e.as_array())
                .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default()
        };
        let endpoints: Vec<&str> = entry
            .get("capabilities")
            .and_then(|c| c.get("endpoints"))
            .and_then(|e| e.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let models: Vec<&str> = entry
            .get("capabilities")
            .and_then(|c| c.get("models"))
            .and_then(|e| e.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let enums: Vec<&str> = entry
            .get("capabilities")
            .and_then(|c| c.get("enums"))
            .and_then(|e| e.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let api_calls: Vec<&str> = entry
            .get("consumedContracts")
            .and_then(|c| c.get("apiCalls"))
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let routes: Vec<&str> = entry
            .get("connectedRoutes")
            .and_then(|r| r.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();

        if exports.is_empty()
            && members.is_empty()
            && endpoints.is_empty()
            && models.is_empty()
            && enums.is_empty()
            && api_calls.is_empty()
            && routes.is_empty()
        {
            continue;
        }

        let priority: u8 = if direct_deps.contains(&path.to_lowercase()) {
            0
        } else {
            match role {
                "database-schema" | "domain-model" => 1,
                "client-hook" => 2,
                "source-module" | "layout" => 3,
                "api-route" => 4,
                "ui-component" => 5,
                "page-route" => 6,
                _ => 7,
            }
        };

        let mut summary = format!("- {} [{}]", path, role);
        if !exports.is_empty() {
            summary.push_str(&format!(" exports:[{}]", exports.join(", ")));
        }
        if !members.is_empty() {
            let cap_members: Vec<&str> = members.iter().take(12).copied().collect();
            summary.push_str(&format!(" members:[{}]", cap_members.join(", ")));
        }
        if !models.is_empty() {
            summary.push_str(&format!(" models:[{}]", models.join(", ")));
        }
        if !enums.is_empty() {
            summary.push_str(&format!(" enums:[{}]", enums.join(", ")));
        }
        if !endpoints.is_empty() {
            summary.push_str(&format!(" endpoints:[{}]", endpoints.join(", ")));
        }
        if !api_calls.is_empty() {
            summary.push_str(&format!(" calls:[{}]", api_calls.join(", ")));
        }
        if !routes.is_empty() {
            summary.push_str(&format!(" links:[{}]", routes.join(", ")));
        }
        ranked.push(((priority, path), summary));
    }

    ranked.sort_by(|a, b| a.0.cmp(&b.0));

    let mut lines: Vec<String> = Vec::new();
    let mut total_chars: usize = 0;
    for (_, summary) in ranked {
        if lines.len() >= 24 {
            break;
        }
        if !lines.is_empty() && total_chars + summary.len() + 1 > 3500 {
            break;
        }
        total_chars += summary.len() + 1;
        lines.push(summary);
    }

    if lines.is_empty() {
        String::new()
    } else {
        format!("CROSS-FILE CONTRACTS REGISTRY (.axon/axon-contracts.json):\n{}\n", lines.join("\n"))
    }
}

fn parse_lbg_relation_entry(raw: &str) -> (String, String, bool) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new(), false);
    }
    let (rel_field, type_part) = if let Some((lhs, rhs)) = trimmed.split_once(':') {
        let f = lhs.split_whitespace().next().unwrap_or("").trim().to_string();
        let t = rhs.split_whitespace().next().unwrap_or("").trim();
        (f, t)
    } else {
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() >= 2 && toks[1].chars().next().map_or(false, |c| c.is_ascii_uppercase()) {
            (toks[0].to_string(), toks[1])
        } else {
            (String::new(), toks.first().copied().unwrap_or(""))
        }
    };
    let clean_tok = type_part.split('(').next().unwrap_or(type_part).trim();
    let is_array = clean_tok.contains('[');
    let target_model = clean_tok
        .replace(['?', '[', ']', ',', ';'], "")
        .trim()
        .to_string();
    (rel_field, target_model, is_array)
}

fn is_valid_lbg_api_endpoint_key(key: &str) -> bool {
    let kt = key.trim();
    if kt.is_empty() {
        return false;
    }
    if kt.starts_with('/') || kt.contains("/api/") {
        return true;
    }
    let mut parts = kt.split_whitespace();
    if let (Some(method), Some(path), None) = (parts.next(), parts.next(), parts.next()) {
        let m_up = method.to_uppercase();
        if matches!(m_up.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS")
            && path.starts_with('/')
        {
            return true;
        }
    }
    false
}

fn is_prisma_primitive_or_scalar_type(base_ty: &str) -> bool {
    matches!(
        base_ty,
        "String"
            | "Int"
            | "Float"
            | "Boolean"
            | "DateTime"
            | "Json"
            | "Bytes"
            | "BigInt"
            | "Decimal"
            | "string"
            | "number"
            | "boolean"
            | "Date"
            | "any"
            | "unknown"
            | "object"
    )
}

fn parse_lbg_field_name_and_type(raw: &str) -> (String, Option<(String, bool)>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }
    if let Some((lhs, rhs)) = trimmed.split_once(':') {
        let fname = lhs.split_whitespace().next().unwrap_or("").trim().to_string();
        let type_tok = rhs
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split('(')
            .next()
            .unwrap_or("")
            .trim();
        let is_arr = type_tok.contains('[');
        let base_ty = type_tok.replace(['?', '[', ']', ',', ';'], "").trim().to_string();
        let ty_opt = if base_ty.is_empty() { None } else { Some((base_ty, is_arr)) };
        (fname, ty_opt)
    } else {
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        let fname = toks.first().copied().unwrap_or("").trim().to_string();
        if toks.len() >= 2 {
            let type_tok = toks[1].split('(').next().unwrap_or(toks[1]).trim();
            let is_arr = type_tok.contains('[');
            let base_ty = type_tok.replace(['?', '[', ']', ',', ';'], "").trim().to_string();
            let ty_opt = if base_ty.is_empty() { None } else { Some((base_ty, is_arr)) };
            (fname, ty_opt)
        } else {
            (fname, None)
        }
    }
}

/// Validates and cleans relational graph contracts inside `live_builder_guide.json` using
/// model-agnostic Prisma graph invariants:
/// - Prunes non-path prose headings accidentally placed in `sharedContracts.api.endpoints`,
/// - Rejects relations referencing undeclared models (`target_model` missing from `models`),
/// - Rejects unsupervised self-list relations (`M[]`) that lack a singular `M?` partner (or pair),
/// - Rejects one-sided broken relations whose target model has neither an opposite relation nor FK,
/// - Keeps `typedFields` and `fields` consistent by pruning removed relation/undeclared model refs.
/// Preserves single-model (`models.len() < 2`) partial database contracts unchanged.
/// Synchronizes `generationPipeline[*].status` inside `.axon/live_builder_guide.json`
/// based on completed files (marking phases `completed`, `in_progress`, or `pending`),
/// or sets all non-empty pipeline phases to `completed` once generation completes (`all_done = true`).
pub fn sync_live_builder_guide_pipeline_status(
    proj_dir: &Path,
    completed_files: &[String],
    all_done: bool,
) {
    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    if !lbg_path.is_file() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&lbg_path) else {
        return;
    };
    let Ok(mut lbg) = serde_json::from_str::<Value>(&raw) else {
        return;
    };

    let norm_done: std::collections::HashSet<String> = completed_files
        .iter()
        .map(|f| f.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase())
        .collect();

    let mut changed = false;
    if let Some(phases) = lbg.get_mut("generationPipeline").and_then(|v| v.as_array_mut()) {
        for phase in phases.iter_mut() {
            let phase_files: Vec<String> = phase
                .get("files")
                .and_then(|f| f.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .map(|s| s.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase())
                        .collect()
                })
                .unwrap_or_default();

            let next_status = if all_done {
                "completed"
            } else if phase_files.is_empty() {
                "pending"
            } else {
                let done_count = phase_files.iter().filter(|pf| norm_done.contains(*pf)).count();
                if done_count >= phase_files.len() {
                    "completed"
                } else if done_count > 0 {
                    "in_progress"
                } else {
                    "pending"
                }
            };

            let prev_status = phase.get("status").and_then(|s| s.as_str()).unwrap_or("");
            if prev_status != next_status {
                if let Some(obj) = phase.as_object_mut() {
                    obj.insert("status".to_string(), serde_json::json!(next_status));
                    changed = true;
                }
            }
        }
    }

    if changed {
        if let Ok(pretty) = serde_json::to_string_pretty(&lbg) {
            let _ = fs::write(&lbg_path, pretty);
        }
    }
}

pub fn sanitize_live_builder_guide_contracts(lbg: &Value) -> Value {
    let mut out = lbg.clone();

    if let Some(ep_obj) = out
        .get_mut("sharedContracts")
        .and_then(|c| c.get_mut("api"))
        .and_then(|a| a.get_mut("endpoints"))
        .and_then(|e| e.as_object_mut())
    {
        ep_obj.retain(|k, _| is_valid_lbg_api_endpoint_key(k));
    }

    let (declared_enums, has_declared_enums): (std::collections::HashSet<String>, bool) = out
        .get("sharedContracts")
        .and_then(|c| c.get("database"))
        .and_then(|d| d.get("enums"))
        .and_then(|e| e.as_object())
        .map(|obj| (obj.keys().cloned().collect(), !obj.is_empty()))
        .unwrap_or_default();

    let Some(models_obj) = out
        .get_mut("sharedContracts")
        .and_then(|c| c.get_mut("database"))
        .and_then(|d| d.get_mut("models"))
        .and_then(|m| m.as_object_mut())
    else {
        return out;
    };

    let declared_models: std::collections::HashSet<String> = models_obj.keys().cloned().collect();
    if declared_models.len() < 2 {
        return out;
    }

    let fields_map: std::collections::HashMap<String, std::collections::HashSet<String>> = models_obj
        .iter()
        .map(|(m_name, m_val)| {
            let fset: std::collections::HashSet<String> = m_val
                .get("fields")
                .and_then(|f| f.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .filter_map(|s| s.split([':', ' ', '\t']).next())
                        .map(|s| s.trim().to_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            (m_name.clone(), fset)
        })
        .collect();

    let mut removed_rel_fields: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();
    let mut removed_rel_targets: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();

    let max_iters = declared_models.len() + 1;
    for _ in 0..max_iters {
        let mut rels_snapshot: std::collections::HashMap<String, Vec<(String, String, bool)>> = std::collections::HashMap::new();
        for (m_name, m_val) in models_obj.iter() {
            let parsed_list: Vec<(String, String, bool)> = m_val
                .get("relations")
                .and_then(|r| r.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(parse_lbg_relation_entry)
                        .collect()
                })
                .unwrap_or_default();
            rels_snapshot.insert(m_name.clone(), parsed_list);
        }

        let mut changed_any = false;
        let model_keys: Vec<String> = models_obj.keys().cloned().collect();
        for m_name in model_keys {
            let Some(m_obj) = models_obj.get_mut(&m_name).and_then(|v| v.as_object_mut()) else {
                continue;
            };
            let Some(rels_arr) = m_obj.get("relations").and_then(|r| r.as_array()).cloned() else {
                continue;
            };

            let self_rels = rels_snapshot.get(&m_name).map(|v| v.as_slice()).unwrap_or(&[]);
            let self_singular_count = self_rels
                .iter()
                .filter(|(_, tgt, is_arr)| *tgt == m_name && !*is_arr)
                .count();
            let self_list_count = self_rels
                .iter()
                .filter(|(_, tgt, is_arr)| *tgt == m_name && *is_arr)
                .count();
            let self_fields = fields_map.get(&m_name);

            let mut filtered_rels: Vec<Value> = Vec::with_capacity(rels_arr.len());
            for rel_val in &rels_arr {
                let Some(rel_str) = rel_val.as_str() else {
                    filtered_rels.push(rel_val.clone());
                    continue;
                };
                let (rel_field, target_model, is_array) = parse_lbg_relation_entry(rel_str);
                let mut record_removed = || {
                    if !rel_field.is_empty() {
                        removed_rel_fields
                            .entry(m_name.clone())
                            .or_default()
                            .insert(rel_field.to_lowercase());
                    }
                    if !target_model.is_empty() {
                        removed_rel_targets
                            .entry(m_name.clone())
                            .or_default()
                            .insert(target_model.clone());
                    }
                };
                if target_model.is_empty() || !declared_models.contains(&target_model) {
                    record_removed();
                    changed_any = true;
                    continue;
                }

                if target_model == m_name {
                    if is_array && self_singular_count == 0 && self_list_count < 2 {
                        record_removed();
                        changed_any = true;
                        continue;
                    }
                    filtered_rels.push(rel_val.clone());
                    continue;
                }

                let target_has_rel_back = rels_snapshot
                    .get(&target_model)
                    .map(|list| list.iter().any(|(_, t, _)| *t == m_name))
                    .unwrap_or(false);
                let m_fk_camel = format!("{}id", m_name.to_lowercase());
                let m_fk_snake = format!("{}_id", m_name.to_lowercase());
                let target_has_fk_to_m = fields_map
                    .get(&target_model)
                    .map(|fs| fs.contains(&m_fk_camel) || fs.contains(&m_fk_snake))
                    .unwrap_or(false);
                let self_has_fk_to_target = self_fields
                    .map(|fs| {
                        let t_camel = format!("{}id", target_model.to_lowercase());
                        let t_snake = format!("{}_id", target_model.to_lowercase());
                        let f_camel = if rel_field.is_empty() { String::new() } else { format!("{}id", rel_field.to_lowercase()) };
                        let f_snake = if rel_field.is_empty() { String::new() } else { format!("{}_id", rel_field.to_lowercase()) };
                        fs.contains(&t_camel)
                            || fs.contains(&t_snake)
                            || (!f_camel.is_empty() && fs.contains(&f_camel))
                            || (!f_snake.is_empty() && fs.contains(&f_snake))
                    })
                    .unwrap_or(false);

                let keep = target_has_rel_back
                    || (is_array && target_has_fk_to_m)
                    || (!is_array && self_has_fk_to_target);
                if keep {
                    filtered_rels.push(rel_val.clone());
                } else {
                    record_removed();
                    changed_any = true;
                }
            }

            if filtered_rels.len() != rels_arr.len() {
                m_obj.insert("relations".to_string(), Value::Array(filtered_rels));
            }
        }

        if !changed_any {
            break;
        }
    }

    // Propagate pruned relations & undeclared non-scalar types to `typedFields` and `fields`
    let model_keys: Vec<String> = models_obj.keys().cloned().collect();
    for m_name in model_keys {
        let Some(m_obj) = models_obj.get_mut(&m_name).and_then(|v| v.as_object_mut()) else {
            continue;
        };
        let mut pruned_names: std::collections::HashSet<String> = removed_rel_fields
            .get(&m_name)
            .cloned()
            .unwrap_or_default();
        let bad_targets: std::collections::HashSet<String> = removed_rel_targets
            .get(&m_name)
            .cloned()
            .unwrap_or_default();

        let should_prune_entry = |raw_entry: &str, extra_pruned: &std::collections::HashSet<String>| -> (bool, String) {
            let (fname, ty_opt) = parse_lbg_field_name_and_type(raw_entry);
            let fname_low = fname.to_lowercase();
            if !fname_low.is_empty() && extra_pruned.contains(&fname_low) {
                return (true, fname_low);
            }
            if let Some((base_ty, is_arr)) = ty_opt {
                if bad_targets.contains(&base_ty) {
                    return (true, fname_low);
                }
                if !is_prisma_primitive_or_scalar_type(&base_ty)
                    && !declared_models.contains(&base_ty)
                    && !base_ty.starts_with("Unsupported")
                    && (is_arr || (has_declared_enums && !declared_enums.contains(&base_ty)))
                {
                    return (true, fname_low);
                }
            }
            (false, fname_low)
        };

        if let Some(tf_arr) = m_obj.get("typedFields").and_then(|f| f.as_array()).cloned() {
            let mut filtered_tf: Vec<Value> = Vec::with_capacity(tf_arr.len());
            for val in &tf_arr {
                if let Some(s) = val.as_str() {
                    let (prune, fname_low) = should_prune_entry(s, &pruned_names);
                    if prune {
                        if !fname_low.is_empty() {
                            pruned_names.insert(fname_low);
                        }
                        continue;
                    }
                }
                filtered_tf.push(val.clone());
            }
            if filtered_tf.len() != tf_arr.len() {
                m_obj.insert("typedFields".to_string(), Value::Array(filtered_tf));
            }
        }

        if let Some(f_arr) = m_obj.get("fields").and_then(|f| f.as_array()).cloned() {
            let mut filtered_f: Vec<Value> = Vec::with_capacity(f_arr.len());
            for val in &f_arr {
                if let Some(s) = val.as_str() {
                    let (prune, _) = should_prune_entry(s, &pruned_names);
                    if prune {
                        continue;
                    }
                }
                filtered_f.push(val.clone());
            }
            if filtered_f.len() != f_arr.len() {
                m_obj.insert("fields".to_string(), Value::Array(filtered_f));
            }
        }
    }

    out
}

/// Formats database contract JSON into a compact, high-signal prompt block.
pub fn format_database_contract_prompt(db_val: &Value) -> String {
    let mut out = String::new();
    if let Some(models) = db_val.get("models").and_then(|m| m.as_object()) {
        if !models.is_empty() {
            out.push_str("ACTIVE DATABASE MODELS:\n");
            for (m_name, m_data) in models {
                let fields = m_data.get("typedFields")
                    .or_else(|| m_data.get("fields"))
                    .and_then(|f| f.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                    .unwrap_or_default();
                let scalars = m_data.get("fields")
                    .and_then(|f| f.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                    .unwrap_or_default();
                let relations = m_data.get("relations")
                    .and_then(|r| r.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                    .unwrap_or_default();
                let delegate = m_data.get("delegate")
                    .and_then(|d| d.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| model_to_prisma_delegate(m_name));
                let required = m_data.get("requiredFields")
                    .and_then(|r| r.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                    .unwrap_or_default();

                let scalars_line = if !scalars.is_empty() { scalars } else { fields.clone() };
                out.push_str(&format!("- model {} {{\n    scalars: [{}]\n    relations: [{}]\n", m_name, scalars_line, relations));
                if m_data.get("typedFields").is_some() && !fields.is_empty() {
                    out.push_str(&format!("    types: [{}]\n", fields));
                }
                if !delegate.is_empty() {
                    out.push_str(&format!("    delegate: prisma.{}\n", delegate));
                }
                if !required.is_empty() {
                    out.push_str(&format!("    requiredOnCreate: [{}]\n", required));
                }
                out.push_str("  }\n");
            }
        }
    }

    if let Some(enums) = db_val.get("enums").and_then(|e| e.as_object()) {
        if !enums.is_empty() {
            out.push_str("DATABASE ENUMS:\n");
            for (e_name, e_vals) in enums {
                let vals = e_vals.as_array()
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                    .unwrap_or_default();
                out.push_str(&format!("- enum {} {{ {} }}\n", e_name, vals));
            }
        }
    }

    out
}

/// Formats API endpoints contract JSON into a compact prompt block.
pub fn format_api_endpoints_prompt(api_val: &Value) -> String {
    let mut out = String::new();
    let endpoints = api_val.get("endpoints").and_then(|e| e.as_object()).or_else(|| api_val.as_object());
    if let Some(eps) = endpoints {
        let mut valid_lines: Vec<String> = Vec::new();
        for (ep_path, methods_val) in eps {
            if !is_valid_lbg_api_endpoint_key(ep_path) {
                continue;
            }
            let methods = methods_val.as_array()
                .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<&str>>().join(", "))
                .unwrap_or_else(|| "GET".to_string());
            valid_lines.push(format!("- [{}] {}\n", methods, ep_path));
        }
        if !valid_lines.is_empty() {
            out.push_str("VERIFIED API ENDPOINTS TO CALL:\n");
            for line in valid_lines {
                out.push_str(&line);
            }
        }
    }
    out
}

/// Formats custom hooks contract JSON into a compact prompt block.
pub fn format_hooks_prompt(hooks_val: &Value) -> String {
    let mut out = String::new();
    if let Some(hooks) = hooks_val.as_object() {
        if !hooks.is_empty() {
            out.push_str("VERIFIED CUSTOM HOOKS (Import from '@/hooks'):\n");
            for (h_name, _) in hooks {
                out.push_str(&format!("- {}\n", h_name));
            }
        }
    }
    out
}

fn normalize_manifest_rel_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase()
}

/// Renders structured `manifest.softwareSpecs` (services, custom packages, data views/tables with
/// column functionality and reactive data flows, plus "what & HOW" custom instructions) into
/// scope-specific directives for Manifest Expansion, Prisma, API routes, and React UI generation.
pub fn format_software_specs_prompt(specs: &Value, scope: &str) -> String {
    let services: Vec<String> = specs
        .get("services")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let custom_packages: Vec<String> = specs
        .get("customPackages")
        .and_then(|p| p.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let data_views: Vec<&Value> = specs
        .get("dataViews")
        .and_then(|d| d.as_array())
        .map(|arr| arr.iter().collect())
        .unwrap_or_default();

    let custom_instructions = specs
        .get("customInstructions")
        .and_then(|c| c.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    if services.is_empty()
        && custom_packages.is_empty()
        && data_views.is_empty()
        && custom_instructions.is_empty()
    {
        return String::new();
    }

    let mut out = String::from("SOFTWARE SPECIFICS CONTRACT (USER-DEFINED REQUIREMENTS):\n");

    if !services.is_empty() || !custom_packages.is_empty() {
        if !services.is_empty() {
            out.push_str(&format!("- Selected Services: {}\n", services.join(", ")));
        }
        if !custom_packages.is_empty() {
            out.push_str(&format!(
                "- Requested Custom NPM Packages: {}\n",
                custom_packages.join(", ")
            ));
        }
        match scope {
            "api" => out.push_str("- Service Integration Rule: Implement backend integration routes for selected services with graceful zero-key offline/preview fallbacks when env vars are unset.\n"),
            "ui" => out.push_str("- UI Service Rule: Wire interactive client actions to the corresponding service endpoints/packages safely inside 'use client' boundaries.\n"),
            _ => {}
        }
    }

    if !data_views.is_empty() {
        out.push_str("- User-Defined Data Views & Tables:\n");
        for view in &data_views {
            let entity = view
                .get("entityName")
                .and_then(|e| e.as_str())
                .unwrap_or("Entity");
            let view_type = view
                .get("viewType")
                .and_then(|v| v.as_str())
                .unwrap_or("table");
            let desc = view
                .get("description")
                .and_then(|d| d.as_str())
                .map(|s| s.trim())
                .unwrap_or("");
            if desc.is_empty() {
                out.push_str(&format!("  * View \"{}\" [type: {}]\n", entity, view_type));
            } else {
                out.push_str(&format!(
                    "  * View \"{}\" [type: {}] — {}\n",
                    entity, view_type, desc
                ));
            }

            if let Some(cols) = view.get("columns").and_then(|c| c.as_array()) {
                for col in cols {
                    let c_name = col.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    if c_name.is_empty() {
                        continue;
                    }
                    let c_type = col
                        .get("dataType")
                        .and_then(|t| t.as_str())
                        .unwrap_or("text");
                    let db_field = col
                        .get("dbField")
                        .and_then(|d| d.as_str())
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(c_name);
                    let func = col
                        .get("functionality")
                        .and_then(|f| f.as_str())
                        .map(|s| s.trim())
                        .unwrap_or("");
                    if func.is_empty() {
                        out.push_str(&format!(
                            "    - Column \"{}\" [type: {}, dbField: \"{}\"]\n",
                            c_name, c_type, db_field
                        ));
                    } else {
                        out.push_str(&format!(
                            "    - Column \"{}\" [type: {}, dbField: \"{}\"] -> {}\n",
                            c_name, c_type, db_field, func
                        ));
                    }
                }
            }

            if let Some(actions) = view.get("actions").and_then(|a| a.as_array()) {
                let action_list: Vec<&str> = actions
                    .iter()
                    .filter_map(|a| a.as_str().map(|s| s.trim()))
                    .filter(|s| !s.is_empty())
                    .collect();
                if !action_list.is_empty() {
                    out.push_str(&format!("    - View Actions: {}\n", action_list.join(", ")));
                }
            }

            if let Some(flows) = view.get("dataFlows").and_then(|f| f.as_array()) {
                if !flows.is_empty() {
                    out.push_str("    - REACTIVE DATA FLOWS (WHEN -> THEN / DB WRITE):\n");
                    for flow in flows {
                        let trigger = flow.get("trigger").and_then(|t| t.as_str()).unwrap_or("");
                        let src = flow
                            .get("sourceField")
                            .and_then(|s| s.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty());
                        let tgt = flow
                            .get("targetDbField")
                            .and_then(|t| t.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty());
                        let effect = flow.get("effect").and_then(|e| e.as_str()).unwrap_or("");
                        let src_str = src.map(|s| format!(" [sourceField: {}]", s)).unwrap_or_default();
                        let tgt_str = tgt.map(|t| format!(" [write DB field: {}]", t)).unwrap_or_default();
                        out.push_str(&format!(
                            "      > WHEN {}{} -> THEN {}{}\n",
                            trigger, src_str, effect, tgt_str
                        ));
                    }
                }
            }
        }

        match scope {
            "expansion" => out.push_str("- EXPANSION RULE: Ensure prisma/schema.prisma models, API routes (/api/<entity>/route.ts), and UI pages/components exist for every defined View and Service above.\n"),
            "prisma" => out.push_str("- PRISMA CONTRACT: Declare exact Prisma models for every View entity above, including scalar/enum columns matching every `dbField` plus every reactive flow's `sourceField` and `targetDbField`.\n"),
            "api" => out.push_str("- API FLOW CONTRACT: Support CRUD + filtering/sorting/actions for every View column, and execute EVERY `REACTIVE DATA FLOW` transactionally inside POST/PATCH/PUT handlers (writing `sourceField` into `targetDbField` when triggered).\n"),
            "ui" => out.push_str("- UI TABLE/VIEW CONTRACT: Render every View with its exact layout (`viewType`), exact column headers, column interactivity (inline edit, dropdown filters, sortable badges, actions), and live API calls triggering the reactive data flows with immediate UI refresh.\n"),
            _ => {}
        }
    }

    if !custom_instructions.is_empty() {
        let distilled = distill_custom_instructions_for_scope(&custom_instructions, scope);
        if !distilled.is_empty() {
            out.push_str(&format!(
                "- Custom Functional Instructions (WHAT & HOW):\n{}\n",
                distilled
            ));
        }
    }

    out
}

/// Compresses large Markdown/LaTeX `customInstructions` into a high-signal, 7B-safe budget
/// so expansion and per-file coder prompts keep core domain semantics without flooding context.
pub fn distill_custom_instructions_for_scope(raw: &str, scope: &str) -> String {
    let budget: usize = match scope {
        "expansion" | "prisma" => 2200,
        _ => 1100,
    };
    let mut kept_lines: Vec<String> = Vec::new();
    let mut prev_blank = false;

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !prev_blank && !kept_lines.is_empty() {
                kept_lines.push(String::new());
            }
            prev_blank = true;
            continue;
        }
        // Drop pure horizontal rules and Markdown table separator rows (`| --- | --- |`)
        if t.chars().all(|c| matches!(c, '-' | '*' | '_' | '=' | '|' | ' '))
            || (t.starts_with('|') && t.contains("---"))
            || t == "$$"
        {
            continue;
        }
        prev_blank = false;
        kept_lines.push(t.to_string());
    }

    let joined = kept_lines.join("\n");
    if joined.chars().count() <= budget {
        return joined;
    }
    let truncated: String = joined.chars().take(budget.saturating_sub(4)).collect();
    format!("{} ...", truncated.trim_end())
}

/// Merges Ollama-expanded manifest files with original server-curated files without losing rich
/// server-side descriptions or metadata when a path already exists in the expanded list.
pub fn merge_expanded_manifest_files(orig_files: &[Value], expanded_files: Vec<Value>) -> Vec<Value> {
    let mut orig_by_path: std::collections::HashMap<String, &Value> = std::collections::HashMap::new();
    for orig in orig_files {
        if let Some(orig_path) = orig.get("path").and_then(|p| p.as_str()) {
            orig_by_path.insert(normalize_manifest_rel_path(orig_path), orig);
        }
    }

    let mut merged: Vec<Value> = expanded_files
        .into_iter()
        .map(|mut exp_file| {
            let norm_path = exp_file
                .get("path")
                .and_then(|p| p.as_str())
                .map(normalize_manifest_rel_path)
                .unwrap_or_default();
            if let Some(orig) = orig_by_path.get(&norm_path) {
                let orig_desc = orig.get("description").and_then(|d| d.as_str()).unwrap_or("").trim();
                let exp_desc = exp_file
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if let Some(obj) = exp_file.as_object_mut() {
                    if orig_desc.len() > exp_desc.len() {
                        let combined = if !exp_desc.is_empty()
                            && !orig_desc.to_ascii_lowercase().contains(&exp_desc.to_ascii_lowercase())
                        {
                            format!("{} {}", orig_desc, exp_desc)
                        } else {
                            orig_desc.to_string()
                        };
                        obj.insert("description".to_string(), serde_json::json!(combined));
                    }
                    for key in ["internalDependencies", "dependencies", "defaultContent", "role"] {
                        let missing = obj.get(key).map_or(true, |v| {
                            v.is_null()
                                || v.as_array().map_or(false, |a| a.is_empty())
                                || v.as_str().map_or(false, |s| s.trim().is_empty())
                        });
                        if missing {
                            if let Some(orig_val) = orig.get(key) {
                                obj.insert(key.to_string(), orig_val.clone());
                            }
                        }
                    }
                }
            }
            exp_file
        })
        .collect();

    let existing_paths: std::collections::HashSet<String> = merged
        .iter()
        .filter_map(|f| f.get("path").and_then(|p| p.as_str()).map(normalize_manifest_rel_path))
        .collect();

    for orig in orig_files {
        if let Some(orig_path) = orig.get("path").and_then(|p| p.as_str()) {
            if !existing_paths.contains(&normalize_manifest_rel_path(orig_path)) {
                merged.push(orig.clone());
            }
        }
    }

    merged
}

/// Injects dependencies from `manifest.softwareSpecs` (`resolvedDependencies`, `resolvedDevDependencies`,
/// and `customPackages`) into `metamanifest.requiredFilesTemplates[package.json].mergeDependencies`
/// without removing any existing core framework dependencies.
pub fn inject_software_specs_dependencies_into_metamanifest(metamanifest: &mut Value, specs: &Value) {
    let mut deps = serde_json::Map::new();
    let mut dev_deps = serde_json::Map::new();

    if let Some(obj) = specs.get("resolvedDependencies").and_then(|d| d.as_object()) {
        for (k, v) in obj {
            if let Some(ver) = v.as_str() {
                deps.insert(k.clone(), serde_json::json!(ver));
            }
        }
    }

    if let Some(obj) = specs.get("resolvedDevDependencies").and_then(|d| d.as_object()) {
        for (k, v) in obj {
            if let Some(ver) = v.as_str() {
                dev_deps.insert(k.clone(), serde_json::json!(ver));
            }
        }
    }

    if let Some(custom_pkgs) = specs.get("customPackages").and_then(|p| p.as_array()) {
        let pkg_db = crate::packages::load_packages_db();
        for item in custom_pkgs {
            if let Some(pkg_name) = item.as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                if !deps.contains_key(pkg_name) && !dev_deps.contains_key(pkg_name) {
                    let known_ver = pkg_db
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(pkg_name))
                        .map(|p| p.version.as_str())
                        .unwrap_or("latest");
                    deps.insert(pkg_name.to_string(), serde_json::json!(known_ver));
                }
            }
        }
    }

    if deps.is_empty() && dev_deps.is_empty() {
        return;
    }

    let Some(mm_obj) = metamanifest.as_object_mut() else {
        return;
    };
    if !mm_obj.contains_key("requiredFilesTemplates") {
        mm_obj.insert("requiredFilesTemplates".to_string(), serde_json::json!([]));
    }
    let Some(templates) = mm_obj
        .get_mut("requiredFilesTemplates")
        .and_then(|t| t.as_array_mut())
    else {
        return;
    };

    let mut pkg_idx = templates.iter().position(|t| {
        t.get("path")
            .and_then(|p| p.as_str())
            .map(|p| p.trim().eq_ignore_ascii_case("package.json"))
            .unwrap_or(false)
    });

    if pkg_idx.is_none() {
        templates.push(serde_json::json!({
            "path": "package.json",
            "mergeDependencies": {
                "dependencies": {},
                "devDependencies": {}
            }
        }));
        pkg_idx = Some(templates.len() - 1);
    }

    if let Some(idx) = pkg_idx {
        if let Some(pkg_tpl) = templates[idx].as_object_mut() {
            let merge_obj = pkg_tpl
                .entry("mergeDependencies".to_string())
                .or_insert_with(|| serde_json::json!({ "dependencies": {}, "devDependencies": {} }));
            if let Some(m) = merge_obj.as_object_mut() {
                if !deps.is_empty() {
                    let target_deps = m
                        .entry("dependencies".to_string())
                        .or_insert_with(|| serde_json::json!({}));
                    if let Some(td) = target_deps.as_object_mut() {
                        for (k, v) in deps {
                            td.entry(k).or_insert(v);
                        }
                    }
                }
                if !dev_deps.is_empty() {
                    let target_dev = m
                        .entry("devDependencies".to_string())
                        .or_insert_with(|| serde_json::json!({}));
                    if let Some(tdd) = target_dev.as_object_mut() {
                        for (k, v) in dev_deps {
                            tdd.entry(k).or_insert(v);
                        }
                    }
                }
            }
        }
    }
}

pub fn get_expert_system_prompt(
    file_path: &str,
    project_type: &str,
    overrides_desc: &str,
    pkg_db_summary: &str,
    context_ref: &str,
    routes_ref: &str,
    proj_dir: &std::path::Path,
) -> String {
    get_expert_system_prompt_with_semantics(
        file_path,
        project_type,
        overrides_desc,
        pkg_db_summary,
        context_ref,
        routes_ref,
        proj_dir,
        "",
        None,
        &[],
    )
}

pub fn get_expert_system_prompt_with_semantics(
    file_path: &str,
    project_type: &str,
    _overrides_desc: &str,
    _pkg_db_summary: &str,
    context_ref: &str,
    routes_ref: &str,
    proj_dir: &std::path::Path,
    file_desc: &str,
    semantic_role: Option<&str>,
    capabilities: &[String],
) -> String {
    let path_lower = file_path.to_lowercase().replace('\\', "/");
    let proj_type_lower = project_type.to_lowercase();

    // 1. RUST & TAURI SYSTEM SCOPE (.rs, Cargo.toml)
    if path_lower.ends_with(".rs") {
        return format!(
            "You are a Senior Rust Systems Engineer. Write only clean, production-ready Rust code wrapped in markdown code blocks. No explanations.\n\n\
             RUST IMPLEMENTATION RULES:\n\
             - Write idiomatic, memory-safe Rust adhering to ownership, borrowing, and lifetime rules.\n\
             - Implement robust error handling with Result<T, E> and Option<T>, avoiding bare unwrap() in production paths.\n\
             - Use serde::{{Serialize, Deserialize}} for data structures requiring serialization: annotate structs with #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)].\n\
             - If this file defines Tauri commands, annotate handlers with #[tauri::command] and return clean Result<T, String> types mapped via .map_err(|e| e.to_string()).\n\
             - NO MUTEXGUARD ACROSS .AWAIT: Never hold a std::sync::MutexGuard across an .await boundary. Use tokio::sync::Mutex or drop the guard before awaiting.\n\
             - TAURI V2 EVENTS: When emitting events via window.emit() or app_handle.emit(), always import `use tauri::Emitter;` at the top of the file.\n\
             - NON-BLOCKING WORKERS: Offload CPU-heavy or blocking filesystem operations using tokio::task::spawn_blocking.\n\
             - STRICTLY NO JavaScript, TypeScript, HTML, CSS, or Node.js imports in Rust code.\n\
             FILE: {}\n",
            file_path
        );
    }

    if path_lower.ends_with("cargo.toml") {
        return "You are an expert Rust systems architect. Write only valid, production-ready Cargo.toml code wrapped in markdown code blocks. No explanations.\n\n\
                CARGO.TOML RULES:\n\
                - Define valid [package] metadata with edition = \"2021\".\n\
                - Specify verified, stable crate versions under [dependencies] (e.g. serde, tokio, tauri, etc.).\n\
                - NEVER output npm, package.json, or JavaScript syntax in Cargo.toml.\n".to_string();
    }

    // 2. FLUTTER & DART MOBILE SCOPE (.dart, pubspec.yaml)
    if path_lower.ends_with(".dart") {
        return format!(
            "You are a Senior Flutter & Dart Mobile Developer. Write only clean, production-ready Dart code wrapped in markdown code blocks. No explanations.\n\n\
             FLUTTER RULES:\n\
             - Write clean StatelessWidget or StatefulWidget implementations using Material 3 or Cupertino widgets.\n\
             - Structure mobile layouts using Column, Row, ListView, Container, Padding, and SizedBox.\n\
             - Strictly NO HTML DOM tags (no <div>, <span>, <p>, <a>), no React hooks, and no web CSS.\n\
             - Adhere to Dart sound null-safety standards.\n\
             FILE: {}\n",
            file_path
        );
    }

    if path_lower.ends_with("pubspec.yaml") {
        return "You are an expert Flutter architect. Write only valid pubspec.yaml code wrapped in markdown code blocks. No explanations.\n\n\
                PUBSPEC RULES:\n\
                - Specify valid name, description, version, and environment sdk: \">=3.0.0 <4.0.0\".\n\
                - Include flutter sdk dependency under dependencies and flutter: uses-material-design: true.\n".to_string();
    }

    // 3. REACT NATIVE / EXPO MOBILE SCOPE
    let is_mobile_rn = crate::templates_expo::is_expo_project_type(&proj_type_lower) || path_lower.contains("app.json");
    if is_mobile_rn
        && (path_lower.ends_with(".tsx")
            || path_lower.ends_with(".jsx")
            || path_lower.ends_with(".ts")
            || path_lower.ends_with(".js"))
    {
        return format!(
            "You are a Senior React Native & Expo SDK 52 Mobile Engineer. Write ONLY clean, complete, production-ready React Native TypeScript/JavaScript code wrapped in a markdown code block. No explanations outside code.\n\n\
             EXPO MOBILE ARCHITECTURE & UI RULES:\n\
             - REACT NATIVE PRIMITIVES ONLY: NEVER use HTML DOM tags (<div>, <p>, <span>, <a>, <button>, <h1>, <ul>, <li>, <input>, <html>). ALWAYS use `react-native` primitives (`View`, `Text`, `Pressable`, `TouchableOpacity`, `ScrollView`, `FlatList`, `TextInput`, `StyleSheet`, `Modal`, `Switch`, `ActivityIndicator`) and `SafeAreaView` from `react-native-safe-area-context`.\n\
             - STYLING & DESIGN TOKENS: Use `StyleSheet.create(...)` and import shared semantic design tokens from `@/theme` (`import {{ theme }} from '@/theme'`). Use ONLY exact keys declared in `src/theme.ts`: `theme.colors.{{background, surface, surfaceAlt, primary, primaryText, secondary, text, textMuted, border, success, warning, danger}}`, `theme.spacing.{{xs, sm, md, lg, xl}}`, `theme.radius.{{sm, md, lg, full}}`, `theme.typography.{{title, subtitle, body, caption}}`. Never invent keys like `theme.colors.white`, `theme.colors.error`, `theme.colors.cardBackground`, `theme.fontSizes`, or `theme.borderRadius`. Never use web CSS strings or `boxShadow`.\n\
             - CONTRACT ADHERENCE: Import ONLY exact types, store hooks, functions, and component props shown in PROJECT CONTEXT below using concrete individual file paths (for example `'@/store/useExpenseStore'` and `'@/components/ExpenseCard'`). Import shared types ONLY from `'@/types'`, and when a filter state accepts `'ALL'` alongside a union/enum type, explicitly type it as `useState<MyType | 'ALL'>('ALL')`. Custom store hooks under `src/store` are plain React `useState` hooks — always call them inside the component body using object destructuring (`const {{ items, addItem }} = useMyStore();`) and invoke returned actions directly. For string union types (`export type Foo = 'A' | 'B'`), iterate over a typed constant array (`(['A', 'B'] as const)`) and pass string literals directly (`'A'`).\n\
             - DUAL EXPORTS FOR MODULES: For modules in `src/store`, `src/hooks`, and `src/components`, ALWAYS export BOTH a named export AND default export (e.g. `export function useWorkoutStore() ... export default useWorkoutStore;`).\n\
             - SCROLL CONTAINERS: Use `contentContainerStyle={{ padding: 16, gap: 12 }}` on `ScrollView` and `FlatList` for inner spacing.\n\
             - ICONS: Import icons ONLY from `@expo/vector-icons` (`Ionicons`, `MaterialIcons`, `Feather`). For `Ionicons`, use valid Ionicons names such as `home-outline`, `list-outline`, `fitness-outline`, `barbell-outline`, `heart-outline`, `checkmark-circle-outline`, `ellipse-outline`, `alert-circle-outline`, `add-circle-outline`, `settings-outline`, `person-outline`, `time-outline`, `flame-outline`, `trash-outline`, `cloud-download-outline`, `cloud-upload-outline`.\n\
             - EXPO ROUTER NAVIGATION: Use `useRouter`, `Link`, `useLocalSearchParams`, `Stack`, `Tabs` from `expo-router`. NEVER import `next/link`, `next/navigation`, `next-auth`, `@prisma/client`, or `window.localStorage`.\n\
             - OFFLINE-FIRST PERSISTENCE: Persist local mobile state cleanly using `@react-native-async-storage/async-storage` (`AsyncStorage.getItem`, `AsyncStorage.setItem`, `AsyncStorage.removeItem` ONLY — NEVER call `getItemAsync`/`setItemAsync`) backed by realistic domain seed data and responsive interactive state (filters, modals, toggles, CRUD actions).\n\
             - POLISHED MOBILE UX: Craft rich, thumb-friendly mobile layouts with clear typographic hierarchy, >=44px touch targets, summary KPI cards, interactive lists, empty states, and status pills.\n\
             - TARGET FILE: {}\n{}{}\n",
            file_path,
            if routes_ref.trim().is_empty() {
                String::new()
            } else {
                format!("\n{}\n", routes_ref)
            },
            if context_ref.trim().is_empty() {
                String::new()
            } else {
                format!("\nPROJECT CONTEXT (existing files, stores & types):\n{}\n", context_ref)
            }
        );
    }

    // 4. FILE-SCOPED PROMPT: Styles & CSS (.css, .module.css, .scss)
    if path_lower.ends_with(".css") || path_lower.ends_with(".scss") {
        return format!(
            "You are an expert CSS / Styling Engineer. Write only valid, production-ready CSS code wrapped in markdown code blocks. No explanations.\n\n\
             ROLE: Senior UI/UX & CSS Specialist\n\
             STYLING RULES:\n\
             - Write clean, modern, responsive CSS rules with flexbox, grid, smooth transitions, and accessible colors.\n\
             - If this is a CSS module (e.g. *.module.css), define clean class selectors (camelCase or kebab-case) matching component usage.\n\
             - Do NOT import JavaScript, TypeScript, Prisma, or backend libraries.\n\
             - Do NOT generate empty placeholders; provide full, polished styling rules.\n\n{}",
            crate::policy_registry::prompt_directives_for_file(file_path, false, false)
        );
    }

    // 4b. FILE-SCOPED PROMPT: Electron Main & Preload process files
    if path_lower == "main.js"
        || path_lower.ends_with("/main.js")
        || path_lower == "src/main/index.js"
        || path_lower == "src/main/index.ts"
    {
        return "You are a Senior Electron Desktop Systems Architect. Write only valid CommonJS Electron main process code wrapped in markdown code blocks. No explanations.\n\n\
                ELECTRON MAIN PROCESS RULES:\n\
                - Use CommonJS `const { app, BrowserWindow, ipcMain } = require('electron');` and `const path = require('path');`.\n\
                - NEVER import React hooks, UI components, Prisma, or `@/` path aliases inside the Electron main process.\n\
                - Configure `webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, nodeIntegration: false }`.\n\
                - Load the web renderer URL via `const startUrl = process.env.ELECTRON_START_URL || 'http://localhost:3000'; mainWindow.loadURL(startUrl);`.\n".to_string();
    }

    if path_lower == "preload.js"
        || path_lower.ends_with("/preload.js")
        || path_lower.ends_with("/preload.ts")
    {
        return "You are a Senior Electron Security Engineer. Write only valid CommonJS Electron preload script code wrapped in markdown code blocks. No explanations.\n\n\
                ELECTRON PRELOAD RULES:\n\
                - Use CommonJS `const { contextBridge, ipcRenderer } = require('electron');`.\n\
                - Expose a safe API via `contextBridge.exposeInMainWorld('electronAPI', { invoke: (channel, data) => ipcRenderer.invoke(channel, data), on: (channel, cb) => ipcRenderer.on(channel, (_e, ...args) => cb(...args)) });`.\n\
                - NEVER import React, DOM components, or `@/` path aliases in preload.js.\n".to_string();
    }

    // 5. FILE-SCOPED PROMPT: Web Configuration files
    if path_lower.ends_with("postcss.config.js") || path_lower.ends_with("postcss.config.mjs") {
        return "You are an expert build configuration engineer. Write only valid postcss.config.js code wrapped in markdown code blocks. No explanations.\n\nmodule.exports = {\n  plugins: {\n    tailwindcss: {},\n    autoprefixer: {},\n  },\n};\n".to_string();
    }

    if path_lower.ends_with("tailwind.config.js") || path_lower.ends_with("tailwind.config.ts") {
        return "You are an expert Tailwind CSS configuration engineer. Write only valid tailwind.config.js code wrapped in markdown code blocks. No explanations.\n\
                CRITICAL RULE: NEVER override built-in Tailwind color scales (`gray`, `slate`, `zinc`, `blue`, `indigo`, `red`, `green`, `emerald`, `amber`) with a single flat hex string (e.g. `gray: '#7f8c8d'`), because that deletes utility classes like `bg-gray-100` and `text-gray-700`! Keep `theme.extend` clean or define custom color objects with full 50..900 shades.\n\n\
                /** @type {import('tailwindcss').Config} */\nmodule.exports = {\n  content: [\n    './src/**/*.{js,ts,jsx,tsx,mdx}',\n    './app/**/*.{js,ts,jsx,tsx,mdx}',\n    './components/**/*.{js,ts,jsx,tsx,mdx}',\n    './pages/**/*.{js,ts,jsx,tsx,mdx}',\n  ],\n  theme: {\n    extend: {},\n  },\n  plugins: [],\n};\n".to_string();
    }

    if path_lower.ends_with("tsconfig.json") {
        return "You are a TypeScript Configuration Specialist. Output only a valid, concise Next.js tsconfig.json JSON object wrapped in markdown code blocks. Maximum 30 lines. No explanations.\n\n{\n  \"compilerOptions\": {\n    \"lib\": [\"dom\", \"dom.iterable\", \"esnext\"],\n    \"allowJs\": true,\n    \"skipLibCheck\": true,\n    \"strict\": false,\n    \"noEmit\": true,\n    \"esModuleInterop\": true,\n    \"module\": \"esnext\",\n    \"moduleResolution\": \"bundler\",\n    \"resolveJsonModule\": true,\n    \"isolatedModules\": true,\n    \"jsx\": \"preserve\",\n    \"incremental\": true,\n    \"paths\": {\n      \"@/*\": [\"./src/*\", \"./*\"]\n    }\n  },\n  \"include\": [\"next-env.d.ts\", \"**/*.ts\", \"**/*.tsx\", \".next/types/**/*.ts\"],\n  \"exclude\": [\"node_modules\"]\n}\n".to_string();
    }

    if path_lower.contains("next.config") {
        return "You are a Next.js Configuration Expert. Write only valid next.config.js code wrapped in markdown code blocks. No explanations.\n\n/** @type {import('next').NextConfig} */\nconst nextConfig = {\n  reactStrictMode: true,\n};\n\nmodule.exports = nextConfig;\n".to_string();
    }

    // Read Live Builder Guide contracts if available
    let lbg_path = proj_dir.join(".axon").join("live_builder_guide.json");
    let lbg_val: Option<Value> = if lbg_path.exists() {
        fs::read_to_string(&lbg_path).ok().and_then(|c| serde_json::from_str::<Value>(&c).ok())
    } else {
        None
    };

    // 6. FILE-SCOPED PROMPT: Database & Prisma Schema
    if path_lower.contains("schema.prisma") {
        let db_archetype = get_project_database_archetype_from_dir(proj_dir);
        let mut prompt = format!(
            "You are a Senior Database Architect. Write only the complete, valid schema.prisma code wrapped in markdown code blocks. No explanations.\n\n             {}             DATABASE GENERATION CHAIN-OF-THOUGHT (Execute in strict sequence):\n             Step 1 [Domain Enums]: Define all domain enums (e.g. Role, Status, Priority) at the top of the schema when fixed choice sets exist.\n             Step 2 [Core Entities & Attributes]: Define models with IDs (@id @default(cuid())), scalar columns, and timestamps (createdAt, updatedAt). Make password fields optional (hashedPassword String?).\n             Step 3 [Relational Topography & Foreign Keys]:\n                    - One-to-Many: Put scalar foreign key (e.g. `<parentId> String`) and `@relation(fields: [<parentId>], references: [id])` on `<ChildModel>`. Put the symmetric list field (`<children> <ChildModel>[]`) on `<ParentModel>`.\n                    - One-to-One: Put scalar foreign key WITH `@unique` on `<ChildModel>` (`<parentId> String @unique` and `@relation(fields: [<parentId>], references: [id])`) and optional singular inverse (`<child> <ChildModel>?`) on `<ParentModel>`.\n                    - Multiple Relations Between Same Models: If `<ModelA>` defines two or more relations pointing to the SAME `<ModelB>` (`<roleA> <ModelB>` and `<roleB> <ModelB>?`), you MUST assign distinct `@relation(\"RoleA\", fields: [<roleAId>], references: [id])` / `@relation(\"RoleB\", ...)` tags and matching `@relation(\"RoleA\")` / `@relation(\"RoleB\")` opposite fields on `<ModelB>`.\n                    - Implicit Many-to-Many: Define array fields on both `<ModelA>` and `<ModelB>` ONLY when BOTH sides declare matching opposite arrays.\n             Step 4 [Verification Gate]: Verify before finalizing:\n                    1. Every relation field has an opposite field on a declared model in this schema (zero undefined model types, zero one-sided dangling array fields).\n                    2. Zero duplicate relation fields exist between the same two models.\n                    3. If multiple relations exist between the same two models, each pair has a distinct `@relation(\"Name\")`.\n                    4. Zero self-relations (`Model[]`) exist unless defining a tree with both `parent <Model>? @relation(\"<Model>Hierarchy\", fields: [parentId], references: [id])` and `children <Model>[] @relation(\"<Model>Hierarchy\")`.\n                    5. All foreign key scalars in 1-to-1 relations have `@unique`.\n\n             PRISMA SCHEMA RULES:\n             - The `@relation` attribute MUST ONLY be placed on relational object fields, never on scalar fields.\n             - Referential actions in `@relation` (`onDelete`, `onUpdate`) MUST use exact Prisma PascalCase keywords: `SetNull`, `Cascade`, `Restrict`, `NoAction`, `SetDefault` (NEVER uppercase SQL syntax like `SET_NULL` or `CASCADE`).\n             - For NextAuth schema, the VerificationToken model does not have a direct relation back to the User model.\n             - Fixed sets of values MUST be defined using Prisma `enum Name {{ VAL1 VAL2 }}`, NEVER as a relational `model`.\n",
            db_archetype
        );

        if let Some(ref lbg) = lbg_val {
            let clean_lbg = sanitize_live_builder_guide_contracts(lbg);
            if let Some(db_models) = clean_lbg.get("sharedContracts").and_then(|c| c.get("database")).and_then(|d| d.get("models")) {
                prompt.push_str(&format!("\nREQUIRED DATABASE MODELS CONTRACT:\n{}\n", db_models));
            }
            if let Some(specs) = lbg.get("softwareSpecs") {
                let fmt_specs = format_software_specs_prompt(specs, "prisma");
                if !fmt_specs.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_specs));
                }
            }
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }
        return prompt;
    }

    // 6b. FILE-SCOPED PROMPT: Prisma Client Singleton (src/lib/prisma.ts)
    if path_lower.ends_with("lib/prisma.ts") || path_lower.ends_with("lib/prisma.js") {
        return "You are an expert Prisma and Next.js Database Architect. Output only the complete, valid production-ready src/lib/prisma.ts singleton file wrapped in markdown code blocks. No explanations.\n\n\
                PRISMA SINGLETON RULES:\n\
                - Export a cached PrismaClient on globalThis to prevent connection pool exhaustion during Next.js App Router hot reloading.\n\
                - Export BOTH named (`export const prisma`) and default (`export default prisma`) exports.\n\n\
                ```typescript\n\
                import { PrismaClient } from '@prisma/client';\n\n\
                const globalForPrisma = globalThis as unknown as {\n\
                  prisma: PrismaClient | undefined;\n\
                };\n\n\
                export const prisma =\n\
                  globalForPrisma.prisma ??\n\
                  new PrismaClient({\n\
                    log: process.env.NODE_ENV === 'development' ? ['query', 'error', 'warn'] : ['error'],\n\
                  });\n\n\
                if (process.env.NODE_ENV !== 'production') globalForPrisma.prisma = prisma;\n\n\
                export default prisma;\n\
                ```\n".to_string();
    }

    // 7. FILE-SCOPED PROMPT: Backend API Routes & NextAuth
    let is_api_route = path_lower.contains("/api/") || path_lower.contains("route.ts") || path_lower.contains("route.js");
    if is_api_route {
        let mut category = "saas".to_string();
        if let Some(ref lbg) = lbg_val {
            if let Some(cat) = lbg.get("projectSpecification").and_then(|s| s.get("category")).and_then(|c| c.as_str()) {
                category = cat.to_string();
            }
        }
        let api_archetype = resolve_api_domain_archetype(&category);

        let mut prompt = format!(
            "You are a Senior Backend Developer. Write only clean, production-ready Next.js Route Handler code wrapped in markdown code blocks. No explanations.\n\n\
             {}\n\n\
             {}\n\n\
             BACKEND API DEVELOPMENT RULES:\n\
             - Implement clean Next.js App Router Route Handlers (exporting GET, POST, PUT, DELETE functions).\n\
             - STRICT IMPORT RESOLUTION: Every external dependency ('zod', 'bcryptjs', '@/lib/prisma', 'next/server') MUST be explicitly imported at the top.\n",
            api_archetype,
            API_ROUTE_CHAIN_OF_THOUGHT
        );

        if path_lower.contains("/api/auth/") || path_lower.contains("nextauth") {
            prompt.push_str(
                "\nAUTHENTICATION SECURITY & HYBRID PROVIDER RULES (SCOPED TO AUTH ROUTE):\n\
                 - Export GET and POST handlers: `const handler = NextAuth(authOptions); export { handler as GET, handler as POST };`.\n\
                 - Use `strategy: 'jwt'` sessions for NextAuth.\n\
                 - HYBRID DEV/PROD PROVIDERS: Dynamically use `CredentialsProvider` (email+password verified with `bcryptjs`) during development (`process.env.NODE_ENV !== 'production'`), and support `EmailProvider` (Resend SMTP) in production (`process.env.NODE_ENV === 'production'`) ONLY when `process.env.EMAIL_SERVER_HOST` or `process.env.RESEND_API_KEY` is configured, falling back to `CredentialsProvider` if SMTP keys are missing.\n\
                 - CredentialsProvider MUST be imported from 'next-auth/providers/credentials', NEVER from 'next-auth' directly.\n\
                 - Never hardcode environment secrets (use `process.env.NEXTAUTH_SECRET || 'dev-secret'`).\n"
            );
        }

        if path_lower.contains("stripe") || path_lower.contains("webhook") || path_lower.contains("checkout") {
            prompt.push_str(
                "\nPAYMENTS & STRIPE DOMAIN RULES (SCOPED TO BILLING API):\n\
                 - Guard Stripe initialization if `process.env.STRIPE_SECRET_KEY` is missing in local preview, returning a graceful mock/preview JSON response instead of crashing.\n\
                 - Verify webhook signatures cleanly when `STRIPE_WEBHOOK_SECRET` is present.\n"
            );
        }

        let policy_block = crate::policy_registry::prompt_directives_for_file(
            file_path,
            path_lower.contains("auth") || path_lower.contains("register") || context_ref.to_lowercase().contains("next-auth"),
            path_lower.contains("stripe") || path_lower.contains("payment") || path_lower.contains("checkout") || context_ref.to_lowercase().contains("stripe"),
        );
        if !policy_block.is_empty() {
            prompt.push_str(&format!("\n{}\n", policy_block));
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }

        if let Some(ref lbg) = lbg_val {
            // Avoid duplicating the full DB schema contract when context_ref already carries a scoped schema slice
            if !context_ref.contains("schema.prisma") {
                if let Some(db_contracts) = lbg.get("sharedContracts").and_then(|c| c.get("database")) {
                    let fmt_db = format_database_contract_prompt(db_contracts);
                    if !fmt_db.is_empty() {
                        prompt.push_str(&format!("\n{}\n", fmt_db));
                    }
                }
            }
            if let Some(specs) = lbg.get("softwareSpecs") {
                let fmt_specs = format_software_specs_prompt(specs, "api");
                if !fmt_specs.is_empty() {
                    let capped_specs: String = fmt_specs.chars().take(700).collect();
                    prompt.push_str(&format!("\n{}\n", capped_specs));
                }
            }
        }
        let contracts_prompt = format_axiom_contracts_prompt(proj_dir, file_path);
        if !contracts_prompt.is_empty() {
            let cap_limit = if context_ref.contains("schema.prisma") { 850 } else { 1400 };
            let capped_contracts: String = contracts_prompt.chars().take(cap_limit).collect();
            prompt.push_str(&format!("\n{}\n", capped_contracts));
        }
        if !context_ref.is_empty() {
            let ctx_capped: String = context_ref.chars().take(2400).collect();
            prompt.push_str(&ctx_capped);
        }
        return prompt;
    }

    // 7a. FILE-SCOPED PROMPT: Tauri v2 Rust Commands (src-tauri/src/commands.rs)
    if path_lower.ends_with("/commands.rs") || path_lower == "commands.rs" {
        return format!(
            "You are a Senior Rust & Tauri v2 Systems Engineer. Write ONLY valid, compilable Rust source code for `{}` wrapped in markdown code blocks. No explanations.\n\n\
             TAURI V2 RUST COMMAND RULES:\n\
             - Always annotate every command with `#[tauri::command]` AND mark every command `pub fn` (or `pub async fn` if it uses `.await`).\n\
             - Keep commands clean and synchronous (`#[tauri::command] pub fn name(input: ...) -> Result<MyStruct, String>`) using pure Rust logic — do NOT use `tokio::task::spawn_blocking`, `fn main()`, or stub comments like `// Replace with actual ...`.\n\
             - Use ONLY crates declared in Cargo.toml: `tauri`, `serde` (`#[derive(Debug, Clone, Serialize, Deserialize)]`), `serde_json`, `tokio`.\n\
             - Never emit Tauri v1 APIs (`tauri::api::*`, `Emitter::get`). If emitting events on `tauri::Window` or `tauri::AppHandle`, import `use tauri::Emitter;`.\n",
            file_path
        );
    }

    // 7b. FILE-SCOPED PROMPT: Next.js Edge Middleware (middleware.ts / middleware.js)
    if path_lower.ends_with("middleware.ts") || path_lower.ends_with("middleware.js") {
        let meta_rules = get_middleware_metacognitive_rules(Some(proj_dir), context_ref);
        let policy_block = crate::policy_registry::prompt_directives_for_file(file_path, true, false);
        return format!(
            "You are a Senior Next.js Edge Architecture Engineer. Write only clean, production-ready Next.js Middleware code wrapped in markdown code blocks. No explanations.\n\n{}\n{}\n{}\n\
             - NEVER import from 'express' (no Request, Response, NextFunction from 'express'). Always import `{{ NextResponse }}` and `type {{ NextRequest }}` from `'next/server'`.\n\
             - Always export `function middleware(request: NextRequest)` and `export const config = {{ matcher: [...] }}`.\n",
            NEXTJS_MIDDLEWARE_RULEPACK,
            meta_rules,
            policy_block
        );
    }

    // 7c. FILE-SCOPED PROMPT: Custom React Hooks (src/hooks/**)
    let is_app_route_prompt = crate::sanitizer::is_app_router_route_file(file_path);
    let is_custom_hook = !is_app_route_prompt
        && (path_lower.contains("/hooks/") || path_lower.starts_with("hooks/"))
        && !path_lower.contains("/api/")
        && (path_lower.ends_with(".ts") || path_lower.ends_with(".tsx"));
    if is_custom_hook {
        let mut prompt = format!(
            "You are a Senior React Hooks & State Management Architect. Write only clean, production-ready React hook TypeScript code wrapped in markdown code blocks. No explanations.\n\n\
             {}\n\n\
             HOOK ARCHITECTURE RULES:\n\
             - This is a headless React hook. Do NOT output JSX elements (no <div>, <button>, etc.).\n\
             - Hook name MUST start with 'use' (camelCase: useProjects, useAuth, useMetrics).\n\
             - Provide clear TypeScript interfaces for state and hook return values.\n",
            HOOK_CHAIN_OF_THOUGHT
        );

        let policy_block = crate::policy_registry::prompt_directives_for_file(file_path, false, false);
        if !policy_block.is_empty() {
            prompt.push_str(&format!("\n{}\n", policy_block));
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }

        if let Some(ref lbg) = lbg_val {
            if let Some(api_contracts) = lbg.get("sharedContracts").and_then(|c| c.get("api")) {
                let fmt_api = format_api_endpoints_prompt(api_contracts);
                if !fmt_api.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_api));
                }
            }
            if let Some(specs) = lbg.get("softwareSpecs") {
                let fmt_specs = format_software_specs_prompt(specs, "general");
                if !fmt_specs.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_specs));
                }
            }
        }
        let contracts_prompt = format_axiom_contracts_prompt(proj_dir, file_path);
        if !contracts_prompt.is_empty() {
            prompt.push_str(&format!("\n{}\n", contracts_prompt));
        }
        if !context_ref.is_empty() {
            prompt.push_str(context_ref);
        }
        return prompt;
    }

    // 7d. FILE-SCOPED PROMPT: Domain Models & Types (src/models/**, src/types/**)
    let is_model_or_type_file = !is_app_route_prompt
        && (path_lower.contains("/models/") || path_lower.starts_with("models/") || path_lower.contains("/types/") || path_lower.starts_with("types/"))
        && (path_lower.ends_with(".ts") || path_lower.ends_with(".tsx"))
        && !path_lower.contains("/api/");
    if is_model_or_type_file {
        let mut prompt = format!(
            "You are a Senior TypeScript Domain Architect. Write only clean, pure TypeScript domain types, interfaces, enums, and lightweight helper types wrapped in markdown code blocks. No explanations.\n\n\
             DOMAIN MODEL & TYPE RULES:\n\
             - Define clean, exported TypeScript interfaces, types, and enums matching the project's database entities.\n\
             - STRICTLY FORBIDDEN: NEVER import `'@prisma/client'`, NEVER import `'@/lib/prisma'`, and NEVER instantiate `new PrismaClient()` inside `src/models/` or `src/types/`. Database access belongs strictly inside API route handlers (`src/app/api/**/route.ts`).\n\
             - PATH ALIASES: Always import other local project modules using `'@/...'` (e.g. `import ... from '@/types/...'`), NEVER bare `'src/...'`.\n\
             - Export symbols both cleanly as named exports (`export interface ...`, `export type ...`, `export function ...`).\n\
             FILE: {}\n",
            file_path
        );
        let policy_block = crate::policy_registry::prompt_directives_for_file(
            file_path,
            path_lower.contains("auth") || path_lower.contains("register") || context_ref.to_lowercase().contains("next-auth"),
            path_lower.contains("stripe") || path_lower.contains("payment") || path_lower.contains("checkout") || context_ref.to_lowercase().contains("stripe"),
        );
        if !policy_block.is_empty() {
            prompt.push_str(&format!("\n{}\n", policy_block));
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }

        if let Some(ref lbg) = lbg_val {
            if let Some(db_contracts) = lbg.get("sharedContracts").and_then(|c| c.get("database")) {
                let fmt_db = format_database_contract_prompt(db_contracts);
                if !fmt_db.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_db));
                }
            }
        }
        let contracts_prompt = format_axiom_contracts_prompt(proj_dir, file_path);
        if !contracts_prompt.is_empty() {
            prompt.push_str(&format!("\n{}\n", contracts_prompt));
        }
        if !context_ref.is_empty() {
            prompt.push_str(context_ref);
        }
        return prompt;
    }

    // 8. FILE-SCOPED PROMPT: Web Client UI Components, Pages & Layouts (.tsx, .jsx)
    // Strictly isolated from backend Prisma schemas and NextAuth server internals!
    let is_react_frontend = (path_lower.ends_with(".tsx") || path_lower.ends_with(".jsx")) && !is_custom_hook;
    if is_react_frontend {
        let is_route_file = crate::sanitizer::is_app_router_route_file(file_path);
        let ui_cot = if is_route_file {
            UI_ROUTE_PAGE_CHAIN_OF_THOUGHT
        } else {
            UI_GENERATION_CHAIN_OF_THOUGHT
        };
        let mut prompt = format!(
            "You are a Principal React & Tailwind CSS Product Designer and Frontend Engineer. Write only clean, complete, production-ready React code wrapped in markdown code blocks. No explanations.\n\n\
             {}\n\n",
            ui_cot
        );

        // Inject tailored Design Archetype + Domain UX Flow + Copywriting Voice
        let design_archetype = get_project_design_archetype_from_dir(proj_dir);
        let (ux_flow_rules, copy_voice_rules, is_desktop_ux) = get_project_ux_blueprint_from_dir(proj_dir, &project_type);
        prompt.push_str(&design_archetype);
        prompt.push_str(&copy_voice_rules);

        let has_semantic_tokens = ["src/app/globals.css", "app/globals.css"]
            .iter()
            .any(|p| fs::read_to_string(proj_dir.join(p)).map_or(false, |s| s.contains("--primary:")))
            || (crate::templates::templates_enabled()
                && (proj_type_lower == "nextjs"
                    || proj_type_lower == "electron"
                    || crate::templates_tauri::is_tauri_project_type(&proj_type_lower)));
        if has_semantic_tokens {
            prompt.push_str(
                "SEMANTIC THEME TOKENS (Preferred for Global Re-Theming):\n\
                 - This project defines CSS-variable Tailwind tokens in `tailwind.config.js` / `globals.css`: `bg-background`, `text-foreground`, `bg-surface`, `bg-primary`, `text-primary-foreground`, `bg-secondary`, `bg-accent`, `bg-muted`, `text-muted-foreground`, `border-border`.\n\
                 - Use these semantic classes for main page backgrounds, card surfaces, borders, headings, muted labels, and primary CTA buttons (instead of hardcoding colors everywhere) so theme changes update the whole UI.\n\n"
            );
        }

        let root_body_classes = if has_semantic_tokens {
            "min-h-screen flex flex-col bg-background text-foreground antialiased selection:bg-primary selection:text-primary-foreground"
        } else {
            "min-h-screen flex flex-col bg-slate-50 text-slate-900 antialiased selection:bg-indigo-600 selection:text-white"
        };

        let is_root_app_layout = path_lower == "src/app/layout.tsx"
            || path_lower == "src/app/layout.jsx"
            || path_lower == "app/layout.tsx"
            || path_lower == "app/layout.jsx"
            || path_lower == "src/app/[locale]/layout.tsx"
            || path_lower == "src/app/[locale]/layout.jsx";

        if is_root_app_layout {
            if is_desktop_ux {
                prompt.push_str(&format!(
                    "ROOT DESKTOP SHELL ARCHITECTURE RULES:\n\
                     - DOM HIERARCHY: Outermost elements returned MUST be `<html lang=\"en\"><body className=\"{}\">...</body></html>`.\n\
                     - MANDATORY `{{children}}` SLOT: RootLayout MUST render `{{children}}` inside `<main className=\"flex-1 flex flex-col w-full min-h-0\">{{children}}</main>` inside `<body>` (wrapped by `<SessionProvider>` if NextAuth is configured).\n\
                     - NATIVE DESKTOP CHROME (NO MARKETING FOOTER!): Mount `<Navbar />` (acting as the compact top Desktop Command Bar) above `<main>`, and NEVER render a multi-column marketing `<Footer />` inside a Desktop application.\n\
                     - STRICT SHELL-ONLY DISCIPLINE: Keep domain tables/KPIs inside pages/views, NOT inside `layout.tsx`.\n\
                     - MANDATORY DEFAULT EXPORT: RootLayout MUST have `export default function RootLayout({{ children }}: {{ children: React.ReactNode }})` and mark line 1 with 'use client';.\n\n",
                    root_body_classes
                ));
            } else {
                prompt.push_str(&format!(
                    "ROOT LAYOUT ARCHITECTURE RULES:\n\
                     - DOM HIERARCHY: Outermost elements returned MUST be `<html lang=\"en\"><body className=\"{}\">...</body></html>`.\n\
                     - MANDATORY `{{children}}` SLOT: RootLayout MUST render `{{children}}` inside `<main className=\"flex-1 flex flex-col w-full\">{{children}}</main>` inside `<body>` (wrapped by `<SessionProvider>` if NextAuth is configured).\n\
                     - STRICT SHELL-ONLY DISCIPLINE: NEVER put KPI cards, `<table>` elements, page forms, or domain hooks (`useAlerts`, `useDroneFeed`, etc.) inside `layout.tsx`! Page content belongs inside `src/app/page.tsx` and child route pages, NEVER inside RootLayout.\n\
                     - PERSISTENT NAVIGATION & STICKY FOOTER: Always import and mount `<Navbar />` (from `@/components/Navbar`) above `<main>`, and `<Footer />` (from `@/components/Footer`) below `<main>`.\n\
                     - MANDATORY DEFAULT EXPORT: RootLayout MUST have `export default function RootLayout({{ children }}: {{ children: React.ReactNode }})` and MUST NOT emit arbitrary named value exports.\n\
                     - Mark the layout file with 'use client'; at line 1.\n\n",
                    root_body_classes
                ));
            }
        } else if path_lower == "src/app/page.tsx" || path_lower == "src/app/page.jsx" || path_lower == "app/page.tsx" || path_lower == "app/page.jsx" {
            prompt.push_str(&format!(
                "ROOT ENTRY SCREEN UX BLUEPRINT (`/`):\n\
                 - Never redirect away from `/` to `/dashboard`, never render a blank screen, and never render a bare login box.\n\
                 - {}\n\
                 - RICH INTERACTIVE DEPTH: Include at least 4 distinct interactive sections tailored to this UX flow with live client-side filtering/tabs/drawers and 4-6 realistic domain items pre-populated in state.\n\n",
                ux_flow_rules
            ));
        } else {
            // Compact, deduplicated core boundary rules (icons, 'use client', and routing rules
            // are declared once in the Chain-of-Thought header above — zero repetition, zero rule loss).
            let export_rule = if is_route_file {
                "- DEFAULT EXPORT ONLY: Next.js App Router pages/layouts MUST export ONLY a default React component (`export default function ...`) and NEVER arbitrary named exports.\n"
            } else {
                "- DUAL EXPORT COMPATIBILITY: For reusable components, provide BOTH named export (`export function Comp`) and default export (`export default Comp`) so either import style works.\n"
            };
            prompt.push_str(&format!(
                "CORE FRONTEND BOUNDARY RULES:\n\
                 - CLIENT-SIDE BOUNDARY: NEVER import `@prisma/client` or `/api/**/route` in React components or hooks; fetch via `/api/...` endpoints.\n\
                 - NEXT.JS LINK & IMPORTS: Put `className` and `prefetch={{false}}` directly on `<Link>` (never wrap `<a>` inside `<Link>`). Never import non-existent local files.\n\
                 - NATIVE FORMS & HYGIENE: Build forms with native React `useState` + HTML `<form>`/`<input>` + Zod. Never manually add `data-axiom-component` or `data-axiom-file` props.\n\
                 {}\n",
                export_rule
            ));
        }

        // Inject surgical, semantically-resolved UI rulepacks for this exact file
        let semantic_profile = resolve_file_semantic_profile(
            file_path,
            file_desc,
            semantic_role,
            capabilities,
        );
        let scoped_ui = get_scoped_ui_rules_semantic(file_path, &semantic_profile);
        if !scoped_ui.is_empty() {
            prompt.push_str(&scoped_ui);
            prompt.push_str("\n\n");
        }

        if semantic_profile.needs_nav_integrity || semantic_profile.is_footer {
            prompt.push_str(
                "SCOPED NAVIGATION ROUTE INTEGRITY RULES:\n\
                 - ROUTE CONSISTENCY: Every `<Link>` and navigation item in this component MUST strictly point to a verified route from the VERIFIED APPLICATION ROUTES list below.\n\
                 - ABSOLUTE SUBPATHS: Never strip parent folders from nested routes (e.g. use `/dashboard/projects`, NOT `/projects`). Unmapped or flattened routes cause fatal 404 errors!\n\
                 - ACTIVE STATE HIGHLIGHT: Use `usePathname()` from 'next/navigation' to detect active route and visually highlight current link.\n\n"
            );
        }

        // Scoped Auth UI Rules (ONLY for /login, /register, /signup, or auth hooks — never for general UI!)
        if path_lower.contains("/login") || path_lower.contains("/register") || path_lower.contains("/signup") || path_lower.contains("useauth") {
            prompt.push_str(
                "SCOPED AUTH UI RULES (ACTIVE ONLY FOR AUTH FILES):\n\
                 - Ensure the Login/Register UI works out-of-the-box locally without any SMTP server configuration.\n\
                 - Render a polished card (`max-w-md w-full mx-auto bg-white rounded-2xl border border-slate-200 shadow-lg p-8 text-slate-900`) with the inline SVG Brand Lockup at the top, email + password inputs with explicit light-surface contrast (`bg-white text-slate-900 placeholder:text-slate-400`), reliable checkbox/toggle state (`<input type=\"checkbox\" ... />` or `<Checkbox onCheckedChange={...} />`), (`signIn('credentials', { email, password, redirect: false })`), clear validation feedback, and a link to `/dashboard`.\n\
                 - If defining an auth hook or provider (e.g. `useAuth`), export BOTH named (`export { useAuth }`) and default (`export default useAuth`) exports.\n\n"
            );
        }

        if path_lower.contains("/api/register") {
            prompt.push_str(
                "SCOPED REGISTRATION API RULES (ACTIVE ONLY FOR `/api/register`):\n\
                 - Always parse JSON & validate with `schema.safeParse(body)` INSIDE `try { ... } catch` — returning HTTP `400` with a descriptive `{ message }` on validation errors, NEVER throwing an uncaught `500`.\n\
                 - Make `name` OPTIONAL in the Zod schema (`name: z.string().trim().min(1).max(100).optional()`) and derive fallback `const displayName = name || email.split('@')[0];` so both 2-field (`email`, `password`) and 3-field (`name`, `email`, `password`) registration forms succeed cleanly.\n\n"
            );
        }

        let rich_page_rules = resolve_scoped_rich_page_rules(&path_lower);
        if !rich_page_rules.is_empty() {
            prompt.push_str(&format!("{}\n\n", rich_page_rules));
        }

        let policy_block = crate::policy_registry::prompt_directives_for_file(
            file_path,
            path_lower.contains("login") || path_lower.contains("register") || path_lower.contains("auth"),
            path_lower.contains("pricing") || path_lower.contains("checkout") || path_lower.contains("billing"),
        );
        if !policy_block.is_empty() {
            prompt.push_str(&format!("\n{}\n", policy_block));
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }

        if let Some(ref lbg) = lbg_val {
            if let Some(spec) = lbg.get("projectSpecification") {
                if let Some(style) = spec.get("importExportStyle").and_then(|s| s.as_str()) {
                    prompt.push_str(&format!("- IMPORT/EXPORT RULE: Use {} exports.\n", style));
                }
                if let Some(reqs) = spec.get("categoryRequirements") {
                    if let Some(principles) = reqs.get("designPrinciples").and_then(|p| p.as_array()) {
                        prompt.push_str("- Design Principles:\n");
                        for p in principles {
                            if let Some(ps) = p.as_str() { prompt.push_str(&format!("  * {}\n", ps)); }
                        }
                    }
                }
            }
            if let Some(api_contracts) = lbg.get("sharedContracts").and_then(|c| c.get("api")) {
                let fmt_api = format_api_endpoints_prompt(api_contracts);
                if !fmt_api.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_api));
                }
            }
            if let Some(hooks_contracts) = lbg.get("sharedContracts").and_then(|c| c.get("hooks")) {
                let fmt_hooks = format_hooks_prompt(hooks_contracts);
                if !fmt_hooks.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_hooks));
                }
            }
            if let Some(specs) = lbg.get("softwareSpecs") {
                let fmt_specs = format_software_specs_prompt(specs, "ui");
                if !fmt_specs.is_empty() {
                    prompt.push_str(&format!("\n{}\n", fmt_specs));
                }
            }
        }

        if !routes_ref.trim().is_empty() {
            prompt.push_str(routes_ref);
            prompt.push_str("\n");
        } else {
            let disk_routes = get_project_routes_from_dir(proj_dir);
            let formatted = format_routes_prompt(&disk_routes);
            if !formatted.is_empty() {
                prompt.push_str(&formatted);
                prompt.push_str("\n");
            }
        }

        let is_dashboard_overview_page = path_lower.ends_with("/dashboard/page.tsx")
            || path_lower.ends_with("/dashboard/page.jsx")
            || path_lower == "dashboard/page.tsx"
            || path_lower == "dashboard/page.jsx";
        let is_role_sensitive_ui = is_dashboard_overview_page
            || path_lower.contains("/dashboard/layout.")
            || path_lower == "dashboard/layout.tsx"
            || path_lower == "dashboard/layout.jsx"
            || path_lower.contains("/account/page.")
            || path_lower.contains("navbar")
            || path_lower.contains("sidebar")
            || file_desc.to_lowercase().contains("role")
            || file_desc.to_lowercase().contains("admin")
            || file_desc.to_lowercase().contains("manager")
            || file_desc.to_lowercase().contains("permission");
        let (slug, schema_roles) = crate::sanitizer::get_project_role_meta(proj_dir);
        if schema_roles.len() >= 2 && is_role_sensitive_ui {
            prompt.push_str(METACOGNITIVE_ROLE_UI_AUDIT_RULEPACK);
            prompt.push_str(&format!("\nDETECTED SCHEMA ROLES: [{}]\n\n", schema_roles.join(", ")));
        }
        if is_dashboard_overview_page {
            if schema_roles.len() >= 2 {
                let default_role = &schema_roles[0];
                let roles_csv = schema_roles.join(", ");
                prompt.push_str(&format!(
                    "SCOPED MULTI-ROLE DASHBOARD ARCHITECTURE (DETECTED PRISMA ROLES: [{}]):\n\
                     - This application defines multiple user roles (`{}`). Do NOT render one identical static view for every user!\n\
                     - Resolve the active role from `useSession()` (`(session?.user as any)?.role`) with a live Role Switcher synchronized via `localStorage` (`axon_active_role_{}`) and `'axon-role-change'` window CustomEvent, defaulting to `'{}'`.\n\
                     - Render an interactive Role Switcher bar (`{}`, etc.) at the top of the dashboard AND conditionally switch/tailor KPI cards, quick actions, and operational sections for EACH role (`{}`).\n\
                     - Every Recharts chart (`BarChart`, `AreaChart`, `LineChart`, `PieChart`) MUST be wrapped in `<div className=\"h-72 w-full\"><ResponsiveContainer width=\"100%\" height=\"100%\">...</ResponsiveContainer></div>`.\n\n",
                    roles_csv, roles_csv, slug, default_role, default_role, roles_csv
                ));
            }
        }

        let contracts_prompt = format_axiom_contracts_prompt(proj_dir, file_path);
        if !contracts_prompt.is_empty() {
            prompt.push_str(&format!("\n{}\n", contracts_prompt));
        }

        if !context_ref.is_empty() {
            prompt.push_str(context_ref);
        }
        return prompt;
    }

    // 9. GENERAL UTILITY / FALLBACK SCOPE (e.g. src/utils/..., src/lib/...)
    let mut prompt = "You are an expert software engineer. Write only clean, production-ready code wrapped in markdown code blocks. No explanations.\n\n".to_string();
    if proj_type_lower == "rust" || proj_type_lower == "tauri" {
        prompt.push_str(&format!("ROLE: Senior Rust Systems Engineer\nFILE: {}\n", file_path));
    } else if proj_type_lower == "flutter" {
        prompt.push_str(&format!("ROLE: Senior Flutter & Dart Mobile Developer\nFILE: {}\n", file_path));
    } else {
        prompt.push_str(&format!("ROLE: Expert TypeScript / JavaScript Developer\nFILE: {}\n- Always import local modules using the '@/...' alias (never bare 'src/...').\n- Never clone new PrismaClient() outside src/lib/prisma.ts.\n", file_path));
        let path_low_fallback = file_path.to_lowercase().replace('\\', "/");
        if path_low_fallback.contains("nextauth") || path_low_fallback.ends_with("/auth.ts") || path_low_fallback.ends_with("/auth.js") || path_low_fallback == "auth.ts" {
            prompt.push_str("- NEXTAUTH V4 ONLY: Import `type { NextAuthOptions }` from `'next-auth'` and `CredentialsProvider` from `'next-auth/providers/credentials'` (NEVER deprecated v3 `'next-auth/providers'`). Use `PrismaAdapter` from `'@auth/prisma-adapter'` with `prisma` from `'@/lib/prisma'`.\n- AUTH UTILITY BOUNDARY: Export `authOptions: NextAuthOptions` and auth helpers ONLY from utility files (`src/utils/auth.ts`, `src/lib/auth.ts`); NEVER export NextAuth App Router `{ handler as GET, handler as POST }` outside `src/app/api/auth/[...nextauth]/route.ts`.\n- OPTIONAL USER FIELDS: Access optional credential hashes via safe cast `(user as any)?.hashedPassword || (user as any)?.password || ''` so `tsc` passes even when `User` schema uses either field name.\n");
        }
        let policy_block = crate::policy_registry::prompt_directives_for_file(
            file_path,
            path_low_fallback.contains("auth"),
            path_low_fallback.contains("stripe") || path_low_fallback.contains("payment"),
        );
        if !policy_block.is_empty() {
            prompt.push_str(&format!("\n{}\n", policy_block));
        }
        if let Some(mt_cfg) = crate::multi_tenant::load_multi_tenant_config(proj_dir) {
            prompt.push_str(&crate::multi_tenant::build_multi_tenant_prompt_directive(&mt_cfg));
        }
    }
    if let Some(ref lbg) = lbg_val {
        if let Some(specs) = lbg.get("softwareSpecs") {
            let fmt_specs = format_software_specs_prompt(specs, "general");
            if !fmt_specs.is_empty() {
                prompt.push_str(&format!("\n{}\n", fmt_specs));
            }
        }
    }
    if !context_ref.is_empty() {
        prompt.push_str(context_ref);
    }
    prompt
}

fn extract_live_code_preview(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let without_fence = if trimmed.starts_with("```") {
        if let Some(newline_pos) = trimmed.find('\n') {
            &trimmed[newline_pos + 1..]
        } else {
            ""
        }
    } else {
        trimmed
    };
    let without_closing = without_fence.trim_end().strip_suffix("```").unwrap_or(without_fence);
    let lines: Vec<&str> = without_closing.lines().collect();
    let tail_lines = if lines.len() > 22 {
        &lines[lines.len() - 22..]
    } else {
        &lines[..]
    };
    let joined = tail_lines.join("\n");
    if joined.chars().count() > 1400 {
        let count = joined.chars().count();
        joined.chars().skip(count - 1400).collect()
    } else {
        joined
    }
}

/// Replaces upstream manifest sentinel/failure titles (e.g. "Business Analysis Failed",
/// "Unknown Project", empty strings) with a clean domain name derived from `description`
/// or a deterministic ID fallback.
pub fn is_raw_project_id_name(raw: &str, project_id: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let pid = project_id.trim();
    if !pid.is_empty() && trimmed.eq_ignore_ascii_case(pid) {
        return true;
    }
    // Opaque CUID / UUID-like machine IDs (e.g., cmxj90n1u0004wyfve3f5gy2p, 20-36 chars, no spaces, mixed letters+digits)
    if (20..=36).contains(&trimmed.len())
        && !trimmed.contains(' ')
        && trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && trimmed.chars().any(|c| c.is_ascii_alphabetic())
        && trimmed.chars().any(|c| c.is_ascii_digit())
    {
        return true;
    }
    false
}

/// Ensures project names are never left blank, polluted with failed upstream error strings,
/// raw CUID/UUID project identifiers, or a deterministic ID fallback.
pub fn resolve_manifest_project_name(raw_name: Option<&str>, description: &str, project_id: &str) -> String {
    let raw = raw_name.unwrap_or("").trim();
    let raw_low = raw.to_lowercase();
    let is_sentinel = raw.is_empty()
        || is_raw_project_id_name(raw, project_id)
        || matches!(
            raw_low.as_str(),
            "business analysis failed"
                | "analysis failed"
                | "project analysis failed"
                | "generation failed"
                | "error"
                | "failed"
                | "unknown project"
                | "unknown"
                | "untitled"
                | "untitled project"
                | "n/a"
                | "null"
                | "undefined"
        )
        || raw_low.contains("analysis failed")
        || raw_low.starts_with("error:")
        || raw_low.starts_with("failed:");

    if !is_sentinel {
        return raw.to_string();
    }

    let desc_trimmed = description.trim();
    if !desc_trimmed.is_empty() {
        for sep in [" is a ", " is an ", " is the ", ": ", " - ", " — ", " – "] {
            if let Some(pos) = desc_trimmed.find(sep) {
                let candidate = desc_trimmed[..pos]
                    .trim()
                    .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'));
                let wc = candidate.split_whitespace().count();
                if !candidate.is_empty() && wc >= 1 && wc <= 6 && candidate.len() <= 60 {
                    return candidate.to_string();
                }
            }
        }
        let first_clause = desc_trimmed
            .split(['.', '!', '?', '\n'])
            .next()
            .unwrap_or(desc_trimmed)
            .trim();
        let words: Vec<&str> = first_clause.split_whitespace().take(4).collect();
        if !words.is_empty() {
            let candidate = words
                .join(" ")
                .trim_matches(|c: char| matches!(c, ',' | ':' | ';' | '-' | '"' | '\''))
                .to_string();
            if !candidate.is_empty() {
                return candidate;
            }
        }
    }

    let short_id: String = project_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect();
    if short_id.is_empty() {
        "Axiom Project".to_string()
    } else {
        format!("Axiom Project {}", short_id)
    }
}

/// Guarantees Next.js App Router `/login` (`src/app/login/page.tsx`) and `/register` (`src/app/register/page.tsx`)
/// routes exist whenever the manifest contains auth signals (middleware, next-auth, `/api/register`, or `/dashboard` routes),
/// preventing `/login -> 404` when `middleware.ts` redirects unauthenticated users.
pub fn ensure_nextjs_required_auth_pages(files_to_generate: &mut Vec<Value>, project_name: &str) -> bool {
    let uses_root_app_dir = files_to_generate.iter().any(|f| {
        f.get("path")
            .and_then(|p| p.as_str())
            .map_or(false, |p| {
                let low = p.replace('\\', "/").to_lowercase();
                low.starts_with("app/")
            })
    }) && !files_to_generate.iter().any(|f| {
        f.get("path")
            .and_then(|p| p.as_str())
            .map_or(false, |p| p.replace('\\', "/").to_lowercase().starts_with("src/"))
    });

    let prefix = if uses_root_app_dir { "app" } else { "src/app" };

    let has_auth_signals = files_to_generate.iter().any(|f| {
        let low = f
            .get("path")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .replace('\\', "/")
            .to_lowercase();
        let desc = f
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or("")
            .to_lowercase();
        low.ends_with("middleware.ts")
            || low.ends_with("middleware.js")
            || low.contains("nextauth")
            || low.contains("/api/auth/")
            || low.contains("/api/register")
            || low.contains("/dashboard/")
            || low.ends_with("/dashboard/page.tsx")
            || low.contains("/profile/page.")
            || low.contains("/admin/page.")
            || desc.contains("nextauth")
            || desc.contains("sign in")
    });

    if !has_auth_signals {
        return false;
    }

    let has_login = files_to_generate.iter().any(|f| {
        let low = f
            .get("path")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .replace('\\', "/")
            .to_lowercase();
        low == "src/app/login/page.tsx"
            || low == "src/app/login/page.jsx"
            || low == "app/login/page.tsx"
            || low == "app/login/page.jsx"
    });

    let has_register = files_to_generate.iter().any(|f| {
        let low = f
            .get("path")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .replace('\\', "/")
            .to_lowercase();
        low == "src/app/register/page.tsx"
            || low == "src/app/register/page.jsx"
            || low == "app/register/page.tsx"
            || low == "app/register/page.jsx"
    });

    let mut injected = false;
    let safe_name = if project_name.trim().is_empty() {
        "Axiom App"
    } else {
        project_name.trim()
    };

    if !has_login {
        let login_default = format!(
r#""use client";

import React, {{ useState }} from 'react';
import Link from 'next/link';
import {{ signIn }} from 'next-auth/react';
import {{ useRouter }} from 'next/navigation';

export default function LoginPage() {{
  const router = useRouter();
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {{
    e.preventDefault();
    setLoading(true);
    setError('');
    try {{
      const res = await signIn('credentials', {{
        email,
        password,
        redirect: false,
      }});
      if (res?.error) {{
        setError('Invalid email or password.');
      }} else {{
        router.push('/dashboard');
        router.refresh();
      }}
    }} catch {{
      setError('Unable to sign in right now.');
    }} finally {{
      setLoading(false);
    }}
  }};

  return (
    <div className="min-h-[80vh] flex items-center justify-center px-4 py-12 bg-slate-50">
      <div className="max-w-md w-full bg-white rounded-2xl border border-slate-200 shadow-lg p-8">
        <div className="text-center mb-6">
          <h1 className="text-2xl font-bold text-slate-900">Sign in to {}</h1>
          <p className="text-sm text-slate-500 mt-1">Enter your credentials to access your dashboard</p>
        </div>
        {{error && (
          <div className="mb-4 rounded-lg bg-rose-50 border border-rose-200 px-3 py-2 text-sm text-rose-700">
            {{error}}
          </div>
        )}}
        <form onSubmit={{handleSubmit}} className="space-y-4">
          <div>
            <label className="block text-sm font-medium text-slate-700 mb-1">Email</label>
            <input
              type="email"
              required
              value={{email}}
              onChange={{(e) => setEmail(e.target.value)}}
              placeholder="you@example.com"
              className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-indigo-500"
            />
          </div>
          <div>
            <label className="block text-sm font-medium text-slate-700 mb-1">Password</label>
            <input
              type="password"
              required
              value={{password}}
              onChange={{(e) => setPassword(e.target.value)}}
              placeholder="••••••••"
              className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-indigo-500"
            />
          </div>
          <button
            type="submit"
            disabled={{loading}}
            className="w-full rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 text-white font-semibold py-2.5 text-sm transition-colors"
          >
            {{loading ? 'Signing in...' : 'Sign In'}}
          </button>
        </form>
        <p className="mt-6 text-center text-sm text-slate-600">
          Don&apos;t have an account?{{' '}}
          <Link href="/register" className="text-indigo-600 hover:underline font-medium">
            Create an account
          </Link>
        </p>
      </div>
    </div>
  );
}}
"#,
            safe_name
        );

        files_to_generate.push(serde_json::json!({
            "path": format!("{}/login/page.tsx", prefix),
            "role": "ui",
            "language": "typescript",
            "description": format!("Login page for '{}' using NextAuth CredentialsProvider (`signIn('credentials', {{ redirect: false }})`) with link to /register and /dashboard.", safe_name),
            "defaultContent": login_default
        }));
        injected = true;
    }

    if !has_register {
        let register_default = format!(
r#""use client";

import React, {{ useState }} from 'react';
import Link from 'next/link';
import {{ signIn }} from 'next-auth/react';
import {{ useRouter }} from 'next/navigation';

export default function RegisterPage() {{
  const router = useRouter();
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {{
    e.preventDefault();
    setLoading(true);
    setError('');
    try {{
      const res = await fetch('/api/register', {{
        method: 'POST',
        headers: {{ 'Content-Type': 'application/json' }},
        body: JSON.stringify({{ name, email, password }}),
      }});
      const data = await res.json().catch(() => ({{}}));
      if (!res.ok) {{
        setError(data?.error || data?.message || 'Registration failed.');
        setLoading(false);
        return;
      }}
      await signIn('credentials', {{ email, password, redirect: false }});
      router.push('/dashboard');
      router.refresh();
    }} catch {{
      setError('Unable to create account right now.');
    }} finally {{
      setLoading(false);
    }}
  }};

  return (
    <div className="min-h-[80vh] flex items-center justify-center px-4 py-12 bg-slate-50">
      <div className="max-w-md w-full bg-white rounded-2xl border border-slate-200 shadow-lg p-8">
        <div className="text-center mb-6">
          <h1 className="text-2xl font-bold text-slate-900">Create your {} account</h1>
          <p className="text-sm text-slate-500 mt-1">Get started in seconds</p>
        </div>
        {{error && (
          <div className="mb-4 rounded-lg bg-rose-50 border border-rose-200 px-3 py-2 text-sm text-rose-700">
            {{error}}
          </div>
        )}}
        <form onSubmit={{handleSubmit}} className="space-y-4">
          <div>
            <label className="block text-sm font-medium text-slate-700 mb-1">Full Name</label>
            <input
              type="text"
              required
              value={{name}}
              onChange={{(e) => setName(e.target.value)}}
              placeholder="Alex Mercer"
              className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-indigo-500"
            />
          </div>
          <div>
            <label className="block text-sm font-medium text-slate-700 mb-1">Email</label>
            <input
              type="email"
              required
              value={{email}}
              onChange={{(e) => setEmail(e.target.value)}}
              placeholder="you@example.com"
              className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-indigo-500"
            />
          </div>
          <div>
            <label className="block text-sm font-medium text-slate-700 mb-1">Password</label>
            <input
              type="password"
              required
              minLength={{6}}
              value={{password}}
              onChange={{(e) => setPassword(e.target.value)}}
              placeholder="At least 6 characters"
              className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-indigo-500"
            />
          </div>
          <button
            type="submit"
            disabled={{loading}}
            className="w-full rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 text-white font-semibold py-2.5 text-sm transition-colors"
          >
            {{loading ? 'Creating account...' : 'Create Account'}}
          </button>
        </form>
        <p className="mt-6 text-center text-sm text-slate-600">
          Already have an account?{{' '}}
          <Link href="/login" className="text-indigo-600 hover:underline font-medium">
            Sign in
          </Link>
        </p>
      </div>
    </div>
  );
}}
"#,
            safe_name
        );

        files_to_generate.push(serde_json::json!({
            "path": format!("{}/register/page.tsx", prefix),
            "role": "ui",
            "language": "typescript",
            "description": format!("Registration page for '{}' calling POST /api/register and NextAuth signIn with link to /login.", safe_name),
            "defaultContent": register_default
        }));
        injected = true;
    }

    injected
}

fn is_e2e_pause_active() -> bool {
    std::env::var("AXON_E2E_PAUSE_FILE")
        .ok()
        .map(|p| std::path::Path::new(&p).exists())
        .unwrap_or(false)
}

fn nextauth_route_template_entry() -> serde_json::Value {
    serde_json::json!({
        "path": "src/app/api/auth/[...nextauth]/route.ts",
        "description": "NextAuth App Router route handler.",
        "language": "typescript",
        "defaultContent": r#"import NextAuth from "next-auth";
import CredentialsProvider from "next-auth/providers/credentials";
import { PrismaAdapter } from "@auth/prisma-adapter";
import bcrypt from "bcryptjs";
import prisma from "@/lib/prisma";

export const authOptions = {
  adapter: PrismaAdapter(prisma) as any,
  providers: [
    CredentialsProvider({
      name: "credentials",
      credentials: {
        email: { label: "Email", type: "email" },
        password: { label: "Password", type: "password" },
      },
      async authorize(credentials) {
        if (!credentials?.email || !credentials?.password) return null;
        try {
          const user = await prisma.user.findUnique({ where: { email: credentials.email } });
          if (!user) return null;
          const passwordToCompare = user.hashedPassword || (user as any).password || "";
          const passwordMatch = await bcrypt.compare(credentials.password, passwordToCompare);
          if (!passwordMatch) return null;
          return { id: String(user.id), email: user.email, name: user.name, role: user.role };
        } catch (error) {
          console.error("Auth error in CredentialsProvider:", error);
          return null;
        }
      },
    }),
  ],
  session: { strategy: "jwt" as const },
  callbacks: {
    async jwt({ token, user }: any) {
      if (user) {
        token.id = user.id;
        token.role = user.role;
      }
      return token;
    },
    async session({ session, token }: any) {
      if (session.user && token) {
        session.user.id = token.id;
        session.user.role = token.role;
      }
      return session;
    },
  },
  pages: {
    signIn: "/login",
  },
  secret: process.env.NEXTAUTH_SECRET || "axiom-dev-secret-change-in-production",
};

const handler = NextAuth(authOptions);
export { handler as GET, handler as POST };"#
    })
}

fn register_route_template_entry() -> serde_json::Value {
    serde_json::json!({
        "path": "src/app/api/register/route.ts",
        "description": "User registration App Router API endpoint.",
        "language": "typescript",
        "defaultContent": r#"import { NextResponse } from "next/server";
import bcrypt from "bcryptjs";
import prisma from "@/lib/prisma";
import { z } from "zod";

const registerSchema = z.object({
  name: z.string().trim().min(1).max(100).optional(),
  email: z.string().email(),
  password: z.string().min(8)
});

export async function POST(request: Request) {
  try {
    const body = await request.json();
    const parsed = registerSchema.safeParse(body);
    if (!parsed.success) {
      return NextResponse.json(
        { message: parsed.error.issues[0]?.message || "Invalid registration payload" },
        { status: 400 }
      );
    }
    const { name, email, password } = parsed.data;
    const displayName = name || email.split("@")[0];

    const existingUser = await prisma.user.findUnique({ where: { email } });
    if (existingUser) {
      return NextResponse.json({ message: "Email already in use" }, { status: 400 });
    }

    const hashedPassword = await bcrypt.hash(password, 10);

    const newUser = await prisma.user.create({
      data: {
        name: displayName,
        email,
        hashedPassword,
        role: "USER"
      }
    });

    return NextResponse.json(
      { message: "User registered successfully", user: { id: newUser.id, name: newUser.name, email: newUser.email } },
      { status: 201 }
    );
  } catch (error: any) {
    console.error("Registration error:", error);
    return NextResponse.json({ message: error.message || "Internal server error" }, { status: 500 });
  }
}"#
    })
}

pub fn build_default_metamanifest(project_type: &str) -> serde_json::Value {
    if project_type == "nextjs" {
        serde_json::json!({
            "rootFiles": ["package.json", "tsconfig.json", "next.config.js", "tailwind.config.js", "postcss.config.js", "next-env.d.ts", ".npmrc"],
            "rootFilesMoveFromSrc": true,
            "requiredFilesTemplates": [
                {
                    "path": "package.json",
                    "description": "Standard package.json for Next.js project with Tailwind CSS.",
                    "language": "json",
                    "mergeDependencies": {
                        "dependencies": {
                            "next": "14.2.35",
                            "react": "^18.2.0",
                            "react-dom": "^18.2.0",
                            "next-auth": "^4.24.7",
                            "@auth/prisma-adapter": "^1.0.12",
                            "@prisma/client": "5.22.0",
                            "lucide-react": "^0.460.0",
                            "clsx": "^2.1.1",
                            "tailwind-merge": "^2.3.0",
                            "class-variance-authority": "^0.7.0",
                            "tailwindcss-animate": "^1.0.7",
                            "zod": "^3.23.8",
                            "react-hook-form": "^7.51.5",
                            "bcryptjs": "^2.4.3",
                            "jsonwebtoken": "^9.0.2"
                        },
                        "devDependencies": {
                            "prisma": "5.22.0",
                            "tailwindcss": "^3.4.0",
                            "postcss": "^8.4.32",
                            "autoprefixer": "^10.4.16",
                            "typescript": "^5.3.3",
                            "@types/react": "^18.2.45",
                            "@types/react-dom": "^18.2.18",
                            "@types/node": "^20.10.5",
                            "@types/bcryptjs": "^2.4.6",
                            "@types/jsonwebtoken": "^9.0.6"
                        },
                        "scripts": {
                            "dev": "next dev",
                            "build": "next build",
                            "start": "next start"
                        }
                    }
                },
                {
                    "path": "tailwind.config.js",
                    "description": "Configuration file for Tailwind CSS.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('tailwindcss').Config} */\nmodule.exports = {\n  content: [\n    \"./src/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./app/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./components/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./pages/**/*.{js,ts,jsx,tsx,mdx}\"\n  ],\n  theme: {\n    extend: {},\n  },\n  plugins: [],\n}"
                },
                {
                    "path": "postcss.config.js",
                    "description": "Configuration file for PostCSS.",
                    "language": "javascript",
                    "defaultContent": "module.exports = {\n  plugins: {\n    tailwindcss: {},\n    autoprefixer: {},\n  },\n}"
                },
                {
                    "path": "tsconfig.json",
                    "description": "TypeScript compiler settings.",
                    "language": "json",
                    "defaultContent": "{\n  \"compilerOptions\": {\n    \"lib\": [\"dom\", \"dom.iterable\", \"esnext\"],\n    \"allowJs\": true,\n    \"skipLibCheck\": true,\n    \"strict\": false,\n    \"noEmit\": true,\n    \"esModuleInterop\": true,\n    \"module\": \"esnext\",\n    \"moduleResolution\": \"bundler\",\n    \"resolveJsonModule\": true,\n    \"isolatedModules\": true,\n    \"jsx\": \"preserve\",\n    \"incremental\": true,\n    \"plugins\": [\n      {\n        \"name\": \"next\"\n      }\n    ],\n    \"paths\": {\n      \"@/*\": [\"./src/*\"]\n    }\n  },\n  \"include\": [\"next-env.d.ts\", \"**/*.ts\", \"**/*.tsx\", \".next/types/**/*.ts\"],\n  \"exclude\": [\"node_modules\"]\n}"
                },
                {
                    "path": "next.config.js",
                    "description": "Next.js configuration.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('next').NextConfig} */\nconst nextConfig = {\n  reactStrictMode: true,\n  swcMinify: true,\n};\nmodule.exports = nextConfig;"
                },
                {
                    "path": ".npmrc",
                    "description": "npm configuration ensuring consistent peer dependency resolution on Vercel and CI.",
                    "language": "ini",
                    "defaultContent": "# Axon Forge npm peer-dependency compatibility\nlegacy-peer-deps=true\n"
                },
                {
                    "path": "src/app/globals.css",
                    "description": "Global CSS file containing Tailwind directives.",
                    "language": "css",
                    "defaultContent": "@tailwind base;\n@tailwind components;\n@tailwind utilities;\n\n"
                },
                {
                    "path": "src/middleware.ts",
                    "description": "Resource-optimized middleware that bypasses static asset queries at the matcher layer.",
                    "language": "typescript",
                    "defaultContent": r#"import { withAuth } from "next-auth/middleware";
import { NextRequest, NextResponse } from "next/server";

const authMiddleware = withAuth(
  function middleware(_req: NextRequest) {
    return NextResponse.next();
  },
  {
    callbacks: {
      authorized: ({ token }) => !!token,
    },
    pages: {
      signIn: "/login",
    },
  }
);

export default function middleware(req: NextRequest) {
  const { pathname } = req.nextUrl;

  // Protected user & admin routes (static assets & /api are already excluded in config.matcher)
  const isProtectedPage =
    pathname.startsWith("/dashboard") ||
    pathname.startsWith("/admin") ||
    pathname.startsWith("/profile");

  if (isProtectedPage) {
    return (authMiddleware as any)(req);
  }

  return NextResponse.next();
}

export const config = {
  matcher: [
    "/((?!api|_next/static|_next/image|_vercel|favicon\\.ico|robots\\.txt|sitemap\\.xml|.*\\..*).*)",
  ],
};"#
                },
                {
                    "path": "prisma/schema.prisma",
                    "description": "Pre-configured Prisma schema for SQLite database.",
                    "language": "prisma",
                    "defaultContent": r#"generator client {
  provider = "prisma-client-js"
}

datasource db {
  provider = "sqlite"
  url      = "file:./dev.db"
}

model User {
  id             String    @id @default(cuid())
  name           String?
  email          String    @unique
  emailVerified  DateTime?
  image          String?
  hashedPassword String?
  role           String    @default("USER")
  createdAt      DateTime  @default(now())
  updatedAt      DateTime  @updatedAt
  accounts       Account[]
  sessions       Session[]
}

model Account {
  id                String  @id @default(cuid())
  userId            String
  type              String
  provider          String
  providerAccountId String
  refresh_token     String?
  access_token      String?
  expires_at        Int?
  token_type        String?
  scope             String?
  id_token          String?
  session_state     String?
  user              User    @relation(fields: [userId], references: [id], onDelete: Cascade)

  @@unique([provider, providerAccountId])
}

model Session {
  id           String   @id @default(cuid())
  sessionToken String   @unique
  userId       String
  expires      DateTime
  user         User     @relation(fields: [userId], references: [id], onDelete: Cascade)
}

model VerificationToken {
  identifier String
  token      String   @unique
  expires    DateTime

  @@unique([identifier, token])
}"#
                },
                {
                    "path": "src/lib/prisma.ts",
                    "description": "PrismaClient singleton generator.",
                    "language": "typescript",
                    "defaultContent": r#"import { PrismaClient } from "@prisma/client";

const globalForPrisma = globalThis as unknown as { prisma: PrismaClient | undefined };

export const prisma =
  globalForPrisma.prisma ??
  new PrismaClient({
    log: ["query"],
  });

if (process.env.NODE_ENV !== "production") globalForPrisma.prisma = prisma;

export default prisma;"#
                },
                nextauth_route_template_entry(),
                register_route_template_entry(),
                {
                    "path": "src/components/Navbar.tsx",
                    "description": "Modern responsive Navbar with inline SVG brand lockup and mobile hamburger drawer.",
                    "language": "typescript",
                    "defaultContent": r#""use client";

import React, { useState } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useSession, signOut } from "next-auth/react";

const Navbar: React.FC = () => {
  const pathname = usePathname();
  const { data: session } = useSession();
  const [isMobileMenuOpen, setIsMobileMenuOpen] = useState(false);

  return (
    <header className="sticky top-0 z-50 w-full backdrop-blur-md bg-white/90 border-b border-slate-200/80 shadow-sm">
      <div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 h-16 flex items-center justify-between gap-4">
        <Link href="/" prefetch={false} className="flex items-center gap-2.5 group shrink-0">
          <div className="w-9 h-9 rounded-xl bg-gradient-to-br from-indigo-600 to-blue-600 flex items-center justify-center text-white shadow-md shadow-indigo-500/20">
            <svg className="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2">
              <path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" />
            </svg>
          </div>
          <span className="text-lg font-extrabold tracking-tight text-slate-900">AxiomApp</span>
        </Link>

        <div className="hidden md:flex items-center gap-1">
          <Link
            href="/dashboard"
            prefetch={false}
            className={`px-3.5 py-2 rounded-lg text-sm transition-colors ${
              pathname === "/dashboard"
                ? "bg-indigo-50 text-indigo-600 font-semibold"
                : "text-slate-600 hover:text-slate-900 hover:bg-slate-100 font-medium"
            }`}
          >
            Dashboard
          </Link>
        </div>

        <div className="hidden md:flex items-center gap-3 shrink-0">
          {session ? (
            <>
              <span className="text-sm font-medium text-slate-600">{session.user?.name || session.user?.email}</span>
              <button
                onClick={() => signOut({ callbackUrl: "/" })}
                className="inline-flex items-center justify-center bg-slate-100 hover:bg-slate-200 text-slate-800 px-4 py-2 rounded-xl text-sm font-semibold transition-colors"
              >
                Logout
              </button>
            </>
          ) : (
            <>
              <Link href="/login" prefetch={false} className="text-sm font-semibold text-slate-700 hover:text-indigo-600 px-3.5 py-2 rounded-lg transition-colors">
                Sign In
              </Link>
              <Link href="/register" prefetch={false} className="inline-flex items-center justify-center bg-indigo-600 hover:bg-indigo-700 text-white text-sm font-semibold px-4 py-2 rounded-xl shadow-sm transition-colors">
                Register
              </Link>
            </>
          )}
        </div>

        <div className="flex md:hidden">
          <button
            type="button"
            onClick={() => setIsMobileMenuOpen(!isMobileMenuOpen)}
            className="inline-flex items-center justify-center p-2 rounded-lg text-slate-600 hover:text-slate-900 hover:bg-slate-100 focus:outline-none"
            aria-label="Toggle Menu"
          >
            <svg className="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              {isMobileMenuOpen ? (
                <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M6 18L18 6M6 6l12 12" />
              ) : (
                <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M4 6h16M4 12h16M4 18h16" />
              )}
            </svg>
          </button>
        </div>
      </div>

      {isMobileMenuOpen && (
        <div className="md:hidden border-t border-slate-200 bg-white px-4 pt-3 pb-4 space-y-1.5 shadow-lg">
          <Link
            href="/dashboard"
            prefetch={false}
            onClick={() => setIsMobileMenuOpen(false)}
            className="block px-3 py-2 rounded-lg text-base font-medium text-slate-700 hover:bg-slate-100"
          >
            Dashboard
          </Link>
          <Link
            href="/login"
            prefetch={false}
            onClick={() => setIsMobileMenuOpen(false)}
            className="block px-3 py-2 rounded-lg text-base font-medium text-slate-700 hover:bg-slate-100"
          >
            Sign In
          </Link>
          <Link
            href="/register"
            prefetch={false}
            onClick={() => setIsMobileMenuOpen(false)}
            className="block px-3 py-2 rounded-lg text-base font-semibold text-indigo-600 hover:bg-indigo-50"
          >
            Register
          </Link>
        </div>
      )}
    </header>
  );
};

export { Navbar };
export default Navbar;"#
                },
                {
                    "path": "src/components/Footer.tsx",
                    "description": "Compact horizontal footer utilizing prefetch-disabled links.",
                    "language": "typescript",
                    "defaultContent": r#"import React from "react";
import Link from "next/link";

const Footer: React.FC = () => {
  return (
    <footer className="bg-slate-900 text-slate-400 border-t border-slate-800 py-8 mt-auto w-full">
      <div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 flex flex-col md:flex-row items-center justify-between gap-6">
        <div className="flex items-center gap-2.5">
          <div className="w-7 h-7 rounded-lg bg-gradient-to-br from-indigo-600 to-blue-600 flex items-center justify-center text-white">
            <svg className="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2">
              <path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" />
            </svg>
          </div>
          <p className="text-sm text-slate-400">&copy; {new Date().getFullYear()} AxiomApp. All rights reserved.</p>
        </div>
        <nav className="flex flex-wrap items-center justify-center gap-x-6 gap-y-2 text-sm">
          <Link href="/" prefetch={false} className="text-slate-400 hover:text-white transition-colors">
            Home
          </Link>
          <Link href="/dashboard" prefetch={false} className="text-slate-400 hover:text-white transition-colors">
            Dashboard
          </Link>
        </nav>
      </div>
    </footer>
  );
};

export { Footer };
export default Footer;"#
                },
                {
                    "path": "src/app/layout.tsx",
                    "description": "Root layout wrapped in SessionProvider.",
                    "language": "typescript",
                    "defaultContent": r#""use client";

import React from "react";
import { SessionProvider } from "next-auth/react";
import Navbar from "@/components/Navbar";
import Footer from "@/components/Footer";
import "./globals.css";

export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en">
      <head>
        <meta name="viewport" content="width=device-width, initial-scale=1.0" />
      </head>
      <body className="flex flex-col min-h-screen bg-slate-50 text-slate-900 antialiased">
        <SessionProvider>
          <Navbar />
          <main className="flex-1 flex flex-col w-full">{children}</main>
          <Footer />
        </SessionProvider>
      </body>
    </html>
  );
}"#
                }
            ],
            "injectTailwindDirectives": {
                "targetCssFiles": ["globals.css", "styles.css"]
            }
        })
    } else if project_type == "mern" {
        serde_json::json!({
            "rootFiles": ["package.json"],
            "rootFilesMoveFromSrc": true,
            "requiredFilesTemplates": [
                {
                    "path": "package.json",
                    "description": "Root package.json for MERN stack workspace.",
                    "language": "json",
                    "mergeDependencies": {
                        "dependencies": {
                            "express": "^4.19.2",
                            "cors": "^2.8.5",
                            "dotenv": "^16.4.5",
                            "jsonwebtoken": "^9.0.2",
                            "bcryptjs": "^2.4.3"
                        },
                        "devDependencies": {
                            "nodemon": "^3.1.0",
                            "concurrently": "^8.2.2"
                        },
                        "scripts": {
                            "dev": "concurrently \"npm run server\" \"npm run client\"",
                            "server": "nodemon src/server.js",
                            "client": "npm run dev --prefix client",
                            "start": "node src/server.js"
                        }
                    }
                },
                {
                    "path": "src/server.js",
                    "description": "Entry point for Express backend.",
                    "language": "javascript"
                },
                {
                    "path": "client/package.json",
                    "description": "Package settings for MERN frontend.",
                    "language": "json",
                    "mergeDependencies": {
                        "dependencies": {
                            "react": "^18.3.1",
                            "react-dom": "^18.3.1",
                            "react-router-dom": "^6.22.3",
                            "axios": "^1.6.8"
                        },
                        "devDependencies": {
                            "vite": "^5.2.0",
                            "tailwindcss": "^3.4.1"
                        }
                    }
                }
            ]
        })
    } else if project_type == "electron" {
        serde_json::json!({
            "rootFiles": ["package.json", "tsconfig.json", "next.config.js", "tailwind.config.js", "postcss.config.js", "next-env.d.ts", ".npmrc", "main.js", "preload.js"],
            "rootFilesMoveFromSrc": true,
            "requiredFilesTemplates": [
                {
                    "path": "package.json",
                    "description": "Package settings for Electron + Next.js desktop application.",
                    "language": "json",
                    "mergeDependencies": {
                        "dependencies": {
                            "next": "14.2.35",
                            "react": "^18.2.0",
                            "react-dom": "^18.2.0",
                            "next-auth": "^4.24.7",
                            "@auth/prisma-adapter": "^1.0.12",
                            "@prisma/client": "5.22.0",
                            "lucide-react": "^0.460.0",
                            "clsx": "^2.1.1",
                            "tailwind-merge": "^2.3.0",
                            "zod": "^3.23.8",
                            "bcryptjs": "^2.4.3"
                        },
                        "devDependencies": {
                            "electron": "^30.0.0",
                            "prisma": "5.22.0",
                            "tailwindcss": "^3.4.0",
                            "postcss": "^8.4.32",
                            "autoprefixer": "^10.4.16",
                            "typescript": "^5.3.3",
                            "@types/react": "^18.2.45",
                            "@types/react-dom": "^18.2.18",
                            "@types/node": "^20.10.5",
                            "@types/bcryptjs": "^2.4.6"
                        },
                        "scripts": {
                            "dev": "next dev",
                            "build": "next build",
                            "start": "next start",
                            "electron": "electron ."
                        }
                    }
                },
                {
                    "path": "tsconfig.json",
                    "description": "TypeScript compiler settings for Electron + Next.js.",
                    "language": "json",
                    "defaultContent": "{\n  \"compilerOptions\": {\n    \"lib\": [\"dom\", \"dom.iterable\", \"esnext\"],\n    \"allowJs\": true,\n    \"skipLibCheck\": true,\n    \"strict\": false,\n    \"noEmit\": true,\n    \"esModuleInterop\": true,\n    \"module\": \"esnext\",\n    \"moduleResolution\": \"bundler\",\n    \"resolveJsonModule\": true,\n    \"isolatedModules\": true,\n    \"jsx\": \"preserve\",\n    \"incremental\": true,\n    \"plugins\": [{ \"name\": \"next\" }],\n    \"paths\": {\n      \"@/*\": [\"./src/*\", \"./*\"]\n    }\n  },\n  \"include\": [\"next-env.d.ts\", \"**/*.ts\", \"**/*.tsx\", \".next/types/**/*.ts\"],\n  \"exclude\": [\"node_modules\"]\n}"
                },
                {
                    "path": "tailwind.config.js",
                    "description": "Configuration file for Tailwind CSS.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('tailwindcss').Config} */\nmodule.exports = {\n  content: [\n    \"./src/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./app/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./components/**/*.{js,ts,jsx,tsx,mdx}\"\n  ],\n  theme: {\n    extend: {},\n  },\n  plugins: [],\n}"
                },
                {
                    "path": "postcss.config.js",
                    "description": "Configuration file for PostCSS.",
                    "language": "javascript",
                    "defaultContent": "module.exports = {\n  plugins: {\n    tailwindcss: {},\n    autoprefixer: {},\n  },\n}"
                },
                {
                    "path": "next.config.js",
                    "description": "Next.js configuration.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('next').NextConfig} */\nconst nextConfig = {\n  reactStrictMode: true,\n  swcMinify: true,\n};\nmodule.exports = nextConfig;"
                },
                {
                    "path": ".npmrc",
                    "description": "npm configuration ensuring consistent peer dependency resolution on Vercel and CI.",
                    "language": "ini",
                    "defaultContent": "# Axon Forge npm peer-dependency compatibility\nlegacy-peer-deps=true\n"
                },
                {
                    "path": "src/app/globals.css",
                    "description": "Global CSS file containing Tailwind directives.",
                    "language": "css",
                    "defaultContent": "@tailwind base;\n@tailwind components;\n@tailwind utilities;\n\n"
                },
                {
                    "path": "src/lib/prisma.ts",
                    "description": "PrismaClient singleton generator.",
                    "language": "typescript",
                    "defaultContent": "import { PrismaClient } from \"@prisma/client\";\n\nconst globalForPrisma = globalThis as unknown as { prisma: PrismaClient | undefined };\n\nexport const prisma =\n  globalForPrisma.prisma ??\n  new PrismaClient({\n    log: [\"query\"],\n  });\n\nif (process.env.NODE_ENV !== \"production\") globalForPrisma.prisma = prisma;\n\nexport default prisma;"
                },
                nextauth_route_template_entry(),
                register_route_template_entry(),
                {
                    "path": "src/app/layout.tsx",
                    "description": "Root layout for Electron Next.js renderer.",
                    "language": "typescript",
                    "defaultContent": "\"use client\";\n\nimport React from \"react\";\nimport { SessionProvider } from \"next-auth/react\";\nimport \"./globals.css\";\n\nexport default function RootLayout({ children }: { children: React.ReactNode }) {\n  return (\n    <html lang=\"en\">\n      <body className=\"flex flex-col min-h-screen bg-slate-50 text-slate-900 antialiased\">\n        <SessionProvider>\n          <main className=\"flex-1 flex flex-col w-full\">{children}</main>\n        </SessionProvider>\n      </body>\n    </html>\n  );\n}"
                },
                {
                    "path": "main.js",
                    "description": "Main process file for Electron app.",
                    "language": "javascript",
                    "defaultContent": "const { app, BrowserWindow, ipcMain } = require('electron');\nconst path = require('path');\n\nlet mainWindow = null;\n\nfunction createWindow() {\n  mainWindow = new BrowserWindow({\n    width: 1280,\n    height: 820,\n    webPreferences: {\n      preload: path.join(__dirname, 'preload.js'),\n      contextIsolation: true,\n      nodeIntegration: false,\n    },\n  });\n\n  const startUrl = process.env.ELECTRON_START_URL || 'http://localhost:3000';\n  mainWindow.loadURL(startUrl);\n\n  mainWindow.on('closed', () => {\n    mainWindow = null;\n  });\n}\n\napp.whenReady().then(createWindow);\n\napp.on('window-all-closed', () => {\n  if (process.platform !== 'darwin') app.quit();\n});\n\napp.on('activate', () => {\n  if (BrowserWindow.getAllWindows().length === 0) createWindow();\n});\n"
                },
                {
                    "path": "preload.js",
                    "description": "Preload script exposing secure APIs to renderer process.",
                    "language": "javascript",
                    "defaultContent": "const { contextBridge, ipcRenderer } = require('electron');\n\ncontextBridge.exposeInMainWorld('electronAPI', {\n  invoke: (channel, data) => ipcRenderer.invoke(channel, data),\n  on: (channel, callback) => ipcRenderer.on(channel, (_event, ...args) => callback(...args)),\n});\n"
                }
            ],
            "injectTailwindDirectives": {
                "targetCssFiles": ["globals.css", "styles.css"]
            }
        })
    } else if crate::templates_tauri::is_tauri_project_type(project_type) {
        let tauri_pkg = crate::templates_tauri::tauri_default_package_merge();
        serde_json::json!({
            "rootFiles": ["package.json", "tsconfig.json", "next.config.js", "tailwind.config.js", "postcss.config.js", "next-env.d.ts", ".npmrc"],
            "rootFilesMoveFromSrc": true,
            "requiredFilesTemplates": [
                {
                    "path": "package.json",
                    "description": "Package settings for Tauri v2 (Rust backend) + Next.js desktop application.",
                    "language": "json",
                    "mergeDependencies": tauri_pkg
                },
                {
                    "path": "tsconfig.json",
                    "description": "TypeScript compiler settings for Tauri v2 + Next.js.",
                    "language": "json",
                    "defaultContent": "{\n  \"compilerOptions\": {\n    \"lib\": [\"dom\", \"dom.iterable\", \"esnext\"],\n    \"allowJs\": true,\n    \"skipLibCheck\": true,\n    \"strict\": false,\n    \"noEmit\": true,\n    \"esModuleInterop\": true,\n    \"module\": \"esnext\",\n    \"moduleResolution\": \"bundler\",\n    \"resolveJsonModule\": true,\n    \"isolatedModules\": true,\n    \"jsx\": \"preserve\",\n    \"incremental\": true,\n    \"plugins\": [{ \"name\": \"next\" }],\n    \"paths\": {\n      \"@/*\": [\"./src/*\", \"./*\"]\n    }\n  },\n  \"include\": [\"next-env.d.ts\", \"**/*.ts\", \"**/*.tsx\", \".next/types/**/*.ts\"],\n  \"exclude\": [\"node_modules\", \"src-tauri\"]\n}"
                },
                {
                    "path": "tailwind.config.js",
                    "description": "Configuration file for Tailwind CSS.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('tailwindcss').Config} */\nmodule.exports = {\n  content: [\n    \"./src/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./app/**/*.{js,ts,jsx,tsx,mdx}\",\n    \"./components/**/*.{js,ts,jsx,tsx,mdx}\"\n  ],\n  theme: {\n    extend: {},\n  },\n  plugins: [],\n}"
                },
                {
                    "path": "postcss.config.js",
                    "description": "Configuration file for PostCSS.",
                    "language": "javascript",
                    "defaultContent": "module.exports = {\n  plugins: {\n    tailwindcss: {},\n    autoprefixer: {},\n  },\n}"
                },
                {
                    "path": "next.config.js",
                    "description": "Next.js configuration.",
                    "language": "javascript",
                    "defaultContent": "/** @type {import('next').NextConfig} */\nconst nextConfig = {\n  reactStrictMode: true,\n  swcMinify: true,\n};\nmodule.exports = nextConfig;"
                },
                {
                    "path": ".npmrc",
                    "description": "npm configuration ensuring consistent peer dependency resolution on Vercel and CI.",
                    "language": "ini",
                    "defaultContent": "# Axon Forge npm peer-dependency compatibility\nlegacy-peer-deps=true\n"
                },
                {
                    "path": "src/app/globals.css",
                    "description": "Global CSS file containing Tailwind directives.",
                    "language": "css",
                    "defaultContent": "@tailwind base;\n@tailwind components;\n@tailwind utilities;\n\n"
                },
                {
                    "path": "src/lib/prisma.ts",
                    "description": "PrismaClient singleton generator.",
                    "language": "typescript",
                    "defaultContent": "import { PrismaClient } from \"@prisma/client\";\n\nconst globalForPrisma = globalThis as unknown as { prisma: PrismaClient | undefined };\n\nexport const prisma =\n  globalForPrisma.prisma ??\n  new PrismaClient({\n    log: [\"query\"],\n  });\n\nif (process.env.NODE_ENV !== \"production\") globalForPrisma.prisma = prisma;\n\nexport default prisma;"
                },
                nextauth_route_template_entry(),
                register_route_template_entry(),
                {
                    "path": "src/app/layout.tsx",
                    "description": "Root layout for Tauri v2 Next.js renderer.",
                    "language": "typescript",
                    "defaultContent": "\"use client\";\n\nimport React from \"react\";\nimport { SessionProvider } from \"next-auth/react\";\nimport \"./globals.css\";\n\nexport default function RootLayout({ children }: { children: React.ReactNode }) {\n  return (\n    <html lang=\"en\">\n      <body className=\"flex flex-col min-h-screen bg-slate-50 text-slate-900 antialiased\">\n        <SessionProvider>\n          <main className=\"flex-1 flex flex-col w-full\">{children}</main>\n        </SessionProvider>\n      </body>\n    </html>\n  );\n}"
                }
            ],
            "injectTailwindDirectives": {
                "targetCssFiles": ["globals.css", "styles.css"]
            }
        })
    } else if crate::templates_expo::is_expo_project_type(project_type) {
        let expo_pkg = crate::templates_expo::expo_default_dependencies();
        serde_json::json!({
            "framework": "expo",
            "rootFiles": ["package.json", "app.json", "babel.config.js", "metro.config.js", "tsconfig.json"],
            "rootFilesMoveFromSrc": true,
            "requiredFilesTemplates": [
                {
                    "path": "package.json",
                    "description": "Package settings for Expo SDK 52 + Expo Router React Native project.",
                    "language": "json",
                    "mergeDependencies": expo_pkg
                },
                {
                    "path": "app.json",
                    "description": "Expo configuration file with scheme, metro web bundler, and expo-router plugin.",
                    "language": "json"
                },
                {
                    "path": "babel.config.js",
                    "description": "Babel preset configuration for Expo.",
                    "language": "javascript"
                },
                {
                    "path": "metro.config.js",
                    "description": "Metro bundler default configuration for Expo.",
                    "language": "javascript"
                },
                {
                    "path": "tsconfig.json",
                    "description": "TypeScript configuration extending expo/tsconfig.base with @/* paths.",
                    "language": "json"
                },
                {
                    "path": "src/theme.ts",
                    "description": "Shared semantic React Native StyleSheet design tokens.",
                    "language": "typescript"
                },
                {
                    "path": "app/+html.tsx",
                    "description": "Expo Router Web HTML document shell embedding Axiom Live Edit inspector.",
                    "language": "typescript"
                },
                {
                    "path": "app/_layout.tsx",
                    "description": "Expo Router root Stack layout wrapped in SafeAreaProvider.",
                    "language": "typescript"
                },
                {
                    "path": "app/(tabs)/_layout.tsx",
                    "description": "Expo Router bottom tabs navigation shell.",
                    "language": "typescript"
                },
                {
                    "path": "app/(tabs)/index.tsx",
                    "description": "Primary mobile Home screen implemented with React Native View, Text, ScrollView, Pressable, StyleSheet, Ionicons, and theme tokens.",
                    "language": "typescript"
                }
            ]
        })
    } else {
        serde_json::Value::Null
    }
}

/// Metacognitive local-LLM decision procedure determining whether optional public SaaS/editorial
/// service routes (`/pricing` and `/blog`) are genuinely necessary for this application archetype.
/// Persists its decision and rationale to `.axon/service_intent.json`.
pub async fn decide_optional_service_pages_with_llm(
    client: &reqwest::Client,
    proj_dir: &Path,
    name: &str,
    project_description: &str,
    project_type: &str,
    files_to_generate: &[Value],
    model_id: &str,
) -> crate::sanitizer::ServicePageIntent {
    if let Some(existing) = crate::sanitizer::read_service_page_intent(proj_dir) {
        return existing;
    }

    let explicit_pricing = files_to_generate.iter().any(|f| {
        f.get("path")
            .and_then(|p| p.as_str())
            .map(|p| {
                let low = p.replace('\\', "/").to_lowercase();
                low.contains("pricing/page.")
            })
            .unwrap_or(false)
    });
    let explicit_blog = files_to_generate.iter().any(|f| {
        f.get("path")
            .and_then(|p| p.as_str())
            .map(|p| {
                let low = p.replace('\\', "/").to_lowercase();
                low.contains("blog/page.")
            })
            .unwrap_or(false)
    });

    let planned_routes: Vec<String> = files_to_generate
        .iter()
        .filter_map(|f| f.get("path").and_then(|p| p.as_str()))
        .take(25)
        .map(|s| s.to_string())
        .collect();

    let sys_prompt = "You are a Principal Software Product Strategist making a strict architectural decision before scaffolding UI pages.\n\n\
METACOGNITIVE TAXONOMY FOR DOMAIN & OPTIONAL PUBLIC SERVICE PAGES:\n\
1. DOMAIN KEY (`domainKey`): Classify the primary business domain holistically as STRICTLY ONE of:\n\
   - `ecommerce`: hospitality, hotels, resorts, rentals, reservations, guest stays, bookings, stores, marketplaces, retail (even if the description mentions occupancy telemetry or analytics).\n\
   - `fintech`: accounting, financial ledgers, payments, trading, invoicing, banking, treasury.\n\
   - `health`: clinics, medical devices, patient care, wellness, education/edtech, compliance/legal clinics.\n\
   - `iot`: hardware workstations, sensors, laboratory cryogenics, telemetry consoles, SCADA, robotics, manufacturing plants.\n\
   - `devtools`: developer SDKs, compilers, AI engines, cybersecurity/observability platforms, APIs.\n\
   - `editorial`: magazines, newsrooms, publishing, public content hubs.\n\
   - `utility`: internal back-office admin panels, simple CRUD inventory tools, neutral templates.\n\
   - `saas`: general B2B SaaS / team collaboration / project workspaces.\n\
2. PRICING PAGE (`/pricing` + subscription tiers):\n\
   - NECESSARY (`includePricing: true`) ONLY when the application is a commercial multi-tenant SaaS product, hospitality/booking offering, freemium tool, paid API platform, or public consumer service selling plans/stays/tiers to external customers.\n\
   - NOT NECESSARY (`includePricing: false`) for private/single-organization operational software, desktop laboratory tools, housing/resident community portals, or internal company/clinic workflows.\n\
3. BLOG PAGE (`/blog` + editorial articles):\n\
   - NECESSARY (`includeBlog: true`) ONLY when the application is a public content/media/publishing platform, public storefront/hospitality site needing editorial storytelling, or public developer tool relying on public changelog/articles.\n\
   - NOT NECESSARY (`includeBlog: false`) for desktop tools, closed member portals, or internal admin/operational dashboards.\n\n\
Respond ONLY with a valid JSON object matching:\n\
{\"domainKey\": \"...\", \"domainRationale\": \"one concise sentence\", \"includePricing\": boolean, \"pricingRationale\": \"one concise sentence\", \"includeBlog\": boolean, \"blogRationale\": \"one concise sentence\"}";

    let user_prompt = format!(
        "Application Name: {}\nProject Type: {}\nDescription: {}\nPlanned Routes/Files Sample:\n{}\n\nExplicit pricing page already planned: {}\nExplicit blog page already planned: {}",
        name,
        project_type,
        project_description,
        planned_routes.join(", "),
        explicit_pricing,
        explicit_blog
    );

    let req_body = serde_json::json!({
        "model": model_id,
        "format": "json",
        "messages": [
            { "role": "system", "content": sys_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "stream": false,
        "options": build_ollama_options(model_id, 0.1, Some(512))
    });

    let fallback_dom = crate::variant_cache::detect_domain_key(name, project_description, "").to_string();
    let mut intent = crate::sanitizer::ServicePageIntent {
        include_pricing: explicit_pricing,
        pricing_rationale: if explicit_pricing {
            "Explicitly present in application manifest.".to_string()
        } else {
            "Fallback: no explicit pricing route in manifest.".to_string()
        },
        include_blog: explicit_blog,
        blog_rationale: if explicit_blog {
            "Explicitly present in application manifest.".to_string()
        } else {
            "Fallback: no explicit blog route in manifest.".to_string()
        },
        domain_key: fallback_dom,
        domain_rationale: "Weighted keyword fallback.".to_string(),
        decided_by: "manifest_fallback".to_string(),
    };

    if let Ok(Ok(resp)) = tokio::time::timeout(
        std::time::Duration::from_secs(45),
        client.post("http://127.0.0.1:11434/api/chat").json(&req_body).send(),
    )
    .await
    {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<Value>().await {
                if let Some(raw) = data.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_str()) {
                    let cleaned = extract_code_content(raw);
                    let json_slice = if let (Some(s), Some(e)) = (cleaned.find('{'), cleaned.rfind('}')) {
                        if e >= s { &cleaned[s..=e] } else { cleaned.as_str() }
                    } else {
                        cleaned.as_str()
                    };
                    if let Ok(val) = serde_json::from_str::<Value>(json_slice) {
                        if let Some(raw_dom) = val.get("domainKey").and_then(|v| v.as_str()) {
                            if let Some(norm_dom) = crate::variant_cache::normalize_domain_key(raw_dom) {
                                intent.domain_key = norm_dom.to_string();
                            }
                        }
                        if let Some(dr) = val.get("domainRationale").and_then(|v| v.as_str()) {
                            if !dr.trim().is_empty() {
                                intent.domain_rationale = dr.trim().to_string();
                            }
                        }
                        if let Some(ip) = val.get("includePricing").and_then(|v| v.as_bool()) {
                            intent.include_pricing = ip || explicit_pricing;
                        }
                        if let Some(pr) = val.get("pricingRationale").and_then(|v| v.as_str()) {
                            if !pr.trim().is_empty() {
                                intent.pricing_rationale = pr.trim().to_string();
                            }
                        }
                        if let Some(ib) = val.get("includeBlog").and_then(|v| v.as_bool()) {
                            intent.include_blog = ib || explicit_blog;
                        }
                        if let Some(br) = val.get("blogRationale").and_then(|v| v.as_str()) {
                            if !br.trim().is_empty() {
                                intent.blog_rationale = br.trim().to_string();
                            }
                        }
                        intent.decided_by = model_id.to_string();
                    }
                }
            }
        }
    }

    let _ = fs::create_dir_all(proj_dir.join(".axon"));
    if let Ok(serialized) = serde_json::to_string_pretty(&intent) {
        let _ = fs::write(proj_dir.join(".axon/service_intent.json"), serialized);
    }
    debug_log_to_file(format!(
        "[Orchestrator] Metacognitive Intent ({}): domain={} ({}), includePricing={} ({}), includeBlog={} ({})",
        intent.decided_by,
        intent.domain_key,
        intent.domain_rationale,
        intent.include_pricing,
        intent.pricing_rationale,
        intent.include_blog,
        intent.blog_rationale
    ));
    intent
}

pub async fn run_orchestrator(
    window: tauri::Window,
    task_id: String,
    manifest_id: String,
    project_id: String,
    token: String,
    model_id: String,
    host: Option<String>,
) -> Result<(), String> {
    run_orchestrator_opt(Some(window), task_id, manifest_id, project_id, token, model_id, host).await
}

pub async fn run_orchestrator_opt(
    window: Option<tauri::Window>,
    task_id: String,
    manifest_id: String,
    project_id: String,
    token: String,
    model_id: String,
    host: Option<String>,
) -> Result<(), String> {
    debug_log_to_file(format!(
        "[Orchestrator] Starting run_orchestrator. task_id: {}, manifest_id: {}, project_id: {}, model: {}, host: {:?}",
        task_id, manifest_id, project_id, model_id, host
    ));
    let emit_progress = |phase: &str, msg: &str, progress: f64| {
        let status = match phase {
            "paused" => "paused",
            "stopped" => "stopped",
            "complete" | "success" => "completed",
            "error" => "error",
            _ => "generating",
        };
        debug_log_to_file(format!(
            "[Orchestrator Progress] Emit event - phase: {}, message: {}, progress: {}%",
            phase, msg, progress
        ));
        let payload = serde_json::json!({
            "taskId": task_id,
            "projectId": project_id,
            "phase": phase,
            "status": status,
            "offlineWaiting": false,
            "message": msg,
            "progress": progress
        });
        if let Some(ref win) = window {
            let _ = win.app_handle().emit("task:progress", payload);
        } else if std::env::var("AXON_E2E_HEADLESS").is_ok() {
            println!("__AXON_PROGRESS__:{}", payload);
        }
    };
    let emit_live_code = |phase: &str, msg: &str, progress: f64, current_file: &str, file_desc: &str, file_idx: usize, total_files: usize, token_count: usize, live_code: &str| {
        let status = match phase {
            "paused" => "paused",
            "stopped" => "stopped",
            "complete" | "success" => "completed",
            "error" => "error",
            _ => "generating",
        };
        if let Some(ref win) = window {
            let _ = win.app_handle().emit("task:progress", serde_json::json!({
                "taskId": task_id,
                "projectId": project_id,
                "phase": phase,
                "status": status,
                "offlineWaiting": false,
                "message": msg,
                "progress": progress,
                "currentFile": current_file,
                "fileDescription": file_desc,
                "fileIndex": file_idx,
                "totalFiles": total_files,
                "tokenCount": token_count,
                "liveCode": live_code
            }));
        } else if std::env::var("AXON_E2E_HEADLESS").is_ok() && (token_count == 0 || token_count % 25 == 0) {
            println!("__AXON_PROGRESS__:{}", serde_json::json!({
                "taskId": task_id,
                "projectId": project_id,
                "phase": phase,
                "status": status,
                "message": msg,
                "progress": progress,
                "currentFile": current_file,
                "fileIndex": file_idx,
                "totalFiles": total_files,
                "tokenCount": token_count
            }));
        }
    };

    let proj_dir = get_project_path(&project_id);
    let _ = fs::create_dir_all(&proj_dir);
    let axiom_dir = proj_dir.join(".axon");
    let _ = fs::create_dir_all(&axiom_dir);

    let task_control = find_task_control(&task_id)
        .unwrap_or_else(|| register_task_control(&task_id, &project_id));

    let existing_checkpoint = load_generation_checkpoint(&proj_dir);
    let mut completed_files: Vec<String> = Vec::new();
    let mut files_to_generate_from_cp: Option<Vec<Value>> = None;

    if let Some(ref cp) = existing_checkpoint {
        let cp_status = cp.get("status").and_then(|s| s.as_str()).unwrap_or("");
        if cp_status != "completed" {
            if let Some(arr) = cp.get("completedFiles").and_then(|a| a.as_array()) {
                completed_files = arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
            }
            if let Some(ftg) = cp.get("filesToGenerate").and_then(|f| f.as_array()) {
                if !ftg.is_empty() {
                    files_to_generate_from_cp = Some(ftg.clone());
                    debug_log_to_file(format!(
                        "[Orchestrator] Resuming from checkpoint on disk: {} completed files, {} total files in manifest.",
                        completed_files.len(), ftg.len()
                    ));
                }
            }
        }
    }

    let resuming_install_deps = existing_checkpoint
        .as_ref()
        .and_then(|cp| cp.get("phase").and_then(|v| v.as_str()))
        .map_or(false, |p| p == "install-deps");

    let resume_base_pct: Option<f64> = files_to_generate_from_cp.as_ref().and_then(|ftg| {
        if resuming_install_deps {
            Some(75.0)
        } else if !completed_files.is_empty() && !ftg.is_empty() {
            Some((25.0 + (completed_files.len() as f64 / ftg.len() as f64) * 55.0).min(99.0))
        } else {
            None
        }
    });

    emit_progress(
        if resuming_install_deps {
            "install-deps"
        } else if resume_base_pct.is_some() {
            "generate-files"
        } else {
            "fetch-manifest"
        },
        if resuming_install_deps {
            "Resuming dependency installation and final checks..."
        } else if files_to_generate_from_cp.is_some() {
            "Resuming generation from saved checkpoint..."
        } else {
            "Initializing generation pipeline..."
        },
        resume_base_pct.unwrap_or(1.0),
    );

    // 1. Fetch Manifest
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let manifest: Value;
    if manifest_id == "TEST_LOCAL" {
        manifest = serde_json::json!({
            "manifestId": "TEST_LOCAL",
            "platform": "web",
            "projectType": "nextjs",
            "resolvedStack": "Next.js + Tailwind",
            "metadata": {
                "name": "CamperConnect",
                "description": "Web app for campers to connect by location and trade gear"
            },
            "files": [
                {
                    "path": "package.json",
                    "description": "Setup package.json with next, react, react-dom, tailwindcss, and lucide-react.",
                    "language": "json"
                },
                {
                    "path": "src/app/globals.css",
                    "description": "Standard Tailwind CSS directives and a camping-themed color palette.",
                    "language": "css"
                },
                {
                    "path": "src/app/layout.jsx",
                    "description": "Root layout for Next.js App Router. Include a navigation bar with 'Map' and 'Trade Gear' links.",
                    "language": "javascript"
                },
                {
                    "path": "src/app/page.jsx",
                    "description": "Landing page for CamperConnect. Show a hero section encouraging campers to connect locally.",
                    "language": "javascript"
                },
                {
                    "path": "src/app/map/page.jsx",
                    "description": "Page to display campers on a map by location. Mock the map UI using a placeholder div and list 3 nearby campers.",
                    "language": "javascript"
                },
                {
                    "path": "src/app/trading/page.jsx",
                    "description": "Trading post page where campers can list gear for trade. Display a grid of 4 mock items (e.g., tent, stove).",
                    "language": "javascript"
                }
            ]
        });
    } else if let (Some(ref cp), Some(ref saved_files)) = (&existing_checkpoint, &files_to_generate_from_cp) {
        let cp_name = cp.get("name").and_then(|v| v.as_str()).unwrap_or("Resumed Project");
        let cp_desc = cp.get("projectDescription").and_then(|v| v.as_str()).unwrap_or("");
        let cp_type = cp.get("projectType").and_then(|v| v.as_str()).unwrap_or("nextjs");
        debug_log_to_file(format!(
            "[Orchestrator] Reconstructing manifest directly from local checkpoint for '{}' ({} files).",
            cp_name, saved_files.len()
        ));
        manifest = serde_json::json!({
            "manifestId": manifest_id,
            "platform": "web",
            "projectType": cp_type,
            "resolvedStack": if cp_type == "nextjs" { "Next.js" } else { cp_type },
            "name": cp_name,
            "description": cp_desc,
            "softwareSpecs": cp.get("softwareSpecs").cloned().unwrap_or(Value::Null),
            "metadata": {
                "name": cp_name,
                "description": cp_desc
            },
            "files": saved_files
        });
    } else {
        let api_base = host.as_deref().unwrap_or("https://idea-analyzer-ten.vercel.app");
        let url = format!("{}/api/axon/manifest/{}", api_base, manifest_id);
        
        let mut manifest_opt: Option<Value> = None;
        if let Ok(res) = client.get(&url)
            .header("Authorization", format!("Bearer {}", token))
            .header("X-Axon-Version", env!("CARGO_PKG_VERSION"))
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
        {
            if res.status().as_u16() == 426 {
                let err_msg = if let Ok(err_json) = res.json::<Value>().await {
                    err_json
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Your Axon Forge Desktop version is too old. Please update before generating.")
                        .to_string()
                } else {
                    "Your Axon Forge Desktop version is too old. Please update before generating.".to_string()
                };
                debug_log_to_file(format!("[Orchestrator] Server rejected manifest fetch with HTTP 426: {}", err_msg));
                return Err(format!("DESKTOP_UPDATE_REQUIRED: {}", err_msg));
            }
            if res.status().is_success() {
                if let Ok(json) = res.json::<Value>().await {
                    manifest_opt = json.get("data").cloned();
                }
            } else {
                debug_log_to_file(format!("[Orchestrator] Manifest fetch returned HTTP {}. Attempting fallback.", res.status()));
            }
        }

        if let Some(m) = manifest_opt {
            manifest = m;
        } else {
            // Self-healing fallback: reconstruct manifest metadata from projects.json ONLY when non-empty description exists
            let all_projs = project_get_all().unwrap_or_default();
            if let Some(p) = all_projs.into_iter().find(|pr| pr.get("id").and_then(|i| i.as_str()) == Some(&project_id)) {
                let p_name = p.get("name").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
                let p_desc = p.get("description").and_then(|d| d.as_str()).unwrap_or("").trim().to_string();
                let p_type = p.get("projectType").and_then(|t| t.as_str()).unwrap_or("nextjs");
                if p_desc.is_empty() {
                    return Err(format!(
                        "Failed to fetch manifest '{}' from {} and no local project description exists to reconstruct from.",
                        manifest_id, api_base
                    ));
                }
                debug_log_to_file(format!("[Orchestrator] Reconstructing manifest locally from projects.json for '{}'", p_name));
                manifest = serde_json::json!({
                    "manifestId": manifest_id,
                    "platform": "web",
                    "projectType": p_type,
                    "resolvedStack": if p_type == "nextjs" { "Next.js" } else { p_type },
                    "name": p_name,
                    "description": p_desc,
                    "metadata": {
                        "name": p_name,
                        "description": p_desc
                    },
                    "files": []
                });
            } else {
                return Err(format!(
                    "Failed to obtain manifest '{}' from remote server ({}) or local project storage",
                    manifest_id, api_base
                ));
            }
        }
    }
    let files = manifest.get("files").and_then(|f| f.as_array()).ok_or("No files in manifest")?;
    let desc_val = manifest.get("description")
        .or_else(|| manifest.get("projectDescription"))
        .or_else(|| manifest.get("idea"))
        .or_else(|| manifest.get("content"))
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("description")))
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("idea")));
    let project_description = desc_val.and_then(|d| d.as_str()).unwrap_or("");
    let name_val = manifest.get("name")
        .or_else(|| manifest.get("projectName"))
        .or_else(|| manifest.get("title"))
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("name")))
        .or_else(|| manifest.get("metadata").and_then(|m| m.get("title")));
    let name_owned = resolve_manifest_project_name(
        name_val.and_then(|n| n.as_str()),
        project_description,
        &project_id,
    );
    let name = name_owned.as_str();
    let project_type = detect_project_type(&manifest);
    let cleaned_stale = cleanup_stale_cross_runtime_artifacts(&proj_dir, &project_type);
    if !cleaned_stale.is_empty() {
        debug_log_to_file(format!(
            "[Orchestrator] Cleaned stale cross-runtime artifacts for projectType='{}': {:?}",
            project_type, cleaned_stale
        ));
    }
    let is_deeptech = crate::templates_deeptech::is_deeptech_project_type(&project_type);
    let deeptech_opts = crate::templates_deeptech::extract_deeptech_options(&manifest, name, &project_type);
    let is_headless_deeptech = is_deeptech && !deeptech_opts.include_control_plane_ui;
    if is_deeptech {
        crate::templates_deeptech::ensure_deeptech_scaffold(&proj_dir, &deeptech_opts);
    }
    let resolved_platform = manifest
        .get("platform")
        .and_then(|p| p.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| {
            if crate::templates_expo::is_expo_project_type(&project_type) {
                "mobile".to_string()
            } else if project_type == "electron" || crate::templates_tauri::is_tauri_project_type(&project_type) {
                "desktop".to_string()
            } else {
                "web".to_string()
            }
        });

    // Immediately register/update the project in projects.json with "generating" status
    // so it appears on the Dashboard right away with its real name and description.
    let _compliance_cfg = crate::compliance::resolve_and_save_compliance(
        &proj_dir,
        &manifest,
        name,
        project_description,
    );
    let _multi_tenant_cfg = crate::multi_tenant::resolve_and_save_multi_tenant(
        &proj_dir,
        &manifest,
        name,
        project_description,
    );
    let _digital_twin_cfg = crate::digital_twin::resolve_and_save_digital_twin(
        &proj_dir,
        &manifest,
        &resolved_platform,
    );
    let _super_admin_os_cfg = crate::super_admin_os::resolve_and_save_super_admin_os(
        &proj_dir,
        &manifest,
        &resolved_platform,
    );

    let initial_proj = serde_json::json!({
        "id": project_id,
        "name": name,
        "description": project_description,
        "projectType": project_type,
        "platform": resolved_platform,
        "status": "generating",
        "metadata": {
            "appVersion": env!("CARGO_PKG_VERSION"),
            "modelId": model_id
        },
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });
    let _ = project_save(initial_proj);

    let mut metamanifest = manifest.get("metamanifest").cloned().unwrap_or(serde_json::json!({}));
    
    // Load default metamanifest definitions based on project type
    let default_metamanifest = build_default_metamanifest(&project_type);

    // Deep merge default_metamanifest into metamanifest
    if !default_metamanifest.is_null() {
        if !metamanifest.is_object() {
            metamanifest = serde_json::json!({});
        }
        if let Some(mm_obj) = metamanifest.as_object_mut() {
            let dm_obj = default_metamanifest.as_object().unwrap();

            // 1. Merge rootFiles
            if let Some(dm_rf) = dm_obj.get("rootFiles").and_then(|rf| rf.as_array()) {
                if !mm_obj.contains_key("rootFiles") {
                    mm_obj.insert("rootFiles".to_string(), serde_json::json!(dm_rf));
                } else if let Some(mm_rf) = mm_obj.get_mut("rootFiles").and_then(|rf| rf.as_array_mut()) {
                    for default_file in dm_rf {
                        if let Some(df_str) = default_file.as_str() {
                            let df_lower = df_str.to_lowercase();
                            let exists = mm_rf.iter().any(|f| f.as_str().map(|s| s.to_lowercase()) == Some(df_lower.clone()));
                            if !exists {
                                mm_rf.push(default_file.clone());
                            }
                        }
                    }
                }
            }

            // 2. Merge requiredFilesTemplates
            if let Some(dm_templates) = dm_obj.get("requiredFilesTemplates").and_then(|t| t.as_array()) {
                if !mm_obj.contains_key("requiredFilesTemplates") {
                    mm_obj.insert("requiredFilesTemplates".to_string(), serde_json::json!(dm_templates));
                } else if let Some(mm_templates) = mm_obj.get_mut("requiredFilesTemplates").and_then(|t| t.as_array_mut()) {
                    for default_temp in dm_templates {
                        if let Some(dt_path) = default_temp.get("path").and_then(|p| p.as_str()) {
                            let dt_path_lower = dt_path.to_lowercase();
                            let exists = mm_templates.iter().any(|t| t.get("path").and_then(|p| p.as_str()).map(|s| s.to_lowercase()) == Some(dt_path_lower.clone()));
                            if !exists {
                                mm_templates.push(default_temp.clone());
                            }
                        }
                    }
                }
            }

            // 3. Merge rootFilesMoveFromSrc
            if !mm_obj.contains_key("rootFilesMoveFromSrc") {
                if let Some(val) = dm_obj.get("rootFilesMoveFromSrc") {
                    mm_obj.insert("rootFilesMoveFromSrc".to_string(), val.clone());
                }
            }

            // 4. Merge injectTailwindDirectives
            if !mm_obj.contains_key("injectTailwindDirectives") {
                if let Some(val) = dm_obj.get("injectTailwindDirectives") {
                    mm_obj.insert("injectTailwindDirectives".to_string(), val.clone());
                }
            }

            // 5. Preserve framework identifier (e.g. "expo") so post-processing isolates mobile cleanly
            if !mm_obj.contains_key("framework") {
                if let Some(val) = dm_obj.get("framework") {
                    mm_obj.insert("framework".to_string(), val.clone());
                }
            }
        }
    }

    if let Some(specs) = manifest.get("softwareSpecs") {
        inject_software_specs_dependencies_into_metamanifest(&mut metamanifest, specs);
    }

    if resume_base_pct.is_none() {
        emit_progress("fetch-manifest", "Manifest secured and ready.", 10.0);
    }

    // Load tech version overrides from settings
    let settings_path = get_base_dir().join("axon-settings.json");
    let settings: Value = if settings_path.exists() {
        let content = fs::read_to_string(&settings_path).unwrap_or_else(|_| "{}".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    
    let overrides = settings.get("techOverrides");
    let mut overrides_desc = String::new();
    if let Some(ovs) = overrides.and_then(|o| o.as_object()) {
        for (k, v) in ovs {
            if let Some(v_str) = v.as_str() {
                if !v_str.is_empty() {
                    overrides_desc.push_str(&format!("- {}: {}\n", k, v_str));
                }
            }
        }
    }
    if overrides_desc.is_empty() {
        overrides_desc.push_str("- Use default stable versions\n");
    }

    // Ensure local Ollama server is running before manifest expansion (especially important on cold-start deep links)
    let _ = ollama_start_server().await;

    // Manifest Expansion Phase
    if resume_base_pct.is_none() {
        emit_progress("manifest-expansion", "Expanding manifest structure with local AI...", 12.0);
    }
    
    let resolved_stack = manifest.get("resolvedStack").and_then(|s| s.as_str()).unwrap_or("Next.js");
    let platform = manifest.get("platform").and_then(|p| p.as_str()).unwrap_or("web");
    
    // Create a compact list of original files so prompt stays concise and fast
    let original_files_summary: Vec<Value> = files.iter().map(|f| {
        let path = f.get("path").and_then(|p| p.as_str()).unwrap_or("");
        let lang = f.get("language").and_then(|l| l.as_str()).unwrap_or("");
        let desc = f.get("description").and_then(|d| d.as_str()).unwrap_or("");
        let short_desc = if desc.chars().count() > 160 {
            let truncated: String = desc.chars().take(160).collect();
            format!("{}...", truncated)
        } else {
            desc.to_string()
        };
        serde_json::json!({
            "path": path,
            "description": short_desc,
            "language": lang
        })
    }).collect();
    let original_files_json = serde_json::to_string(&original_files_summary).unwrap_or_else(|_| "[]".to_string());

    let software_specs_expansion_block = manifest
        .get("softwareSpecs")
        .map(|s| format_software_specs_prompt(s, "expansion"))
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("\n{}\n", s))
        .unwrap_or_default();

    let manifest_runtime_cfg = get_ollama_runtime_config(&model_id);
    let (mut feature_ledger, elastic_plan) = compile_feature_ledger(
        &manifest,
        name,
        project_description,
        manifest_runtime_cfg.manifest_num_predict,
        &manifest_runtime_cfg.profile_tier,
    );
    save_feature_ledger(&proj_dir, &feature_ledger);
    let feature_ledger_expansion_block = format_feature_ledger_for_expansion(&feature_ledger);
    debug_log_to_file(format!(
        "[Orchestrator] Elastic Manifest Plan: tier={}, features={}, targetFiles={}..{}, manifestNumPredict={}",
        elastic_plan.complexity_tier,
        feature_ledger.total_features,
        elastic_plan.target_min_files,
        elastic_plan.target_max_files,
        elastic_plan.manifest_num_predict
    ));

    let expansion_prompt = if crate::templates_expo::is_expo_project_type(&project_type) {
        format!(
            "You are a Senior Mobile Architect. We are generating a complete Expo SDK 52 React Native mobile application named '{}' using {}.\n\
             Project Idea & Core Domain Description: \"{}\"\n\
             Version Overrides:\n\
             {}\n\
             {}\n\
             {}\n\
             Original files skeleton in the manifest:\n\
             {}\n\n\
             Identify only truly missing mobile screens (`app/(tabs)/*.tsx` or detail routes under `app/`), local AsyncStorage state helpers (`src/store/*.ts`), or reusable React Native UI components (`src/components/*.tsx`) needed for a complete offline-first mobile app.\n\
             STRICT EXPO MOBILE GUARDRAILS:\n\
             - Pure client-side React Native + Expo Router + TypeScript + `@react-native-async-storage/async-storage` ONLY.\n\
             - NEVER add backend API routes (`src/api/**`, `src/app/api/**`, `**/route.ts`), Prisma (`prisma/schema.prisma`), Next.js files (`next.config.*`, `src/app/**`, `globals.css`, `tailwind.config.*`, `middleware.ts`), or duplicate `src/models/*` / `src/hooks/*` when `src/types/index.ts` and `src/store/*` already exist.\n\
             - Keep the expanded file list lean (~14-24 files total, scaling cleanly for richer feature specs) and preserve ALL original files verbatim.\n\
             Output ONLY a valid JSON array of objects with 'path', 'description' (1-2 concise sentences), and 'language'. No markdown fences or prose.",
            name, resolved_stack, project_description, overrides_desc, software_specs_expansion_block, feature_ledger_expansion_block, original_files_json
        )
    } else {
        format!(
            "You are a Senior Project Architect. We are generating a complete {} application named '{}' using {}.\n\
             Project Idea & Core Domain Description: \"{}\"\n\
             The user requested a fully complete, production-ready implementation tailored specifically to this business domain.\n\
             Version Overrides requested by user:\n\
             {}\n\
             {}\n\
             {}\n\
             Original files skeleton in the manifest:\n\
             {}\n\n\
             Identify all missing files, routes, state management, components, configuration files, or database schemas needed to make this project complete.\n\
             CRITICAL DOMAIN RULE: Ensure the pages, dashboard, API routes, and Prisma schema models directly implement the core business features described in the Project Idea (not just generic user authentication).\n\
             IMPORTANT ARCHITECTURAL RULE: If the project uses next-auth (NextAuth) for authentication, you MUST always include 'src/app/api/register/route.ts' in the expanded files list to handle new user registration (creating user record using bcryptjs), since NextAuth does not natively provide a user registration route.\n\
             STRICT SCOPE & STACK GUARDRAILS:\n\
             - Stick strictly to Next.js + React + TypeScript. NEVER add Vue, Svelte, or Angular files (`.vue`, `.svelte`, `vue-i18n`, `vue-router`).\n\
             - NEVER expand a matrix of dozens of regional locale/translation JSON files (`translations/*.json`, `locales/*.json`); keep at most 1-2 locale files if localization is needed.\n\
             - NEVER duplicate shared folders inside `src/app/` (`src/app/components/...`, `src/app/utils/...`, `src/app/config/...`); keep shared code in `src/components/`, `src/lib/`, `src/hooks/`, `src/utils/`.\n\
             - API ROUTE COMPLETENESS: Ensure EVERY core domain entity in `prisma/schema.prisma` and every `/api/...` endpoint called by hooks or pages has a real matching App Router handler (`src/app/api/<resource>/route.ts`).\n\
             - SHARED TYPES PLACEMENT: Keep shared TypeScript interfaces, types, and enums in `src/types/...` or `src/models/...`, NEVER exported from `src/app/**/page.tsx`.\n\
             - COMPONENT-FIRST UI DEPTH: NEVER cram an entire rich dashboard or complex operational screen into a single thin `page.tsx`! Decompose complex pages into 3-5 focused, custom flat component files under `src/components/<section>/<ComponentName>.tsx` (e.g. `src/components/dashboard/KpiOverview.tsx`, `src/components/dashboard/TrendChart.tsx`, `src/components/dashboard/OperationsTable.tsx` — prefer flat `.tsx` filenames over `Folder/index.tsx`) so `page.tsx` composes them cleanly into a production-grade UI.\n\
             - WORKSPACE LAYOUT (NO ROUTE GROUPS): If the app has a `/dashboard` workspace surface, include `src/app/dashboard/layout.tsx` (categorized left sidebar + sticky top command bar) for a true multi-view app shell. NEVER use Next.js Route Group folders with parentheses like `(workspace)/` or `(public)/`. If the app has user accounts/profiles, also include `src/app/account/page.tsx` tailored to this domain's real user settings.\n\
             - DEEP-TECH / ALGORITHMIC LOGIC RULE: When the specification describes domain engines, rule evaluators, scoring formulas, parsers, or audit pipelines, plan dedicated pure TypeScript modules under `src/lib/engine/*.ts` AND real `src/app/api/<resource>/route.ts` endpoints wired to them (never leave UI calling unimplemented `/api/*` paths).\n\
             - NO CROSS-STACK MIXING: For `electron` projects, NEVER include `src-tauri/*`, `Cargo.toml`, or `.rs` files in the manifest; keep desktop code strictly in Electron (`main.js`, `preload.js`) + Next.js/TypeScript (`src/`).\n\
             - ELASTIC ARCHITECTURE SCOPE (Complexity Tier: {}): Plan a cohesive, feature-complete architecture proportional to the requested features (recommended range: {}-{} files; scale cleanly to cover EVERY feature in the Feature Ledger above without artificial caps and without empty boilerplate).\n\
             Output a JSON array containing the expanded, complete list of files. For each file, provide 'path', 'description' (concise, 1-2 sentences), 'language', and optionally: 'semanticRole' (one of: 'operational_overview', 'data_management_view', 'interactive_canvas', 'consumer_storefront', 'complex_form_workflow', 'workspace_shell', 'domain_component', 'marketing_page', 'api_crud', 'data_layer'), 'capabilities' (optional array of tags such as 'kpi_metrics', 'interactive_charts', 'actionable_data_table', 'multi_step_form', 'form_drawer', 'custom_viz'), 'implementsFeatures' (optional array of Feature IDs from the ledger, e.g. ['F01', 'F04']), and for UI pages/components 'uiElements' (array of 4-7 concrete, domain-specific interactive UI elements that THIS file should render — chosen naturally for the user's business domain, e.g. search/filter controls, charts, tables, forms, drawers, canvas tools, status actions).\n\
             Keep each file description concise (1-2 sentences) so the manifest generates quickly.\n\
             Ensure all files from the original list are preserved.\n\
             Respond ONLY with a valid JSON array. Do not include any introductory or concluding text, or markdown code blocks.",
            platform, name, resolved_stack, project_description, overrides_desc, software_specs_expansion_block, feature_ledger_expansion_block, original_files_json, elastic_plan.complexity_tier, elastic_plan.target_min_files, elastic_plan.target_max_files
        )
    };

    let mut files_to_generate = if let Some(ref saved_files) = files_to_generate_from_cp {
        debug_log_to_file(format!("[Orchestrator] Reusing {} expanded files from checkpoint.", saved_files.len()));
        emit_progress(
            "generate-files",
            &format!("Loaded checkpoint: {}/{} files already saved.", completed_files.len(), saved_files.len()),
            resume_base_pct.unwrap_or(14.0),
        );
        saved_files.clone()
    } else {
        files.clone()
    };
    
    let ollama_req = serde_json::json!({
        "model": &model_id,
        "messages": [
            { "role": "system", "content": "You are a Senior Project Architect. Output only raw JSON. No markdown." },
            { "role": "user", "content": expansion_prompt }
        ],
        "stream": true,
        "options": build_ollama_options(&model_id, 0.2, Some(elastic_plan.manifest_num_predict))
    });

    let mut expansion_success = files_to_generate_from_cp.is_some();
    if !expansion_success && is_deeptech {
        if let Some(dt_planned) = crate::deeptech_planner::run_deeptech_scoped_manifest_planning(
            &client,
            &model_id,
            name,
            project_description,
            &deeptech_opts,
            &software_specs_expansion_block,
            &files,
            &mut feature_ledger,
            &proj_dir,
        )
        .await
        {
            files_to_generate = dt_planned;
            expansion_success = true;
            emit_progress(
                "manifest-expansion",
                &format!("4-step Safe-zone DeepTech architecture ready ({} files).", files_to_generate.len()),
                14.0,
            );
        } else {
            let full_spec = format!("{}\n{}", project_description, software_specs_expansion_block);
            let det_contracts = crate::deeptech_planner::extract_deterministic_contracts_from_spec(&full_spec, &deeptech_opts);
            crate::deeptech_planner::save_algorithmic_contracts(&proj_dir, &det_contracts);
            files_to_generate = crate::deeptech_planner::sanitize_deeptech_planned_files(files_to_generate, &deeptech_opts);
            expansion_success = true;
            emit_progress(
                "manifest-expansion",
                &format!("Deterministic DeepTech architecture ready ({} files).", files_to_generate.len()),
                14.0,
            );
        }
    } else if !expansion_success && !crate::templates_expo::is_expo_project_type(&project_type) {
        if project_type == "nextjs"
            || project_type == "electron"
            || crate::templates_tauri::is_tauri_project_type(&project_type)
        {
            let _ = decide_optional_service_pages_with_llm(
                &client,
                &proj_dir,
                name,
                project_description,
                &project_type,
                &files,
                &model_id,
            )
            .await;
        }
        if let Some(scoped_planned) = run_scoped_manifest_planning(
            &client,
            &model_id,
            name,
            project_description,
            &project_type,
            &resolved_platform,
            &software_specs_expansion_block,
            &files,
            &mut feature_ledger,
            &proj_dir,
        )
        .await
        {
            files_to_generate = scoped_planned;
            expansion_success = true;
            emit_progress(
                "manifest-expansion",
                &format!("3-step Safe-zone architecture ready ({} files).", files_to_generate.len()),
                14.0,
            );
        }
    }
    let mut expansion_attempts = 0;
    let max_expansion_attempts = 2;
    let mut last_accumulated_response = String::new();

    while expansion_attempts < max_expansion_attempts && !expansion_success {
        expansion_attempts += 1;
        if task_control.stopped.load(Ordering::SeqCst) {
            unregister_task_control(&task_id, &project_id);
            let _ = project_update_status(project_id.clone(), "stopped".to_string(), serde_json::json!({}));
            emit_progress("stopped", "Generation stopped by user.", 10.0);
            return Ok(());
        }
        if expansion_attempts > 1 {
            debug_log_to_file(format!(
                "[Orchestrator] Retrying manifest expansion (Attempt {}/{})",
                expansion_attempts, max_expansion_attempts
            ));
            emit_progress("manifest-expansion", &format!("Retrying manifest expansion (attempt {}/{})...", expansion_attempts, max_expansion_attempts), 12.0);
        }

        let req_fut = client.post("http://127.0.0.1:11434/api/chat")
            .json(&ollama_req)
            .send();

        // 120-second timeout for manifest expansion request (initial connection)
        let resp_res = tokio::time::timeout(std::time::Duration::from_secs(120), req_fut).await;

        match resp_res {
            Ok(Ok(mut resp)) => {
                if resp.status().is_success() {
                    let mut accumulated_response = String::new();
                    let mut chars_received = 0;
                    let mut manifest_token_count = 0usize;
                    let mut byte_buf = Vec::new();
                    let stream_start = std::time::Instant::now();
                    #[allow(unused_assignments)]
                    let mut last_chunk_time = stream_start;
                    let mut is_done = false;

                    loop {
                        // 45-second chunk timeout to allow for model thinking pauses
                        let chunk_fut = resp.chunk();
                        let chunk_res = tokio::time::timeout(std::time::Duration::from_secs(45), chunk_fut).await;

                        match chunk_res {
                            Ok(Ok(Some(chunk))) => {
                                last_chunk_time = std::time::Instant::now();
                                byte_buf.extend_from_slice(&chunk);

                                // Process any complete lines in the buffer
                                while let Some(pos) = byte_buf.iter().position(|&b| b == b'\n') {
                                    let line_bytes = byte_buf.drain(..=pos).collect::<Vec<u8>>();
                                    if let Ok(line_str) = std::str::from_utf8(&line_bytes) {
                                        let line_trimmed = line_str.trim();
                                        if !line_trimmed.is_empty() {
                                            if let Ok(val) = serde_json::from_str::<Value>(line_trimmed) {
                                                if let Some(content) = val.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_str()) {
                                                    accumulated_response.push_str(content);
                                                    chars_received += content.len();
                                                    manifest_token_count += 1;
                                                    if manifest_token_count == 1 || manifest_token_count % 10 == 0 {
                                                        let preview = extract_live_code_preview(&accumulated_response);
                                                        emit_live_code(
                                                            "manifest-expansion",
                                                            &format!("AI designing manifest architecture... ({} tokens)", manifest_token_count),
                                                            13.0,
                                                            ".axon/manifest.json",
                                                            "Expanding project architecture, routes, database models, and UI components",
                                                            0,
                                                            0,
                                                            manifest_token_count,
                                                            &preview,
                                                        );
                                                    }
                                                }
                                                if let Some(done) = val.get("done").and_then(|d| d.as_bool()) {
                                                    if done {
                                                        is_done = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                if is_done {
                                    break;
                                }
                            }
                            Ok(Ok(None)) => {
                                // Stream ended
                                break;
                            }
                            Ok(Err(e)) => {
                                debug_log_to_file(format!("[Orchestrator] Error reading stream chunk (Attempt {}): {}", expansion_attempts, e));
                                break;
                            }
                            Err(_) => {
                                debug_log_to_file(format!("[Orchestrator] Chunk read timed out after 45s (Attempt {})", expansion_attempts));
                                break;
                            }
                        }

                        // Check global timeout for this attempt
                        let elapsed = stream_start.elapsed();
                        if elapsed.as_secs() > 120 {
                            if chars_received == 0 {
                                debug_log_to_file(format!("[Orchestrator] Stream has not started generating any content after 120s. Aborting attempt {}.", expansion_attempts));
                                break;
                            } else {
                                // System has started writing the extended manifest. Check if it's progressing.
                                if last_chunk_time.elapsed().as_secs() > 45 {
                                    debug_log_to_file(format!("[Orchestrator] Stream stalled (no chunks for 45s) after 120s limit. Aborting attempt {}.", expansion_attempts));
                                    break;
                                } else if elapsed.as_secs() > 480 {
                                    debug_log_to_file(format!("[Orchestrator] Stream exceeded maximum allowed time of 480s. Aborting attempt {}.", expansion_attempts));
                                    break;
                                }
                            }
                        }
                    }

                    last_accumulated_response = accumulated_response.clone();

                    let cleaned_json = extract_code_content(&accumulated_response);
                    let mut parsed_files_opt: Option<Vec<Value>> = None;

                    // 1. Try direct array between [ and ]
                    if let Some(start) = cleaned_json.find('[') {
                        if let Some(end) = cleaned_json.rfind(']') {
                            if end > start {
                                if let Ok(files) = serde_json::from_str::<Vec<Value>>(&cleaned_json[start..=end]) {
                                    if !files.is_empty() {
                                        parsed_files_opt = Some(files);
                                    }
                                }
                            }
                        }
                        // 2. If incomplete or truncated, salvage all complete objects up to the last valid '}'
                        if parsed_files_opt.is_none() {
                            if let Some(last_brace) = cleaned_json.rfind('}') {
                                if last_brace > start {
                                    let salvaged_str = format!("{}]", &cleaned_json[start..=last_brace]);
                                    if let Ok(files) = serde_json::from_str::<Vec<Value>>(&salvaged_str) {
                                        if !files.is_empty() {
                                            debug_log_to_file(format!(
                                                "[Orchestrator] Salvaged {} complete file objects from partial manifest expansion stream.",
                                                files.len()
                                            ));
                                            parsed_files_opt = Some(files);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if let Some(expanded_files) = parsed_files_opt {
                        // Merge while preserving rich server-curated descriptions & missing original files
                        let merged = merge_expanded_manifest_files(&files, expanded_files);
                        files_to_generate = crate::sanitizer::filter_runaway_manifest_expansion(&files, merged, &project_type);
                        crate::sanitizer::deduplicate_manifest_files(&mut files_to_generate);
                        debug_log_to_file(format!(
                            "[Orchestrator] Expanded and merged file list from {} to {} files using local Ollama (Attempt {}).",
                            files.len(), files_to_generate.len(), expansion_attempts
                        ));
                        emit_progress("manifest-expansion", &format!("Manifest expanded to {} files.", files_to_generate.len()), 14.0);
                        expansion_success = true;
                        break;
                    } else {
                        debug_log_to_file(format!(
                            "[Orchestrator] Failed to parse expanded manifest JSON (Attempt {}). Content: {}",
                            expansion_attempts, cleaned_json
                        ));
                    }
                } else {
                    debug_log_to_file(format!("[Orchestrator] Manifest expansion Ollama status error (Attempt {}): {}", expansion_attempts, resp.status()));
                }
            }
            Ok(Err(e)) => {
                debug_log_to_file(format!("[Orchestrator] Manifest expansion request error (Attempt {}): {}", expansion_attempts, e));
                let _ = ollama_start_server().await;
            }
            Err(_) => {
                debug_log_to_file(format!("[Orchestrator] Manifest expansion initial connection timed out after 120s (Attempt {})", expansion_attempts));
            }
        }
    }

    if !expansion_success {
        debug_log_to_file(format!(
            "[Orchestrator] Manifest expansion could not be completed after {} attempts. Using original manifest files.\nLast accumulated raw content:\n{}",
            expansion_attempts, last_accumulated_response
        ));
        emit_progress("manifest-expansion", "Manifest ready. Using original manifest files.", 14.0);
    }


    normalize_project_structure(&mut files_to_generate, &metamanifest, &project_type);

    if project_type == "nextjs"
        || project_type == "electron"
        || crate::templates_tauri::is_tauri_project_type(&project_type)
    {
        let _service_intent = decide_optional_service_pages_with_llm(
            &client,
            &proj_dir,
            name,
            project_description,
            &project_type,
            &files_to_generate,
            &model_id,
        )
        .await;
    }

    reconcile_feature_ledger_with_files(&mut feature_ledger, &files_to_generate, None);
    save_feature_ledger(&proj_dir, &feature_ledger);
    debug_log_to_file(format!(
        "[Orchestrator] Feature Ledger mapped: {}/{} features ({:.1}%) across {} planned files [tier: {}]",
        feature_ledger.mapped_features,
        feature_ledger.total_features,
        feature_ledger.coverage_pct,
        files_to_generate.len(),
        feature_ledger.complexity_tier
    ));

    if crate::templates_expo::is_expo_project_type(&project_type) {
        let has_expo_home = files_to_generate.iter().any(|f| {
            f.get("path")
                .and_then(|path| path.as_str())
                .map(|p| {
                    let pl = p.to_lowercase().replace('\\', "/");
                    pl == "app/(tabs)/index.tsx"
                        || pl == "app/(tabs)/index.jsx"
                        || pl == "app/index.tsx"
                        || pl == "app/index.jsx"
                })
                .unwrap_or(false)
        });
        if !has_expo_home {
            files_to_generate.push(serde_json::json!({
                "path": "app/(tabs)/index.tsx",
                "role": "ui",
                "language": "typescript",
                "description": format!("Primary mobile Home screen for '{}'. Built with React Native View, Text, ScrollView, Pressable, StyleSheet, Ionicons, and theme tokens.", name)
            }));
        }
    } else if project_type == "nextjs"
        || project_type == "electron"
        || crate::templates_tauri::is_tauri_project_type(&project_type)
    {
        let has_root_page = files_to_generate.iter().any(|f| {
            if let Some(p) = f.get("path").and_then(|path| path.as_str()) {
                let p_lower = p.to_lowercase().replace('\\', "/");
                p_lower == "src/app/page.tsx" || p_lower == "src/app/page.jsx" || p_lower == "src/app/page.js" || p_lower == "src/app/page.ts" ||
                p_lower == "app/page.tsx" || p_lower == "app/page.jsx" || p_lower == "app/page.js" || p_lower == "app/page.ts"
            } else {
                false
            }
        });

        let has_renderer_app = files_to_generate.iter().any(|f| {
            f.get("path")
                .and_then(|p| p.as_str())
                .map(|p| {
                    let pl = p.to_lowercase().replace('\\', "/");
                    pl == "src/renderer/app.tsx" || pl == "src/renderer/app.jsx"
                })
                .unwrap_or(false)
        });

        if !has_root_page && has_renderer_app {
            files_to_generate.push(serde_json::json!({
                "path": "src/app/page.tsx",
                "role": "logic",
                "language": "typescript",
                "description": "Root Next.js entry page mounting the Electron Desktop Renderer (<App /> from '@/renderer/App').",
                "defaultContent": "\"use client\";\n\nimport React from 'react';\nimport App from '@/renderer/App';\n\nexport default function HomePage() {\n  return <App />;\n}\n"
            }));
        } else if !has_root_page {
            let mut has_dashboard = false;
            let mut has_auth = false;
            let mut has_public = false;
            
            for f in &files_to_generate {
                if let Some(p) = f.get("path").and_then(|path| path.as_str()) {
                    let p_lower = p.to_lowercase().replace('\\', "/");
                    if p_lower.contains("dashboard/page") || p_lower.contains("admin/page") {
                        has_dashboard = true;
                    } else if p_lower.contains("auth/login") || p_lower.contains("login/page") || p_lower.contains("signin/page") {
                        has_auth = true;
                    } else if p_lower.contains("products/page") || p_lower.contains("store/page") || p_lower.contains("landing/page") {
                        has_public = true;
                    }
                }
            }
            
            let proj_desc = manifest.get("metadata").and_then(|m| m.get("description")).and_then(|d| d.as_str()).unwrap_or(project_description);
            let proj_name = resolve_manifest_project_name(
                manifest.get("metadata").and_then(|m| m.get("name")).and_then(|n| n.as_str()).or(Some(name)),
                proj_desc,
                &project_id,
            );
            let _ = (has_dashboard, has_auth, has_public);
            let wants_pricing = crate::sanitizer::read_service_page_intent(&proj_dir)
                .map(|i| i.include_pricing)
                .unwrap_or(false);
            let secondary_cta_href = if wants_pricing { "/pricing" } else { "/account" };
            let secondary_cta_label = if wants_pricing { "View Pricing" } else { "Account & Roles" };
            let faq_two_q = if wants_pricing {
                format!("Does {} support role-based access and tier controls?", proj_name)
            } else {
                format!("Does {} support role-based access and workspace permissions?", proj_name)
            };
            let faq_two_a = if wants_pricing {
                "Yes. Manage permissions, quotas, and active subscriptions directly from Account settings."
            } else {
                "Yes. Manage resident/member roles, permissions, and notifications directly from Account settings."
            };
            let third_card_label = if wants_pricing { "Active Tier" } else { "Access Model" };
            let third_card_val = if wants_pricing { "Pro" } else { "Role-Based" };

            let (ui_flow, file_desc, default_content) = (
                "Industry Landing Page",
                format!(
                    "Rich, domain-tailored homepage for '{}'. Never use redirect('/dashboard'). Render a complete 2-column Hero (with CTA buttons to /dashboard and {} + domain visual preview card), KPI trust bar, How It Works (3-4 domain steps), Core Features showcase, and interactive FAQ accordion. Description: {}.",
                    proj_name, secondary_cta_href, proj_desc
                ),
                format!(
                    "\"use client\";\n\nimport React, {{ useState }} from 'react';\nimport Link from 'next/link';\n\nconst FAQS = [\n  {{ q: 'How quickly can teams deploy {}?', a: 'Connect your workspace data and launch live monitoring and workflows in minutes.' }},\n  {{ q: '{}', a: '{}' }}\n];\n\nexport default function HomePage() {{\n  const [openFaq, setOpenFaq] = useState<number | null>(0);\n  return (\n    <div className=\"min-h-screen bg-slate-50 text-slate-900\" data-axiom-component=\"HomePage\" data-axiom-file=\"src/app/page.tsx\">\n      <section className=\"max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 py-16 grid grid-cols-1 lg:grid-cols-2 gap-12 items-center\">\n        <div className=\"space-y-6\">\n          <span className=\"inline-flex items-center px-3 py-1 rounded-full text-xs font-semibold bg-indigo-50 text-indigo-700 border border-indigo-200\">Live Domain Workspace</span>\n          <h1 className=\"text-4xl sm:text-5xl font-extrabold tracking-tight leading-tight\">{}</h1>\n          <p className=\"text-lg text-slate-600 leading-relaxed\">{}</p>\n          <div className=\"flex flex-wrap gap-3\">\n            <Link href=\"/dashboard\" className=\"inline-flex items-center justify-center bg-indigo-600 hover:bg-indigo-700 text-white font-semibold px-6 py-3 rounded-xl shadow-sm transition\">Open Dashboard</Link>\n            <Link href=\"{}\" className=\"inline-flex items-center justify-center bg-white hover:bg-slate-100 text-slate-900 border border-slate-300 font-semibold px-6 py-3 rounded-xl transition\">{}</Link>\n          </div>\n        </div>\n        <div className=\"bg-white rounded-2xl border border-slate-200 shadow-lg p-6 space-y-4\">\n          <div className=\"flex items-center justify-between border-b border-slate-100 pb-3\">\n            <span className=\"font-semibold\">Operational Snapshot</span>\n            <span className=\"text-xs font-semibold text-emerald-700 bg-emerald-50 px-2.5 py-0.5 rounded-full\">99.9% Active</span>\n          </div>\n          <div className=\"grid grid-cols-3 gap-4\">\n            <div className=\"p-3 rounded-xl bg-slate-50\"><p className=\"text-xs text-slate-500\">Readiness</p><p className=\"text-xl font-bold\">98.4%</p></div>\n            <div className=\"p-3 rounded-xl bg-slate-50\"><p className=\"text-xs text-slate-500\">Response</p><p className=\"text-xl font-bold\">24ms</p></div>\n            <div className=\"p-3 rounded-xl bg-slate-50\"><p className=\"text-xs text-slate-500\">{}</p><p className=\"text-xl font-bold\">{}</p></div>\n          </div>\n        </div>\n      </section>\n      <section className=\"max-w-4xl mx-auto px-4 py-12 space-y-4\">\n        <h2 className=\"text-2xl font-bold\">Frequently Asked Questions</h2>\n        {{FAQS.map((item, idx) => (\n          <div key={{idx}} className=\"bg-white rounded-xl border border-slate-200 p-4\">\n            <button type=\"button\" onClick={{() => setOpenFaq(openFaq === idx ? null : idx)}} className=\"w-full text-left font-semibold flex justify-between items-center\">\n              <span>{{item.q}}</span>\n              <span>{{openFaq === idx ? '−' : '+'}}</span>\n            </button>\n            {{openFaq === idx && <p className=\"mt-2 text-sm text-slate-600\">{{item.a}}</p>}}\n          </div>\n        ))}}\n      </section>\n    </div>\n  );\n}}",
                    proj_name, faq_two_q, faq_two_a, proj_name, proj_desc, secondary_cta_href, secondary_cta_label, third_card_label, third_card_val
                ),
            );
            
            debug_log_to_file(format!("[Orchestrator] Dynamic UI Flow detected: {}. Adding custom page.tsx template.", ui_flow));
            
            // Insert it into files_to_generate
            files_to_generate.push(serde_json::json!({
                "path": "src/app/page.tsx",
                "role": "logic",
                "language": "typescript",
                "description": file_desc,
                "defaultContent": default_content
            }));
        }

        let auth_proj_name = resolve_manifest_project_name(
            manifest.get("metadata").and_then(|m| m.get("name")).and_then(|n| n.as_str()).or(Some(name)),
            manifest.get("metadata").and_then(|m| m.get("description")).and_then(|d| d.as_str()).unwrap_or(project_description),
            &project_id,
        );
        if ensure_nextjs_required_auth_pages(&mut files_to_generate, &auth_proj_name) {
            debug_log_to_file("[Orchestrator] Injected mandatory App Router auth routes (/login, /register) matching auth/middleware signals.".to_string());
        }
    }

    let has_tailwind = files_to_generate.iter().any(|f| {
        if let Some(p) = f.get("path").and_then(|p| p.as_str()) {
            let p_lower = p.to_lowercase();
            p_lower.contains("tailwind") || p_lower.contains("globals.css")
        } else {
            false
        }
    }) || project_type == "nextjs";

    // Auto-include `recharts` in metamanifest when any non-Expo, non-headless-DeepTech planned file needs interactive charts / KPI viz
    if !crate::templates_expo::is_expo_project_type(&project_type) && !is_headless_deeptech {
        let needs_recharts = files_to_generate.iter().any(|f| {
            let fp = f.get("path").and_then(|p| p.as_str()).unwrap_or("");
            let fdesc = f.get("description").and_then(|d| d.as_str()).unwrap_or("");
            let frole = f.get("semanticRole").and_then(|r| r.as_str());
            let fcaps: Vec<String> = f
                .get("capabilities")
                .and_then(|c| c.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            resolve_file_semantic_profile(fp, fdesc, frole, &fcaps).needs_charts_or_kpi
        });
        if needs_recharts {
            inject_software_specs_dependencies_into_metamanifest(
                &mut metamanifest,
                &serde_json::json!({
                    "resolvedDependencies": {
                        "recharts": "^2.12.7"
                    }
                }),
            );
        }
    }

    // Sort files_to_generate by generation phase (or topological DeepTech phase when is_deeptech)
    if is_deeptech {
        files_to_generate = crate::deeptech_planner::sanitize_deeptech_planned_files(files_to_generate, &deeptech_opts);
    } else {
        files_to_generate.sort_by_key(|file_spec| {
            let file_path = file_spec.get("path").and_then(|p| p.as_str()).unwrap_or("");
            let p_lower = file_path.replace('\\', "/").to_lowercase();
            let is_app_route = crate::sanitizer::is_app_router_route_file(file_path);
            let is_api_path = p_lower.starts_with("api/") || p_lower.contains("/api/");
            let db_sub_priority = if p_lower.contains("schema.prisma") {
                0u8
            } else if p_lower.ends_with("lib/prisma.ts") || p_lower.ends_with("lib/prisma.js") {
                1u8
            } else if !is_app_route && !is_api_path && (p_lower.contains("/models/") || p_lower.starts_with("models/") || p_lower.contains("/types/") || p_lower.starts_with("types/")) {
                2u8
            } else {
                3u8
            };
            let ui_sub_priority = if p_lower.contains("components/ui/") {
                0u8
            } else if !is_app_route && (p_lower.contains("/components/") || p_lower.starts_with("components/")) {
                1u8
            } else {
                2u8
            };
            (
                get_generation_phase(file_path, &project_type),
                db_sub_priority,
                ui_sub_priority,
                file_path.to_string(),
            )
        });
    }

    if let Some(pct) = resume_base_pct {
        emit_progress(
            "generate-files",
            &format!("Resuming generation from file {}/{}...", completed_files.len() + 1, files_to_generate.len()),
            pct,
        );
    } else {
        emit_progress("generate-files", "Checking local AI engine...", 15.0);
    }

    // 2. Generation Loop
    let total_files = files_to_generate.len() as f64;

    let mut checkpoint_state = serde_json::json!({
        "taskId": task_id,
        "manifestId": manifest_id,
        "projectId": project_id,
        "name": name,
        "projectDescription": project_description,
        "projectType": project_type,
        "softwareSpecs": manifest.get("softwareSpecs").cloned().unwrap_or(serde_json::Value::Null),
        "appVersion": env!("CARGO_PKG_VERSION"),
        "modelId": model_id,
        "token": token,
        "host": host,
        "status": "generating",
        "phase": "generate-files",
        "currentFileIndex": completed_files.len(),
        "totalFiles": files_to_generate.len(),
        "filesToGenerate": files_to_generate,
        "completedFiles": completed_files,
        "updatedAt": chrono::Utc::now().to_rfc3339()
    });
    save_generation_checkpoint(&proj_dir, &checkpoint_state);

    // Initialize and write the Live Builder Guide (LBG) to disk
    let axiom_dir = proj_dir.join(".axon");
    let _ = fs::create_dir_all(&axiom_dir);
    let lbg_path = axiom_dir.join("live_builder_guide.json");
    
    if let Some(lbg_val) = manifest.get("liveBuilderGuide") {
        let mut sanitized_lbg = sanitize_live_builder_guide_contracts(lbg_val);
        if let Some(specs) = manifest.get("softwareSpecs").filter(|s| !s.is_null()) {
            if let Some(obj) = sanitized_lbg.as_object_mut() {
                obj.entry("softwareSpecs".to_string()).or_insert_with(|| specs.clone());
            }
        }
        if let Ok(lbg_content) = serde_json::to_string_pretty(&sanitized_lbg) {
            let _ = fs::write(&lbg_path, lbg_content);
        }
    } else if !lbg_path.exists() {
        // Fallback: Generate a default LBG guide locally if not sent by the Web App
        let mut default_lbg = serde_json::json!({
            "projectSpecification": {
                "stack": resolved_stack,
                "importExportStyle": "named",
                "importPathStyle": "absolute-alias",
                "typescriptStrictness": "strict-false",
                "namingConventions": {
                    "components": "PascalCase",
                    "hooks": "camelCase",
                    "routes": "kebab-case",
                    "models": "PascalCase"
                }
            },
            "sharedContracts": {
                "database": {
                    "models": {}
                },
                "api": {
                    "endpoints": {}
                },
                "hooks": {}
            },
            "generationPipeline": []
        });
        if let Some(specs) = manifest.get("softwareSpecs").filter(|s| !s.is_null()) {
            if let Some(obj) = default_lbg.as_object_mut() {
                obj.insert("softwareSpecs".to_string(), specs.clone());
            }
        }
        if let Ok(lbg_content) = serde_json::to_string_pretty(&default_lbg) {
            let _ = fs::write(&lbg_path, lbg_content);
        }
    }

    for (i, file_spec) in files_to_generate.iter().enumerate() {
        let file_path = file_spec.get("path").and_then(|p| p.as_str()).unwrap_or("unknown.txt");
        let desc = file_spec.get("description").and_then(|d| d.as_str()).unwrap_or("");
        let lang = file_spec.get("language").and_then(|l| l.as_str()).unwrap_or("txt");

        let current_progress = 25.0 + ((i as f64) / total_files) * 55.0;

        // 1. Check if STOPPED
        if task_control.stopped.load(Ordering::SeqCst) {
            debug_log_to_file(format!("[Orchestrator] Task {} stopped before file {}", task_id, file_path));
            checkpoint_state["status"] = serde_json::json!("stopped");
            checkpoint_state["phase"] = serde_json::json!("stopped");
            checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &checkpoint_state);
            let _ = project_update_status(project_id.clone(), "stopped".to_string(), serde_json::json!({}));
            emit_progress("stopped", "Generation stopped by user.", current_progress);
            unregister_task_control(&task_id, &project_id);
            return Ok(());
        }

        // 2. Check if PAUSED (GUI button or E2E Monitor UI pause flag)
        while task_control.paused.load(Ordering::SeqCst) || is_e2e_pause_active() {
            if task_control.stopped.load(Ordering::SeqCst) {
                checkpoint_state["status"] = serde_json::json!("stopped");
                checkpoint_state["phase"] = serde_json::json!("stopped");
                checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
                save_generation_checkpoint(&proj_dir, &checkpoint_state);
                let _ = project_update_status(project_id.clone(), "stopped".to_string(), serde_json::json!({}));
                emit_progress("stopped", "Generation stopped by user.", current_progress);
                unregister_task_control(&task_id, &project_id);
                return Ok(());
            }
            emit_progress("paused", &format!("Paused at file {}/{} ({})", i + 1, files_to_generate.len(), file_path), current_progress);
            tokio::select! {
                _ = task_control.notify.notified() => {},
                _ = tokio::time::sleep(std::time::Duration::from_millis(500)) => {}
            }
        }

        // 3. Check if ALREADY GENERATED (Resume / Recovery from checkpoint on disk)
        let full_disk_path = proj_dir.join(file_path);
        let mut already_on_disk = completed_files.contains(&file_path.to_string())
            && full_disk_path.exists()
            && fs::metadata(&full_disk_path).map(|m| m.len() > 0).unwrap_or(false);

        if already_on_disk {
            // Check if file was corrupted with null bytes due to sudden power loss
            if let Ok(bytes) = fs::read(&full_disk_path) {
                if bytes.is_empty() || bytes.iter().all(|&b| b == 0) {
                    debug_log_to_file(format!(
                        "[Orchestrator] Detected zero-byte NTFS corrupt file on disk: {}. Deleting and regenerating.",
                        file_path
                    ));
                    let _ = fs::remove_file(&full_disk_path);
                    already_on_disk = false;
                }
            } else {
                already_on_disk = false;
            }
        }

        if already_on_disk {
            if let Ok(c) = fs::read_to_string(&full_disk_path) {
                harvest_file_contract_to_lbg(&proj_dir, file_path, &c);
                harvest_file_to_axiom_contracts(&proj_dir, &project_id, file_path, &c, &files_to_generate);
            }
            continue;
        }

        let msg = format!("Generating {}/{} - {}", i + 1, files_to_generate.len(), file_path);
        emit_progress("generate-files", &msg, current_progress);
        emit_live_code(
            "generate-files",
            &msg,
            current_progress,
            file_path,
            desc,
            i + 1,
            files_to_generate.len(),
            0,
            "// AI analyzing context and starting code generation...",
        );

        let overrides_desc_str = if !overrides_desc.trim().is_empty() {
            format!("\nUse the following version/stack preferences if applicable:\n{}", overrides_desc)
        } else {
            "".to_string()
        };

        let pkg_db_summary = get_packages_db_summary();
        let context_ref = get_context_files_for_with_desc(file_path, desc, &proj_dir);
        let routes_ref = get_project_routes_prompt(&files_to_generate);

        let semantic_role = file_spec.get("semanticRole").and_then(|r| r.as_str());
        let file_capabilities: Vec<String> = file_spec
            .get("capabilities")
            .and_then(|c| c.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let is_control_plane_ui_file = file_path
            .replace('\\', "/")
            .to_ascii_lowercase()
            .starts_with("control-plane/");

        let mut system_prompt = if is_deeptech && !is_control_plane_ui_file {
            crate::deeptech_planner::build_deeptech_expert_system_prompt(file_path, &deeptech_opts)
        } else {
            get_expert_system_prompt_with_semantics(
                file_path,
                &project_type,
                &overrides_desc_str,
                &pkg_db_summary,
                &context_ref,
                &routes_ref,
                &proj_dir,
                desc,
                semantic_role,
                &file_capabilities,
            )
        };

        let has_auth_routes = files_to_generate.iter().any(|f| {
            f.get("path").and_then(|p| p.as_str()).map_or(false, |p| {
                let low = p.replace('\\', "/").to_lowercase();
                low.contains("api/auth/") || low.contains("api/register") || low.contains("nextauth")
            })
        });
        let is_schema_prisma = file_path.replace('\\', "/").to_lowercase().ends_with("schema.prisma");
        if is_schema_prisma {
            let api_routes_summary = extract_planned_api_routes_summary(&files_to_generate);
            if !api_routes_summary.is_empty() {
                system_prompt.push_str(&api_routes_summary);
            }
            if has_auth_routes {
                system_prompt.push_str(
                    "\nCRITICAL AUTH SCHEMA CONTRACT:\n- This project includes NextAuth / user authentication routes. You MUST declare `generator client { provider = \"prisma-client-js\" }`, `datasource db { provider = \"postgresql\"\n  url = env(\"DATABASE_URL\") }`, and `model User` (with id, email @unique, name?, emailVerified?, image?, hashedPassword?, role?, createdAt, updatedAt) inside `prisma/schema.prisma`.\n"
                );
            }
        }

        if file_path == "package.json" || file_path.ends_with("/package.json") {
            let mut pkg_extra = " IMPORTANT: When generating package.json, always use modern, stable dependency versions".to_string();
            if let Some(nextjs_v) = overrides.and_then(|o| o.get("nextjs")).and_then(|n| n.as_str()) {
                if !nextjs_v.is_empty() {
                    pkg_extra.push_str(&format!(" (specifically Next.js {} and React {})", nextjs_v, overrides.and_then(|o| o.get("react")).and_then(|r| r.as_str()).unwrap_or("18")));
                }
            }
            pkg_extra.push_str(". Do NOT use outdated versions.");
            system_prompt.push_str(&pkg_extra);
        }
        let ui_elements_block = file_spec
            .get("uiElements")
            .and_then(|u| u.as_array())
            .map(|arr| {
                let items: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.trim()).filter(|s| !s.is_empty()))
                    .take(10)
                    .map(|s| format!("- {}", s))
                    .collect();
                if items.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\n\nPlanned Interactive UI Elements (implement EVERY item richly and cohesively with real interactive state — ZERO TODO/placeholder comments):\n{}",
                        items.join("\n")
                    )
                }
            })
            .unwrap_or_default();

        let assigned_features_block =
            format_assigned_features_for_file(&feature_ledger, file_path, file_spec);

        let scoped_contract_block = if is_deeptech && !is_control_plane_ui_file {
            crate::deeptech_planner::format_scoped_contract_for_file(&proj_dir, file_path, file_spec, 2200)
        } else {
            String::new()
        };

        let user_prompt = if project_description.is_empty() {
            format!(
                "Project: {}\nGenerate {} code for file: {}\n\nDescription: {}{}{}{}",
                name, lang, file_path, desc, assigned_features_block, ui_elements_block, scoped_contract_block
            )
        } else {
            format!(
                "Project: {} ({})\nGenerate {} code for file: {}\n\nFile Specification: {}{}{}{}\n\nIMPORTANT: Ensure all UI text, interactive controls, domain entities, metrics, and business logic reflect the Project description above rather than generic placeholders.",
                name, project_description, lang, file_path, desc, assigned_features_block, ui_elements_block, scoped_contract_block
            )
        };

        let mut processed_content = String::new();
        let mut file_gen_success = false;
        let mut attempts = 0;
        let max_attempts = 3;
        let file_started = std::time::Instant::now();
        let mut was_deterministic = false;
        let mut last_prompt_tokens_est: usize = 0;
        let mut last_output_tokens: usize = 0;
        let mut extra_prompt_tokens: usize = 0;
        let mut extra_output_tokens: usize = 0;
        let mut had_loop_or_stall = false;
        let mut last_validation_err: Option<String> = None;

        // Deterministic templates (DeepTech workspace infra + standard infra/schema contracts) bypass the LLM entirely.
        if is_deeptech {
            if let Some(dt_det) = crate::templates_deeptech::render_deeptech_deterministic_file(&proj_dir, &deeptech_opts, file_path) {
                was_deterministic = true;
                processed_content = dt_det;
                file_gen_success = true;
                attempts = max_attempts;
                crate::templates::record_deterministic_file(&proj_dir, file_path);
                debug_log_to_file(format!("[DeepTech Template] Deterministic file written without LLM: {}", file_path));
            }
        }
        if !was_deterministic {
            if let Some(det) = crate::templates::render_deterministic_file(&proj_dir, &project_type, file_path, desc) {
                was_deterministic = true;
                for (side_path, side_content) in &det.side_files {
                    let side_full = proj_dir.join(side_path);
                    if let Some(parent) = side_full.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&side_full, side_content);
                    crate::templates::record_deterministic_file(&proj_dir, side_path);
                }
                processed_content = post_process_generated_file(file_path, &det.content, &metamanifest, has_tailwind);
                file_gen_success = true;
                attempts = max_attempts;
                crate::templates::record_deterministic_file(&proj_dir, file_path);
                debug_log_to_file(format!("[Template] Deterministic file written without LLM: {}", file_path));
            }
        }

        let monolithic_prompt_tokens_est = (system_prompt.len() + user_prompt.len()) / 4;
        let is_expo_proj = crate::templates_expo::is_expo_project_dir(&proj_dir)
            || crate::templates_expo::is_expo_project_type(&project_type.to_lowercase());
        let scoped_passes = if was_deterministic || (is_deeptech && !is_control_plane_ui_file) {
            0usize
        } else {
            select_scoped_generation_passes(file_path, monolithic_prompt_tokens_est, is_expo_proj)
        };
        let mut peak_pass_prompt_tokens: usize = monolithic_prompt_tokens_est;
        let mut base_user_prompt = user_prompt.clone();

        // Horizontal 2-3-Pass Scoped 7B Decomposition:
        // Instead of feeding a 5k-7.2k token monolithic prompt into a 7B model (context rot zone),
        // split heavy UI pages/components into narrow orthogonal micro-passes, each <= 2.6k tokens.
        if !was_deterministic && scoped_passes >= 2 {
            let norm_fp = file_path.replace('\\', "/").to_lowercase();
            let is_dashboard_overview = norm_fp.ends_with("/dashboard/page.tsx") || norm_fp.ends_with("/dashboard/page.jsx");
            let (slug_for_roles, prisma_roles) = if is_dashboard_overview {
                crate::sanitizer::get_project_role_meta(&proj_dir)
            } else {
                (String::new(), Vec::new())
            };
            let role_hint = if is_dashboard_overview && prisma_roles.len() >= 2 {
                format!(
                    "\nMulti-Role Requirement: Support interactive role tabs for [{}] using `useState` + `useEffect` listening to `'axon-role-change'` and `localStorage` key `'axon_active_role_{}'` (never read localStorage during render), with distinct KPIs/panels per role.",
                    prisma_roles.join(", "),
                    slug_for_roles
                )
            } else {
                String::new()
            };

            let short_desc: String = project_description.chars().take(280).collect();

            // PASS 1: Architect / Frame (Layout sections, state & actions — NO schema/LBG bloat)
            emit_progress(
                "generate-files",
                &format!("Scoped {}-pass (1/{} Architect Frame) - {}", scoped_passes, scoped_passes, file_path),
                current_progress,
            );
            let p1_sys = "You are a concise Frontend UI Architect. Given a page or component specification, output a compact plain-text Blueprint (<= 22 lines) listing: 1) Layout sections & visual hierarchy, 2) React state variables, 3) Interactive actions/filters/forms, 4) Role tabs (if dashboard). Output ONLY the concise blueprint, NO TypeScript/JSX code.";
            let p1_user = format!(
                "Project: {} ({})\nTarget File: {}\nSpecification: {}{}{}{}",
                name, short_desc, file_path, desc, assigned_features_block, ui_elements_block, role_hint
            );
            let p1_in_tok = (p1_sys.len() + p1_user.len()) / 4;
            peak_pass_prompt_tokens = p1_in_tok;
            let blueprint = match call_ollama_scoped_step(&client, &model_id, p1_sys, &p1_user, 0.2, 650).await {
                Some((bp, out_tok)) if !bp.trim().is_empty() => {
                    extra_prompt_tokens += p1_in_tok;
                    extra_output_tokens += out_tok;
                    bp.chars().take(1600).collect::<String>()
                }
                _ => format!("Sections: header, KPI summary, main interactive list/cards/form for {}.", desc),
            };

            let contracts_slice = build_scoped_contracts_slice(&proj_dir, file_path, desc, &routes_ref, 2600);

            // PASS 2 (for 3-pass pages): Integration / Contracts & Wiring (imports, APIs, types)
            let wiring_or_contracts = if scoped_passes == 3 {
                emit_progress(
                    "generate-files",
                    &format!("Scoped 3-pass (2/3 Contracts & Wiring) - {}", file_path),
                    current_progress,
                );
                let p2_sys = "You are a TypeScript Integration Engineer. Given a UI Blueprint and scoped project contracts, output a compact Wiring Spec (<= 28 lines): exact ES imports (next/link, react, recharts if needed, lucide-react, @/types, @/hooks/*), exact API endpoints (`fetch('/api/...')`) with JSON fields, exact Link hrefs, and mock item shape. Rules: NEVER import '@prisma/client' or '@/lib/prisma' in client UI; use plain string literals for union statuses (never TypeName.MEMBER). Output ONLY the concise wiring spec.";
                let p2_user = format!(
                    "Target File: {}\n\nBlueprint:\n{}\n\nScoped Project Contracts:\n{}",
                    file_path, blueprint, contracts_slice
                );
                let p2_in_tok = (p2_sys.len() + p2_user.len()) / 4;
                peak_pass_prompt_tokens = peak_pass_prompt_tokens.max(p2_in_tok);
                match call_ollama_scoped_step(&client, &model_id, p2_sys, &p2_user, 0.15, 750).await {
                    Some((ws, out_tok)) if !ws.trim().is_empty() => {
                        extra_prompt_tokens += p2_in_tok;
                        extra_output_tokens += out_tok;
                        format!("Verified Wiring Spec (follow these exact imports, APIs & routes):\n{}", ws.chars().take(2000).collect::<String>())
                    }
                    _ => format!("Scoped Project Contracts:\n{}", contracts_slice),
                }
            } else {
                format!("Scoped Project Contracts:\n{}", contracts_slice)
            };

            // FINAL PASS (Coder): Focused implementation inside Safe 7B token zone
            emit_progress(
                "generate-files",
                &format!("Scoped {}-pass ({}/{} Focused Coder) - {}", scoped_passes, scoped_passes, scoped_passes, file_path),
                current_progress,
            );
            system_prompt = format!(
                "You are a Senior Next.js 14 & React 18 TypeScript UI Engineer. Output ONLY one complete, syntactically balanced `.tsx` file wrapped in a markdown code block. No prose.\n\n\
                 FOCUSED CODER RULES:\n\
                 - Start with `\"use client\";` and export a clean default React component (plus matching named export if component).\n\
                 - ZERO PLACEHOLDERS & COMPLETE JSX: Never write `{{/* ... here */}}`, `TODO`, or truncated tags. Every `<div>`, `<section>`, `<form>`, `<ResponsiveContainer>` MUST be properly closed and balanced.\n\
                 - CLIENT BOUNDARY: Never import `@prisma/client`, `@/lib/prisma`, or uninstalled UI packages (`@mui/*`, `@chakra-ui/*`, `@radix-ui/*`). Import shared types from `@/types` and use plain string literals for statuses.\n\
                 - NO DUPLICATE CHROME: Never render a site-wide `<Navbar />` or `<Footer />` (RootLayout already mounts them).\n\
                 - LIVE DATA + REALISTIC MOCKS: Initialize `useState` with 4-6 realistic domain items and fetch live API data in `useEffect` with `Array.isArray(...)` safe fallback. All buttons/forms/filters must work with live state.\n\
                 - CLEAN TAILWIND UX: Responsive layout (`max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 py-6 space-y-6`), high-contrast text/cards (`rounded-xl border shadow-sm`), clear empty/loading states.{}\n",
                role_hint
            );
            base_user_prompt = format!(
                "Project: {}\nTarget File: {}\n\nArchitect Blueprint:\n{}\n\n{}\n\nWrite the complete, clean, balanced TypeScript React implementation for `{}` now.",
                name, file_path, blueprint, wiring_or_contracts, file_path
            );
            let coder_in_tok = (system_prompt.len() + base_user_prompt.len()) / 4;
            peak_pass_prompt_tokens = peak_pass_prompt_tokens.max(coder_in_tok);
            debug_log_to_file(format!(
                "[Scoped Multi-Pass] {} decomposed into {}-pass (monolithic={} tok -> peak_pass={} tok, coder={} tok)",
                file_path, scoped_passes, monolithic_prompt_tokens_est, peak_pass_prompt_tokens, coder_in_tok
            ));
        }

        let mut current_user_prompt = base_user_prompt.clone();

        while attempts < max_attempts && !file_gen_success {
            attempts += 1;
            last_prompt_tokens_est = (system_prompt.len() + current_user_prompt.len()) / 4;
            if scoped_passes >= 2 {
                peak_pass_prompt_tokens = peak_pass_prompt_tokens.max(last_prompt_tokens_est);
            } else {
                peak_pass_prompt_tokens = last_prompt_tokens_est;
            }
            last_output_tokens = 0;
            if attempts > 1 {
                debug_log_to_file(format!(
                    "[Orchestrator] Retrying file generation for {} (Attempt {}/{})",
                    file_path, attempts, max_attempts
                ));
                emit_progress(
                    "generate-files",
                    &format!("Retrying {}/{} (attempt {}/{}) - {}", i + 1, files_to_generate.len(), attempts, max_attempts, file_path),
                    current_progress
                );
            }

            let gen_opts = if attempts > 1 {
                build_ollama_options_with_penalty(&model_id, 0.38, Some(4096), 1.22)
            } else {
                build_ollama_options(&model_id, 0.3, Some(4096))
            };
            let ollama_req = serde_json::json!({
                "model": model_id.clone(), 
                "messages": [
                    { "role": "system", "content": &system_prompt },
                    { "role": "user", "content": &current_user_prompt }
                ],
                "stream": true,
                "options": gen_opts
            });

            let req_fut = client.post("http://127.0.0.1:11434/api/chat")
                .json(&ollama_req)
                .send();

            // 180-second connection timeout for local LLMs with CPU offload
            let resp_res = tokio::time::timeout(std::time::Duration::from_secs(180), req_fut).await;

            let mut resp = match resp_res {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    debug_log_to_file(format!("[Orchestrator] Connection error for {} (Attempt {}): {}", file_path, attempts, e));
                    let _ = ollama_start_server().await;
                    continue;
                }
                Err(_) => {
                    debug_log_to_file(format!("[Orchestrator] Connection timeout for {} (Attempt {})", file_path, attempts));
                    continue;
                }
            };

            if !resp.status().is_success() {
                debug_log_to_file(format!("[Orchestrator] Ollama status error {} for {} (Attempt {})", resp.status(), file_path, attempts));
                continue;
            }

            let mut full_content = String::new();
            let mut token_count = 0;
            let mut loop_detected = false;
            let mut stream_stalled = false;

            loop {
                while task_control.paused.load(Ordering::SeqCst) || is_e2e_pause_active() {
                    if task_control.stopped.load(Ordering::SeqCst) {
                        loop_detected = true;
                        break;
                    }
                    let preview = extract_live_code_preview(&full_content);
                    let sub_progress = current_progress + ((token_count as f64 / 600.0).min(0.9) * (55.0 / total_files.max(1.0)));
                    emit_live_code(
                        "paused",
                        &format!("Generation paused at file {}/{} ({} tokens)", i + 1, files_to_generate.len(), token_count),
                        sub_progress,
                        file_path,
                        desc,
                        i + 1,
                        files_to_generate.len(),
                        token_count,
                        &preview,
                    );
                    tokio::select! {
                        _ = task_control.notify.notified() => {},
                        _ = tokio::time::sleep(std::time::Duration::from_millis(400)) => {}
                    }
                }
                if task_control.stopped.load(Ordering::SeqCst) {
                    debug_log_to_file(format!("[Orchestrator] Task {} stopped during chunk generation for {}", task_id, file_path));
                    loop_detected = true;
                    break;
                }

                let chunk_fut = resp.chunk();
                // 60-second timeout per streaming chunk
                let chunk_res = tokio::time::timeout(std::time::Duration::from_secs(60), chunk_fut).await;

                let chunk = match chunk_res {
                    Ok(Ok(Some(c))) => c,
                    Ok(Ok(None)) => break, // normal end of stream
                    Ok(Err(e)) => {
                        debug_log_to_file(format!("[Orchestrator] Chunk read error for {} (Attempt {}): {}", file_path, attempts, e));
                        stream_stalled = true;
                        break;
                    }
                    Err(_) => {
                        debug_log_to_file(format!("[Orchestrator] Streaming chunk timeout for {} (Attempt {})", file_path, attempts));
                        stream_stalled = true;
                        break;
                    }
                };

                if let Ok(str_chunk) = std::str::from_utf8(&chunk) {
                    for line in str_chunk.lines() {
                        if line.is_empty() { continue; }
                        if let Ok(parsed) = serde_json::from_str::<Value>(line) {
                            if let Some(content) = parsed.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_str()) {
                                full_content.push_str(content);
                                token_count += 1;

                                if token_count == 1 || token_count % 8 == 0 {
                                    let preview = extract_live_code_preview(&full_content);
                                    let sub_progress = current_progress + ((token_count as f64 / 600.0).min(0.9) * (55.0 / total_files.max(1.0)));
                                    emit_live_code(
                                        "generate-files",
                                        &format!("AI typing {}... ({} tokens)", file_path, token_count),
                                        sub_progress,
                                        file_path,
                                        desc,
                                        i + 1,
                                        files_to_generate.len(),
                                        token_count,
                                        &preview,
                                    );
                                }
                                if token_count % 100 == 0 {
                                    debug_log_to_file(format!(
                                        "[Orchestrator Progress] AI typing {} ({}/{}): {} tokens",
                                        file_path, i + 1, files_to_generate.len(), token_count
                                    ));
                                }

                                // Detect repetition loop only after 100 tokens every 30 tokens to avoid early false positives
                                if token_count >= 100 && token_count % 30 == 0 && detect_infinite_loop(&full_content) {
                                    debug_log_to_file(format!(
                                        "[Orchestrator] Infinite loop detected for {} (Attempt {}/{} at token {})!",
                                        file_path, attempts, max_attempts, token_count
                                    ));
                                    loop_detected = true;
                                    break;
                                }
                            }
                        }
                    }
                }

                if task_control.stopped.load(Ordering::SeqCst) {
                    debug_log_to_file(format!("[Orchestrator] Task {} stopped during chunk generation for {}", task_id, file_path));
                    loop_detected = true;
                    break;
                }
                if loop_detected {
                    break;
                }
            }

            last_output_tokens = token_count;
            if loop_detected || stream_stalled {
                had_loop_or_stall = true;
                continue;
            }

            // Clean markdown backticks
            let cleaned = extract_code_content(&full_content);
            let pre_processed = if is_schema_prisma && has_auth_routes {
                crate::sanitizer::ensure_prisma_user_model_if_missing(&cleaned)
            } else {
                cleaned
            };
            processed_content = post_process_generated_file(file_path, &pre_processed, &metamanifest, has_tailwind);
            if is_deeptech && !is_control_plane_ui_file {
                let low_dt = file_path.replace('\\', "/").to_ascii_lowercase();
                if low_dt.ends_with(".rs") {
                    processed_content = crate::deeptech_validator::sanitize_deeptech_rust_file(file_path, &processed_content);
                } else if low_dt.ends_with(".py") {
                    processed_content = crate::deeptech_validator::sanitize_deeptech_python_file(file_path, &processed_content);
                } else if low_dt.ends_with(".json") && low_dt.starts_with("spec/") {
                    processed_content = crate::deeptech_validator::sanitize_deeptech_json_file(file_path, &processed_content);
                }
            }
            processed_content = crate::sanitizer::reconcile_server_prisma_enum_usage(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_server_prisma_includes(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_server_prisma_create_fks(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_prisma_nonunique_upsert(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_server_prisma_api_collection_delegate(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_client_prisma_enum_mocks(&proj_dir, file_path, &processed_content);
            processed_content = crate::sanitizer::reconcile_client_prisma_jsx_rendering(&proj_dir, file_path, &processed_content);
            
            // Run project-aware validation agent
            match validate_file_with_project_context(&proj_dir, file_path, &processed_content, &model_id).await {
                Ok(()) => {
                    file_gen_success = true;
                }
                Err(validation_error) => {
                    last_validation_err = Some(validation_error.chars().take(160).collect());
                    debug_log_to_file(format!(
                        "[Validator] Validation failed for {} (Attempt {}/{}): {}. Retrying with feedback.",
                        file_path, attempts, max_attempts, validation_error
                    ));
                    if attempts < max_attempts {
                        current_user_prompt = format!(
                            "{}\n\nIMPORTANT: The previous attempt failed validation with the following error:\n{}\nPlease correct this error in your new implementation.",
                            base_user_prompt, validation_error
                        );
                        file_gen_success = false;
                    } else if validation_error.contains("Invalid Prisma delegate") {
                        debug_log_to_file(format!(
                            "[Validator] Max attempts reached for {} with invalid Prisma delegate; replacing with safe compiling API fallback.",
                            file_path
                        ));
                        processed_content.clear();
                        file_gen_success = false;
                    } else if crate::ast_engine::detect_truncated_or_degenerate_ts_js(file_path, &processed_content).is_some() {
                        debug_log_to_file(format!(
                            "[Validator] Max attempts reached for {} and output remains degenerate/truncated. Falling back to safe stub.",
                            file_path
                        ));
                        processed_content.clear();
                        file_gen_success = false;
                    } else {
                        // Accept anyway to avoid blockages
                        file_gen_success = true;
                    }
                }
            }
        }

        if !file_gen_success {
            if !processed_content.trim().is_empty() {
                debug_log_to_file(format!(
                    "[Orchestrator] Warning: Max attempts reached for {}. Using partially processed content to avoid blocking pipeline.",
                    file_path
                ));
            } else {
                debug_log_to_file(format!(
                    "[Orchestrator] Warning: Max attempts reached for {}. Generating safe fallback stub to avoid blocking pipeline.",
                    file_path
                ));
                let fallback = get_safe_fallback_content(file_path, lang, desc);
                processed_content = post_process_generated_file(file_path, &fallback, &metamanifest, has_tailwind);
            }
        }

        // 3. Save File
        let full_disk_path = proj_dir.join(file_path);
        if let Some(parent) = full_disk_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&full_disk_path, &processed_content);
        harvest_file_contract_to_lbg(&proj_dir, file_path, &processed_content);
        harvest_file_to_axiom_contracts(&proj_dir, &project_id, file_path, &processed_content, &files_to_generate);

        let effective_prompt_peak = if was_deterministic { 0 } else { peak_pass_prompt_tokens };
        let zone = if was_deterministic {
            "deterministic"
        } else {
            classify_llm_abstraction_zone(
                effective_prompt_peak,
                last_output_tokens,
                attempts,
                file_gen_success,
                had_loop_or_stall,
            )
        };
        record_project_llm_zone(&proj_dir, zone);

        if std::env::var("AXON_E2E_HEADLESS").ok().as_deref() == Some("1") {
            let strategy = if was_deterministic {
                "deterministic"
            } else if scoped_passes == 3 {
                "3-pass-scoped"
            } else if scoped_passes == 2 {
                "2-pass-scoped"
            } else {
                "single-pass"
            };
            println!(
                "__AXON_LLM_METRIC__:{}",
                serde_json::json!({
                    "file": file_path,
                    "mode": if was_deterministic { "deterministic" } else { "llm" },
                    "strategy": strategy,
                    "passes": if was_deterministic { 0 } else { scoped_passes.max(1) },
                    "model": model_id,
                    "attempt": if was_deterministic { 0 } else { attempts },
                    "promptTokensEst": effective_prompt_peak,
                    "monolithicPromptTokensEst": if was_deterministic { 0 } else { monolithic_prompt_tokens_est },
                    "cumulativePromptTokens": if was_deterministic { 0 } else { extra_prompt_tokens + last_prompt_tokens_est },
                    "outputTokens": if was_deterministic { 0 } else { extra_output_tokens + last_output_tokens },
                    "totalTokens": if was_deterministic { 0 } else { extra_prompt_tokens + last_prompt_tokens_est + extra_output_tokens + last_output_tokens },
                    "zone": zone,
                    "passedFirstTry": was_deterministic || (attempts == 1 && file_gen_success),
                    "validationError": last_validation_err,
                    "durationMs": file_started.elapsed().as_millis() as u64
                })
            );
        }

        // Emit final live code preview with completed, fully processed code
        let preview = extract_live_code_preview(&processed_content);
        emit_live_code(
            "generate-files",
            &format!("Completed {}/{} - {}", i + 1, files_to_generate.len(), file_path),
            current_progress,
            file_path,
            desc,
            i + 1,
            files_to_generate.len(),
            processed_content.len() / 4,
            &preview,
        );

        // Update completed files and persist checkpoint immediately
        if !completed_files.contains(&file_path.to_string()) {
            completed_files.push(file_path.to_string());
        }
        checkpoint_state["completedFiles"] = serde_json::json!(completed_files);
        checkpoint_state["currentFileIndex"] = serde_json::json!(i + 1);
        checkpoint_state["currentFilePath"] = serde_json::json!(file_path);
        checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
        save_generation_checkpoint(&proj_dir, &checkpoint_state);
        sync_live_builder_guide_pipeline_status(&proj_dir, &completed_files, false);
    }

    // Check if stopped before post-processing
    if task_control.stopped.load(Ordering::SeqCst) {
        checkpoint_state["status"] = serde_json::json!("stopped");
        checkpoint_state["phase"] = serde_json::json!("stopped");
        checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
        save_generation_checkpoint(&proj_dir, &checkpoint_state);
        let _ = project_update_status(project_id.clone(), "stopped".to_string(), serde_json::json!({}));
        emit_progress("stopped", "Generation stopped by user.", 75.0);
        unregister_task_control(&task_id, &project_id);
        return Ok(());
    }

    let mut npm_install_ok = true;
    let mut prisma_heal_err: Option<String> = None;
    let is_expo = crate::templates_expo::is_expo_project_type(&project_type)
        || crate::templates_expo::is_expo_project_dir(&proj_dir);
    let mut heal_warnings: Vec<String> = Vec::new();
    let mut auto_test_warnings: Vec<String> = Vec::new();

    if is_deeptech {
        crate::templates_deeptech::ensure_deeptech_scaffold(&proj_dir, &deeptech_opts);
        let reconciled = crate::templates_deeptech::reconcile_deeptech_runtime_modules(&proj_dir);
        if reconciled > 0 {
            debug_log_to_file(format!("[DeepTech] Reconciled {} module(s) into runtime/src/lib.rs.", reconciled));
        }
    }

    if !is_headless_deeptech {
        // Setup local PostgreSQL database if project uses Prisma
        let has_prisma = proj_dir.join("prisma/schema.prisma").exists() || proj_dir.join("schema.prisma").exists();
        if has_prisma {
            emit_progress("install-deps", "Checking database setup...", 74.0);
            let mut db_name: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                .collect();
            while db_name.contains("__") {
                db_name = db_name.replace("__", "_");
            }
            db_name = db_name.trim_matches('_').chars().take(48).collect();
            if db_name.is_empty() || !db_name.chars().next().map_or(false, |c| c.is_ascii_alphabetic()) {
                db_name = format!("axiom_{}", db_name.trim_start_matches('_'));
                if db_name == "axiom_" {
                    db_name = "axiom_db".to_string();
                }
            }

            #[cfg(target_os = "windows")]
            {
                emit_progress("install-deps", "Configuring local PostgreSQL database...", 74.2);
                match setup_local_postgres(&proj_dir, &db_name).await {
                    Ok(db_url) => {
                        update_env_database_url(&proj_dir, &db_url);
                        emit_progress("install-deps", "Local PostgreSQL database configured successfully.", 74.8);
                    }
                    Err(err) => {
                        match fallback_to_sqlite(&proj_dir) {
                            Ok(()) => {
                                emit_progress("install-deps", &format!("PostgreSQL setup failed: {}. Falling back to SQLite...", err), 74.5);
                            }
                            Err(fb_err) => {
                                emit_progress("install-deps", &format!("PostgreSQL setup warning: {}. SQLite fallback skipped ({})", err, fb_err), 74.5);
                            }
                        }
                    }
                }
            }

            #[cfg(not(target_os = "windows"))]
            {
                emit_progress("install-deps", "Non-Windows environment detected. Using local SQLite database fallback.", 74.5);
                let _ = fallback_to_sqlite(&proj_dir);
            }
        }

        // Ensure theme file, typed JS promotion, global @/types sync, UI primitives & directory barrels exist BEFORE local import repair scans missing modules
        ensure_theme_file_exists(&proj_dir);
        crate::ast_engine::promote_typed_js_files_to_ts_in_project(&proj_dir);
        crate::sanitizer::synchronize_global_types_and_dedup_api(&proj_dir);
        crate::sanitizer::ensure_ui_primitives_reconciled(&proj_dir);
        ensure_directory_barrel_files(&proj_dir);

        // Resolve any broken local imports in generated JS/TS code
        repair_broken_imports(&proj_dir, &model_id).await;

        // Auto-synthesize missing App Router `/api/*` handlers referenced by client/hook `fetch()` or `axios.*()` calls
        if !crate::templates_expo::is_expo_project_type(&project_type)
            && !crate::templates_expo::is_expo_project_dir(&proj_dir)
        {
            crate::self_healing::synthesize_missing_api_routes_in_project(&proj_dir);
        }

        // Repair package.json dependencies based on actual source code imports
        if !is_headless_deeptech
            && resolved_platform.eq_ignore_ascii_case("web")
            && crate::super_admin_os::is_super_admin_os_enabled(&proj_dir)
        {
            let _ = crate::super_admin_os::ensure_super_admin_os(&proj_dir, false);
        }

        repair_package_json_dependencies(&proj_dir);

        // Repair Cargo.toml dependencies if they exist
        repair_cargo_toml_dependencies(&proj_dir);

        // Repair pubspec.yaml dependencies if they exist
        repair_pubspec_yaml_dependencies(&proj_dir);

        // Persist install-deps phase before starting npm resolution
        checkpoint_state["phase"] = serde_json::json!("install-deps");
        checkpoint_state["offlineWaiting"] = serde_json::json!(false);
        if let Some(obj) = checkpoint_state.as_object_mut() {
            obj.remove("pausedReason");
        }
        checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
        save_generation_checkpoint(&proj_dir, &checkpoint_state);

        // Run npm install with automatic self-healing and version locking
        let npm_install_outcome = run_npm_install_with_auto_healing_opt(&proj_dir, window.as_ref(), "", Some(&task_id)).await;
        if npm_install_outcome == NpmInstallOutcome::OfflinePaused {
            debug_log_to_file(format!(
                "[Orchestrator] Pausing project '{}' ({}) at install-deps due to offline/network error.",
                name, project_id
            ));
            checkpoint_state["status"] = serde_json::json!("paused");
            checkpoint_state["phase"] = serde_json::json!("install-deps");
            checkpoint_state["offlineWaiting"] = serde_json::json!(true);
            checkpoint_state["pausedReason"] = serde_json::json!("offline_npm_install");
            checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &checkpoint_state);

            let _ = project_update_status(
                project_id.clone(),
                "paused".to_string(),
                serde_json::json!({
                    "offlineWaiting": true,
                    "pausedReason": "offline_npm_install"
                }),
            );

            let pause_payload = serde_json::json!({
                "taskId": task_id,
                "projectId": project_id,
                "phase": "paused",
                "status": "paused",
                "offlineWaiting": true,
                "pausedReason": "offline_npm_install",
                "message": "No internet connection — will resume installing packages once back online.",
                "progress": 75.0
            });
            if let Some(ref win) = window {
                let _ = win.app_handle().emit("task:progress", pause_payload);
            } else if std::env::var("AXON_E2E_HEADLESS").is_ok() {
                println!("__AXON_PROGRESS__:{}", pause_payload);
            }

            unregister_task_control(&task_id, &project_id);
            return Ok(());
        }
        npm_install_ok = npm_install_outcome == NpmInstallOutcome::Installed;

        if !is_expo {
            // AST Sanity Pass: Clean invalid React imports (e.g. useRouter in 'react'), hoist client directives across src/
            apply_ast_sanity_pass_to_project(&proj_dir);

            // Auto-run prisma generate & db push if Prisma schema exists in the project
            let has_prisma = proj_dir.join("prisma/schema.prisma").exists() || proj_dir.join("schema.prisma").exists();
            if has_prisma {
                if let Err(e) = heal_prisma_schema_loop_opt(&proj_dir, window.as_ref(), &model_id, "install-deps").await {
                    debug_log_to_file(format!("[Prisma Critical Error] Orchestrator schema healing failed: {}", e));
                    prisma_heal_err = Some(e);
                }

                // Run prisma db push to synchronize the database schema (with local-only --force-reset retry on stale schema conflicts)
                emit_progress("install-deps", "Syncing database schema...", 79.0);
                let run_sync_push = |force_reset: bool, skip_generate: bool| -> Option<std::process::Output> {
                    let (prog, args) = crate::templates::prisma_push_command_spec(&proj_dir, force_reset, skip_generate);
                    let mut cmd = std::process::Command::new(&prog);
                    cmd.args(&args).current_dir(&proj_dir);
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
                    }
                    cmd.output().ok()
                };

                if let Some(out) = run_sync_push(false, false) {
                    if !out.status.success() {
                        let combined = format!(
                            "{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                        if crate::templates::is_local_database_url(&proj_dir)
                            && crate::templates::prisma_push_needs_force_reset(&combined)
                        {
                            debug_log_to_file("[Prisma Sync] Local schema conflict detected — retrying db push with --force-reset".to_string());
                            if let Some(reset_out) = run_sync_push(true, true) {
                                if reset_out.status.success() {
                                    debug_log_to_file("[Prisma Sync] Local DB reset succeeded".to_string());
                                } else {
                                    debug_log_to_file(format!(
                                        "[Prisma Sync Warning] Local reset retry failed: {}",
                                        String::from_utf8_lossy(&reset_out.stderr)
                                    ));
                                }
                            }
                        } else {
                            debug_log_to_file(format!(
                                "[Prisma Sync Warning] db push failed: {}",
                                String::from_utf8_lossy(&out.stderr)
                            ));
                        }
                    }
                }

                if crate::templates::ensure_deterministic_prisma_seed(&proj_dir) {
                    if let Err(e) = crate::templates::run_prisma_seed_if_present(&proj_dir) {
                        debug_log_to_file(format!("[Prisma Seed Warning] {}", e));
                    }
                }
            }

            // Ensure barrel index.ts files exist and normalize route links BEFORE pre-build hygiene & compiler healing
            ensure_directory_barrel_files(&proj_dir);
            let pre_routes = get_project_routes_from_dir(&proj_dir);
            let pre_routes_list: Vec<String> = pre_routes.into_iter().map(|(r, _)| r).collect();
            if !pre_routes_list.is_empty() {
                normalize_project_route_links(&proj_dir, &pre_routes_list);
            }
        }

        // Ensure Tauri v2 deterministic scaffold + command registration BEFORE hygiene & compile checks
        // Install any packages added during compiler healing (e.g. dayjs, date-fns) before auto-testing
        crate::packages::install_missing_declared_dependencies(&proj_dir);

        if crate::templates_tauri::is_tauri_project_type(&project_type)
            || crate::templates_tauri::is_tauri_project_dir(&proj_dir)
        {
            crate::templates_tauri::ensure_tauri_v2_scaffold(&proj_dir, name);
            crate::templates_tauri::reconcile_tauri_commands_in_project(&proj_dir);
        }

        // Run pre-build hygiene pass (tsconfig, package.json, bare imports, CSS dedup, UI primitives, App Router route exports)
        emit_progress("compile-check", "Running static hygiene & contract validation...", 80.0);
        crate::self_healing::run_hygiene_pass_on_project(&proj_dir);

        // Refresh structural graphs & cross-file contracts BEFORE compiler self-healing so healer gets complete disk state
        if let Err(e) = generate_axiom_map(&proj_dir) {
            debug_log_to_file(format!("[Axiom Map] Error creating pre-heal axon-map.json: {}", e));
        }
        generate_project_metadata(&proj_dir, &project_id, &files_to_generate);
        generate_axiom_features_json(&proj_dir, name, &files_to_generate);
        reconcile_feature_ledger_with_files(&mut feature_ledger, &files_to_generate, Some(&proj_dir));
        save_feature_ledger(&proj_dir, &feature_ledger);
        refresh_axiom_contracts_for_project(&proj_dir, &project_id, &files_to_generate);

        // Run self-healing compiler loop to automatically correct any compilation or syntax errors
        let progress_ctx = window.as_ref().map(|w| (w, task_id.as_str(), project_id.as_str()));
        heal_warnings.extend(
            perform_self_healing_loop(
                &proj_dir,
                &model_id,
                &files_to_generate,
                progress_ctx,
            )
            .await,
        );

        // Install any packages added during compiler healing (e.g. dayjs, date-fns) before auto-testing
        crate::packages::install_missing_declared_dependencies(&proj_dir);

        if crate::templates_tauri::is_tauri_project_type(&project_type)
            || crate::templates_tauri::is_tauri_project_dir(&proj_dir)
        {
            let cargo_warnings = crate::self_healing::run_tauri_cargo_check_and_heal(&proj_dir, &model_id).await;
            heal_warnings.extend(cargo_warnings);
        }

        // Run automated post-generation static, import, hook, and Prisma checks
        emit_progress("auto-testing", if is_expo { "Verifying Expo routes and React Native syntax..." } else { "Verifying routes, imports, and Prisma schema..." }, 97.0);
        auto_test_warnings = crate::self_healing::run_generation_auto_test_suite_opt(&proj_dir, window.as_ref(), &model_id).await;

        // Refresh route links and write final up-to-date project graphs & contracts after healing
        if !is_expo {
            let post_routes = get_project_routes_from_dir(&proj_dir);
            let post_routes_list: Vec<String> = post_routes.into_iter().map(|(r, _)| r).collect();
            if !post_routes_list.is_empty() {
                normalize_project_route_links(&proj_dir, &post_routes_list);
            }
        }
    } else {
        emit_progress("compile-check", "Headless DeepTech mode — skipping Node.js/Prisma build checks.", 84.0);
    }

    if is_deeptech {
        emit_progress("auto-testing", "Running DeepTech multi-toolchain verification (Spec + Rust + Python)...", 92.0);
        let dt_summary = crate::deeptech_healer::run_deeptech_verification_suite(&proj_dir, &deeptech_opts, &model_id).await;
        debug_log_to_file(format!(
            "[DeepTech Verify] spec_ok={} ({} files) | rust_compiled={} ({} passed, {} failed) | python_syntax_ok={} degraded={} pytest_ok={:?}",
            dt_summary.spec_parity.ok,
            dt_summary.spec_parity.spec_files_checked,
            dt_summary.rust.compiled,
            dt_summary.rust.tests_passed,
            dt_summary.rust.tests_failed,
            dt_summary.python.syntax_ok,
            dt_summary.python.degraded_mode,
            dt_summary.python.pytest_ok
        ));
        heal_warnings.extend(dt_summary.all_warnings);
    }

    if let Err(e) = generate_axiom_map(&proj_dir) {
        debug_log_to_file(format!("[Axiom Map] Error creating axon-map.json: {}", e));
    }
    generate_project_metadata(&proj_dir, &project_id, &files_to_generate);
    generate_axiom_features_json(&proj_dir, name, &files_to_generate);
    reconcile_feature_ledger_with_files(&mut feature_ledger, &files_to_generate, Some(&proj_dir));
    save_feature_ledger(&proj_dir, &feature_ledger);
    refresh_axiom_contracts_for_project(&proj_dir, &project_id, &files_to_generate);

    // Assemble honest completion warnings BEFORE persisting final state and emitting completion event
    let mut completion_warnings: Vec<String> = Vec::new();
    if !npm_install_ok && proj_dir.join("package.json").exists() {
        completion_warnings.push("npm install failed (check logs)".to_string());
    }
    if let Some(ref p_err) = prisma_heal_err {
        completion_warnings.push(format!("Prisma validation/generation failed ({})", p_err));
    }
    for w in &heal_warnings {
        if !completion_warnings.iter().any(|cw| cw == w || cw.contains(w)) {
            completion_warnings.push(w.clone());
        }
    }
    for w in &auto_test_warnings {
        if !completion_warnings.iter().any(|cw| cw.contains(w)) {
            completion_warnings.push(w.clone());
        }
    }
    let has_warnings = !completion_warnings.is_empty();

    if !is_headless_deeptech {
        // 3.9 Ensure crisp default Brand Logo + Favicon + OG assets and Zero-Config Redis/Upstash cache utility
        crate::brand_logo::ensure_default_brand_assets(&proj_dir, &name, &project_description);
        crate::sanitizer::reconcile_missing_public_image_assets(&proj_dir);
        crate::cache_template::ensure_cache_infrastructure(&proj_dir);
        if resolved_platform.eq_ignore_ascii_case("web")
            && crate::super_admin_os::is_super_admin_os_enabled(&proj_dir)
        {
            let _ = crate::super_admin_os::ensure_super_admin_os(&proj_dir, false);
        }
    }

    // 4. Save Project State
    emit_progress("save-project", "Saving project files...", 99.0);

    let new_proj = serde_json::json!({
        "id": project_id,
        "name": name,
        "description": project_description,
        "projectType": project_type,
        "platform": resolved_platform,
        "status": "ready",
        "metadata": {
            "appVersion": env!("CARGO_PKG_VERSION"),
            "modelId": model_id,
            "offlineWaiting": false,
            "hasWarnings": has_warnings,
            "warnings": completion_warnings
        },
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });
    let _ = project_save(new_proj);

    checkpoint_state["status"] = serde_json::json!("completed");
    checkpoint_state["phase"] = serde_json::json!("complete");
    checkpoint_state["offlineWaiting"] = serde_json::json!(false);
    checkpoint_state["hasWarnings"] = serde_json::json!(has_warnings);
    checkpoint_state["warnings"] = serde_json::json!(completion_warnings);
    if let Some(obj) = checkpoint_state.as_object_mut() {
        obj.remove("pausedReason");
    }
    checkpoint_state["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
    save_generation_checkpoint(&proj_dir, &checkpoint_state);
    sync_live_builder_guide_pipeline_status(&proj_dir, &completed_files, true);
    unregister_task_control(&task_id, &project_id);

    let final_completion_msg = if completion_warnings.is_empty() {
        "Generation completed successfully!".to_string()
    } else {
        format!(
            "Project generated with warnings: {}.",
            completion_warnings.join("; ")
        )
    };
    debug_log_to_file(format!(
        "[Orchestrator Progress] Emit final complete - hasWarnings={}, message={}",
        has_warnings, final_completion_msg
    ));
    let final_payload = serde_json::json!({
        "taskId": task_id,
        "projectId": project_id,
        "phase": "complete",
        "status": "completed",
        "offlineWaiting": false,
        "hasWarnings": has_warnings,
        "warnings": completion_warnings,
        "message": final_completion_msg,
        "progress": 100.0
    });
    if let Some(ref win) = window {
        let _ = win.app_handle().emit("task:progress", final_payload);
    } else if std::env::var("AXON_E2E_HEADLESS").is_ok() {
        println!("__AXON_PROGRESS__:{}", final_payload);
    }

    Ok(())
}

#[tauri::command]
pub async fn task_start_generation(
    window: tauri::Window,
    manifest_id: String,
    project_id: Option<String>,
    token: String,
    model_id: Option<String>,
    host: Option<String>,
) -> Result<String, String> {
    let p_id = project_id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let proj_dir = get_project_path(&p_id);
    let existing_cp = load_generation_checkpoint(&proj_dir);

    let task_id = existing_cp
        .as_ref()
        .and_then(|cp| {
            let status = cp.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if status != "completed" {
                cp.get("taskId").and_then(|v| v.as_str()).map(|s| s.to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| format!("task-{}", uuid::Uuid::new_v4()));

    let model = model_id.clone().unwrap_or_else(|| "qwen2.5-coder:7b".to_string());

    // Register task control synchronously BEFORE spawning the worker so any immediate status/checkpoint queries see an active worker
    let _ = register_task_control(&task_id, &p_id);
    let _ = crate::project::project_set_overlay_dismissed(&p_id, false);

    if let Some(mut cp) = existing_cp {
        let status = cp.get("status").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if status != "completed" {
            let prev_phase = cp.get("phase").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let completed_len = cp.get("completedFiles").and_then(|a| a.as_array()).map(|a| a.len()).unwrap_or(0);
            let total_len = cp.get("totalFiles").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize;
            let resume_phase = if prev_phase == "install-deps" {
                "install-deps"
            } else {
                "generate-files"
            };
            let pct = if prev_phase == "install-deps" {
                75.0
            } else {
                (25.0 + (completed_len as f64 / total_len as f64) * 55.0).min(99.0)
            };
            let resume_msg = if prev_phase == "install-deps" {
                "Internet connection restored — resuming dependency installation and final checks...".to_string()
            } else {
                format!("Resuming generation ({}/{} files)...", completed_len, total_len)
            };
            cp["taskId"] = serde_json::json!(task_id);
            cp["status"] = serde_json::json!("generating");
            cp["phase"] = serde_json::json!(resume_phase);
            cp["offlineWaiting"] = serde_json::json!(false);
            cp["overlayDismissed"] = serde_json::json!(false);
            if let Some(obj) = cp.as_object_mut() {
                obj.remove("pausedReason");
            }
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
            let _ = project_update_status(
                p_id.clone(),
                "generating".to_string(),
                serde_json::json!({
                    "offlineWaiting": false,
                    "pausedReason": serde_json::Value::Null,
                    "overlayDismissed": false
                }),
            );
            let _ = window.app_handle().emit("task:progress", serde_json::json!({
                "taskId": task_id,
                "projectId": p_id,
                "phase": resume_phase,
                "status": "generating",
                "offlineWaiting": false,
                "message": resume_msg,
                "progress": pct
            }));
        }
    }
    
    debug_log_to_file(format!(
        "[IPC Rust Command] task_start_generation called. manifest_id: {}, project_id: {:?}, model_id: {:?}, host: {:?}",
        manifest_id, project_id, model_id, host
    ));

    let t_id = task_id.clone();
    let p_id_clone = p_id.clone();
    let host_clone = host.clone();
    tokio::spawn(async move {
        debug_log_to_file(format!("[IPC Rust Command] Spawned tokio worker task for task_id: {}", t_id));
        let err_proj_id = p_id_clone.clone();
        if let Err(e) = run_orchestrator(window.clone(), t_id.clone(), manifest_id, p_id_clone, token, model, host_clone).await {
            debug_log_to_file(format!("[IPC Rust Command] run_orchestrator failed for task_id {}: {}", t_id, e));
            unregister_task_control(&t_id, &err_proj_id);
            let _ = window.app_handle().emit("task:progress", serde_json::json!({
                "taskId": t_id,
                "projectId": err_proj_id,
                "phase": "error",
                "message": e,
                "progress": 0.0
            }));
        } else {
            debug_log_to_file(format!("[IPC Rust Command] run_orchestrator succeeded for task_id: {}", t_id));
        }
    });

    Ok(task_id)
}

#[tauri::command]
pub fn task_pause_generation(task_id: String) -> Result<(), String> {
    debug_log_to_file(format!("[IPC Rust Command] task_pause_generation called for {}", task_id));
    if let Some(control) = find_task_control(&task_id) {
        control.paused.store(true, Ordering::SeqCst);
        let proj_dir = get_project_path(&control.project_id);
        if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
            cp["status"] = serde_json::json!("paused");
            cp["phase"] = serde_json::json!("paused");
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
        }
        let _ = project_update_status(control.project_id.clone(), "paused".to_string(), serde_json::json!({}));
        Ok(())
    } else {
        let proj_dir = get_project_path(&task_id);
        if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
            cp["status"] = serde_json::json!("paused");
            cp["phase"] = serde_json::json!("paused");
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
            let _ = project_update_status(task_id, "paused".to_string(), serde_json::json!({}));
        }
        Ok(())
    }
}

#[tauri::command]
pub fn task_resume_generation(task_id: String) -> Result<(), String> {
    debug_log_to_file(format!("[IPC Rust Command] task_resume_generation called for {}", task_id));
    if let Some(control) = find_task_control(&task_id) {
        control.paused.store(false, Ordering::SeqCst);
        control.notify.notify_waiters();
        let proj_dir = get_project_path(&control.project_id);
        if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
            cp["status"] = serde_json::json!("generating");
            cp["phase"] = serde_json::json!("generate-files");
            cp["overlayDismissed"] = serde_json::json!(false);
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
        }
        let _ = project_update_status(
            control.project_id.clone(),
            "generating".to_string(),
            serde_json::json!({ "overlayDismissed": false }),
        );
        Ok(())
    } else {
        Err(format!("Active task '{}' not found", task_id))
    }
}

#[tauri::command]
pub fn task_stop_generation(task_id: String) -> Result<(), String> {
    debug_log_to_file(format!("[IPC Rust Command] task_stop_generation called for {}", task_id));
    if let Some(control) = find_task_control(&task_id) {
        control.stopped.store(true, Ordering::SeqCst);
        control.paused.store(false, Ordering::SeqCst);
        control.notify.notify_waiters();
        let proj_dir = get_project_path(&control.project_id);
        if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
            cp["status"] = serde_json::json!("stopped");
            cp["phase"] = serde_json::json!("stopped");
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
        }
        let _ = project_update_status(control.project_id.clone(), "stopped".to_string(), serde_json::json!({}));
        Ok(())
    } else {
        let proj_dir = get_project_path(&task_id);
        if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
            cp["status"] = serde_json::json!("stopped");
            cp["phase"] = serde_json::json!("stopped");
            cp["offlineWaiting"] = serde_json::json!(false);
            if let Some(obj) = cp.as_object_mut() {
                obj.remove("pausedReason");
            }
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
            let _ = project_update_status(
                task_id,
                "stopped".to_string(),
                serde_json::json!({
                    "offlineWaiting": false,
                    "pausedReason": serde_json::Value::Null
                }),
            );
        }
        Ok(())
    }
}

#[tauri::command]
pub fn task_get_project_checkpoint(project_id: String) -> Result<Option<Value>, String> {
    let proj_dir = get_project_path(&project_id);
    if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
        let cp_status = cp.get("status").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if let Some(ctrl) = find_task_control(&project_id) {
            if ctrl.paused.load(Ordering::SeqCst) {
                cp["status"] = serde_json::json!("paused");
                cp["phase"] = serde_json::json!("paused");
            } else if ctrl.stopped.load(Ordering::SeqCst) {
                cp["status"] = serde_json::json!("stopped");
                cp["phase"] = serde_json::json!("stopped");
            }
        } else if cp_status == "generating" {
            // Reconcile stale "generating" checkpoint when no worker thread is running
            cp["status"] = serde_json::json!("stopped");
            cp["phase"] = serde_json::json!("stopped");
            cp["overlayDismissed"] = serde_json::json!(false);
            cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
            save_generation_checkpoint(&proj_dir, &cp);
            let _ = project_update_status(
                project_id,
                "stopped".to_string(),
                serde_json::json!({ "overlayDismissed": false }),
            );
        }
        Ok(Some(cp))
    } else {
        Ok(None)
    }
}

/// Persists user dismissal of the startup/floating task progress overlay for a project.
#[tauri::command]
pub fn task_dismiss_overlay(project_id: String) -> Result<bool, String> {
    let proj_dir = get_project_path(&project_id);
    if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
        cp["overlayDismissed"] = serde_json::json!(true);
        save_generation_checkpoint(&proj_dir, &cp);
    }
    crate::project::project_set_overlay_dismissed(&project_id, true)
}

#[tauri::command]
pub async fn task_resume_project_generation(
    window: tauri::Window,
    project_id: String,
) -> Result<String, String> {
    debug_log_to_file(format!("[IPC Rust Command] task_resume_project_generation called for {}", project_id));
    if let Some(ctrl) = find_task_control(&project_id) {
        if ctrl.paused.load(Ordering::SeqCst) {
            let _ = task_resume_generation(project_id);
        }
        return Ok(ctrl.task_id.clone());
    }

    let proj_dir = get_project_path(&project_id);
    let cp_opt = load_generation_checkpoint(&proj_dir);

    let (manifest_id, token, model_id, host) = if let Some(cp) = cp_opt {
        let manifest_id = cp.get("manifestId").and_then(|v| v.as_str()).unwrap_or(&project_id).to_string();
        let token = cp.get("token").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let model_id = cp.get("modelId").and_then(|v| v.as_str()).map(|s| s.to_string());
        let host = cp.get("host").and_then(|v| v.as_str()).map(|s| s.to_string());
        (manifest_id, token, model_id, host)
    } else {
        // Power-loss / missing checkpoint recovery: reconstruct metadata from projects.json instead of crashing
        debug_log_to_file(format!(
            "[Orchestrator] No valid generation_state.json on disk for {}. Reconstructing recovery state from projects.json.",
            project_id
        ));
        let all_projs = project_get_all().unwrap_or_default();
        let proj = all_projs.into_iter().find(|p| p.get("id").and_then(|i| i.as_str()) == Some(&project_id));
        let model_id = proj.as_ref()
            .and_then(|p| p.get("metadata"))
            .and_then(|m| m.get("modelId"))
            .and_then(|m| m.as_str())
            .map(|s| s.to_string())
            .or_else(|| Some("qwen2.5-coder:7b".to_string()));
        let manifest_id = project_id.clone();
        (manifest_id, String::new(), model_id, None)
    };

    task_start_generation(window, manifest_id, Some(project_id), token, model_id, host).await
}

#[cfg(test)]
mod semantic_composition_tests {
    use super::*;

    #[test]
    fn test_resolve_file_semantic_profile_replaces_by_word_rules() {
        // 1. Standard dashboard/page.tsx MUST trigger charts, table & composition rules even without "analytics" in path
        let dash = resolve_file_semantic_profile("src/app/dashboard/page.tsx", "Clinic operations overview", None, &[]);
        assert!(dash.needs_charts_or_kpi);
        assert!(dash.needs_data_table);
        let dash_rules = get_scoped_ui_rules_semantic("src/app/dashboard/page.tsx", &dash);
        assert!(dash_rules.contains("SCOPED ANALYTICS, KPI & DATA VISUALIZATION RULES"));
        assert!(dash_rules.contains("SCOPED INTERACTIVE DATA TABLE & RICH FORM WORKFLOW RULES"));
        assert!(dash_rules.contains("SCOPED COMPONENT-FIRST COMPOSITION & PROP SAFETY RULES"));

        // 2. Explicit semanticRole & capabilities override filename regardless of route name
        let custom_caps = vec!["interactive_charts".to_string(), "multi_step_form".to_string()];
        let custom = resolve_file_semantic_profile(
            "src/app/klinika/raspored/page.tsx",
            "Raspored termina",
            Some("operational_overview"),
            &custom_caps,
        );
        assert!(custom.needs_charts_or_kpi);
        assert!(custom.needs_complex_form);

        // 3. Nested dashboard/layout.tsx gets workspace shell rules
        let ws = resolve_file_semantic_profile("src/app/dashboard/layout.tsx", "Workspace shell", None, &[]);
        assert!(ws.is_workspace_layout);
        let ws_rules = get_scoped_ui_rules_semantic("src/app/dashboard/layout.tsx", &ws);
        assert!(ws_rules.contains("SCOPED NESTED WORKSPACE LAYOUT RULES"));

        // 4. Auth & Footer files must NOT falsely trigger chart/table rules
        let login = resolve_file_semantic_profile("src/app/login/page.tsx", "Sign in", None, &[]);
        assert!(!login.needs_charts_or_kpi);
        assert!(!login.needs_data_table);
        let footer = resolve_file_semantic_profile("src/components/Footer.tsx", "Site footer", None, &[]);
        assert!(!footer.needs_charts_or_kpi);
        assert!(!footer.needs_data_table);
    }

    #[test]
    fn test_extract_component_props_contract_preserves_interface_and_exports() {
        let comp = r#""use client";
import React from 'react';

export interface OccupancyChartProps {
  timeframe?: '7D' | '30D' | '90D';
  data?: Array<{ day: string; occupied: number; available: number }>;
  onTimeframeChange?: (tf: string) => void;
}

export function OccupancyChart({ timeframe = '30D', data = [] }: OccupancyChartProps) {
  return <div />;
}

export default OccupancyChart;
"#;
        let contract = extract_component_props_contract(comp, "OccupancyChart");
        assert!(contract.contains("export interface OccupancyChartProps"));
        assert!(contract.contains("timeframe?: '7D' | '30D' | '90D'"));
        assert!(contract.contains("export function OccupancyChart"));
        assert!(contract.contains("export default OccupancyChart"));
    }

    #[test]
    fn test_nested_dashboard_layout_excludes_root_html_rules() {
        let dummy_dir = std::path::Path::new(".");
        let nested_prompt = get_expert_system_prompt_with_semantics(
            "src/app/dashboard/layout.tsx",
            "web",
            "",
            "",
            "",
            "",
            dummy_dir,
            "Dashboard workspace shell with sidebar",
            None,
            &[],
        );
        assert!(
            !nested_prompt.contains("ROOT LAYOUT ARCHITECTURE RULES"),
            "Nested dashboard/layout.tsx must NEVER receive ROOT LAYOUT ARCHITECTURE RULES"
        );
        assert!(
            !nested_prompt.contains("MUST include `<html>` and `<body>`"),
            "Nested dashboard/layout.tsx must NEVER be told to render <html>/<body>"
        );
        assert!(
            nested_prompt.contains("SCOPED NESTED WORKSPACE LAYOUT RULES"),
            "Nested dashboard/layout.tsx should receive scoped nested workspace layout rules"
        );

        let root_prompt = get_expert_system_prompt_with_semantics(
            "src/app/layout.tsx",
            "web",
            "",
            "",
            "",
            "",
            dummy_dir,
            "Root application layout",
            None,
            &[],
        );
        assert!(
            root_prompt.contains("ROOT LAYOUT ARCHITECTURE RULES"),
            "Root src/app/layout.tsx MUST still receive ROOT LAYOUT ARCHITECTURE RULES"
        );
    }

    #[tokio::test]
    async fn test_validate_file_rejects_unimplemented_jsx_placeholder_comments() {
        let dummy_dir = std::path::Path::new(".");
        let bad_page = r#""use client";
import React from 'react';
export default function DashboardPage() {
  return (
    <main className="p-6">
      <h1>Dashboard</h1>
      {/* Render AppointmentTable component here */}
    </main>
  );
}
"#;
        let res = validate_file_with_project_context(
            dummy_dir,
            "src/app/dashboard/page.tsx",
            bad_page,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res.is_err(), "Unimplemented JSX placeholder comment should be rejected");
        let err_msg = res.unwrap_err();
        assert!(err_msg.contains("unimplemented JSX placeholder comment"));

        let good_page = r#""use client";
import React from 'react';
export default function DashboardPage() {
  return (
    <main className="p-6">
      {/* Header section */}
      <h1>Dashboard</h1>
      <section className="grid grid-cols-3 gap-4">
        <div className="rounded-xl border p-4">Active KPIs</div>
      </section>
    </main>
  );
}
"#;
        let ok_res = validate_file_with_project_context(
            dummy_dir,
            "src/app/dashboard/page.tsx",
            good_page,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(ok_res.is_ok(), "Normal JSX section comments should be allowed: {:?}", ok_res);
    }

    #[test]
    fn test_mikro_faza2_elastic_manifest_budget_and_feature_ledger() {
        // 1. Standard short manifest -> standard tier
        let short_manifest = serde_json::json!({
            "name": "ClinicMini",
            "description": "Manage daily appointments and doctor shifts."
        });
        let (std_ledger, std_plan) = compile_feature_ledger(
            &short_manifest,
            "ClinicMini",
            "Manage daily appointments and doctor shifts.",
            6144,
            "hybrid-gpu-cpu",
        );
        assert_eq!(std_plan.complexity_tier, "standard");
        assert_eq!(std_plan.target_min_files, 20);
        assert_eq!(std_plan.target_max_files, 38);
        assert!(std_ledger.total_features >= 1);

        // 2. Enterprise A4 manifest (25 bulleted features + dataViews + services) -> enterprise tier & boosted budget
        let a4_desc = (1..=25)
            .map(|i| format!("{}. Capability {} for multi-property revenue optimization and calendar sync", i, i))
            .collect::<Vec<_>>()
            .join("\n");
        let a4_manifest = serde_json::json!({
            "name": "HotelizerPro",
            "softwareSpecs": {
                "services": ["Stripe Billing", "Channel Manager Webhook"],
                "dataViews": [
                    { "entityName": "Reservation", "viewType": "timeline", "description": "Room occupancy timeline" }
                ]
            }
        });
        let (mut ent_ledger, ent_plan) = compile_feature_ledger(
            &a4_manifest,
            "HotelizerPro",
            &a4_desc,
            6144,
            "high-end-gpu",
        );
        assert_eq!(ent_plan.complexity_tier, "enterprise");
        assert_eq!(ent_plan.target_min_files, 45);
        assert_eq!(ent_plan.target_max_files, 90);
        assert_eq!(ent_plan.manifest_num_predict, 10240);
        assert!(ent_ledger.total_features >= 28);
        let expansion_block = format_feature_ledger_for_expansion(&ent_ledger);
        assert!(expansion_block.contains("[F01]"));
        assert!(expansion_block.contains("implementsFeatures"));

        // 3. Reconcile explicit `implementsFeatures` + keyword fallback & per-file scoping
        let planned_files = vec![
            serde_json::json!({
                "path": "src/app/reservations/page.tsx",
                "description": "Interactive reservation room occupancy timeline grid",
                "implementsFeatures": ["F01"]
            }),
            serde_json::json!({
                "path": "src/app/api/stripe/route.ts",
                "description": "Stripe billing webhook handler"
            }),
        ];
        reconcile_feature_ledger_with_files(&mut ent_ledger, &planned_files, None);
        assert!(ent_ledger.mapped_features >= 2);
        assert_eq!(ent_ledger.items[0].status, "mapped");
        assert!(ent_ledger.items[0].mapped_files.contains(&"src/app/reservations/page.tsx".to_string()));
        let scoped = format_assigned_features_for_file(
            &ent_ledger,
            "src/app/reservations/page.tsx",
            &planned_files[0],
        );
        assert!(scoped.contains("[F01]"));

        // 4. Explicit complexityTier override from web studio
        let pro_manifest = serde_json::json!({
            "complexityTier": "professional"
        });
        let (_, pro_plan) = compile_feature_ledger(&pro_manifest, "StudioApp", "Simple brief", 6144, "hybrid-gpu-cpu");
        assert_eq!(pro_plan.complexity_tier, "professional");
        assert_eq!(pro_plan.target_min_files, 30);
        assert_eq!(pro_plan.target_max_files, 55);
    }

    #[tokio::test]
    async fn test_validate_file_rejects_unwrapped_recharts_series() {
        let dummy_dir = std::path::Path::new(".");
        let bad_chart = r#""use client";
import React from 'react';
import { Line } from 'recharts';

export function TrendChart() {
  return <div className="h-72"><Line data={[]} dataKey="value" /></div>;
}
export default TrendChart;
"#;
        let bad_res = validate_file_with_project_context(
            dummy_dir,
            "src/components/dashboard/TrendChart.tsx",
            bad_chart,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(bad_res.is_err(), "Unwrapped Recharts series should be rejected");
        assert!(bad_res.unwrap_err().contains("without a Recharts chart container"));

        let good_chart = r##""use client";
import React from 'react';
import { ResponsiveContainer, LineChart, Line, XAxis, YAxis, Tooltip } from 'recharts';

export function TrendChart() {
  return (
    <div className="h-72">
      <ResponsiveContainer width="100%" height="100%">
        <LineChart data={[{ name: 'Mon', value: 12 }]}>
          <XAxis dataKey="name" />
          <YAxis />
          <Tooltip />
          <Line dataKey="value" stroke="#0d9488" />
        </LineChart>
      </ResponsiveContainer>
    </div>
  );
}
export default TrendChart;
"##;
        let good_res = validate_file_with_project_context(
            dummy_dir,
            "src/components/dashboard/TrendChart.tsx",
            good_chart,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(good_res.is_ok(), "Wrapped Recharts chart should pass: {:?}", good_res);
    }

    #[tokio::test]
    async fn test_validate_file_rejects_prisma_in_hook_bearing_page_without_use_client() {
        let dummy_dir = std::path::Path::new(".");
        let mixed_page = r#"import React from 'react';
import { useQuery } from '@tanstack/react-query';

export default function DashboardPage() {
  const { data } = useQuery({ queryKey: ['kpis'], queryFn: () => prisma.reservation.findMany() });
  return <div>{JSON.stringify(data)}</div>;
}
"#;
        let res = validate_file_with_project_context(
            dummy_dir,
            "src/app/dashboard/page.tsx",
            mixed_page,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res.is_err(), "Hook-bearing page calling prisma. must be rejected even without 'use client'");
        assert!(res.unwrap_err().contains("NEVER call Prisma in the browser"));

        let empty_modal = r#""use client";
export default function Page() {
  return (
    <div>
      {/* Form fields here */}
    </div>
  );
}
"#;
        let modal_res = validate_file_with_project_context(
            dummy_dir,
            "src/app/appointments/page.tsx",
            empty_modal,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(modal_res.is_err(), "{{/* Form fields here */}} stub comment must be rejected");
    }

    #[tokio::test]
    async fn test_validate_file_5d_5g_5h_rules() {
        let dummy_dir = std::path::Path::new(".");

        // 5d: JSX placeholder content & line stub comments
        let form_content_stub = r#""use client";
export default function TableComp() {
  return (
    <div>
      <div>{/* Form content */}</div>
    </div>
  );
}
"#;
        let res_5d_a = validate_file_with_project_context(
            dummy_dir,
            "src/components/OperationsTable.tsx",
            form_content_stub,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5d_a.is_err(), "{{/* Form content */}} must be rejected by rule 5d");

        let line_stub = r#""use client";
export default function TableComp() {
  return (
    <div>
      {/* Body */}
      {false && (() => {
        // Modal/Drawer for edit goes here
        return null;
      })()}
    </div>
  );
}
"#;
        let res_5d_b = validate_file_with_project_context(
            dummy_dir,
            "src/components/OperationsTable.tsx",
            line_stub,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5d_b.is_err(), "Modal/Drawer goes here comment must be rejected by rule 5d");

        // 5g: KPI component mapping raw rows with .label/.value without aggregates
        let bad_kpi = r#""use client";
import React from 'react';
import { useAppointments } from '@/hooks/useAppointments';

export function KpiOverview() {
  const { data = [] } = useAppointments();
  return (
    <div className="grid grid-cols-3 gap-4">
      {data.map((item: any, idx: number) => (
        <div key={idx} className="p-4 border rounded">
          <p>{item.label}</p>
          <p>{item.value}</p>
        </div>
      ))}
    </div>
  );
}
"#;
        let res_5g_bad = validate_file_with_project_context(
            dummy_dir,
            "src/components/dashboard/KpiOverview.tsx",
            bad_kpi,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5g_bad.is_err(), "KPI mapping raw hook rows without aggregates must fail rule 5g");

        let good_kpi = r#""use client";
import React from 'react';
import { useAppointments } from '@/hooks/useAppointments';

export function KpiOverview() {
  const { data = [] } = useAppointments();
  const cards = [
    { label: 'Total Appointments', value: data.length },
    { label: 'Confirmed', value: data.filter((a: any) => a.status === 'CONFIRMED').length },
  ];
  return (
    <div className="grid grid-cols-2 gap-4">
      {cards.map((c) => (
        <div key={c.label} className="p-4 border rounded">
          <p>{c.label}</p>
          <p>{c.value}</p>
        </div>
      ))}
    </div>
  );
}
"#;
        let res_5g_ok = validate_file_with_project_context(
            dummy_dir,
            "src/components/dashboard/KpiOverview.tsx",
            good_kpi,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5g_ok.is_ok(), "Aggregated KPI cards must pass rule 5g: {:?}", res_5g_ok);

        // 5h: Top-level domain list page stuck on static INITIAL_MOCK_* when API exists on disk
        let temp_proj = std::env::temp_dir().join(format!("axiom_test_5h_rule_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_proj);
        let _ = std::fs::create_dir_all(temp_proj.join("src/app/api/appointments"));
        let _ = std::fs::write(
            temp_proj.join("src/app/api/appointments/route.ts"),
            "export async function GET() { return Response.json([]); }\n",
        );

        let stale_mock_page = r#""use client";
import React, { useState } from 'react';

const INITIAL_MOCK_APPOINTMENTS = [
  { id: '1', date: '2023-10-01', reason: 'Checkup' },
];

export default function AppointmentsPage() {
  const [appointments] = useState(INITIAL_MOCK_APPOINTMENTS);
  return (
    <div className="p-6">
      {appointments.map((a) => (
        <div key={a.id}>{a.reason}</div>
      ))}
    </div>
  );
}
"#;
        let res_5h_bad = validate_file_with_project_context(
            &temp_proj,
            "src/app/appointments/page.tsx",
            stale_mock_page,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5h_bad.is_err(), "Entity list page stuck on INITIAL_MOCK_* must fail rule 5h");

        let live_hook_page = r#""use client";
import React, { useState } from 'react';
import { useAppointments } from '@/hooks/useAppointments';

export default function AppointmentsPage() {
  const { data: appointments = [] } = useAppointments();
  const [filter, setFilter] = useState('');
  return (
    <div className="p-6">
      <input value={filter} onChange={(e) => setFilter(e.target.value)} />
      {appointments.map((a: any) => (
        <div key={a.id}>{a.reason}</div>
      ))}
    </div>
  );
}
"#;
        let res_5h_ok = validate_file_with_project_context(
            &temp_proj,
            "src/app/appointments/page.tsx",
            live_hook_page,
            "qwen2.5-coder:7b",
        )
        .await;
        let _ = std::fs::remove_dir_all(&temp_proj);
        assert!(res_5h_ok.is_ok(), "Live hook entity list page must pass rule 5h: {:?}", res_5h_ok);
    }

    #[tokio::test]
    async fn test_validate_file_5i_and_5j_rules() {
        let dummy_dir = std::path::Path::new(".");

        // 5i: React Rules of Hooks - reject hook after conditional early return
        let bad_hooks_order = r#""use client";
import React, { useState, useCallback } from 'react';

export default function AppointmentsPage() {
  const [isLoading] = useState(false);
  if (isLoading) return <div>Loading...</div>;
  const handleClose = useCallback(() => {}, []);
  return <button onClick={handleClose}>OK</button>;
}
"#;
        let res_5i_bad = validate_file_with_project_context(
            dummy_dir,
            "src/app/appointments/page.tsx",
            bad_hooks_order,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5i_bad.is_err(), "useCallback after early return must fail rule 5i");
        assert!(res_5i_bad.unwrap_err().contains("Rules of Hooks"));

        // 5i: Valid component with hooks above early return and an inner helper arrow component with its own useState
        let good_hooks_order = r#""use client";
import React, { useState, useCallback } from 'react';

export default function AppointmentsPage() {
  const [isLoading] = useState(false);
  const handleClose = useCallback(() => {}, []);
  if (isLoading) return <div>Loading...</div>;
  const InnerBadge = () => {
    const [active] = useState(true);
    return <span>{active ? 'Live' : 'Idle'}</span>;
  };
  return (
    <div>
      <InnerBadge />
      <button onClick={handleClose}>OK</button>
    </div>
  );
}
"#;
        let res_5i_ok = validate_file_with_project_context(
            dummy_dir,
            "src/app/appointments/page.tsx",
            good_hooks_order,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5i_ok.is_ok(), "Hooks before early return and inner helper component must pass rule 5i: {:?}", res_5i_ok);

        // 5j: Domain data hook must call fetch/axios when backing API route exists on disk
        let temp_proj = std::env::temp_dir().join(format!("axiom_test_5j_rule_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_proj);
        let _ = std::fs::create_dir_all(temp_proj.join("src/app/api/doctors"));
        let _ = std::fs::write(
            temp_proj.join("src/app/api/doctors/route.ts"),
            "export async function GET() { return Response.json([]); }\n",
        );

        let stub_hook = r#""use client";
import { useState, useEffect } from 'react';

export function useDoctors({ doctors = [] }: any = {}) {
  const [data, setData] = useState(doctors);
  useEffect(() => {
    // Replace with actual API call
    setData(doctors);
  }, [doctors]);
  return { data };
}
"#;
        let res_5j_bad = validate_file_with_project_context(
            &temp_proj,
            "src/hooks/useDoctors.ts",
            stub_hook,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_5j_bad.is_err(), "Stub data hook without fetch/axios must fail rule 5j");

        let real_hook = r#""use client";
import { useState, useEffect } from 'react';

export function useDoctors() {
  const [data, setData] = useState([]);
  useEffect(() => {
    fetch('/api/doctors').then(r => r.json()).then(setData);
  }, []);
  return { data };
}
"#;
        let res_5j_ok = validate_file_with_project_context(
            &temp_proj,
            "src/hooks/useDoctors.ts",
            real_hook,
            "qwen2.5-coder:7b",
        )
        .await;
        let _ = std::fs::remove_dir_all(&temp_proj);
        assert!(res_5j_ok.is_ok(), "Real fetch data hook must pass rule 5j: {:?}", res_5j_ok);
    }

    #[tokio::test]
    async fn validator_rejects_wireframe_placeholder_box_pages() {
        let temp_proj = std::env::temp_dir().join(format!("axiom_test_wf_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_proj);
        std::fs::create_dir_all(temp_proj.join("src/app/guests")).unwrap();
        let wireframe_page = r#""use client";
import React from 'react';
export default function GuestsPage() {
  return (
    <main>
      <div>Header</div>
      <div>NavigationMenu</div>
      <div>GuestListTable</div>
    </main>
  );
}
"#;
        let res = validate_file_with_project_context(
            &temp_proj,
            "src/app/guests/page.tsx",
            wireframe_page,
            "qwen2.5-coder:7b",
        )
        .await;
        let _ = std::fs::remove_dir_all(&temp_proj);
        assert!(res.is_err(), "Wireframe placeholder boxes must be rejected by validator");
        assert!(res.unwrap_err().contains("wireframe placeholder box labels"));
    }

    #[tokio::test]
    async fn test_validate_file_extended_5h_components_and_duplicate_navbar_footer() {
        let temp_proj = std::env::temp_dir().join(format!("axiom_test_ext5h_dup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_proj);
        let _ = std::fs::create_dir_all(temp_proj.join("src/app/api/doctors"));
        std::fs::write(
            temp_proj.join("src/app/api/doctors/route.ts"),
            "export async function GET() { return Response.json([]); }\n",
        )
        .unwrap();
        std::fs::write(
            temp_proj.join("src/app/layout.tsx"),
            "import Navbar from '@/components/Navbar';\nimport Footer from '@/components/Footer';\nexport default function RootLayout({ children }: any) { return <html><body><Navbar /><main>{children}</main><Footer /></body></html>; }\n",
        )
        .unwrap();

        let bad_doctor_list = r#""use client";
import { useState } from 'react';
import type { Doctor } from '@/types';

const DoctorList = (_props: any = {}) => {
  const [doctors] = useState<Doctor[]>([{ id: 1, name: 'Dr. John Doe' } as any]);
  return <div>{doctors.map(d => <p key={d.id}>{d.name}</p>)}</div>;
};
export default DoctorList;
"#;
        let res_bad_comp = validate_file_with_project_context(
            &temp_proj,
            "src/components/doctors/DoctorList.tsx",
            bad_doctor_list,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_bad_comp.is_err(), "DoctorList with mock array and no fetch/props must fail extended 5h");

        let props_doctor_list = r#""use client";
import { useState } from 'react';
import type { Doctor } from '@/types';

const DoctorList = ({ doctors = [] }: { doctors?: Doctor[] }) => {
  const [filter] = useState<Doctor[]>([{ id: 1, name: 'Fallback' } as any]);
  return <div>{(doctors.length ? doctors : filter).map(d => <p key={d.id}>{d.name}</p>)}</div>;
};
export default DoctorList;
"#;
        let res_props_ok = validate_file_with_project_context(
            &temp_proj,
            "src/components/doctors/DoctorList.tsx",
            props_doctor_list,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_props_ok.is_ok(), "DoctorList accepting doctors prop must pass: {:?}", res_props_ok);

        let fetch_doctor_list = r#""use client";
import { useState, useEffect } from 'react';

const DoctorList = () => {
  const [doctors, setDoctors] = useState<any[]>([{ id: 1, name: 'Loading' }]);
  useEffect(() => {
    fetch('/api/doctors').then(r => r.json()).then(setDoctors);
  }, []);
  return <div>{doctors.map(d => <p key={d.id}>{d.name}</p>)}</div>;
};
export default DoctorList;
"#;
        let res_fetch_ok = validate_file_with_project_context(
            &temp_proj,
            "src/components/doctors/DoctorList.tsx",
            fetch_doctor_list,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_fetch_ok.is_ok(), "DoctorList fetching /api/doctors must pass: {:?}", res_fetch_ok);

        let dup_navbar_page = r#""use client";
import Navbar from '@/components/ui/Navbar';

export default function DoctorsPage() {
  return (
    <div>
      <Navbar />
      <main>Doctors</main>
    </div>
  );
}
"#;
        let res_dup_nav = validate_file_with_project_context(
            &temp_proj,
            "src/app/doctors/page.tsx",
            dup_navbar_page,
            "qwen2.5-coder:7b",
        )
        .await;
        let _ = std::fs::remove_dir_all(&temp_proj);
        assert!(res_dup_nav.is_err(), "Subpage rendering duplicate <Navbar /> when layout.tsx already renders it must fail");
    }

    #[tokio::test]
    async fn test_validate_file_5d_catches_prefixed_form_and_list_content_stubs() {
        let dummy_dir = std::path::Path::new(".");
        let form_stub = r#""use client";
export default function AppointmentsPage() {
  return <div>{/* Appointment form content */}</div>;
}
"#;
        let res1 = validate_file_with_project_context(
            dummy_dir,
            "src/app/appointments/page.tsx",
            form_stub,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res1.is_err(), "{{/* Appointment form content */}} must be rejected by rule 5d");

        let list_stub = r#""use client";
export default function AppointmentsPage() {
  return <div>{/* Appointment list content */}</div>;
}
"#;
        let res2 = validate_file_with_project_context(
            dummy_dir,
            "src/app/appointments/page.tsx",
            list_stub,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res2.is_err(), "{{/* Appointment list content */}} must be rejected by rule 5d");
    }

    #[tokio::test]
    async fn test_validate_file_rejects_deep_react_icons_uninstalled_swr_and_early_dup_navbar() {
        let temp_proj = std::env::temp_dir().join(format!("axiom_test_icons_swr_nav_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_proj);
        let _ = std::fs::create_dir_all(temp_proj.join("src/components"));
        std::fs::write(
            temp_proj.join("package.json"),
            r#"{"dependencies":{"next":"14.2.35","react":"18.2.0"}}"#,
        )
        .unwrap();
        std::fs::write(
            temp_proj.join("src/components/Navbar.tsx"),
            "export default function Navbar() { return <nav />; }\n",
        )
        .unwrap();

        let deep_icon_src = r#""use client";
import HiOutlinePlusCircle from 'react-icons/hi2/HoOutlinePlusCircle';
export default function Page() { return <HiOutlinePlusCircle />; }
"#;
        let res_icon = validate_file_with_project_context(
            &temp_proj,
            "src/app/doctors/page.tsx",
            deep_icon_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_icon.is_err(), "Deep react-icons subpath import must be rejected");

        let swr_src = r#""use client";
import useSWR from 'swr';
export function useDoctors() { return useSWR('/api/doctors'); }
"#;
        let res_swr_missing = validate_file_with_project_context(
            &temp_proj,
            "src/hooks/useDoctors.ts",
            swr_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_swr_missing.is_err(), "Uninstalled swr import must be rejected when absent from package.json");

        std::fs::write(
            temp_proj.join("package.json"),
            r#"{"dependencies":{"next":"14.2.35","react":"18.2.0","swr":"2.2.5"}}"#,
        )
        .unwrap();
        let res_swr_present = validate_file_with_project_context(
            &temp_proj,
            "src/hooks/useDoctors.ts",
            swr_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_swr_present.is_ok(), "swr import must pass when installed in package.json: {:?}", res_swr_present);

        // Even before src/app/layout.tsx exists, Navbar.tsx on disk flags duplicate <Navbar /> in subpages
        let dup_nav_no_layout = r#""use client";
import Navbar from '@/components/Navbar';
export default function DoctorsPage() { return <div><Navbar /><main>Doctors</main></div>; }
"#;
        let res_dup = validate_file_with_project_context(
            &temp_proj,
            "src/app/doctors/page.tsx",
            dup_nav_no_layout,
            "qwen2.5-coder:7b",
        )
        .await;
        let _ = std::fs::remove_dir_all(&temp_proj);
        assert!(res_dup.is_err(), "Duplicate <Navbar /> in subpage must fail even before layout.tsx is generated");
    }

    #[tokio::test]
    async fn test_theme_adaptive_rulepack_and_dead_edit_button_validation() {
        assert!(
            !UI_ANALYTICS_AND_CHARTS_RULEPACK.contains("#e2e8f0"),
            "UI_ANALYTICS_AND_CHARTS_RULEPACK must not hardcode #e2e8f0"
        );
        assert!(
            !UI_ANALYTICS_AND_CHARTS_RULEPACK.contains("bg-indigo-50"),
            "UI_ANALYTICS_AND_CHARTS_RULEPACK must not hardcode bg-indigo-50"
        );

        let dummy_dir = std::path::Path::new(".");
        let dead_btn_src = r#""use client";
import React from 'react';
export default function AppointmentsTable({ items = [] }: any) {
  return (
    <table>
      <tbody>
        {items.map((item: any) => (
          <tr key={item.id}>
            <td><button className="px-2 py-1">Edit</button></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
"#;
        let res_dead = validate_file_with_project_context(
            dummy_dir,
            "src/components/AppointmentsTable.tsx",
            dead_btn_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_dead.is_err(), "Dead <button>Edit</button> without onClick or <Link> must fail");

        let onclick_btn_src = r#""use client";
import React from 'react';
export default function AppointmentsTable({ items = [], onEdit }: any) {
  return (
    <table>
      <tbody>
        {items.map((item: any) => (
          <tr key={item.id}>
            <td><button onClick={() => onEdit(item)} className="px-2 py-1">Edit</button></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
"#;
        let res_onclick = validate_file_with_project_context(
            dummy_dir,
            "src/components/AppointmentsTable.tsx",
            onclick_btn_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_onclick.is_ok(), "Working onClick Edit button must pass: {:?}", res_onclick);

        let link_btn_src = r#""use client";
import React from 'react';
import Link from 'next/link';
export default function AppointmentsTable({ items = [] }: any) {
  return (
    <table>
      <tbody>
        {items.map((item: any) => (
          <tr key={item.id}>
            <td><Link href={`/appointments/${item.id}/edit`}><button className="px-2 py-1">Edit</button></Link></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
"#;
        let res_link = validate_file_with_project_context(
            dummy_dir,
            "src/components/AppointmentsTable.tsx",
            link_btn_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_link.is_ok(), "Link-wrapped Edit button must pass: {:?}", res_link);

        // Rule 5g ("No data available" dashboard/KPI guard) & Rule 5k (undeclared queryFn)
        let kpi_empty_src = r#""use client";
import React from 'react';
export default function KpiOverview({ kpiMetrics }: any) {
  if (!kpiMetrics) {
    return <div>No data available</div>;
  }
  return <div>{kpiMetrics.totalRevenue}</div>;
}
"#;
        let res_kpi_empty = validate_file_with_project_context(
            dummy_dir,
            "src/components/dashboard/KpiOverview.tsx",
            kpi_empty_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_kpi_empty.is_err(), "Dashboard/KPI component returning 'No data available' must fail");

        let undeclared_qf_src = r#""use client";
import { useQuery } from '@tanstack/react-query';
export default function RoomsPage() {
  const rooms = useQuery({ queryKey: ['rooms'], queryFn: getRooms });
  return <div>{rooms.data?.length}</div>;
}
"#;
        let res_undeclared_qf = validate_file_with_project_context(
            dummy_dir,
            "src/app/rooms/page.tsx",
            undeclared_qf_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_undeclared_qf.is_err(), "Undeclared queryFn identifier must fail Rule 5k");

        let unwrapped_chart_src = r#""use client";
import React from 'react';
import { LineChart, Line, XAxis, YAxis } from 'recharts';
export default function ChartPage() {
  return <LineChart width={600} height={300} data={[{ a: '1', b: 2 }]}><XAxis dataKey="a" /><YAxis /><Line dataKey="b" /></LineChart>;
}
"#;
        let res_unwrapped_chart = validate_file_with_project_context(
            dummy_dir,
            "src/app/analytics/page.tsx",
            unwrapped_chart_src,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(
            res_unwrapped_chart.is_err(),
            "Recharts *Chart without ResponsiveContainer must fail Rule 5e"
        );
    }

    #[test]
    fn test_multi_role_dashboard_prompt_injection() {
        let dir = std::env::temp_dir().join("axiom_orch_role_prompt_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("prisma")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"communitypulse-resident-portal","description":"Resident portal"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("prisma/schema.prisma"),
            "enum Role {\n  RESIDENT\n  ADMIN\n  MANAGER\n}\n",
        )
        .unwrap();
        let p = get_expert_system_prompt(
            "src/app/dashboard/page.tsx",
            "nextjs",
            "",
            "",
            "",
            "",
            &dir,
        );
        assert!(p.contains("SCOPED MULTI-ROLE DASHBOARD ARCHITECTURE"));
        assert!(p.contains("RESIDENT, ADMIN, MANAGER"));
        assert!(p.contains("ResponsiveContainer"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_rule_5e2_multi_role_dashboard_validation() {
        let dir = std::env::temp_dir().join("axiom_orch_role_val_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("prisma")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"communitypulse-resident-portal","description":"Resident portal"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("prisma/schema.prisma"),
            "enum Role {\n  RESIDENT\n  ADMIN\n  MANAGER\n}\n",
        )
        .unwrap();

        let single_role_dash = r#""use client";
import React from 'react';
export default function DashboardPage() {
  return <div><h1>Generic Overview</h1></div>;
}
"#;
        let res_bad = validate_file_with_project_context(
            &dir,
            "src/app/dashboard/page.tsx",
            single_role_dash,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_bad.is_err(), "Single-view dashboard missing role switch must fail 5e2");

        let non_reactive_dash = r#""use client";
import React from 'react';
export default function DashboardPage() {
  const activeRole: string = 'RESIDENT';
  return <div>{activeRole === 'ADMIN' ? <p>ADMIN</p> : <p>MANAGER</p>}</div>;
}
"#;
        let res_non_reactive = validate_file_with_project_context(
            &dir,
            "src/app/dashboard/page.tsx",
            non_reactive_dash,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_non_reactive.is_err(), "Non-reactive local role variable without useState/useEffect/axon-role-change must fail 5e2");

        let broken_syntax = r#""use client";
import React from 'react';
export default function Broken() {
  return <KPI title"Broken" />;
}
"#;
        assert!(
            validate_file_with_abstract_rules("src/app/kpi/page.tsx", broken_syntax, "qwen2.5-coder:7b")
                .await
                .is_err(),
            "Malformed JSX attribute syntax must fail AST syntax guard"
        );

        let empty_chart = r#""use client";
import React from 'react';
import { ResponsiveContainer, BarChart } from 'recharts';
export default function EmptyChart() {
  return <ResponsiveContainer width="100%" height={200}><BarChart data={[{ a: 1 }]} /></ResponsiveContainer>;
}
"#;
        assert!(
            validate_file_with_abstract_rules("src/app/analytics/page.tsx", empty_chart, "qwen2.5-coder:7b")
                .await
                .is_err(),
            "Empty self-closing BarChart without any series must fail Rule 5e"
        );

        let multi_role_dash = r#""use client";
import React, { useState, useEffect } from 'react';
export default function DashboardPage() {
  const [activeRole, setActiveRole] = useState('RESIDENT');
  useEffect(() => {
    const onRole = (e: any) => setActiveRole(e?.detail?.role || 'RESIDENT');
    window.addEventListener('axon-role-change', onRole);
    return () => window.removeEventListener('axon-role-change', onRole);
  }, []);
  return (
    <div>
      {activeRole === 'ADMIN' ? <section>Admin Board</section> : activeRole === 'MANAGER' ? <section>Manager Ops</section> : <section>Resident Hub</section>}
    </div>
  );
}
"#;
        let res_ok = validate_file_with_project_context(
            &dir,
            "src/app/dashboard/page.tsx",
            multi_role_dash,
            "qwen2.5-coder:7b",
        )
        .await;
        assert!(res_ok.is_ok(), "Multi-role dashboard must pass 5e2: {:?}", res_ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_nested_color_contrast_rulepack_is_strictly_scoped_to_ui_styling_files() {
        let ui_rules = get_scoped_ui_rules("src/app/dashboard/socialFeed/page.tsx");
        assert!(
            ui_rules.contains("SCOPED NESTED UI COLOR & SURFACE COMPATIBILITY RULES"),
            "UI TSX page must receive nested color contrast rulepack"
        );
        let hook_rules = get_scoped_ui_rules("src/hooks/useIssues.ts");
        assert!(
            !hook_rules.contains("SCOPED NESTED UI COLOR & SURFACE COMPATIBILITY RULES"),
            "Non-UI hook file must NOT receive nested color contrast rulepack"
        );
        let api_rules = get_scoped_ui_rules("src/app/api/issues/route.ts");
        assert!(
            !api_rules.contains("SCOPED NESTED UI COLOR & SURFACE COMPATIBILITY RULES"),
            "Backend API route must NOT receive nested color contrast rulepack"
        );
        assert!(is_ui_styling_file("src/app/globals.css"));
        assert!(!is_ui_styling_file("src/lib/prisma.ts"));
    }

    #[tokio::test]
    async fn test_validate_file_rejects_empty_comment_jsx_attribute_expression() {
        let bad = r#""use client";
import React from 'react';
export default function DashboardPage() {
  return <RechartsBarChart title="KPI" data={/* Fetch and format the data here */} />;
}
"#;
        let res = validate_file_with_abstract_rules("src/app/dashboard/page.tsx", bad, "qwen2.5-coder:7b").await;
        assert!(res.is_err(), "Empty comment-only JSX attribute expression must fail TS17000 guard");
        let msg = res.unwrap_err();
        assert!(msg.contains("TS17000") || msg.contains("comment-only JSX"), "Unexpected error message: {}", msg);
    }

    #[test]
    fn test_generation_checkpoint_overlay_dismissed_toggles_cleanly() {
        let dir = std::env::temp_dir().join(format!("axiom_test_cp_dismiss_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&dir);

        let mut cp = serde_json::json!({
            "taskId": "task-123",
            "projectId": "proj-123",
            "status": "stopped",
            "phase": "stopped",
            "overlayDismissed": false,
            "completedFiles": ["src/middleware.ts"],
            "totalFiles": 1
        });
        save_generation_checkpoint(&dir, &cp);

        let loaded1 = load_generation_checkpoint(&dir).expect("checkpoint should load");
        assert_eq!(loaded1.get("overlayDismissed").and_then(|v| v.as_bool()), Some(false));

        cp["overlayDismissed"] = serde_json::json!(true);
        save_generation_checkpoint(&dir, &cp);
        let loaded2 = load_generation_checkpoint(&dir).expect("updated checkpoint should load");
        assert_eq!(loaded2.get("overlayDismissed").and_then(|v| v.as_bool()), Some(true));

        cp["overlayDismissed"] = serde_json::json!(false);
        cp["status"] = serde_json::json!("generating");
        save_generation_checkpoint(&dir, &cp);
        let loaded3 = load_generation_checkpoint(&dir).expect("resumed checkpoint should load");
        assert_eq!(loaded3.get("overlayDismissed").and_then(|v| v.as_bool()), Some(false));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_classify_llm_abstraction_zone() {
        assert_eq!(classify_llm_abstraction_zone(1800, 600, 1, true, false), "safe");
        assert_eq!(classify_llm_abstraction_zone(3000, 800, 1, true, false), "borderline");
        assert_eq!(classify_llm_abstraction_zone(1800, 1600, 1, true, false), "borderline");
        assert_eq!(classify_llm_abstraction_zone(1164, 900, 2, true, false), "borderline");
        assert_eq!(classify_llm_abstraction_zone(4600, 500, 1, true, false), "hallucination-risk");
        assert_eq!(classify_llm_abstraction_zone(2000, 500, 3, true, false), "hallucination-risk");
        assert_eq!(classify_llm_abstraction_zone(2000, 500, 1, false, true), "hallucination-risk");
        assert_eq!(classify_llm_abstraction_zone(1164, 500, 2, false, false), "hallucination-risk");
    }

    #[test]
    fn test_scoped_multipass_selection_and_prisma_schema_slicing() {
        assert_eq!(select_scoped_generation_passes("src/app/dashboard/page.tsx", 7200, false), 3);
        assert_eq!(select_scoped_generation_passes("src/app/appointments/page.tsx", 6000, false), 3);
        assert_eq!(select_scoped_generation_passes("src/app/page.tsx", 5900, false), 2);
        assert_eq!(select_scoped_generation_passes("src/app/appointments/BookingForm.tsx", 4800, false), 2);
        assert_eq!(select_scoped_generation_passes("src/app/dashboard/layout.tsx", 5000, false), 2);
        assert_eq!(select_scoped_generation_passes("src/components/Navbar.tsx", 4900, false), 2);
        assert_eq!(select_scoped_generation_passes("src/renderer/components/Dashboard.tsx", 4900, false), 2);
        assert_eq!(select_scoped_generation_passes("src/app/dashboard/page.tsx", 2200, false), 1);
        assert_eq!(select_scoped_generation_passes("src/app/layout.tsx", 4900, false), 1);
        assert_eq!(select_scoped_generation_passes("app/index.tsx", 6000, true), 1);

        let schema = r#"
datasource db { provider = "postgresql" url = env("DATABASE_URL") }
enum AppointmentStatus { SCHEDULED COMPLETED }
enum InvoiceStatus { DRAFT PAID }
model Doctor { id String @id name String }
model Patient { id String @id name String }
model Appointment {
  id String @id
  doctorId String
  doctor Doctor @relation(fields: [doctorId], references: [id])
  status AppointmentStatus
}
model Invoice { id String @id status InvoiceStatus }
model AuditLog { id String @id action String }
"#;
        let sliced = slice_prisma_schema_for_route(schema, "src/app/api/appointments/route.ts", "CRUD for appointments");
        assert!(sliced.contains("model Appointment") && sliced.contains("model Doctor"), "Must include matched model + 1-hop FK neighbor:\n{}", sliced);
        assert!(sliced.contains("enum AppointmentStatus"), "Must include referenced enum:\n{}", sliced);
        assert!(!sliced.contains("model Invoice") && !sliced.contains("model AuditLog") && !sliced.contains("enum InvoiceStatus"), "Must exclude unrelated models & enums:\n{}", sliced);
    }

    #[test]
    fn test_deeptech_custom_instructions_ledger_cleaning_and_scope_budget() {
        let noisy_md = format!(
            "# Axon-Onto-Core\n---\n| Sloj | Uloga |\n| --- | --- |\n| **Sloj 0** | Deterministički Rust Ustav sa 7 nepromenljivih aksioma i BLAKE3 zaštitom |\n$$\nC_act = W * max(S, R)\n$$\n- Pre-Decode Veto petlja sa AST parserom i postojanjem\n{}",
            "Detaljno objasnjenje arhitekture sistema sa pravilima.\n".repeat(120)
        );
        let manifest = serde_json::json!({
            "softwareSpecs": {
                "customInstructions": noisy_md
            }
        });
        let (ledger, _plan) = compile_feature_ledger(
            &manifest,
            "Axon-Onto-Core",
            "Neuro-symbolic local AI firewall",
            8192,
            "gpu",
        );
        assert!(
            ledger.items.iter().all(|it| it.title != "| --- | --- |" && it.title != "---" && it.title != "$$"),
            "Feature ledger must skip pure Markdown table separators & delimiters: {:?}",
            ledger.items.iter().map(|i| &i.title).collect::<Vec<_>>()
        );
        assert!(
            ledger.items.iter().any(|it| it.title.contains("Pre-Decode Veto")),
            "Meaningful domain line must be preserved in ledger"
        );
        assert!(ledger.items.len() <= 30, "Custom instruction ledger items must remain bounded, got {}", ledger.items.len());

        let specs = manifest.get("softwareSpecs").unwrap();
        let exp_prompt = format_software_specs_prompt(specs, "expansion");
        let ui_prompt = format_software_specs_prompt(specs, "ui");
        assert!(!exp_prompt.contains("| --- | --- |"), "Expansion prompt must strip table separators");
        assert!(exp_prompt.chars().count() <= 2400, "Expansion specs prompt exceeded 7B budget: {}", exp_prompt.chars().count());
        assert!(ui_prompt.chars().count() <= 1300, "UI specs prompt exceeded 7B budget: {}", ui_prompt.chars().count());
    }

    #[test]
    fn test_scoped_manifest_planner_json_and_stack_isolation() {
        let p1 = parse_json_object_robust("```json\n{\"features\": [\"Rule firewall\"], \"entities\": [\"Policy\"]}\n```");
        assert!(p1.is_some());
        let p2 = parse_json_array_robust("[{\"path\":\"src-tauri/src/commands.rs\"},{\"path\":\"main.js\"},{\"path\":\"src/app/api/policies/route.ts\"}]").unwrap();

        let electron_clean = sanitize_planned_files_for_stack(p2.clone(), "electron");
        let electron_paths: Vec<&str> = electron_clean.iter().filter_map(|v| v.get("path").and_then(|s| s.as_str())).collect();
        assert!(!electron_paths.contains(&"src-tauri/src/commands.rs"), "Electron must strip src-tauri files");
        assert!(electron_paths.contains(&"main.js"));

        let tauri_clean = sanitize_planned_files_for_stack(p2, "tauri");
        let tauri_paths: Vec<&str> = tauri_clean.iter().filter_map(|v| v.get("path").and_then(|s| s.as_str())).collect();
        assert!(tauri_paths.contains(&"src-tauri/src/commands.rs"));
        assert!(!tauri_paths.contains(&"main.js"), "Tauri must strip Electron main.js");

        assert_eq!(
            detect_project_type(&serde_json::json!({ "platform": "desktop", "desktopRuntime": "tauri", "projectType": "electron" })),
            "tauri"
        );
        assert_eq!(
            detect_project_type(&serde_json::json!({ "platform": "desktop", "desktopRuntime": "electron", "resolvedStack": "Tauri + React" })),
            "electron"
        );

        // Verify structural spec digest preserves headings/rows across start, middle, and end of long specs
        let long_spec = format!(
            "# Intro Overview\nCore neuro-symbolic design.\n\n## Layer 0 Constitution\n| ID | Axiom |\n| --- | --- |\n| ART_01 | Safety first |\n\n{}\n\n## Section 6 Final Trace\n- Audit trail BLAKE3 JSONL with 1-Click HITL recovery.\n",
            "Filler technical paragraph detail about internal node weights and buffer thresholds. ".repeat(140)
        );
        let digest = build_structural_spec_digest(&long_spec, 1600);
        assert!(digest.chars().count() <= 1650, "Digest must stay budgeted: {}", digest.chars().count());
        assert!(digest.contains("Layer 0 Constitution"), "Missing early heading:\n{}", digest);
        assert!(digest.contains("ART_01"), "Missing table row:\n{}", digest);
        assert!(digest.contains("Section 6 Final Trace"), "Missing end section:\n{}", digest);
        assert!(!digest.contains("| --- |"), "Must skip separator rows");
    }

    #[test]
    fn test_ux_flow_differentiation_desktop_vs_domain_web_and_rich_pages() {
        let (desk_flow, desk_voice, is_desk) = resolve_ux_flow_and_copy_blueprint(
            "CircuitBench",
            "Local hardware oscilloscope and telemetry desktop workbench",
            "Hardware",
            "tauri",
        );
        assert!(is_desk);
        assert!(desk_flow.contains("DESKTOP WORKBENCH UX FLOW"));
        assert!(desk_flow.contains("ZERO marketing landing hero banners"));
        assert!(desk_voice.contains("Technical Precision"));

        let (shop_flow, shop_voice, is_desk_shop) = resolve_ux_flow_and_copy_blueprint(
            "BalkanStay",
            "Curated boutique cabins and glamping booking marketplace",
            "E-Commerce",
            "nextjs",
        );
        assert!(!is_desk_shop);
        assert!(shop_flow.contains("COMMERCE / MARKETPLACE / BOOKING"));
        assert!(shop_voice.contains("Warm Editorial"));

        let (med_flow, med_voice, _) = resolve_ux_flow_and_copy_blueprint(
            "MedFlow Clinic",
            "Patient intake, triage scheduling, and clinical records",
            "HealthTech",
            "nextjs",
        );
        assert!(med_flow.contains("HEALTHTECH / CLINICAL"));
        assert!(med_voice.contains("Trust & Clarity"));

        assert!(resolve_scoped_rich_page_rules("src/app/about/page.tsx").contains("Leadership & Engineering Grid"));
        assert!(resolve_scoped_rich_page_rules("src/app/blog/page.tsx").contains("Interactive Article Reader Modal"));
        assert!(resolve_scoped_rich_page_rules("src/app/account/page.tsx").contains("Plan & Usage"));
        assert!(resolve_scoped_rich_page_rules("src/app/pricing/page.tsx").contains("Feature Comparison Matrix"));
    }
}

/// Decides whether a UI file should use horizontal 2-pass or 3-pass scoped 7B generation
/// instead of a single monolithic prompt that exceeds the 7B effective context threshold (~3.5k tok).
pub fn select_scoped_generation_passes(
    file_path: &str,
    monolithic_prompt_tokens: usize,
    is_expo: bool,
) -> usize {
    if is_expo || monolithic_prompt_tokens <= 3500 {
        return 1;
    }
    let norm = file_path.replace('\\', "/").to_lowercase();
    if !(norm.ends_with(".tsx") || norm.ends_with(".jsx")) {
        return 1;
    }
    if norm == "src/app/layout.tsx"
        || norm == "src/app/layout.jsx"
        || norm == "app/layout.tsx"
        || norm == "app/layout.jsx"
        || norm.contains("/login/")
        || norm.contains("/register/")
    {
        return 1;
    }
    // Heavy interactive App Router pages (dashboard + feature/account pages) -> 3-pass (Architect -> Contracts -> Coder)
    if norm.ends_with("/dashboard/page.tsx")
        || norm.ends_with("/dashboard/page.jsx")
        || ((norm.starts_with("src/app/") || norm.starts_with("app/"))
            && (norm.ends_with("/page.tsx") || norm.ends_with("/page.jsx"))
            && norm != "src/app/page.tsx"
            && norm != "app/page.tsx")
    {
        return 3;
    }
    // All remaining heavy UI files (>3.5k tok.): root page.tsx, colocated src/app/** components,
    // dashboard/layout.tsx, Navbar/Footer, src/components/**, and src/renderer/** -> 2-pass (Architect -> Coder)
    if norm == "src/app/page.tsx"
        || norm == "app/page.tsx"
        || norm.starts_with("src/app/")
        || norm.starts_with("app/")
        || norm.starts_with("src/renderer/")
        || norm.contains("/components/")
        || norm.starts_with("components/")
    {
        return 2;
    }
    1
}

/// Builds a strictly bounded (<= `max_chars`) contracts slice (relevant API endpoints, hooks,
/// shared types, and valid routes) for a single UI file so 7B passes stay inside Safe context.
pub fn build_scoped_contracts_slice(
    proj_dir: &std::path::Path,
    file_path: &str,
    file_desc: &str,
    routes_ref: &str,
    max_chars: usize,
) -> String {
    let mut out = String::new();
    let haystack = format!("{} {}", file_path.replace('\\', "/"), file_desc).to_lowercase();

    // 1. Valid routes (compact)
    if !routes_ref.trim().is_empty() {
        let r_trim: String = routes_ref.trim().chars().take(700).collect();
        out.push_str(&format!("Valid App Routes:\n{}\n\n", r_trim));
    }

    // 2. Scoped API endpoints & hooks from `.axon/live_builder_guide.json`
    let lbg_path = proj_dir.join(".axon/live_builder_guide.json");
    if let Ok(raw) = std::fs::read_to_string(&lbg_path) {
        if let Ok(lbg) = serde_json::from_str::<Value>(&raw) {
            if let Some(endpoints) = lbg
                .get("sharedContracts")
                .and_then(|c| c.get("api"))
                .and_then(|a| a.get("endpoints"))
                .and_then(|e| e.as_object())
            {
                let mut matched_eps: Vec<String> = Vec::new();
                let mut all_eps: Vec<String> = Vec::new();
                for (ep, info) in endpoints {
                    let methods = info
                        .get("methods")
                        .and_then(|m| m.as_array())
                        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(","))
                        .unwrap_or_else(|| "GET,POST".to_string());
                    let line = format!("- {} [{}]", ep, methods);
                    let slug = ep.trim_start_matches("/api/").split('/').next().unwrap_or("").to_lowercase();
                    if !slug.is_empty() && (haystack.contains(&slug) || haystack.contains("dashboard")) {
                        matched_eps.push(line.clone());
                    }
                    all_eps.push(line);
                }
                let chosen = if matched_eps.is_empty() {
                    all_eps.into_iter().take(6).collect::<Vec<_>>()
                } else {
                    matched_eps.into_iter().take(8).collect::<Vec<_>>()
                };
                if !chosen.is_empty() {
                    out.push_str(&format!("API Endpoints:\n{}\n\n", chosen.join("\n")));
                }
            }

            if let Some(hooks) = lbg
                .get("sharedContracts")
                .and_then(|c| c.get("hooks"))
                .and_then(|h| h.as_object())
            {
                let mut hook_lines = Vec::new();
                for (hname, hinfo) in hooks {
                    let hpath = hinfo.get("path").and_then(|p| p.as_str()).unwrap_or("");
                    if haystack.contains(&hname.to_lowercase())
                        || haystack.contains("dashboard")
                        || hook_lines.len() < 3
                    {
                        hook_lines.push(format!("- {} (from '{}')", hname, hpath));
                    }
                }
                if !hook_lines.is_empty() {
                    out.push_str(&format!("Available Hooks:\n{}\n\n", hook_lines.into_iter().take(5).collect::<Vec<_>>().join("\n")));
                }
            }
        }
    }

    // 3. Compact exported types/interfaces summary from `src/types/index.ts`
    for types_rel in ["src/types/index.ts", "types/index.ts"] {
        let tp = proj_dir.join(types_rel);
        if let Ok(ts_src) = std::fs::read_to_string(&tp) {
            let mut type_lines = Vec::new();
            for line in ts_src.lines() {
                let t = line.trim();
                if t.starts_with("export interface ")
                    || t.starts_with("export const ")
                    || (t.starts_with("export type ") && !t.contains("CreateInput") && !t.contains("UpdateInput"))
                {
                    type_lines.push(t.to_string());
                }
            }
            if !type_lines.is_empty() {
                let summary: String = type_lines.into_iter().take(18).collect::<Vec<_>>().join("\n");
                out.push_str(&format!("Shared Types (`@/types`):\n{}\n", summary));
            }
            break;
        }
    }

    // 4. Sibling / Child UI components already on disk (so App.tsx & feature pages import real child components instead of placeholder comments)
    let norm_fp = file_path.replace('\\', "/");
    let mut sibling_dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(parent) = std::path::Path::new(&norm_fp).parent() {
        let p_abs = proj_dir.join(parent);
        if p_abs.is_dir() {
            sibling_dirs.push(p_abs);
        }
    }
    if norm_fp.to_lowercase().ends_with("renderer/app.tsx") || norm_fp.to_lowercase().ends_with("renderer/app.jsx") {
        let rc = proj_dir.join("src/renderer/components");
        if rc.is_dir() {
            sibling_dirs.push(rc);
        }
    }
    let mut sib_lines: Vec<String> = Vec::new();
    for sdir in sibling_dirs {
        if let Ok(entries) = std::fs::read_dir(&sdir) {
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            paths.sort();
            for p in paths {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext != "tsx" && ext != "jsx" {
                    continue;
                }
                let rel = p.strip_prefix(proj_dir).ok().map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                if rel.eq_ignore_ascii_case(&norm_fp)
                    || rel.ends_with("/page.tsx")
                    || rel.ends_with("/layout.tsx")
                {
                    continue;
                }
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let import_path = if let Some(rest) = rel.strip_prefix("src/") {
                    format!("@/{}", rest.trim_end_matches(".tsx").trim_end_matches(".jsx"))
                } else {
                    format!("@/{}", rel.trim_end_matches(".tsx").trim_end_matches(".jsx"))
                };
                if !stem.is_empty() {
                    sib_lines.push(format!("- `{}` from `'{}'`", stem, import_path));
                }
            }
        }
    }
    if !sib_lines.is_empty() {
        out.push_str(&format!(
            "\nExisting Child/Sibling Components (import and render these real components instead of placeholders):\n{}\n",
            sib_lines.into_iter().take(10).collect::<Vec<_>>().join("\n")
        ));
    }

    out.chars().take(max_chars).collect()
}

/// Runs a lightweight non-streaming scoped 7B micro-pass (Architect Frame or Contract Wiring).
pub(crate) async fn call_ollama_scoped_step(
    client: &reqwest::Client,
    model_id: &str,
    system_prompt: &str,
    user_prompt: &str,
    temp: f64,
    num_predict: u32,
) -> Option<(String, usize)> {
    let req_body = serde_json::json!({
        "model": model_id,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "stream": false,
        "options": build_ollama_options(model_id, temp, Some(num_predict))
    });
    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        client.post("http://127.0.0.1:11434/api/chat").json(&req_body).send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val = resp.json::<Value>().await.ok()?;
    let content = val
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())?
        .trim()
        .to_string();
    let eval_tokens = val
        .get("eval_count")
        .and_then(|n| n.as_u64())
        .map(|n| n as usize)
        .unwrap_or_else(|| content.len() / 4);
    Some((content, eval_tokens))
}

/// Classifies a local LLM generation step into empirical 7B effective-context / hallucination zones
/// (`safe`, `borderline`, `hallucination-risk`) based on peak prompt density, output length, retries, and stalls.
pub fn classify_llm_abstraction_zone(
    prompt_tokens_est: usize,
    output_tokens: usize,
    attempt: usize,
    succeeded: bool,
    loop_or_stall: bool,
) -> &'static str {
    if prompt_tokens_est > 4500 || attempt >= 3 || loop_or_stall || !succeeded {
        "hallucination-risk"
    } else if prompt_tokens_est > 2600 || output_tokens > 1400 || attempt == 2 {
        "borderline"
    } else {
        "safe"
    }
}

pub fn record_project_llm_zone(proj_dir: &Path, zone: &str) {
    let summary_path = proj_dir.join(".axon").join("llm_zone_summary.json");
    if let Some(parent) = summary_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut counts = fs::read_to_string(&summary_path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| serde_json::json!({
            "safe": 0,
            "borderline": 0,
            "hallucinationRisk": 0,
            "deterministic": 0
        }));

    let key = match zone {
        "hallucination-risk" | "hallucination" => "hallucinationRisk",
        "borderline" => "borderline",
        "deterministic" => "deterministic",
        _ => "safe",
    };
    let prev = counts.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    if let Some(obj) = counts.as_object_mut() {
        obj.insert(key.to_string(), serde_json::json!(prev + 1));
    }
    if let Ok(pretty) = serde_json::to_string_pretty(&counts) {
        let _ = fs::write(summary_path, pretty);
    }
}

pub fn parse_json_object_robust(raw: &str) -> Option<Value> {
    let cleaned = extract_code_content(raw);
    if let Ok(v) = serde_json::from_str::<Value>(cleaned.trim()) {
        if v.is_object() {
            return Some(v);
        }
    }
    if let (Some(s), Some(e)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if e > s {
            if let Ok(v) = serde_json::from_str::<Value>(&cleaned[s..=e]) {
                if v.is_object() {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub fn parse_json_array_robust(raw: &str) -> Option<Vec<Value>> {
    let cleaned = extract_code_content(raw);
    if let Ok(arr) = serde_json::from_str::<Vec<Value>>(cleaned.trim()) {
        return Some(arr);
    }
    if let (Some(s), Some(e)) = (cleaned.find('['), cleaned.rfind(']')) {
        if e > s {
            if let Ok(arr) = serde_json::from_str::<Vec<Value>>(&cleaned[s..=e]) {
                return Some(arr);
            }
        }
    }
    None
}

/// Removes stale artifacts left behind when regenerating an existing project directory under a
/// different runtime/projectType (e.g., Electron `main.js`/`preload.js` when switching to Tauri/DeepTech,
/// or `src-tauri/` when switching to Electron).
pub(crate) fn cleanup_stale_cross_runtime_artifacts(proj_dir: &Path, new_project_type: &str) -> Vec<String> {
    let mut cleaned = Vec::new();
    let low = new_project_type.trim().to_ascii_lowercase();
    let is_tauri_or_deeptech = crate::templates_tauri::is_tauri_project_type(&low)
        || matches!(low.as_str(), "deeptech-hybrid" | "rust-systems" | "python-ml");

    if is_tauri_or_deeptech {
        for rel in ["main.js", "preload.js", "src/main.js", "src/preload.js", "src-tauri/manifest.json"] {
            let target = proj_dir.join(rel);
            if target.is_file() && fs::remove_file(&target).is_ok() {
                cleaned.push(rel.to_string());
            }
        }
        let pkg_path = proj_dir.join("package.json");
        if pkg_path.is_file() {
            if let Ok(raw) = fs::read_to_string(&pkg_path) {
                if let Ok(mut pkg) = serde_json::from_str::<Value>(&raw) {
                    let mut changed = false;
                    if let Some(obj) = pkg.as_object_mut() {
                        if obj.get("main").and_then(|v| v.as_str()) == Some("main.js") {
                            obj.remove("main");
                            changed = true;
                        }
                        for section in ["dependencies", "devDependencies"] {
                            if let Some(deps) = obj.get_mut(section).and_then(|v| v.as_object_mut()) {
                                if deps.remove("electron").is_some() {
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        if let Ok(pretty) = serde_json::to_string_pretty(&pkg) {
                            if fs::write(&pkg_path, format!("{}\n", pretty)).is_ok() {
                                cleaned.push("package.json(electron)".to_string());
                            }
                        }
                    }
                }
            }
        }
    } else if low == "electron" {
        let tauri_dir = proj_dir.join("src-tauri");
        if tauri_dir.is_dir() && fs::remove_dir_all(&tauri_dir).is_ok() {
            cleaned.push("src-tauri/".to_string());
        }
    }

    cleaned
}

/// Deduplicates desktop components when a planner emits the same component basename under both
/// `src/components/<Name>.tsx` and `src/renderer/components/<Name>.tsx`.
pub(crate) fn deduplicate_desktop_component_trees(files: &mut Vec<Value>, orig_files: &[Value]) {
    let orig_src_components: std::collections::HashSet<String> = orig_files
        .iter()
        .filter_map(|f| f.get("path").and_then(|p| p.as_str()))
        .map(normalize_manifest_rel_path)
        .filter_map(|p| {
            let low = p.to_ascii_lowercase();
            low.strip_prefix("src/components/").map(|s| s.to_string())
        })
        .collect();

    let mut seen_basenames: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut keep: Vec<Value> = Vec::with_capacity(files.len());

    // Pass 1: Determine canonical path per colliding component basename.
    for item in files.iter() {
        let Some(p_raw) = item.get("path").and_then(|v| v.as_str()) else { continue };
        let norm = normalize_manifest_rel_path(p_raw);
        let low = norm.to_ascii_lowercase();
        let key_opt = low
            .strip_prefix("src/components/")
            .map(|rest| (rest.to_string(), low.clone()))
            .or_else(|| {
                low.strip_prefix("src/renderer/components/")
                    .map(|rest| (rest.to_string(), low.clone()))
            });
        if let Some((basename, full_low)) = key_opt {
            if let Some(existing) = seen_basenames.get(&basename) {
                if existing != &full_low && orig_src_components.contains(&basename) && full_low.starts_with("src/components/") {
                    seen_basenames.insert(basename, full_low);
                }
            } else {
                seen_basenames.insert(basename, full_low);
            }
        }
    }

    // Pass 2: Retain only the canonical entry for each component basename.
    let mut emitted: std::collections::HashSet<String> = std::collections::HashSet::new();
    for item in files.drain(..) {
        let Some(p_raw) = item.get("path").and_then(|v| v.as_str()) else {
            keep.push(item);
            continue;
        };
        let norm = normalize_manifest_rel_path(p_raw);
        let low = norm.to_ascii_lowercase();
        let basename_opt = low
            .strip_prefix("src/components/")
            .or_else(|| low.strip_prefix("src/renderer/components/"))
            .map(|s| s.to_string());
        if let Some(basename) = basename_opt {
            let chosen = seen_basenames.get(&basename).map(|s| s.as_str()).unwrap_or("");
            if chosen == low && emitted.insert(low) {
                keep.push(item);
            }
        } else {
            keep.push(item);
        }
    }
    *files = keep;
}

/// Filters cross-stack leakage (`src-tauri/*`/`*.rs` out of Electron, `main.js`/`preload.js` out of Tauri)
/// and deduplicates file entries by normalized path while preserving order.
pub fn sanitize_planned_files_for_stack(files: Vec<Value>, project_type: &str) -> Vec<Value> {
    let is_tauri = crate::templates_tauri::is_tauri_project_type(project_type);
    let is_electron = project_type.eq_ignore_ascii_case("electron");
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in files {
        let Some(p_raw) = item.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let norm = normalize_manifest_rel_path(p_raw);
        let low = norm.to_ascii_lowercase();
        if low.is_empty() {
            continue;
        }
        if is_electron && (low.starts_with("src-tauri/") || low == "cargo.toml" || low.ends_with(".rs")) {
            continue;
        }
        if is_tauri && (low == "main.js" || low == "preload.js" || low == "src/main.js" || low == "src/preload.js") {
            continue;
        }
        if seen.insert(low) {
            out.push(item);
        }
    }
    out
}

pub(crate) fn emit_manifest_planner_metric(
    label: &str,
    model_id: &str,
    prompt_chars: usize,
    output_tokens: usize,
    duration_ms: u64,
    succeeded: bool,
) {
    let prompt_tok = (prompt_chars + 3) / 4;
    let zone = classify_llm_abstraction_zone(prompt_tok, output_tokens, 1, succeeded, false);
    println!(
        "__AXON_LLM_METRIC__:{}",
        serde_json::json!({
            "file": label,
            "mode": "llm",
            "strategy": "3-pass-manifest-planner",
            "passes": 1,
            "model": model_id,
            "attempt": 1,
            "promptTokensEst": prompt_tok,
            "monolithicPromptTokensEst": prompt_tok,
            "cumulativePromptTokens": prompt_tok,
            "outputTokens": output_tokens,
            "totalTokens": prompt_tok + output_tokens,
            "zone": zone,
            "passedFirstTry": succeeded,
            "durationMs": duration_ms,
            "validationError": if succeeded { Value::Null } else { serde_json::json!("planner step parse failed") }
        })
    );
}

/// Builds a compact structural digest across ALL sections of a long Markdown specification
/// (preserving the opening intro, headings `#..###`, non-separator table rows, and key bullets)
/// so the 7B P1 planner covers the entire system within a Safe-zone token budget.
pub fn build_structural_spec_digest(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        return raw.to_string();
    }
    let intro: String = raw.lines().take(6).collect::<Vec<_>>().join("\n");
    let mut lines_out: Vec<String> = Vec::new();
    let mut used_chars = 0usize;
    let push_line = |l: &str, out: &mut Vec<String>, used: &mut usize| -> bool {
        let trimmed = l.trim();
        if trimmed.is_empty() {
            return true;
        }
        // Skip pure Markdown table separators like `| --- | --- |` or `---`
        let stripped: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if !stripped.is_empty() && stripped.chars().all(|c| matches!(c, '|' | '-' | ':' | '_' | '=')) {
            return true;
        }
        let clipped: String = trimmed.chars().take(200).collect();
        let next_cost = clipped.chars().count() + 1;
        if *used + next_cost > max_chars {
            return false;
        }
        if !out.contains(&clipped) {
            *used += next_cost;
            out.push(clipped);
        }
        true
    };

    for l in intro.lines() {
        if !push_line(l, &mut lines_out, &mut used_chars) {
            break;
        }
    }
    // Pass 1: collect all section headings and key structured rows across the entire document
    for line in raw.lines().skip(6) {
        let t = line.trim();
        let is_heading = t.starts_with('#');
        let is_table_row = t.starts_with('|') && t.matches('|').count() >= 3;
        let is_bullet = t.starts_with("- ") || t.starts_with("* ") || t.chars().next().map_or(false, |c| c.is_ascii_digit() && t.contains(". "));
        if is_heading || is_table_row || is_bullet {
            if !push_line(t, &mut lines_out, &mut used_chars) {
                break;
            }
        }
    }
    lines_out.join("\n")
}

/// Safe-zone 3-step manifest analysis & architecture planner (P1 semantics -> P2 backend/engine -> P3 UI/hooks).
/// Keeps every 7B prompt under ~1,800 tokens (`safe` zone) and replaces noisy Markdown-line feature ledgers
/// with clean LLM-extracted semantic features. Falls back cleanly (`None`) to monolithic expansion if Ollama fails.
#[allow(clippy::too_many_arguments)]
async fn run_scoped_manifest_planning(
    client: &reqwest::Client,
    model_id: &str,
    name: &str,
    project_description: &str,
    project_type: &str,
    resolved_platform: &str,
    software_specs_block: &str,
    orig_files: &[Value],
    feature_ledger: &mut FeatureLedger,
    proj_dir: &Path,
) -> Option<Vec<Value>> {
    let distilled_desc: String = project_description.chars().take(900).collect();
    let distilled_specs = build_structural_spec_digest(software_specs_block, 3600);

    // ── Step P1: Semantic Feature, Entity & Domain Engine Extractor (Safe zone) ──
    let t_p1 = std::time::Instant::now();
    let mt_directive = crate::multi_tenant::load_multi_tenant_config(proj_dir)
        .map(|cfg| crate::multi_tenant::build_multi_tenant_prompt_directive(&cfg))
        .unwrap_or_default();
    let p1_sys = "You are a Senior Domain Analyst. Respond ONLY with a single raw JSON object. No markdown fences.";
    let p1_usr = format!(
        "Project: {} ({} / {})\nDescription: {}\n{}\n{}\n\nExtract the concrete product architecture covering ALL numbered sections/layers above as JSON:\n{{\n  \"features\": [\"8 to 14 concrete functional subsystems/algorithms covering every section\"],\n  \"entities\": [\"3 to 7 domain Prisma model names in PascalCase\"],\n  \"engines\": [\"2 to 5 concrete domain logic modules, e.g. src/lib/engine/evaluator.ts, src/lib/engine/sanitizer.ts\"],\n  \"apiEndpoints\": [\"/api/<resource> endpoints needed by UI\"]\n}}",
        name, resolved_platform, project_type, distilled_desc, distilled_specs, mt_directive
    );
    let p1_chars = p1_sys.chars().count() + p1_usr.chars().count();
    let p1_res = call_ollama_scoped_step(client, model_id, p1_sys, &p1_usr, 0.1, 1200).await;
    let (p1_json, p1_out_tok) = match p1_res {
        Some((raw, tok)) => match parse_json_object_robust(&raw) {
            Some(obj) => {
                emit_manifest_planner_metric("manifest:p1-semantics", model_id, p1_chars, tok, t_p1.elapsed().as_millis() as u64, true);
                (obj, tok)
            }
            None => {
                emit_manifest_planner_metric("manifest:p1-semantics", model_id, p1_chars, tok, t_p1.elapsed().as_millis() as u64, false);
                return None;
            }
        },
        None => {
            emit_manifest_planner_metric("manifest:p1-semantics", model_id, p1_chars, 0, t_p1.elapsed().as_millis() as u64, false);
            return None;
        }
    };
    let _ = p1_out_tok;

    let sem_features: Vec<String> = p1_json
        .get("features")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| s.chars().count() >= 6)
                .take(16)
                .collect()
        })
        .unwrap_or_default();
    if sem_features.len() >= 3 {
        feature_ledger.items = sem_features
            .iter()
            .enumerate()
            .map(|(i, title)| FeatureLedgerItem {
                id: format!("F{:02}", i + 1),
                title: title.clone(),
                source: "semantic_p1".to_string(),
                status: "planned".to_string(),
                mapped_files: Vec::new(),
            })
            .collect();
        feature_ledger.total_features = feature_ledger.items.len();
        feature_ledger.mapped_features = 0;
        feature_ledger.implemented_features = 0;
        feature_ledger.coverage_pct = 0.0;
        save_feature_ledger(proj_dir, feature_ledger);
    }

    let entities_json = p1_json.get("entities").cloned().unwrap_or_else(|| serde_json::json!([]));
    let engines_json = p1_json.get("engines").cloned().unwrap_or_else(|| serde_json::json!([]));
    let apis_json = p1_json.get("apiEndpoints").cloned().unwrap_or_else(|| serde_json::json!([]));

    // ── Step P2: Backend, Data, Engine & API File Planner (Safe zone) ──
    let is_tauri = crate::templates_tauri::is_tauri_project_type(project_type);
    let backend_rules = if is_tauri {
        "Target is RUST DESKTOP (TAURI v2 + Next.js):\n\
         - Include `src-tauri/src/commands.rs` (Tauri v2 Rust commands), `src/lib/tauriBridge.ts`, `prisma/schema.prisma`, `src/types/index.ts`, pure TypeScript engine modules `src/lib/engine/*.ts` (matching the Domain Engines list), `src/app/api/register/route.ts`, and real `src/app/api/<resource>/route.ts` routes.\n\
         - NEVER include `main.js` or `preload.js`."
    } else if project_type.eq_ignore_ascii_case("electron") {
        "Target is ELECTRON DESKTOP (Node.js + Next.js):\n\
         - Include `prisma/schema.prisma`, `src/types/index.ts`, pure TypeScript domain modules `src/lib/engine/*.ts`, `src/app/api/register/route.ts`, and `src/app/api/<resource>/route.ts` for EVERY endpoint.\n\
         - NEVER include `src-tauri/*`, `Cargo.toml`, or `.rs` files."
    } else {
        "Target is NEXT.JS WEB:\n\
         - Include `prisma/schema.prisma`, `src/types/index.ts`, `src/lib/engine/*.ts`, `src/app/api/register/route.ts`, and `src/app/api/<resource>/route.ts` for EVERY endpoint."
    };

    let t_p2 = std::time::Instant::now();
    let p2_sys = "You are a Senior Backend & Data Architect. Output ONLY a JSON array of objects `{path, description, language}`. No markdown.";
    let p2_usr = format!(
        "Project: {} ({})\nEntities: {}\nDomain Engines: {}\nAPI Endpoints: {}\n{}\n\nReturn ONLY backend, schema, types, engine, and `/api/**/route.ts` files (6 to 14 files).",
        name, project_type, entities_json, engines_json, apis_json, backend_rules
    );
    let p2_chars = p2_sys.chars().count() + p2_usr.chars().count();
    let mut p2_files = match call_ollama_scoped_step(client, model_id, p2_sys, &p2_usr, 0.1, 1400).await {
        Some((raw, tok)) => match parse_json_array_robust(&raw) {
            Some(arr) => {
                emit_manifest_planner_metric("manifest:p2-backend", model_id, p2_chars, tok, t_p2.elapsed().as_millis() as u64, true);
                arr
            }
            None => {
                emit_manifest_planner_metric("manifest:p2-backend", model_id, p2_chars, tok, t_p2.elapsed().as_millis() as u64, false);
                return None;
            }
        },
        None => {
            emit_manifest_planner_metric("manifest:p2-backend", model_id, p2_chars, 0, t_p2.elapsed().as_millis() as u64, false);
            return None;
        }
    };

    let p2_paths: Vec<String> = p2_files
        .iter()
        .filter_map(|f| f.get("path").and_then(|p| p.as_str()).map(|s| s.to_string()))
        .collect();

    // ── Step P3: UI Pages, Hooks & Components Planner (Safe zone) ──
    let t_p3 = std::time::Instant::now();
    let orig_paths: Vec<String> = orig_files
        .iter()
        .filter_map(|f| f.get("path").and_then(|p| p.as_str()).map(|s| s.to_string()))
        .take(20)
        .collect();
    let dom_key = crate::variant_cache::resolve_project_domain_key(Some(proj_dir), name, project_description, "");
    let ui_rules = if is_tauri || project_type.eq_ignore_ascii_case("electron") {
        "- TARGET IS A NATIVE DESKTOP WORKBENCH: Omit marketing pages (`/about`, `/blog`, `/pricing`).\n\
         - Include `src/app/page.tsx` (direct interactive desktop workbench entry), `src/app/dashboard/layout.tsx`, `src/app/dashboard/page.tsx`, `src/app/account/page.tsx`, `src/app/login/page.tsx`, `src/app/register/page.tsx`, domain hooks `src/hooks/*.ts`, and flat components under `src/renderer/components/*.tsx` + `src/renderer/App.tsx`.\n\
         - NEVER duplicate the same component basename under both `src/components/` and `src/renderer/components/`.\n\
         - Components must call ONLY the exact API endpoints or backend paths from P2.".to_string()
    } else {
        let domain_extra = match dom_key {
            "ecommerce" => "src/app/catalog/page.tsx, src/app/bookings/page.tsx, src/app/about/page.tsx, src/app/blog/page.tsx",
            "health" => "src/app/appointments/page.tsx, src/app/specialists/page.tsx, src/app/about/page.tsx, src/app/blog/page.tsx",
            "fintech" => "src/app/ledger/page.tsx, src/app/pricing/page.tsx, src/app/about/page.tsx",
            "iot" => "src/app/telemetry/page.tsx, src/app/fleet/page.tsx, src/app/about/page.tsx",
            "devtools" => "src/app/playground/page.tsx, src/app/pricing/page.tsx, src/app/blog/page.tsx",
            "editorial" => "src/app/blog/page.tsx, src/app/about/page.tsx",
            _ => "src/app/pricing/page.tsx, src/app/about/page.tsx, src/app/blog/page.tsx",
        };
        format!(
            "- Domain UI Flow ({}): Include `src/app/page.tsx`, `src/app/dashboard/layout.tsx`, `src/app/dashboard/page.tsx`, rich domain pages ({}), `src/app/account/page.tsx`, `src/app/login/page.tsx`, `src/app/register/page.tsx`, hooks `src/hooks/*.ts`, and 3-5 focused domain components under `src/components/<section>/<Name>.tsx`.\n\
             - NEVER use route group folders with parentheses like `(workspace)/`.",
            dom_key, domain_extra
        )
    };

    let p3_sys = "You are a Senior Frontend Product Architect. Output ONLY a JSON array of objects `{path, description, language}`. No markdown.";
    let p3_usr = format!(
        "Project: {} ({})\nFeatures: {}\nAvailable Backend/API Paths: {}\nAPI Endpoints: {}\nOriginal Skeleton Paths: {}\n{}\n\nReturn ONLY UI pages, layouts, hooks, and components (10 to 18 files) covering every feature.",
        name,
        project_type,
        serde_json::to_string(&sem_features).unwrap_or_default(),
        serde_json::to_string(&p2_paths).unwrap_or_default(),
        apis_json,
        serde_json::to_string(&orig_paths).unwrap_or_default(),
        ui_rules
    );
    let p3_usr = if mt_directive.is_empty() {
        p3_usr
    } else {
        format!("{}\n{}", p3_usr, mt_directive)
    };
    let p3_chars = p3_sys.chars().count() + p3_usr.chars().count();
    let mut p3_files = match call_ollama_scoped_step(client, model_id, p3_sys, &p3_usr, 0.15, 1800).await {
        Some((raw, tok)) => match parse_json_array_robust(&raw) {
            Some(arr) => {
                emit_manifest_planner_metric("manifest:p3-ui", model_id, p3_chars, tok, t_p3.elapsed().as_millis() as u64, true);
                arr
            }
            None => {
                emit_manifest_planner_metric("manifest:p3-ui", model_id, p3_chars, tok, t_p3.elapsed().as_millis() as u64, false);
                return None;
            }
        },
        None => {
            emit_manifest_planner_metric("manifest:p3-ui", model_id, p3_chars, 0, t_p3.elapsed().as_millis() as u64, false);
            return None;
        }
    };

    let mut combined = Vec::with_capacity(orig_files.len() + p2_files.len() + p3_files.len());
    combined.extend(orig_files.iter().cloned());
    combined.append(&mut p2_files);
    combined.append(&mut p3_files);

    let merged = merge_expanded_manifest_files(orig_files, combined);
    let mut sanitized = sanitize_planned_files_for_stack(merged, project_type);
    if is_tauri || project_type.eq_ignore_ascii_case("electron") {
        deduplicate_desktop_component_trees(&mut sanitized, orig_files);
    }
    if sanitized.len() >= 4 {
        debug_log_to_file(format!(
            "[Orchestrator] 3-Step Safe-Zone Manifest Planner succeeded: {} files ({} semantic features).",
            sanitized.len(),
            sem_features.len()
        ));
        Some(sanitized)
    } else {
        None
    }
}

