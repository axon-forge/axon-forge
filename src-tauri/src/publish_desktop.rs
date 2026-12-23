use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const GITHUB_API_BASE: &str = "https://api.github.com";
pub const GITHUB_UPLOADS_BASE: &str = "https://uploads.github.com";
pub const DESKTOP_WORKFLOW_FILENAME: &str = "release-desktop.yml";

/// Detects whether a project directory is a Tauri v2 or Electron desktop app.
pub fn detect_desktop_kind(proj_dir: &Path) -> Option<&'static str> {
    if crate::templates_tauri::is_tauri_project_dir(proj_dir) {
        return Some("tauri");
    }
    if proj_dir.join("electron-builder.json").is_file()
        || proj_dir.join("src").join("renderer").is_dir()
    {
        return Some("electron");
    }
    if let Ok(raw) = fs::read_to_string(proj_dir.join("package.json")) {
        if let Ok(pkg) = serde_json::from_str::<Value>(&raw) {
            let has_electron_dep = ["dependencies", "devDependencies"].iter().any(|sec| {
                pkg.get(*sec)
                    .and_then(|v| v.as_object())
                    .map(|m| m.contains_key("electron") || m.contains_key("electron-builder"))
                    .unwrap_or(false)
            });
            if has_electron_dep {
                return Some("electron");
            }
        }
    }
    None
}

/// Reads the current semantic version of a Tauri or Electron desktop project.
pub fn read_desktop_app_version(proj_dir: &Path, kind: &str) -> String {
    if kind == "tauri" {
        if let Ok(raw) = fs::read_to_string(proj_dir.join("src-tauri").join("tauri.conf.json")) {
            if let Ok(cfg) = serde_json::from_str::<Value>(&raw) {
                if let Some(v) = cfg.get("version").and_then(|x| x.as_str()) {
                    let t = v.trim();
                    if !t.is_empty() {
                        return t.to_string();
                    }
                }
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(proj_dir.join("package.json")) {
        if let Ok(pkg) = serde_json::from_str::<Value>(&raw) {
            if let Some(v) = pkg.get("version").and_then(|x| x.as_str()) {
                let t = v.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
    }
    "0.1.0".to_string()
}

/// Validates and normalizes a semver string (strips optional leading `v`/`V`).
pub fn normalize_semver(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return Err("Release version cannot be empty (expected format like 0.1.0).".to_string());
    }
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        return Err(format!(
            "Invalid version '{}' — expected semantic version MAJOR.MINOR.PATCH (e.g. 0.1.0 or 1.2.3-beta.1).",
            raw
        ));
    }
    if let Some(p) = pre {
        if p.is_empty()
            || !p
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        {
            return Err(format!("Invalid prerelease suffix in version '{}'.", raw));
        }
    }
    Ok(trimmed.to_string())
}

/// Updates version fields across `package.json`, and for Tauri also `src-tauri/tauri.conf.json`
/// and the `[package]` section of `src-tauri/Cargo.toml` (never touching dependency versions).
pub fn bump_desktop_version_files(
    proj_dir: &Path,
    kind: &str,
    new_version: &str,
) -> Result<Vec<String>, String> {
    let clean_ver = normalize_semver(new_version)?;
    let mut updated = Vec::new();

    // 1. package.json
    let pkg_path = proj_dir.join("package.json");
    if pkg_path.is_file() {
        let raw = fs::read_to_string(&pkg_path).map_err(|e| e.to_string())?;
        let mut val: Value =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid package.json: {}", e))?;
        if let Some(obj) = val.as_object_mut() {
            let changed = obj.get("version").and_then(|v| v.as_str()) != Some(clean_ver.as_str());
            if changed {
                obj.insert("version".to_string(), json!(clean_ver));
                let pretty = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
                fs::write(&pkg_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
                updated.push("package.json".to_string());
            }
        }
    }

    if kind == "tauri" {
        // 2. src-tauri/tauri.conf.json
        let conf_path = proj_dir.join("src-tauri").join("tauri.conf.json");
        if conf_path.is_file() {
            let raw = fs::read_to_string(&conf_path).map_err(|e| e.to_string())?;
            let mut val: Value = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid src-tauri/tauri.conf.json: {}", e))?;
            if let Some(obj) = val.as_object_mut() {
                let changed =
                    obj.get("version").and_then(|v| v.as_str()) != Some(clean_ver.as_str());
                if changed {
                    obj.insert("version".to_string(), json!(clean_ver));
                    let pretty = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
                    fs::write(&conf_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
                    updated.push("src-tauri/tauri.conf.json".to_string());
                }
            }
        }

        // 3. src-tauri/Cargo.toml ([package] version only)
        let cargo_path = proj_dir.join("src-tauri").join("Cargo.toml");
        if cargo_path.is_file() {
            let raw = fs::read_to_string(&cargo_path).map_err(|e| e.to_string())?;
            let line_ending = if raw.contains("\r\n") { "\r\n" } else { "\n" };
            let mut in_package = false;
            let mut replaced = false;
            let mut out_lines: Vec<String> = Vec::new();
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    in_package = trimmed == "[package]";
                    out_lines.push(line.to_string());
                    continue;
                }
                if in_package && !replaced && trimmed.starts_with("version") {
                    if let Some((lhs, _)) = trimmed.split_once('=') {
                        if lhs.trim() == "version" {
                            out_lines.push(format!("version = \"{}\"", clean_ver));
                            replaced = true;
                            continue;
                        }
                    }
                }
                out_lines.push(line.to_string());
            }
            if replaced {
                let mut new_raw = out_lines.join(line_ending);
                if raw.ends_with('\n') {
                    new_raw.push_str(line_ending);
                }
                if new_raw != raw {
                    fs::write(&cargo_path, new_raw).map_err(|e| e.to_string())?;
                    updated.push("src-tauri/Cargo.toml".to_string());
                }
            }
        }
    }

    Ok(updated)
}

fn normalize_platforms(platforms: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for p in platforms {
        match p.trim().to_lowercase().as_str() {
            "windows" | "win" | "win32" if !out.contains(&"windows") => out.push("windows"),
            "macos" | "mac" | "darwin" if !out.contains(&"macos") => out.push("macos"),
            "linux" | "ubuntu" if !out.contains(&"linux") => out.push("linux"),
            _ => {}
        }
    }
    if out.is_empty() {
        vec!["windows", "macos", "linux"]
    } else {
        out
    }
}

fn package_has_script(proj_dir: &Path, script_name: &str) -> bool {
    fs::read_to_string(proj_dir.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| {
            v.get("scripts")
                .and_then(|s| s.get(script_name))
                .and_then(|x| x.as_str())
                .map(|_| true)
        })
        .unwrap_or(false)
}

/// Generates `.github/workflows/release-desktop.yml` and optional auto-updater config
/// for Tauri v2 (`tauri-apps/tauri-action@v0`) or Electron (`electron-builder`).
pub fn prepare_desktop_release_workflow(
    proj_dir: &Path,
    kind: &str,
    app_name: &str,
    platforms: &[String],
    enable_auto_updater: bool,
    github_repo_full: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let target_oses = normalize_platforms(platforms);
    let safe_app_name = app_name
        .replace('"', "")
        .replace('\n', " ")
        .trim()
        .to_string();
    let display_name = if safe_app_name.is_empty() {
        "DesktopApp".to_string()
    } else {
        safe_app_name
    };

    let wf_dir = proj_dir.join(".github").join("workflows");
    fs::create_dir_all(&wf_dir).map_err(|e| e.to_string())?;
    let wf_path = wf_dir.join(DESKTOP_WORKFLOW_FILENAME);

    let matrix_entries: Vec<String> = target_oses
        .iter()
        .map(|os| match *os {
            "windows" => "          - platform: 'windows-latest'\n            args: ''".to_string(),
            "macos" => "          - platform: 'macos-latest'\n            args: ''".to_string(),
            _ => "          - platform: 'ubuntu-22.04'\n            args: ''".to_string(),
        })
        .collect();
    let matrix_block = matrix_entries.join("\n");

    let workflow_yaml = if kind == "tauri" {
        let include_updater_line = if enable_auto_updater {
            "          includeUpdaterJson: true"
        } else {
            "          includeUpdaterJson: false"
        };
        format!(
            r#"name: Release Desktop (Tauri v2)

on:
  push:
    tags:
      - "v*"
  workflow_dispatch:

jobs:
  release-tauri:
    permissions:
      contents: write
    strategy:
      fail-fast: false
      matrix:
        include:
{matrix_block}
    runs-on: ${{{{ matrix.platform }}}}
    steps:
      - uses: actions/checkout@v4

      - name: Setup Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20

      - name: Install Linux system dependencies
        if: matrix.platform == 'ubuntu-22.04'
        run: |
          sudo apt-get update
          sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf

      - name: Install Rust stable
        uses: dtolnay/rust-toolchain@stable

      - name: Install frontend dependencies
        run: npm ci || npm install

      - name: Build and publish Tauri release
        uses: tauri-apps/tauri-action@v0
        env:
          GITHUB_TOKEN: ${{{{ secrets.GITHUB_TOKEN }}}}
          TAURI_SIGNING_PRIVATE_KEY: ${{{{ secrets.TAURI_SIGNING_PRIVATE_KEY }}}}
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{{{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}}}
          APPLE_CERTIFICATE: ${{{{ secrets.APPLE_CERTIFICATE }}}}
          APPLE_CERTIFICATE_PASSWORD: ${{{{ secrets.APPLE_CERTIFICATE_PASSWORD }}}}
          WINDOWS_CERTIFICATE: ${{{{ secrets.WINDOWS_CERTIFICATE }}}}
          WINDOWS_CERTIFICATE_PASSWORD: ${{{{ secrets.WINDOWS_CERTIFICATE_PASSWORD }}}}
          RUSTFLAGS: ${{{{ matrix.platform == 'windows-latest' && '-C target-feature=+crt-static' || '' }}}}
        with:
          tagName: ${{{{ github.ref_name }}}}
          releaseName: '{display_name} ${{{{ github.ref_name }}}}'
          releaseBody: 'Automated cross-platform desktop release generated by Axiom Forge.'
          releaseDraft: false
          prerelease: false
{include_updater_line}
          args: ${{{{ matrix.args }}}}
"#,
            matrix_block = matrix_block,
            display_name = display_name,
            include_updater_line = include_updater_line,
        )
    } else {
        let build_step = if package_has_script(proj_dir, "build") {
            "\n      - name: Build app assets\n        run: npm run build\n"
        } else {
            ""
        };
        format!(
            r#"name: Release Desktop (Electron)

on:
  push:
    tags:
      - "v*"
  workflow_dispatch:

jobs:
  release-electron:
    permissions:
      contents: write
    strategy:
      fail-fast: false
      matrix:
        include:
{matrix_block}
    runs-on: ${{{{ matrix.platform }}}}
    steps:
      - uses: actions/checkout@v4

      - name: Setup Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20

      - name: Install dependencies
        run: npm ci || npm install
{build_step}
      - name: Package and publish Electron installers
        env:
          GH_TOKEN: ${{{{ secrets.GITHUB_TOKEN }}}}
          CSC_LINK: ${{{{ secrets.WINDOWS_CERTIFICATE || secrets.APPLE_CERTIFICATE }}}}
          CSC_KEY_PASSWORD: ${{{{ secrets.WINDOWS_CERTIFICATE_PASSWORD || secrets.APPLE_CERTIFICATE_PASSWORD }}}}
        run: npx electron-builder --publish always
"#,
            matrix_block = matrix_block,
            build_step = build_step,
        )
    };

    fs::write(&wf_path, workflow_yaml).map_err(|e| e.to_string())?;
    notes.push(format!(
        "Generated .github/workflows/{} for {} ({})",
        DESKTOP_WORKFLOW_FILENAME,
        kind,
        target_oses.join(", ")
    ));

    // Configure optional auto-updater metadata cleanly and idempotently
    if kind == "tauri" && enable_auto_updater {
        if let Some(repo_full) = github_repo_full.filter(|s| !s.trim().is_empty()) {
            let conf_path = proj_dir.join("src-tauri").join("tauri.conf.json");
            if conf_path.is_file() {
                if let Ok(raw) = fs::read_to_string(&conf_path) {
                    if let Ok(mut cfg) = serde_json::from_str::<Value>(&raw) {
                        let endpoint = format!(
                            "https://github.com/{}/releases/latest/download/latest.json",
                            repo_full.trim()
                        );
                        if let Some(root) = cfg.as_object_mut() {
                            let bundle = root
                                .entry("bundle".to_string())
                                .or_insert_with(|| json!({}));
                            if let Some(b_obj) = bundle.as_object_mut() {
                                b_obj.insert("createUpdaterArtifacts".to_string(), json!(true));
                            }
                            let plugins = root
                                .entry("plugins".to_string())
                                .or_insert_with(|| json!({}));
                            if let Some(p_obj) = plugins.as_object_mut() {
                                let updater = p_obj
                                    .entry("updater".to_string())
                                    .or_insert_with(|| json!({}));
                                if let Some(u_obj) = updater.as_object_mut() {
                                    u_obj.insert("endpoints".to_string(), json!([endpoint]));
                                }
                            }
                            if let Ok(pretty) = serde_json::to_string_pretty(&cfg) {
                                let _ = fs::write(&conf_path, format!("{}\n", pretty));
                                notes.push(
                                    "Configured Tauri v2 updater endpoint in src-tauri/tauri.conf.json."
                                        .to_string(),
                                );
                            }
                        }
                    }
                }
            }
        }
    } else if kind == "electron" {
        let eb_path = proj_dir.join("electron-builder.json");
        let app_id = format!(
            "com.axiomforge.{}",
            display_name
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
        );
        if eb_path.is_file() {
            if enable_auto_updater {
                if let Ok(raw) = fs::read_to_string(&eb_path) {
                    if let Ok(mut cfg) = serde_json::from_str::<Value>(&raw) {
                        if let Some(root) = cfg.as_object_mut() {
                            if !root.contains_key("publish") {
                                root.insert(
                                    "publish".to_string(),
                                    json!([{ "provider": "github" }]),
                                );
                                if let Ok(pretty) = serde_json::to_string_pretty(&cfg) {
                                    let _ = fs::write(&eb_path, format!("{}\n", pretty));
                                    notes.push(
                                        "Added GitHub publish config to electron-builder.json for auto-updater."
                                            .to_string(),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let mut cfg = json!({
                "appId": app_id,
                "productName": display_name,
                "directories": { "output": "dist" },
                "files": ["dist/**/*", "build/**/*", "src/**/*", "package.json"],
                "win": { "target": ["nsis"] },
                "mac": { "target": ["dmg"] },
                "linux": { "target": ["AppImage", "deb"] }
            });
            if enable_auto_updater {
                if let Some(obj) = cfg.as_object_mut() {
                    obj.insert("publish".to_string(), json!([{ "provider": "github" }]));
                }
            }
            if let Ok(pretty) = serde_json::to_string_pretty(&cfg) {
                fs::write(&eb_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
                notes.push("Created electron-builder.json for Electron packaging.".to_string());
            }
        }
    }

    Ok(notes)
}

fn collect_installers_recursive(dir: &Path, is_bundle_subdir: bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_installers_recursive(&path, is_bundle_subdir, out);
        } else if path.is_file() {
            let name_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            if name_lower.starts_with("uninstall")
                || name_lower.ends_with(".blockmap")
                || name_lower.ends_with(".pdb")
                || name_lower.ends_with(".sig")
            {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let keep = matches!(
                ext.as_str(),
                "msi" | "exe" | "dmg" | "appimage" | "deb" | "rpm"
            ) || (is_bundle_subdir && ext == "zip");
            if keep {
                out.push(path);
            }
        }
    }
}

/// Scans standard Tauri v2 and Electron output folders for built installer binaries.
pub fn collect_local_desktop_installers(proj_dir: &Path, kind: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if kind == "tauri" {
        let mut dirs = vec![proj_dir
            .join("src-tauri")
            .join("target")
            .join("release")
            .join("bundle")];
        if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
            let td = PathBuf::from(target_dir);
            if td.exists() {
                dirs.push(td.join("release").join("bundle"));
            }
        }
        for d in dirs {
            if d.is_dir() {
                collect_installers_recursive(&d, true, &mut out);
            }
        }
    } else {
        for sub in ["dist", "release", "out/make"] {
            let d = proj_dir.join(sub);
            if d.is_dir() {
                collect_installers_recursive(&d, sub == "out/make", &mut out);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Executes a native desktop build on the local machine (`npm run tauri build` or `npx electron-builder --publish never`).
pub async fn run_local_desktop_build(proj_dir: &Path, kind: &str) -> Result<Vec<PathBuf>, String> {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = tokio::process::Command::new("cmd");
        if kind == "tauri" {
            c.args(["/C", "npm run tauri build"]);
        } else {
            c.args(["/C", "npx electron-builder --publish never"]);
        }
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        if kind == "tauri" {
            c.args(["-c", "npm run tauri build"]);
        } else {
            c.args(["-c", "npx electron-builder --publish never"]);
        }
        c
    };

    cmd.current_dir(proj_dir);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }

    let output = tokio::time::timeout(Duration::from_secs(900), cmd.output())
        .await
        .map_err(|_| "Local desktop build timed out after 15 minutes.".to_string())?
        .map_err(|e| format!("Failed to start local desktop build: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{}\n{}", stdout, stderr);
        let tail: String = if combined.chars().count() > 1500 {
            combined
                .chars()
                .rev()
                .take(1500)
                .collect::<String>()
                .chars()
                .rev()
                .collect()
        } else {
            combined
        };
        return Err(format!(
            "Local {} build failed (exit {:?}):\n{}",
            kind,
            output.status.code(),
            tail.trim()
        ));
    }

    Ok(collect_local_desktop_installers(proj_dir, kind))
}

fn percent_encode_asset_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{:02X}", b));
        }
    }
    encoded
}

/// Creates or reuses a GitHub Release for `tag_name` and uploads local installer binary assets.
pub async fn github_create_release_and_upload_assets_at(
    client: &reqwest::Client,
    api_base: &str,
    upload_base: &str,
    gh_token: &str,
    repo_full: &str,
    tag_name: &str,
    release_name: &str,
    body: &str,
    asset_paths: &[PathBuf],
) -> Result<(String, Vec<String>), String> {
    let api_base = api_base.trim_end_matches('/');
    let upload_base = upload_base.trim_end_matches('/');

    // Check if release for this tag already exists
    let existing_resp = client
        .get(format!("{}/repos/{}/releases/tags/{}", api_base, repo_full, tag_name))
        .bearer_auth(gh_token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub release lookup failed: {}", e))?;

    let release_json: Value = if existing_resp.status().is_success() {
        existing_resp
            .json()
            .await
            .map_err(|e| format!("Invalid GitHub release JSON: {}", e))?
    } else {
        let create_resp = client
            .post(format!("{}/repos/{}/releases", api_base, repo_full))
            .bearer_auth(gh_token)
            .header("Accept", "application/vnd.github+json")
            .json(&json!({
                "tag_name": tag_name,
                "name": release_name,
                "body": body,
                "draft": false,
                "prerelease": false
            }))
            .send()
            .await
            .map_err(|e| format!("GitHub release creation failed: {}", e))?;
        let status = create_resp.status();
        let text = create_resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "GitHub release creation failed (HTTP {}): {}",
                status, text
            ));
        }
        serde_json::from_str(&text)
            .map_err(|e| format!("Invalid GitHub create release JSON: {}", e))?
    };

    let release_id = release_json
        .get("id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "GitHub release response missing numeric 'id'.".to_string())?;
    let html_url = release_json
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://github.com/{}/releases/tag/{}", repo_full, tag_name));

    let mut uploaded = Vec::new();
    for path in asset_paths {
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let bytes = fs::read(path)
            .map_err(|e| format!("Failed to read installer '{}': {}", path.display(), e))?;
        let enc_name = percent_encode_asset_name(fname);
        let url = format!(
            "{}/repos/{}/releases/{}/assets?name={}",
            upload_base, repo_full, release_id, enc_name
        );
        let up_resp = client
            .post(&url)
            .bearer_auth(gh_token)
            .header("Accept", "application/vnd.github+json")
            .header("Content-Type", "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|e| format!("GitHub asset upload failed for '{}': {}", fname, e))?;
        let st = up_resp.status();
        if st.is_success() || st.as_u16() == 422 {
            uploaded.push(fname.to_string());
        } else {
            let err_text = up_resp.text().await.unwrap_or_default();
            return Err(format!(
                "GitHub asset upload failed for '{}' (HTTP {}): {}",
                fname, st, err_text
            ));
        }
    }

    Ok((html_url, uploaded))
}

/// Polls the latest GitHub Actions run status for the given workflow filename.
pub async fn github_poll_latest_workflow_run_at(
    client: &reqwest::Client,
    api_base: &str,
    gh_token: &str,
    repo_full: &str,
    workflow_file: &str,
) -> Result<(String, Option<String>), String> {
    let api_base = api_base.trim_end_matches('/');
    let url = format!(
        "{}/repos/{}/actions/workflows/{}/runs?per_page=1",
        api_base, repo_full, workflow_file
    );
    let resp = client
        .get(&url)
        .bearer_auth(gh_token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub Actions poll failed: {}", e))?;

    if resp.status().as_u16() == 404 {
        return Ok(("queued".to_string(), None));
    }
    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Actions poll failed (HTTP {})",
            resp.status()
        ));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub Actions JSON: {}", e))?;
    if let Some(first) = body
        .get("workflow_runs")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
    {
        let status = first
            .get("conclusion")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| first.get("status").and_then(|v| v.as_str()))
            .unwrap_or("queued")
            .to_string();
        let html_url = first
            .get("html_url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        Ok((status, html_url))
    } else {
        Ok(("queued".to_string(), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "axon_publish_desktop_{}_{}",
            label,
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_detect_desktop_kind_and_version_bump() {
        // Tauri fixture
        let tauri_dir = make_temp_dir("tauri");
        fs::create_dir_all(tauri_dir.join("src-tauri")).unwrap();
        fs::write(
            tauri_dir.join("package.json"),
            r#"{"name":"my-tauri-app","version":"0.1.0"}"#,
        )
        .unwrap();
        fs::write(
            tauri_dir.join("src-tauri").join("tauri.conf.json"),
            r#"{"productName":"MyTauriApp","version":"0.1.0","identifier":"com.example.app"}"#,
        )
        .unwrap();
        fs::write(
            tauri_dir.join("src-tauri").join("Cargo.toml"),
            "[package]\nname = \"my-tauri-app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = { version = \"1.0\" }\n",
        )
        .unwrap();

        assert_eq!(detect_desktop_kind(&tauri_dir), Some("tauri"));
        assert_eq!(read_desktop_app_version(&tauri_dir, "tauri"), "0.1.0");
        let changed = bump_desktop_version_files(&tauri_dir, "tauri", "v1.2.3").unwrap();
        assert_eq!(changed.len(), 3);
        let cargo_after = fs::read_to_string(tauri_dir.join("src-tauri").join("Cargo.toml")).unwrap();
        assert!(cargo_after.contains("version = \"1.2.3\""));
        assert!(cargo_after.contains("serde = { version = \"1.0\" }"));
        assert_eq!(read_desktop_app_version(&tauri_dir, "tauri"), "1.2.3");

        // Electron fixture
        let electron_dir = make_temp_dir("electron");
        fs::write(
            electron_dir.join("package.json"),
            r#"{"name":"my-electron-app","version":"0.2.0","devDependencies":{"electron":"33.0.0"}}"#,
        )
        .unwrap();
        assert_eq!(detect_desktop_kind(&electron_dir), Some("electron"));
        assert_eq!(read_desktop_app_version(&electron_dir, "electron"), "0.2.0");
        let e_changed = bump_desktop_version_files(&electron_dir, "electron", "0.3.1").unwrap();
        assert_eq!(e_changed, vec!["package.json".to_string()]);
        assert_eq!(read_desktop_app_version(&electron_dir, "electron"), "0.3.1");

        // Invalid semver rejected
        assert!(normalize_semver("not-a-version").is_err());

        let _ = fs::remove_dir_all(&tauri_dir);
        let _ = fs::remove_dir_all(&electron_dir);
    }

    #[test]
    fn test_prepare_desktop_release_workflow_tauri_and_electron() {
        let tauri_dir = make_temp_dir("wf_tauri");
        fs::create_dir_all(tauri_dir.join("src-tauri")).unwrap();
        fs::write(
            tauri_dir.join("src-tauri").join("tauri.conf.json"),
            r#"{"productName":"AxonDemo","version":"0.1.0","bundle":{"active":true}}"#,
        )
        .unwrap();

        let notes = prepare_desktop_release_workflow(
            &tauri_dir,
            "tauri",
            "AxonDemo",
            &["windows".to_string(), "linux".to_string()],
            true,
            Some("acme/axon-demo"),
        )
        .unwrap();
        assert!(!notes.is_empty());

        let wf = fs::read_to_string(
            tauri_dir
                .join(".github")
                .join("workflows")
                .join(DESKTOP_WORKFLOW_FILENAME),
        )
        .unwrap();
        assert!(wf.contains("tauri-apps/tauri-action@v0"));
        assert!(wf.contains("windows-latest"));
        assert!(wf.contains("ubuntu-22.04"));
        assert!(!wf.contains("macos-latest"));
        assert!(wf.contains("includeUpdaterJson: true"));

        let conf = fs::read_to_string(tauri_dir.join("src-tauri").join("tauri.conf.json")).unwrap();
        assert!(conf.contains("\"createUpdaterArtifacts\": true"));
        assert!(conf.contains("https://github.com/acme/axon-demo/releases/latest/download/latest.json"));

        // Electron workflow + electron-builder.json generation
        let electron_dir = make_temp_dir("wf_electron");
        fs::write(
            electron_dir.join("package.json"),
            r#"{"name":"electron-demo","scripts":{"build":"vite build"}}"#,
        )
        .unwrap();
        prepare_desktop_release_workflow(
            &electron_dir,
            "electron",
            "ElectronDemo",
            &["windows".to_string(), "macos".to_string()],
            true,
            Some("acme/electron-demo"),
        )
        .unwrap();
        let ewf = fs::read_to_string(
            electron_dir
                .join(".github")
                .join("workflows")
                .join(DESKTOP_WORKFLOW_FILENAME),
        )
        .unwrap();
        assert!(ewf.contains("npx electron-builder --publish always"));
        assert!(ewf.contains("npm run build"));
        assert!(ewf.contains("windows-latest"));
        assert!(ewf.contains("macos-latest"));
        let eb = fs::read_to_string(electron_dir.join("electron-builder.json")).unwrap();
        assert!(eb.contains("\"provider\": \"github\""));

        let _ = fs::remove_dir_all(&tauri_dir);
        let _ = fs::remove_dir_all(&electron_dir);
    }

    #[tokio::test]
    async fn test_github_release_upload_and_workflow_poll_against_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{}", addr);

        let server = tokio::spawn(async move {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap();
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");

                let (status, body) = if first_line.starts_with("GET /repos/acme/app/releases/tags/v1.0.0") {
                    ("404 Not Found", r#"{"message":"Not Found"}"#)
                } else if first_line.starts_with("POST /repos/acme/app/releases ") {
                    (
                        "201 Created",
                        r#"{"id":42,"html_url":"https://github.com/acme/app/releases/tag/v1.0.0"}"#,
                    )
                } else if first_line.starts_with("POST /repos/acme/app/releases/42/assets?name=setup.msi") {
                    ("201 Created", r#"{"id":99,"name":"setup.msi"}"#)
                } else if first_line.starts_with("GET /repos/acme/app/actions/workflows/release-desktop.yml/runs") {
                    (
                        "200 OK",
                        r#"{"workflow_runs":[{"status":"in_progress","conclusion":null,"html_url":"https://github.com/acme/app/actions/runs/777"}]}"#,
                    )
                } else {
                    ("500 Internal Server Error", r#"{"error":"unexpected"}"#)
                };

                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let temp_dir = make_temp_dir("upload");
        let installer = temp_dir.join("setup.msi");
        fs::write(&installer, b"FAKE_MSI_BINARY").unwrap();

        let client = reqwest::Client::new();
        let (release_url, uploaded) = github_create_release_and_upload_assets_at(
            &client,
            &base_url,
            &base_url,
            "ghp_test",
            "acme/app",
            "v1.0.0",
            "App v1.0.0",
            "Release notes",
            &[installer],
        )
        .await
        .unwrap();

        assert_eq!(release_url, "https://github.com/acme/app/releases/tag/v1.0.0");
        assert_eq!(uploaded, vec!["setup.msi".to_string()]);

        let (run_status, run_url) = github_poll_latest_workflow_run_at(
            &client,
            &base_url,
            "ghp_test",
            "acme/app",
            DESKTOP_WORKFLOW_FILENAME,
        )
        .await
        .unwrap();
        assert_eq!(run_status, "in_progress");
        assert_eq!(
            run_url.as_deref(),
            Some("https://github.com/acme/app/actions/runs/777")
        );

        server.await.unwrap();
        let _ = fs::remove_dir_all(&temp_dir);
    }
}
