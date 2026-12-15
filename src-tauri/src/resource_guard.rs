use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, RefreshKind, System};
use tauri::Emitter;

// ==================== SYSTEM RESOURCE GUARD & IDLE VARIANT WORKER ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAppUsage {
    pub name: String,
    pub process_key: String,
    pub process_count: usize,
    pub memory_mb: u64,
    pub cpu_pct: f32,
    pub category: String, // "browser" | "ide" | "container" | "communication" | "media" | "app"
    pub close_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleWorkerConfig {
    pub enabled: bool,
    pub allow_on_battery: bool,
    pub max_cache_mb: u64,
    pub quiet_notifications: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceGuardSnapshot {
    pub status: String, // "optimal" | "elevated" | "critical"
    pub ram_total_gb: f64,
    pub ram_used_gb: f64,
    pub ram_free_gb: f64,
    pub ram_pct: f64,
    pub cpu_pct: f64,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    pub vram_pct: Option<f64>,
    pub gpu_temp_c: Option<u32>,
    pub gpu_util_pct: Option<u32>,
    pub on_battery: bool,
    pub battery_pct: Option<u8>,
    pub top_open_apps: Vec<OpenAppUsage>,
    pub suggestions: Vec<String>,
    pub idle_safe_for_background_ai: bool,
    pub pause_reason: Option<String>,
    pub idle_worker_state: String, // "disabled" | "sleeping" | "prewarming" | "paused_resource" | "paused_battery" | "paused_active_task"
    pub last_idle_action: Option<String>,
    pub idle_config: IdleWorkerConfig,
}

static SYS_STATE: OnceLock<Mutex<System>> = OnceLock::new();
static LAST_IDLE_ACTION: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static CURRENT_IDLE_STATUS: OnceLock<Mutex<String>> = OnceLock::new();
static GPU_STATS_CACHE: OnceLock<Mutex<(std::time::Instant, Option<(u64, u64, Option<u32>, Option<u32>)>)>> = OnceLock::new();
static BATTERY_CACHE: OnceLock<Mutex<(std::time::Instant, (bool, Option<u8>))>> = OnceLock::new();

fn set_idle_status(state: &str, last_action: Option<String>) {
    let st = CURRENT_IDLE_STATUS.get_or_init(|| Mutex::new("disabled".to_string()));
    if let Ok(mut g) = st.lock() {
        *g = state.to_string();
    }
    if let Some(act) = last_action {
        let la = LAST_IDLE_ACTION.get_or_init(|| Mutex::new(None));
        if let Ok(mut g) = la.lock() {
            *g = Some(act);
        }
    }
}

pub fn get_idle_worker_config() -> IdleWorkerConfig {
    let settings = crate::project::get_axiom_settings();
    IdleWorkerConfig {
        enabled: settings
            .get("idleVariantCronEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false), // OFF by default (explicit user opt-in)
        allow_on_battery: settings
            .get("idleAllowOnBattery")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        max_cache_mb: settings
            .get("variantCacheMaxMb")
            .and_then(|v| v.as_u64())
            .unwrap_or(50)
            .clamp(10, 500),
        quiet_notifications: settings
            .get("quietNotifications")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

pub fn save_idle_worker_config(cfg: &IdleWorkerConfig) -> Result<(), String> {
    let mut settings = crate::project::get_axiom_settings();
    if !settings.is_object() {
        settings = serde_json::json!({});
    }
    if let Some(obj) = settings.as_object_mut() {
        obj.insert("idleVariantCronEnabled".to_string(), serde_json::json!(cfg.enabled));
        obj.insert("idleAllowOnBattery".to_string(), serde_json::json!(cfg.allow_on_battery));
        obj.insert(
            "variantCacheMaxMb".to_string(),
            serde_json::json!(cfg.max_cache_mb.clamp(10, 500)),
        );
        obj.insert("quietNotifications".to_string(), serde_json::json!(cfg.quiet_notifications));
    }
    crate::project::save_axiom_settings(settings)?;
    if !cfg.enabled {
        set_idle_status("disabled", None);
    } else {
        set_idle_status("sleeping", None);
    }
    Ok(())
}

// ==================== OS SYSTEM PROCESS FILTER & FRIENDLY APP MAP ====================

pub fn is_ignored_os_or_runtime_process(raw_name: &str) -> bool {
    let low = raw_name.trim().to_lowercase();
    let stem = low.strip_suffix(".exe").unwrap_or(&low);
    matches!(
        stem,
        "" | "system"
            | "idle"
            | "system idle process"
            | "registry"
            | "memory compression"
            | "smss"
            | "csrss"
            | "wininit"
            | "winlogon"
            | "services"
            | "lsass"
            | "svchost"
            | "fontdrvhost"
            | "dwm"
            | "explorer"
            | "sihost"
            | "taskhostw"
            | "runtimebroker"
            | "searchhost"
            | "searchindexer"
            | "startmenuexperiencehost"
            | "shellexperiencehost"
            | "ctfmon"
            | "conhost"
            | "audiodg"
            | "spoolsv"
            | "wmiprvse"
            | "msmpeng"
            | "nissrv"
            | "securityhealthservice"
            | "dashost"
            | "dllhost"
            | "textinputhost"
            | "lockapp"
            | "widgetservice"
            | "widgets"
            | "webview2"
            | "msedgewebview2"
            | "axiom-forge-rust"
            | "axon-forge"
            | "ollama"
            | "ollama app"
            | "ollama_llama_server"
            | "kernel_task"
            | "launchd"
            | "systemd"
            | "init"
    )
}

pub fn classify_friendly_app(raw_name: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    let low = raw_name.trim().to_lowercase();
    let stem = low.strip_suffix(".exe").unwrap_or(&low);

    if stem == "chrome" || stem == "google chrome" {
        ("chrome", "Google Chrome", "browser", "Close unused browser tabs or Chrome windows to free RAM before running local AI.")
    } else if stem == "msedge" || stem == "edge" {
        ("msedge", "Microsoft Edge", "browser", "Close unused Edge tabs or background browser windows.")
    } else if stem == "firefox" {
        ("firefox", "Mozilla Firefox", "browser", "Close unused Firefox tabs to reclaim memory.")
    } else if stem == "brave" {
        ("brave", "Brave Browser", "browser", "Close unused Brave tabs or windows.")
    } else if stem == "opera" || stem == "opera_gx" {
        ("opera", "Opera", "browser", "Close unused Opera tabs or background windows.")
    } else if stem == "code" || stem == "code - insiders" || stem == "cursor" {
        let label = if stem == "cursor" { "Cursor" } else { "VS Code" };
        ("ide_code", label, "ide", "Close extra editor windows or heavy language servers if RAM is tight.")
    } else if stem.contains("docker") || stem == "vmmem" || stem == "vmmemwsl" {
        ("docker_wsl", "Docker / WSL2", "container", "Stop idle containers or run `wsl --shutdown` if you are not actively using them.")
    } else if stem.contains("discord") {
        ("discord", "Discord", "communication", "Quit Discord temporarily to free memory and GPU acceleration.")
    } else if stem.contains("slack") {
        ("slack", "Slack", "communication", "Close Slack desktop workspaces if not actively chatting.")
    } else if stem.contains("teams") || stem == "ms-teams" {
        ("teams", "Microsoft Teams", "communication", "Quit Microsoft Teams when not in calls to free 400-900 MB RAM.")
    } else if stem.contains("spotify") {
        ("spotify", "Spotify", "media", "Close Spotify desktop if running short on memory.")
    } else if stem.contains("figma") {
        ("figma", "Figma", "media", "Close heavy Figma tabs/windows to free RAM & GPU VRAM.")
    } else if stem.contains("photoshop") || stem.contains("premiere") || stem.contains("afterfx") || stem.contains("blender") {
        ("creative_suite", "Creative / 3D App", "media", "Close GPU-heavy creative software while running local LLM models.")
    } else if stem.contains("steam") || stem.contains("epicgames") {
        ("gaming", "Game Launcher / Game", "media", "Close background game launchers/games to reclaim RAM & VRAM.")
    } else if stem.starts_with("node") {
        ("node", "Node.js Processes", "ide", "Stop idle local dev servers (`Stop Server`) you are no longer previewing.")
    } else {
        ("other_app", "", "app", "Close unused windows of this application if memory pressure is high.")
    }
}

pub fn aggregate_open_user_apps(raw_processes: &[(String, u64, f32)]) -> Vec<OpenAppUsage> {
    let mut grouped: HashMap<String, OpenAppUsage> = HashMap::new();

    for (raw_name, mem_bytes, cpu_pct) in raw_processes {
        if is_ignored_os_or_runtime_process(raw_name) {
            continue;
        }
        let mem_mb = mem_bytes / (1024 * 1024);
        let (key_slice, friendly_slice, cat, hint) = classify_friendly_app(raw_name);
        let stem = raw_name
            .trim()
            .strip_suffix(".exe")
            .or_else(|| raw_name.trim().strip_suffix(".EXE"))
            .unwrap_or(raw_name.trim());

        let (key, name) = if !friendly_slice.is_empty() {
            (key_slice.to_string(), friendly_slice.to_string())
        } else {
            (format!("raw:{}", stem.to_lowercase()), stem.to_string())
        };

        let entry = grouped.entry(key.clone()).or_insert_with(|| OpenAppUsage {
            name,
            process_key: key,
            process_count: 0,
            memory_mb: 0,
            cpu_pct: 0.0,
            category: cat.to_string(),
            close_hint: hint.to_string(),
        });
        entry.process_count += 1;
        entry.memory_mb = entry.memory_mb.saturating_add(mem_mb);
        entry.cpu_pct += cpu_pct;
    }

    let mut list: Vec<OpenAppUsage> = grouped
        .into_values()
        .filter(|a| a.memory_mb >= 40) // Ignore tiny < 40 MB helper utilities
        .collect();
    list.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
    list.truncate(6);
    list
}

pub fn build_resource_suggestions(
    ram_pct: f64,
    ram_free_gb: f64,
    cpu_pct: f64,
    vram_pct: Option<f64>,
    gpu_temp_c: Option<u32>,
    apps: &[OpenAppUsage],
) -> (String, Vec<String>) {
    let high_ram = ram_pct >= 72.0 || ram_free_gb < 4.5;
    let critical_ram = ram_pct >= 84.0 || ram_free_gb < 2.2;
    let high_cpu = cpu_pct >= 72.0;
    let high_vram = vram_pct.map_or(false, |v| v >= 78.0);
    let warm_gpu = gpu_temp_c.map_or(false, |t| t >= 78);
    let hot_gpu = gpu_temp_c.map_or(false, |t| t >= 82);

    let status = if critical_ram || cpu_pct >= 88.0 || vram_pct.map_or(false, |v| v >= 90.0) || hot_gpu {
        "critical"
    } else if high_ram || high_cpu || high_vram || warm_gpu {
        "elevated"
    } else {
        "optimal"
    };

    let mut suggestions = Vec::new();
    if let Some(temp) = gpu_temp_c {
        if temp >= 82 {
            suggestions.push(format!(
                "GPU temperature is critical ({}°C) — heavy ML verification and background workers are paused to protect hardware.",
                temp
            ));
        } else if temp >= 78 {
            suggestions.push(format!(
                "GPU temperature is elevated ({}°C) — allow cooling or lower concurrent GPU workloads before training/pytest.",
                temp
            ));
        }
    }
    if high_ram || high_vram {
        for app in apps.iter().filter(|a| a.memory_mb >= 250).take(3) {
            suggestions.push(format!(
                "Close {} ({} MB RAM across {} process{}) — {}",
                app.name,
                app.memory_mb,
                app.process_count,
                if app.process_count == 1 { "" } else { "es" },
                app.close_hint
            ));
        }
    }
    if high_vram {
        if let Some(vp) = vram_pct {
            suggestions.push(format!(
                "GPU VRAM usage is at {:.0}% — close browser hardware-accelerated video tabs or 3D/creative apps to prevent Ollama offloading to slow CPU.",
                vp
            ));
        }
    }
    if high_cpu {
        if let Some(top_cpu) = apps.iter().max_by(|a, b| a.cpu_pct.partial_cmp(&b.cpu_pct).unwrap_or(std::cmp::Ordering::Equal)) {
            if top_cpu.cpu_pct >= 12.0 {
                suggestions.push(format!(
                    "CPU load is {:.0}% ({} using ~{:.0}% CPU). Pause heavy background jobs while generating.",
                    cpu_pct, top_cpu.name, top_cpu.cpu_pct
                ));
            }
        }
    }

    (status.to_string(), suggestions)
}

pub fn evaluate_idle_safety(
    idle_cfg: &IdleWorkerConfig,
    ram_pct: f64,
    ram_free_gb: f64,
    cpu_pct: f64,
    vram_pct: Option<f64>,
    gpu_temp_c: Option<u32>,
    on_battery: bool,
    active_generation_running: bool,
) -> (bool, Option<String>, &'static str) {
    if !idle_cfg.enabled {
        return (
            false,
            Some("Background idle pre-warming is disabled (opt-in from dashboard).".to_string()),
            "disabled",
        );
    }
    if active_generation_running {
        return (
            false,
            Some("Paused: active code generation or AI repair is running.".to_string()),
            "paused_active_task",
        );
    }
    if on_battery && !idle_cfg.allow_on_battery {
        return (
            false,
            Some("Paused: device is running on battery power.".to_string()),
            "paused_battery",
        );
    }
    if let Some(temp) = gpu_temp_c {
        if temp >= 82 {
            return (
                false,
                Some(format!("Paused for GPU thermal protection ({}°C).", temp)),
                "paused_thermal",
            );
        }
    }
    if ram_pct >= 80.0 || ram_free_gb < 3.5 {
        return (
            false,
            Some(format!(
                "Paused for RAM protection ({:.0}% used, {:.1} GB free).",
                ram_pct, ram_free_gb
            )),
            "paused_resource",
        );
    }
    if cpu_pct >= 72.0 {
        return (
            false,
            Some(format!("Paused due to high CPU load ({:.0}%).", cpu_pct)),
            "paused_resource",
        );
    }
    if let Some(vp) = vram_pct {
        if vp >= 82.0 {
            return (
                false,
                Some(format!("Paused due to high GPU VRAM usage ({:.0}%).", vp)),
                "paused_resource",
            );
        }
    }
    (true, None, "sleeping")
}

pub fn evaluate_ml_thermal_and_load_guardrail(
    ram_pct: f64,
    ram_free_gb: f64,
    cpu_pct: f64,
    gpu_temp_c: Option<u32>,
    on_battery: bool,
) -> Result<(), String> {
    if let Some(temp) = gpu_temp_c {
        if temp >= 80 {
            return Err(format!(
                "Thermal guardrail active: GPU temperature is {}°C (>= 80°C) — degrading PyTorch/pytest execution to lightweight `py_compile` + AST mode.",
                temp
            ));
        }
    }
    if ram_pct >= 85.0 || ram_free_gb < 2.5 {
        return Err(format!(
            "Memory guardrail active: RAM at {:.0}% ({:.1} GB free) — degrading heavy PyTorch/pytest run to `py_compile` + AST mode.",
            ram_pct, ram_free_gb
        ));
    }
    if cpu_pct >= 85.0 {
        return Err(format!(
            "CPU load guardrail active: CPU at {:.0}% — skipping heavy PyTorch test pass and keeping `py_compile` + AST verification.",
            cpu_pct
        ));
    }
    if on_battery {
        return Err("Battery power guardrail active — heavy PyTorch tensor execution skipped to preserve battery; `py_compile` + AST verified.".to_string());
    }
    Ok(())
}

pub fn check_ml_thermal_and_load_guardrail() -> Result<(), String> {
    let snap = collect_resource_guard_snapshot();
    evaluate_ml_thermal_and_load_guardrail(
        snap.ram_pct,
        snap.ram_free_gb,
        snap.cpu_pct,
        snap.gpu_temp_c,
        snap.on_battery,
    )
}

// ==================== NON-BLOCKING CACHED GPU / BATTERY PROBES ====================

fn probe_nvidia_gpu_cached() -> Option<(u64, u64, Option<u32>, Option<u32>)> {
    let cache = GPU_STATS_CACHE.get_or_init(|| Mutex::new((std::time::Instant::now() - std::time::Duration::from_secs(60), None)));
    if let Ok(g) = cache.lock() {
        if g.0.elapsed() < std::time::Duration::from_secs(15) {
            return g.1;
        }
    }

    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=memory.used,memory.total,temperature.gpu,utilization.gpu",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let parsed = cmd.output().ok().and_then(|out| {
        if !out.status.success() {
            return None;
        }
        let txt = String::from_utf8_lossy(&out.stdout);
        let first = txt.lines().next()?.trim();
        let mut parts = first.split(',');
        let used: u64 = parts.next()?.trim().parse().ok()?;
        let total: u64 = parts.next()?.trim().parse().ok()?;
        let temp: Option<u32> = parts.next().and_then(|s| s.trim().parse().ok());
        let util: Option<u32> = parts.next().and_then(|s| s.trim().parse().ok());
        if total > 0 {
            Some((used, total, temp, util))
        } else {
            None
        }
    });

    if let Ok(mut g) = cache.lock() {
        *g = (std::time::Instant::now(), parsed);
    }
    parsed
}

fn probe_battery_cached() -> (bool, Option<u8>) {
    let cache = BATTERY_CACHE.get_or_init(|| Mutex::new((std::time::Instant::now() - std::time::Duration::from_secs(60), (false, None))));
    if let Ok(g) = cache.lock() {
        if g.0.elapsed() < std::time::Duration::from_secs(30) {
            return g.1;
        }
    }

    #[cfg(target_os = "windows")]
    let res = {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Battery | Select-Object -First 1 BatteryStatus,EstimatedChargeRemaining | ConvertTo-Json -Compress",
        ])
        .creation_flags(0x08000000);
        cmd.output()
            .ok()
            .and_then(|out| {
                if !out.status.success() {
                    return None;
                }
                let s = String::from_utf8_lossy(&out.stdout);
                let val: serde_json::Value = serde_json::from_str(s.trim()).ok()?;
                let status_code = val.get("BatteryStatus").and_then(|v| v.as_u64()).unwrap_or(2);
                let pct = val.get("EstimatedChargeRemaining").and_then(|v| v.as_u64()).map(|n| n.min(100) as u8);
                // BatteryStatus == 1 means discharging (on battery); desktop PCs have no Win32_Battery -> None -> AC
                Some((status_code == 1, pct))
            })
            .unwrap_or((false, None))
    };

    #[cfg(target_os = "linux")]
    let res = {
        let mut on_bat = false;
        let mut pct = None;
        if let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") {
            for ent in rd.flatten() {
                let p = ent.path();
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with("BAT") {
                    if let Ok(st) = std::fs::read_to_string(p.join("status")) {
                        if st.trim().eq_ignore_ascii_case("Discharging") {
                            on_bat = true;
                        }
                    }
                    if let Ok(cap) = std::fs::read_to_string(p.join("capacity")) {
                        pct = cap.trim().parse::<u8>().ok();
                    }
                    break;
                }
            }
        }
        (on_bat, pct)
    };

    #[cfg(target_os = "macos")]
    let res = {
        std::process::Command::new("pmset")
            .args(["-g", "batt"])
            .output()
            .ok()
            .map(|o| {
                let txt = String::from_utf8_lossy(&o.stdout);
                let on_bat = txt.contains("Battery Power");
                let pct = regex::Regex::new(r"(\d+)%").ok().and_then(|re| {
                    re.captures(&txt).and_then(|c| c.get(1)?.as_str().parse::<u8>().ok())
                });
                (on_bat, pct)
            })
            .unwrap_or((false, None))
    };

    if let Ok(mut g) = cache.lock() {
        *g = (std::time::Instant::now(), res);
    }
    res
}

pub fn collect_resource_guard_snapshot() -> ResourceGuardSnapshot {
    let sys_lock = SYS_STATE.get_or_init(|| {
        Mutex::new(System::new_with_specifics(
            RefreshKind::new()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything())
                .with_processes(ProcessRefreshKind::new().with_memory().with_cpu()),
        ))
    });

    let (ram_total_bytes, ram_used_bytes, ram_avail_bytes, cpu_pct, raw_procs) = {
        let mut sys = sys_lock.lock().unwrap();
        sys.refresh_memory();
        sys.refresh_cpu_usage();
        sys.refresh_processes_specifics(ProcessRefreshKind::new().with_memory().with_cpu());

        let total = sys.total_memory().max(1);
        let used = sys.used_memory();
        let avail = sys.available_memory();
        let cpu = sys.global_cpu_info().cpu_usage() as f64;
        let procs: Vec<(String, u64, f32)> = sys
            .processes()
            .values()
            .map(|p| (p.name().to_string(), p.memory(), p.cpu_usage()))
            .collect();
        (total, used, avail, cpu, procs)
    };

    let gb = 1024.0 * 1024.0 * 1024.0;
    let ram_total_gb = (ram_total_bytes as f64 / gb * 10.0).round() / 10.0;
    let ram_used_gb = (ram_used_bytes as f64 / gb * 10.0).round() / 10.0;
    let ram_free_gb = (ram_avail_bytes as f64 / gb * 10.0).round() / 10.0;
    let ram_pct = ((ram_used_bytes as f64 / ram_total_bytes as f64) * 100.0 * 10.0).round() / 10.0;
    let cpu_rounded = (cpu_pct * 10.0).round() / 10.0;

    let gpu_stats = probe_nvidia_gpu_cached();
    let vram_used_mb = gpu_stats.map(|(u, _, _, _)| u);
    let vram_total_mb = gpu_stats.map(|(_, t, _, _)| t);
    let vram_pct = gpu_stats.map(|(u, t, _, _)| ((u as f64 / t.max(1) as f64) * 100.0 * 10.0).round() / 10.0);
    let gpu_temp_c = gpu_stats.and_then(|(_, _, temp, _)| temp);
    let gpu_util_pct = gpu_stats.and_then(|(_, _, _, util)| util);

    let (on_battery, battery_pct) = probe_battery_cached();
    let top_open_apps = aggregate_open_user_apps(&raw_procs);
    let (status, suggestions) = build_resource_suggestions(ram_pct, ram_free_gb, cpu_rounded, vram_pct, gpu_temp_c, &top_open_apps);

    let idle_cfg = get_idle_worker_config();
    let active_running = crate::orchestrator::has_any_active_task();
    let (idle_safe, pause_reason, computed_state) = evaluate_idle_safety(
        &idle_cfg,
        ram_pct,
        ram_free_gb,
        cpu_rounded,
        vram_pct,
        gpu_temp_c,
        on_battery,
        active_running,
    );

    let cur_status = CURRENT_IDLE_STATUS
        .get_or_init(|| Mutex::new("disabled".to_string()))
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| computed_state.to_string());

    let idle_worker_state = if cur_status == "prewarming" && idle_cfg.enabled {
        "prewarming".to_string()
    } else {
        computed_state.to_string()
    };

    let last_idle_action = LAST_IDLE_ACTION
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone());

    ResourceGuardSnapshot {
        status,
        ram_total_gb,
        ram_used_gb,
        ram_free_gb,
        ram_pct,
        cpu_pct: cpu_rounded,
        vram_used_mb,
        vram_total_mb,
        vram_pct,
        gpu_temp_c,
        gpu_util_pct,
        on_battery,
        battery_pct,
        top_open_apps,
        suggestions,
        idle_safe_for_background_ai: idle_safe,
        pause_reason,
        idle_worker_state,
        last_idle_action,
        idle_config: idle_cfg,
    }
}

#[tauri::command]
pub fn system_get_resource_guard_snapshot() -> ResourceGuardSnapshot {
    collect_resource_guard_snapshot()
}

#[tauri::command]
pub fn system_set_idle_worker_config(
    enabled: bool,
    allow_on_battery: bool,
    max_cache_mb: u64,
    quiet_notifications: Option<bool>,
) -> Result<ResourceGuardSnapshot, String> {
    let prev = get_idle_worker_config();
    let cfg = IdleWorkerConfig {
        enabled,
        allow_on_battery,
        max_cache_mb: max_cache_mb.clamp(10, 500),
        quiet_notifications: quiet_notifications.unwrap_or(prev.quiet_notifications),
    };
    save_idle_worker_config(&cfg)?;
    Ok(collect_resource_guard_snapshot())
}

// ==================== OPT-IN IDLE VARIANT PRE-WARMING WORKER ====================
// Strictly emits UI events ONLY on meaningful state transitions (zero spam when idle/away).

pub fn spawn_idle_variant_worker(app_handle: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Initial settle delay so startup & cold-start projects are never touched
        tokio::time::sleep(std::time::Duration::from_secs(45)).await;
        let mut last_emitted_reason: Option<String> = None;

        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;

            let cfg = get_idle_worker_config();
            if !cfg.enabled {
                set_idle_status("disabled", None);
                last_emitted_reason = None;
                continue;
            }

            if crate::orchestrator::has_any_active_task() {
                set_idle_status("paused_active_task", None);
                continue;
            }

            if crate::orchestrator::seconds_since_last_ai_activity() < 75 {
                set_idle_status("paused_active_task", None);
                continue;
            }

            let snap = collect_resource_guard_snapshot();
            if !snap.idle_safe_for_background_ai {
                set_idle_status(&snap.idle_worker_state, None);
                if snap.idle_worker_state == "paused_resource" || snap.idle_worker_state == "paused_battery" || snap.idle_worker_state == "paused_thermal" {
                    let key = format!("{}:{}", snap.idle_worker_state, snap.pause_reason.as_deref().unwrap_or(""));
                    if last_emitted_reason.as_deref() != Some(&key) {
                        last_emitted_reason = Some(key);
                        let _ = app_handle.emit("resource-guard:notice", serde_json::json!({
                            "kind": "idle_paused",
                            "severity": "warning",
                            "reasonCode": snap.idle_worker_state,
                            "message": snap.pause_reason.unwrap_or_else(|| "Idle worker paused due to system resources.".to_string()),
                            "quietOnlyWhenFocused": cfg.quiet_notifications
                        }));
                    }
                }
                continue;
            }

            last_emitted_reason = None;
            crate::orchestrator::clear_idle_preemption();

            // Pick only the most recently updated ready project to gently pre-warm 1 tone
            let candidate_id = crate::project::project_get_all()
                .ok()
                .and_then(|mut list| {
                    list.sort_by(|a, b| {
                        let ua = a.get("updatedAt").and_then(|v| v.as_str()).unwrap_or("");
                        let ub = b.get("updatedAt").and_then(|v| v.as_str()).unwrap_or("");
                        ub.cmp(ua)
                    });
                    list.into_iter().find_map(|p| {
                        let st = p.get("status").and_then(|v| v.as_str()).unwrap_or("");
                        if st == "ready" || st == "completed" || st == "imported" {
                            p.get("id").and_then(|v| v.as_str()).map(|s| s.to_string())
                        } else {
                            None
                        }
                    })
                });

            if let Some(pid) = candidate_id {
                set_idle_status("prewarming", None);
                match crate::variant_cache::prewarm_one_idle_tone_for_project(&pid).await {
                    Ok(Some(tone_name)) => {
                        let msg = format!("Pre-warmed '{}' copy style for project {}", tone_name, pid);
                        set_idle_status("sleeping", Some(msg.clone()));
                        let _ = app_handle.emit("resource-guard:notice", serde_json::json!({
                            "kind": "idle_prewarmed",
                            "severity": "info",
                            "reasonCode": "prewarm_complete",
                            "message": msg,
                            "quietOnlyWhenFocused": cfg.quiet_notifications
                        }));
                    }
                    Ok(None) | Err(_) => {
                        set_idle_status("sleeping", None);
                    }
                }
            } else {
                set_idle_status("sleeping", None);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_system_processes_and_aggregates_browsers() {
        let mb = 1024 * 1024;
        let sample = vec![
            ("svchost.exe".to_string(), 900 * mb, 5.0),
            ("System".to_string(), 500 * mb, 2.0),
            ("ollama_llama_server.exe".to_string(), 3200 * mb, 20.0),
            ("chrome.exe".to_string(), 650 * mb, 4.0),
            ("chrome.exe".to_string(), 850 * mb, 6.5),
            ("Code.exe".to_string(), 520 * mb, 2.5),
            ("tiny_helper.exe".to_string(), 10 * mb, 0.0),
        ];

        let agg = aggregate_open_user_apps(&sample);
        assert_eq!(agg.len(), 2);
        assert_eq!(agg[0].name, "Google Chrome");
        assert_eq!(agg[0].process_count, 2);
        assert_eq!(agg[0].memory_mb, 1500);
        assert_eq!(agg[1].name, "VS Code");
        assert_eq!(agg[1].memory_mb, 520);
    }

    #[test]
    fn generates_concrete_closure_suggestions_under_pressure() {
        let apps = vec![
            OpenAppUsage {
                name: "Google Chrome".to_string(),
                process_key: "chrome".to_string(),
                process_count: 14,
                memory_mb: 2400,
                cpu_pct: 18.0,
                category: "browser".to_string(),
                close_hint: "Close unused tabs.".to_string(),
            },
            OpenAppUsage {
                name: "Docker / WSL2".to_string(),
                process_key: "docker_wsl".to_string(),
                process_count: 2,
                memory_mb: 1900,
                cpu_pct: 3.0,
                category: "container".to_string(),
                close_hint: "Stop idle containers.".to_string(),
            },
        ];

        let (status, suggestions) = build_resource_suggestions(86.5, 2.0, 78.0, Some(88.0), Some(72), &apps);
        assert_eq!(status, "critical");
        assert!(suggestions.iter().any(|s| s.contains("Google Chrome") && s.contains("2400 MB")));
        assert!(suggestions.iter().any(|s| s.contains("Docker / WSL2") && s.contains("1900 MB")));
        assert!(suggestions.iter().any(|s| s.contains("VRAM")));
        assert!(suggestions.iter().any(|s| s.contains("CPU load")));
    }

    #[test]
    fn idle_safety_respects_opt_in_battery_and_thresholds() {
        let off = IdleWorkerConfig { enabled: false, allow_on_battery: false, max_cache_mb: 50, quiet_notifications: true };
        let (ok, _, st) = evaluate_idle_safety(&off, 35.0, 10.0, 10.0, None, Some(50), false, false);
        assert!(!ok);
        assert_eq!(st, "disabled");

        let on = IdleWorkerConfig { enabled: true, allow_on_battery: false, max_cache_mb: 50, quiet_notifications: true };
        let (ok_bat, _, st_bat) = evaluate_idle_safety(&on, 35.0, 10.0, 10.0, None, Some(50), true, false);
        assert!(!ok_bat);
        assert_eq!(st_bat, "paused_battery");

        let (ok_ram, _, st_ram) = evaluate_idle_safety(&on, 85.0, 2.0, 10.0, None, Some(50), false, false);
        assert!(!ok_ram);
        assert_eq!(st_ram, "paused_resource");

        let (ok_hot, _, st_hot) = evaluate_idle_safety(&on, 45.0, 9.0, 12.0, Some(30.0), Some(83), false, false);
        assert!(!ok_hot);
        assert_eq!(st_hot, "paused_thermal");

        let (ok_go, _, st_go) = evaluate_idle_safety(&on, 45.0, 9.0, 12.0, Some(30.0), Some(62), false, false);
        assert!(ok_go);
        assert_eq!(st_go, "sleeping");
    }

    #[test]
    fn thermal_and_load_guardrail_protects_ml_execution() {
        assert!(evaluate_ml_thermal_and_load_guardrail(40.0, 10.0, 25.0, Some(68), false).is_ok());
        let hot = evaluate_ml_thermal_and_load_guardrail(40.0, 10.0, 25.0, Some(82), false);
        assert!(hot.is_err() && hot.unwrap_err().contains("82°C"));
        let mem = evaluate_ml_thermal_and_load_guardrail(88.0, 1.8, 25.0, Some(60), false);
        assert!(mem.is_err() && mem.unwrap_err().contains("Memory guardrail"));
        let bat = evaluate_ml_thermal_and_load_guardrail(40.0, 10.0, 25.0, Some(60), true);
        assert!(bat.is_err() && bat.unwrap_err().contains("Battery"));
    }
}
