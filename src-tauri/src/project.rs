use crate::*;

// ==================== PROJECT API ====================
use std::fs;
use std::path::{Path, PathBuf};
use serde_json::Value;

pub fn get_base_dir() -> PathBuf {
    // Use standard OS data directory instead of hardcoded ~/.axon-forge
    let local_data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    local_data.join("axon-forge")
}

pub fn get_projects_file() -> PathBuf {
    get_base_dir().join("projects.json")
}

#[tauri::command]
pub fn get_axon_settings() -> Value {
    let file_path = get_base_dir().join("axon-settings.json");
    if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "{}".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    }
}

#[tauri::command]
pub fn save_axon_settings(settings: Value) -> Result<(), String> {
    let base_dir = get_base_dir();
    let _ = fs::create_dir_all(&base_dir);
    let file_path = base_dir.join("axon-settings.json");
    let content = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&file_path, content).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_projects_dir() -> PathBuf {
    get_base_dir().join("projects")
}

pub fn get_project_path(project_id: &str) -> PathBuf {
    let file_path = get_projects_file();
    if file_path.exists() {
        if let Ok(content) = fs::read_to_string(&file_path) {
            if let Ok(projects) = serde_json::from_str::<Vec<Value>>(&content) {
                if let Some(proj) = projects.iter().find(|p| p.get("id").and_then(|i| i.as_str()) == Some(project_id)) {
                    if let Some(local_path) = proj.get("localPath").and_then(|lp| lp.as_str()) {
                        let path = PathBuf::from(local_path);
                        if path.exists() {
                            return path;
                        }
                    }
                }
            }
        }
    }
    get_projects_dir().join(project_id)
}

#[tauri::command]
pub fn project_get_all() -> Result<Vec<Value>, String> {
    let file_path = get_projects_file();
    let mut projects: Vec<Value> = if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| vec![])
    } else {
        vec![]
    };

    let dir_path = get_projects_dir();
    if dir_path.exists() {
        if let Ok(entries) = fs::read_dir(&dir_path) {
            let mut registered_ids: Vec<String> = projects.iter()
                .filter_map(|p| p.get("id").and_then(|id| id.as_str()).map(|s| s.to_string()))
                .collect();

            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_dir() {
                        let folder_name = entry.file_name().to_string_lossy().to_string();
                        if !registered_ids.contains(&folder_name) {
                            let default_name = crate::orchestrator::resolve_manifest_project_name(
                                Some(&folder_name),
                                "",
                                &folder_name,
                            );
                            let new_proj = serde_json::json!({
                                "id": folder_name,
                                "name": default_name,
                                "status": "imported",
                                "createdAt": chrono::Utc::now().to_rfc3339(),
                                "updatedAt": chrono::Utc::now().to_rfc3339(),
                            });
                            projects.push(new_proj);
                            registered_ids.push(folder_name);
                        }
                    }
                }
            }
        }
    }
    
    // Reconcile raw ID names & stale "generating" statuses left behind after an app force-close or crash
    for proj in projects.iter_mut() {
        let pid = proj.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let cur_name = proj.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let cur_desc = proj.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !pid.is_empty() && crate::orchestrator::is_raw_project_id_name(&cur_name, &pid) {
            let resolved_name = crate::orchestrator::resolve_manifest_project_name(
                Some(&cur_name),
                &cur_desc,
                &pid,
            );
            if let Some(obj) = proj.as_object_mut() {
                obj.insert("name".to_string(), serde_json::json!(resolved_name));
            }
        }
        let status = proj.get("status").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !pid.is_empty() && status == "generating" && find_task_control(&pid).is_none() {
            let proj_dir = get_projects_dir().join(&pid);
            let mut resolved_status = "stopped".to_string();
            if let Some(mut cp) = load_generation_checkpoint(&proj_dir) {
                let cp_status = cp.get("status").and_then(|v| v.as_str()).unwrap_or("");
                if cp_status == "completed" || cp_status == "complete" {
                    resolved_status = "ready".to_string();
                } else if cp_status == "paused" {
                    resolved_status = "paused".to_string();
                } else {
                    cp["status"] = serde_json::json!("stopped");
                    cp["phase"] = serde_json::json!("stopped");
                    cp["overlayDismissed"] = serde_json::json!(false);
                    cp["updatedAt"] = serde_json::json!(chrono::Utc::now().to_rfc3339());
                    save_generation_checkpoint(&proj_dir, &cp);
                }
            }
            if let Some(obj) = proj.as_object_mut() {
                obj.insert("status".to_string(), serde_json::json!(resolved_status));
                obj.insert("updatedAt".to_string(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
                if resolved_status == "stopped" || resolved_status == "paused" {
                    if let Some(meta_obj) = obj.get_mut("metadata").and_then(|m| m.as_object_mut()) {
                        meta_obj.insert("overlayDismissed".to_string(), serde_json::json!(false));
                    } else {
                        obj.insert("metadata".to_string(), serde_json::json!({ "overlayDismissed": false }));
                    }
                }
            }
        }
    }

    // Always return projects sorted newest-first (by createdAt, falling back to updatedAt)
    projects.sort_by(|a, b| {
        let ta = a.get("createdAt").or_else(|| a.get("updatedAt")).and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("createdAt").or_else(|| b.get("updatedAt")).and_then(|v| v.as_str()).unwrap_or("");
        tb.cmp(ta)
    });

    let _ = fs::create_dir_all(get_base_dir());
    let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());

    Ok(projects)
}

#[derive(Serialize)]
pub struct ProjectSaveResult {
    success: bool,
    project: Option<Value>,
    error: Option<String>,
}

#[tauri::command]
pub fn project_save(mut project_data: Value) -> ProjectSaveResult {
    let file_path = get_projects_file();
    let mut projects: Vec<Value> = if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| vec![])
    } else {
        vec![]
    };

    let id = project_data.get("id").and_then(|id| id.as_str()).map(|s| s.to_string());
    
    if let Some(id_str) = &id {
        if let Some(pos) = projects.iter().position(|p| p.get("id").and_then(|i| i.as_str()) == Some(id_str)) {
            if let Some(obj) = project_data.as_object_mut() {
                obj.insert("updatedAt".to_string(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
            }
            projects[pos] = project_data.clone();
        } else {
            projects.push(project_data.clone());
        }
    } else {
        let new_id = uuid::Uuid::new_v4().to_string();
        if let Some(obj) = project_data.as_object_mut() {
            obj.insert("id".to_string(), serde_json::json!(new_id));
            obj.insert("createdAt".to_string(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
            obj.insert("updatedAt".to_string(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
        }
        projects.push(project_data.clone());
    }

    let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());
    ProjectSaveResult { success: true, project: Some(project_data), error: None }
}pub fn force_remove_dir(path: &Path) {
    if !path.exists() {
        return;
    }

    fn make_writable_and_remove(p: &Path) {
        if p.is_dir() {
            if let Ok(entries) = fs::read_dir(p) {
                for entry in entries.flatten() {
                    make_writable_and_remove(&entry.path());
                }
            }
            if let Ok(metadata) = p.metadata() {
                let mut perms = metadata.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(p, perms);
                }
            }
            let _ = fs::remove_dir(p);
        } else {
            if let Ok(metadata) = p.metadata() {
                let mut perms = metadata.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(p, perms);
                }
            }
            let _ = fs::remove_file(p);
        }
    }

    make_writable_and_remove(path);

    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            use std::process::Command;
            let path_str = path.to_string_lossy();
            let mut cmd = Command::new("cmd");
            cmd.args(&["/C", "rmdir", "/S", "/Q", &path_str]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            }
            let _ = cmd.output();
        }
    }
}

#[tauri::command]
pub fn project_delete(id: String) -> Result<bool, String> {
    let file_path = get_projects_file();
    let projects_base = get_projects_dir();

    // 1. Resolve project directory BEFORE removing from projects.json
    let proj_dir = get_project_path(&id);
    let fallback_dir = projects_base.join(&id);

    // 2. Remove project from projects.json
    if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        let mut projects: Vec<Value> = serde_json::from_str(&content).unwrap_or_else(|_| vec![]);
        projects.retain(|p| p.get("id").and_then(|i| i.as_str()) != Some(&id));
        let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap_or_default());
    }

    // 3. Delete directory if it is inside internal projects directory
    if proj_dir.exists() && proj_dir.starts_with(&projects_base) {
        force_remove_dir(&proj_dir);
    }
    if fallback_dir.exists() {
        force_remove_dir(&fallback_dir);
    }

    Ok(true)
}

#[tauri::command]
pub fn project_bulk_delete(ids: Vec<String>) -> Result<Vec<String>, String> {
    let file_path = get_projects_file();
    let projects_base = get_projects_dir();

    // 1. Resolve project directories BEFORE removing from projects.json
    let mut dirs_to_remove: Vec<PathBuf> = Vec::new();
    for id in &ids {
        let proj_dir = get_project_path(id);
        let fallback_dir = projects_base.join(id);
        if proj_dir.exists() && proj_dir.starts_with(&projects_base) {
            dirs_to_remove.push(proj_dir);
        }
        if fallback_dir.exists() && !dirs_to_remove.contains(&fallback_dir) {
            dirs_to_remove.push(fallback_dir);
        }
    }

    // 2. Remove projects from projects.json
    if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        let mut projects: Vec<Value> = serde_json::from_str(&content).unwrap_or_else(|_| vec![]);
        projects.retain(|p| {
            if let Some(id_val) = p.get("id").and_then(|i| i.as_str()) {
                !ids.iter().any(|id| id == id_val)
            } else {
                true
            }
        });
        let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap_or_default());
    }

    // 3. Remove all targeted directories
    for dir in dirs_to_remove {
        force_remove_dir(&dir);
    }

    Ok(ids)
}

#[tauri::command]
pub fn project_import_local_folder(path: String) -> Result<Value, String> {
    let folder_path = PathBuf::from(&path);
    if !folder_path.exists() || !folder_path.is_dir() {
        return Err("Selected path does not exist or is not a directory.".to_string());
    }

    // Try to determine project name
    let mut project_name = folder_path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "imported-project".to_string());

    // If package.json exists, read the name from it
    let pkg_json_path = folder_path.join("package.json");
    if pkg_json_path.exists() {
        if let Ok(content) = fs::read_to_string(&pkg_json_path) {
            if let Ok(pkg_val) = serde_json::from_str::<Value>(&content) {
                if let Some(name) = pkg_val.get("name").and_then(|n| n.as_str()) {
                    project_name = name.to_string();
                }
            }
        }
    }

    let project_id = format!("imported-{}", uuid::Uuid::new_v4().to_string()[..8].to_string());
    
    let project_data = serde_json::json!({
        "id": project_id,
        "name": project_name,
        "status": "imported",
        "localPath": path.replace('\\', "/"),
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });

    let file_path = get_projects_file();
    let mut projects: Vec<Value> = if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| vec![])
    } else {
        vec![]
    };

    projects.push(project_data.clone());
    let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());

    Ok(project_data)
}

#[tauri::command]
pub async fn project_import_github(
    repo_url: String,
    local_path: Option<String>,
    token: Option<String>,
) -> Result<Value, String> {
    let repo_name = repo_url.split('/')
        .last()
        .unwrap_or("cloned-repo")
        .trim_end_matches(".git")
        .to_string();

    let project_id = format!("github-{}", uuid::Uuid::new_v4().to_string()[..8].to_string());
    
    let target_dir = if let Some(ref path) = local_path {
        PathBuf::from(path)
    } else {
        get_projects_dir().join(&project_id)
    };

    let _ = fs::create_dir_all(target_dir.parent().unwrap());

    // Construct clone URL with token if provided
    let clone_url = if let Some(t) = token {
        if !t.trim().is_empty() {
            repo_url.replace("https://", &format!("https://{}@", t))
        } else {
            repo_url.clone()
        }
    } else {
        repo_url.clone()
    };

    // Run git clone command
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("clone").arg(&clone_url).arg(target_dir.to_str().unwrap());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    let output = cmd.output().await.map_err(|e| format!("Failed to run git clone: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git clone failed: {}", stderr));
    }

    let project_data = serde_json::json!({
        "id": project_id,
        "name": repo_name,
        "status": "imported",
        "localPath": target_dir.to_str().unwrap().replace('\\', "/"),
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });

    let file_path = get_projects_file();
    let mut projects: Vec<Value> = if file_path.exists() {
        let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
        serde_json::from_str(&content).unwrap_or_else(|_| vec![])
    } else {
        vec![]
    };

    projects.push(project_data.clone());
    let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());

    Ok(project_data)
}

#[tauri::command]
pub fn project_detect_missing_env_keys(project_id: String) -> Result<Vec<String>, String> {
    use std::collections::HashSet;
    use regex::Regex;

    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err("Project directory not found".to_string());
    }

    let mut required_keys = HashSet::new();

    // 1. Try to read .env.example
    let env_example_path = proj_dir.join(".env.example");
    if env_example_path.exists() {
        if let Ok(content) = fs::read_to_string(&env_example_path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('#') {
                    if let Some(pos) = trimmed.find('=') {
                        let key = trimmed[..pos].trim().to_string();
                        if !key.is_empty() {
                            required_keys.insert(key);
                        }
                    }
                }
            }
        }
    } else {
        // Fallback: scan source files with regex
        let env_regex = Regex::new(r"process\.env\.([A-Z0-9_]+)").unwrap();
        
        fn scan_for_env(dir: &Path, re: &Regex, keys: &mut HashSet<String>) {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    if let Ok(file_type) = entry.file_type() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let path = entry.path();
                        
                        if file_type.is_dir() {
                            if !name.starts_with('.') && name != "node_modules" && name != "dist" && name != ".next" {
                                scan_for_env(&path, re, keys);
                            }
                        } else {
                            let ext = path.extension().unwrap_or_default().to_string_lossy().to_string();
                            if ext == "js" || ext == "ts" || ext == "jsx" || ext == "tsx" {
                                if let Ok(content) = fs::read_to_string(&path) {
                                    for cap in re.captures_iter(&content) {
                                        if let Some(m) = cap.get(1) {
                                            let key = m.as_str().to_string();
                                            if key != "NODE_ENV" && key != "PORT" {
                                                keys.insert(key);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        scan_for_env(&proj_dir, &env_regex, &mut required_keys);
    }

    // 2. Read existing .env (or .env.local) to see what is already configured
    let mut configured_keys = HashSet::new();
    let env_files = vec![".env", ".env.local", ".env.development"];
    for file in env_files {
        let env_path = proj_dir.join(file);
        if env_path.exists() {
            if let Ok(content) = fs::read_to_string(&env_path) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && !trimmed.starts_with('#') {
                        if let Some(pos) = trimmed.find('=') {
                            let key = trimmed[..pos].trim().to_string();
                            let val = trimmed[pos+1..].trim();
                            if !key.is_empty() && !val.is_empty() {
                                configured_keys.insert(key);
                            }
                        }
                    }
                }
            }
        }
    }

    // Find missing keys
    let mut missing_keys: Vec<String> = required_keys.into_iter()
        .filter(|k| !configured_keys.contains(k))
        .collect();
        
    missing_keys.sort();
    Ok(missing_keys)
}

#[tauri::command]
pub fn project_save_env_keys(project_id: String, keys: HashMap<String, String>) -> Result<(), String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err("Project directory not found".to_string());
    }

    let env_path = if proj_dir.join(".env.local").exists() || !proj_dir.join(".env").exists() {
        proj_dir.join(".env.local")
    } else {
        proj_dir.join(".env")
    };

    let mut env_content = if env_path.exists() {
        fs::read_to_string(&env_path).unwrap_or_default()
    } else {
        "".to_string()
    };

    if !env_content.is_empty() && !env_content.ends_with('\n') {
        env_content.push('\n');
    }

    for (k, v) in keys {
        let mut key_replaced = false;
        let mut new_lines = Vec::new();
        
        for line in env_content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with(&format!("{}=", k)) {
                new_lines.push(format!("{}={}", k, v));
                key_replaced = true;
            } else {
                new_lines.push(line.to_string());
            }
        }

        if key_replaced {
            env_content = new_lines.join("\n") + "\n";
        } else {
            env_content.push_str(&format!("{}={}\n", k, v));
        }
    }

    fs::write(&env_path, env_content).map_err(|e| format!("Failed to write env file: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn project_update_status(id: String, status: String, metadata: Value) -> Result<bool, String> {
    let file_path = get_projects_file();
    if !file_path.exists() { return Ok(false); }

    let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
    let mut projects: Vec<Value> = serde_json::from_str(&content).unwrap_or_else(|_| vec![]);
    
    if let Some(pos) = projects.iter().position(|p| p.get("id").and_then(|i| i.as_str()) == Some(&id)) {
        if let Some(obj) = projects[pos].as_object_mut() {
            obj.insert("status".to_string(), serde_json::json!(status));
            obj.insert("updatedAt".to_string(), serde_json::json!(chrono::Utc::now().to_rfc3339()));
            
            // Merge metadata
            if let Some(existing_meta) = obj.get_mut("metadata").and_then(|m| m.as_object_mut()) {
                if let Some(new_meta) = metadata.as_object() {
                    for (k, v) in new_meta {
                        existing_meta.insert(k.clone(), v.clone());
                    }
                }
            } else {
                obj.insert("metadata".to_string(), metadata);
            }
        }
        let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());
        return Ok(true);
    }
    Ok(false)
}

/// Persists `metadata.overlayDismissed` for a project in `projects.json` without mutating `status` or `updatedAt`.
pub fn project_set_overlay_dismissed(id: &str, dismissed: bool) -> Result<bool, String> {
    let file_path = get_projects_file();
    if !file_path.exists() {
        return Ok(false);
    }

    let content = fs::read_to_string(&file_path).unwrap_or_else(|_| "[]".to_string());
    let mut projects: Vec<Value> = serde_json::from_str(&content).unwrap_or_else(|_| vec![]);

    if let Some(pos) = projects.iter().position(|p| p.get("id").and_then(|i| i.as_str()) == Some(id)) {
        if let Some(obj) = projects[pos].as_object_mut() {
            if let Some(existing_meta) = obj.get_mut("metadata").and_then(|m| m.as_object_mut()) {
                existing_meta.insert("overlayDismissed".to_string(), serde_json::json!(dismissed));
            } else {
                obj.insert("metadata".to_string(), serde_json::json!({ "overlayDismissed": dismissed }));
            }
        }
        let _ = fs::write(&file_path, serde_json::to_string_pretty(&projects).unwrap());
        return Ok(true);
    }
    Ok(false)
}

#[derive(Serialize)]
pub struct ProjectFile {
    pub path: String,
    pub language: String,
}

#[derive(Serialize)]
pub struct GetFilesResult {
    success: bool,
    files: Vec<ProjectFile>,
    error: Option<String>,
}

#[tauri::command]
pub fn project_get_files(project_id: String) -> GetFilesResult {
    let proj_dir = get_project_path(&project_id);
    let mut files = Vec::new();
    
    fn scan_dir(dir: &Path, base_dir: &Path, files: &mut Vec<ProjectFile>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let path = entry.path();
                    
                    if file_type.is_dir() {
                        if !name.starts_with('.') && name != "node_modules" {
                            scan_dir(&path, base_dir, files);
                        }
                    } else {
                        if let Ok(rel_path) = path.strip_prefix(base_dir) {
                            let rel_str = rel_path.to_string_lossy().replace("\\", "/");
                            let ext = path.extension().unwrap_or_default().to_string_lossy().to_string();
                            let lang = if ext.is_empty() { "txt".to_string() } else { ext };
                            files.push(ProjectFile { path: rel_str, language: lang });
                        }
                    }
                }
            }
        }
    }
    
    scan_dir(&proj_dir, &proj_dir, &mut files);
    
    GetFilesResult { success: true, files, error: None }
}

async fn run_git_in_dir(proj_dir: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(args).current_dir(proj_dir);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    cmd.output()
        .await
        .map_err(|e| format!("Failed to run git {}: {}", args.join(" "), e))
}

fn ensure_safe_gitignore(proj_dir: &Path) {
    let gi_path = proj_dir.join(".gitignore");
    let required = [
        "node_modules/",
        ".next/",
        "dist/",
        "target/",
        "pnpm-lock.yaml",
        ".pnpm-store/",
        ".env",
        ".env.local",
        ".env*.local",
        "*.log",
    ];
    let mut content = fs::read_to_string(&gi_path).unwrap_or_default();
    let mut changed = false;
    for entry in required {
        if !content.lines().any(|l| l.trim() == entry) {
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str(entry);
            content.push('\n');
            changed = true;
        }
    }
    if changed {
        let _ = fs::write(&gi_path, content);
    }
}

async fn ensure_git_repo_and_identity(proj_dir: &Path) -> Result<(), String> {
    if !proj_dir.join(".git").exists() {
        let init_out = run_git_in_dir(proj_dir, &["init"]).await?;
        if !init_out.status.success() {
            return Err(format!(
                "git init failed: {}",
                String::from_utf8_lossy(&init_out.stderr).trim()
            ));
        }
        let _ = run_git_in_dir(proj_dir, &["branch", "-M", "main"]).await;
    }
    let local_email = run_git_in_dir(proj_dir, &["config", "--local", "user.email"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let global_email = run_git_in_dir(proj_dir, &["config", "--global", "user.email"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let has_valid_global_email =
        !global_email.is_empty() && !global_email.to_lowercase().ends_with("@localhost");
    if local_email.eq_ignore_ascii_case("axon-forge@localhost") && has_valid_global_email {
        let _ = run_git_in_dir(proj_dir, &["config", "--local", "--unset-all", "user.email"]).await;
        let _ = run_git_in_dir(proj_dir, &["config", "--local", "--unset-all", "user.name"]).await;
    }

    let has_email = run_git_in_dir(proj_dir, &["config", "user.email"])
        .await
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);
    if !has_email {
        let _ = run_git_in_dir(proj_dir, &["config", "user.email", "axon-forge@localhost"]).await;
    }
    let has_name = run_git_in_dir(proj_dir, &["config", "user.name"])
        .await
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);
    if !has_name {
        let _ = run_git_in_dir(proj_dir, &["config", "user.name", "Axon Forge"]).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn project_commit(project_id: String, message: Option<String>) -> Result<Value, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project directory not found for '{}'.", project_id));
    }

    ensure_git_repo_and_identity(&proj_dir).await?;
    ensure_safe_gitignore(&proj_dir);
    let _ = run_git_in_dir(
        &proj_dir,
        &["rm", "--cached", "--ignore-unmatch", ".env", ".env.local"],
    )
    .await;

    let add_out = run_git_in_dir(&proj_dir, &["add", "-A"]).await?;
    if !add_out.status.success() {
        return Err(format!(
            "git add failed: {}",
            String::from_utf8_lossy(&add_out.stderr).trim()
        ));
    }

    let msg = message.unwrap_or_else(|| {
        format!(
            "Axon Forge checkpoint - {}",
            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S")
        )
    });

    let commit_out = run_git_in_dir(&proj_dir, &["commit", "-m", &msg]).await?;
    if commit_out.status.success() {
        return Ok(serde_json::json!({ "success": true, "message": msg }));
    }

    let stdout = String::from_utf8_lossy(&commit_out.stdout);
    let stderr = String::from_utf8_lossy(&commit_out.stderr);
    let combined = format!("{}\n{}", stdout, stderr);
    let low = combined.to_lowercase();
    if low.contains("nothing to commit") || low.contains("nothing added to commit") {
        return Ok(serde_json::json!({
            "success": true,
            "message": "Nothing new to commit — working tree clean."
        }));
    }

    Err(format!("git commit failed: {}", combined.trim()))
}

#[tauri::command]
pub async fn project_push_to_github(project_id: String) -> Result<Value, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project directory not found for '{}'.", project_id));
    }

    // 1. Ensure git repo + at least one commit exist
    if !proj_dir.join(".git").exists() {
        let _ = project_commit(project_id.clone(), Some("Initial commit via Axon Forge".to_string())).await?;
    }

    // 2. Get GitHub token from keyring
    let token_res = get_token("github-token".to_string());
    let token = token_res
        .value
        .filter(|s| !s.trim().is_empty());

    // 3. Detect active branch (fallback to "main")
    let branch_output = run_git_in_dir(&proj_dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let raw_branch = String::from_utf8_lossy(&branch_output.stdout).trim().to_string();
    let branch_name = if raw_branch.is_empty() || raw_branch == "HEAD" {
        "main".to_string()
    } else {
        raw_branch
    };

    // 4. Get current origin URL (or auto-create GitHub repo if missing)
    let url_output = run_git_in_dir(&proj_dir, &["remote", "get-url", "origin"]).await;
    let mut original_url = match url_output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => String::new(),
    };

    let mut clean_web_url: Option<String> = None;

    if original_url.is_empty() {
        let gh_token = token.clone().ok_or_else(|| {
            "No GitHub remote is configured and your GitHub token is missing. Add it in Settings first."
                .to_string()
        })?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("Axon-Forge-Desktop/1.0")
            .build()
            .map_err(|e| e.to_string())?;

        let user_resp = client
            .get("https://api.github.com/user")
            .bearer_auth(&gh_token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("GitHub authentication request failed: {}", e))?;
        if !user_resp.status().is_success() {
            return Err(format!(
                "GitHub authentication failed (HTTP {}). Check your GitHub token in Settings.",
                user_resp.status()
            ));
        }
        let user_json: Value = user_resp.json().await.map_err(|e| e.to_string())?;
        let gh_login = user_json
            .get("login")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Could not read GitHub username from API.".to_string())?;

        let pkg_name = fs::read_to_string(proj_dir.join("package.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()));
        let repo_name = crate::publish::sanitize_repo_slug(
            pkg_name.as_deref().unwrap_or(&project_id),
        );

        let create_resp = client
            .post("https://api.github.com/user/repos")
            .bearer_auth(&gh_token)
            .header("Accept", "application/vnd.github+json")
            .json(&serde_json::json!({
                "name": repo_name,
                "description": format!("Created via Axon Forge ({})", project_id),
                "private": true,
                "auto_init": false
            }))
            .send()
            .await
            .map_err(|e| format!("Failed to create GitHub repository: {}", e))?;
        let c_status = create_resp.status();
        if !c_status.is_success() && c_status.as_u16() != 422 {
            let err_txt = create_resp.text().await.unwrap_or_default();
            return Err(format!(
                "Failed to create GitHub repository '{}' (HTTP {}): {}",
                repo_name, c_status, err_txt
            ));
        }

        original_url = format!("https://github.com/{}/{}.git", gh_login, repo_name);
        clean_web_url = Some(format!("https://github.com/{}/{}", gh_login, repo_name));
        let _ = run_git_in_dir(&proj_dir, &["remote", "add", "origin", &original_url]).await;
    } else if original_url.starts_with("https://github.com/") {
        clean_web_url = Some(original_url.trim_end_matches(".git").to_string());
    }

    // 5. Temporarily inject token into remote URL for push
    let has_token = token.is_some();
    if let Some(ref t) = token {
        if original_url.starts_with("https://github.com/") {
            let auth_url = original_url.replace(
                "https://github.com/",
                &format!("https://x-access-token:{}@github.com/", t),
            );
            let _ = run_git_in_dir(&proj_dir, &["remote", "set-url", "origin", &auth_url]).await;
        }
    }

    // 6. Push to origin
    let push_result = run_git_in_dir(&proj_dir, &["push", "-u", "origin", &branch_name]).await;

    // 7. Always restore clean remote URL (never leave token in .git/config)
    if has_token && original_url.starts_with("https://github.com/") {
        let _ = run_git_in_dir(&proj_dir, &["remote", "set-url", "origin", &original_url]).await;
    }

    let out = push_result?;
    if out.status.success() {
        Ok(serde_json::json!({
            "success": true,
            "repoUrl": clean_web_url,
            "message": format!("Successfully pushed branch '{}' to GitHub", branch_name)
        }))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let details = if !stderr.is_empty() { stderr } else { stdout };
        Err(format!("Git push failed: {}", details))
    }
}

#[derive(Serialize)]
pub struct FileReadResult {
    success: bool,
    content: String,
    error: Option<String>,
}

#[tauri::command]
pub fn project_read_file(project_id: String, file_path: String) -> FileReadResult {
    let proj_dir = get_project_path(&project_id);
    let full_path = proj_dir.join(&file_path);
    
    if !full_path.starts_with(&proj_dir) {
        return FileReadResult { success: false, content: "".into(), error: Some("Access denied".into()) };
    }
    
    match fs::read_to_string(&full_path) {
        Ok(content) => FileReadResult { success: true, content, error: None },
        Err(e) => FileReadResult { success: false, content: "".into(), error: Some(e.to_string()) },
    }
}

#[derive(Serialize)]
pub struct FileWriteResult {
    pub success: bool,
    pub error: Option<String>,
}

#[tauri::command]
pub fn editor_write_file(project_id: String, file_path: String, content: String) -> FileWriteResult {
    let proj_dir = get_project_path(&project_id);
    let full_path = proj_dir.join(&file_path);
    
    if !full_path.starts_with(&proj_dir) {
        return FileWriteResult { success: false, error: Some("Access denied".into()) };
    }
    
    if let Some(parent) = full_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    
    match fs::write(&full_path, &content) {
        Ok(_) => {
            crate::editor_ai::refresh_project_maps_after_file_write(
                proj_dir,
                project_id,
                file_path,
                content,
            );
            FileWriteResult { success: true, error: None }
        }
        Err(e) => FileWriteResult { success: false, error: Some(e.to_string()) },
    }
}

