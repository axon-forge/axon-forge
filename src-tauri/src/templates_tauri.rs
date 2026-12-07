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
    let _ = std::fs::create_dir_all(&src_dir);
    let _ = std::fs::create_dir_all(&caps_dir);
    let _ = std::fs::create_dir_all(proj_dir.join("src/lib"));

    let write_if_missing_or_placeholder = |path: &Path, content: String, force_if_v1: bool| {
        let should_write = if !path.is_file() {
            true
        } else if let Ok(existing) = std::fs::read_to_string(path) {
            existing.trim().is_empty()
                || (force_if_v1
                    && (existing.contains("version = \"1.")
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

    out
}

/// Scans `src-tauri/src/commands.rs` for all `#[tauri::command]` functions, ensures they are `pub fn`,
/// and synchronizes `tauri::generate_handler![...]` in `src-tauri/src/lib.rs` cleanly.
pub fn reconcile_tauri_commands_in_project(proj_dir: &Path) -> usize {
    if !is_tauri_project_dir(proj_dir) {
        return 0;
    }
    let cmd_path = proj_dir.join("src-tauri/src/commands.rs");
    let lib_path = proj_dir.join("src-tauri/src/lib.rs");
    if !cmd_path.is_file() || !lib_path.is_file() {
        return 0;
    }
    let Ok(cmd_src) = std::fs::read_to_string(&cmd_path) else {
        return 0;
    };
    let Ok(lib_src) = std::fs::read_to_string(&lib_path) else {
        return 0;
    };

    // Promote bare `fn foo` right after `#[tauri::command]` to `pub fn foo` so `commands::foo` is visible from `lib.rs`
    let mut updated_cmd = cmd_src.clone();
    if let Ok(re_priv_cmd) = regex::Regex::new(
        r"(?m)(#\[tauri::command\]\s*(?:#\[[^\]]+\]\s*)*)\b(async\s+)?fn\s+([a-zA-Z_][a-zA-Z0-9_]*)",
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
        r"(?s)#\[tauri::command\][^{};]*?\bpub\s+(?:async\s+)?fn\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*(?:<|\()",
    ) {
        for cap in re_pub_cmd.captures_iter(&updated_cmd) {
            let name = cap[1].to_string();
            if !command_names.contains(&name) {
                command_names.push(name);
            }
        }
    }

    let mut changes = 0usize;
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

        // Write custom private + async commands into commands.rs and verify lib.rs sync
        std::fs::write(
            dir.join("src-tauri/src/commands.rs"),
            r#"use serde::Serialize;

#[derive(Serialize)]
pub struct AuditMetric {
    pub total: usize,
}

#[tauri::command]
fn get_app_info() -> Result<String, String> {
    Ok("ok".to_string())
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
        assert!(cmd_out.contains("pub fn get_app_info("), "Private command must become pub:\n{}", cmd_out);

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

        let _ = std::fs::remove_dir_all(&dir);
    }
}
