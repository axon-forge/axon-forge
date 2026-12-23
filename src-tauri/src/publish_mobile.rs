use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::Duration;

pub const MOBILE_WORKFLOW_FILENAME: &str = "release-mobile-eas.yml";

/// Normalizes a reverse-DNS Android package / iOS bundle identifier (e.g. `com.axiomforge.myapp`).
pub fn sanitize_bundle_id(raw: &str) -> String {
    let segments: Vec<String> = raw
        .trim()
        .to_lowercase()
        .split('.')
        .filter_map(|seg| {
            let clean: String = seg
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if clean.is_empty() {
                return None;
            }
            if clean.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
                Some(clean)
            } else {
                Some(format!("a{}", clean))
            }
        })
        .collect();

    if segments.len() >= 2 {
        segments.join(".")
    } else if segments.len() == 1 {
        format!("com.axiomforge.{}", segments[0])
    } else {
        "com.axiomforge.app".to_string()
    }
}

/// Reads `(version, bundle_id, eas_project_id)` from `app.json` (with fallback to `package.json`).
pub fn read_expo_app_meta(proj_dir: &Path) -> (String, String, Option<String>) {
    let mut version: Option<String> = None;
    let mut slug: Option<String> = None;
    let mut bundle_id: Option<String> = None;
    let mut eas_project_id: Option<String> = None;

    if let Ok(raw) = fs::read_to_string(proj_dir.join("app.json")) {
        if let Ok(cfg) = serde_json::from_str::<Value>(&raw) {
            if let Some(expo) = cfg.get("expo") {
                version = expo
                    .get("version")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                slug = expo
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                bundle_id = expo
                    .get("android")
                    .and_then(|a| a.get("package"))
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        expo.get("ios")
                            .and_then(|i| i.get("bundleIdentifier"))
                            .and_then(|v| v.as_str())
                    })
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                eas_project_id = expo
                    .get("extra")
                    .and_then(|e| e.get("eas"))
                    .and_then(|e| e.get("projectId"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
        }
    }

    if let Ok(raw) = fs::read_to_string(proj_dir.join("package.json")) {
        if let Ok(pkg) = serde_json::from_str::<Value>(&raw) {
            if version.is_none() {
                version = pkg
                    .get("version")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
            if slug.is_none() {
                slug = pkg
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
        }
    }

    let final_version = version.unwrap_or_else(|| "0.1.0".to_string());
    let final_bundle = bundle_id
        .map(|b| sanitize_bundle_id(&b))
        .unwrap_or_else(|| {
            let base = slug
                .unwrap_or_else(|| "app".to_string())
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>();
            let safe = if base.is_empty() { "app".to_string() } else { base };
            sanitize_bundle_id(&format!("com.axiomforge.{}", safe))
        });

    (final_version, final_bundle, eas_project_id)
}

/// Idempotently prepares `eas.json`, `app.json`, and `package.json` for Expo EAS builds & OTA updates.
pub fn prepare_expo_eas_project(
    proj_dir: &Path,
    app_slug: &str,
    bundle_id: &str,
    version: &str,
    enable_ota_runtime: bool,
) -> Result<Vec<String>, String> {
    let clean_ver = crate::publish_desktop::normalize_semver(version)?;
    let clean_bundle = sanitize_bundle_id(bundle_id);
    let clean_slug = crate::publish::sanitize_repo_slug(app_slug);
    let mut notes = Vec::new();

    // 1. eas.json (idempotent merge preserving user customizations)
    let eas_path = proj_dir.join("eas.json");
    let mut eas_val: Value = if eas_path.is_file() {
        let raw = fs::read_to_string(&eas_path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };
    let eas_existed = eas_path.is_file();

    if let Some(root) = eas_val.as_object_mut() {
        let cli = root.entry("cli".to_string()).or_insert_with(|| json!({}));
        if let Some(c_obj) = cli.as_object_mut() {
            c_obj.entry("version".to_string()).or_insert_with(|| json!(">= 12.0.0"));
        }

        let build = root.entry("build".to_string()).or_insert_with(|| json!({}));
        if let Some(b_obj) = build.as_object_mut() {
            b_obj.entry("development".to_string()).or_insert_with(|| {
                json!({
                    "developmentClient": true,
                    "distribution": "internal"
                })
            });
            b_obj.entry("preview".to_string()).or_insert_with(|| {
                json!({
                    "distribution": "internal",
                    "channel": "preview",
                    "android": { "buildType": "apk" },
                    "ios": { "simulator": false }
                })
            });
            b_obj.entry("production".to_string()).or_insert_with(|| {
                json!({
                    "autoIncrement": true,
                    "channel": "production",
                    "android": { "buildType": "app-bundle" }
                })
            });
        }

        let submit = root.entry("submit".to_string()).or_insert_with(|| json!({}));
        if let Some(s_obj) = submit.as_object_mut() {
            s_obj.entry("production".to_string()).or_insert_with(|| json!({}));
        }
    }
    let eas_pretty = serde_json::to_string_pretty(&eas_val).map_err(|e| e.to_string())?;
    fs::write(&eas_path, format!("{}\n", eas_pretty)).map_err(|e| e.to_string())?;
    notes.push(if eas_existed {
        "Verified eas.json build profiles (preview APK + production AAB).".to_string()
    } else {
        "Created eas.json with development, preview (APK + QR), and production (AAB/IPA) profiles.".to_string()
    });

    // 2. app.json (idempotent patch or create)
    let app_path = proj_dir.join("app.json");
    let mut app_val: Value = if app_path.is_file() {
        let raw = fs::read_to_string(&app_path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!({ "expo": {} }))
    } else {
        json!({ "expo": { "name": clean_slug } })
    };
    if let Some(root) = app_val.as_object_mut() {
        let expo = root.entry("expo".to_string()).or_insert_with(|| json!({}));
        if let Some(e_obj) = expo.as_object_mut() {
            e_obj.entry("name".to_string()).or_insert_with(|| json!(clean_slug));
            e_obj.entry("slug".to_string()).or_insert_with(|| json!(clean_slug));
            e_obj.insert("version".to_string(), json!(clean_ver));

            let android = e_obj.entry("android".to_string()).or_insert_with(|| json!({}));
            if let Some(a_obj) = android.as_object_mut() {
                a_obj.insert("package".to_string(), json!(clean_bundle));
            }

            let ios = e_obj.entry("ios".to_string()).or_insert_with(|| json!({}));
            if let Some(i_obj) = ios.as_object_mut() {
                i_obj.insert("bundleIdentifier".to_string(), json!(clean_bundle));
            }

            if enable_ota_runtime && !e_obj.contains_key("runtimeVersion") {
                e_obj.insert("runtimeVersion".to_string(), json!({ "policy": "appVersion" }));
            }
        }
    }
    let app_pretty = serde_json::to_string_pretty(&app_val).map_err(|e| e.to_string())?;
    fs::write(&app_path, format!("{}\n", app_pretty)).map_err(|e| e.to_string())?;
    notes.push(format!(
        "Updated app.json (version={}, bundleId={}).",
        clean_ver, clean_bundle
    ));

    // 3. package.json version sync
    let pkg_path = proj_dir.join("package.json");
    if pkg_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(mut pkg) = serde_json::from_str::<Value>(&raw) {
                if let Some(obj) = pkg.as_object_mut() {
                    if obj.get("version").and_then(|v| v.as_str()) != Some(clean_ver.as_str()) {
                        obj.insert("version".to_string(), json!(clean_ver));
                        if let Ok(pretty) = serde_json::to_string_pretty(&pkg) {
                            let _ = fs::write(&pkg_path, format!("{}\n", pretty));
                            notes.push(format!("Synced package.json version to {}.", clean_ver));
                        }
                    }
                }
            }
        }
    }

    Ok(notes)
}

fn normalize_mobile_platform(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "ios" => "ios",
        "all" | "both" => "all",
        _ => "android",
    }
}

/// Generates `.github/workflows/release-mobile-eas.yml` for automated tag-based Expo EAS cloud builds.
pub fn prepare_expo_github_workflow(
    proj_dir: &Path,
    profile: &str,
    platform: &str,
    auto_submit: bool,
) -> Result<String, String> {
    let wf_dir = proj_dir.join(".github").join("workflows");
    fs::create_dir_all(&wf_dir).map_err(|e| e.to_string())?;
    let wf_path = wf_dir.join(MOBILE_WORKFLOW_FILENAME);

    let safe_profile = match profile.trim().to_lowercase().as_str() {
        "development" => "development",
        "production" => "production",
        _ => "preview",
    };
    let safe_platform = normalize_mobile_platform(platform);
    let submit_flag = if auto_submit && safe_profile == "production" {
        " --auto-submit"
    } else {
        ""
    };

    let yaml = format!(
        r#"name: Release Mobile (Expo EAS)

on:
  push:
    tags:
      - "mobile-v*"
  workflow_dispatch:

jobs:
  eas-build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Setup Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20

      - name: Setup Expo & EAS CLI
        uses: expo/expo-github-action@v8
        with:
          eas-version: latest
          token: ${{{{ secrets.EXPO_TOKEN }}}}

      - name: Install dependencies
        run: npm ci || npm install

      - name: Trigger EAS Build ({safe_profile} / {safe_platform})
        run: eas build --platform {safe_platform} --profile {safe_profile} --non-interactive --no-wait{submit_flag}
"#,
        safe_profile = safe_profile,
        safe_platform = safe_platform,
        submit_flag = submit_flag
    );

    fs::write(&wf_path, yaml).map_err(|e| e.to_string())?;
    Ok(format!(
        "Generated .github/workflows/{} (profile={}, platform={}).",
        MOBILE_WORKFLOW_FILENAME, safe_profile, safe_platform
    ))
}

fn extract_json_value_from_noisy_output(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    // Locate the first JSON array or object in CLI output preceded by status lines
    let arr_idx = trimmed.find('[');
    let obj_idx = trimmed.find('{');
    let start_idx = match (arr_idx, obj_idx) {
        (Some(a), Some(o)) => Some(a.min(o)),
        (Some(a), None) => Some(a),
        (None, Some(o)) => Some(o),
        (None, None) => None,
    }?;
    serde_json::from_str::<Value>(&trimmed[start_idx..]).ok()
}

/// Parses `(build_dashboard_url, artifact_url)` from `eas build --json` output.
pub fn parse_eas_build_json_output(raw: &str) -> (Option<String>, Option<String>) {
    let Some(val) = extract_json_value_from_noisy_output(raw) else {
        return (None, None);
    };
    let item = if let Some(arr) = val.as_array() {
        arr.first()
    } else {
        Some(&val)
    };
    let Some(obj) = item.and_then(|v| v.as_object()) else {
        return (None, None);
    };
    let build_url = obj
        .get("buildDetailsPageUrl")
        .or_else(|| obj.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let artifact_url = obj
        .get("artifacts")
        .and_then(|a| a.get("buildUrl").or_else(|| a.get("applicationArchiveUrl")))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    (build_url, artifact_url)
}

/// Parses `update_dashboard_url` from `eas update --json` output.
pub fn parse_eas_update_json_output(raw: &str) -> Option<String> {
    let val = extract_json_value_from_noisy_output(raw)?;
    let item = if let Some(arr) = val.as_array() {
        arr.first()?
    } else {
        &val
    };
    if let Some(url) = item
        .get("dashboardUrl")
        .or_else(|| item.get("url"))
        .and_then(|v| v.as_str())
    {
        if !url.trim().is_empty() {
            return Some(url.to_string());
        }
    }
    let proj_id = item.get("projectId").and_then(|v| v.as_str());
    let group_id = item.get("group").and_then(|v| v.as_str());
    if let (Some(pid), Some(gid)) = (proj_id, group_id) {
        return Some(format!("https://expo.dev/projects/{}/updates/{}", pid, gid));
    }
    None
}

fn format_cli_tail(stdout: &str, stderr: &str) -> String {
    let combined = format!("{}\n{}", stdout, stderr);
    if combined.chars().count() > 1500 {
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
    }
}

/// Triggers a non-interactive Expo EAS cloud build via `npx --yes eas-cli`.
pub async fn run_eas_cli_build(
    proj_dir: &Path,
    expo_token: &str,
    platform: &str,
    profile: &str,
    auto_submit: bool,
) -> Result<(Option<String>, Option<String>, Vec<String>), String> {
    let safe_platform = normalize_mobile_platform(platform);
    let safe_profile = match profile.trim().to_lowercase().as_str() {
        "development" => "development",
        "production" => "production",
        _ => "preview",
    };
    let submit_flag = if auto_submit && safe_profile == "production" {
        " --auto-submit"
    } else {
        ""
    };
    let cmd_str = format!(
        "npx --yes eas-cli build --platform {} --profile {} --non-interactive --json --no-wait{}",
        safe_platform, safe_profile, submit_flag
    );

    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", &cmd_str]);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", &cmd_str]);
        c
    };
    cmd.current_dir(proj_dir).env("EXPO_TOKEN", expo_token);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "EAS CLI build trigger timed out after 5 minutes.".to_string())?
        .map_err(|e| format!("Failed to start EAS CLI: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!(
            "EAS build failed (exit {:?}). If this is a new Expo app, run 'npx eas init' once or check your Expo token & credentials.\n{}",
            output.status.code(),
            format_cli_tail(&stdout, &stderr).trim()
        ));
    }

    let (build_url, artifact_url) = parse_eas_build_json_output(&stdout);
    let mut notes = vec![format!(
        "Queued Expo EAS {} build for {}.",
        safe_profile, safe_platform
    )];
    if build_url.is_none() {
        notes.push("Check your builds dashboard at https://expo.dev/.".to_string());
    }
    Ok((build_url, artifact_url, notes))
}

/// Publishes an instant Expo EAS OTA update via `npx --yes eas-cli`.
pub async fn run_eas_cli_update(
    proj_dir: &Path,
    expo_token: &str,
    branch: &str,
    message: &str,
) -> Result<(Option<String>, Vec<String>), String> {
    let safe_branch: String = branch
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    let safe_branch = if safe_branch.is_empty() {
        "preview".to_string()
    } else {
        safe_branch
    };
    let safe_msg = message
        .replace('"', "'")
        .replace('\n', " ")
        .replace('\r', " ")
        .trim()
        .to_string();
    let safe_msg = if safe_msg.is_empty() {
        "OTA update via Axiom Forge".to_string()
    } else {
        safe_msg
    };

    let cmd_str = format!(
        "npx --yes eas-cli update --branch {} --message \"{}\" --non-interactive --json",
        safe_branch, safe_msg
    );

    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", &cmd_str]);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", &cmd_str]);
        c
    };
    cmd.current_dir(proj_dir).env("EXPO_TOKEN", expo_token);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "EAS OTA update timed out after 5 minutes.".to_string())?
        .map_err(|e| format!("Failed to start EAS CLI: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!(
            "EAS OTA update failed (exit {:?}). Ensure 'expo-updates' is installed and the project is linked with Expo.\n{}",
            output.status.code(),
            format_cli_tail(&stdout, &stderr).trim()
        ));
    }

    let update_url = parse_eas_update_json_output(&stdout);
    let notes = vec![format!(
        "Published Expo EAS OTA update to branch '{}'.",
        safe_branch
    )];
    Ok((update_url, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "axon_publish_mobile_{}_{}",
            label,
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_prepare_expo_eas_project_and_app_json_idempotency() {
        let dir = make_temp_dir("eas_prep");
        fs::write(
            dir.join("package.json"),
            r#"{"name":"Pocket Pulse","version":"0.1.0","dependencies":{"expo":"~52.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("app.json"),
            r#"{"expo":{"name":"Pocket Pulse","customField":"keep-me"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("eas.json"),
            r#"{"build":{"customProfile":{"channel":"staging"}}}"#,
        )
        .unwrap();

        let notes = prepare_expo_eas_project(
            &dir,
            "Pocket Pulse",
            "com.MyStudio.123App",
            "v1.4.2",
            true,
        )
        .unwrap();
        assert!(notes.len() >= 3);

        let eas_raw = fs::read_to_string(dir.join("eas.json")).unwrap();
        let eas: Value = serde_json::from_str(&eas_raw).unwrap();
        assert_eq!(eas["build"]["preview"]["android"]["buildType"], "apk");
        assert_eq!(eas["build"]["production"]["android"]["buildType"], "app-bundle");
        assert_eq!(eas["build"]["customProfile"]["channel"], "staging");

        let app_raw = fs::read_to_string(dir.join("app.json")).unwrap();
        let app: Value = serde_json::from_str(&app_raw).unwrap();
        assert_eq!(app["expo"]["version"], "1.4.2");
        assert_eq!(app["expo"]["customField"], "keep-me");
        assert_eq!(app["expo"]["android"]["package"], "com.mystudio.a123app");
        assert_eq!(app["expo"]["ios"]["bundleIdentifier"], "com.mystudio.a123app");
        assert_eq!(app["expo"]["runtimeVersion"]["policy"], "appVersion");

        let (ver, bundle, _) = read_expo_app_meta(&dir);
        assert_eq!(ver, "1.4.2");
        assert_eq!(bundle, "com.mystudio.a123app");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_prepare_expo_github_workflow_and_cli_parsers() {
        let dir = make_temp_dir("eas_wf");
        let note = prepare_expo_github_workflow(&dir, "production", "all", true).unwrap();
        assert!(note.contains(MOBILE_WORKFLOW_FILENAME));

        let wf = fs::read_to_string(
            dir.join(".github")
                .join("workflows")
                .join(MOBILE_WORKFLOW_FILENAME),
        )
        .unwrap();
        assert!(wf.contains("expo/expo-github-action@v8"));
        assert!(wf.contains("eas build --platform all --profile production --non-interactive --no-wait --auto-submit"));
        assert!(wf.contains("mobile-v*"));

        let noisy_build_stdout = r#"
Resolving project...
✔ Build queued
[
  {
    "id": "abc-123",
    "buildDetailsPageUrl": "https://expo.dev/accounts/demo/projects/app/builds/abc-123",
    "artifacts": {
      "buildUrl": "https://expo.dev/artifacts/eas/app-preview.apk"
    }
  }
]
"#;
        let (build_url, artifact_url) = parse_eas_build_json_output(noisy_build_stdout);
        assert_eq!(
            build_url.as_deref(),
            Some("https://expo.dev/accounts/demo/projects/app/builds/abc-123")
        );
        assert_eq!(
            artifact_url.as_deref(),
            Some("https://expo.dev/artifacts/eas/app-preview.apk")
        );

        let update_stdout = r#"
Publishing update...
[{"projectId":"proj-99","group":"grp-42"}]
"#;
        let update_url = parse_eas_update_json_output(update_stdout);
        assert_eq!(
            update_url.as_deref(),
            Some("https://expo.dev/projects/proj-99/updates/grp-42")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
