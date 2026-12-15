use serde::{Deserialize, Serialize};
use serde_json::Value;

// ==================== APP-WIDE AXON FORGE COMPANION ====================
// Collaborator & Architect Assistant that knows Axiom Forge's exact capabilities,
// limitations, workflows, and current host hardware / open-app telemetry.

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompanionAction {
    pub id: String,
    pub label: String,
    pub kind: String, // "open_variant_studio" | "switch_model" | "run_autofix" | "navigate"
    pub payload: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionHint {
    pub id: String,
    pub severity: String, // "info" | "warning" | "tip"
    pub title: String,
    pub detail: String,
    pub action_route: Option<String>,
    pub action: Option<CompanionAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionStatus {
    pub active_model: String,
    pub reasoning_tier: String, // "standard" | "pro" | "workstation"
    pub ram_gb: f64,
    pub vram_gb: f64,
    pub gpu_temp_c: Option<u32>,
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
    pub suggested_actions: Vec<CompanionAction>,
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

#[derive(Debug, Clone, Default)]
pub struct ParsedCompanionContext {
    pub route: String,
    pub project_id: String,
    pub project_name: String,
    pub active_file_path: String,
    pub recent_errors: Vec<String>,
    pub safe_zones: u64,
    pub borderline_zones: u64,
    pub hallucination_zones: u64,
}

pub fn parse_companion_context(current_route: Option<&str>, app_context: Option<&Value>) -> ParsedCompanionContext {
    let mut ctx = ParsedCompanionContext {
        route: current_route
            .map(|s| s.to_string())
            .or_else(|| {
                app_context
                    .and_then(|v| v.get("route"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "/".to_string()),
        ..Default::default()
    };
    if let Some(v) = app_context {
        ctx.project_id = v.get("projectId").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        ctx.project_name = v.get("projectName").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        ctx.active_file_path = v.get("activeFilePath").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if let Some(errs) = v.get("recentErrors").and_then(|x| x.as_array()) {
            ctx.recent_errors = errs
                .iter()
                .filter_map(|e| e.as_str().map(|s| s.trim().chars().take(180).collect::<String>()))
                .filter(|s| !s.is_empty())
                .take(4)
                .collect();
        }
        if let Some(z) = v.get("llmZones") {
            ctx.safe_zones = z.get("safe").and_then(|n| n.as_u64()).unwrap_or(0);
            ctx.borderline_zones = z.get("borderline").and_then(|n| n.as_u64()).unwrap_or(0);
            ctx.hallucination_zones = z
                .get("hallucinationRisk")
                .or_else(|| z.get("hallucination"))
                .and_then(|n| n.as_u64())
                .unwrap_or(0);
        }
    }

    if ctx.safe_zones == 0 && ctx.borderline_zones == 0 && ctx.hallucination_zones == 0 && !ctx.project_id.is_empty() {
        let sum_path = crate::project::get_project_path(&ctx.project_id)
            .join(".axiom")
            .join("llm_zone_summary.json");
        if let Ok(raw) = std::fs::read_to_string(sum_path) {
            if let Ok(z) = serde_json::from_str::<Value>(&raw) {
                ctx.safe_zones = z.get("safe").and_then(|n| n.as_u64()).unwrap_or(0);
                ctx.borderline_zones = z.get("borderline").and_then(|n| n.as_u64()).unwrap_or(0);
                ctx.hallucination_zones = z
                    .get("hallucinationRisk")
                    .or_else(|| z.get("hallucination"))
                    .and_then(|n| n.as_u64())
                    .unwrap_or(0);
            }
        }
    }
    ctx
}

fn pick_best_workstation_model(ram_gb: f64, vram_gb: f64) -> &'static str {
    if vram_gb >= 150.0 || ram_gb >= 256.0 {
        "qwen3:235b"
    } else if vram_gb >= 48.0 || ram_gb >= 64.0 {
        "qwen2.5:72b"
    } else {
        "qwen2.5-coder:32b"
    }
}

pub fn compute_proactive_hints(
    ctx: &ParsedCompanionContext,
    active_model: &str,
    ram_gb: f64,
    vram_gb: f64,
    res_snap: &crate::resource_guard::ResourceGuardSnapshot,
    project_count: usize,
) -> Vec<CompanionHint> {
    let mut hints = Vec::new();
    let est_size = crate::hardware::estimate_model_size_gb(active_model);

    // 1. Live active project build / runtime errors -> 1-click Auto-Fix!
    if let Some(first_err) = ctx.recent_errors.first() {
        hints.push(CompanionHint {
            id: "active_project_error".to_string(),
            severity: "warning".to_string(),
            title: if ctx.active_file_path.is_empty() {
                "Active preview/build error detected".to_string()
            } else {
                format!("Error near {}", ctx.active_file_path)
            },
            detail: first_err.clone(),
            action_route: None,
            action: Some(CompanionAction {
                id: "act_run_autofix".to_string(),
                label: "Run AI Auto-Fix".to_string(),
                kind: "run_autofix".to_string(),
                payload: Some(first_err.clone()),
            }),
        });
    }

    // 2. LLM Abstraction-Zone spike detection
    if ctx.hallucination_zones > 0 || ctx.borderline_zones >= 3 {
        let rec_model = crate::hardware::get_hardware_profile().recommended_model_id;
        let action = if rec_model != active_model {
            Some(CompanionAction {
                id: "act_zone_switch_model".to_string(),
                label: format!("Switch to {}", rec_model),
                kind: "switch_model".to_string(),
                payload: Some(rec_model),
            })
        } else {
            Some(CompanionAction {
                id: "act_open_optimizer".to_string(),
                label: "Open AI Optimizer".to_string(),
                kind: "navigate".to_string(),
                payload: Some("/ai-optimizer".to_string()),
            })
        };
        hints.push(CompanionHint {
            id: "llm_zone_spike".to_string(),
            severity: if ctx.hallucination_zones > 0 { "warning" } else { "tip" }.to_string(),
            title: format!(
                "Generation zone check: {} safe / {} borderline / {} risk",
                ctx.safe_zones, ctx.borderline_zones, ctx.hallucination_zones
            ),
            detail: "Some steps left the optimal Safe Zone. Use file-scoped AI edits or verify Katastar telemetry in AI Optimizer.".to_string(),
            action_route: Some("/ai-optimizer".to_string()),
            action,
        });
    }

    // 3. Misconfigured model vs hardware RAM/VRAM check
    if est_size > (ram_gb * 0.85) && vram_gb < est_size {
        let rec_model = crate::hardware::get_hardware_profile().recommended_model_id;
        hints.push(CompanionHint {
            id: "model_oversized".to_string(),
            severity: "warning".to_string(),
            title: format!("Active model '{}' may swap to disk", active_model),
            detail: format!(
                "Estimated model size (~{:.1} GB) exceeds comfortable RAM headroom ({:.1} GB RAM). Switch to '{}' to avoid slow swaps or timeouts.",
                est_size, ram_gb, rec_model
            ),
            action_route: Some("/settings".to_string()),
            action: Some(CompanionAction {
                id: "act_switch_fitting_model".to_string(),
                label: format!("Switch to {}", rec_model),
                kind: "switch_model".to_string(),
                payload: Some(rec_model),
            }),
        });
    } else if (vram_gb >= 48.0 || ram_gb >= 64.0) && (active_model.contains(":7b") || active_model.contains(":3b") || active_model.contains(":1.5b")) {
        let ws_model = pick_best_workstation_model(ram_gb, vram_gb).to_string();
        hints.push(CompanionHint {
            id: "workstation_headroom".to_string(),
            severity: "tip".to_string(),
            title: "Workstation hardware can run larger open-weight models".to_string(),
            detail: format!(
                "You have {:.1} GB RAM ({:.1} GB VRAM) while running compact '{}'. Switching to '{}' gives significantly stronger architecture, Copy Q&A, and Companion reasoning.",
                ram_gb, vram_gb, active_model, ws_model
            ),
            action_route: Some("/settings".to_string()),
            action: Some(CompanionAction {
                id: "act_upgrade_ws_model".to_string(),
                label: format!("Use {}", ws_model),
                kind: "switch_model".to_string(),
                payload: Some(ws_model),
            }),
        });
    }

    // 4. GPU thermal & System Resource Guard pressure
    if let Some(temp) = res_snap.gpu_temp_c {
        if temp >= 78 {
            hints.push(CompanionHint {
                id: "gpu_thermal".to_string(),
                severity: "warning".to_string(),
                title: format!("GPU temperature at {}°C", temp),
                detail: "Heavy ML/pytest checks and idle pre-warming automatically throttle or pause above 80°C–82°C to protect hardware.".to_string(),
                action_route: None,
                action: None,
            });
        }
    }
    if res_snap.status == "critical" || res_snap.status == "elevated" {
        if let Some(first_sug) = res_snap.suggestions.first() {
            hints.push(CompanionHint {
                id: "resource_pressure".to_string(),
                severity: "warning".to_string(),
                title: format!("System memory at {:.0}% — free RAM before heavy AI runs", res_snap.ram_pct),
                detail: first_sug.clone(),
                action_route: None,
                action: None,
            });
        }
    }

    // 5. Route-specific practical guidance
    let route = ctx.route.as_str();
    if route == "/" && project_count == 0 {
        hints.push(CompanionHint {
            id: "first_project_tip".to_string(),
            severity: "info".to_string(),
            title: "Start from idea-analyzer or import a local folder".to_string(),
            detail: "Pick clear platform/domain hints (e.g. Web Next.js vs Tauri Desktop, E-Commerce vs FinTech) so Axon Forge selects matching UX flows, WCAG color chords, and copywriting voice automatically.".to_string(),
            action_route: None,
            action: None,
        });
    } else if route.contains("/editor") {
        hints.push(CompanionHint {
            id: "editor_style_tip".to_string(),
            severity: "tip".to_string(),
            title: "Try Style & Copy Studio instead of rewriting code manually".to_string(),
            detail: "Swap WCAG color chords, typography, layout density, or cached copy tones in milliseconds without disturbing layout or element IDs.".to_string(),
            action_route: None,
            action: Some(CompanionAction {
                id: "act_open_variant_studio".to_string(),
                label: "Open Style & Copy Studio".to_string(),
                kind: "open_variant_studio".to_string(),
                payload: None,
            }),
        });
    } else if route.contains("/ai-optimizer") {
        hints.push(CompanionHint {
            id: "optimizer_tip".to_string(),
            severity: "info".to_string(),
            title: "Review Katastar & Safe-Zone telemetry before exporting SFT".to_string(),
            detail: "Check which file categories trigger compile retries and export verified Katastar fixes as JSONL + Modelfile once you have a representative project cohort.".to_string(),
            action_route: None,
            action: None,
        });
    }

    hints.truncate(4);
    hints
}

fn build_companion_system_prompt(status: &CompanionStatus, ctx: &ParsedCompanionContext) -> String {
    let hints_str: String = status
        .proactive_hints
        .iter()
        .map(|h| format!("- [{}] {}: {}", h.severity, h.title, h.detail))
        .collect::<Vec<_>>()
        .join("\n");

    let errs_str = if ctx.recent_errors.is_empty() {
        "None reported".to_string()
    } else {
        ctx.recent_errors.join(" | ")
    };

    let zones_str = format!(
        "safe={}, borderline={}, hallucination_risk={}",
        ctx.safe_zones, ctx.borderline_zones, ctx.hallucination_zones
    );

    format!(
        "You are the official Axon Forge Studio Companion — a calm, honest, deeply knowledgeable architectural collaborator embedded inside the Axon Forge desktop app.\n\
         KNOWN SYSTEM CAPABILITIES & LIMITATIONS (stay strictly accurate):\n\
         - Supported stacks: Next.js Web, Electron Desktop, Rust/Tauri v2 Desktop, Expo Mobile, and DeepTech hybrid Rust/Python projects.\n\
         - Local LLM inference runs via Ollama (`127.0.0.1:11434`). Smaller models (7B) work via Safe-Zone 3-step scoped planning + Katastar + deterministic TS/Prisma/Rust sanitizers. Larger models (32B/70B/235B/671B on >=12GB VRAM / >=32GB–512GB RAM) unlock deeper reasoning, Copilot agent mode (>=22B), and Interactive Custom Copy Q&A (>=12GB VRAM or >=32GB RAM).\n\
         - External Variant Cache stores copy tones, WCAG palettes, typography presets, and layout density outside client repos as `.axvc` files (`%LOCALAPPDATA%/axiom-forge/variant-cache`).\n\
         - System Resource Guard monitors RAM/CPU/VRAM/GPU temperature and open apps, and keeps idle pre-warming OFF unless explicitly opted in.\n\
         - Current limitations to be honest about: static offline builds cannot magically test external APIs without user API keys; huge single-shot prompts overload small 7B models; running heavy browsers/Docker alongside large 32B/70B models risks RAM swapping.\n\n\
         LIVE WORKSPACE CONTEXT:\n\
         - Active route: {}\n\
         - Focused project: {}\n\
         - Active open file: {}\n\
         - Recent preview/build errors: {}\n\
         - Project LLM zone breakdown: {}\n\
         - Active model: {} (Reasoning Tier: {})\n\
         - Host specs: {:.1} GB RAM, {:.1} GB VRAM{} | Total projects: {}\n\
         - Proactive system observations:\n{}\n\n\
         Be practical, concise (under 180 words unless asked for deep analysis), suggest concrete next actions in Axon Forge, reference the active file or error when relevant, and respond in the user's language (English or Serbian).",
        ctx.route,
        if ctx.project_name.is_empty() { "None (App-level)" } else { &ctx.project_name },
        if ctx.active_file_path.is_empty() { "None" } else { &ctx.active_file_path },
        errs_str,
        zones_str,
        status.active_model,
        status.reasoning_tier,
        status.ram_gb,
        status.vram_gb,
        status.gpu_temp_c.map(|t| format!(", GPU {}°C", t)).unwrap_or_default(),
        status.project_count,
        if hints_str.is_empty() { "System operating cleanly.".to_string() } else { hints_str }
    )
}

#[tauri::command]
pub fn companion_get_status(
    current_route: Option<String>,
    app_context: Option<Value>,
) -> CompanionStatus {
    let ctx = parse_companion_context(current_route.as_deref(), app_context.as_ref());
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
        &ctx,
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
        gpu_temp_c: res_snap.gpu_temp_c,
        project_count,
        proactive_hints,
    }
}

#[tauri::command]
pub fn companion_switch_model(model_id: String) -> Result<String, String> {
    let clean = model_id.trim();
    if clean.is_empty() {
        return Err("Model ID cannot be empty.".to_string());
    }
    let mut settings = crate::project::get_axiom_settings();
    if !settings.is_object() {
        settings = serde_json::json!({});
    }
    if let Some(obj) = settings.as_object_mut() {
        obj.insert("modelId".to_string(), serde_json::json!(clean));
    }
    crate::project::save_axiom_settings(settings)?;
    Ok(clean.to_string())
}

#[tauri::command]
pub async fn companion_chat(
    messages: Vec<Value>,
    app_context: Value,
) -> Result<CompanionReply, String> {
    crate::orchestrator::notify_active_ai_started();
    let ctx = parse_companion_context(None, Some(&app_context));
    let status = companion_get_status(Some(ctx.route.clone()), Some(app_context));

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = crate::ollama::ollama_start_server().await;
    let model = crate::editor_ai::resolve_valid_ollama_model(&client, &status.active_model).await;

    let sys = build_companion_system_prompt(&status, &ctx);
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

    let mut suggested_actions: Vec<CompanionAction> = status
        .proactive_hints
        .iter()
        .filter_map(|h| h.action.clone())
        .collect();
    suggested_actions.truncate(2);

    Ok(CompanionReply {
        message: reply,
        model_used: model,
        reasoning_tier: status.reasoning_tier,
        proactive_hints: status.proactive_hints,
        suggested_actions,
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
            gpu_temp_c: None,
            gpu_util_pct: None,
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

        let root_ctx = parse_companion_context(Some("/"), None);
        let hints = compute_proactive_hints(&root_ctx, "qwen2.5:72b", 16.0, 6.0, &snap, 0);
        let oversized = hints.iter().find(|h| h.id == "model_oversized").unwrap();
        assert_eq!(oversized.action.as_ref().map(|a| a.kind.as_str()), Some("switch_model"));
        assert!(hints.iter().any(|h| h.id == "first_project_tip"));

        let editor_ctx_json = serde_json::json!({
            "route": "/projects/p1/editor",
            "projectId": "p1",
            "projectName": "ShopFlow",
            "activeFilePath": "src/app/page.tsx",
            "recentErrors": ["TypeError: Cannot read properties of undefined"],
            "llmZones": { "safe": 4, "borderline": 1, "hallucinationRisk": 1 }
        });
        let editor_ctx = parse_companion_context(Some("/projects/p1/editor"), Some(&editor_ctx_json));
        let ws_hints = compute_proactive_hints(&editor_ctx, "qwen2.5-coder:7b", 128.0, 48.0, &snap, 2);
        let err_hint = ws_hints.iter().find(|h| h.id == "active_project_error").unwrap();
        assert_eq!(err_hint.action.as_ref().map(|a| a.kind.as_str()), Some("run_autofix"));
        assert!(ws_hints.iter().any(|h| h.id == "llm_zone_spike"));
        let ws_hint = ws_hints.iter().find(|h| h.id == "workstation_headroom").unwrap();
        assert_eq!(ws_hint.action.as_ref().map(|a| a.kind.as_str()), Some("switch_model"));
    }
}
