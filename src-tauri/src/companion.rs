use serde::{Deserialize, Serialize};
use serde_json::Value;

// ==================== APP-WIDE AXON FORGE COMPANION ====================
// Collaborator & Architect Assistant that knows Axiom Forge's exact capabilities,
// limitations, workflows, and current host hardware / open-app telemetry.

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionHint {
    pub id: String,
    pub severity: String, // "info" | "warning" | "tip"
    pub title: String,
    pub detail: String,
    pub action_route: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionStatus {
    pub active_model: String,
    pub reasoning_tier: String, // "standard" | "pro" | "workstation"
    pub ram_gb: f64,
    pub vram_gb: f64,
    pub project_count: usize,
    pub proactive_hints: Vec<CompanionHint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionReply {
    pub message: String,
    pub model_used: String,
    pub reasoning_tier: String,
    pub proactive_hints: Vec<CompanionHint>,
}

pub fn classify_companion_tier(model_id: &str, ram_gb: f64, vram_gb: f64) -> &'static str {
    let low = model_id.to_lowercase();
    if low.contains("671b")
        || low.contains("235b")
        || low.contains("72b")
        || low.contains("70b")
        || vram_gb >= 40.0
        || ram_gb >= 64.0
    {
        "workstation"
    } else if low.contains("32b")
        || low.contains("31b")
        || low.contains("26b")
        || low.contains("14b")
        || low.contains("12b")
        || vram_gb >= 12.0
        || ram_gb >= 32.0
    {
        "pro"
    } else {
        "standard"
    }
}

pub fn compute_proactive_hints(
    current_route: Option<&str>,
    active_model: &str,
    ram_gb: f64,
    vram_gb: f64,
    res_snap: &crate::resource_guard::ResourceGuardSnapshot,
    project_count: usize,
) -> Vec<CompanionHint> {
    let mut hints = Vec::new();
    let est_size = crate::hardware::estimate_model_size_gb(active_model);

    // 1. Misconfigured model vs hardware RAM/VRAM check
    if est_size > (ram_gb * 0.85) && vram_gb < est_size {
        hints.push(CompanionHint {
            id: "model_oversized".to_string(),
            severity: "warning".to_string(),
            title: format!("Active model '{}' may swap to disk", active_model),
            detail: format!(
                "Estimated model size (~{:.1} GB) exceeds comfortable RAM headroom ({:.1} GB RAM). Switch to a better-fitting local model in Settings to avoid slow swaps or timeouts.",
                est_size, ram_gb
            ),
            action_route: Some("/settings".to_string()),
        });
    } else if (vram_gb >= 48.0 || ram_gb >= 64.0) && (active_model.contains(":7b") || active_model.contains(":3b") || active_model.contains(":1.5b")) {
        hints.push(CompanionHint {
            id: "workstation_headroom".to_string(),
            severity: "tip".to_string(),
            title: "Workstation hardware can run larger open-weight models".to_string(),
            detail: format!(
                "You have {:.1} GB RAM ({:.1} GB VRAM) while running compact '{}'. Models like Qwen 2.5 32B/72B, DeepSeek R1 70B, or Qwen 3 235B will produce significantly stronger architecture, Copy Q&A, and Companion reasoning.",
                ram_gb, vram_gb, active_model
            ),
            action_route: Some("/settings".to_string()),
        });
    }

    // 2. Live Resource Guard pressure & heavy open-program alerts
    if res_snap.status == "critical" || res_snap.status == "elevated" {
        if let Some(first_sug) = res_snap.suggestions.first() {
            hints.push(CompanionHint {
                id: "resource_pressure".to_string(),
                severity: "warning".to_string(),
                title: format!("System memory at {:.0}% — free RAM before heavy AI runs", res_snap.ram_pct),
                detail: first_sug.clone(),
                action_route: None,
            });
        }
    }

    // 3. Route-specific practical guidance
    let route = current_route.unwrap_or("/");
    if route == "/" && project_count == 0 {
        hints.push(CompanionHint {
            id: "first_project_tip".to_string(),
            severity: "info".to_string(),
            title: "Start from idea-analyzer or import a local folder".to_string(),
            detail: "Pick clear platform/domain hints (e.g. Web Next.js vs Tauri Desktop, E-Commerce vs FinTech) so Axon Forge selects matching UX flows, WCAG color chords, and copywriting voice automatically.".to_string(),
            action_route: None,
        });
    } else if route.contains("/editor") {
        hints.push(CompanionHint {
            id: "editor_style_tip".to_string(),
            severity: "tip".to_string(),
            title: "Try Style & Copy Studio instead of rewriting code manually".to_string(),
            detail: "Use the 'Style & Copy' drawer in the Editor toolbar to swap WCAG color chords (< 10 ms, 0 LLM tokens) or test cached copywriting tones without disturbing layout or element IDs.".to_string(),
            action_route: None,
        });
    } else if route.contains("/ai-optimizer") {
        hints.push(CompanionHint {
            id: "optimizer_tip".to_string(),
            severity: "info".to_string(),
            title: "Review Katastar & Safe-Zone telemetry before exporting SFT".to_string(),
            detail: "Check which file categories trigger compile retries and export verified Katastar fixes as JSONL + Modelfile once you have a representative project cohort.".to_string(),
            action_route: None,
        });
    }

    hints.truncate(4);
    hints
}

fn build_companion_system_prompt(status: &CompanionStatus, app_context: &Value) -> String {
    let route = app_context
        .get("route")
        .and_then(|v| v.as_str())
        .unwrap_or("/");
    let proj_name = app_context
        .get("projectName")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let hints_str: String = status
        .proactive_hints
        .iter()
        .map(|h| format!("- [{}] {}: {}", h.severity, h.title, h.detail))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "You are the official Axon Forge Studio Companion — a calm, honest, deeply knowledgeable architectural collaborator embedded inside the Axon Forge desktop app.\n\
         KNOWN SYSTEM CAPABILITIES & LIMITATIONS (stay strictly accurate):\n\
         - Supported stacks: Next.js Web, Electron Desktop, Rust/Tauri v2 Desktop, Expo Mobile, and DeepTech hybrid Rust/Python projects.\n\
         - Local LLM inference runs via Ollama (`127.0.0.1:11434`). Smaller models (7B) work via Safe-Zone 3-step scoped planning + Katastar + deterministic TS/Prisma/Rust sanitizers. Larger models (32B/70B/235B/671B on >=12GB VRAM / >=32GB–512GB RAM) unlock deeper reasoning, Copilot agent mode (>=22B), and Interactive Custom Copy Q&A (>=12GB VRAM or >=32GB RAM).\n\
         - External Variant Cache stores project tones/palettes outside client repos as compressed `.axvc` files (`%LOCALAPPDATA%/axiom-forge/variant-cache`). Palettes verify WCAG >=4.5:1 contrast; copy swaps never overwrite code or IDs.\n\
         - System Resource Guard monitors RAM/CPU/VRAM and open apps, and keeps idle pre-warming OFF unless explicitly opted in.\n\
         - Current limitations to be honest about: static offline builds cannot magically test external APIs without user API keys; huge single-shot prompts overload small 7B models; running heavy browsers/Docker alongside large 32B/70B models risks RAM swapping.\n\n\
         LIVE WORKSPACE CONTEXT:\n\
         - Active route: {}\n\
         - Focused project: {}\n\
         - Active model: {} (Reasoning Tier: {})\n\
         - Host specs: {:.1} GB RAM, {:.1} GB VRAM | Total projects: {}\n\
         - Proactive system observations:\n{}\n\n\
         Be practical, concise (under 180 words unless asked for deep analysis), suggest concrete next actions in Axon Forge, warn gently about resource or workflow misuse, and respond in the user's language (English or Serbian).",
        route,
        if proj_name.is_empty() { "None (App-level)" } else { proj_name },
        status.active_model,
        status.reasoning_tier,
        status.ram_gb,
        status.vram_gb,
        status.project_count,
        if hints_str.is_empty() { "System operating cleanly.".to_string() } else { hints_str }
    )
}

#[tauri::command]
pub fn companion_get_status(current_route: Option<String>) -> CompanionStatus {
    let settings = crate::project::get_axiom_settings();
    let specs = crate::hardware::get_cached_hardware_specs();
    let vram_gb = specs.gpu.as_ref().map(|g| g.vram_gb).unwrap_or(0.0);
    let ram_gb = specs.ram_gb;

    let active_model = settings
        .get("modelId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| crate::hardware::get_hardware_profile().recommended_model_id);

    let reasoning_tier = classify_companion_tier(&active_model, ram_gb, vram_gb).to_string();
    let project_count = crate::project::project_get_all().map(|v| v.len()).unwrap_or(0);
    let res_snap = crate::resource_guard::collect_resource_guard_snapshot();
    let proactive_hints = compute_proactive_hints(
        current_route.as_deref(),
        &active_model,
        ram_gb,
        vram_gb,
        &res_snap,
        project_count,
    );

    CompanionStatus {
        active_model,
        reasoning_tier,
        ram_gb: (ram_gb * 10.0).round() / 10.0,
        vram_gb: (vram_gb * 10.0).round() / 10.0,
        project_count,
        proactive_hints,
    }
}

#[tauri::command]
pub async fn companion_chat(
    messages: Vec<Value>,
    app_context: Value,
) -> Result<CompanionReply, String> {
    crate::orchestrator::notify_active_ai_started();
    let route = app_context.get("route").and_then(|v| v.as_str()).map(|s| s.to_string());
    let status = companion_get_status(route);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = crate::ollama::ollama_start_server().await;
    let model = crate::editor_ai::resolve_valid_ollama_model(&client, &status.active_model).await;

    let sys = build_companion_system_prompt(&status, &app_context);
    let mut ollama_msgs = vec![serde_json::json!({ "role": "system", "content": sys })];
    for m in messages.into_iter().take(14) {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
        if !content.trim().is_empty() && (role == "user" || role == "assistant") {
            ollama_msgs.push(serde_json::json!({ "role": role, "content": content }));
        }
    }

    let req = serde_json::json!({
        "model": model,
        "messages": ollama_msgs,
        "stream": false,
        "options": crate::hardware::build_ollama_options(&model, 0.35, Some(1024))
    });

    let resp = client
        .post("http://127.0.0.1:11434/api/chat")
        .json(&req)
        .send()
        .await
        .map_err(|e| format!("Failed connecting to local Ollama for Companion chat: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Ollama returned HTTP {}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    let reply = body
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("No response returned by local model.")
        .trim()
        .to_string();

    Ok(CompanionReply {
        message: reply,
        model_used: model,
        reasoning_tier: status.reasoning_tier,
        proactive_hints: status.proactive_hints,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_reasoning_tiers_correctly() {
        assert_eq!(classify_companion_tier("qwen2.5-coder:7b", 16.0, 6.0), "standard");
        assert_eq!(classify_companion_tier("qwen2.5-coder:14b", 32.0, 12.0), "pro");
        assert_eq!(classify_companion_tier("qwen2.5:72b", 64.0, 48.0), "workstation");
        assert_eq!(classify_companion_tier("deepseek-r1:671b", 512.0, 0.0), "workstation");
    }

    #[test]
    fn computes_proactive_hints_for_oversized_model_and_workstation() {
        let snap = crate::resource_guard::ResourceGuardSnapshot {
            status: "optimal".to_string(),
            ram_total_gb: 16.0,
            ram_used_gb: 6.0,
            ram_free_gb: 10.0,
            ram_pct: 37.5,
            cpu_pct: 12.0,
            vram_used_mb: None,
            vram_total_mb: None,
            vram_pct: None,
            on_battery: false,
            battery_pct: None,
            top_open_apps: vec![],
            suggestions: vec![],
            idle_safe_for_background_ai: false,
            pause_reason: None,
            idle_worker_state: "disabled".to_string(),
            last_idle_action: None,
            idle_config: crate::resource_guard::IdleWorkerConfig {
                enabled: false,
                allow_on_battery: false,
                max_cache_mb: 50,
                quiet_notifications: true,
            },
        };

        let hints = compute_proactive_hints(Some("/"), "qwen2.5:72b", 16.0, 6.0, &snap, 0);
        assert!(hints.iter().any(|h| h.id == "model_oversized"));
        assert!(hints.iter().any(|h| h.id == "first_project_tip"));

        let ws_hints = compute_proactive_hints(Some("/projects/p1/editor"), "qwen2.5-coder:7b", 128.0, 48.0, &snap, 2);
        assert!(ws_hints.iter().any(|h| h.id == "workstation_headroom"));
        assert!(ws_hints.iter().any(|h| h.id == "editor_style_tip"));
    }
}
