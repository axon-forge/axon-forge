//! Deterministic Tauri v2 (Rust Desktop) infrastructure templates, sanitizers,
//! command reconciler (`tauri::generate_handler![...]`), and browser-preview bridge.
//!
//! Configuration, Cargo manifests, capabilities, and Rust/Web fallback glue are generated
//! deterministically (0 LLM tokens), keeping compact 7B models focused on domain
//! Rust commands (`src-tauri/src/commands.rs`) and UI/API code inside the Safe token zone.

use std::path::{Path, PathBuf};

/// Returns `true` when the manifest `projectType` targets a Rust / Tauri v2 desktop app.
pub fn is_tauri_project_type(project_type: &str) -> bool {
    matches!(
        project_type.trim().to_ascii_lowercase().as_str(),
        "tauri" | "rust" | "rust-desktop" | "rust_desktop" | "tauri-v2" | "tauri2"
    )
}

/// Returns `true` when `proj_dir` contains a Rust / Tauri project under `src-tauri/`.
pub fn is_tauri_project_dir(proj_dir: &Path) -> bool {
    let cargo_path = proj_dir.join("src-tauri").join("Cargo.toml");
    if !cargo_path.is_file() {
        return false;
    }
    if proj_dir.join("src-tauri").join("tauri.conf.json").is_file() {
        return true;
    }
    std::fs::read_to_string(&cargo_path)
        .map(|s| s.to_ascii_lowercase().contains("tauri"))
        .unwrap_or(false)
}

/// Shared `CARGO_TARGET_DIR` cache path under local app data so repeated generated Tauri v2
/// desktop projects reuse compiled dependencies (`cargo check` drops from ~3m to ~5–15s).
pub fn shared_tauri_target_dir() -> PathBuf {
    let base = crate::project::get_base_dir();
    base.parent()
        .map(|p| p.join("tauri-target-cache"))
        .unwrap_or_else(|| std::env::temp_dir().join("axiom-forge-tauri-target-cache"))
}

fn to_tauri_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !slug.is_empty() {
            slug.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = slug.trim_matches('_').to_string();
    if trimmed.is_empty() || trimmed.chars().next().map_or(true, |c| c.is_ascii_digit()) {
        format!("axiom_{}", trimmed)
    } else {
        trimmed
    }
}

fn to_tauri_kebab(raw: &str) -> String {
    to_tauri_slug(raw).replace('_', "-")
}

/// Locked Next.js + Tauri v2 `@tauri-apps/*` dependency/script defaults for `package.json`.
pub fn tauri_default_package_merge() -> serde_json::Value {
    serde_json::json!({
        "dependencies": {
            "next": "14.2.35",
            "react": "^18.2.0",
            "react-dom": "^18.2.0",
            "next-auth": "^4.24.7",
            "@auth/prisma-adapter": "^1.0.12",
            "@prisma/client": "5.22.0",
            "@tauri-apps/api": "^2",
            "@tauri-apps/plugin-opener": "^2",
            "lucide-react": "^0.460.0",
            "clsx": "^2.1.1",
            "tailwind-merge": "^2.3.0",
            "zod": "^3.23.8",
            "bcryptjs": "^2.4.3"
        },
        "devDependencies": {
            "@tauri-apps/cli": "^2",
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
            "tauri:dev": "tauri dev",
            "tauri:build": "tauri build"
        }
    })
}

pub fn render_tauri_cargo_toml(project_name: &str) -> String {
    let pkg_name = to_tauri_kebab(project_name);
    let lib_name = format!("{}_lib", to_tauri_slug(project_name));
    format!(
        r#"[package]
name = "{pkg_name}"
version = "0.1.0"
description = "{desc}"
authors = ["Axon Forge"]
edition = "2021"

[lib]
name = "{lib_name}"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = {{ version = "2", features = [] }}

[dependencies]
tauri = {{ version = "2", features = [] }}
tauri-plugin-opener = "2"
serde = {{ version = "1", features = ["derive"] }}
serde_json = "1"
tokio = {{ version = "1", features = ["full"] }}
"#,
        pkg_name = pkg_name,
        desc = project_name.replace('"', "'"),
        lib_name = lib_name
    )
}

pub fn render_tauri_conf_json(project_name: &str) -> String {
    let kebab = to_tauri_kebab(project_name);
    let safe_title = project_name.replace('"', "'");
    serde_json::to_string_pretty(&serde_json::json!({
        "$schema": "https://schema.tauri.app/config/2",
        "productName": safe_title,
        "version": "0.1.0",
        "identifier": format!("com.axonforge.{}", kebab.replace('-', "")),
        "build": {
            "beforeDevCommand": "npm run dev",
            "devUrl": "http://localhost:3000",
            "beforeBuildCommand": "npm run build",
            "frontendDist": "../.next"
        },
        "app": {
            "windows": [
                {
                    "title": safe_title,
                    "width": 1280,
                    "height": 820
                }
            ],
            "security": {
                "csp": null
            }
        }
    }))
    .unwrap_or_default()
        + "\n"
}

pub fn render_tauri_build_rs() -> String {
    "fn main() {\n    tauri_build::build()\n}\n".to_string()
}

pub fn render_tauri_capabilities_default_json() -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "$schema": "../gen/schemas/desktop-schema.json",
        "identifier": "default",
        "description": "Capability for the main window",
        "windows": ["main"],
        "permissions": [
            "core:default",
            "opener:default"
        ]
    }))
    .unwrap_or_default()
        + "\n"
}

pub fn render_tauri_main_rs(project_name: &str) -> String {
    let lib_name = format!("{}_lib", to_tauri_slug(project_name));
    format!(
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\nfn main() {{\n    {}::run()\n}}\n",
        lib_name
    )
}

pub fn render_tauri_lib_rs() -> String {
    r#"pub mod commands;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![commands::get_app_info])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
"#
    .to_string()
}

pub fn render_tauri_default_commands_rs(project_name: &str) -> String {
    format!(
        r#"use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AppInfo {{
    pub name: String,
    pub runtime: String,
    pub version: String,
}}

#[tauri::command]
pub fn get_app_info() -> Result<AppInfo, String> {{
    Ok(AppInfo {{
        name: "{}".to_string(),
        runtime: "tauri-v2-rust".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }})
}}
"#,
        project_name.replace('"', "'")
    )
}

pub fn render_tauri_bridge_ts() -> String {
    r#"// Dual-mode bridge: uses native Tauri v2 `invoke` inside desktop window,
// and gracefully falls back to Next.js `/api/...` routes inside browser preview iframes.
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function invokeOrFetch<T = any>(
  command: string,
  args: Record<string, any> = {},
  fallbackApiPath?: string,
  fetchInit?: RequestInit
): Promise<T> {
  if (isTauriRuntime()) {
    const { invoke } = await import('@tauri-apps/api/core');
    return await invoke<T>(command, args);
  }
  const target = fallbackApiPath || `/api/${command.replace(/_/g, '-')}`;
  const res = await fetch(target, {
    headers: { 'Content-Type': 'application/json', ...(fetchInit?.headers || {}) },
    ...fetchInit,
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} on ${target}`);
  }
  return (await res.json()) as T;
}
"#
    .to_string()
}

/// Ensures all deterministic Tauri v2 files exist under `src-tauri/` and `src/lib/tauriBridge.ts`.
/// Never overwrites an already-authored non-empty `src-tauri/src/commands.rs`.
pub fn ensure_tauri_v2_scaffold(proj_dir: &Path, project_name: &str) {
    let tauri_dir = proj_dir.join("src-tauri");
    let src_dir = tauri_dir.join("src");
    let caps_dir = tauri_dir.join("capabilities");
    let icons_dir = tauri_dir.join("icons");
    let _ = std::fs::create_dir_all(&src_dir);
    let _ = std::fs::create_dir_all(&caps_dir);
    let _ = std::fs::create_dir_all(&icons_dir);
    let _ = std::fs::create_dir_all(proj_dir.join("src/lib"));

    let write_if_missing_or_placeholder = |path: &Path, content: String, force_if_v1: bool| {
        let should_write = if !path.is_file() {
            true
        } else if let Ok(existing) = std::fs::read_to_string(path) {
            existing.trim().is_empty()
                || (force_if_v1
                    && (existing.contains("\"1.")
                        || existing.contains("'1.")
                        || existing.contains("features = [\"api-all\"]")
                        || existing.contains("wasm-bindgen-cli")))
        } else {
            true
        };
        if should_write {
            let _ = std::fs::write(path, content);
        }
    };

    write_if_missing_or_placeholder(&tauri_dir.join("Cargo.toml"), render_tauri_cargo_toml(project_name), true);
    write_if_missing_or_placeholder(&tauri_dir.join("tauri.conf.json"), render_tauri_conf_json(project_name), false);
    write_if_missing_or_placeholder(&tauri_dir.join("build.rs"), render_tauri_build_rs(), false);
    write_if_missing_or_placeholder(&caps_dir.join("default.json"), render_tauri_capabilities_default_json(), false);
    write_if_missing_or_placeholder(&src_dir.join("main.rs"), render_tauri_main_rs(project_name), false);
    write_if_missing_or_placeholder(&src_dir.join("lib.rs"), render_tauri_lib_rs(), false);
    write_if_missing_or_placeholder(&src_dir.join("commands.rs"), render_tauri_default_commands_rs(project_name), false);
    write_if_missing_or_placeholder(&proj_dir.join("src/lib/tauriBridge.ts"), render_tauri_bridge_ts(), false);

    // Ensure valid Windows/desktop icons under src-tauri/icons/ so `tauri_build::build()` succeeds cleanly.
    let icon_ico_path = icons_dir.join("icon.ico");
    let icon_32_path = icons_dir.join("32x32.png");
    let icon_128_path = icons_dir.join("128x128.png");
    let needs_ico = !icon_ico_path.is_file() || std::fs::metadata(&icon_ico_path).map(|m| m.len() == 0).unwrap_or(true);
    if needs_ico {
        let public_ico = proj_dir.join("public").join("favicon.ico");
        if public_ico.is_file() && std::fs::metadata(&public_ico).map(|m| m.len() > 22).unwrap_or(false) {
            let _ = std::fs::copy(&public_ico, &icon_ico_path);
        }
    }
    let still_needs_ico = !icon_ico_path.is_file() || std::fs::metadata(&icon_ico_path).map(|m| m.len() == 0).unwrap_or(true);
    let needs_32 = !icon_32_path.is_file() || std::fs::metadata(&icon_32_path).map(|m| m.len() == 0).unwrap_or(true);
    let needs_128 = !icon_128_path.is_file() || std::fs::metadata(&icon_128_path).map(|m| m.len() == 0).unwrap_or(true);
    if still_needs_ico || needs_32 || needs_128 {
        let fallback_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#4f46e5"/><path d="M20 44L32 18L44 44M25 35H39" stroke="#ffffff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##;
        if let Ok(png32) = crate::brand_logo::rasterize_svg_to_png(fallback_svg, 32, 32) {
            if needs_32 {
                let _ = std::fs::write(&icon_32_path, &png32);
            }
            if still_needs_ico {
                let ico_bytes = crate::brand_logo::build_multi_size_ico(&[(32u8, png32)]);
                let _ = std::fs::write(&icon_ico_path, ico_bytes);
            }
        }
        if needs_128 {
            if let Ok(png128) = crate::brand_logo::rasterize_svg_to_png(fallback_svg, 128, 128) {
                let _ = std::fs::write(&icon_128_path, png128);
            }
        }
    }
}

/// Sanitizes generated Rust Tauri v2 source files (cleans Tauri v1 leaks, ensures `use tauri::Emitter;`
/// when `.emit(` is used, removes accidental JS/Electron leakage).
pub fn sanitize_rust_tauri_file(rel_path: &str, content: &str) -> String {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if !norm.ends_with(".rs") {
        return content.to_string();
    }
    let mut out = content.to_string();
    out = out
        .replace("window.electronAPI", "// removed window.electronAPI reference")
        .replace("tauri::api::", "tauri::");

    // Normalize bare `#[command]` attribute to `#[tauri::command]` and drop unused `use tauri::command;`
    if out.contains("#[command]") {
        if let Ok(re_bare_cmd) = regex::Regex::new(r"(?m)^(\s*)#\[command\]") {
            out = re_bare_cmd.replace_all(&out, "${1}#[tauri::command]").into_owned();
        }
    }
    if !out.contains("#[command]") && out.contains("use tauri::command") {
        if let Ok(re_unused_use) = regex::Regex::new(r"(?m)^\s*use\s+tauri::command;\s*\r?\n?") {
            out = re_unused_use.replace_all(&out, "").into_owned();
        }
    }

    // In commands.rs, promote top-level private `struct` / `enum` to `pub struct` / `pub enum`
    // so public #[tauri::command] IPC signatures never fail with E0446.
    if norm.ends_with("/commands.rs") {
        if let Ok(re_priv_type) = regex::Regex::new(r"(?m)^([ \t]*)(struct|enum)\s+([A-Z][a-zA-Z0-9_]*)") {
            out = re_priv_type.replace_all(&out, "${1}pub ${2} ${3}").into_owned();
        }
    }

    // Strip invalid Tauri v1 `Emitter::get(&tauri::api::app::global_state())` hallucinations
    if out.contains("Emitter::get(") {
        if let Ok(re_emitter_get) = regex::Regex::new(r"(?m)^.*Emitter::get\(.*\r?\n?") {
            out = re_emitter_get.replace_all(&out, "").into_owned();
        }
    }

    if out.contains(".emit(") && !out.contains("tauri::Emitter") {
        out = format!("use tauri::Emitter;\n{}", out);
    }

    // Strip any accidental `fn main()` from `commands.rs`
    if norm.ends_with("/commands.rs") && out.contains("fn main()") {
        if let Ok(re_main) = regex::Regex::new(r"(?s)\n\s*(?:pub\s+)?fn\s+main\s*\(\s*\)\s*\{[^}]*\}\s*") {
            out = re_main.replace_all(&out, "\n").into_owned();
        }
    }

    // Promote synchronous `fn` / `pub fn` to `pub async fn` when its balanced body uses `.await`,
    // strip premature `?` before `.map_err(...)`, and flatten nested `Result<Result<T, E>, String>`
    // from `tokio::task::spawn_blocking(...)` calls.
    if out.contains(".await") {
        if let Ok(re_early_q) = regex::Regex::new(r"\.await\?(\s*)\.map_err\(") {
            out = re_early_q.replace_all(&out, ".await${1}.map_err(").into_owned();
        }

        if let Ok(re_fn_head) = regex::Regex::new(r"(?m)^(\s*)(pub\s+)?fn\s+([a-zA-Z_][a-zA-Z0-9_]*)") {
            let mut replacements: Vec<(usize, usize, String)> = Vec::new();
            for cap in re_fn_head.captures_iter(&out) {
                let m = cap.get(0).unwrap();
                let sig_start = m.start();
                let mut idx = m.end();
                let bytes = out.as_bytes();
                let mut open_brace = None;
                while idx < bytes.len() {
                    if bytes[idx] == b'{' {
                        open_brace = Some(idx);
                        break;
                    }
                    idx += 1;
                }
                let Some(brace_idx) = open_brace else { continue };
                let mut depth = 0i32;
                let mut end_idx = brace_idx;
                while end_idx < bytes.len() {
                    match bytes[end_idx] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    end_idx += 1;
                }
                let body_end = (end_idx + 1).min(out.len());
                let body = &out[brace_idx..body_end];
                if body.contains(".await") {
                    let indent = &cap[1];
                    let fn_name = &cap[3];
                    replacements.push((sig_start, m.end(), format!("{}pub async fn {}", indent, fn_name)));
                }
            }
            for (s, e, rep) in replacements.into_iter().rev() {
                out.replace_range(s..e, &rep);
            }
        }

        if out.contains("spawn_blocking(") && out.contains("-> Result<") {
            out = flatten_spawn_blocking_nested_results(&out);
        }
    }

    // In commands.rs, cast bare `u32` identifiers inside `u64` struct field arithmetic
    // (e.g. `memory_usage: 1024 * 1024 * pid` where `pid: u32`) to `(pid as u64)` so E0308 never occurs.
    if norm.ends_with("/commands.rs") && out.contains(": u64") && out.contains(": u32") {
        out = cast_u32_idents_in_u64_struct_fields(&out);
    }

    out
}

fn find_balanced_paren_end(src: &str, open_paren_idx: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    if open_paren_idx >= bytes.len() || bytes[open_paren_idx] != b'(' {
        return None;
    }
    let mut depth = 0i32;
    let mut i = open_paren_idx;
    let mut in_str: Option<u8> = None;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_str = None;
            }
        } else {
            match b {
                b'"' => in_str = Some(b'"'),
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn flatten_spawn_blocking_nested_results(src: &str) -> String {
    let re_map_err_tail = regex::Regex::new(
        r"^\s*\.await\s*\.map_err\(\s*\|([a-zA-Z_][a-zA-Z0-9_]*)\|\s*[a-zA-Z_][a-zA-Z0-9_]*\.to_string\(\)\s*\)",
    )
    .ok();
    let re_bare_await_tail = regex::Regex::new(r"^(\s*\.await)(\s*(?:\r?\n\s*\}|;))").ok();

    let mut out = src.to_string();
    let mut search_from = 0usize;
    while let Some(rel) = out[search_from..].find("spawn_blocking(") {
        let call_start = search_from + rel;
        let open_paren = call_start + "spawn_blocking".len();
        let Some(close_paren) = find_balanced_paren_end(&out, open_paren) else {
            search_from = open_paren + 1;
            continue;
        };
        let closure_body = &out[open_paren + 1..close_paren];
        let closure_returns_result = closure_body.contains("Ok(") || closure_body.contains("Err(");
        if !closure_returns_result {
            search_from = close_paren + 1;
            continue;
        }
        let suffix_start = close_paren + 1;
        let suffix = &out[suffix_start..];
        if let Some(ref re_me) = re_map_err_tail {
            if let Some(m) = re_me.find(suffix) {
                let after_me = suffix[m.end()..].trim_start();
                if !after_me.starts_with(".and_then(")
                    && !after_me.starts_with('?')
                    && !after_me.starts_with(".unwrap_or")
                {
                    let insert_at = suffix_start + m.end();
                    out.insert_str(insert_at, ".and_then(|r| r)");
                    search_from = insert_at + ".and_then(|r| r)".len();
                    continue;
                }
            }
        }
        if let Some(ref re_bare) = re_bare_await_tail {
            if let Some(caps) = re_bare.captures(suffix) {
                let await_end = caps.get(1).map_or(0, |m| m.end());
                let insert_at = suffix_start + await_end;
                let rep = ".map_err(|e| e.to_string()).and_then(|r| r)";
                out.insert_str(insert_at, rep);
                search_from = insert_at + rep.len();
                continue;
            }
        }
        search_from = suffix_start;
    }
    out
}

fn cast_u32_idents_in_u64_struct_fields(src: &str) -> String {
    let mut u64_fields: Vec<String> = Vec::new();
    let mut u32_idents: Vec<String> = Vec::new();
    if let Ok(re_u64) = regex::Regex::new(r"(?m)^\s*(?:pub\s+)?([a-zA-Z_][a-zA-Z0-9_]*)\s*:\s*u64\b") {
        for cap in re_u64.captures_iter(src) {
            let name = cap[1].to_string();
            if !u64_fields.contains(&name) {
                u64_fields.push(name);
            }
        }
    }
    if let Ok(re_u32) = regex::Regex::new(r"\b([a-zA-Z_][a-zA-Z0-9_]*)\s*:\s*u32\b") {
        for cap in re_u32.captures_iter(src) {
            let name = cap[1].to_string();
            if !u32_idents.contains(&name) {
                u32_idents.push(name);
            }
        }
    }
    if u64_fields.is_empty() || u32_idents.is_empty() {
        return src.to_string();
    }

    let mut out = src.to_string();
    for field in &u64_fields {
        let pat = format!(r"(?m)^([ \t]*{}\s*:\s*)([^,\}}\r\n]+)(.*)$", regex::escape(field));
        let Ok(re_assign) = regex::Regex::new(&pat) else { continue };
        out = re_assign
            .replace_all(&out, |caps: &regex::Captures| {
                let prefix = &caps[1];
                let expr = &caps[2];
                let tail = &caps[3];
                if expr.trim_start().starts_with("u64") || expr.contains("as u64") {
                    return caps[0].to_string();
                }
                if !(expr.contains('*') || expr.contains('+') || expr.contains('-')) {
                    return caps[0].to_string();
                }
                let mut new_expr = expr.to_string();
                for ident in &u32_idents {
                    if let Ok(re_id) = regex::Regex::new(&format!(r"\b{}\b", regex::escape(ident))) {
                        new_expr = re_id.replace_all(&new_expr, &format!("({} as u64)", ident)).into_owned();
                    }
                }
                format!("{}{}{}", prefix, new_expr, tail)
            })
            .into_owned();
    }
    out
}

/// Sanitizes generated TypeScript/JavaScript files in Tauri v2 projects:
/// upgrades legacy Tauri v1 imports (`@tauri-apps/api/tauri` -> `@tauri-apps/api/core`,
/// `@tauri-apps/api/shell` -> `@tauri-apps/plugin-opener`) and strips server-only
/// `PrismaClient` imports if a model hallucinates them into `src/lib/tauriBridge.ts`.
pub fn sanitize_ts_tauri_file(rel_path: &str, content: &str) -> String {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if !(norm.ends_with(".ts") || norm.ends_with(".tsx") || norm.ends_with(".js") || norm.ends_with(".jsx")) {
        return content.to_string();
    }
    if (norm.ends_with("/tauribridge.ts")
        || norm == "src/lib/tauribridge.ts"
        || norm.ends_with("/tauri-bridge.ts")
        || norm == "lib/tauribridge.ts")
        && (content.contains("@prisma/client") || content.contains("PrismaClient"))
    {
        return render_tauri_bridge_ts();
    }
    let mut out = content.to_string();
    out = out
        .replace("'@tauri-apps/api/tauri'", "'@tauri-apps/api/core'")
        .replace("\"@tauri-apps/api/tauri\"", "\"@tauri-apps/api/core\"")
        .replace("'@tauri-apps/api/shell'", "'@tauri-apps/plugin-opener'")
        .replace("\"@tauri-apps/api/shell\"", "\"@tauri-apps/plugin-opener\"");
    out
}

/// Walks `src/` in a Tauri v2 project and normalizes any legacy Tauri v1 JS/TS imports.
pub fn reconcile_tauri_ts_imports_in_project(proj_dir: &Path) -> usize {
    if !is_tauri_project_dir(proj_dir) {
        return 0;
    }
    let src_dir = proj_dir.join("src");
    if !src_dir.is_dir() {
        return 0;
    }
    let mut fixed = 0usize;
    let mut stack = vec![src_dir];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !matches!(name, "node_modules" | ".next" | "target") {
                    stack.push(p);
                }
                continue;
            }
            let rel = p
                .strip_prefix(proj_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if rel.is_empty() {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(&p) {
                let updated = sanitize_ts_tauri_file(&rel, &content);
                if updated != content && std::fs::write(&p, updated).is_ok() {
                    fixed += 1;
                }
            }
        }
    }
    fixed
}

/// Scans `src-tauri/src/commands.rs` for all `#[tauri::command]` functions, ensures they are `pub fn`,
/// and synchronizes `tauri::generate_handler![...]` in `src-tauri/src/lib.rs` cleanly.
pub fn reconcile_tauri_commands_in_project(proj_dir: &Path) -> usize {
    if !is_tauri_project_dir(proj_dir) {
        return 0;
    }
    let mut changes = reconcile_tauri_ts_imports_in_project(proj_dir);
    let cmd_path = proj_dir.join("src-tauri/src/commands.rs");
    let lib_path = proj_dir.join("src-tauri/src/lib.rs");
    if !cmd_path.is_file() || !lib_path.is_file() {
        return changes;
    }
    let Ok(cmd_src) = std::fs::read_to_string(&cmd_path) else {
        return changes;
    };
    let Ok(lib_src) = std::fs::read_to_string(&lib_path) else {
        return changes;
    };

    // Normalize attributes / async signatures first, then promote private #[tauri::command] fns
    let mut updated_cmd = sanitize_rust_tauri_file("src-tauri/src/commands.rs", &cmd_src);
    if let Ok(re_priv_cmd) = regex::Regex::new(
        r"(?m)(#\[(?:tauri::)?command\]\s*(?:#\[[^\]]+\]\s*)*)\b(async\s+)?fn\s+([a-zA-Z_][a-zA-Z0-9_]*)",
    ) {
        updated_cmd = re_priv_cmd
            .replace_all(&updated_cmd, |caps: &regex::Captures| {
                let attr = &caps[1];
                let async_kw = caps.get(2).map_or("", |m| m.as_str());
                let name = &caps[3];
                format!("{}pub {}fn {}", attr, async_kw, name)
            })
            .into_owned();
    }

    let mut command_names: Vec<String> = Vec::new();
    if let Ok(re_pub_cmd) = regex::Regex::new(
        r"(?s)#\[(?:tauri::)?command\][^{};]*?\bpub\s+(?:async\s+)?fn\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*(?:<|\()",
    ) {
        for cap in re_pub_cmd.captures_iter(&updated_cmd) {
            let name = cap[1].to_string();
            if !command_names.contains(&name) {
                command_names.push(name);
            }
        }
    }

    if updated_cmd != cmd_src && std::fs::write(&cmd_path, &updated_cmd).is_ok() {
        changes += 1;
    }

    if !command_names.is_empty() && lib_src.contains("mod commands;") {
        let handler_list = command_names
            .iter()
            .map(|c| format!("commands::{}", c))
            .collect::<Vec<_>>()
            .join(", ");
        let replacement = format!("tauri::generate_handler![{}]", handler_list);
        if let Ok(re_gen) = regex::Regex::new(r"(?s)tauri::generate_handler!\s*\[[^\]]*\]") {
            let updated_lib = re_gen.replace(&lib_src, replacement.as_str()).into_owned();
            if updated_lib != lib_src && std::fs::write(&lib_path, updated_lib).is_ok() {
                changes += 1;
            }
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tauri_scaffold_and_command_reconciler() {
        assert!(is_tauri_project_type("tauri"));
        assert!(is_tauri_project_type("rust"));
        assert!(is_tauri_project_type("rust-desktop"));
        assert!(!is_tauri_project_type("electron"));

        let dir = std::env::temp_dir().join(format!("axiom_tauri_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        ensure_tauri_v2_scaffold(&dir, "MedGuard Rust Studio");

        assert!(is_tauri_project_dir(&dir));
        let cargo = std::fs::read_to_string(dir.join("src-tauri/Cargo.toml")).unwrap();
        assert!(cargo.contains("tauri = { version = \"2\"") && cargo.contains("medguard_rust_studio_lib"));

        let conf = std::fs::read_to_string(dir.join("src-tauri/tauri.conf.json")).unwrap();
        assert!(conf.contains("https://schema.tauri.app/config/2") && conf.contains("devUrl"));

        assert!(dir.join("src-tauri/capabilities/default.json").is_file());
        assert!(dir.join("src/lib/tauriBridge.ts").is_file());
        let ico_bytes = std::fs::read(dir.join("src-tauri/icons/icon.ico")).unwrap();
        assert!(ico_bytes.len() > 22 && ico_bytes[0..4] == [0, 0, 1, 0], "Valid ICO header required for Windows tauri-build");
        assert!(dir.join("src-tauri/icons/32x32.png").is_file());
        assert!(dir.join("src-tauri/icons/128x128.png").is_file());

        // Write custom private + bare #[command] + spawn_blocking .await commands into commands.rs and verify sanitization + lib.rs sync
        std::fs::write(
            dir.join("src-tauri/src/commands.rs"),
            r#"use serde::Serialize;
use tauri::command;

#[derive(Serialize)]
struct AuditMetric {
    pub total: usize,
}

#[derive(Serialize)]
struct PII {
    pub token: String,
}

#[command]
fn get_app_info() -> Result<String, String> {
    tokio::task::spawn_blocking(|| {
        Ok("ok".to_string())
    })
    .await
}

#[tauri::command]
pub async fn sanitize_pii_token(token: String) -> Result<PII, String> {
    let clean = tokio::task::spawn_blocking(move || token)
        .await?
        .map_err(|e| e.to_string())?;
    Ok(PII { token: clean })
}

#[tauri::command]
pub async fn scan_compliance_rules(domain: String) -> Result<AuditMetric, String> {
    let _ = domain;
    Ok(AuditMetric { total: 7 })
}
"#,
        )
        .unwrap();

        let changed = reconcile_tauri_commands_in_project(&dir);
        assert!(changed >= 1, "Commands and lib handler must reconcile");

        let cmd_out = std::fs::read_to_string(dir.join("src-tauri/src/commands.rs")).unwrap();
        assert!(cmd_out.contains("#[tauri::command]"), "Bare #[command] must become #[tauri::command]:\n{}", cmd_out);
        assert!(!cmd_out.contains("use tauri::command;"), "Unused `use tauri::command;` must be stripped:\n{}", cmd_out);
        assert!(cmd_out.contains("pub struct PII"), "Private struct PII must become pub struct PII:\n{}", cmd_out);
        assert!(cmd_out.contains("pub struct AuditMetric"), "Private struct AuditMetric must become pub:\n{}", cmd_out);
        assert!(!cmd_out.contains(".await?\n") && !cmd_out.contains(".await?\r\n"), "Premature `?` before `.map_err` must be stripped:\n{}", cmd_out);
        assert!(cmd_out.contains("pub async fn get_app_info("), "Sync fn using .await must become pub async fn:\n{}", cmd_out);
        assert!(cmd_out.contains(".map_err(|e| e.to_string()).and_then(|r| r)"), "spawn_blocking .await must unwrap JoinError cleanly:\n{}", cmd_out);

        let lib_out = std::fs::read_to_string(dir.join("src-tauri/src/lib.rs")).unwrap();
        assert!(
            lib_out.contains("commands::get_app_info") && lib_out.contains("commands::scan_compliance_rules"),
            "lib.rs must register all commands in generate_handler!:\n{}",
            lib_out
        );

        let sanitized = sanitize_rust_tauri_file(
            "src-tauri/src/commands.rs",
            "pub fn notify(w: &tauri::Window) { let _ = w.emit(\"ping\", \"ok\"); }\n",
        );
        assert!(sanitized.starts_with("use tauri::Emitter;"));

        // Verify repair_cargo_toml_dependencies upgrades legacy Tauri 1.x to v2 (never downgrading v2 -> 1.6)
        std::fs::write(
            dir.join("src-tauri/Cargo.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[build-dependencies]\ntauri-build = \"1.6\"\n\n[dependencies]\ntauri = { version = \"1.6\", features = [\"api-all\"] }\n",
        )
        .unwrap();
        crate::repair_cargo_toml_dependencies(&dir);
        let upgraded = std::fs::read_to_string(dir.join("src-tauri/Cargo.toml")).unwrap();
        assert!(upgraded.contains("tauri = { version = \"2\", features = [] }"), "Cargo.toml must upgrade tauri 1.6 -> 2:\n{}", upgraded);
        assert!(upgraded.contains("tauri-build = { version = \"2\", features = [] }"), "Cargo.toml must upgrade tauri-build 1.6 -> 2:\n{}", upgraded);

        // Verify TS Tauri v1 import upgrade and Prisma-polluted tauriBridge.ts recovery
        let fixed_ts = sanitize_ts_tauri_file("src/hooks/useNative.ts", "import { invoke } from '@tauri-apps/api/tauri';");
        assert!(fixed_ts.contains("@tauri-apps/api/core") && !fixed_ts.contains("@tauri-apps/api/tauri"));

        std::fs::write(
            dir.join("src/lib/tauriBridge.ts"),
            "import { invoke } from '@tauri-apps/api/tauri';\nimport { PrismaClient } from '@prisma/client';\nconst prisma = new PrismaClient();\n",
        )
        .unwrap();
        let ts_fixed_count = reconcile_tauri_ts_imports_in_project(&dir);
        assert_eq!(ts_fixed_count, 1);
        let clean_bridge = std::fs::read_to_string(dir.join("src/lib/tauriBridge.ts")).unwrap();
        assert!(clean_bridge.contains("@tauri-apps/api/core") && !clean_bridge.contains("PrismaClient"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sanitize_rust_spawn_blocking_nested_result_and_u64_cast() {
        let sample = r#"use serde::{Serialize, Deserialize};
use tokio::task;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pid: u32,
    name: String,
    cpu_usage: f64,
    memory_usage: u64,
}

#[tauri::command]
pub async fn get_process_info(pid: u32) -> Result<ProcessInfo, String> {
    task::spawn_blocking(move || {
        let info = ProcessInfo {
            pid,
            name: "Unknown".to_string(),
            cpu_usage: 0.0,
            memory_usage: 0,
        };
        Ok(info)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn monitor_processes() -> Result<Vec<ProcessInfo>, String> {
    task::spawn_blocking(|| {
        let mut processes = Vec::new();
        for pid in 1..=5 {
            processes.push(ProcessInfo {
                pid,
                name: format!("Process{}", pid),
                cpu_usage: (pid as f64) * 2.0,
                memory_usage: 1024 * 1024 * pid,
            });
        }
        Ok(processes)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn make_decision(input: String) -> Result<String, String> {
    task::spawn_blocking(move || {
        if input.contains("destructive") {
            Err("Destructive actions are not allowed.".to_string())
        } else {
            Ok(format!("Decision made: {}", input))
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn plain_blocking_value(x: u32) -> Result<u32, String> {
    task::spawn_blocking(move || x + 1)
        .await
        .map_err(|e| e.to_string())
}
"#;
        let out = sanitize_rust_tauri_file("src-tauri/src/commands.rs", sample);
        assert_eq!(out.matches(".and_then(|r| r)").count(), 3, "Only the 3 Result-returning spawn_blocking calls must flatten:\n{}", out);
        assert!(out.contains("(pid as u64)"), "u32 `pid` in `memory_usage` u64 arithmetic must be cast to u64:\n{}", out);
        assert!(!out.contains("x + 1)\n        .await\n        .map_err(|e| e.to_string()).and_then"), "Plain value spawn_blocking must not get .and_then(|r| r)");
    }
}
