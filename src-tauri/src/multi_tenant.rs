use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

fn default_tenant_model() -> String {
    "Tenant".to_string()
}

fn default_slug_field() -> String {
    "slug".to_string()
}

fn default_routing_mode() -> String {
    "hybrid".to_string()
}

fn default_root_domain() -> String {
    "localhost:3000".to_string()
}

fn default_storefront_prefix() -> String {
    "/s".to_string()
}

fn default_dashboard_isolation() -> String {
    "session_tenant_id".to_string()
}

fn normalize_storefront_prefix(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        "/s".to_string()
    } else {
        format!("/{}", trimmed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiTenantConfig {
    pub enabled: bool,
    #[serde(default = "default_tenant_model")]
    pub tenant_model: String,
    #[serde(default = "default_slug_field")]
    pub slug_field: String,
    #[serde(default = "default_routing_mode")]
    pub routing_mode: String,
    #[serde(default = "default_root_domain")]
    pub root_domain: String,
    #[serde(default = "default_storefront_prefix")]
    pub storefront_prefix: String,
    #[serde(default)]
    pub custom_domains: bool,
    #[serde(default = "default_dashboard_isolation")]
    pub dashboard_isolation: String,
    #[serde(default)]
    pub public_storefront_modules: Vec<String>,
    #[serde(default)]
    pub source: String,
}

impl Default for MultiTenantConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tenant_model: default_tenant_model(),
            slug_field: default_slug_field(),
            routing_mode: default_routing_mode(),
            root_domain: default_root_domain(),
            storefront_prefix: default_storefront_prefix(),
            custom_domains: false,
            dashboard_isolation: default_dashboard_isolation(),
            public_storefront_modules: Vec::new(),
            source: "disabled".to_string(),
        }
    }
}

fn parse_explicit_multi_tenant(val: &Value) -> Option<MultiTenantConfig> {
    if let Some(b) = val.as_bool() {
        return Some(MultiTenantConfig {
            enabled: b,
            source: if b { "manifest".to_string() } else { "disabled".to_string() },
            ..Default::default()
        });
    }
    let obj = val.as_object()?;
    let enabled = obj
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let tenant_model = obj
        .get("tenantModel")
        .or_else(|| obj.get("tenant_model"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_tenant_model);
    let slug_field = obj
        .get("slugField")
        .or_else(|| obj.get("slug_field"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_slug_field);
    let routing_mode = obj
        .get("routingMode")
        .or_else(|| obj.get("routing_mode"))
        .and_then(|v| v.as_str())
        .map(|s| match s.trim().to_lowercase().as_str() {
            "subdomain" | "path" | "hybrid" => s.trim().to_lowercase(),
            _ => "hybrid".to_string(),
        })
        .unwrap_or_else(default_routing_mode);
    let root_domain = obj
        .get("rootDomain")
        .or_else(|| obj.get("root_domain"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().trim_start_matches('.').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_root_domain);
    let storefront_prefix = obj
        .get("storefrontPrefix")
        .or_else(|| obj.get("storefront_prefix"))
        .and_then(|v| v.as_str())
        .map(normalize_storefront_prefix)
        .unwrap_or_else(default_storefront_prefix);
    let custom_domains = obj
        .get("customDomains")
        .or_else(|| obj.get("custom_domains"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let dashboard_isolation = obj
        .get("dashboardIsolation")
        .or_else(|| obj.get("dashboard_isolation"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_dashboard_isolation);
    let public_storefront_modules: Vec<String> = obj
        .get("publicStorefrontModules")
        .or_else(|| obj.get("public_storefront_modules"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    Some(MultiTenantConfig {
        enabled,
        tenant_model,
        slug_field,
        routing_mode,
        root_domain,
        storefront_prefix,
        custom_domains,
        dashboard_isolation,
        public_storefront_modules,
        source: "manifest".to_string(),
    })
}

/// Resolves multi-tenant SaaS + public subdomain/storefront configuration from the manifest
/// (authoritative when `multiTenant` / `tenantStorefront` is declared) or conservative natural-language hints.
/// Persists `.axiom/multi_tenant.json` when enabled so downstream generators, templates, and sanitizers align.
pub fn resolve_and_save_multi_tenant(
    proj_dir: &Path,
    manifest: &Value,
    name: &str,
    description: &str,
) -> MultiTenantConfig {
    let explicit_val = manifest
        .get("multiTenant")
        .or_else(|| manifest.get("tenantStorefront"))
        .or_else(|| manifest.get("softwareSpecs").and_then(|s| s.get("multiTenant")))
        .or_else(|| manifest.get("softwareSpecs").and_then(|s| s.get("tenantStorefront")));

    let cfg = if let Some(v) = explicit_val {
        parse_explicit_multi_tenant(v).unwrap_or_default()
    } else {
        let mut corpus = format!("{} {}", name, description);
        if let Some(feats) = manifest.get("features").and_then(|f| f.as_array()) {
            for item in feats {
                if let Some(s) = item.as_str() {
                    corpus.push(' ');
                    corpus.push_str(s);
                }
            }
        }
        let low = corpus.to_lowercase();
        let has_storefront_signal = low.contains("subdomain")
            || low.contains("subdomen")
            || low.contains("tenant storefront")
            || low.contains("public tenant page")
            || low.contains("custom domain")
            || low.contains("white-label portal")
            || low.contains("saasapp/")
            || low.contains("/{client");
        if has_storefront_signal {
            MultiTenantConfig {
                enabled: true,
                source: "inferred".to_string(),
                ..Default::default()
            }
        } else {
            MultiTenantConfig::default()
        }
    };

    let mt_path = proj_dir.join(".axiom/multi_tenant.json");
    if cfg.enabled {
        let _ = std::fs::create_dir_all(proj_dir.join(".axiom"));
        if let Ok(json) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(&mt_path, json);
        }
    } else if mt_path.is_file() {
        let _ = std::fs::remove_file(&mt_path);
    }

    cfg
}

pub fn load_multi_tenant_config(proj_dir: &Path) -> Option<MultiTenantConfig> {
    let raw = std::fs::read_to_string(proj_dir.join(".axiom/multi_tenant.json")).ok()?;
    let cfg = serde_json::from_str::<MultiTenantConfig>(&raw).ok()?;
    if cfg.enabled {
        Some(cfg)
    } else {
        None
    }
}

pub fn build_multi_tenant_prompt_directive(cfg: &MultiTenantConfig) -> String {
    if !cfg.enabled {
        return String::new();
    }
    let modules = if cfg.public_storefront_modules.is_empty() {
        "brand hero, public catalog/services, booking or contact CTA".to_string()
    } else {
        cfg.public_storefront_modules.join(", ")
    };
    let custom_dom_field = if cfg.custom_domains {
        "\n  customDomain String?  @unique"
    } else {
        ""
    };
    format!(
r#"
MULTI-TENANT SAAS + SUBDOMAIN STOREFRONT ARCHITECTURE (STRICT):
1. PRISMA ISOLATION: Define `model {model}` (`id`, `name`, `{slug} String @unique`, `headline String?`, `primaryColor String?`, `description String?`{custom_dom}) and add `tenantId String` + `tenant {model} @relation(fields: [tenantId], references: [id])` to `User` and every tenant-owned business model.
2. AUTH & SESSION SCOPING: Include `tenantId` and `tenantSlug` on JWT/session tokens in `src/lib/auth.ts`. Every authenticated `/dashboard` query and `/api/*` mutation MUST scope strictly with `where: {{ tenantId }}` derived from session (never trust raw client-supplied `tenantId`).
3. PUBLIC STOREFRONT & SUBDOMAIN REWRITE (`{mode}` mode, root domain `{root}`):
   - Public client pages live at `src/app{prefix}/[tenantSlug]/page.tsx` and fetch public data from `/api/tenants/[slug]`.
   - Storefront modules: {modules}.
   - Edge `src/middleware.ts` rewrites `<clientSlug>.{root}` (and `<clientSlug>.localhost` in local dev) internally to `{prefix}/<clientSlug>` via `NextResponse.rewrite(...)` while protecting `/dashboard`, `/account`, and `/settings` with `next-auth/jwt`.
"#,
        model = cfg.tenant_model,
        slug = cfg.slug_field,
        custom_dom = custom_dom_field,
        mode = cfg.routing_mode,
        root = cfg.root_domain,
        prefix = cfg.storefront_prefix,
        modules = modules,
    )
}

/// Deterministic Edge-safe multi-tenant Next.js middleware handling:
/// 1) Subdomain (`<slug>.rootDomain` and local `<slug>.localhost`) -> internal `NextResponse.rewrite('{prefix}/<slug>...')`
/// 2) Optional custom-domain host mapping -> `NextResponse.rewrite('{prefix}/__domain/<host>...')`
/// 3) Direct path-based storefront URLs (`{prefix}/<slug>`) left publicly accessible
/// 4) Authenticated protection of `/dashboard`, `/account`, `/admin`, `/settings` via `next-auth/jwt`
pub fn render_multi_tenant_middleware_ts(cfg: &MultiTenantConfig, has_auth: bool) -> String {
    let prefix = normalize_storefront_prefix(&cfg.storefront_prefix);
    let root_dom = cfg
        .root_domain
        .split(':')
        .next()
        .unwrap_or("localhost")
        .trim()
        .to_lowercase();
    let use_subdomains = cfg.routing_mode == "subdomain" || cfg.routing_mode == "hybrid";
    let custom_domains = cfg.custom_domains;

    let auth_import = if has_auth {
        "import { getToken } from \"next-auth/jwt\";\n"
    } else {
        ""
    };

    let auth_guard = if has_auth {
        r#"  const PROTECTED_PREFIXES = ["/dashboard", "/account", "/admin", "/profile", "/settings"];
  const requiresAuth = PROTECTED_PREFIXES.some(
    (prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`)
  );
  if (requiresAuth) {
    const token = await getToken({
      req: request,
      secret: process.env.NEXTAUTH_SECRET,
    });
    if (!token) {
      const loginUrl = new URL("/login", request.url);
      loginUrl.searchParams.set("callbackUrl", pathname);
      return NextResponse.redirect(loginUrl);
    }
  }
"#
    } else {
        ""
    };

    format!(
r#"import {{ NextRequest, NextResponse }} from "next/server";
{auth_import}
const STOREFRONT_PREFIX = "{prefix}";
const CONFIGURED_ROOT_DOMAIN = "{root_dom}";
const SUBDOMAIN_ROUTING_ENABLED = {use_subdomains};
const CUSTOM_DOMAINS_ENABLED = {custom_domains};
const RESERVED_SUBDOMAINS = new Set(["www", "app", "api", "admin", "mail", "static", "cdn"]);

function stripPort(hostHeader: string): string {{
  return hostHeader.trim().toLowerCase().split(":")[0];
}}

function resolveSubdomainSlug(hostname: string): string | null {{
  if (!hostname || hostname === "127.0.0.1" || hostname === "localhost") {{
    return null;
  }}
  if (hostname.endsWith(".localhost")) {{
    const sub = hostname.slice(0, -".localhost".length);
    if (sub && !sub.includes(".") && !RESERVED_SUBDOMAINS.has(sub)) {{
      return sub;
    }}
    return null;
  }}
  const rootEnv = stripPort(process.env.NEXT_PUBLIC_ROOT_DOMAIN || CONFIGURED_ROOT_DOMAIN);
  if (rootEnv && rootEnv !== "localhost" && hostname.endsWith(`.${{rootEnv}}`)) {{
    const sub = hostname.slice(0, -(rootEnv.length + 1));
    if (sub && !sub.includes(".") && !RESERVED_SUBDOMAINS.has(sub)) {{
      return sub;
    }}
  }}
  return null;
}}

export async function middleware(request: NextRequest) {{
  const {{ pathname, search }} = request.nextUrl;

  if (
    pathname.startsWith("/api/") ||
    pathname === "/api" ||
    pathname.startsWith("/_next") ||
    pathname === "/login" ||
    pathname === "/register"
  ) {{
    return NextResponse.next();
  }}

{auth_guard}  const host = stripPort(request.headers.get("x-forwarded-host") || request.headers.get("host") || "");

  if (SUBDOMAIN_ROUTING_ENABLED) {{
    const tenantSlug = resolveSubdomainSlug(host);
    if (tenantSlug) {{
      if (
        !pathname.startsWith(`${{STOREFRONT_PREFIX}}/`) &&
        pathname !== STOREFRONT_PREFIX &&
        !pathname.startsWith("/dashboard") &&
        !pathname.startsWith("/account")
      ) {{
        const targetPath = `${{STOREFRONT_PREFIX}}/${{tenantSlug}}${{pathname === "/" ? "" : pathname}}${{search}}`;
        const res = NextResponse.rewrite(new URL(targetPath, request.url));
        res.headers.set("x-tenant-slug", tenantSlug);
        return res;
      }}
    }} else if (CUSTOM_DOMAINS_ENABLED && host && host !== "localhost" && host !== "127.0.0.1") {{
      const rootEnv = stripPort(process.env.NEXT_PUBLIC_ROOT_DOMAIN || CONFIGURED_ROOT_DOMAIN);
      if (rootEnv && host !== rootEnv && !host.endsWith(`.${{rootEnv}}`)) {{
        if (!pathname.startsWith(`${{STOREFRONT_PREFIX}}/`) && !pathname.startsWith("/dashboard")) {{
          const targetPath = `${{STOREFRONT_PREFIX}}/${{encodeURIComponent(host)}}${{pathname === "/" ? "" : pathname}}${{search}}`;
          const res = NextResponse.rewrite(new URL(targetPath, request.url));
          res.headers.set("x-tenant-custom-domain", host);
          return res;
        }}
      }}
    }}
  }}

  return NextResponse.next();
}}

export const config = {{
  matcher: [
    "/((?!api|_next/static|_next/image|_vercel|favicon\\.ico|robots\\.txt|sitemap\\.xml|.*\\..*).*)",
  ],
}};
"#
    )
}

fn to_delegate_name(model_name: &str) -> String {
    let mut chars = model_name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

fn infer_primary_content_delegate(proj_dir: &Path, tenant_model: &str) -> Option<(String, String)> {
    let schema = [proj_dir.join("prisma/schema.prisma"), proj_dir.join("schema.prisma")]
        .into_iter()
        .find_map(|p| std::fs::read_to_string(p).ok())?;
    let ir = crate::templates::parse_prisma_schema(&schema);
    for m in &ir.models {
        if m.name.eq_ignore_ascii_case(tenant_model)
            || matches!(m.name.as_str(), "User" | "Account" | "Session" | "VerificationToken")
        {
            continue;
        }
        let has_tenant_fk = m.fields.iter().any(|f| {
            f.name.eq_ignore_ascii_case("tenantId")
                || f.name.eq_ignore_ascii_case("organizationId")
                || f.name.eq_ignore_ascii_case("workspaceId")
        });
        if has_tenant_fk {
            return Some((m.name.clone(), to_delegate_name(&m.name)));
        }
    }
    None
}

/// Ensures multi-tenant apps have a working public `/api/tenants/[slug]/route.ts` endpoint
/// and public tenant storefront page (`src/app{prefix}/[tenantSlug]/page.tsx`) when missing.
pub fn ensure_multi_tenant_storefront_files(proj_dir: &Path, proj_name: &str, is_dark: bool) {
    let Some(cfg) = load_multi_tenant_config(proj_dir) else {
        return;
    };
    let schema_opt = [proj_dir.join("prisma/schema.prisma"), proj_dir.join("schema.prisma")]
        .into_iter()
        .find_map(|p| std::fs::read_to_string(p).ok());
    let mut resolved_tenant_model = cfg.tenant_model.clone();
    if let Some(ref src) = schema_opt {
        let ir = crate::templates::parse_prisma_schema(src);
        if !ir.models.iter().any(|m| m.name == resolved_tenant_model) {
            if let Some(alt) = ir.models.iter().find(|m| {
                matches!(
                    m.name.to_lowercase().as_str(),
                    "tenant" | "organization" | "workspace" | "client" | "storefront" | "property"
                )
            }) {
                resolved_tenant_model = alt.name.clone();
            } else if let Some(first_dom) = ir.models.iter().find(|m| {
                !matches!(m.name.as_str(), "User" | "Account" | "Session" | "VerificationToken")
            }) {
                resolved_tenant_model = first_dom.name.clone();
            }
        }
    }
    let tenant_delegate = to_delegate_name(&resolved_tenant_model);
    let slug_field = if schema_opt
        .as_deref()
        .map(|s| s.contains(&cfg.slug_field))
        .unwrap_or(true)
    {
        cfg.slug_field.clone()
    } else {
        "id".to_string()
    };
    let custom_domain_supported = schema_opt
        .as_deref()
        .map(|s| s.contains("customDomain"))
        .unwrap_or(false);

    let api_dir = proj_dir.join("src/app/api/tenants/[slug]");
    let api_file = api_dir.join("route.ts");
    if !api_file.is_file() && !api_dir.join("route.js").is_file() && !tenant_delegate.is_empty() {
        let content_block = if let Some((_cmodel, cdel)) = infer_primary_content_delegate(proj_dir, &resolved_tenant_model) {
            format!(
r#"    const items = await (prisma as any).{cdel}?.findMany?.({{
      where: {{ tenantId: tenant.id }},
      take: 12,
    }}).catch(() => []) ?? [];"#,
                cdel = cdel
            )
        } else {
            "    const items: any[] = [];".to_string()
        };
        let lookup_expr = if custom_domain_supported {
            format!(
                "(await (prisma as any).{del}?.findFirst?.({{ where: {{ OR: [{{ {sf}: slug }}, {{ customDomain: slug }}] }} }}))",
                del = tenant_delegate,
                sf = slug_field
            )
        } else {
            format!(
                "(await (prisma as any).{del}?.findFirst?.({{ where: {{ {sf}: slug }} }}))",
                del = tenant_delegate,
                sf = slug_field
            )
        };
        let api_code = format!(
r#"import {{ NextRequest, NextResponse }} from "next/server";
import prisma from "@/lib/prisma";

export async function GET(
  _req: NextRequest,
  {{ params }}: {{ params: {{ slug: string }} }}
) {{
  try {{
    const slug = decodeURIComponent(params.slug || "").trim().toLowerCase();
    if (!slug) {{
      return NextResponse.json({{ error: "Tenant slug is required" }}, {{ status: 400 }});
    }}
    const tenant = {lookup_expr};
    if (!tenant) {{
      return NextResponse.json({{ error: "Tenant not found", slug }}, {{ status: 404 }});
    }}
    const {{ password: _p, hashedPassword: _hp, ...safeTenant }} = tenant as any;
{content_block}
    return NextResponse.json({{ tenant: safeTenant, items }});
  }} catch (err: any) {{
    return NextResponse.json({{ error: err?.message || "Failed to resolve tenant" }}, {{ status: 500 }});
  }}
}}
"#
        );
        let _ = std::fs::create_dir_all(&api_dir);
        let _ = std::fs::write(&api_file, api_code);
    }

    let prefix_rel = normalize_storefront_prefix(&cfg.storefront_prefix)
        .trim_start_matches('/')
        .to_string();
    let sf_dir = proj_dir.join("src/app").join(&prefix_rel).join("[tenantSlug]");
    let sf_file = sf_dir.join("page.tsx");
    if !sf_file.is_file() && !sf_dir.join("page.jsx").is_file() {
        let bg_cls = if is_dark {
            "bg-slate-950 text-slate-100"
        } else {
            "bg-slate-50 text-slate-900"
        };
        let card_cls = if is_dark {
            "bg-slate-900 border border-slate-800 rounded-2xl"
        } else {
            "bg-white border border-slate-200 rounded-2xl shadow-sm"
        };
        let muted_cls = if is_dark { "text-slate-400" } else { "text-slate-600" };
        let sf_code = format!(
r##""use client";

import React, {{ useEffect, useState }} from "react";
import Link from "next/link";

export default function TenantPublicStorefront({{ params }}: {{ params: {{ tenantSlug: string }} }}) {{
  const slug = decodeURIComponent(params?.tenantSlug || "");
  const [data, setData] = useState<{{ tenant: Record<string, any> | null; items: Array<Record<string, any>> }}>({{
    tenant: null,
    items: [],
  }});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {{
    let active = true;
    (async () => {{
      try {{
        const res = await fetch(`/api/tenants/${{encodeURIComponent(slug)}}`);
        if (!res.ok) throw new Error(res.status === 404 ? "Workspace not found" : `HTTP ${{res.status}}`);
        const json = await res.json();
        if (active) setData({{ tenant: json?.tenant || null, items: Array.isArray(json?.items) ? json.items : [] }});
      }} catch (err: any) {{
        if (active) setError(err?.message || "Failed to load public storefront");
      }} finally {{
        if (active) setLoading(false);
      }}
    }})();
    return () => {{ active = false; }};
  }}, [slug]);

  const tenant = data.tenant;
  const accentColor = (tenant?.primaryColor as string) || "#4f46e5";

  return (
    <div className="min-h-screen w-full {bg_cls}">
      <div className="max-w-6xl mx-auto px-4 sm:px-6 lg:px-8 py-12 space-y-8">
        <header className="p-8 {card_cls} space-y-4" style={{{{ borderTop: `4px solid ${{accentColor}}` }}}}>
          <div className="flex flex-wrap items-center justify-between gap-4">
            <span className="inline-flex px-3 py-1 rounded-full text-xs font-mono font-semibold" style={{{{ backgroundColor: `${{accentColor}}1A`, color: accentColor }}}}>
              {proj_name} · Tenant Storefront ({{slug}})
            </span>
            <div className="flex items-center gap-3">
              <Link href="/dashboard" prefetch={{false}} className="px-4 py-2 rounded-xl text-sm font-semibold text-white" style={{{{ backgroundColor: accentColor }}}}>
                Open Client Dashboard
              </Link>
              <Link href="/" prefetch={{false}} className="px-4 py-2 rounded-xl text-sm font-semibold border border-slate-300">
                Platform Home
              </Link>
            </div>
          </div>
          {{loading ? (
            <p className="text-sm {muted_cls}">Loading storefront for {{slug}}...</p>
          ) : error || !tenant ? (
            <div className="space-y-2">
              <h1 className="text-2xl font-bold">{{slug}}</h1>
              <p className="text-sm text-rose-500">{{error || "No tenant record matched this slug."}}</p>
            </div>
          ) : (
            <div className="space-y-2">
              <h1 className="text-3xl sm:text-4xl font-extrabold">{{tenant.name || slug}}</h1>
              <p className="text-base {muted_cls}">{{tenant.headline || tenant.description || "Verified public client storefront hosted on {root_dom}."}}</p>
              <p className="text-xs font-mono {muted_cls}">Subdomain: https://{{slug}}.{root_dom} · Path URL: {prefix}/{{slug}}</p>
            </div>
          )}}
        </header>

        {{!loading && tenant && (
          <section className="space-y-4">
            <h2 className="text-xl font-bold">Public Offerings &amp; Live Records ({{data.items.length}})</h2>
            {{data.items.length === 0 ? (
              <div className="p-6 {card_cls} text-sm {muted_cls}">
                Storefront is active for {{tenant.name || slug}}. Publish items from your isolated client dashboard to display them here.
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                {{data.items.map((item, idx) => (
                  <div key={{String(item.id ?? idx)}} className="p-5 {card_cls} space-y-2">
                    <h3 className="font-bold text-lg">{{String(item.title || item.name || `Item #${{idx + 1}}`)}}</h3>
                    <p className="text-sm {muted_cls}">{{String(item.description || item.status || "Active public listing")}}</p>
                  </div>
                ))}}
              </div>
            )}}
          </section>
        )}}
      </div>
    </div>
  );
}}
"##,
            bg_cls = bg_cls,
            card_cls = card_cls,
            muted_cls = muted_cls,
            proj_name = proj_name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
            root_dom = cfg.root_domain,
            prefix = normalize_storefront_prefix(&cfg.storefront_prefix),
        );
        let _ = std::fs::create_dir_all(&sf_dir);
        let _ = std::fs::write(&sf_file, sf_code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_proj(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "axiom_mt_{}_{}",
            tag,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn parses_explicit_manifest_multi_tenant_and_generates_storefront_files() {
        let dir = temp_proj("explicit");
        std::fs::create_dir_all(dir.join("prisma")).unwrap();
        std::fs::write(
            dir.join("prisma/schema.prisma"),
            r#"
model Tenant {
  id           String  @id @default(cuid())
  name         String
  slug         String  @unique
  primaryColor String?
  headline     String?
  listings     ServiceListing[]
}
model ServiceListing {
  id          String @id @default(cuid())
  title       String
  description String?
  tenantId    String
  tenant      Tenant @relation(fields: [tenantId], references: [id])
}
"#,
        )
        .unwrap();
        let manifest = serde_json::json!({
            "multiTenant": {
                "enabled": true,
                "routingMode": "hybrid",
                "rootDomain": "saasapp.com",
                "storefrontPrefix": "/s",
                "customDomains": true
            }
        });
        let cfg = resolve_and_save_multi_tenant(&dir, &manifest, "ClientForge SaaS", "SaaS platform");
        assert!(cfg.enabled);
        assert_eq!(cfg.root_domain, "saasapp.com");
        assert_eq!(cfg.storefront_prefix, "/s");
        assert!(cfg.custom_domains);

        ensure_multi_tenant_storefront_files(&dir, "ClientForge SaaS", false);
        let api_src = std::fs::read_to_string(dir.join("src/app/api/tenants/[slug]/route.ts")).unwrap();
        let page_src = std::fs::read_to_string(dir.join("src/app/s/[tenantSlug]/page.tsx")).unwrap();
        assert!(api_src.contains("prisma as any).tenant") && api_src.contains("serviceListing"));
        assert!(page_src.contains("TenantPublicStorefront") && page_src.contains("/api/tenants/"));

        let mw = render_multi_tenant_middleware_ts(&cfg, true);
        assert!(mw.contains("resolveSubdomainSlug") && mw.contains("NextResponse.rewrite"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conservative_default_keeps_multi_tenant_off_for_standard_apps() {
        let dir = temp_proj("off");
        let manifest = serde_json::json!({ "name": "CryoLab" });
        let cfg = resolve_and_save_multi_tenant(&dir, &manifest, "CryoLab", "Laboratory cryogenics monitoring studio");
        assert!(!cfg.enabled);
        assert!(load_multi_tenant_config(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
