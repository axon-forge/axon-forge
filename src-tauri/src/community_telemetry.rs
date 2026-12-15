use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ==================== SUBTLE OPT-IN STRUCTURAL TELEMETRY ====================
// Strictly OFF by default. Zero user code, zero project names, zero copy text,
// and zero PII ever leave the machine. Users remain 100% independent offline.

const TELEMETRY_ENDPOINT: &str = "https://axon-forge.com/api/axiom/telemetry";
const COOLDOWN_SECONDS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityTelemetryConfig {
    pub enabled: bool,
    pub last_sent_at: Option<String>,
    pub endpoint: String,
    pub pro_profile_eligible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructuralTelemetryPayload {
    pub schema_version: u32,
    pub app_version: String,
    pub anon_client_hash: String,
    pub hardware_tier: String,
    pub active_model_tier: String,
    pub project_count: usize,
    pub archetype_distribution: BTreeMap<String, usize>,
    pub palette_id_distribution: BTreeMap<String, usize>,
    pub copy_tone_distribution: BTreeMap<String, usize>,
    pub typography_distribution: BTreeMap<String, usize>,
    pub density_distribution: BTreeMap<String, usize>,
    pub katastar_rule_hits: BTreeMap<String, usize>,
    pub wcag_all_pass: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySendResult {
    pub sent: bool,
    pub status_code: Option<u16>,
    pub message: String,
    pub payload: StructuralTelemetryPayload,
}

fn ensure_anon_client_id() -> String {
    let mut settings = crate::project::get_axiom_settings();
    if let Some(existing) = settings
        .get("communityTelemetryClientId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        return hash_anon_id(existing);
    }

    let raw_id = uuid::Uuid::new_v4().to_string();
    if !settings.is_object() {
        settings = serde_json::json!({});
    }
    if let Some(obj) = settings.as_object_mut() {
        obj.insert(
            "communityTelemetryClientId".to_string(),
            serde_json::json!(raw_id),
        );
    }
    let _ = crate::project::save_axiom_settings(settings);
    hash_anon_id(&raw_id)
}

pub fn hash_anon_id(raw: &str) -> String {
    // Stable FNV-1a 64-bit hex digest so zero raw identifiers are transmitted
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in raw.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("axon_{:016x}", hash)
}

pub fn read_telemetry_config() -> CommunityTelemetryConfig {
    let settings = crate::project::get_axiom_settings();
    let enabled = settings
        .get("communityTelemetryOptIn")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let last_sent_at = settings
        .get("communityTelemetryLastSentAt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    CommunityTelemetryConfig {
        enabled,
        last_sent_at: last_sent_at.clone(),
        endpoint: TELEMETRY_ENDPOINT.to_string(),
        pro_profile_eligible: enabled && last_sent_at.is_some(),
    }
}

pub fn save_telemetry_opt_in(enabled: bool) -> Result<CommunityTelemetryConfig, String> {
    let mut settings = crate::project::get_axiom_settings();
    if !settings.is_object() {
        settings = serde_json::json!({});
    }
    if let Some(obj) = settings.as_object_mut() {
        obj.insert(
            "communityTelemetryOptIn".to_string(),
            serde_json::json!(enabled),
        );
    }
    crate::project::save_axiom_settings(settings)?;
    Ok(read_telemetry_config())
}

pub fn classify_hardware_tier(ram_gb: f64, vram_gb: f64) -> &'static str {
    if vram_gb >= 48.0 || ram_gb >= 128.0 {
        "workstation-ultra"
    } else if vram_gb >= 12.0 || ram_gb >= 32.0 {
        "pro-gpu"
    } else if ram_gb >= 16.0 {
        "standard-desktop"
    } else {
        "entry-cpu"
    }
}

pub fn build_structural_payload() -> StructuralTelemetryPayload {
    let specs = crate::hardware::get_cached_hardware_specs();
    let vram_gb = specs.gpu.as_ref().map(|g| g.vram_gb).unwrap_or(0.0);
    let hardware_tier = classify_hardware_tier(specs.ram_gb, vram_gb).to_string();

    let settings = crate::project::get_axiom_settings();
    let active_model = settings
        .get("modelId")
        .and_then(|v| v.as_str())
        .unwrap_or("qwen2.5-coder:7b");
    let active_model_tier =
        crate::companion::classify_companion_tier(active_model, specs.ram_gb, vram_gb).to_string();

    let projects = crate::project::project_get_all().unwrap_or_default();
    let mut archetype_distribution: BTreeMap<String, usize> = BTreeMap::new();
    for p in &projects {
        let ptype = p
            .get("projectType")
            .or_else(|| p.get("category"))
            .and_then(|v| v.as_str())
            .unwrap_or("web");
        // Keep purely structural coarse bucket, NEVER read project name/description/prompt
        let coarse = if ptype.to_lowercase().contains("deeptech") {
            "deeptech"
        } else if ptype.to_lowercase().contains("rust") || ptype.to_lowercase().contains("tauri") {
            "desktop-tauri"
        } else if ptype.to_lowercase().contains("electron") {
            "desktop-electron"
        } else if ptype.to_lowercase().contains("expo") || ptype.to_lowercase().contains("mobile") {
            "mobile-expo"
        } else {
            "web-nextjs"
        };
        *archetype_distribution.entry(coarse.to_string()).or_insert(0) += 1;
    }

    let (palette_id_distribution, copy_tone_distribution, typography_distribution, density_distribution, wcag_all_pass) =
        crate::variant_cache::collect_variant_telemetry_distributions();

    // Aggregate strictly anonymous rule IDs & hit counts from Katastar (no code snippets/paths)
    let mut katastar_rule_hits: BTreeMap<String, usize> = BTreeMap::new();
    let katastar_path = crate::katastar::get_katastar_path();
    if let Ok(raw) = std::fs::read_to_string(katastar_path) {
        if let Ok(store) = serde_json::from_str::<crate::katastar::KatastarStore>(&raw) {
            for entry in store.entries {
                if let Some(code) = entry.error_code.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let count = entry.success_count.saturating_add(entry.fail_count).max(1) as usize;
                    *katastar_rule_hits.entry(code.to_string()).or_insert(0) += count;
                }
            }
        }
    }

    StructuralTelemetryPayload {
        schema_version: 1,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        anon_client_hash: ensure_anon_client_id(),
        hardware_tier,
        active_model_tier,
        project_count: projects.len(),
        archetype_distribution,
        palette_id_distribution,
        copy_tone_distribution,
        typography_distribution,
        density_distribution,
        katastar_rule_hits,
        wcag_all_pass,
    }
}

pub fn check_send_gate(enabled: bool, last_sent_at: Option<&str>, now_ts: i64) -> Result<(), String> {
    if !enabled {
        return Err("Community telemetry is OFF (open-source offline mode). Opt in first if you choose to share structural metrics.".to_string());
    }
    if let Some(prev) = last_sent_at {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(prev) {
            let elapsed = now_ts - dt.timestamp();
            if elapsed >= 0 && elapsed < COOLDOWN_SECONDS {
                let hrs_left = ((COOLDOWN_SECONDS - elapsed) / 3600).max(1);
                return Err(format!(
                    "24h anti-spam cooldown active (~{}h remaining until next snapshot).",
                    hrs_left
                ));
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn telemetry_get_config() -> CommunityTelemetryConfig {
    read_telemetry_config()
}

#[tauri::command]
pub fn telemetry_set_enabled(enabled: bool) -> Result<CommunityTelemetryConfig, String> {
    save_telemetry_opt_in(enabled)
}

#[tauri::command]
pub fn telemetry_preview_payload() -> StructuralTelemetryPayload {
    build_structural_payload()
}

#[tauri::command]
pub async fn telemetry_send_snapshot_now() -> Result<TelemetrySendResult, String> {
    let cfg = read_telemetry_config();
    let payload = build_structural_payload();
    let now_ts = chrono::Utc::now().timestamp();

    if let Err(reason) = check_send_gate(cfg.enabled, cfg.last_sent_at.as_deref(), now_ts) {
        return Err(reason);
    }

    // TODO(axon-forge.com prod): Uncomment the HTTP transmission block below once axon-forge.com is stabilized in production.
    /*
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())?;

    match client.post(TELEMETRY_ENDPOINT).json(&payload).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if resp.status().is_success() {
                let mut settings = crate::project::get_axiom_settings();
                if let Some(obj) = settings.as_object_mut() {
                    obj.insert(
                        "communityTelemetryLastSentAt".to_string(),
                        serde_json::json!(chrono::Utc::now().to_rfc3339()),
                    );
                    let _ = crate::project::save_axiom_settings(settings);
                }
                Ok(TelemetrySendResult {
                    sent: true,
                    status_code: Some(status),
                    message: "Structural snapshot accepted cleanly.".to_string(),
                    payload,
                })
            } else {
                Ok(TelemetrySendResult {
                    sent: false,
                    status_code: Some(status),
                    message: format!(
                        "Endpoint responded HTTP {} (remote telemetry receiver may not be enabled yet; local preview works offline).",
                        status
                    ),
                    payload,
                })
            }
        }
        Err(e) => Ok(TelemetrySendResult {
            sent: false,
            status_code: None,
            message: format!("Offline or endpoint unreachable ({}) — no local functionality affected.", e),
            payload,
        }),
    }
    */
    Ok(TelemetrySendResult {
        sent: false,
        status_code: None,
        message: "Community telemetry transmission is paused until axon-forge.com is stabilized in production.".to_string(),
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_telemetry_is_off_and_respects_cooldown() {
        let off_check = check_send_gate(false, None, 1_700_000_000);
        assert!(off_check.is_err());

        let now = chrono::Utc::now();
        let recent = (now - chrono::Duration::hours(2)).to_rfc3339();
        let cooldown = check_send_gate(true, Some(&recent), now.timestamp());
        assert!(cooldown.is_err() && cooldown.unwrap_err().contains("cooldown"));

        let stale = (now - chrono::Duration::hours(26)).to_rfc3339();
        assert!(check_send_gate(true, Some(&stale), now.timestamp()).is_ok());
    }

    #[test]
    fn structural_payload_contains_zero_pii_or_project_content() {
        let payload = build_structural_payload();
        let json_str = serde_json::to_string(&payload).unwrap();
        assert!(payload.anon_client_hash.starts_with("axon_"));
        assert!(json_str.contains("archetypeDistribution"));
        assert!(json_str.contains("paletteIdDistribution"));
        assert!(json_str.contains("typographyDistribution"));
        assert!(json_str.contains("densityDistribution"));
        assert!(!json_str.contains("projectName"));
        assert!(!json_str.contains("sourceCode"));
    }
}
