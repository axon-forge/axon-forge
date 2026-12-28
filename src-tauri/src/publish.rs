use crate::ollama::get_token;
use crate::project::{get_project_path, get_projects_file};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;
use tauri::Emitter;

const GITHUB_API_BASE: &str = "https://api.github.com";
const NEON_API_BASE: &str = "https://console.neon.tech/api/v2";
const VERCEL_API_BASE: &str = "https://api.vercel.com";
const CLOUDFLARE_API_BASE: &str = "https://api.cloudflare.com/client/v4";

// ==================== TYPES ====================

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PublishStateFile {
    pub github_repo_name: Option<String>,
    pub github_repo_url: Option<String>,
    pub github_username: Option<String>,
    pub neon_project_id: Option<String>,
    pub neon_project_name: Option<String>,
    pub vercel_project_id: Option<String>,
    pub vercel_project_name: Option<String>,
    pub deploy_url: Option<String>,
    pub custom_domain: Option<String>,
    pub domain_verified: bool,
    pub nextauth_secret: Option<String>,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub deploy_provider: Option<String>,
    #[serde(default)]
    pub hetzner_server_id: Option<String>,
    #[serde(default)]
    pub hetzner_server_ip: Option<String>,
    #[serde(default)]
    pub do_droplet_id: Option<String>,
    #[serde(default)]
    pub do_droplet_ip: Option<String>,
    #[serde(default)]
    pub coolify_app_uuid: Option<String>,
    #[serde(default)]
    pub coolify_base_url: Option<String>,
    #[serde(default)]
    pub local_postgres_password: Option<String>,
    #[serde(default)]
    pub last_release_tag: Option<String>,
    #[serde(default)]
    pub last_release_url: Option<String>,
    #[serde(default)]
    pub last_actions_url: Option<String>,
    #[serde(default)]
    pub last_eas_build_url: Option<String>,
    #[serde(default)]
    pub last_eas_update_url: Option<String>,
    #[serde(default)]
    pub mobile_bundle_id: Option<String>,
    #[serde(default)]
    pub aws_lightsail_instance_name: Option<String>,
    #[serde(default)]
    pub aws_lightsail_ip: Option<String>,
    #[serde(default)]
    pub vultr_instance_id: Option<String>,
    #[serde(default)]
    pub vultr_instance_ip: Option<String>,
    #[serde(default)]
    pub fly_app_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DnsRecordInstruction {
    pub record_type: String, // "A" | "CNAME" | "TXT"
    pub name: String,
    pub value: String,
    pub purpose: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublishPreflight {
    pub project_id: String,
    pub suggested_repo_name: String,
    pub has_github_token: bool,
    pub has_vercel_token: bool,
    pub has_neon_token: bool,
    pub has_cloudflare_token: bool,
    #[serde(default)]
    pub has_hetzner_token: bool,
    #[serde(default)]
    pub has_digitalocean_token: bool,
    #[serde(default)]
    pub has_coolify_token: bool,
    #[serde(default)]
    pub coolify_url_saved: Option<String>,
    #[serde(default)]
    pub has_expo_token: bool,
    #[serde(default)]
    pub has_aws_credentials: bool,
    #[serde(default)]
    pub has_vultr_token: bool,
    #[serde(default)]
    pub has_fly_token: bool,
    pub has_prisma: bool,
    #[serde(default)]
    pub has_prisma_migrations: bool,
    pub is_expo: bool,
    #[serde(default = "default_project_kind")]
    pub project_kind: String,
    #[serde(default)]
    pub desktop_version: Option<String>,
    #[serde(default)]
    pub mobile_version: Option<String>,
    #[serde(default)]
    pub mobile_bundle_id: Option<String>,
    pub detected_env_keys: Vec<String>,
    pub existing_state: Option<PublishStateFile>,
    pub compliance_summary: Option<crate::compliance::CompliancePreflightSummary>,
    pub cache_summary: Option<crate::cache_template::CachePreflightSummary>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub project_id: String,
    pub repo_name: Option<String>,
    #[serde(default)]
    pub is_private_repo: bool,
    /// "neon" | "custom_url" | "skip"
    #[serde(default = "default_db_mode")]
    pub db_mode: String,
    pub custom_database_url: Option<String>,
    pub neon_region: Option<String>,
    #[serde(default = "default_true")]
    pub run_prisma_push: bool,
    pub custom_domain: Option<String>,
    #[serde(default)]
    pub auto_cloudflare_dns: bool,
    #[serde(default = "default_true")]
    pub sync_local_env_keys: bool,
    pub vercel_team_id: Option<String>,
    #[serde(default)]
    pub upstash_redis_rest_url: Option<String>,
    #[serde(default)]
    pub upstash_redis_rest_token: Option<String>,
    #[serde(default)]
    pub redis_url: Option<String>,
    #[serde(default)]
    pub allow_destructive_push: bool,
    #[serde(default)]
    pub blob_read_write_token: Option<String>,
    #[serde(default)]
    pub attach_wildcard_subdomain: bool,
    #[serde(default)]
    pub bootstrap_admin_email: Option<String>,
    #[serde(default)]
    pub bootstrap_admin_password: Option<String>,
    #[serde(default)]
    pub google_client_id: Option<String>,
    #[serde(default)]
    pub google_client_secret: Option<String>,
    #[serde(default)]
    pub github_id: Option<String>,
    #[serde(default)]
    pub github_secret: Option<String>,
    /// "vercel" | "hetzner" | "digitalocean" | "coolify"
    #[serde(default = "default_deploy_provider")]
    pub deploy_provider: String,
    #[serde(default)]
    pub vps_region: Option<String>,
    #[serde(default)]
    pub vps_size: Option<String>,
    #[serde(default)]
    pub include_local_redis: bool,
    #[serde(default)]
    pub coolify_url: Option<String>,
    #[serde(default)]
    pub coolify_project_uuid: Option<String>,
    #[serde(default)]
    pub coolify_server_uuid: Option<String>,
    /// "github_actions" | "local_build"
    #[serde(default)]
    pub desktop_mode: Option<String>,
    #[serde(default)]
    pub release_version: Option<String>,
    #[serde(default)]
    pub desktop_platforms: Vec<String>,
    #[serde(default)]
    pub enable_auto_updater: bool,
    #[serde(default)]
    pub upload_local_to_github_release: bool,
    /// "eas_preview" | "eas_ota" | "eas_store" | "eas_github_ci"
    #[serde(default)]
    pub mobile_mode: Option<String>,
    /// "android" | "ios" | "all"
    #[serde(default)]
    pub mobile_platform: Option<String>,
    #[serde(default)]
    pub mobile_bundle_id: Option<String>,
    #[serde(default)]
    pub mobile_ota_channel: Option<String>,
    #[serde(default)]
    pub mobile_ota_message: Option<String>,
    #[serde(default)]
    pub mobile_auto_submit: bool,
}

fn default_project_kind() -> String {
    "web".to_string()
}

fn default_deploy_provider() -> String {
    "vercel".to_string()
}

fn default_db_mode() -> String {
    "neon".to_string()
}
fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublishResult {
    pub success: bool,
    pub github_url: Option<String>,
    pub deploy_url: Option<String>,
    pub custom_domain_url: Option<String>,
    pub neon_project_id: Option<String>,
    pub vercel_project_name: Option<String>,
    pub prisma_pushed: bool,
    pub domain_verified: bool,
    pub cloudflare_dns_configured: bool,
    pub dns_records: Vec<DnsRecordInstruction>,
    pub env_keys_synced: Vec<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub deploy_provider: Option<String>,
    #[serde(default)]
    pub server_ip: Option<String>,
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub release_url: Option<String>,
    #[serde(default)]
    pub actions_url: Option<String>,
    #[serde(default)]
    pub local_artifacts: Vec<String>,
    #[serde(default)]
    pub eas_build_url: Option<String>,
    #[serde(default)]
    pub eas_qr_url: Option<String>,
    #[serde(default)]
    pub eas_update_url: Option<String>,
    #[serde(default)]
    pub health_check: Option<HealthCheckResult>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckResult {
    pub checked: bool,
    pub ok: bool,
    pub http_status: Option<u16>,
    pub db_status: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DomainVerifyResult {
    pub success: bool,
    pub domain: String,
    pub verified: bool,
    pub misconfigured: bool,
    pub dns_records: Vec<DnsRecordInstruction>,
    pub message: String,
}

// ==================== HELPERS: SLUGS, STATE, ENV, VERCEL READINESS ====================

pub fn sanitize_repo_slug(raw: &str) -> String {
    let mut slug: String = raw
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let trimmed = slug.trim_matches('-').to_string();
    let base = if trimmed.is_empty() {
        "axiom-app".to_string()
    } else if trimmed.len() > 52 {
        trimmed[..52].trim_end_matches('-').to_string()
    } else {
        trimmed
    };
    base
}

fn load_publish_state(proj_dir: &Path) -> Option<PublishStateFile> {
    let p = proj_dir.join(".axon").join("publish-state.json");
    let raw = fs::read_to_string(p).ok()?;
    serde_json::from_str::<PublishStateFile>(&raw).ok()
}

fn save_publish_state(proj_dir: &Path, state: &PublishStateFile) {
    let dir = proj_dir.join(".axon");
    let _ = fs::create_dir_all(&dir);
    let p = dir.join("publish-state.json");
    if let Ok(pretty) = serde_json::to_string_pretty(state) {
        let _ = fs::write(p, pretty);
    }
}

fn update_projects_json_metadata(project_id: &str, state: &PublishStateFile, deployed_ok: bool) {
    let file_path = get_projects_file();
    if !file_path.exists() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&file_path) else {
        return;
    };
    let Ok(mut projects) = serde_json::from_str::<Vec<Value>>(&raw) else {
        return;
    };

    if let Some(proj) = projects
        .iter_mut()
        .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(project_id))
    {
        if let Some(obj) = proj.as_object_mut() {
            if deployed_ok {
                obj.insert("status".to_string(), json!("deployed"));
            }
            obj.insert("updatedAt".to_string(), json!(chrono::Utc::now().to_rfc3339()));
            let meta = obj
                .entry("metadata".to_string())
                .or_insert_with(|| json!({}));
            if let Some(m) = meta.as_object_mut() {
                if let Some(ref gh) = state.github_repo_url {
                    m.insert("githubUrl".to_string(), json!(gh));
                }
                if let Some(ref dep) = state.deploy_url {
                    m.insert("deployUrl".to_string(), json!(dep));
                }
                if let Some(ref dom) = state.custom_domain {
                    m.insert("customDomain".to_string(), json!(dom));
                    m.insert("customDomainVerified".to_string(), json!(state.domain_verified));
                }
                if let Some(ref nid) = state.neon_project_id {
                    m.insert("neonProjectId".to_string(), json!(nid));
                }
                if let Some(ref vpn) = state.vercel_project_name {
                    m.insert("vercelProjectName".to_string(), json!(vpn));
                }
            }
        }
        if let Ok(pretty) = serde_json::to_string_pretty(&projects) {
            let _ = fs::write(&file_path, pretty);
        }
    }
}

/// Extracts non-empty, non-placeholder, non-localhost environment variables from `.env.local` / `.env`
/// excluding managed keys (`DATABASE_URL`, `DIRECT_URL`, `NEXTAUTH_SECRET`, `NEXTAUTH_URL`).
pub fn extract_safe_local_env_vars(proj_dir: &Path) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    for fname in [".env", ".env.local"] {
        let p = proj_dir.join(fname);
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((k_raw, v_raw)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k_raw.trim().trim_start_matches("export ").trim();
            if key.is_empty()
                || !key
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            {
                continue;
            }
            if matches!(
                key,
                "DATABASE_URL" | "DIRECT_URL" | "NEXTAUTH_SECRET" | "NEXTAUTH_URL" | "NODE_ENV" | "PORT"
            ) {
                continue;
            }
            let val = v_raw.trim().trim_matches('"').trim_matches('\'').trim();
            if val.is_empty() {
                continue;
            }
            let low = val.to_lowercase();
            if low.contains("localhost")
                || low.contains("127.0.0.1")
                || low.starts_with("your_")
                || low.starts_with("sk-placeholder")
                || low == "changeme"
                || low == "placeholder"
            {
                continue;
            }
            vars.insert(key.to_string(), val.to_string());
        }
    }
    vars
}

/// Ensures a safe serverless Prisma build script (`scripts/axon-prisma-build.cjs`) exists
/// and is wired into `package.json`'s `build` script.
///
/// The script always runs `prisma generate`. It runs `prisma migrate deploy` (if migrations exist)
/// or `prisma db push --skip-generate` ONLY when `DATABASE_URL` is present AND either `VERCEL=1`
/// or `AXON_AUTO_PRISMA_SYNC=1` (so Docker VPS builds and local offline builds are unaffected).
/// If `DIRECT_URL` is unset and Vercel's `DATABASE_URL_UNPOOLED` is present, it bridges the two.
pub fn ensure_prisma_build_script(proj_dir: &Path) -> Result<bool, String> {
    if !proj_dir.join("prisma").join("schema.prisma").is_file() {
        return Ok(false);
    }
    let mut changed = false;

    let scripts_dir = proj_dir.join("scripts");
    let script_path = scripts_dir.join("axon-prisma-build.cjs");
    let script_content = concat!(
        "const { execSync } = require('child_process');\n",
        "const fs = require('fs');\n",
        "const path = require('path');\n\n",
        "execSync('npx prisma generate', { stdio: 'inherit' });\n\n",
        "const shouldSync =\n",
        "  Boolean(process.env.DATABASE_URL) &&\n",
        "  (process.env.VERCEL === '1' || process.env.AXON_AUTO_PRISMA_SYNC === '1');\n\n",
        "if (shouldSync) {\n",
        "  const env = { ...process.env };\n",
        "  if (!env.DIRECT_URL && env.DATABASE_URL_UNPOOLED) {\n",
        "    env.DIRECT_URL = env.DATABASE_URL_UNPOOLED;\n",
        "  }\n",
        "  const migDir = path.join(process.cwd(), 'prisma', 'migrations');\n",
        "  let hasMigrations = false;\n",
        "  try {\n",
        "    hasMigrations = fs.readdirSync(migDir, { withFileTypes: true }).some((d) => d.isDirectory());\n",
        "  } catch {}\n",
        "  const syncCmd = hasMigrations\n",
        "    ? 'npx prisma migrate deploy'\n",
        "    : 'npx prisma db push --skip-generate';\n",
        "  try {\n",
        "    console.log(`[axon-prisma-build] Running: ${syncCmd}`);\n",
        "    execSync(syncCmd, { stdio: 'inherit', env });\n",
        "  } catch (err) {\n",
        "    console.warn('[axon-prisma-build] Schema sync skipped/failed:', err && err.message ? err.message : err);\n",
        "  }\n",
        "}\n",
    );

    let existing_script = fs::read_to_string(&script_path).unwrap_or_default();
    if existing_script != script_content {
        fs::create_dir_all(&scripts_dir)
            .map_err(|e| format!("Failed creating scripts directory: {}", e))?;
        fs::write(&script_path, script_content)
            .map_err(|e| format!("Failed writing scripts/axon-prisma-build.cjs: {}", e))?;
        changed = true;
    }

    let pkg_path = proj_dir.join("package.json");
    if pkg_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(mut pkg) = serde_json::from_str::<Value>(&raw) {
                let mut pkg_changed = false;
                if pkg.get("scripts").is_none() {
                    if let Some(obj) = pkg.as_object_mut() {
                        obj.insert("scripts".to_string(), json!({}));
                    }
                }
                if let Some(scripts) = pkg.get_mut("scripts").and_then(|s| s.as_object_mut()) {
                    let postinstall = scripts
                        .get("postinstall")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !postinstall.contains("prisma generate") {
                        scripts.insert("postinstall".to_string(), json!("prisma generate"));
                        pkg_changed = true;
                    }
                    let build_cmd = scripts
                        .get("build")
                        .and_then(|v| v.as_str())
                        .unwrap_or("next build");
                    if build_cmd.contains("next build") && !build_cmd.contains("axon-prisma-build.cjs") {
                        let next_build = if let Some(idx) = build_cmd.find("next build") {
                            let tail = &build_cmd[idx..];
                            format!("node scripts/axon-prisma-build.cjs && {}", tail)
                        } else {
                            "node scripts/axon-prisma-build.cjs && next build".to_string()
                        };
                        scripts.insert("build".to_string(), json!(next_build));
                        pkg_changed = true;
                    }
                }
                if pkg_changed {
                    if let Ok(pretty) = serde_json::to_string_pretty(&pkg) {
                        fs::write(&pkg_path, pretty)
                            .map_err(|e| format!("Failed writing package.json: {}", e))?;
                        changed = true;
                    }
                }
            }
        }
    }

    Ok(changed)
}

/// Auto-scaffolds `src/app/api/health/route.ts` if the project uses Next.js App Router
/// and doesn't already provide a `/api/health` route handler.
fn ensure_health_route(proj_dir: &Path, has_prisma: bool) -> Result<bool, String> {
    let app_dir = proj_dir.join("src").join("app");
    if !app_dir.is_dir() {
        return Ok(false);
    }
    let health_dir = app_dir.join("api").join("health");
    if health_dir.join("route.ts").is_file() || health_dir.join("route.js").is_file() {
        return Ok(false);
    }
    fs::create_dir_all(&health_dir)
        .map_err(|e| format!("Failed creating src/app/api/health: {}", e))?;

    let content = if has_prisma {
        let prisma_init = if proj_dir.join("src").join("lib").join("prisma.ts").is_file() {
            "import { prisma } from '@/lib/prisma';\n"
        } else {
            "import { PrismaClient } from '@prisma/client';\nconst globalForPrisma = globalThis as unknown as { __axonHealthPrisma?: PrismaClient };\nconst prisma = globalForPrisma.__axonHealthPrisma ?? new PrismaClient();\nif (process.env.NODE_ENV !== 'production') globalForPrisma.__axonHealthPrisma = prisma;\n"
        };
        format!(
            concat!(
                "export const dynamic = 'force-dynamic';\n",
                "import {{ NextResponse }} from 'next/server';\n",
                "{prisma_init}\n",
                "export async function GET() {{\n",
                "  if (!process.env.DATABASE_URL) {{\n",
                "    return NextResponse.json(\n",
                "      {{ ok: true, db: 'not_configured', message: 'DATABASE_URL is not configured' }},\n",
                "      {{ status: 200 }}\n",
                "    );\n",
                "  }}\n",
                "  try {{\n",
                "    await prisma.$queryRawUnsafe('SELECT 1');\n",
                "    return NextResponse.json(\n",
                "      {{ ok: true, db: 'connected', message: 'App and database are healthy' }},\n",
                "      {{ status: 200 }}\n",
                "    );\n",
                "  }} catch (err: any) {{\n",
                "    return NextResponse.json(\n",
                "      {{ ok: false, db: 'error', message: String(err?.message || err).slice(0, 200) }},\n",
                "      {{ status: 503 }}\n",
                "    );\n",
                "  }}\n",
                "}}\n"
            ),
            prisma_init = prisma_init
        )
    } else {
        concat!(
            "export const dynamic = 'force-dynamic';\n",
            "import { NextResponse } from 'next/server';\n\n",
            "export async function GET() {\n",
            "  return NextResponse.json(\n",
            "    { ok: true, db: 'not_applicable', message: 'App is healthy' },\n",
            "    { status: 200 }\n",
            "  );\n",
            "}\n",
        )
        .to_string()
    };

    fs::write(health_dir.join("route.ts"), content)
        .map_err(|e| format!("Failed writing src/app/api/health/route.ts: {}", e))?;
    Ok(true)
}

/// Probes `{base_url}/api/health` after deployment completes across Vercel, VPS, Coolify, and Fly.io.
pub async fn run_post_deploy_health_check_at(
    client: &reqwest::Client,
    base_url: &str,
    has_prisma: bool,
    max_attempts: usize,
) -> HealthCheckResult {
    let url = format!("{}/api/health", base_url.trim_end_matches('/'));
    let attempts = max_attempts.max(1);
    let mut last_status: Option<u16> = None;
    let mut last_err = String::new();

    for attempt in 0..attempts {
        match client.get(&url).timeout(Duration::from_secs(10)).send().await {
            Ok(resp) => {
                let status = resp.status();
                last_status = Some(status.as_u16());
                let body = resp.text().await.unwrap_or_default();

                if let Ok(json_body) = serde_json::from_str::<Value>(&body) {
                    let ok = json_body
                        .get("ok")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(status.is_success());
                    let db_status = json_body
                        .get("db")
                        .and_then(|v| v.as_str())
                        .unwrap_or(if has_prisma { "unknown" } else { "not_applicable" })
                        .to_string();
                    let message = json_body
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or(if ok { "Healthy" } else { "Health check failed" })
                        .to_string();
                    if status.is_server_error() && attempt + 1 < attempts {
                        last_err = message;
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }
                    return HealthCheckResult {
                        checked: true,
                        ok,
                        http_status: Some(status.as_u16()),
                        db_status,
                        message,
                    };
                }

                if status.is_success() {
                    return HealthCheckResult {
                        checked: true,
                        ok: true,
                        http_status: Some(status.as_u16()),
                        db_status: if has_prisma {
                            "unknown".to_string()
                        } else {
                            "not_applicable".to_string()
                        },
                        message: "Health endpoint responded HTTP 200".to_string(),
                    };
                }

                last_err = format!("HTTP {}", status);
                if status.is_server_error() && attempt + 1 < attempts {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
                return HealthCheckResult {
                    checked: true,
                    ok: false,
                    http_status: Some(status.as_u16()),
                    db_status: "unreachable".to_string(),
                    message: format!("Health check returned HTTP {}", status),
                };
            }
            Err(e) => {
                last_err = e.to_string();
                if attempt + 1 < attempts {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }

    HealthCheckResult {
        checked: true,
        ok: false,
        http_status: last_status,
        db_status: "unreachable".to_string(),
        message: format!("Health check could not reach {}: {}", url, last_err),
    }
}

/// Ensures the generated project is safe and ready to push to GitHub and build on Vercel:
/// 1. Writes/augments `.gitignore` so `node_modules`, `.next`, `.env*`, and `.axon` are never pushed.
/// 2. Ensures `package.json` runs `prisma generate` on `postinstall` and before `next build` when Prisma exists,
///    and strips broken LLM `peerDependencies`.
/// 3. Ensures `.npmrc` configures `legacy-peer-deps=true` when `package.json` exists so Vercel's `npm install`
///    matches local/Docker `--legacy-peer-deps` resolution (e.g. packages with Next.js 15/16 peer ranges).
/// 4. Ensures App Router `src/app/api/**/route.ts` files declare `export const dynamic = 'force-dynamic';`
///    so Next.js 14 does not statically prerender DB API routes during Vercel build.
pub fn prepare_project_for_vercel_publish(proj_dir: &Path) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let has_prisma = proj_dir.join("prisma").join("schema.prisma").is_file();

    // 1. Ensure .gitignore protects secrets and heavy build folders
    let gitignore_path = proj_dir.join(".gitignore");
    let required_ignores = [
        "node_modules/",
        ".next/",
        "out/",
        "dist/",
        ".vercel/",
        ".axon/",
        "pnpm-lock.yaml",
        ".pnpm-store/",
        ".env",
        ".env.local",
        ".env.*.local",
        "*.tsbuildinfo",
        ".expo/",
        ".expo-verify/",
    ];
    let existing_gi = fs::read_to_string(&gitignore_path).unwrap_or_default();
    let existing_lines: Vec<&str> = existing_gi.lines().map(|l| l.trim()).collect();
    let mut missing_gi = Vec::new();
    for entry in required_ignores {
        let alt = entry.trim_end_matches('/');
        if !existing_lines.iter().any(|l| *l == entry || *l == alt) {
            missing_gi.push(entry);
        }
    }
    if !missing_gi.is_empty() {
        let mut updated = existing_gi;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        if updated.is_empty() {
            updated.push_str("# Axon Forge Publish Safety .gitignore\n");
        }
        for entry in &missing_gi {
            updated.push_str(entry);
            updated.push('\n');
        }
        fs::write(&gitignore_path, updated).map_err(|e| format!("Failed writing .gitignore: {}", e))?;
        notes.push(format!("Updated .gitignore (+{} protected entries)", missing_gi.len()));
    }

    // 2. Ensure package.json has Vercel-safe Prisma scripts
    let pkg_path = proj_dir.join("package.json");
    if pkg_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(mut pkg) = serde_json::from_str::<Value>(&raw) {
                let mut pkg_changed = false;
                if pkg.get("peerDependencies").is_some() {
                    if let Some(obj) = pkg.as_object_mut() {
                        obj.remove("peerDependencies");
                        pkg_changed = true;
                    }
                }
                if pkg_changed {
                    if let Ok(pretty) = serde_json::to_string_pretty(&pkg) {
                        let _ = fs::write(&pkg_path, pretty);
                        notes.push("Removed broken peerDependencies from package.json".to_string());
                    }
                }
            }
        }

        if has_prisma && ensure_prisma_build_script(proj_dir)? {
            notes.push("Configured scripts/axon-prisma-build.cjs for safe serverless Prisma sync".to_string());
        }

        // 2b. Ensure .npmrc sets legacy-peer-deps=true so Vercel npm install doesn't fail with ERESOLVE
        if crate::packages::ensure_legacy_peer_deps_npmrc(proj_dir)? {
            notes.push("Configured .npmrc (legacy-peer-deps=true) for Vercel npm install".to_string());
        }
    }

    // 2c. Ensure /api/health route exists for post-deploy verification across all providers
    if ensure_health_route(proj_dir, has_prisma)? {
        notes.push("Added /api/health endpoint for post-deploy verification".to_string());
    }

    // 3. Ensure Next.js App Router API routes declare `export const dynamic = 'force-dynamic';`
    let api_dir = proj_dir.join("src").join("app").join("api");
    if api_dir.is_dir() {
        let mut updated_routes = 0usize;
        fn walk_api(dir: &Path, updated_routes: &mut usize) {
            let Ok(entries) = fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk_api(&p, updated_routes);
                } else if p.is_file() {
                    let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if fname == "route.ts" || fname == "route.js" {
                        if let Ok(c) = fs::read_to_string(&p) {
                            if !c.contains("export const dynamic") {
                                let next = format!("export const dynamic = 'force-dynamic';\n{}", c);
                                if fs::write(&p, next).is_ok() {
                                    *updated_routes += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        walk_api(&api_dir, &mut updated_routes);
        if updated_routes > 0 {
            notes.push(format!(
                "Added force-dynamic to {} API route(s) for Vercel serverless build",
                updated_routes
            ));
        }
    }

    Ok(notes)
}

pub fn build_dns_instructions(domain: &str, vercel_domain_resp: &Value) -> Vec<DnsRecordInstruction> {
    let clean = domain.trim().trim_end_matches('.').to_lowercase();
    let labels: Vec<&str> = clean.split('.').filter(|s| !s.is_empty()).collect();
    let mut records = Vec::new();

    if labels.len() <= 2 {
        // Apex domain (e.g., example.com)
        records.push(DnsRecordInstruction {
            record_type: "A".to_string(),
            name: "@".to_string(),
            value: "76.76.21.21".to_string(),
            purpose: "Point apex domain to Vercel Edge Network".to_string(),
        });
    } else {
        // Subdomain (e.g., app.example.com -> host "app")
        let sub = labels[..labels.len() - 2].join(".");
        records.push(DnsRecordInstruction {
            record_type: "CNAME".to_string(),
            name: sub,
            value: "cname.vercel-dns.com".to_string(),
            purpose: "Point subdomain to Vercel Edge Network".to_string(),
        });
    }

    if let Some(verifs) = vercel_domain_resp.get("verification").and_then(|v| v.as_array()) {
        for v in verifs {
            let rtype = v.get("type").and_then(|x| x.as_str()).unwrap_or("TXT");
            let rname = v.get("domain").and_then(|x| x.as_str()).unwrap_or("_vercel");
            let rval = v.get("value").and_then(|x| x.as_str()).unwrap_or("");
            if !rval.is_empty() {
                records.push(DnsRecordInstruction {
                    record_type: rtype.to_string(),
                    name: rname.to_string(),
                    value: rval.to_string(),
                    purpose: "Vercel domain ownership verification".to_string(),
                });
            }
        }
    }

    records
}

fn generate_nextauth_secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

// ==================== EXTERNAL REST CLIENTS (TESTABLE WITH BASE URLS) ====================

async fn run_git_cmd(proj_dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(args).current_dir(proj_dir);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed executing git {:?}: {}", args, e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

/// Resolves a GitHub-recognized commit author `(name, email)` that Vercel accepts.
/// Never falls back to invalid `@localhost` addresses.
fn resolve_github_commit_identity(gh_user: &Value, gh_username: &str) -> (String, String) {
    let name = gh_user
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(gh_username)
        .to_string();
    let email = gh_user
        .get("email")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.to_lowercase().ends_with("@localhost"))
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            if let Some(id) = gh_user.get("id").and_then(|v| v.as_u64()) {
                format!("{}+{}@users.noreply.github.com", id, gh_username)
            } else {
                format!("{}@users.noreply.github.com", gh_username)
            }
        });
    (name, email)
}

async fn configure_git_identity_for_github(
    proj_dir: &Path,
    gh_user: &Value,
    gh_username: &str,
) {
    let global_email = run_git_cmd(proj_dir, &["config", "--global", "user.email"])
        .await
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let has_valid_global_email =
        !global_email.is_empty() && !global_email.to_lowercase().ends_with("@localhost");
    if has_valid_global_email {
        let _ = run_git_cmd(proj_dir, &["config", "--local", "--unset-all", "user.email"]).await;
        let _ = run_git_cmd(proj_dir, &["config", "--local", "--unset-all", "user.name"]).await;
    } else {
        let (name, email) = resolve_github_commit_identity(gh_user, gh_username);
        let _ = run_git_cmd(proj_dir, &["config", "user.email", &email]).await;
        let _ = run_git_cmd(proj_dir, &["config", "user.name", &name]).await;
    }
}

pub async fn neon_provision_database_at(
    client: &reqwest::Client,
    neon_base: &str,
    neon_token: &str,
    project_name: &str,
    region_id: &str,
    existing_neon_project_id: Option<&str>,
) -> Result<(String, String, String), String> {
    // Returns (neon_project_id, pooled_database_url, direct_database_url)
    let base = neon_base.trim_end_matches('/');

    let (neon_project_id, mut pooled_opt, mut direct_opt) = if let Some(existing_id) = existing_neon_project_id {
        (existing_id.to_string(), None, None)
    } else {
        let create_url = format!("{}/projects", base);
        let resp = client
            .post(&create_url)
            .bearer_auth(neon_token)
            .json(&json!({
                "project": {
                    "name": project_name,
                    "region_id": region_id,
                    "pg_version": 16
                }
            }))
            .send()
            .await
            .map_err(|e| format!("Neon API request failed: {}", e))?;

        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Neon API JSON ({}): {}", status, e))?;
        if !status.is_success() {
            let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Failed to create Neon PostgreSQL project");
            return Err(format!("Neon API {}: {}", status, msg));
        }

        let pid = body
            .get("project")
            .and_then(|p| p.get("id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Neon API response missing project.id".to_string())?
            .to_string();

        // Neon create response often already includes connection_uris
        let mut initial_direct = None;
        if let Some(uris) = body.get("connection_uris").and_then(|u| u.as_array()) {
            if let Some(uri) = uris.first().and_then(|u| u.get("connection_uri")).and_then(|s| s.as_str()) {
                initial_direct = Some(uri.to_string());
            }
        }
        (pid, None, initial_direct)
    };

    // Fetch pooled URI (ideal for Vercel serverless runtime)
    let pooled_url = format!("{}/projects/{}/connection_uri?pooled=true", base, neon_project_id);
    if let Ok(r) = client.get(&pooled_url).bearer_auth(neon_token).send().await {
        if r.status().is_success() {
            if let Ok(j) = r.json::<Value>().await {
                if let Some(u) = j.get("uri").and_then(|v| v.as_str()) {
                    pooled_opt = Some(u.to_string());
                }
            }
        }
    }

    // Fetch direct URI (required for prisma db push / migrations)
    if direct_opt.is_none() {
        let direct_url = format!("{}/projects/{}/connection_uri?pooled=false", base, neon_project_id);
        if let Ok(r) = client.get(&direct_url).bearer_auth(neon_token).send().await {
            if r.status().is_success() {
                if let Ok(j) = r.json::<Value>().await {
                    if let Some(u) = j.get("uri").and_then(|v| v.as_str()) {
                        direct_opt = Some(u.to_string());
                    }
                }
            }
        }
    }

    let direct = direct_opt
        .clone()
        .or_else(|| pooled_opt.clone())
        .ok_or_else(|| "Could not retrieve PostgreSQL connection URI from Neon".to_string())?;
    let pooled = pooled_opt.unwrap_or_else(|| direct.clone());

    Ok((neon_project_id, pooled, direct))
}

/// Returns true when `prisma/migrations` contains at least one migration subdirectory.
pub fn has_prisma_migrations(proj_dir: &Path) -> bool {
    let mig_dir = proj_dir.join("prisma").join("migrations");
    let Ok(entries) = fs::read_dir(mig_dir) else {
        return false;
    };
    entries.flatten().any(|e| e.path().is_dir())
}

/// Ensures Vercel/Neon PostgreSQL Prisma readiness (idempotent):
/// 1. Injects `directUrl = env("DIRECT_URL")` into PostgreSQL `datasource` block when missing and `use_direct_url` is true.
/// 2. Ensures `package.json` runs `prisma generate` on `postinstall` and before `next build`.
pub fn ensure_vercel_prisma_readiness(proj_dir: &Path, use_direct_url: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let schema_path = proj_dir.join("prisma").join("schema.prisma");
    if !schema_path.is_file() {
        return notes;
    }

    if use_direct_url {
        if let Ok(schema) = fs::read_to_string(&schema_path) {
            let low = schema.to_lowercase();
            let is_postgres = low.contains("\"postgresql\"") || low.contains("\"postgres\"");
            let has_direct_url = schema.contains("directUrl");
            if is_postgres && !has_direct_url && schema.contains("env(\"DATABASE_URL\")") {
                let mut out_lines = Vec::new();
                let mut injected = false;
                let mut in_datasource = false;

                for line in schema.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("datasource ") && trimmed.contains('{') {
                        in_datasource = true;
                    }
                    if !injected
                        && in_datasource
                        && trimmed.contains("url")
                        && trimmed.contains("env(\"DATABASE_URL\")")
                    {
                        if trimmed.ends_with('}') && trimmed.contains('{') {
                            // Single-line datasource block
                            if let Some(pos) = line.rfind('}') {
                                let (head, tail) = line.split_at(pos);
                                out_lines.push(format!(
                                    "{} directUrl = env(\"DIRECT_URL\") {}",
                                    head.trim_end(),
                                    tail
                                ));
                                injected = true;
                                in_datasource = false;
                                continue;
                            }
                        } else {
                            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                            out_lines.push(line.to_string());
                            out_lines.push(format!("{}directUrl = env(\"DIRECT_URL\")", indent));
                            injected = true;
                            continue;
                        }
                    }
                    if in_datasource && trimmed == "}" {
                        in_datasource = false;
                    }
                    out_lines.push(line.to_string());
                }

                if injected {
                    let mut next = out_lines.join("\n");
                    if schema.ends_with('\n') {
                        next.push('\n');
                    }
                    if fs::write(&schema_path, next).is_ok() {
                        notes.push("Added directUrl = env(\"DIRECT_URL\") to prisma/schema.prisma".to_string());
                    }
                }
            }
        }
    }

    if let Ok(true) = ensure_prisma_build_script(proj_dir) {
        notes.push("Ensured prisma generate & safe sync in scripts/axon-prisma-build.cjs".to_string());
    }

    notes
}

/// Resolves the safest Prisma schema sync command args for production deploys:
/// - Uses `prisma migrate deploy` when `prisma/migrations/<dir>` exists.
/// - Otherwise uses `prisma db push --skip-generate`, appending `--accept-data-loss`
///   only for fresh databases or explicit opt-in (`allow_destructive_push`).
pub fn resolve_prisma_sync_args(
    proj_dir: &Path,
    is_fresh_db: bool,
    allow_destructive_push: bool,
) -> Vec<&'static str> {
    if has_prisma_migrations(proj_dir) {
        vec!["--no-install", "prisma", "migrate", "deploy"]
    } else if is_fresh_db || allow_destructive_push {
        vec![
            "--no-install",
            "prisma",
            "db",
            "push",
            "--skip-generate",
            "--accept-data-loss",
        ]
    } else {
        vec!["--no-install", "prisma", "db", "push", "--skip-generate"]
    }
}

async fn run_prisma_schema_sync(
    proj_dir: &Path,
    direct_db_url: &str,
    is_fresh_db: bool,
    allow_destructive_push: bool,
) -> Result<(String, String), String> {
    let npx_args = resolve_prisma_sync_args(proj_dir, is_fresh_db, allow_destructive_push);
    let label = npx_args[1..].join(" ");

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = tokio::process::Command::new("cmd");
        let mut full_args = vec!["/C", "npx"];
        full_args.extend(npx_args.iter().copied());
        c.args(full_args);
        c.creation_flags(0x08000000);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = tokio::process::Command::new("npx");
        c.args(npx_args.iter().copied());
        c
    };

    cmd.current_dir(proj_dir)
        .env("DATABASE_URL", direct_db_url)
        .env("DIRECT_URL", direct_db_url);

    let out = tokio::time::timeout(Duration::from_secs(90), cmd.output())
        .await
        .map_err(|_| format!("{} timed out after 90s", label))?
        .map_err(|e| format!("Failed spawning {}: {}", label, e))?;

    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok((label, stdout))
    } else {
        Err(format!(
            "{} failed: {}",
            label,
            if !stderr.is_empty() { stderr } else { stdout }
        ))
    }
}

async fn run_production_admin_bootstrap(
    proj_dir: &Path,
    direct_db_url: &str,
    email: &str,
    password: &str,
) -> Result<(), String> {
    let clean_email = email.trim().to_lowercase();
    if clean_email.is_empty() || !clean_email.contains('@') {
        return Err("Bootstrap admin email is invalid.".to_string());
    }
    if password.len() < 8 {
        return Err("Bootstrap admin password must be at least 8 characters.".to_string());
    }

    let script = r#"
const { PrismaClient, Prisma } = require('@prisma/client');
let bcrypt;
try { bcrypt = require('bcryptjs'); } catch { bcrypt = require('bcrypt'); }
(async () => {
  const email = (process.env.AXON_BOOTSTRAP_EMAIL || '').trim().toLowerCase();
  const password = process.env.AXON_BOOTSTRAP_PASSWORD || '';
  if (!email || password.length < 8) {
    throw new Error('Invalid bootstrap credentials');
  }
  const models = (Prisma && Prisma.dmmf && Prisma.dmmf.datamodel && Prisma.dmmf.datamodel.models) || [];
  const userModel = models.find((m) => m.name === 'User');
  if (!userModel) {
    throw new Error('Prisma schema has no User model');
  }
  const fieldNames = new Set(userModel.fields.map((f) => f.name));
  const hash = await bcrypt.hash(password, 12);
  const updateData = {};
  const createData = { email };
  if (fieldNames.has('role')) {
    updateData.role = 'SUPER_ADMIN';
    createData.role = 'SUPER_ADMIN';
  }
  if (fieldNames.has('passwordHash')) {
    updateData.passwordHash = hash;
    createData.passwordHash = hash;
  } else if (fieldNames.has('password')) {
    updateData.password = hash;
    createData.password = hash;
  } else {
    throw new Error('User model has neither passwordHash nor password field');
  }
  if (fieldNames.has('name')) {
    createData.name = 'Super Admin';
  }
  if (fieldNames.has('emailVerified')) {
    const f = userModel.fields.find((x) => x.name === 'emailVerified');
    if (f && f.type === 'Boolean') {
      updateData.emailVerified = true;
      createData.emailVerified = true;
    } else if (f && f.type === 'DateTime') {
      updateData.emailVerified = new Date();
      createData.emailVerified = new Date();
    }
  }
  const prisma = new PrismaClient();
  try {
    await prisma.user.upsert({
      where: { email },
      update: updateData,
      create: createData,
    });
  } finally {
    await prisma.$disconnect();
  }
})().catch((err) => {
  console.error(err && err.message ? err.message : String(err));
  process.exit(1);
});
"#;

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = tokio::process::Command::new("node");
        c.args(["-e", script]);
        c.creation_flags(0x08000000);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = tokio::process::Command::new("node");
        c.args(["-e", script]);
        c
    };

    cmd.current_dir(proj_dir)
        .env("DATABASE_URL", direct_db_url)
        .env("DIRECT_URL", direct_db_url)
        .env("AXON_BOOTSTRAP_EMAIL", &clean_email)
        .env("AXON_BOOTSTRAP_PASSWORD", password);

    let out = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| "Production admin bootstrap timed out after 45s".to_string())?
        .map_err(|e| format!("Failed spawning node for admin bootstrap: {}", e))?;

    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(format!(
            "Admin bootstrap failed: {}",
            if !stderr.is_empty() { stderr } else { stdout }
        ))
    }
}

pub fn build_vercel_deployment_payload(
    vp_name: &str,
    vp_id: &str,
    github_repo_full: &str,
    github_repo_id: Option<u64>,
) -> Value {
    if let Some(repo_id) = github_repo_id {
        json!({
            "name": vp_name,
            "project": vp_id,
            "target": "production",
            "gitSource": {
                "type": "github",
                "repoId": repo_id,
                "ref": "main"
            }
        })
    } else {
        let mut parts = github_repo_full.splitn(2, '/');
        let org = parts.next().unwrap_or("");
        let repo = parts.next().unwrap_or(github_repo_full);
        json!({
            "name": vp_name,
            "project": vp_id,
            "target": "production",
            "gitSource": {
                "type": "github",
                "org": org,
                "repo": repo,
                "ref": "main"
            }
        })
    }
}

pub async fn vercel_upsert_project_and_envs_at(
    client: &reqwest::Client,
    vercel_base: &str,
    vercel_token: &str,
    project_name: &str,
    github_repo: &str,
    team_id: Option<&str>,
    env_vars: &HashMap<String, String>,
) -> Result<(String, String), String> {
    // Returns (vercel_project_id, vercel_project_name)
    let base = vercel_base.trim_end_matches('/');
    let team_qs = team_id
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("?teamId={}", t.trim()))
        .unwrap_or_default();

    let create_url = format!("{}/v9/projects{}", base, team_qs);
    let create_resp = client
        .post(&create_url)
        .bearer_auth(vercel_token)
        .json(&json!({
            "name": project_name,
            "framework": "nextjs",
            "gitRepository": {
                "type": "github",
                "repo": github_repo
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Vercel project create request failed: {}", e))?;

    let create_status = create_resp.status();
    let create_body: Value = create_resp.json().await.unwrap_or_else(|_| json!({}));

    let (vp_id, vp_name) = if create_status.is_success() {
        let id = create_body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(project_name)
            .to_string();
        let name = create_body
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(project_name)
            .to_string();
        (id, name)
    } else if create_status.as_u16() == 409 {
        let get_url = format!("{}/v9/projects/{}{}", base, project_name, team_qs);
        let get_resp = client
            .get(&get_url)
            .bearer_auth(vercel_token)
            .send()
            .await
            .map_err(|e| format!("Vercel get existing project failed: {}", e))?;
        let get_body: Value = get_resp.json().await.unwrap_or_else(|_| json!({}));
        let id = get_body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(project_name)
            .to_string();
        let name = get_body
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(project_name)
            .to_string();
        (id, name)
    } else {
        let msg = create_body
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Failed to create Vercel project");
        if create_status.as_u16() == 403 {
            return Err(format!(
                "Vercel cannot access GitHub repo '{}'. Ensure 'Vercel for GitHub' integration has access (https://vercel.com/dashboard/integrations/github). Detail: {}",
                github_repo, msg
            ));
        }
        return Err(format!("Vercel API {}: {}", create_status, msg));
    };

    // Upsert all environment variables
    let env_url = if team_qs.is_empty() {
        format!("{}/v10/projects/{}/env?upsert=true", base, vp_id)
    } else {
        format!("{}/v10/projects/{}/env{}&upsert=true", base, vp_id, team_qs)
    };

    for (key, value) in env_vars {
        let env_resp = client
            .post(&env_url)
            .bearer_auth(vercel_token)
            .json(&json!({
                "key": key,
                "value": value,
                "type": "encrypted",
                "target": ["production", "preview", "development"]
            }))
            .send()
            .await
            .map_err(|e| format!("Vercel env upsert failed for {}: {}", key, e))?;
        if !env_resp.status().is_success() {
            let st = env_resp.status();
            let err_body = env_resp.text().await.unwrap_or_default();
            return Err(format!(
                "Vercel env '{}' upsert failed (HTTP {}): {}",
                key,
                st,
                err_body.chars().take(240).collect::<String>()
            ));
        }
    }

    Ok((vp_id, vp_name))
}

pub async fn vercel_attach_domain_at(
    client: &reqwest::Client,
    vercel_base: &str,
    vercel_token: &str,
    vercel_project_id: &str,
    domain: &str,
    team_id: Option<&str>,
) -> Result<(bool, Vec<DnsRecordInstruction>), String> {
    let base = vercel_base.trim_end_matches('/');
    let team_qs = team_id
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("?teamId={}", t.trim()))
        .unwrap_or_default();

    let url = format!("{}/v10/projects/{}/domains{}", base, vercel_project_id, team_qs);
    let resp = client
        .post(&url)
        .bearer_auth(vercel_token)
        .json(&json!({ "name": domain }))
        .send()
        .await
        .map_err(|e| format!("Vercel attach domain failed: {}", e))?;

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() && status.as_u16() != 409 {
        let msg = body
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Failed attaching custom domain");
        return Err(format!("Vercel domain API {}: {}", status, msg));
    }

    let verified = body
        .get("verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let instructions = build_dns_instructions(domain, &body);
    Ok((verified, instructions))
}

pub(crate) async fn cloudflare_configure_dns_at(
    client: &reqwest::Client,
    cf_base: &str,
    cf_token: &str,
    domain: &str,
    records: &[DnsRecordInstruction],
) -> Result<(), String> {
    let clean = domain.trim().trim_end_matches('.').to_lowercase();
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() < 2 {
        return Err(format!("Invalid domain for Cloudflare DNS: {}", domain));
    }
    let root_zone = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
    let base = cf_base.trim_end_matches('/');

    let z_resp = client
        .get(format!("{}/zones?name={}", base, root_zone))
        .bearer_auth(cf_token)
        .send()
        .await
        .map_err(|e| format!("Cloudflare zones lookup failed: {}", e))?;
    let z_body: Value = z_resp
        .json()
        .await
        .map_err(|e| format!("Invalid Cloudflare zones JSON: {}", e))?;
    let zone_id = z_body
        .get("result")
        .and_then(|r| r.as_array())
        .and_then(|arr| arr.first())
        .and_then(|z| z.get("id"))
        .and_then(|id| id.as_str())
        .ok_or_else(|| format!("Cloudflare zone '{}' not found for this token", root_zone))?
        .to_string();

    for rec in records {
        let cf_name = if rec.name == "@" {
            root_zone.clone()
        } else if rec.name.ends_with(&root_zone) {
            rec.name.clone()
        } else {
            format!("{}.{}", rec.name, root_zone)
        };

        let _ = client
            .post(format!("{}/zones/{}/dns_records", base, zone_id))
            .bearer_auth(cf_token)
            .json(&json!({
                "type": rec.record_type,
                "name": cf_name,
                "content": rec.value,
                "ttl": 1,
                "proxied": false
            }))
            .send()
            .await
            .map_err(|e| format!("Cloudflare DNS write failed for {}: {}", cf_name, e))?;
    }
    Ok(())
}

// ==================== TAURI COMMANDS ====================

#[tauri::command]
pub fn publish_get_preflight(project_id: String) -> Result<PublishPreflight, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project folder not found for '{}'", project_id));
    }

    let has_github_token = get_token("github-token".to_string()).success;
    let has_vercel_token = get_token("vercel-token".to_string()).success;
    let has_neon_token = get_token("neon-token".to_string()).success;
    let has_cloudflare_token = get_token("cloudflare-token".to_string()).success;
    let has_hetzner_token = get_token("hetzner-token".to_string()).success;
    let has_digitalocean_token = get_token("digitalocean-token".to_string()).success;
    let has_coolify_token = get_token("coolify-token".to_string()).success;
    let has_expo_token = get_token("expo-token".to_string()).success;
    let has_aws_credentials = get_token("aws-access-key-id".to_string()).success
        && get_token("aws-secret-access-key".to_string()).success;
    let has_vultr_token = get_token("vultr-token".to_string()).success;
    let has_fly_token = get_token("fly-token".to_string()).success;
    let coolify_url_saved = get_token("coolify-url".to_string())
        .value
        .filter(|s| !s.trim().is_empty());
    let has_prisma = proj_dir.join("prisma").join("schema.prisma").is_file();
    let has_prisma_migrations = has_prisma && has_prisma_migrations(&proj_dir);
    let desktop_kind = crate::publish_desktop::detect_desktop_kind(&proj_dir);
    let is_expo = desktop_kind.is_none() && crate::templates_expo::is_expo_project_dir(&proj_dir);
    let project_kind = if let Some(k) = desktop_kind {
        k.to_string()
    } else if is_expo {
        "expo".to_string()
    } else {
        "web".to_string()
    };
    let desktop_version = desktop_kind
        .map(|k| crate::publish_desktop::read_desktop_app_version(&proj_dir, k));
    let (mobile_version, mobile_bundle_id) = if is_expo {
        let (mv, mb, _) = crate::publish_mobile::read_expo_app_meta(&proj_dir);
        (Some(mv), Some(mb))
    } else {
        (None, None)
    };
    let existing_state = load_publish_state(&proj_dir);

    let mut detected_env_keys: Vec<String> = extract_safe_local_env_vars(&proj_dir)
        .keys()
        .cloned()
        .collect();
    detected_env_keys.sort();

    let pkg_name = fs::read_to_string(proj_dir.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()));

    let suggested_repo_name = existing_state
        .as_ref()
        .and_then(|s| s.github_repo_name.clone())
        .unwrap_or_else(|| {
            let base = pkg_name.unwrap_or_else(|| project_id.clone());
            sanitize_repo_slug(&base)
        });

    let compliance_summary = crate::compliance::build_compliance_preflight_summary(&proj_dir);
    let cache_summary = if is_expo || desktop_kind.is_some() {
        None
    } else {
        Some(crate::cache_template::build_cache_preflight_summary(&proj_dir))
    };

    Ok(PublishPreflight {
        project_id,
        suggested_repo_name,
        has_github_token,
        has_vercel_token,
        has_neon_token,
        has_cloudflare_token,
        has_hetzner_token,
        has_digitalocean_token,
        has_coolify_token,
        coolify_url_saved,
        has_expo_token,
        has_aws_credentials,
        has_vultr_token,
        has_fly_token,
        has_prisma,
        has_prisma_migrations,
        is_expo,
        project_kind,
        desktop_version,
        mobile_version,
        mobile_bundle_id,
        detected_env_keys,
        existing_state,
        compliance_summary,
        cache_summary,
    })
}

#[tauri::command]
pub async fn publish_project_fullstack(
    window: tauri::Window,
    req: PublishRequest,
) -> Result<PublishResult, String> {
    let emit_progress = |step: &str, percent: u8, message: &str| {
        let _ = window.emit(
            "publish:progress",
            json!({
                "projectId": req.project_id,
                "step": step,
                "percent": percent,
                "message": message
            }),
        );
    };

    let proj_dir = get_project_path(&req.project_id);
    if !proj_dir.exists() {
        return Err(format!("Project folder not found for '{}'", req.project_id));
    }

    let raw_provider = req.deploy_provider.trim().to_lowercase();
    let desktop_kind = crate::publish_desktop::detect_desktop_kind(&proj_dir);
    let is_desktop_publish = desktop_kind.is_some()
        && (matches!(raw_provider.as_str(), "desktop_github" | "desktop_local")
            || req.desktop_mode.is_some());

    if is_desktop_publish {
        let kind = desktop_kind.expect("checked above");
        let is_local_mode = raw_provider == "desktop_local"
            || req.desktop_mode.as_deref() == Some("local_build");
        let mut state = load_publish_state(&proj_dir).unwrap_or_default();
        let mut warnings: Vec<String> = Vec::new();

        // Version normalization & optional bump
        let version_str = match req
            .release_version
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(v) => {
                let norm = crate::publish_desktop::normalize_semver(v)?;
                emit_progress("prepare", 10, &format!("Updating version files to v{}...", norm));
                let updated = crate::publish_desktop::bump_desktop_version_files(&proj_dir, kind, &norm)?;
                if !updated.is_empty() {
                    warnings.push(format!("Updated version to {} in: {}", norm, updated.join(", ")));
                }
                norm
            }
            None => crate::publish_desktop::read_desktop_app_version(&proj_dir, kind),
        };
        let tag_name = format!("v{}", version_str);

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .user_agent("Axon-Forge-Desktop/1.0")
            .build()
            .map_err(|e| e.to_string())?;

        if is_local_mode {
            emit_progress("deploy", 35, &format!("Building local {} installer (this may take a few minutes)...", kind));
            let artifact_paths = crate::publish_desktop::run_local_desktop_build(&proj_dir, kind).await?;
            let local_artifacts: Vec<String> = artifact_paths
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            if local_artifacts.is_empty() {
                warnings.push("Local build completed, but no installer files (.msi/.exe/.dmg/.AppImage/.deb) were found in standard output folders.".to_string());
            } else {
                warnings.push(format!("Built {} installer artifact(s) locally.", local_artifacts.len()));
            }

            let mut github_url: Option<String> = state.github_repo_url.clone();
            let mut release_url: Option<String> = None;
            if req.upload_local_to_github_release && !artifact_paths.is_empty() {
                let gh_token = get_token("github-token".to_string())
                    .value
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| "GitHub token is missing. Add it in Settings or disable GitHub Release upload.".to_string())?;
                emit_progress("github", 72, "Authenticating with GitHub...");
                let gh_user_resp = client
                    .get(format!("{}/user", GITHUB_API_BASE))
                    .bearer_auth(&gh_token)
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await
                    .map_err(|e| format!("GitHub auth request failed: {}", e))?;
                if !gh_user_resp.status().is_success() {
                    return Err(format!("GitHub authentication failed (HTTP {}).", gh_user_resp.status()));
                }
                let gh_user: Value = gh_user_resp.json().await.map_err(|e| e.to_string())?;
                let gh_username = gh_user
                    .get("login")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "Could not read GitHub username".to_string())?
                    .to_string();
                let repo_name = req
                    .repo_name
                    .as_deref()
                    .map(sanitize_repo_slug)
                    .filter(|s| !s.is_empty())
                    .or_else(|| state.github_repo_name.clone())
                    .unwrap_or_else(|| sanitize_repo_slug(&req.project_id));
                let _ = client
                    .post(format!("{}/user/repos", GITHUB_API_BASE))
                    .bearer_auth(&gh_token)
                    .header("Accept", "application/vnd.github+json")
                    .json(&json!({
                        "name": repo_name,
                        "description": format!("Desktop release via Axon Forge ({})", req.project_id),
                        "private": req.is_private_repo,
                        "auto_init": false
                    }))
                    .send()
                    .await;
                let repo_full = format!("{}/{}", gh_username, repo_name);
                emit_progress("domain", 85, &format!("Uploading {} installer(s) to GitHub Release {}...", artifact_paths.len(), tag_name));
                let (rel_url, uploaded) = crate::publish_desktop::github_create_release_and_upload_assets_at(
                    &client,
                    crate::publish_desktop::GITHUB_API_BASE,
                    crate::publish_desktop::GITHUB_UPLOADS_BASE,
                    &gh_token,
                    &repo_full,
                    &tag_name,
                    &format!("{} {}", repo_name, tag_name),
                    "Automated local desktop release built with Axon Forge.",
                    &artifact_paths,
                )
                .await?;
                warnings.push(format!("Uploaded to GitHub Release {}: {}", tag_name, uploaded.join(", ")));
                github_url = Some(format!("https://github.com/{}", repo_full));
                release_url = Some(rel_url.clone());
                state.github_repo_name = Some(repo_name);
                state.github_repo_url = github_url.clone();
                state.github_username = Some(gh_username);
            }

            state.deploy_provider = Some("desktop_local".to_string());
            state.last_release_tag = Some(tag_name);
            state.last_release_url = release_url.clone();
            state.deploy_url = release_url.clone().or_else(|| state.deploy_url.clone());
            state.updated_at = Some(chrono::Utc::now().to_rfc3339());
            save_publish_state(&proj_dir, &state);
            update_projects_json_metadata(&req.project_id, &state, true);
            emit_progress("complete", 100, "Local desktop build complete!");

            return Ok(PublishResult {
                success: true,
                github_url,
                deploy_url: release_url.clone(),
                custom_domain_url: None,
                neon_project_id: None,
                vercel_project_name: None,
                prisma_pushed: false,
                domain_verified: false,
                cloudflare_dns_configured: false,
                dns_records: Vec::new(),
                env_keys_synced: Vec::new(),
                warnings,
                error: None,
                deploy_provider: Some("desktop_local".to_string()),
                server_ip: None,
                server_id: None,
                release_url,
                actions_url: None,
                local_artifacts,
                eas_build_url: None,
                eas_qr_url: None,
                eas_update_url: None,
                health_check: None,
            });
        }

        // Mode A: Cross-Platform Cloud Release (GitHub Actions)
        let gh_token = get_token("github-token".to_string())
            .value
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "GitHub token is missing. Add it in Settings first.".to_string())?;
        emit_progress("github", 20, "Authenticating with GitHub...");
        let gh_user_resp = client
            .get(format!("{}/user", GITHUB_API_BASE))
            .bearer_auth(&gh_token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("GitHub auth request failed: {}", e))?;
        if !gh_user_resp.status().is_success() {
            return Err(format!(
                "GitHub authentication failed (HTTP {}). Check your GitHub token in Settings.",
                gh_user_resp.status()
            ));
        }
        let gh_user: Value = gh_user_resp.json().await.map_err(|e| e.to_string())?;
        let gh_username = gh_user
            .get("login")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Could not read GitHub username".to_string())?
            .to_string();
        let repo_name = req
            .repo_name
            .as_deref()
            .map(sanitize_repo_slug)
            .filter(|s| !s.is_empty())
            .or_else(|| state.github_repo_name.clone())
            .unwrap_or_else(|| sanitize_repo_slug(&req.project_id));
        let repo_full = format!("{}/{}", gh_username, repo_name);

        emit_progress("github", 32, &format!("Ensuring GitHub repository {}...", repo_full));
        let _ = client
            .post(format!("{}/user/repos", GITHUB_API_BASE))
            .bearer_auth(&gh_token)
            .header("Accept", "application/vnd.github+json")
            .json(&json!({
                "name": repo_name,
                "description": format!("Desktop app released via Axon Forge ({})", req.project_id),
                "private": req.is_private_repo,
                "auto_init": false
            }))
            .send()
            .await;

        emit_progress("prepare", 45, &format!("Generating GitHub Actions release workflow for {}...", kind));
        let wf_notes = crate::publish_desktop::prepare_desktop_release_workflow(
            &proj_dir,
            kind,
            &repo_name,
            &req.desktop_platforms,
            req.enable_auto_updater,
            Some(&repo_full),
        )?;
        warnings.extend(wf_notes);

        emit_progress("github", 62, &format!("Pushing code and tag {} to GitHub...", tag_name));
        if !proj_dir.join(".git").exists() {
            run_git_cmd(&proj_dir, &["init"]).await?;
            let _ = run_git_cmd(&proj_dir, &["branch", "-M", "main"]).await;
        }
        configure_git_identity_for_github(&proj_dir, &gh_user, &gh_username).await;
        let _ = run_git_cmd(&proj_dir, &["rm", "--cached", "--ignore-unmatch", ".env", ".env.local"]).await;
        run_git_cmd(&proj_dir, &["add", "-A"]).await?;
        let commit_msg = format!("Axon Forge — Desktop Release {}", tag_name);
        let _ = run_git_cmd(&proj_dir, &["commit", "-m", &commit_msg]).await;

        let clean_remote = format!("https://github.com/{}/{}.git", gh_username, repo_name);
        let auth_remote = format!("https://{}:{}@github.com/{}/{}.git", gh_username, gh_token, gh_username, repo_name);
        if run_git_cmd(&proj_dir, &["remote", "get-url", "origin"]).await.is_ok() {
            let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &auth_remote]).await;
        } else {
            let _ = run_git_cmd(&proj_dir, &["remote", "add", "origin", &auth_remote]).await;
        }
        let push_main = run_git_cmd(&proj_dir, &["push", "-u", "origin", "main", "--force"]).await;
        let _ = run_git_cmd(&proj_dir, &["tag", "-fa", &tag_name, "-m", &format!("Release {}", tag_name)]).await;
        let push_tag = run_git_cmd(&proj_dir, &["push", "origin", &tag_name, "--force"]).await;
        let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &clean_remote]).await;
        push_main.map_err(|e| format!("GitHub main push failed: {}", e))?;
        push_tag.map_err(|e| format!("GitHub tag push failed: {}", e))?;

        emit_progress("deploy", 85, "Checking GitHub Actions workflow run...");
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (run_status, polled_url) = crate::publish_desktop::github_poll_latest_workflow_run_at(
            &client,
            crate::publish_desktop::GITHUB_API_BASE,
            &gh_token,
            &repo_full,
            crate::publish_desktop::DESKTOP_WORKFLOW_FILENAME,
        )
        .await
        .unwrap_or_else(|_| ("queued".to_string(), None));

        let github_url = format!("https://github.com/{}", repo_full);
        let actions_url = polled_url.unwrap_or_else(|| format!("{}/actions", github_url));
        let release_url = format!("{}/releases/tag/{}", github_url, tag_name);
        warnings.push(format!("GitHub Actions build triggered (status: {}). Installers will appear on the Releases page once runners finish.", run_status));

        state.github_repo_name = Some(repo_name);
        state.github_repo_url = Some(github_url.clone());
        state.github_username = Some(gh_username);
        state.deploy_provider = Some("desktop_github".to_string());
        state.last_release_tag = Some(tag_name);
        state.last_release_url = Some(release_url.clone());
        state.last_actions_url = Some(actions_url.clone());
        state.deploy_url = Some(release_url.clone());
        state.updated_at = Some(chrono::Utc::now().to_rfc3339());
        save_publish_state(&proj_dir, &state);
        update_projects_json_metadata(&req.project_id, &state, true);
        emit_progress("complete", 100, "Desktop Cloud Release triggered on GitHub Actions!");

        return Ok(PublishResult {
            success: true,
            github_url: Some(github_url),
            deploy_url: Some(release_url.clone()),
            custom_domain_url: None,
            neon_project_id: None,
            vercel_project_name: None,
            prisma_pushed: false,
            domain_verified: false,
            cloudflare_dns_configured: false,
            dns_records: Vec::new(),
            env_keys_synced: Vec::new(),
            warnings,
            error: None,
            deploy_provider: Some("desktop_github".to_string()),
            server_ip: None,
            server_id: None,
            release_url: Some(release_url),
            actions_url: Some(actions_url),
            local_artifacts: Vec::new(),
            eas_build_url: None,
            eas_qr_url: None,
            eas_update_url: None,
            health_check: None,
        });
    }

    let is_mobile_publish = desktop_kind.is_none()
        && crate::templates_expo::is_expo_project_dir(&proj_dir)
        && (matches!(
            raw_provider.as_str(),
            "expo_eas_preview" | "expo_eas_ota" | "expo_eas_store" | "expo_github_ci"
        ) || req.mobile_mode.is_some());

    if is_mobile_publish {
        let mut state = load_publish_state(&proj_dir).unwrap_or_default();
        let mut warnings: Vec<String> = Vec::new();
        let (meta_ver, meta_bundle, _) = crate::publish_mobile::read_expo_app_meta(&proj_dir);
        let version_str = match req
            .release_version
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(v) => crate::publish_desktop::normalize_semver(v)?,
            None => meta_ver,
        };
        let bundle_id = req
            .mobile_bundle_id
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(crate::publish_mobile::sanitize_bundle_id)
            .or_else(|| state.mobile_bundle_id.clone())
            .unwrap_or(meta_bundle);
        let platform = req
            .mobile_platform
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| matches!(s.as_str(), "android" | "ios" | "all"))
            .unwrap_or_else(|| "android".to_string());
        let repo_slug = req
            .repo_name
            .as_deref()
            .map(sanitize_repo_slug)
            .filter(|s| !s.is_empty())
            .or_else(|| state.github_repo_name.clone())
            .unwrap_or_else(|| sanitize_repo_slug(&req.project_id));

        let mode = match req.mobile_mode.as_deref().unwrap_or(raw_provider.as_str()) {
            "eas_ota" | "expo_eas_ota" => "expo_eas_ota",
            "eas_store" | "expo_eas_store" => "expo_eas_store",
            "eas_github_ci" | "expo_github_ci" => "expo_github_ci",
            _ => "expo_eas_preview",
        };

        emit_progress("prepare", 15, "Preparing eas.json, app.json, and bundle IDs...");
        let prep_notes = crate::publish_mobile::prepare_expo_eas_project(
            &proj_dir,
            &repo_slug,
            &bundle_id,
            &version_str,
            true,
        )?;
        warnings.extend(prep_notes);
        state.mobile_bundle_id = Some(bundle_id.clone());

        if mode == "expo_github_ci" {
            let gh_token = get_token("github-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "GitHub token is missing. Add it in Settings first.".to_string())?;
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .user_agent("Axon-Forge-Desktop/1.0")
                .build()
                .map_err(|e| e.to_string())?;

            emit_progress("github", 28, "Authenticating with GitHub...");
            let gh_user_resp = client
                .get(format!("{}/user", GITHUB_API_BASE))
                .bearer_auth(&gh_token)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|e| format!("GitHub auth request failed: {}", e))?;
            if !gh_user_resp.status().is_success() {
                return Err(format!(
                    "GitHub authentication failed (HTTP {}). Check your GitHub token in Settings.",
                    gh_user_resp.status()
                ));
            }
            let gh_user: Value = gh_user_resp.json().await.map_err(|e| e.to_string())?;
            let gh_username = gh_user
                .get("login")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Could not read GitHub username".to_string())?
                .to_string();
            let repo_full = format!("{}/{}", gh_username, repo_slug);

            let _ = client
                .post(format!("{}/user/repos", GITHUB_API_BASE))
                .bearer_auth(&gh_token)
                .header("Accept", "application/vnd.github+json")
                .json(&json!({
                    "name": repo_slug,
                    "description": format!("Expo mobile app released via Axon Forge ({})", req.project_id),
                    "private": req.is_private_repo,
                    "auto_init": false
                }))
                .send()
                .await;

            let profile = if req.mobile_auto_submit { "production" } else { "preview" };
            let wf_note = crate::publish_mobile::prepare_expo_github_workflow(
                &proj_dir,
                profile,
                &platform,
                req.mobile_auto_submit,
            )?;
            warnings.push(wf_note);

            let tag_name = format!("mobile-v{}", version_str);
            emit_progress("github", 60, &format!("Pushing code and tag {} to GitHub...", tag_name));
            if !proj_dir.join(".git").exists() {
                run_git_cmd(&proj_dir, &["init"]).await?;
                let _ = run_git_cmd(&proj_dir, &["branch", "-M", "main"]).await;
            }
            configure_git_identity_for_github(&proj_dir, &gh_user, &gh_username).await;
            let _ = run_git_cmd(&proj_dir, &["rm", "--cached", "--ignore-unmatch", ".env", ".env.local"]).await;
            run_git_cmd(&proj_dir, &["add", "-A"]).await?;
            let _ = run_git_cmd(&proj_dir, &["commit", "-m", &format!("Axon Forge — Mobile Release {}", tag_name)]).await;

            let clean_remote = format!("https://github.com/{}/{}.git", gh_username, repo_slug);
            let auth_remote = format!("https://{}:{}@github.com/{}/{}.git", gh_username, gh_token, gh_username, repo_slug);
            if run_git_cmd(&proj_dir, &["remote", "get-url", "origin"]).await.is_ok() {
                let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &auth_remote]).await;
            } else {
                let _ = run_git_cmd(&proj_dir, &["remote", "add", "origin", &auth_remote]).await;
            }
            let push_main = run_git_cmd(&proj_dir, &["push", "-u", "origin", "main", "--force"]).await;
            let _ = run_git_cmd(&proj_dir, &["tag", "-fa", &tag_name, "-m", &format!("Mobile Release {}", tag_name)]).await;
            let push_tag = run_git_cmd(&proj_dir, &["push", "origin", &tag_name, "--force"]).await;
            let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &clean_remote]).await;
            push_main.map_err(|e| format!("GitHub main push failed: {}", e))?;
            push_tag.map_err(|e| format!("GitHub tag push failed: {}", e))?;

            emit_progress("deploy", 85, "Checking GitHub Actions workflow run...");
            tokio::time::sleep(Duration::from_secs(2)).await;
            let (run_status, polled_url) = crate::publish_desktop::github_poll_latest_workflow_run_at(
                &client,
                crate::publish_desktop::GITHUB_API_BASE,
                &gh_token,
                &repo_full,
                crate::publish_mobile::MOBILE_WORKFLOW_FILENAME,
            )
            .await
            .unwrap_or_else(|_| ("queued".to_string(), None));

            let github_url = format!("https://github.com/{}", repo_full);
            let actions_url = polled_url.unwrap_or_else(|| format!("{}/actions", github_url));
            warnings.push(format!("GitHub Actions triggered (status: {}). Make sure EXPO_TOKEN is saved in GitHub Repo Settings → Secrets → Actions.", run_status));

            state.github_repo_name = Some(repo_slug);
            state.github_repo_url = Some(github_url.clone());
            state.github_username = Some(gh_username);
            state.deploy_provider = Some("expo_github_ci".to_string());
            state.last_release_tag = Some(tag_name);
            state.last_actions_url = Some(actions_url.clone());
            state.updated_at = Some(chrono::Utc::now().to_rfc3339());
            save_publish_state(&proj_dir, &state);
            update_projects_json_metadata(&req.project_id, &state, true);
            emit_progress("complete", 100, "Mobile GitHub Actions release triggered!");

            return Ok(PublishResult {
                success: true,
                github_url: Some(github_url),
                deploy_url: Some(actions_url.clone()),
                custom_domain_url: None,
                neon_project_id: None,
                vercel_project_name: None,
                prisma_pushed: false,
                domain_verified: false,
                cloudflare_dns_configured: false,
                dns_records: Vec::new(),
                env_keys_synced: Vec::new(),
                warnings,
                error: None,
                deploy_provider: Some("expo_github_ci".to_string()),
                server_ip: None,
                server_id: None,
                release_url: None,
                actions_url: Some(actions_url),
                local_artifacts: Vec::new(),
                eas_build_url: None,
                eas_qr_url: None,
                eas_update_url: None,
                health_check: None,
            });
        }

        // All direct EAS modes require expo-token
        let expo_token = get_token("expo-token".to_string())
            .value
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Expo (EAS) access token is missing. Add it in Settings first.".to_string())?;

        if mode == "expo_eas_ota" {
            let channel = req
                .mobile_ota_channel
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("preview");
            let msg = req
                .mobile_ota_message
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("OTA update via Axon Forge");
            emit_progress("deploy", 45, &format!("Publishing EAS OTA update to '{}'...", channel));
            let (update_url, notes) =
                crate::publish_mobile::run_eas_cli_update(&proj_dir, &expo_token, channel, msg).await?;
            warnings.extend(notes);
            let qr_url = update_url.clone();
            state.deploy_provider = Some("expo_eas_ota".to_string());
            state.last_eas_update_url = update_url.clone();
            state.deploy_url = update_url.clone().or_else(|| state.deploy_url.clone());
            state.updated_at = Some(chrono::Utc::now().to_rfc3339());
            save_publish_state(&proj_dir, &state);
            update_projects_json_metadata(&req.project_id, &state, true);
            emit_progress("complete", 100, "Expo EAS OTA update published!");

            return Ok(PublishResult {
                success: true,
                github_url: state.github_repo_url,
                deploy_url: update_url.clone(),
                custom_domain_url: None,
                neon_project_id: None,
                vercel_project_name: None,
                prisma_pushed: false,
                domain_verified: false,
                cloudflare_dns_configured: false,
                dns_records: Vec::new(),
                env_keys_synced: Vec::new(),
                warnings,
                error: None,
                deploy_provider: Some("expo_eas_ota".to_string()),
                server_ip: None,
                server_id: None,
                release_url: None,
                actions_url: None,
                local_artifacts: Vec::new(),
                eas_build_url: None,
                eas_qr_url: qr_url,
                eas_update_url: update_url,
                health_check: None,
            });
        }

        // expo_eas_preview or expo_eas_store
        let is_store = mode == "expo_eas_store";
        let profile = if is_store { "production" } else { "preview" };
        if is_store {
            if let Ok(wf_note) = crate::publish_mobile::prepare_expo_github_workflow(
                &proj_dir,
                "production",
                &platform,
                req.mobile_auto_submit,
            ) {
                warnings.push(wf_note);
            }
        }
        emit_progress("deploy", 45, &format!("Queueing Expo EAS {} build ({})...", profile, platform));
        let (build_url, artifact_url, notes) = crate::publish_mobile::run_eas_cli_build(
            &proj_dir,
            &expo_token,
            &platform,
            profile,
            is_store && req.mobile_auto_submit,
        )
        .await?;
        warnings.extend(notes);
        let qr_url = artifact_url.clone().or_else(|| build_url.clone());

        state.deploy_provider = Some(mode.to_string());
        state.last_eas_build_url = build_url.clone();
        state.last_release_tag = Some(format!("v{}", version_str));
        state.deploy_url = build_url.clone().or_else(|| state.deploy_url.clone());
        state.updated_at = Some(chrono::Utc::now().to_rfc3339());
        save_publish_state(&proj_dir, &state);
        update_projects_json_metadata(&req.project_id, &state, true);
        emit_progress("complete", 100, "Expo EAS cloud build queued!");

        return Ok(PublishResult {
            success: true,
            github_url: state.github_repo_url,
            deploy_url: build_url.clone(),
            custom_domain_url: None,
            neon_project_id: None,
            vercel_project_name: None,
            prisma_pushed: false,
            domain_verified: false,
            cloudflare_dns_configured: false,
            dns_records: Vec::new(),
            env_keys_synced: Vec::new(),
            warnings,
            error: None,
            deploy_provider: Some(mode.to_string()),
            server_ip: None,
            server_id: None,
            release_url: artifact_url,
            actions_url: None,
            local_artifacts: Vec::new(),
            eas_build_url: build_url,
            eas_qr_url: qr_url,
            eas_update_url: None,
            health_check: None,
        });
    }

    let provider = raw_provider;
    let provider = if matches!(
        provider.as_str(),
        "hetzner" | "digitalocean" | "coolify" | "aws_lightsail" | "vultr" | "fly"
    ) {
        provider
    } else {
        "vercel".to_string()
    };

    let gh_token = get_token("github-token".to_string())
        .value
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "GitHub token is missing. Add it in Settings first.".to_string())?;
    let vercel_token_opt = if provider == "vercel" {
        Some(
            get_token("vercel-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Vercel token is missing. Add it in Settings first.".to_string())?,
        )
    } else {
        None
    };
    let hetzner_token_opt = if provider == "hetzner" {
        Some(
            get_token("hetzner-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Hetzner Cloud API token is missing. Add it in Settings first.".to_string())?,
        )
    } else {
        None
    };
    let do_token_opt = if provider == "digitalocean" {
        Some(
            get_token("digitalocean-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "DigitalOcean API token is missing. Add it in Settings first.".to_string())?,
        )
    } else {
        None
    };
    let aws_creds_opt = if provider == "aws_lightsail" {
        let ak = get_token("aws-access-key-id".to_string())
            .value
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "AWS Access Key ID is missing. Add it in Settings first.".to_string())?;
        let sk = get_token("aws-secret-access-key".to_string())
            .value
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "AWS Secret Access Key is missing. Add it in Settings first.".to_string())?;
        Some((ak, sk))
    } else {
        None
    };
    let vultr_token_opt = if provider == "vultr" {
        Some(
            get_token("vultr-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Vultr API token is missing. Add it in Settings first.".to_string())?,
        )
    } else {
        None
    };
    let fly_token_opt = if provider == "fly" {
        Some(
            get_token("fly-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Fly.io API token is missing. Add it in Settings first.".to_string())?,
        )
    } else {
        None
    };
    let mut state = load_publish_state(&proj_dir).unwrap_or_default();
    let (coolify_token_opt, coolify_base_opt) = if provider == "coolify" {
        let tok = get_token("coolify-token".to_string())
            .value
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Coolify API token is missing. Add it in Settings first.".to_string())?;
        let base = req
            .coolify_url
            .as_deref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| state.coolify_base_url.clone())
            .or_else(|| get_token("coolify-url".to_string()).value.filter(|s| !s.trim().is_empty()))
            .ok_or_else(|| "Coolify Instance URL is missing. Enter it in the modal or Settings.".to_string())?;
        (Some(tok), Some(base))
    } else {
        (None, None)
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("Axon-Forge-Desktop/1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let mut warnings: Vec<String> = Vec::new();
    let has_prisma = proj_dir.join("prisma").join("schema.prisma").is_file();
    let is_vps_provider = matches!(
        provider.as_str(),
        "hetzner" | "digitalocean" | "coolify" | "aws_lightsail" | "vultr" | "fly"
    );
    let use_local_docker_db = matches!(
        provider.as_str(),
        "hetzner" | "digitalocean" | "aws_lightsail" | "vultr"
    ) && has_prisma
        && req.db_mode == "local_docker";

    let clean_custom_domain = req
        .custom_domain
        .as_deref()
        .map(|d| d.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_lowercase())
        .filter(|d| !d.is_empty());

    // STEP 1: Prepare project for Vercel / Docker & Push to GitHub
    emit_progress(
        "prepare",
        8,
        if is_vps_provider {
            "Preparing Dockerfile, Caddyfile, Compose stack, and API routes..."
        } else {
            "Preparing .gitignore, Prisma scripts, and API routes for Vercel..."
        },
    );
    let prep_notes = prepare_project_for_vercel_publish(&proj_dir)?;
    for n in prep_notes {
        warnings.push(n);
    }
    if has_prisma {
        let prisma_notes = ensure_vercel_prisma_readiness(&proj_dir, req.db_mode != "skip");
        for n in prisma_notes {
            warnings.push(n);
        }
    }
    if is_vps_provider {
        let docker_notes = crate::publish_vps::prepare_project_for_docker_deploy(
            &proj_dir,
            has_prisma,
            use_local_docker_db,
            req.include_local_redis,
            clean_custom_domain.as_deref(),
            req.attach_wildcard_subdomain,
        )?;
        for n in docker_notes {
            warnings.push(n);
        }
    }

    emit_progress("github", 15, "Authenticating with GitHub...");
    let gh_user_resp = client
        .get(format!("{}/user", GITHUB_API_BASE))
        .bearer_auth(&gh_token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub auth request failed: {}", e))?;
    if !gh_user_resp.status().is_success() {
        return Err(format!(
            "GitHub authentication failed (HTTP {}). Check your GitHub token in Settings.",
            gh_user_resp.status()
        ));
    }
    let gh_user: Value = gh_user_resp.json().await.map_err(|e| e.to_string())?;
    let gh_username = gh_user
        .get("login")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Could not read GitHub username".to_string())?
        .to_string();

    let repo_name = req
        .repo_name
        .as_deref()
        .map(sanitize_repo_slug)
        .filter(|s| !s.is_empty())
        .or_else(|| state.github_repo_name.clone())
        .unwrap_or_else(|| sanitize_repo_slug(&req.project_id));

    emit_progress("github", 22, &format!("Ensuring GitHub repository {}/{}...", gh_username, repo_name));
    let create_repo_resp = client
        .post(format!("{}/user/repos", GITHUB_API_BASE))
        .bearer_auth(&gh_token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({
            "name": repo_name,
            "description": format!("Published via Axon Forge ({})", req.project_id),
            "private": req.is_private_repo,
            "auto_init": false
        }))
        .send()
        .await
        .map_err(|e| format!("GitHub repo creation failed: {}", e))?;

    let create_repo_status = create_repo_resp.status();
    let mut github_repo_id: Option<u64> = None;
    if create_repo_status.is_success() {
        let body: Value = create_repo_resp.json().await.unwrap_or_else(|_| json!({}));
        github_repo_id = body.get("id").and_then(|v| v.as_u64());
    } else if create_repo_status.as_u16() == 422 {
        let info_resp = client
            .get(format!("{}/repos/{}/{}", GITHUB_API_BASE, gh_username, repo_name))
            .bearer_auth(&gh_token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await;
        if let Ok(resp) = info_resp {
            if resp.status().is_success() {
                if let Ok(info) = resp.json::<Value>().await {
                    github_repo_id = info.get("id").and_then(|v| v.as_u64());
                }
            }
        }
    } else {
        let body = create_repo_resp.text().await.unwrap_or_default();
        return Err(format!(
            "GitHub repo creation error (HTTP {}): {}",
            create_repo_status,
            body.chars().take(240).collect::<String>()
        ));
    }

    emit_progress("github", 30, "Committing and pushing code to GitHub (main)...");
    if !proj_dir.join(".git").exists() {
        run_git_cmd(&proj_dir, &["init"]).await?;
        let _ = run_git_cmd(&proj_dir, &["branch", "-M", "main"]).await;
    }
    configure_git_identity_for_github(&proj_dir, &gh_user, &gh_username).await;
    // Untrack any accidentally committed env files so secrets never leak to GitHub
    let _ = run_git_cmd(&proj_dir, &["rm", "--cached", "--ignore-unmatch", ".env", ".env.local"]).await;
    run_git_cmd(&proj_dir, &["add", "-A"]).await?;
    let _ = run_git_cmd(&proj_dir, &["commit", "-m", "Axon Forge — Full-Stack Publish"]).await;

    let clean_remote = format!("https://github.com/{}/{}.git", gh_username, repo_name);
    let auth_remote = format!("https://{}:{}@github.com/{}/{}.git", gh_username, gh_token, gh_username, repo_name);
    if run_git_cmd(&proj_dir, &["remote", "get-url", "origin"]).await.is_ok() {
        let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &auth_remote]).await;
    } else {
        let _ = run_git_cmd(&proj_dir, &["remote", "add", "origin", &auth_remote]).await;
    }
    let push_res = run_git_cmd(&proj_dir, &["push", "-u", "origin", "main", "--force"]).await;
    // Always scrub token from .git/config immediately after push
    let _ = run_git_cmd(&proj_dir, &["remote", "set-url", "origin", &clean_remote]).await;
    push_res.map_err(|e| format!("GitHub push failed: {}", e))?;

    let github_url = format!("https://github.com/{}/{}", gh_username, repo_name);
    state.github_repo_name = Some(repo_name.clone());
    state.github_repo_url = Some(github_url.clone());
    state.github_username = Some(gh_username.clone());
    save_publish_state(&proj_dir, &state);

    // STEP 2: Provision PostgreSQL Database (Neon API v2 or Custom URL) & Push Prisma Schema
    let mut pooled_db_url: Option<String> = None;
    let mut direct_db_url: Option<String> = None;
    let mut prisma_pushed = false;
    let is_fresh_db = req.db_mode == "neon" && state.neon_project_id.is_none();

    let mut local_pg_password: Option<String> = None;
    if has_prisma && req.db_mode != "skip" {
        if use_local_docker_db {
            let pw = state
                .local_postgres_password
                .clone()
                .unwrap_or_else(|| generate_nextauth_secret().chars().take(24).collect());
            state.local_postgres_password = Some(pw.clone());
            local_pg_password = Some(pw.clone());
            let internal_url = format!("postgresql://postgres:{}@postgres:5432/appdb", pw);
            pooled_db_url = Some(internal_url.clone());
            direct_db_url = Some(internal_url);
            emit_progress("database", 42, "Configured internal PostgreSQL 16 Docker container...");
            save_publish_state(&proj_dir, &state);
        } else if req.db_mode == "neon" {
            let neon_token = get_token("neon-token".to_string())
                .value
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Neon API token is missing. Add it in Settings or switch DB mode to Custom PostgreSQL URL.".to_string())?;
            let region = req
                .neon_region
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .unwrap_or("aws-eu-central-1");

            emit_progress("database", 42, "Provisioning Neon PostgreSQL database...");
            let (neon_id, pooled, direct) = neon_provision_database_at(
                &client,
                NEON_API_BASE,
                &neon_token,
                &repo_name,
                region,
                state.neon_project_id.as_deref(),
            )
            .await?;
            state.neon_project_id = Some(neon_id);
            state.neon_project_name = Some(repo_name.clone());
            pooled_db_url = Some(pooled);
            direct_db_url = Some(direct);
            save_publish_state(&proj_dir, &state);
        } else if req.db_mode == "custom_url" {
            let custom = req
                .custom_database_url
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| s.starts_with("postgres://") || s.starts_with("postgresql://"))
                .ok_or_else(|| "Invalid custom PostgreSQL URL (must start with postgresql:// or postgres://).".to_string())?;
            pooled_db_url = Some(custom.to_string());
            direct_db_url = Some(custom.to_string());
        }

        if req.run_prisma_push {
            if let Some(ref direct) = direct_db_url {
                let sync_args = resolve_prisma_sync_args(&proj_dir, is_fresh_db, req.allow_destructive_push);
                let sync_label = sync_args[1..].join(" ");
                emit_progress("prisma", 52, &format!("Syncing Prisma schema to PostgreSQL ({})...", sync_label));
                match run_prisma_schema_sync(&proj_dir, direct, is_fresh_db, req.allow_destructive_push).await {
                    Ok((used_label, _)) => {
                        prisma_pushed = true;
                        warnings.push(format!("Prisma schema synced via `{}`", used_label));
                    }
                    Err(e) => warnings.push(format!("Prisma schema sync warning (continuing deploy): {}", e)),
                }

                // Optional production Super-Admin bootstrap (credentials passed strictly via env vars)
                let admin_email = req.bootstrap_admin_email.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty());
                let admin_password = req.bootstrap_admin_password.as_deref().filter(|s| !s.is_empty());
                if let (Some(email), Some(password)) = (admin_email, admin_password) {
                    emit_progress("prisma", 57, "Bootstrapping production Super-Admin account...");
                    match run_production_admin_bootstrap(&proj_dir, direct, email, password).await {
                        Ok(()) => warnings.push(format!("Production Super-Admin account ready for {}", email)),
                        Err(e) => warnings.push(format!("Super-Admin bootstrap warning (continuing deploy): {}", e)),
                    }
                }
            }
        }
    }

    // STEP 3: Build Shared ENV Map
    let github_repo_full = format!("{}/{}", gh_username, repo_name);
    let vercel_proj_name = state
        .vercel_project_name
        .clone()
        .unwrap_or_else(|| repo_name.clone());

    let nextauth_secret = state
        .nextauth_secret
        .clone()
        .unwrap_or_else(generate_nextauth_secret);
    state.nextauth_secret = Some(nextauth_secret.clone());

    let canonical_site_url = if let Some(ref dom) = clean_custom_domain {
        format!("https://{}", dom)
    } else if provider == "vercel" {
        format!("https://{}.vercel.app", vercel_proj_name)
    } else {
        "http://localhost:3000".to_string()
    };

    let mut env_vars: HashMap<String, String> = HashMap::new();
    if req.sync_local_env_keys {
        env_vars.extend(extract_safe_local_env_vars(&proj_dir));
    }
    if let Some(ref pw) = local_pg_password {
        env_vars.insert("POSTGRES_PASSWORD".to_string(), pw.clone());
    }
    if let Some(ref db_url) = pooled_db_url {
        env_vars.insert("DATABASE_URL".to_string(), db_url.clone());
    }
    if let Some(ref direct) = direct_db_url {
        env_vars.insert("DIRECT_URL".to_string(), direct.clone());
    }
    if req.include_local_redis && is_vps_provider {
        env_vars.insert("REDIS_URL".to_string(), "redis://redis:6379".to_string());
    }
    env_vars.insert("NEXTAUTH_SECRET".to_string(), nextauth_secret);
    env_vars.insert("NEXTAUTH_URL".to_string(), canonical_site_url);

    // Optional plug-and-play Redis / Upstash cache ENV overrides from Publish Modal
    if let Some(u) = req.upstash_redis_rest_url.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("UPSTASH_REDIS_REST_URL".to_string(), u.to_string());
    }
    if let Some(t) = req.upstash_redis_rest_token.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("UPSTASH_REDIS_REST_TOKEN".to_string(), t.to_string());
    }
    if let Some(r) = req.redis_url.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("REDIS_URL".to_string(), r.to_string());
    }
    if let Some(b) = req.blob_read_write_token.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("BLOB_READ_WRITE_TOKEN".to_string(), b.to_string());
    }
    if let Some(gid) = req.google_client_id.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("GOOGLE_CLIENT_ID".to_string(), gid.to_string());
    }
    if let Some(gsec) = req.google_client_secret.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("GOOGLE_CLIENT_SECRET".to_string(), gsec.to_string());
    }
    if let Some(ghid) = req.github_id.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("GITHUB_ID".to_string(), ghid.to_string());
    }
    if let Some(ghsec) = req.github_secret.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        env_vars.insert("GITHUB_SECRET".to_string(), ghsec.to_string());
    }
    if req.attach_wildcard_subdomain {
        if let Some(ref dom) = clean_custom_domain {
            let root = dom.strip_prefix("*.").unwrap_or(dom);
            env_vars.insert("ENABLE_SUBDOMAINS".to_string(), "true".to_string());
            env_vars.insert("NEXT_PUBLIC_ROOT_DOMAIN".to_string(), root.to_string());
        }
    }

    let mut env_keys_synced: Vec<String> = env_vars.keys().cloned().collect();
    env_keys_synced.sort();

    // Branch for low-level VPS / Self-hosted providers (Hetzner, DigitalOcean, Coolify)
    if is_vps_provider {
        let has_mig = has_prisma && has_prisma_migrations(&proj_dir);
        let mut dns_records: Vec<DnsRecordInstruction> = Vec::new();
        let mut cloudflare_dns_configured = false;
        let mut domain_verified = false;
        let mut custom_domain_url: Option<String> = None;
        let server_id: Option<String>;
        let mut server_ip: Option<String> = None;
        let deploy_url: String;

        if provider == "hetzner" {
            let hz_token = hetzner_token_opt.expect("checked above");
            let hz_loc = req.vps_region.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("fsn1");
            let hz_type = req.vps_size.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("cx22");
            let user_data = crate::publish_vps::render_cloud_init_user_data(
                &auth_remote,
                &clean_remote,
                &env_vars,
                has_prisma,
                has_mig,
            );
            emit_progress("vercel", 68, &format!("Provisioning Hetzner Cloud server ({}, {})...", hz_type, hz_loc));
            let (id, ip) = crate::publish_vps::hetzner_provision_server_at(
                &client,
                crate::publish_vps::HETZNER_API_BASE,
                &hz_token,
                &repo_name,
                hz_type,
                hz_loc,
                &user_data,
                state.hetzner_server_id.as_deref(),
            )
            .await?;
            let reused = state.hetzner_server_id.as_deref() == Some(id.as_str());
            state.hetzner_server_id = Some(id.clone());
            state.hetzner_server_ip = Some(ip.clone());
            server_id = Some(id);
            server_ip = if ip.is_empty() { None } else { Some(ip.clone()) };
            deploy_url = if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                format!("https://{}", dom)
            } else if !ip.is_empty() {
                format!("http://{}", ip)
            } else {
                "https://console.hetzner.cloud".to_string()
            };
            if reused {
                warnings.push("Reused existing Hetzner server. Code pushed to GitHub — run `/opt/axon/redeploy.sh` on the server to pull & rebuild.".to_string());
            } else {
                warnings.push("Hetzner server provisioned with Docker + Caddy (auto HTTPS) + UFW (22/80/443). First container build takes ~2–4 minutes.".to_string());
            }
        } else if provider == "digitalocean" {
            let do_token = do_token_opt.expect("checked above");
            let do_reg = req.vps_region.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("fra1");
            let do_size = req.vps_size.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("s-1vcpu-1gb");
            let user_data = crate::publish_vps::render_cloud_init_user_data(
                &auth_remote,
                &clean_remote,
                &env_vars,
                has_prisma,
                has_mig,
            );
            emit_progress("vercel", 68, &format!("Provisioning DigitalOcean droplet ({}, {})...", do_size, do_reg));
            let (id, ip) = crate::publish_vps::digitalocean_provision_droplet_at(
                &client,
                crate::publish_vps::DIGITALOCEAN_API_BASE,
                &do_token,
                &repo_name,
                do_reg,
                do_size,
                &user_data,
                state.do_droplet_id.as_deref(),
            )
            .await?;
            let reused = state.do_droplet_id.as_deref() == Some(id.as_str());
            state.do_droplet_id = Some(id.clone());
            state.do_droplet_ip = Some(ip.clone());
            server_id = Some(id);
            server_ip = if ip.is_empty() { None } else { Some(ip.clone()) };
            deploy_url = if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                format!("https://{}", dom)
            } else if !ip.is_empty() {
                format!("http://{}", ip)
            } else {
                "https://cloud.digitalocean.com".to_string()
            };
            if reused {
                warnings.push("Reused existing DigitalOcean droplet. Code pushed to GitHub — run `/opt/axon/redeploy.sh` on the server to pull & rebuild.".to_string());
            } else {
                warnings.push("DigitalOcean droplet provisioned with Docker + Caddy (auto HTTPS) + UFW (22/80/443). First container build takes ~2–4 minutes.".to_string());
            }
        } else if provider == "aws_lightsail" {
            let (ak, sk) = aws_creds_opt.expect("checked above");
            let aws_region = req
                .vps_region
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("eu-central-1");
            let aws_bundle = req
                .vps_size
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("micro_3_0");
            let user_data = crate::publish_vps::render_cloud_init_user_data(
                &auth_remote,
                &clean_remote,
                &env_vars,
                has_prisma,
                has_mig,
            );
            emit_progress("vercel", 68, &format!("Provisioning AWS Lightsail ({}, {})...", aws_bundle, aws_region));
            let (name, ip) = crate::publish_cloud::aws_lightsail_provision_instance_at(
                &client,
                None,
                &ak,
                &sk,
                aws_region,
                aws_bundle,
                &repo_name,
                &user_data,
                state.aws_lightsail_instance_name.as_deref(),
            )
            .await?;
            let reused = state.aws_lightsail_instance_name.as_deref() == Some(name.as_str());
            state.aws_lightsail_instance_name = Some(name.clone());
            state.aws_lightsail_ip = Some(ip.clone());
            server_id = Some(name);
            server_ip = if ip.is_empty() { None } else { Some(ip.clone()) };
            deploy_url = if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                format!("https://{}", dom)
            } else if !ip.is_empty() {
                format!("http://{}", ip)
            } else {
                "https://lightsail.aws.amazon.com/".to_string()
            };
            if reused {
                warnings.push("Reused existing AWS Lightsail instance. Run `/opt/axon/redeploy.sh` on the server to pull & rebuild.".to_string());
            } else {
                warnings.push("AWS Lightsail instance provisioned via pure-Rust SigV4 with ports 80/443 opened and Docker + Caddy cloud-init.".to_string());
            }
        } else if provider == "vultr" {
            let v_token = vultr_token_opt.expect("checked above");
            let v_region = req
                .vps_region
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("fra");
            let v_plan = req
                .vps_size
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("vc2-1c-1gb");
            let user_data = crate::publish_vps::render_cloud_init_user_data(
                &auth_remote,
                &clean_remote,
                &env_vars,
                has_prisma,
                has_mig,
            );
            emit_progress("vercel", 68, &format!("Provisioning Vultr Cloud VPS ({}, {})...", v_plan, v_region));
            let (id, ip) = crate::publish_cloud::vultr_provision_instance_at(
                &client,
                crate::publish_cloud::VULTR_API_BASE,
                &v_token,
                v_region,
                v_plan,
                &repo_name,
                &user_data,
                state.vultr_instance_id.as_deref(),
            )
            .await?;
            let reused = state.vultr_instance_id.as_deref() == Some(id.as_str());
            state.vultr_instance_id = Some(id.clone());
            state.vultr_instance_ip = Some(ip.clone());
            server_id = Some(id);
            server_ip = if ip.is_empty() { None } else { Some(ip.clone()) };
            deploy_url = if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                format!("https://{}", dom)
            } else if !ip.is_empty() {
                format!("http://{}", ip)
            } else {
                "https://my.vultr.com/".to_string()
            };
            if reused {
                warnings.push("Reused existing Vultr VPS instance. Run `/opt/axon/redeploy.sh` on the server to pull & rebuild.".to_string());
            } else {
                warnings.push("Vultr VPS provisioned with Ubuntu 24.04 + Docker + Caddy (auto HTTPS) + UFW (22/80/443).".to_string());
            }
        } else if provider == "fly" {
            let f_token = fly_token_opt.expect("checked above");
            let f_region = req
                .vps_region
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("fra");
            let f_app_name = state
                .fly_app_name
                .clone()
                .unwrap_or_else(|| sanitize_repo_slug(&repo_name));
            emit_progress("vercel", 64, "Generating fly.toml and ensuring Fly.io app...");
            let fly_note = crate::publish_cloud::prepare_fly_toml(&proj_dir, &f_app_name, f_region, 3000)?;
            warnings.push(fly_note);
            let _ = crate::publish_cloud::fly_machines_ensure_app_at(
                &client,
                crate::publish_cloud::FLY_MACHINES_API_BASE,
                &f_token,
                &f_app_name,
                "personal",
            )
            .await?;
            emit_progress("deploy", 76, &format!("Deploying container to Fly.io ({})...", f_app_name));
            let fly_url = crate::publish_cloud::run_fly_cli_deploy(&proj_dir, &f_token, &f_app_name, &env_vars).await?;
            state.fly_app_name = Some(f_app_name.clone());
            server_id = Some(f_app_name.clone());
            deploy_url = fly_url.clone();
            if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                dns_records.push(DnsRecordInstruction {
                    record_type: "CNAME".to_string(),
                    name: "@".to_string(),
                    value: format!("{}.fly.dev", f_app_name),
                    purpose: format!("Point {} to Fly.io app {}", dom, f_app_name),
                });
            }
            warnings.push(format!("Deployed to Fly.io edge container ({}).", fly_url));
        } else {
            // Coolify self-hosted PaaS
            let c_token = coolify_token_opt.expect("checked above");
            let c_base = coolify_base_opt.expect("checked above");
            let domain_csv = clean_custom_domain
                .as_ref()
                .map(|dom| format!("https://{}", dom));
            emit_progress("vercel", 70, "Deploying application to Coolify...");
            let (app_uuid, c_warnings) = crate::publish_vps::coolify_deploy_app_at(
                &client,
                &c_base,
                &c_token,
                &repo_name,
                &clean_remote,
                domain_csv.as_deref(),
                &env_vars,
                req.coolify_project_uuid.as_deref(),
                req.coolify_server_uuid.as_deref(),
                state.coolify_app_uuid.as_deref(),
            )
            .await?;
            warnings.extend(c_warnings);
            state.coolify_app_uuid = Some(app_uuid.clone());
            state.coolify_base_url = Some(c_base.clone());
            server_id = Some(app_uuid);
            deploy_url = if let Some(ref dom) = clean_custom_domain {
                custom_domain_url = Some(format!("https://{}", dom));
                format!("https://{}", dom)
            } else {
                c_base
            };
            warnings.push("Coolify deployment triggered via API v1 (Dockerfile build pack).".to_string());
        }

        // Build DNS A records for Hetzner/DigitalOcean & optionally configure Cloudflare
        if let (Some(ref dom), Some(ref ip)) = (&clean_custom_domain, &server_ip) {
            state.custom_domain = Some(dom.clone());
            let root = dom.strip_prefix("*.").unwrap_or(dom);
            dns_records.push(DnsRecordInstruction {
                record_type: "A".to_string(),
                name: "@".to_string(),
                value: ip.clone(),
                purpose: format!("Point {} to VPS ({})", root, provider),
            });
            if req.attach_wildcard_subdomain {
                dns_records.push(DnsRecordInstruction {
                    record_type: "A".to_string(),
                    name: "*".to_string(),
                    value: ip.clone(),
                    purpose: format!("Wildcard subdomains (*.{}) to VPS", root),
                });
            }
            if req.auto_cloudflare_dns {
                if let Some(cf_token) = get_token("cloudflare-token".to_string())
                    .value
                    .filter(|s| !s.trim().is_empty())
                {
                    emit_progress("domain", 95, "Configuring DNS A records via Cloudflare API...");
                    match cloudflare_configure_dns_at(&client, CLOUDFLARE_API_BASE, &cf_token, dom, &dns_records).await {
                        Ok(_) => {
                            cloudflare_dns_configured = true;
                            domain_verified = true;
                        }
                        Err(e) => warnings.push(format!("Cloudflare auto-DNS warning: {}", e)),
                    }
                } else {
                    warnings.push("Cloudflare auto-DNS requested, but cloudflare-token is missing in Settings.".to_string());
                }
            }
            state.domain_verified = domain_verified;
        }

        emit_progress("health", 96, "Verifying live app & database health (/api/health)...");
        let hc = run_post_deploy_health_check_at(&client, &deploy_url, has_prisma, 3).await;
        if !hc.ok || hc.db_status == "not_configured" {
            warnings.push(format!("Health check (/api/health): {} ({})", hc.message, hc.db_status));
        }

        state.deploy_provider = Some(provider.clone());
        state.deploy_url = Some(deploy_url.clone());
        state.updated_at = Some(chrono::Utc::now().to_rfc3339());
        save_publish_state(&proj_dir, &state);
        update_projects_json_metadata(&req.project_id, &state, true);
        emit_progress("complete", 100, "Full-stack VPS publish complete!");

        return Ok(PublishResult {
            success: true,
            github_url: Some(github_url),
            deploy_url: Some(deploy_url),
            custom_domain_url,
            neon_project_id: state.neon_project_id,
            vercel_project_name: None,
            prisma_pushed: prisma_pushed || use_local_docker_db,
            domain_verified,
            cloudflare_dns_configured,
            dns_records,
            env_keys_synced,
            warnings,
            error: None,
            deploy_provider: Some(provider),
            server_ip,
            server_id,
            release_url: None,
            actions_url: None,
            local_artifacts: Vec::new(),
            eas_build_url: None,
            eas_qr_url: None,
            eas_update_url: None,
            health_check: Some(hc),
        });
    }

    // STEP 3 (Vercel): Upsert Vercel Project + Environment Variables
    let vercel_token = vercel_token_opt.expect("checked above");
    emit_progress("vercel", 62, "Configuring Vercel project and environment variables...");

    let (vp_id, vp_name) = vercel_upsert_project_and_envs_at(
        &client,
        VERCEL_API_BASE,
        &vercel_token,
        &vercel_proj_name,
        &github_repo_full,
        req.vercel_team_id.as_deref(),
        &env_vars,
    )
    .await?;

    state.vercel_project_id = Some(vp_id.clone());
    state.vercel_project_name = Some(vp_name.clone());
    save_publish_state(&proj_dir, &state);

    // STEP 4: Trigger Vercel Production Deployment & Poll Build Status
    emit_progress("deploy", 74, "Triggering Vercel production deployment...");
    let team_qs = req
        .vercel_team_id
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("?teamId={}", t.trim()))
        .unwrap_or_default();

    if github_repo_id.is_none() {
        let proj_get_url = format!("{}/v9/projects/{}{}", VERCEL_API_BASE, vp_id, team_qs);
        if let Ok(r) = client.get(&proj_get_url).bearer_auth(&vercel_token).send().await {
            if r.status().is_success() {
                if let Ok(j) = r.json::<Value>().await {
                    github_repo_id = j
                        .get("link")
                        .and_then(|l| l.get("repoId"))
                        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok())));
                }
            }
        }
    }

    let deploy_payload = build_vercel_deployment_payload(
        &vp_name,
        &vp_id,
        &github_repo_full,
        github_repo_id,
    );

    let deploy_resp = client
        .post(format!("{}/v13/deployments{}", VERCEL_API_BASE, team_qs))
        .bearer_auth(&vercel_token)
        .json(&deploy_payload)
        .send()
        .await
        .map_err(|e| format!("Vercel deployment trigger failed: {}", e))?;

    let dep_status = deploy_resp.status();
    let dep_body: Value = deploy_resp.json().await.unwrap_or_else(|_| json!({}));
    if !dep_status.is_success() {
        let msg = dep_body
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Failed to trigger Vercel deployment");
        return Err(format!("Vercel deployment API {}: {}", dep_status, msg));
    }

    let deployment_id = dep_body
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut live_url = dep_body
        .get("url")
        .and_then(|v| v.as_str())
        .map(|u| if u.starts_with("http") { u.to_string() } else { format!("https://{}", u) });

    let mut ready_state = dep_body
        .get("readyState")
        .and_then(|v| v.as_str())
        .unwrap_or("QUEUED")
        .to_string();

    if !deployment_id.is_empty() {
        for attempt in 0..90u32 {
            if ready_state == "READY" || ready_state == "ERROR" || ready_state == "CANCELED" {
                break;
            }
            let pct = (76 + (attempt.min(16))).min(92) as u8;
            emit_progress("deploy", pct, &format!("Vercel build status: {}...", ready_state));
            tokio::time::sleep(Duration::from_secs(3)).await;

            let poll_url = format!("{}/v13/deployments/{}{}", VERCEL_API_BASE, deployment_id, team_qs);
            if let Ok(r) = client.get(&poll_url).bearer_auth(&vercel_token).send().await {
                if r.status().is_success() {
                    if let Ok(j) = r.json::<Value>().await {
                        if let Some(st) = j.get("readyState").and_then(|v| v.as_str()) {
                            ready_state = st.to_string();
                        }
                        if let Some(u) = j.get("url").and_then(|v| v.as_str()) {
                            live_url = Some(if u.starts_with("http") { u.to_string() } else { format!("https://{}", u) });
                        }
                    }
                }
            }
        }
    }

    if ready_state == "ERROR" || ready_state == "CANCELED" {
        return Err(format!(
            "Vercel production build ended with status '{}'. Inspect deployment logs in Vercel dashboard (deployment id: {}).",
            ready_state, deployment_id
        ));
    }

    let deploy_url = live_url.unwrap_or_else(|| format!("https://{}.vercel.app", vp_name));
    state.deploy_url = Some(deploy_url.clone());

    // STEP 5: Custom Domain & Optional Cloudflare Auto-DNS
    let mut domain_verified = false;
    let mut dns_records: Vec<DnsRecordInstruction> = Vec::new();
    let mut cloudflare_dns_configured = false;
    let mut custom_domain_url: Option<String> = None;

    if let Some(ref dom) = clean_custom_domain {
        emit_progress("domain", 94, &format!("Attaching custom domain {} on Vercel...", dom));
        match vercel_attach_domain_at(
            &client,
            VERCEL_API_BASE,
            &vercel_token,
            &vp_id,
            dom,
            req.vercel_team_id.as_deref(),
        )
        .await
        {
            Ok((verified, recs)) => {
                domain_verified = verified;
                dns_records = recs;
                custom_domain_url = Some(format!("https://{}", dom));
                state.custom_domain = Some(dom.clone());

                if !domain_verified && req.auto_cloudflare_dns {
                    if let Some(cf_token) = get_token("cloudflare-token".to_string())
                        .value
                        .filter(|s| !s.trim().is_empty())
                    {
                        emit_progress("domain", 97, "Configuring DNS records automatically via Cloudflare API...");
                        match cloudflare_configure_dns_at(&client, CLOUDFLARE_API_BASE, &cf_token, dom, &dns_records).await {
                            Ok(_) => {
                                cloudflare_dns_configured = true;
                                // Trigger immediate Vercel verification check
                                let verify_url = format!("{}/v9/projects/{}/domains/{}/verify{}", VERCEL_API_BASE, vp_id, dom, team_qs);
                                if let Ok(vr) = client.post(&verify_url).bearer_auth(&vercel_token).send().await {
                                    if let Ok(vj) = vr.json::<Value>().await {
                                        domain_verified = vj.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
                                    }
                                }
                            }
                            Err(e) => warnings.push(format!("Cloudflare auto-DNS warning: {}", e)),
                        }
                    } else {
                        warnings.push("Cloudflare auto-DNS was requested, but no cloudflare-token is saved in Settings.".to_string());
                    }
                }
                state.domain_verified = domain_verified;
            }
            Err(e) => warnings.push(format!("Custom domain warning: {}", e)),
        }

        if req.attach_wildcard_subdomain {
            let wildcard = if dom.starts_with("*.") {
                dom.clone()
            } else {
                format!("*.{}", dom)
            };
            emit_progress("domain", 98, &format!("Attaching wildcard subdomain {} on Vercel...", wildcard));
            match vercel_attach_domain_at(
                &client,
                VERCEL_API_BASE,
                &vercel_token,
                &vp_id,
                &wildcard,
                req.vercel_team_id.as_deref(),
            )
            .await
            {
                Ok((_w_verified, w_recs)) => {
                    for rec in w_recs {
                        let dup = dns_records.iter().any(|r| {
                            r.record_type == rec.record_type && r.name == rec.name && r.value == rec.value
                        });
                        if !dup {
                            dns_records.push(rec);
                        }
                    }
                    warnings.push(format!(
                        "Wildcard domain {} attached on Vercel (ENABLE_SUBDOMAINS=true, NEXT_PUBLIC_ROOT_DOMAIN={})",
                        wildcard,
                        dom.strip_prefix("*.").unwrap_or(dom)
                    ));
                }
                Err(e) => warnings.push(format!("Wildcard domain ({}) warning: {}", wildcard, e)),
            }
        }
    }

    emit_progress("health", 96, "Verifying live app & database health (/api/health)...");
    let hc = run_post_deploy_health_check_at(&client, &deploy_url, has_prisma, 3).await;
    if !hc.ok || hc.db_status == "not_configured" {
        warnings.push(format!("Health check (/api/health): {} ({})", hc.message, hc.db_status));
    }

    state.deploy_provider = Some("vercel".to_string());
    state.updated_at = Some(chrono::Utc::now().to_rfc3339());
    save_publish_state(&proj_dir, &state);
    update_projects_json_metadata(&req.project_id, &state, true);
    emit_progress("complete", 100, "Full-stack publish complete!");

    Ok(PublishResult {
        success: true,
        github_url: Some(github_url),
        deploy_url: Some(deploy_url),
        custom_domain_url,
        neon_project_id: state.neon_project_id,
        vercel_project_name: Some(vp_name),
        prisma_pushed,
        domain_verified,
        cloudflare_dns_configured,
        dns_records,
        env_keys_synced,
        warnings,
        error: None,
        deploy_provider: Some("vercel".to_string()),
        server_ip: None,
        server_id: state.vercel_project_id,
        release_url: None,
        actions_url: None,
        local_artifacts: Vec::new(),
        eas_build_url: None,
        eas_qr_url: None,
        eas_update_url: None,
        health_check: Some(hc),
    })
}

#[tauri::command]
pub async fn publish_verify_domain(
    project_id: String,
    domain: String,
    vercel_team_id: Option<String>,
) -> Result<DomainVerifyResult, String> {
    let proj_dir = get_project_path(&project_id);
    let mut state = load_publish_state(&proj_dir).ok_or_else(|| {
        "No prior Vercel publish state found for this project. Publish to Vercel first.".to_string()
    })?;
    let vp_id = state
        .vercel_project_id
        .clone()
        .or_else(|| state.vercel_project_name.clone())
        .ok_or_else(|| "Vercel project ID not found in publish state.".to_string())?;
    let vercel_token = get_token("vercel-token".to_string())
        .value
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Vercel token is missing in Settings.".to_string())?;

    let clean_dom = domain
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_lowercase();

    let team_qs = vercel_team_id
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("?teamId={}", t.trim()))
        .unwrap_or_default();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let verify_url = format!(
        "{}/v9/projects/{}/domains/{}/verify{}",
        VERCEL_API_BASE, vp_id, clean_dom, team_qs
    );
    let v_resp = client
        .post(&verify_url)
        .bearer_auth(&vercel_token)
        .send()
        .await
        .map_err(|e| format!("Vercel verify request failed: {}", e))?;
    let v_body: Value = v_resp.json().await.unwrap_or_else(|_| json!({}));

    let cfg_url = format!("{}/v6/domains/{}/config{}", VERCEL_API_BASE, clean_dom, team_qs);
    let cfg_body: Value = match client.get(&cfg_url).bearer_auth(&vercel_token).send().await {
        Ok(r) => r.json().await.unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    };

    let verified = v_body.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
    let misconfigured = cfg_body
        .get("misconfigured")
        .and_then(|v| v.as_bool())
        .unwrap_or(!verified);
    let dns_records = build_dns_instructions(&clean_dom, &v_body);

    state.custom_domain = Some(clean_dom.clone());
    state.domain_verified = verified && !misconfigured;
    save_publish_state(&proj_dir, &state);
    update_projects_json_metadata(&project_id, &state, true);

    let message = if verified && !misconfigured {
        format!("Domain '{}' is verified and SSL is active on Vercel!", clean_dom)
    } else {
        format!(
            "DNS for '{}' is still propagating or needs the records shown below.",
            clean_dom
        )
    };

    Ok(DomainVerifyResult {
        success: true,
        domain: clean_dom,
        verified: verified && !misconfigured,
        misconfigured,
        dns_records,
        message,
    })
}

// ==================== UNIT TESTS ====================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http(responses: Vec<(u16, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let next = { queue.lock().unwrap().pop_front() };
                let Some((code, body)) = next else { break };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let _ = socket.read(&mut buf).await;
                    let reason = if code == 200 || code == 201 { "OK" } else { "Error" };
                    let http = format!(
                        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        code,
                        reason,
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(http.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        format!("http://{}", addr)
    }

    #[test]
    fn test_prepare_project_for_vercel_publish_creates_gitignore_prisma_scripts_and_force_dynamic() {
        let dir = std::env::temp_dir().join(format!("axiom-publish-prep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("prisma")).unwrap();
        fs::create_dir_all(dir.join("src/app/api/invoices")).unwrap();
        fs::write(dir.join("prisma/schema.prisma"), "datasource db { provider = \"postgresql\" url = env(\"DATABASE_URL\") }\n").unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"demo","scripts":{"build":"next build","dev":"next dev"},"peerDependencies":{"react-query":"^3.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("src/app/api/invoices/route.ts"),
            "import { NextResponse } from 'next/server';\nexport async function GET() { return NextResponse.json([]); }\n",
        )
        .unwrap();

        let notes = prepare_project_for_vercel_publish(&dir).unwrap();
        assert!(!notes.is_empty());

        let gi = fs::read_to_string(dir.join(".gitignore")).unwrap();
        assert!(gi.contains("node_modules/") && gi.contains(".env.local") && gi.contains(".next/"));

        let pkg: Value = serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap()).unwrap();
        assert_eq!(pkg["scripts"]["postinstall"].as_str(), Some("prisma generate"));
        assert_eq!(
            pkg["scripts"]["build"].as_str(),
            Some("node scripts/axon-prisma-build.cjs && next build")
        );
        assert!(pkg.get("peerDependencies").is_none());

        let build_script = fs::read_to_string(dir.join("scripts/axon-prisma-build.cjs")).unwrap();
        assert!(build_script.contains("DATABASE_URL_UNPOOLED"));
        assert!(build_script.contains("VERCEL === '1'"));

        let health_route = fs::read_to_string(dir.join("src/app/api/health/route.ts")).unwrap();
        assert!(health_route.contains("SELECT 1"));
        assert!(health_route.contains("not_configured"));

        let npmrc = fs::read_to_string(dir.join(".npmrc")).unwrap();
        assert!(npmrc.contains("legacy-peer-deps=true"));

        let route = fs::read_to_string(dir.join("src/app/api/invoices/route.ts")).unwrap();
        assert!(route.starts_with("export const dynamic = 'force-dynamic';\n"));

        // Idempotent second run produces no extra notes
        let notes2 = prepare_project_for_vercel_publish(&dir).unwrap();
        assert!(notes2.is_empty(), "expected idempotent second run, got: {:?}", notes2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_prepare_project_for_vercel_publish_preserves_existing_npmrc() {
        let dir1 = std::env::temp_dir().join(format!("axiom-publish-npmrc-append-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir1);
        fs::create_dir_all(&dir1).unwrap();
        fs::write(dir1.join("package.json"), r#"{"name":"demo"}"#).unwrap();
        fs::write(dir1.join(".npmrc"), "registry=https://registry.npmjs.org/\n").unwrap();

        let _notes1 = prepare_project_for_vercel_publish(&dir1).unwrap();
        let npmrc1 = fs::read_to_string(dir1.join(".npmrc")).unwrap();
        assert!(npmrc1.contains("registry=https://registry.npmjs.org/\n"));
        assert!(npmrc1.contains("legacy-peer-deps=true\n"));
        assert_eq!(npmrc1.matches("legacy-peer-deps").count(), 1);

        let notes1_again = prepare_project_for_vercel_publish(&dir1).unwrap();
        assert!(notes1_again.is_empty(), "expected idempotent second run, got: {:?}", notes1_again);
        let _ = fs::remove_dir_all(&dir1);

        let dir2 = std::env::temp_dir().join(format!("axiom-publish-npmrc-explicit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir2);
        fs::create_dir_all(&dir2).unwrap();
        fs::write(dir2.join("package.json"), r#"{"name":"demo"}"#).unwrap();
        let original = "legacy-peer-deps=false\n";
        fs::write(dir2.join(".npmrc"), original).unwrap();

        let notes2 = prepare_project_for_vercel_publish(&dir2).unwrap();
        assert!(!notes2.iter().any(|n| n.contains(".npmrc")));
        let npmrc2 = fs::read_to_string(dir2.join(".npmrc")).unwrap();
        assert_eq!(npmrc2, original);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_extract_safe_local_env_vars_and_dns_instructions() {
        let dir = std::env::temp_dir().join(format!("axiom-publish-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(".env.local"),
            concat!(
                "DATABASE_URL=postgresql://postgres:pass@localhost:5432/dev\n",
                "NEXTAUTH_SECRET=local-dev-secret\n",
                "OPENAI_API_KEY=sk-live-realkey123\n",
                "STRIPE_SECRET_KEY=your_stripe_key_here\n",
                "RESEND_API_KEY=re_123456789\n"
            ),
        )
        .unwrap();

        let vars = extract_safe_local_env_vars(&dir);
        assert!(!vars.contains_key("DATABASE_URL"));
        assert!(!vars.contains_key("NEXTAUTH_SECRET"));
        assert!(!vars.contains_key("STRIPE_SECRET_KEY"));
        assert_eq!(vars.get("OPENAI_API_KEY").map(String::as_str), Some("sk-live-realkey123"));
        assert_eq!(vars.get("RESEND_API_KEY").map(String::as_str), Some("re_123456789"));

        let apex = build_dns_instructions(
            "clinicflow.io",
            &json!({ "verification": [{ "type": "TXT", "domain": "_vercel.clinicflow.io", "value": "vc-domain-verify=abc" }] }),
        );
        assert_eq!(apex[0].record_type, "A");
        assert_eq!(apex[0].name, "@");
        assert_eq!(apex[0].value, "76.76.21.21");
        assert_eq!(apex[1].record_type, "TXT");

        let sub = build_dns_instructions("app.clinicflow.io", &json!({}));
        assert_eq!(sub[0].record_type, "CNAME");
        assert_eq!(sub[0].name, "app");
        assert_eq!(sub[0].value, "cname.vercel-dns.com");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_neon_and_vercel_rest_orchestration_against_mock_servers() {
        let neon_base = spawn_mock_http(vec![
            (
                201,
                json!({
                    "project": { "id": "neon-proj-123" },
                    "connection_uris": [{ "connection_uri": "postgresql://owner:pw@ep-1.neon.tech/neondb?sslmode=require" }]
                })
                .to_string(),
            ),
            (
                200,
                json!({ "uri": "postgresql://owner:pw@ep-1-pooler.neon.tech/neondb?sslmode=require" }).to_string(),
            ),
        ])
        .await;

        let vercel_base = spawn_mock_http(vec![
            (200, json!({ "id": "prj_abc123", "name": "demo-app" }).to_string()),
            (200, json!({ "created": true }).to_string()),
            (200, json!({ "created": true }).to_string()),
            (
                200,
                json!({
                    "name": "app.demo.io",
                    "verified": false,
                    "verification": [{ "type": "TXT", "domain": "_vercel.demo.io", "value": "vc-verify=xyz" }]
                })
                .to_string(),
            ),
        ])
        .await;

        let client = reqwest::Client::new();
        let (nid, pooled, direct) = neon_provision_database_at(
            &client,
            &neon_base,
            "neon-secret",
            "demo-app",
            "aws-eu-central-1",
            None,
        )
        .await
        .unwrap();
        assert_eq!(nid, "neon-proj-123");
        assert!(pooled.contains("-pooler.neon.tech"));
        assert!(direct.contains("ep-1.neon.tech"));

        let mut envs = HashMap::new();
        envs.insert("DATABASE_URL".to_string(), pooled);
        envs.insert("NEXTAUTH_SECRET".to_string(), "sec".to_string());

        let (vpid, vpname) = vercel_upsert_project_and_envs_at(
            &client,
            &vercel_base,
            "vercel-secret",
            "demo-app",
            "user/demo-app",
            None,
            &envs,
        )
        .await
        .unwrap();
        assert_eq!(vpid, "prj_abc123");
        assert_eq!(vpname, "demo-app");

        let (verified, dns) = vercel_attach_domain_at(
            &client,
            &vercel_base,
            "vercel-secret",
            &vpid,
            "app.demo.io",
            None,
        )
        .await
        .unwrap();
        assert!(!verified);
        assert_eq!(dns[0].record_type, "CNAME");
        assert_eq!(dns[1].record_type, "TXT");
    }

    #[test]
    fn test_ensure_vercel_prisma_readiness_injects_direct_url_and_scripts() {
        let dir = std::env::temp_dir().join(format!("axiom-prisma-ready-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("prisma")).unwrap();

        // Multi-line PostgreSQL schema without directUrl
        let schema_multi = concat!(
            "datasource db {\n",
            "  provider = \"postgresql\"\n",
            "  url      = env(\"DATABASE_URL\")\n",
            "}\n"
        );
        fs::write(dir.join("prisma/schema.prisma"), schema_multi).unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"demo","scripts":{"build":"next build"}}"#,
        )
        .unwrap();

        let notes = ensure_vercel_prisma_readiness(&dir, true);
        assert_eq!(notes.len(), 2, "expected directUrl + package.json notes, got: {:?}", notes);

        let updated_schema = fs::read_to_string(dir.join("prisma/schema.prisma")).unwrap();
        assert!(updated_schema.contains("directUrl = env(\"DIRECT_URL\")"));

        let pkg: Value = serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap()).unwrap();
        assert_eq!(pkg["scripts"]["postinstall"].as_str(), Some("prisma generate"));
        assert_eq!(
            pkg["scripts"]["build"].as_str(),
            Some("node scripts/axon-prisma-build.cjs && next build")
        );

        // Idempotent second run
        let notes2 = ensure_vercel_prisma_readiness(&dir, true);
        assert!(notes2.is_empty(), "expected idempotent second run, got: {:?}", notes2);

        // Single-line PostgreSQL schema
        fs::write(
            dir.join("prisma/schema.prisma"),
            "datasource db { provider = \"postgresql\" url = env(\"DATABASE_URL\") }\n",
        )
        .unwrap();
        let notes3 = ensure_vercel_prisma_readiness(&dir, true);
        assert!(!notes3.is_empty());
        let updated_single = fs::read_to_string(dir.join("prisma/schema.prisma")).unwrap();
        assert!(updated_single.contains("directUrl = env(\"DIRECT_URL\") }"));

        // SQLite schema stays untouched when directUrl is missing
        fs::write(
            dir.join("prisma/schema.prisma"),
            "datasource db {\n  provider = \"sqlite\"\n  url      = env(\"DATABASE_URL\")\n}\n",
        )
        .unwrap();
        let notes4 = ensure_vercel_prisma_readiness(&dir, true);
        assert!(notes4.is_empty());
        let sqlite_schema = fs::read_to_string(dir.join("prisma/schema.prisma")).unwrap();
        assert!(!sqlite_schema.contains("directUrl"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_resolve_prisma_sync_args_prefers_migrations_and_guards_data_loss() {
        let dir = std::env::temp_dir().join(format!("axiom-prisma-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("prisma/migrations")).unwrap();

        // Empty migrations dir: safe db push on existing DB (no --accept-data-loss)
        assert_eq!(
            resolve_prisma_sync_args(&dir, false, false),
            vec!["--no-install", "prisma", "db", "push", "--skip-generate"]
        );

        // Fresh DB allows --accept-data-loss
        assert_eq!(
            resolve_prisma_sync_args(&dir, true, false),
            vec!["--no-install", "prisma", "db", "push", "--skip-generate", "--accept-data-loss"]
        );

        // Explicit opt-in allows --accept-data-loss
        assert_eq!(
            resolve_prisma_sync_args(&dir, false, true),
            vec!["--no-install", "prisma", "db", "push", "--skip-generate", "--accept-data-loss"]
        );

        // Migration subdirectory switches to prisma migrate deploy
        fs::create_dir_all(dir.join("prisma/migrations/20261221_init")).unwrap();
        assert_eq!(
            resolve_prisma_sync_args(&dir, true, true),
            vec!["--no-install", "prisma", "migrate", "deploy"]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_build_vercel_deployment_payload_includes_repo_id() {
        let with_id = build_vercel_deployment_payload("svetnege-rs", "prj_123", "axon-forge/svetnege-rs", Some(123456789));
        assert_eq!(with_id["name"], "svetnege-rs");
        assert_eq!(with_id["project"], "prj_123");
        assert_eq!(with_id["target"], "production");
        assert_eq!(with_id["gitSource"]["type"], "github");
        assert_eq!(with_id["gitSource"]["repoId"], 123456789);
        assert_eq!(with_id["gitSource"]["ref"], "main");
        assert!(with_id["gitSource"].get("repo").is_none());

        let fallback = build_vercel_deployment_payload("svetnege-rs", "prj_123", "axon-forge/svetnege-rs", None);
        assert_eq!(fallback["gitSource"]["type"], "github");
        assert_eq!(fallback["gitSource"]["org"], "axon-forge");
        assert_eq!(fallback["gitSource"]["repo"], "svetnege-rs");
        assert_eq!(fallback["gitSource"]["ref"], "main");
        assert!(fallback["gitSource"].get("repoId").is_none());
    }

    #[tokio::test]
    async fn test_run_post_deploy_health_check_at_mock_server() {
        let client = reqwest::Client::new();

        let ok_base = spawn_mock_http(vec![(
            200,
            r#"{"ok":true,"db":"connected","message":"App and database are healthy"}"#.to_string(),
        )])
        .await;
        let ok_res = run_post_deploy_health_check_at(&client, &ok_base, true, 1).await;
        assert!(ok_res.checked && ok_res.ok);
        assert_eq!(ok_res.db_status, "connected");
        assert_eq!(ok_res.http_status, Some(200));

        let nodb_base = spawn_mock_http(vec![(
            200,
            r#"{"ok":true,"db":"not_configured","message":"DATABASE_URL is not configured"}"#.to_string(),
        )])
        .await;
        let nodb_res = run_post_deploy_health_check_at(&client, &nodb_base, true, 1).await;
        assert!(nodb_res.checked && nodb_res.ok);
        assert_eq!(nodb_res.db_status, "not_configured");

        let err_base = spawn_mock_http(vec![(
            503,
            r#"{"ok":false,"db":"error","message":"Connection refused"}"#.to_string(),
        )])
        .await;
        let err_res = run_post_deploy_health_check_at(&client, &err_base, true, 1).await;
        assert!(err_res.checked && !err_res.ok);
        assert_eq!(err_res.db_status, "error");
        assert_eq!(err_res.http_status, Some(503));
        assert!(err_res.message.contains("Connection refused"));
    }

    #[test]
    fn test_resolve_github_commit_identity() {
        let (n1, e1) = resolve_github_commit_identity(
            &json!({ "id": 42, "name": "Stefan Vasic", "email": "stefan@example.com" }),
            "StefanVasic123",
        );
        assert_eq!(n1, "Stefan Vasic");
        assert_eq!(e1, "stefan@example.com");

        let (n2, e2) = resolve_github_commit_identity(
            &json!({ "id": 42, "name": "", "email": null }),
            "StefanVasic123",
        );
        assert_eq!(n2, "StefanVasic123");
        assert_eq!(e2, "42+StefanVasic123@users.noreply.github.com");

        let (n3, e3) = resolve_github_commit_identity(
            &json!({ "email": "axon-forge@localhost" }),
            "StefanVasic123",
        );
        assert_eq!(n3, "StefanVasic123");
        assert_eq!(e3, "StefanVasic123@users.noreply.github.com");
        assert!(!e3.ends_with("@localhost"));
    }
}
