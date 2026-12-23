//! Super-Admin Business OS Generator (Sprint 1: Telemetry Core, Provider-Aware $0 Geo,
//! Prisma Models, Admin APIs & 1-Click Retrofit).
//!
//! - Enabled by default for ALL new Web projects (opt-out via `manifest.superAdminOs: false`).
//! - Zero Edge Middleware invocations: lightweight client `sendBeacon` posts to Node.js API routes.
//! - Provider-Aware $0 Geo Resolver: Vercel -> Cloudflare -> AWS CloudFront -> Fly.io -> VPS headers -> IANA Timezone fallback.
//! - Privacy-first: SHA-256 daily-salted session hash, zero raw IP addresses stored.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::project::get_project_path;

pub const CONFIG_REL_PATH: &str = ".axiom/super_admin_os.json";
pub const CORE_FILES: &[&str] = &[
    "src/lib/analytics-geo.ts",
    "src/lib/admin-guard.ts",
    "src/components/AnalyticsBeacon.tsx",
    "src/app/api/analytics/collect/route.ts",
    "src/app/api/admin/overview/route.ts",
    "src/app/api/admin/flags/route.ts",
    "src/components/admin/GeoGlobeMap.tsx",
    "src/components/admin/SuperAdminDashboard.tsx",
    "src/app/admin/business-os/page.tsx",
    "src/app/api/admin/users/route.ts",
    "src/app/api/admin/operations/route.ts",
    "src/app/api/admin/export/route.ts",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperAdminOsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub include_globe: bool,
    #[serde(default = "default_retention_days")]
    pub retention_days: u32,
}

fn default_true() -> bool {
    true
}

fn default_retention_days() -> u32 {
    90
}

impl Default for SuperAdminOsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            include_globe: true,
            retention_days: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperAdminOsStatus {
    pub installed: bool,
    pub is_web_project: bool,
    pub has_prisma: bool,
    pub has_cobe_dep: bool,
    pub files_present: Vec<String>,
    pub files_missing: Vec<String>,
    pub detected_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperAdminOsInstallResult {
    pub success: bool,
    pub files_written: Vec<String>,
    pub schema_updated: bool,
    pub layout_patched: bool,
    pub package_json_updated: bool,
    pub notes: Vec<String>,
}

fn is_web_project_dir(proj_dir: &Path) -> bool {
    if crate::templates_tauri::is_tauri_project_dir(proj_dir) {
        return false;
    }
    if crate::templates_expo::is_expo_project_dir(proj_dir) {
        return false;
    }
    if crate::publish_desktop::detect_desktop_kind(proj_dir).is_some() {
        return false;
    }
    proj_dir.join("package.json").is_file()
        && (proj_dir.join("src/app").is_dir()
            || proj_dir.join("app").is_dir()
            || proj_dir.join("next.config.mjs").is_file()
            || proj_dir.join("next.config.js").is_file()
            || proj_dir.join("next.config.ts").is_file())
}

/// Resolves and persists `.axiom/super_admin_os.json`.
/// Defaults to `enabled: true` for ALL web projects unless explicitly disabled in manifest.
pub fn resolve_and_save_super_admin_os(
    proj_dir: &Path,
    manifest: &Value,
    resolved_platform: &str,
) -> SuperAdminOsConfig {
    let is_web = resolved_platform.eq_ignore_ascii_case("web");
    let mut cfg = SuperAdminOsConfig {
        enabled: is_web,
        include_globe: true,
        retention_days: 90,
    };

    if is_web {
        let raw_opt = manifest
            .get("superAdminOs")
            .or_else(|| manifest.get("softwareSpecs").and_then(|s| s.get("superAdminOs")));
        if let Some(v) = raw_opt {
            if let Some(b) = v.as_bool() {
                cfg.enabled = b;
            } else if let Some(obj) = v.as_object() {
                if let Some(en) = obj.get("enabled").and_then(|x| x.as_bool()) {
                    cfg.enabled = en;
                }
                if let Some(gl) = obj.get("includeGlobe").and_then(|x| x.as_bool()) {
                    cfg.include_globe = gl;
                }
                if let Some(rd) = obj.get("retentionDays").and_then(|x| x.as_u64()) {
                    cfg.retention_days = (rd as u32).clamp(7, 365);
                }
            }
        }
    }

    let _ = fs::create_dir_all(proj_dir.join(".axiom"));
    if let Ok(pretty) = serde_json::to_string_pretty(&cfg) {
        let _ = fs::write(proj_dir.join(CONFIG_REL_PATH), format!("{}\n", pretty));
    }
    cfg
}

pub fn is_super_admin_os_enabled(proj_dir: &Path) -> bool {
    let path = proj_dir.join(CONFIG_REL_PATH);
    let Ok(raw) = fs::read_to_string(&path) else {
        return true;
    };
    serde_json::from_str::<SuperAdminOsConfig>(&raw)
        .map(|c| c.enabled)
        .unwrap_or(true)
}

fn read_prisma_models(proj_dir: &Path) -> Vec<crate::templates::PrismaModel> {
    let schema_path = proj_dir.join("prisma").join("schema.prisma");
    let Ok(src) = fs::read_to_string(schema_path) else {
        return Vec::new();
    };
    crate::templates::parse_prisma_schema(&src).models
}

fn find_model_ci<'a>(
    models: &'a [crate::templates::PrismaModel],
    name: &str,
) -> Option<&'a crate::templates::PrismaModel> {
    models.iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

fn model_has_field(model: &crate::templates::PrismaModel, field: &str) -> bool {
    model.fields.iter().any(|f| f.name == field)
}

fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(f) => f.to_lowercase().collect::<String>() + chars.as_str(),
    }
}

/// Idempotently appends portable admin/analytics models to `prisma/schema.prisma` if absent.
pub fn ensure_prisma_admin_models(proj_dir: &Path) -> Result<bool, String> {
    let schema_path = proj_dir.join("prisma").join("schema.prisma");
    if !schema_path.is_file() {
        return Ok(false);
    }
    let mut src = fs::read_to_string(&schema_path).map_err(|e| e.to_string())?;
    let mut changed = false;

    let definitions: &[(&str, &str)] = &[
        (
            "model AnalyticsEvent {",
            r#"
model AnalyticsEvent {
  id           String   @id @default(cuid())
  eventType    String   @default("pageview")
  path         String   @default("/")
  referrer     String?
  utmSource    String?
  utmMedium    String?
  utmCampaign  String?
  sessionHash  String
  country      String?
  city         String?
  lat          Float?
  lon          Float?
  geoProvider  String?
  device       String?
  browser      String?
  os           String?
  language     String?
  label        String?
  scrollDepth  Int?
  errorMessage String?
  createdAt    DateTime @default(now())

  @@index([createdAt])
  @@index([eventType, createdAt])
  @@index([country])
  @@index([sessionHash])
}
"#,
        ),
        (
            "model FeatureFlag {",
            r#"
model FeatureFlag {
  id          String   @id @default(cuid())
  key         String   @unique
  enabled     Boolean  @default(false)
  description String?
  value       String?
  updatedAt   DateTime @updatedAt
  createdAt   DateTime @default(now())
}
"#,
        ),
        (
            "model AdminAuditLog {",
            r#"
model AdminAuditLog {
  id         String   @id @default(cuid())
  actorEmail String?
  actorRole  String?
  action     String
  targetType String?
  targetId   String?
  details    String?
  createdAt  DateTime @default(now())

  @@index([createdAt])
}
"#,
        ),
        (
            "model SupportInquiry {",
            r#"
model SupportInquiry {
  id        String   @id @default(cuid())
  name      String?
  email     String
  subject   String?
  message   String
  status    String   @default("open")
  createdAt DateTime @default(now())

  @@index([status, createdAt])
}
"#,
        ),
    ];

    for (needle, ddl) in definitions {
        if !src.contains(needle) {
            if !src.ends_with('\n') {
                src.push('\n');
            }
            src.push_str(ddl);
            changed = true;
        }
    }

    if changed {
        fs::write(&schema_path, src).map_err(|e| e.to_string())?;
    }
    Ok(changed)
}

/// Ensures `"cobe": "^0.6.3"` is listed in `package.json` dependencies for the WebGL 3D globe.
pub fn ensure_cobe_dependency(proj_dir: &Path) -> Result<bool, String> {
    let pkg_path = proj_dir.join("package.json");
    if !pkg_path.is_file() {
        return Ok(false);
    }
    let raw = fs::read_to_string(&pkg_path).map_err(|e| e.to_string())?;
    let mut val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid package.json: {}", e))?;
    let mut changed = false;
    if let Some(root) = val.as_object_mut() {
        let deps = root.entry("dependencies".to_string()).or_insert_with(|| json!({}));
        if let Some(d_obj) = deps.as_object_mut() {
            if !d_obj.contains_key("cobe") {
                d_obj.insert("cobe".to_string(), json!("^0.6.3"));
                changed = true;
            }
        }
    }
    if changed {
        let pretty = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
        fs::write(&pkg_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    }
    Ok(changed)
}

/// Idempotently mounts `<AnalyticsBeacon />` in `src/app/layout.tsx` (or `app/layout.tsx`).
pub fn patch_layout_with_analytics_beacon(proj_dir: &Path) -> Result<bool, String> {
    for rel in ["src/app/layout.tsx", "app/layout.tsx"] {
        let layout_path = proj_dir.join(rel);
        if !layout_path.is_file() {
            continue;
        }
        let mut src = fs::read_to_string(&layout_path).map_err(|e| e.to_string())?;
        if src.contains("AnalyticsBeacon") {
            return Ok(false);
        }
        // Inject import line cleanly after the last import
        let import_line = "import AnalyticsBeacon from \"@/components/AnalyticsBeacon\";\n";
        if let Some(pos) = src.rfind("\nimport ") {
            if let Some(nl) = src[pos + 1..].find('\n') {
                let insert_at = pos + 1 + nl + 1;
                src.insert_str(insert_at, import_line);
            } else {
                src.insert_str(0, import_line);
            }
        } else {
            src.insert_str(0, import_line);
        }

        // Mount component right before </body>
        if let Some(body_close) = src.rfind("</body>") {
            src.insert_str(body_close, "        <AnalyticsBeacon />\n      ");
            fs::write(&layout_path, src).map_err(|e| e.to_string())?;
            return Ok(true);
        }
    }
    Ok(false)
}

// ==================== DETERMINISTIC CODE GENERATORS ====================

fn generate_analytics_geo_ts() -> String {
    r#"// Auto-generated by Axiom Forge — Provider-Aware $0 Geo Resolver & Privacy-First Session Hasher.
// Zero Edge Middleware invocations; zero paid GeoIP APIs; zero raw IP addresses persisted.

import crypto from "crypto";

export interface ResolvedGeo {
  provider: string;
  country: string | null;
  city: string | null;
  lat: number | null;
  lon: number | null;
}

const FLY_REGION_COORDS: Record<string, [string, string, number, number]> = {
  fra: ["DE", "Frankfurt", 50.11, 8.68],
  ams: ["NL", "Amsterdam", 52.37, 4.90],
  lhr: ["GB", "London", 51.51, -0.13],
  cdg: ["FR", "Paris", 48.86, 2.35],
  mad: ["ES", "Madrid", 40.42, -3.70],
  arn: ["SE", "Stockholm", 59.33, 18.07],
  waw: ["PL", "Warsaw", 52.23, 21.01],
  otp: ["RO", "Bucharest", 44.43, 26.10],
  iad: ["US", "Ashburn", 39.04, -77.49],
  ewr: ["US", "Newark", 40.74, -74.17],
  ord: ["US", "Chicago", 41.88, -87.63],
  dfw: ["US", "Dallas", 32.78, -96.80],
  lax: ["US", "Los Angeles", 34.05, -118.24],
  sjc: ["US", "San Jose", 37.34, -121.89],
  sea: ["US", "Seattle", 47.61, -122.33],
  yyz: ["CA", "Toronto", 43.65, -79.38],
  gru: ["BR", "Sao Paulo", -23.55, -46.63],
  eze: ["AR", "Buenos Aires", -34.60, -58.38],
  scl: ["CL", "Santiago", -33.45, -70.67],
  sin: ["SG", "Singapore", 1.35, 103.82],
  nrt: ["JP", "Tokyo", 35.68, 139.65],
  hkg: ["HK", "Hong Kong", 22.32, 114.17],
  bom: ["IN", "Mumbai", 19.08, 72.88],
  syd: ["AU", "Sydney", -33.87, 151.21],
  jnb: ["ZA", "Johannesburg", -26.20, 28.05],
};

const TIMEZONE_CENTROIDS: Record<string, [string, string, number, number]> = {
  "Europe/Belgrade": ["RS", "Belgrade", 44.81, 20.46],
  "Europe/Zagreb": ["HR", "Zagreb", 45.81, 15.98],
  "Europe/Sarajevo": ["BA", "Sarajevo", 43.86, 18.41],
  "Europe/Podgorica": ["ME", "Podgorica", 42.44, 19.26],
  "Europe/Skopje": ["MK", "Skopje", 41.99, 21.43],
  "Europe/Ljubljana": ["SI", "Ljubljana", 46.05, 14.51],
  "Europe/Sofia": ["BG", "Sofia", 42.70, 23.32],
  "Europe/Bucharest": ["RO", "Bucharest", 44.43, 26.10],
  "Europe/Budapest": ["HU", "Budapest", 47.50, 19.04],
  "Europe/Vienna": ["AT", "Vienna", 48.21, 16.37],
  "Europe/Berlin": ["DE", "Berlin", 52.52, 13.41],
  "Europe/Munich": ["DE", "Munich", 48.14, 11.58],
  "Europe/Zurich": ["CH", "Zurich", 47.37, 8.54],
  "Europe/Paris": ["FR", "Paris", 48.86, 2.35],
  "Europe/London": ["GB", "London", 51.51, -0.13],
  "Europe/Dublin": ["IE", "Dublin", 53.35, -6.26],
  "Europe/Amsterdam": ["NL", "Amsterdam", 52.37, 4.90],
  "Europe/Brussels": ["BE", "Brussels", 50.85, 4.35],
  "Europe/Madrid": ["ES", "Madrid", 40.42, -3.70],
  "Europe/Lisbon": ["PT", "Lisbon", 38.72, -9.14],
  "Europe/Rome": ["IT", "Rome", 41.90, 12.50],
  "Europe/Prague": ["CZ", "Prague", 50.08, 14.44],
  "Europe/Warsaw": ["PL", "Warsaw", 52.23, 21.01],
  "Europe/Stockholm": ["SE", "Stockholm", 59.33, 18.07],
  "Europe/Oslo": ["NO", "Oslo", 59.91, 10.75],
  "Europe/Copenhagen": ["DK", "Copenhagen", 55.68, 12.57],
  "Europe/Helsinki": ["FI", "Helsinki", 60.17, 24.94],
  "Europe/Athens": ["GR", "Athens", 37.98, 23.73],
  "Europe/Istanbul": ["TR", "Istanbul", 41.01, 28.98],
  "Europe/Kyiv": ["UA", "Kyiv", 50.45, 30.52],
  "Europe/Moscow": ["RU", "Moscow", 55.76, 37.62],
  "America/New_York": ["US", "New York", 40.71, -74.01],
  "America/Chicago": ["US", "Chicago", 41.88, -87.63],
  "America/Denver": ["US", "Denver", 39.74, -104.99],
  "America/Los_Angeles": ["US", "Los Angeles", 34.05, -118.24],
  "America/Phoenix": ["US", "Phoenix", 33.45, -112.07],
  "America/Toronto": ["CA", "Toronto", 43.65, -79.38],
  "America/Vancouver": ["CA", "Vancouver", 49.28, -123.12],
  "America/Mexico_City": ["MX", "Mexico City", 19.43, -99.13],
  "America/Sao_Paulo": ["BR", "Sao Paulo", -23.55, -46.63],
  "America/Argentina/Buenos_Aires": ["AR", "Buenos Aires", -34.60, -58.38],
  "America/Bogota": ["CO", "Bogota", 4.71, -74.07],
  "America/Santiago": ["CL", "Santiago", -33.45, -70.67],
  "Asia/Dubai": ["AE", "Dubai", 25.20, 55.27],
  "Asia/Riyadh": ["SA", "Riyadh", 24.71, 46.68],
  "Asia/Jerusalem": ["IL", "Tel Aviv", 32.09, 34.78],
  "Asia/Kolkata": ["IN", "Mumbai", 19.08, 72.88],
  "Asia/Singapore": ["SG", "Singapore", 1.35, 103.82],
  "Asia/Bangkok": ["TH", "Bangkok", 13.76, 100.50],
  "Asia/Jakarta": ["ID", "Jakarta", -6.21, 106.85],
  "Asia/Hong_Kong": ["HK", "Hong Kong", 22.32, 114.17],
  "Asia/Shanghai": ["CN", "Shanghai", 31.23, 121.47],
  "Asia/Tokyo": ["JP", "Tokyo", 35.68, 139.65],
  "Asia/Seoul": ["KR", "Seoul", 37.57, 126.98],
  "Asia/Manila": ["PH", "Manila", 14.60, 120.98],
  "Australia/Sydney": ["AU", "Sydney", -33.87, 151.21],
  "Australia/Melbourne": ["AU", "Melbourne", -37.81, 144.96],
  "Pacific/Auckland": ["NZ", "Auckland", -36.85, 174.76],
  "Africa/Cairo": ["EG", "Cairo", 30.04, 31.24],
  "Africa/Casablanca": ["MA", "Casablanca", 33.57, -7.59],
  "Africa/Lagos": ["NG", "Lagos", 6.52, 3.38],
  "Africa/Nairobi": ["KE", "Nairobi", -1.29, 36.82],
  "Africa/Johannesburg": ["ZA", "Johannesburg", -26.20, 28.05],
};

function parseCoord(raw: string | null): number | null {
  if (!raw) return null;
  const n = Number(raw);
  return Number.isFinite(n) ? n : null;
}

function safeDecode(raw: string | null): string | null {
  if (!raw) return null;
  try {
    return decodeURIComponent(raw).slice(0, 80);
  } catch {
    return raw.slice(0, 80);
  }
}

export function resolveProviderGeo(headers: Headers, fallbackTimezone?: string): ResolvedGeo {
  // 1. Vercel headers ($0 native on Vercel Node.js API routes)
  const vCountry = headers.get("x-vercel-ip-country");
  if (vCountry) {
    return {
      provider: "vercel",
      country: vCountry.toUpperCase().slice(0, 2),
      city: safeDecode(headers.get("x-vercel-ip-city")),
      lat: parseCoord(headers.get("x-vercel-ip-latitude")),
      lon: parseCoord(headers.get("x-vercel-ip-longitude")),
    };
  }

  // 2. Cloudflare headers (works in front of Hetzner / DO / Vultr / Coolify / AWS / Vercel)
  const cfCountry = headers.get("cf-ipcountry");
  if (cfCountry && cfCountry !== "XX") {
    return {
      provider: "cloudflare",
      country: cfCountry.toUpperCase().slice(0, 2),
      city: safeDecode(headers.get("cf-ipcity")),
      lat: parseCoord(headers.get("cf-iplatitude")),
      lon: parseCoord(headers.get("cf-iplongitude")),
    };
  }

  // 3. AWS CloudFront / ALB viewer headers
  const awsCountry = headers.get("cloudfront-viewer-country");
  if (awsCountry) {
    return {
      provider: "aws_cloudfront",
      country: awsCountry.toUpperCase().slice(0, 2),
      city: safeDecode(headers.get("cloudfront-viewer-city")),
      lat: parseCoord(headers.get("cloudfront-viewer-latitude")),
      lon: parseCoord(headers.get("cloudfront-viewer-longitude")),
    };
  }

  // 4. Fly.io edge region header
  const flyRegion = headers.get("fly-region")?.toLowerCase();
  if (flyRegion && FLY_REGION_COORDS[flyRegion]) {
    const [country, city, lat, lon] = FLY_REGION_COORDS[flyRegion];
    return { provider: "fly", country, city, lat, lon };
  }

  // 5. Self-hosted VPS custom Caddy / Nginx / MaxMind headers
  const customCountry = headers.get("x-geo-country");
  if (customCountry) {
    return {
      provider: "vps_header",
      country: customCountry.toUpperCase().slice(0, 2),
      city: safeDecode(headers.get("x-geo-city")),
      lat: parseCoord(headers.get("x-geo-lat")),
      lon: parseCoord(headers.get("x-geo-lon")),
    };
  }

  // 6. Zero-cost passive IANA timezone centroid fallback
  if (fallbackTimezone && TIMEZONE_CENTROIDS[fallbackTimezone]) {
    const [country, city, lat, lon] = TIMEZONE_CENTROIDS[fallbackTimezone];
    return { provider: "timezone", country, city, lat, lon };
  }

  return { provider: "unknown", country: null, city: null, lat: null, lon: null };
}

export function hashVisitorSession(headers: Headers, clientSeed?: string): string {
  const day = new Date().toISOString().slice(0, 10);
  const ip =
    headers.get("x-forwarded-for")?.split(",")[0]?.trim() ||
    headers.get("x-real-ip")?.trim() ||
    "local";
  const ua = headers.get("user-agent") || "ua";
  const salt = process.env.NEXTAUTH_SECRET || process.env.ADMIN_ACCESS_KEY || "axon-analytics-salt";
  return crypto
    .createHash("sha256")
    .update(`${day}|${salt}|${ip}|${ua}|${clientSeed || ""}`)
    .digest("hex")
    .slice(0, 24);
}

export function parseUserAgent(ua: string): { device: string; browser: string; os: string; isBot: boolean } {
  const low = ua.toLowerCase();
  const isBot = /bot|crawler|spider|preview|lighthouse|headless|pingdom|uptimerobot|curl|wget/.test(low);
  const device = /ipad|tablet/.test(low) ? "tablet" : /mobi|android|iphone|ipod/.test(low) ? "mobile" : "desktop";
  const browser = low.includes("edg/")
    ? "Edge"
    : low.includes("opr/") || low.includes("opera")
    ? "Opera"
    : low.includes("firefox/")
    ? "Firefox"
    : low.includes("chrome/") && !low.includes("edg/")
    ? "Chrome"
    : low.includes("safari/") && !low.includes("chrome/")
    ? "Safari"
    : "Other";
  const os = low.includes("windows")
    ? "Windows"
    : low.includes("android")
    ? "Android"
    : /iphone|ipad|ipod/.test(low)
    ? "iOS"
    : low.includes("mac os")
    ? "macOS"
    : low.includes("linux")
    ? "Linux"
    : "Other";
  return { device, browser, os, isBot };
}
"#
    .to_string()
}

fn generate_admin_guard_ts(has_auth_lib: bool) -> String {
    if has_auth_lib {
        r#"// Auto-generated by Axiom Forge — Super-Admin Authorization Guard.
import { getServerSession } from "next-auth";
import { authOptions } from "@/lib/auth";

export interface AdminActor {
  authorized: boolean;
  email: string | null;
  role: string | null;
  via: string;
}

function readCookie(request: Request, name: string): string | null {
  const cookie = request.headers.get("cookie") || "";
  for (const part of cookie.split(";")) {
    const [k, ...rest] = part.trim().split("=");
    if (k === name) return decodeURIComponent(rest.join("="));
  }
  return null;
}

export async function requireSuperAdmin(request: Request): Promise<AdminActor> {
  // 1. Optional machine/founder access key (useful for initial bootstrap or non-NextAuth access)
  const expectedKey = process.env.ADMIN_ACCESS_KEY;
  if (expectedKey && expectedKey.length >= 8) {
    const headerKey = request.headers.get("x-admin-access-key") || readCookie(request, "axon_admin_key");
    if (headerKey === expectedKey) {
      return { authorized: true, email: process.env.SUPER_ADMIN_EMAIL || "key-admin", role: "SUPER_ADMIN", via: "access_key" };
    }
  }

  // 2. NextAuth session verification
  try {
    const session = (await getServerSession(authOptions)) as {
      user?: { email?: string | null; role?: string | null };
    } | null;
    const email = session?.user?.email || null;
    const role = (session?.user?.role || "").toUpperCase();
    const superEmail = (process.env.SUPER_ADMIN_EMAIL || "").trim().toLowerCase();

    if (email && (role === "SUPER_ADMIN" || role === "ADMIN" || (superEmail && email.toLowerCase() === superEmail))) {
      return { authorized: true, email, role: role || "SUPER_ADMIN", via: "session" };
    }
  } catch {
    // Fall through to dev check below
  }

  // 3. Local development convenience (strictly disabled in production)
  if (process.env.NODE_ENV !== "production") {
    return { authorized: true, email: "local-dev@localhost", role: "SUPER_ADMIN", via: "dev_mode" };
  }

  return { authorized: false, email: null, role: null, via: "denied" };
}
"#
        .to_string()
    } else {
        r#"// Auto-generated by Axiom Forge — Super-Admin Authorization Guard (No NextAuth mode).
export interface AdminActor {
  authorized: boolean;
  email: string | null;
  role: string | null;
  via: string;
}

function readCookie(request: Request, name: string): string | null {
  const cookie = request.headers.get("cookie") || "";
  for (const part of cookie.split(";")) {
    const [k, ...rest] = part.trim().split("=");
    if (k === name) return decodeURIComponent(rest.join("="));
  }
  return null;
}

export async function requireSuperAdmin(request: Request): Promise<AdminActor> {
  const expectedKey = process.env.ADMIN_ACCESS_KEY;
  if (expectedKey && expectedKey.length >= 8) {
    const headerKey = request.headers.get("x-admin-access-key") || readCookie(request, "axon_admin_key");
    if (headerKey === expectedKey) {
      return { authorized: true, email: process.env.SUPER_ADMIN_EMAIL || "key-admin", role: "SUPER_ADMIN", via: "access_key" };
    }
  }
  if (process.env.NODE_ENV !== "production") {
    return { authorized: true, email: "local-dev@localhost", role: "SUPER_ADMIN", via: "dev_mode" };
  }
  return { authorized: false, email: null, role: null, via: "denied" };
}
"#
        .to_string()
    }
}

fn generate_analytics_beacon_tsx() -> String {
    r#""use client";

import { useEffect, useRef, useState } from "react";
import { usePathname } from "next/navigation";

function sendEvent(payload: Record<string, unknown>) {
  try {
    const body = JSON.stringify(payload);
    if (typeof navigator !== "undefined" && typeof navigator.sendBeacon === "function") {
      const blob = new Blob([body], { type: "application/json" });
      if (navigator.sendBeacon("/api/analytics/collect", blob)) return;
    }
    fetch("/api/analytics/collect", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body,
      keepalive: true,
    }).catch(() => {});
  } catch {
    // Non-blocking analytics
  }
}

function getClientSeed(): string {
  try {
    const k = "axon_cid";
    let cid = sessionStorage.getItem(k);
    if (!cid) {
      cid = Math.random().toString(36).slice(2) + Date.now().toString(36);
      sessionStorage.setItem(k, cid);
    }
    return cid;
  } catch {
    return "anon";
  }
}

export default function AnalyticsBeacon() {
  const pathname = usePathname() || "/";
  const maxScrollRef = useRef(0);
  const [bannerText, setBannerText] = useState<string | null>(null);
  const [bannerDismissed, setBannerDismissed] = useState(false);

  // Pageview tracking (skips /admin routes to keep metrics clean)
  useEffect(() => {
    if (pathname.startsWith("/admin")) return;
    maxScrollRef.current = 0;
    const params = typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
    const tz =
      typeof Intl !== "undefined" ? Intl.DateTimeFormat().resolvedOptions().timeZone || "" : "";

    sendEvent({
      eventType: "pageview",
      path: pathname,
      referrer: typeof document !== "undefined" ? document.referrer || null : null,
      utmSource: params?.get("utm_source") || null,
      utmMedium: params?.get("utm_medium") || null,
      utmCampaign: params?.get("utm_campaign") || null,
      timezone: tz,
      language: typeof navigator !== "undefined" ? navigator.language || null : null,
      clientSeed: getClientSeed(),
    });
  }, [pathname]);

  // Scroll depth + [data-track] click delegation + runtime error capture
  useEffect(() => {
    if (pathname.startsWith("/admin")) return;
    const cid = getClientSeed();
    const tz =
      typeof Intl !== "undefined" ? Intl.DateTimeFormat().resolvedOptions().timeZone || "" : "";

    const onScroll = () => {
      const h = document.documentElement.scrollHeight - window.innerHeight;
      if (h <= 0) return;
      const pct = Math.min(100, Math.round((window.scrollY / h) * 100));
      if (pct > maxScrollRef.current) maxScrollRef.current = pct;
    };

    const onVisibility = () => {
      if (document.visibilityState === "hidden" && maxScrollRef.current >= 25) {
        const bucket = Math.floor(maxScrollRef.current / 25) * 25;
        sendEvent({
          eventType: "scroll",
          path: pathname,
          scrollDepth: bucket,
          timezone: tz,
          clientSeed: cid,
        });
      }
    };

    const onClick = (ev: MouseEvent) => {
      const el = (ev.target as HTMLElement | null)?.closest?.("[data-track]") as HTMLElement | null;
      if (!el) return;
      const label = el.getAttribute("data-track") || el.textContent?.trim().slice(0, 60) || "cta";
      sendEvent({
        eventType: "click",
        path: pathname,
        label,
        timezone: tz,
        clientSeed: cid,
      });
    };

    const onError = (ev: ErrorEvent) => {
      sendEvent({
        eventType: "error",
        path: pathname,
        errorMessage: (ev.message || "Runtime error").slice(0, 240),
        timezone: tz,
        clientSeed: cid,
      });
    };

    window.addEventListener("scroll", onScroll, { passive: true });
    document.addEventListener("visibilitychange", onVisibility);
    document.addEventListener("click", onClick);
    window.addEventListener("error", onError);
    return () => {
      window.removeEventListener("scroll", onScroll);
      document.removeEventListener("visibilitychange", onVisibility);
      document.removeEventListener("click", onClick);
      window.removeEventListener("error", onError);
    };
  }, [pathname]);

  // Lightweight public announcement banner check
  useEffect(() => {
    if (pathname.startsWith("/admin")) return;
    fetch("/api/admin/flags?public=1")
      .then((r) => (r.ok ? r.json() : null))
      .then((data) => {
        if (data?.global_banner_enabled && data?.global_banner_text) {
          setBannerText(String(data.global_banner_text));
        }
      })
      .catch(() => {});
  }, [pathname]);

  if (!bannerText || bannerDismissed || pathname.startsWith("/admin")) return null;

  return (
    <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-50 max-w-xl w-[calc(100%-2rem)] px-4 py-2.5 rounded-xl bg-slate-900/95 text-white border border-indigo-500/40 shadow-xl backdrop-blur flex items-center justify-between gap-3 text-xs">
      <span>{bannerText}</span>
      <button
        type="button"
        onClick={() => setBannerDismissed(true)}
        className="text-slate-400 hover:text-white shrink-0 font-semibold"
        aria-label="Dismiss announcement"
      >
        ✕
      </button>
    </div>
  );
}
"#
    .to_string()
}

fn generate_collect_route_ts(has_prisma: bool) -> String {
    if has_prisma {
        r#"// Auto-generated by Axiom Forge — Zero-Edge Node.js Analytics Collector (Prisma DB).
import { NextResponse } from "next/server";
import { prisma } from "@/lib/prisma";
import { hashVisitorSession, parseUserAgent, resolveProviderGeo } from "@/lib/analytics-geo";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const rateMap = new Map<string, { count: number; resetAt: number }>();

function allowRate(key: string): boolean {
  const now = Date.now();
  const entry = rateMap.get(key);
  if (!entry || entry.resetAt < now) {
    rateMap.set(key, { count: 1, resetAt: now + 60_000 });
    if (rateMap.size > 5000) rateMap.clear();
    return true;
  }
  if (entry.count >= 60) return false;
  entry.count += 1;
  return true;
}

export async function POST(request: Request) {
  try {
    const ua = request.headers.get("user-agent") || "";
    const parsedUa = parseUserAgent(ua);
    if (parsedUa.isBot) {
      return NextResponse.json({ ok: true, ignored: "bot" });
    }

    const body = (await request.json().catch(() => null)) as Record<string, unknown> | null;
    if (!body) {
      return NextResponse.json({ ok: false }, { status: 400 });
    }

    const sessionHash = hashVisitorSession(request.headers, typeof body.clientSeed === "string" ? body.clientSeed : undefined);
    if (!allowRate(sessionHash)) {
      return NextResponse.json({ ok: true, ignored: "rate_limit" });
    }

    const geo = resolveProviderGeo(
      request.headers,
      typeof body.timezone === "string" ? body.timezone : undefined
    );

    const eventType = String(body.eventType || "pageview").slice(0, 32);
    const path = String(body.path || "/").slice(0, 240);

    await prisma.analyticsEvent.create({
      data: {
        eventType,
        path,
        referrer: typeof body.referrer === "string" ? body.referrer.slice(0, 240) : null,
        utmSource: typeof body.utmSource === "string" ? body.utmSource.slice(0, 80) : null,
        utmMedium: typeof body.utmMedium === "string" ? body.utmMedium.slice(0, 80) : null,
        utmCampaign: typeof body.utmCampaign === "string" ? body.utmCampaign.slice(0, 120) : null,
        sessionHash,
        country: geo.country,
        city: geo.city,
        lat: geo.lat,
        lon: geo.lon,
        geoProvider: geo.provider,
        device: parsedUa.device,
        browser: parsedUa.browser,
        os: parsedUa.os,
        language: typeof body.language === "string" ? body.language.slice(0, 24) : null,
        label: typeof body.label === "string" ? body.label.slice(0, 80) : null,
        scrollDepth: typeof body.scrollDepth === "number" ? Math.min(100, Math.max(0, Math.round(body.scrollDepth))) : null,
        errorMessage: typeof body.errorMessage === "string" ? body.errorMessage.slice(0, 240) : null,
      },
    });

    // Probabilistic auto-retention cleanup (1 in 200 writes purges events older than 90 days)
    if (Math.random() < 0.005) {
      const cutoff = new Date(Date.now() - 90 * 24 * 60 * 60 * 1000);
      prisma.analyticsEvent.deleteMany({ where: { createdAt: { lt: cutoff } } }).catch(() => {});
    }

    return NextResponse.json({ ok: true });
  } catch {
    return NextResponse.json({ ok: false }, { status: 200 });
  }
}
"#
        .to_string()
    } else {
        r#"// Auto-generated by Axiom Forge — Zero-Edge Node.js Analytics Collector (File fallback, no Prisma).
import { NextResponse } from "next/server";
import fs from "fs";
import path from "path";
import { hashVisitorSession, parseUserAgent, resolveProviderGeo } from "@/lib/analytics-geo";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const LOG_PATH = path.join(process.cwd(), ".axiom-analytics.ndjson");

export async function POST(request: Request) {
  try {
    const parsedUa = parseUserAgent(request.headers.get("user-agent") || "");
    if (parsedUa.isBot) return NextResponse.json({ ok: true, ignored: "bot" });
    const body = (await request.json().catch(() => null)) as Record<string, unknown> | null;
    if (!body) return NextResponse.json({ ok: false }, { status: 400 });

    const sessionHash = hashVisitorSession(request.headers, typeof body.clientSeed === "string" ? body.clientSeed : undefined);
    const geo = resolveProviderGeo(request.headers, typeof body.timezone === "string" ? body.timezone : undefined);

    const record = {
      eventType: String(body.eventType || "pageview").slice(0, 32),
      path: String(body.path || "/").slice(0, 240),
      referrer: typeof body.referrer === "string" ? body.referrer.slice(0, 240) : null,
      utmSource: typeof body.utmSource === "string" ? body.utmSource.slice(0, 80) : null,
      utmCampaign: typeof body.utmCampaign === "string" ? body.utmCampaign.slice(0, 120) : null,
      sessionHash,
      country: geo.country,
      city: geo.city,
      lat: geo.lat,
      lon: geo.lon,
      geoProvider: geo.provider,
      device: parsedUa.device,
      browser: parsedUa.browser,
      label: typeof body.label === "string" ? body.label.slice(0, 80) : null,
      scrollDepth: typeof body.scrollDepth === "number" ? Math.round(body.scrollDepth) : null,
      errorMessage: typeof body.errorMessage === "string" ? body.errorMessage.slice(0, 240) : null,
      createdAt: new Date().toISOString(),
    };

    fs.appendFileSync(LOG_PATH, JSON.stringify(record) + "\n", "utf8");
    return NextResponse.json({ ok: true });
  } catch {
    return NextResponse.json({ ok: false }, { status: 200 });
  }
}
"#
        .to_string()
    }
}

fn generate_overview_route_ts(proj_dir: &Path, has_prisma: bool, has_auth_lib: bool) -> String {
    if !has_prisma {
        return r#"// Auto-generated by Axiom Forge — Super-Admin Business OS Overview API (No-Prisma fallback).
import { NextResponse } from "next/server";
import fs from "fs";
import path from "path";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const LOG_PATH = path.join(process.cwd(), ".axiom-analytics.ndjson");

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized — SUPER_ADMIN required" }, { status: 401 });
  }
  const url = new URL(request.url);
  const rangeParam = url.searchParams.get("range") || "30d";
  const days = rangeParam === "7d" ? 7 : rangeParam === "90d" ? 90 : 30;
  const cutoff = Date.now() - days * 86_400_000;
  const liveCutoff = Date.now() - 5 * 60_000;

  const events: Array<Record<string, unknown>> = [];
  if (fs.existsSync(LOG_PATH)) {
    const lines = fs.readFileSync(LOG_PATH, "utf8").split("\n").filter(Boolean).slice(-5000);
    for (const line of lines) {
      try {
        const obj = JSON.parse(line);
        if (new Date(String(obj.createdAt)).getTime() >= cutoff) events.push(obj);
      } catch {}
    }
  }

  const pageviews = events.filter((e) => e.eventType === "pageview");
  const sessions = new Set(pageviews.map((e) => String(e.sessionHash || "")));
  const liveSessions = new Set(
    pageviews.filter((e) => new Date(String(e.createdAt)).getTime() >= liveCutoff).map((e) => String(e.sessionHash || ""))
  );
  const geoMap = new Map<string, { country: string; city: string; lat: number; lon: number; count: number; live: boolean }>();
  const pageMap = new Map<string, number>();
  const refMap = new Map<string, number>();
  const utmMap = new Map<string, number>();
  const deviceMap = new Map<string, number>();
  const dailyMap = new Map<string, { views: number; sessions: Set<string> }>();
  const clickMap = new Map<string, number>();

  for (const e of events) {
    if (e.eventType === "click" && e.label) {
      const k = String(e.label);
      clickMap.set(k, (clickMap.get(k) || 0) + 1);
    }
    if (e.eventType !== "pageview") continue;
    const day = String(e.createdAt).slice(0, 10);
    const d = dailyMap.get(day) || { views: 0, sessions: new Set<string>() };
    d.views += 1;
    d.sessions.add(String(e.sessionHash || ""));
    dailyMap.set(day, d);
    const p = String(e.path || "/");
    pageMap.set(p, (pageMap.get(p) || 0) + 1);
    const dev = String(e.device || "desktop");
    deviceMap.set(dev, (deviceMap.get(dev) || 0) + 1);
    if (e.referrer) {
      try {
        const host = new URL(String(e.referrer)).hostname;
        refMap.set(host, (refMap.get(host) || 0) + 1);
      } catch {}
    } else {
      refMap.set("Direct", (refMap.get("Direct") || 0) + 1);
    }
    if (e.utmSource || e.utmCampaign) {
      const k = `${e.utmSource || "unknown"} / ${e.utmCampaign || "-"}`;
      utmMap.set(k, (utmMap.get(k) || 0) + 1);
    }
    if (e.country && typeof e.lat === "number" && typeof e.lon === "number") {
      const gKey = `${e.country}:${e.city || ""}`;
      const cur = geoMap.get(gKey) || { country: String(e.country), city: String(e.city || e.country), lat: e.lat, lon: e.lon, count: 0, live: false };
      cur.count += 1;
      if (new Date(String(e.createdAt)).getTime() >= liveCutoff) cur.live = true;
      geoMap.set(gKey, cur);
    }
  }

  return NextResponse.json({
    meta: { range: rangeParam, hasPrisma: false, hasAuth: false, actor: actor.email, generatedAt: new Date().toISOString() },
    traffic: {
      totalViews: pageviews.length,
      uniqueSessions: sessions.size,
      liveVisitors5m: liveSessions.size,
      bounceRate: 0,
      avgScrollDepth: 0,
      dailySeries: Array.from(dailyMap.entries()).sort().map(([date, v]) => ({ date, views: v.views, unique: v.sessions.size })),
    },
    geoPoints: Array.from(geoMap.values()).sort((a, b) => b.count - a.count),
    referrers: Array.from(refMap.entries()).map(([source, count]) => ({ source, count })).sort((a, b) => b.count - a.count).slice(0, 10),
    utmCampaigns: Array.from(utmMap.entries()).map(([campaign, count]) => ({ campaign, count })).sort((a, b) => b.count - a.count).slice(0, 10),
    funnel: [{ step: "Visits", count: sessions.size }, { step: "CTA Clicks", count: Array.from(clickMap.values()).reduce((a, b) => a + b, 0) }],
    topPages: Array.from(pageMap.entries()).map(([path, views]) => ({ path, views })).sort((a, b) => b.views - a.views).slice(0, 10),
    topClicks: Array.from(clickMap.entries()).map(([label, count]) => ({ label, count })).sort((a, b) => b.count - a.count).slice(0, 10),
    devices: Array.from(deviceMap.entries()).map(([name, count]) => ({ name, count })),
    tiers: [],
    revenue: { mrrUsd: 0, arrUsd: 0, arpuUsd: 0, totalUsers: 0 },
    systemHealth: { errors24h: events.filter((e) => e.eventType === "error").length, modelCounts: [], recentErrors: events.filter((e) => e.eventType === "error").slice(-10) },
  });
}
"#
        .to_string();
    }

    let models = read_prisma_models(proj_dir);
    let user_model = find_model_ci(&models, "User");
    let total_users_expr = if let Some(um) = user_model {
        let accessor = lower_first(&um.name);
        format!("await prisma.{}.count()", accessor)
    } else {
        "0".to_string()
    };

    // Detect tier/plan grouping on User or Salon or Subscription
    let mut tier_snippet = "const tiers: Array<{ name: string; count: number }> = [];".to_string();
    for candidate in ["Subscription", "Salon", "Workspace", "User"] {
        if let Some(m) = find_model_ci(&models, candidate) {
            let tier_field = ["plan", "tier", "planTier", "subscriptionTier", "role"]
                .iter()
                .find(|f| model_has_field(m, f));
            if let Some(tf) = tier_field {
                let accessor = lower_first(&m.name);
                tier_snippet = format!(
                    "let tiers: Array<{{ name: string; count: number }}> = [];\n  try {{\n    const rows = await prisma.{}.findMany({{ select: {{ {}: true }} }});\n    const map = new Map<string, number>();\n    for (const r of rows) {{\n      const k = String((r as Record<string, unknown>).{} || 'FREE');\n      map.set(k, (map.get(k) || 0) + 1);\n    }}\n    tiers = Array.from(map.entries()).map(([name, count]) => ({{ name, count }})).sort((a, b) => b.count - a.count);\n  }} catch {{}}",
                    accessor, tf, tf
                );
                break;
            }
        }
    }

    // Build safe model count checks for up to 12 discovered models
    let mut model_count_lines = Vec::new();
    for m in models.iter().take(12) {
        let accessor = lower_first(&m.name);
        model_count_lines.push(format!(
            "  try {{ modelCounts.push({{ model: '{}', count: await prisma.{}.count() }}); }} catch {{}}",
            m.name, accessor
        ));
    }
    let model_counts_code = model_count_lines.join("\n");

    format!(
        r#"// Auto-generated by Axiom Forge — Super-Admin Business OS Overview API.
import {{ NextResponse }} from "next/server";
import {{ prisma }} from "@/lib/prisma";
import {{ requireSuperAdmin }} from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {{
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {{
    return NextResponse.json({{ error: "Unauthorized — SUPER_ADMIN required" }}, {{ status: 401 }});
  }}

  const url = new URL(request.url);
  const rangeParam = url.searchParams.get("range") || "30d";
  const days = rangeParam === "7d" ? 7 : rangeParam === "90d" ? 90 : 30;
  const since = new Date(Date.now() - days * 86_400_000);
  const liveSince = new Date(Date.now() - 5 * 60_000);
  const errorsSince = new Date(Date.now() - 86_400_000);

  let events: Array<{{
    eventType: string;
    path: string;
    referrer: string | null;
    utmSource: string | null;
    utmCampaign: string | null;
    sessionHash: string;
    country: string | null;
    city: string | null;
    lat: number | null;
    lon: number | null;
    geoProvider: string | null;
    device: string | null;
    browser: string | null;
    label: string | null;
    scrollDepth: number | null;
    errorMessage: string | null;
    createdAt: Date;
  }}> = [];

  try {{
    events = await prisma.analyticsEvent.findMany({{
      where: {{ createdAt: {{ gte: since }} }},
      orderBy: {{ createdAt: "desc" }},
      take: 10000,
    }});
  }} catch {{
    events = [];
  }}

  let totalUsers = 0;
  try {{
    totalUsers = {total_users_expr};
  }} catch {{}}

  {tier_snippet}

  const modelCounts: Array<{{ model: string; count: number }}> = [];
{model_counts_code}

  const pageviews = events.filter((e) => e.eventType === "pageview");
  const sessionCounts = new Map<string, number>();
  const liveSessions = new Set<string>();
  const dailyMap = new Map<string, {{ views: number; sessions: Set<string> }}>();
  const geoMap = new Map<string, {{ country: string; city: string; lat: number; lon: number; count: number; live: boolean; provider: string }}>();
  const refMap = new Map<string, number>();
  const utmMap = new Map<string, number>();
  const pageMap = new Map<string, number>();
  const clickMap = new Map<string, number>();
  const deviceMap = new Map<string, number>();
  const browserMap = new Map<string, number>();
  let scrollSum = 0;
  let scrollN = 0;

  for (const e of events) {{
    if (e.eventType === "click" && e.label) {{
      clickMap.set(e.label, (clickMap.get(e.label) || 0) + 1);
    }}
    if (e.eventType === "scroll" && typeof e.scrollDepth === "number") {{
      scrollSum += e.scrollDepth;
      scrollN += 1;
    }}
    if (e.eventType !== "pageview") continue;

    sessionCounts.set(e.sessionHash, (sessionCounts.get(e.sessionHash) || 0) + 1);
    if (e.createdAt >= liveSince) liveSessions.add(e.sessionHash);

    const day = e.createdAt.toISOString().slice(0, 10);
    const d = dailyMap.get(day) || {{ views: 0, sessions: new Set<string>() }};
    d.views += 1;
    d.sessions.add(e.sessionHash);
    dailyMap.set(day, d);

    pageMap.set(e.path, (pageMap.get(e.path) || 0) + 1);
    const dev = e.device || "desktop";
    deviceMap.set(dev, (deviceMap.get(dev) || 0) + 1);
    const br = e.browser || "Other";
    browserMap.set(br, (browserMap.get(br) || 0) + 1);

    if (e.referrer) {{
      try {{
        const host = new URL(e.referrer).hostname;
        refMap.set(host, (refMap.get(host) || 0) + 1);
      }} catch {{
        refMap.set("Direct", (refMap.get("Direct") || 0) + 1);
      }}
    }} else {{
      refMap.set("Direct", (refMap.get("Direct") || 0) + 1);
    }}

    if (e.utmSource || e.utmCampaign) {{
      const k = `${{e.utmSource || "direct"}} / ${{e.utmCampaign || "-"}}`;
      utmMap.set(k, (utmMap.get(k) || 0) + 1);
    }}

    if (e.country && typeof e.lat === "number" && typeof e.lon === "number") {{
      const gKey = `${{e.country}}:${{e.city || ""}}`;
      const cur = geoMap.get(gKey) || {{
        country: e.country,
        city: e.city || e.country,
        lat: e.lat,
        lon: e.lon,
        count: 0,
        live: false,
        provider: e.geoProvider || "unknown",
      }};
      cur.count += 1;
      if (e.createdAt >= liveSince) cur.live = true;
      geoMap.set(gKey, cur);
    }}
  }}

  const totalSessions = sessionCounts.size;
  const singlePageSessions = Array.from(sessionCounts.values()).filter((c) => c === 1).length;
  const bounceRate = totalSessions > 0 ? Math.round((singlePageSessions / totalSessions) * 100) : 0;
  const totalClicks = Array.from(clickMap.values()).reduce((a, b) => a + b, 0);
  const errors24hList = events.filter((e) => e.eventType === "error" && e.createdAt >= errorsSince);

  return NextResponse.json({{
    meta: {{
      range: rangeParam,
      hasPrisma: true,
      hasAuth: {has_auth_lib},
      actor: actor.email,
      generatedAt: new Date().toISOString(),
    }},
    traffic: {{
      totalViews: pageviews.length,
      uniqueSessions: totalSessions,
      liveVisitors5m: liveSessions.size,
      bounceRate,
      avgScrollDepth: scrollN > 0 ? Math.round(scrollSum / scrollN) : 0,
      dailySeries: Array.from(dailyMap.entries())
        .sort()
        .map(([date, v]) => ({{ date, views: v.views, unique: v.sessions.size }})),
    }},
    geoPoints: Array.from(geoMap.values()).sort((a, b) => b.count - a.count),
    referrers: Array.from(refMap.entries())
      .map(([source, count]) => ({{ source, count }}))
      .sort((a, b) => b.count - a.count)
      .slice(0, 10),
    utmCampaigns: Array.from(utmMap.entries())
      .map(([campaign, count]) => ({{ campaign, count }}))
      .sort((a, b) => b.count - a.count)
      .slice(0, 10),
    funnel: [
      {{ step: "Visits", count: totalSessions }},
      {{ step: "CTA Clicks", count: totalClicks }},
      {{ step: "Registered Users", count: totalUsers }},
    ],
    topPages: Array.from(pageMap.entries())
      .map(([path, views]) => ({{ path, views }}))
      .sort((a, b) => b.views - a.views)
      .slice(0, 10),
    topClicks: Array.from(clickMap.entries())
      .map(([label, count]) => ({{ label, count }}))
      .sort((a, b) => b.count - a.count)
      .slice(0, 10),
    devices: Array.from(deviceMap.entries()).map(([name, count]) => ({{ name, count }})),
    browsers: Array.from(browserMap.entries()).map(([name, count]) => ({{ name, count }})),
    tiers,
    revenue: {{ mrrUsd: 0, arrUsd: 0, arpuUsd: 0, totalUsers }},
    systemHealth: {{
      errors24h: errors24hList.length,
      modelCounts,
      recentErrors: errors24hList.slice(0, 15).map((e) => ({{
        path: e.path,
        message: e.errorMessage || "Runtime error",
        createdAt: e.createdAt.toISOString(),
      }})),
    }},
  }});
}}
"#,
        total_users_expr = total_users_expr,
        tier_snippet = tier_snippet,
        model_counts_code = model_counts_code,
        has_auth_lib = if has_auth_lib { "true" } else { "false" },
    )
}

fn generate_flags_route_ts(has_prisma: bool) -> String {
    if has_prisma {
        r#"// Auto-generated by Axiom Forge — Runtime Feature Flags & Global Banner API.
import { NextResponse } from "next/server";
import { prisma } from "@/lib/prisma";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const DEFAULT_FLAGS = [
  { key: "maintenance_mode", enabled: false, description: "Show maintenance notice across public pages", value: "" },
  { key: "registrations_open", enabled: true, description: "Allow new user sign-ups", value: "" },
  { key: "ai_assistant_enabled", enabled: true, description: "Enable embedded AI features", value: "" },
  { key: "global_banner_enabled", enabled: false, description: "Display announcement banner to all visitors", value: "" },
  { key: "global_banner_text", enabled: true, description: "Text displayed inside global banner", value: "" },
];

export async function GET(request: Request) {
  const url = new URL(request.url);
  const isPublic = url.searchParams.get("public") === "1";

  let rows: Array<{ key: string; enabled: boolean; description: string | null; value: string | null }> = [];
  try {
    rows = await prisma.featureFlag.findMany({ orderBy: { key: "asc" } });
  } catch {
    rows = [];
  }
  const merged = new Map<string, { key: string; enabled: boolean; description: string; value: string }>();
  for (const d of DEFAULT_FLAGS) merged.set(d.key, { ...d });
  for (const r of rows) {
    merged.set(r.key, {
      key: r.key,
      enabled: r.enabled,
      description: r.description || "",
      value: r.value || "",
    });
  }

  if (isPublic) {
    return NextResponse.json({
      maintenance_mode: Boolean(merged.get("maintenance_mode")?.enabled),
      registrations_open: merged.get("registrations_open")?.enabled ?? true,
      global_banner_enabled: Boolean(merged.get("global_banner_enabled")?.enabled),
      global_banner_text: merged.get("global_banner_text")?.value || "",
    });
  }

  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }
  return NextResponse.json({ flags: Array.from(merged.values()) });
}

export async function POST(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }
  const body = (await request.json().catch(() => null)) as {
    key?: string;
    enabled?: boolean;
    value?: string;
    description?: string;
  } | null;
  if (!body?.key) {
    return NextResponse.json({ error: "Flag key is required" }, { status: 400 });
  }
  const key = String(body.key).trim().slice(0, 64);
  const enabled = Boolean(body.enabled);
  const value = typeof body.value === "string" ? body.value.slice(0, 280) : "";

  const updated = await prisma.featureFlag.upsert({
    where: { key },
    update: { enabled, value, ...(body.description ? { description: body.description } : {}) },
    create: { key, enabled, value, description: body.description || "" },
  });

  await prisma.adminAuditLog
    .create({
      data: {
        actorEmail: actor.email,
        actorRole: actor.role,
        action: "FLAG_UPDATED",
        targetType: "FeatureFlag",
        targetId: key,
        details: JSON.stringify({ enabled, value }),
      },
    })
    .catch(() => {});

  return NextResponse.json({ ok: true, flag: updated });
}
"#
        .to_string()
    } else {
        r#"// Auto-generated by Axiom Forge — Runtime Feature Flags API (File fallback, no Prisma).
import { NextResponse } from "next/server";
import fs from "fs";
import path from "path";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const FLAGS_PATH = path.join(process.cwd(), ".axiom-admin-flags.json");
const DEFAULTS = [
  { key: "maintenance_mode", enabled: false, description: "Show maintenance notice", value: "" },
  { key: "registrations_open", enabled: true, description: "Allow new sign-ups", value: "" },
  { key: "global_banner_enabled", enabled: false, description: "Display announcement banner", value: "" },
  { key: "global_banner_text", enabled: true, description: "Banner text", value: "" },
];

function readFlags() {
  try {
    if (fs.existsSync(FLAGS_PATH)) return JSON.parse(fs.readFileSync(FLAGS_PATH, "utf8"));
  } catch {}
  return DEFAULTS;
}

export async function GET(request: Request) {
  const flags = readFlags();
  const url = new URL(request.url);
  if (url.searchParams.get("public") === "1") {
    const map = new Map(flags.map((f: { key: string; enabled: boolean; value?: string }) => [f.key, f]));
    return NextResponse.json({
      maintenance_mode: Boolean((map.get("maintenance_mode") as { enabled?: boolean } | undefined)?.enabled),
      registrations_open: (map.get("registrations_open") as { enabled?: boolean } | undefined)?.enabled ?? true,
      global_banner_enabled: Boolean((map.get("global_banner_enabled") as { enabled?: boolean } | undefined)?.enabled),
      global_banner_text: (map.get("global_banner_text") as { value?: string } | undefined)?.value || "",
    });
  }
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  return NextResponse.json({ flags });
}

export async function POST(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  const body = (await request.json().catch(() => null)) as { key?: string; enabled?: boolean; value?: string } | null;
  if (!body?.key) return NextResponse.json({ error: "key required" }, { status: 400 });
  const flags = readFlags();
  const idx = flags.findIndex((f: { key: string }) => f.key === body.key);
  const entry = { key: body.key, enabled: Boolean(body.enabled), description: "", value: body.value || "" };
  if (idx >= 0) flags[idx] = { ...flags[idx], ...entry };
  else flags.push(entry);
  fs.writeFileSync(FLAGS_PATH, JSON.stringify(flags, null, 2), "utf8");
  return NextResponse.json({ ok: true, flag: entry });
}
"#
        .to_string()
    }
}

/// Installs the Super-Admin Business OS telemetry core into any Web project directory.
pub fn ensure_super_admin_os(
    proj_dir: &Path,
    force_overwrite_core: bool,
) -> Result<SuperAdminOsInstallResult, String> {
    if !is_web_project_dir(proj_dir) {
        return Ok(SuperAdminOsInstallResult {
            success: false,
            files_written: Vec::new(),
            schema_updated: false,
            layout_patched: false,
            package_json_updated: false,
            notes: vec!["Skipped: Super-Admin OS targets Next.js Web projects.".to_string()],
        });
    }

    let has_prisma = proj_dir.join("prisma").join("schema.prisma").is_file();
    let has_auth_lib = proj_dir.join("src/lib/auth.ts").is_file()
        || proj_dir.join("lib/auth.ts").is_file();

    let mut notes = Vec::new();
    let schema_updated = ensure_prisma_admin_models(proj_dir)?;
    if schema_updated {
        notes.push("Added AnalyticsEvent, FeatureFlag, AdminAuditLog & SupportInquiry models to prisma/schema.prisma.".to_string());
    }

    let package_json_updated = ensure_cobe_dependency(proj_dir)?;
    if package_json_updated {
        notes.push("Added 'cobe' (^0.6.3) WebGL 3D globe dependency to package.json.".to_string());
    }

    let mut files_to_write: Vec<(&str, String)> = vec![
        ("src/lib/analytics-geo.ts", generate_analytics_geo_ts()),
        ("src/lib/admin-guard.ts", generate_admin_guard_ts(has_auth_lib)),
        ("src/components/AnalyticsBeacon.tsx", generate_analytics_beacon_tsx()),
        ("src/app/api/analytics/collect/route.ts", generate_collect_route_ts(has_prisma)),
        ("src/app/api/admin/overview/route.ts", generate_overview_route_ts(proj_dir, has_prisma, has_auth_lib)),
        ("src/app/api/admin/flags/route.ts", generate_flags_route_ts(has_prisma)),
    ];
    files_to_write.extend(crate::super_admin_os_ui::collect_ui_and_ops_files(proj_dir, has_prisma));

    let mut files_written = Vec::new();
    for (rel, content) in files_to_write {
        let dest = proj_dir.join(rel);
        if dest.is_file() && !force_overwrite_core {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&dest, content).map_err(|e| e.to_string())?;
        files_written.push(rel.to_string());
    }

    // Write default /admin page ONLY if project does not already have a custom one
    let default_admin_page = proj_dir.join("src/app/admin/page.tsx");
    if !default_admin_page.is_file() {
        if let Some(parent) = default_admin_page.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(
            &default_admin_page,
            crate::super_admin_os_ui::generate_admin_page_tsx(),
        )
        .map_err(|e| e.to_string())?;
        files_written.push("src/app/admin/page.tsx".to_string());
        notes.push("Created /admin and /admin/business-os Super-Admin Command Center pages.".to_string());
    } else {
        notes.push("Preserved existing src/app/admin/page.tsx — Business OS installed at /admin/business-os.".to_string());
    }

    let layout_patched = patch_layout_with_analytics_beacon(proj_dir)?;
    if layout_patched {
        notes.push("Mounted <AnalyticsBeacon /> inside root layout.tsx (zero Edge cost).".to_string());
    }

    let _ = fs::create_dir_all(proj_dir.join(".axiom"));
    if !proj_dir.join(CONFIG_REL_PATH).is_file() {
        let cfg = SuperAdminOsConfig::default();
        if let Ok(pretty) = serde_json::to_string_pretty(&cfg) {
            let _ = fs::write(proj_dir.join(CONFIG_REL_PATH), format!("{}\n", pretty));
        }
    }

    if schema_updated {
        notes.push("Run `npx prisma db push` (or redeploy) to create the new analytics tables.".to_string());
    }
    if package_json_updated {
        notes.push("Run `npm install` to install the lightweight `cobe` 3D globe package.".to_string());
    }

    Ok(SuperAdminOsInstallResult {
        success: true,
        files_written,
        schema_updated,
        layout_patched,
        package_json_updated,
        notes,
    })
}

// ==================== TAURI COMMANDS ====================

#[tauri::command]
pub fn super_admin_os_get_status(project_id: String) -> Result<SuperAdminOsStatus, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project folder not found for '{}'", project_id));
    }
    let is_web_project = is_web_project_dir(&proj_dir);
    let has_prisma = proj_dir.join("prisma").join("schema.prisma").is_file();
    let has_cobe_dep = fs::read_to_string(proj_dir.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| {
            v.get("dependencies")
                .and_then(|d| d.as_object())
                .map(|m| m.contains_key("cobe"))
                .unwrap_or(false)
        })
        .unwrap_or(false);

    let mut files_present = Vec::new();
    let mut files_missing = Vec::new();
    for rel in CORE_FILES {
        if proj_dir.join(rel).is_file() {
            files_present.push((*rel).to_string());
        } else {
            files_missing.push((*rel).to_string());
        }
    }
    let installed = files_missing.is_empty();
    let detected_models = read_prisma_models(&proj_dir)
        .into_iter()
        .map(|m| m.name)
        .collect();

    Ok(SuperAdminOsStatus {
        installed,
        is_web_project,
        has_prisma,
        has_cobe_dep,
        files_present,
        files_missing,
        detected_models,
    })
}

#[tauri::command]
pub fn super_admin_os_install(
    project_id: String,
    force_overwrite: Option<bool>,
) -> Result<SuperAdminOsInstallResult, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project folder not found for '{}'", project_id));
    }
    ensure_super_admin_os(&proj_dir, force_overwrite.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "axon_super_admin_os_{}_{}",
            label,
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_ensure_super_admin_os_with_prisma_is_idempotent() {
        let dir = make_temp_dir("prisma");
        fs::create_dir_all(dir.join("src/app")).unwrap();
        fs::create_dir_all(dir.join("src/lib")).unwrap();
        fs::create_dir_all(dir.join("prisma")).unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"demo-web","dependencies":{"next":"14.2.0"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("src/lib/auth.ts"),
            "export const authOptions = {};\n",
        )
        .unwrap();
        fs::write(
            dir.join("src/app/layout.tsx"),
            "import './globals.css';\nexport default function RootLayout({ children }: { children: React.ReactNode }) { return <html><body>{children}</body></html>; }\n",
        )
        .unwrap();
        fs::write(
            dir.join("prisma/schema.prisma"),
            "model User {\n  id String @id @default(cuid())\n  email String @unique\n  name String?\n  role String @default(\"USER\")\n  plan String @default(\"FREE\")\n}\nmodel Booking {\n  id String @id @default(cuid())\n  title String\n}\n",
        )
        .unwrap();
        // Pre-existing custom /admin/page.tsx must be preserved!
        fs::create_dir_all(dir.join("src/app/admin")).unwrap();
        fs::write(
            dir.join("src/app/admin/page.tsx"),
            "export default function CustomAdmin() { return <div>Custom</div>; }\n",
        )
        .unwrap();

        let res1 = ensure_super_admin_os(&dir, false).unwrap();
        assert!(res1.success);
        assert!(res1.schema_updated);
        assert!(res1.package_json_updated);
        assert!(res1.layout_patched);
        assert_eq!(res1.files_written.len(), CORE_FILES.len());

        // Custom /admin/page.tsx preserved while /admin/business-os is installed
        let custom_admin = fs::read_to_string(dir.join("src/app/admin/page.tsx")).unwrap();
        assert!(custom_admin.contains("CustomAdmin"));
        assert!(dir.join("src/app/admin/business-os/page.tsx").is_file());

        // Check generated overview, globe, dashboard, users CRM & CSV export
        let ov = fs::read_to_string(dir.join("src/app/api/admin/overview/route.ts")).unwrap();
        assert!(ov.contains("prisma.user.count()"));
        assert!(ov.contains("prisma.booking.count()"));
        assert!(ov.contains("hasAuth: true"));

        let globe = fs::read_to_string(dir.join("src/components/admin/GeoGlobeMap.tsx")).unwrap();
        assert!(globe.contains("import(\"cobe\")"));
        assert!(globe.contains("2D World Map"));

        let dash = fs::read_to_string(dir.join("src/components/admin/SuperAdminDashboard.tsx")).unwrap();
        assert!(dash.contains("Overview & Globe"));
        assert!(dash.contains("Feature Flags & Banner"));

        let users_api = fs::read_to_string(dir.join("src/app/api/admin/users/route.ts")).unwrap();
        assert!(users_api.contains("planFieldName: \"plan\""));
        assert!(users_api.contains("data.plan ="));

        let export_api = fs::read_to_string(dir.join("src/app/api/admin/export/route.ts")).unwrap();
        assert!(export_api.contains("analytics-export.csv"));
        assert!(export_api.contains("audit-export.csv"));

        // Check geo resolver covers all providers
        let geo = fs::read_to_string(dir.join("src/lib/analytics-geo.ts")).unwrap();
        assert!(geo.contains("x-vercel-ip-country"));
        assert!(geo.contains("cf-ipcountry"));
        assert!(geo.contains("cloudfront-viewer-country"));
        assert!(geo.contains("fly-region"));
        assert!(geo.contains("Europe/Belgrade"));

        // Second run must be strictly idempotent
        let res2 = ensure_super_admin_os(&dir, false).unwrap();
        assert!(!res2.schema_updated);
        assert!(!res2.package_json_updated);
        assert!(!res2.layout_patched);
        assert!(res2.files_written.is_empty());

        let schema = fs::read_to_string(dir.join("prisma/schema.prisma")).unwrap();
        assert_eq!(schema.matches("model AnalyticsEvent {").count(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ensure_super_admin_os_static_web_without_prisma_and_opt_out() {
        let dir = make_temp_dir("static");
        fs::create_dir_all(dir.join("src/app")).unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"static-site","dependencies":{"next":"14.2.0"}}"#,
        )
        .unwrap();

        // Explicit opt-out in manifest
        let opt_out_manifest = json!({ "superAdminOs": false });
        let cfg = resolve_and_save_super_admin_os(&dir, &opt_out_manifest, "web");
        assert!(!cfg.enabled);
        assert!(!is_super_admin_os_enabled(&dir));

        // Default ON when not specified
        let default_manifest = json!({});
        let cfg_on = resolve_and_save_super_admin_os(&dir, &default_manifest, "web");
        assert!(cfg_on.enabled);
        assert!(is_super_admin_os_enabled(&dir));

        let res = ensure_super_admin_os(&dir, false).unwrap();
        assert!(res.success);
        assert!(!res.schema_updated);
        let collect = fs::read_to_string(dir.join("src/app/api/analytics/collect/route.ts")).unwrap();
        assert!(collect.contains(".axiom-analytics.ndjson"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn run_retrofit_from_env() {
        let dir = std::env::var("AXIOM_RETROFIT_DIR").expect("Set AXIOM_RETROFIT_DIR");
        let force = std::env::var("AXIOM_RETROFIT_FORCE").ok().as_deref() == Some("1");
        let res = ensure_super_admin_os(Path::new(&dir), force).expect("retrofit failed");
        println!("{}", serde_json::to_string_pretty(&res).unwrap());
    }
}
