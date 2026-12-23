//! Super-Admin Business OS — Sprints 2 & 3 UI + Business Operations Generators.
//!
//! Generates:
//! - `src/components/admin/GeoGlobeMap.tsx` (WebGL 3D Globe via `cobe` <-> 2D SVG World Map)
//! - `src/components/admin/SuperAdminDashboard.tsx` (6-tab Founder Business Command Center)
//! - `src/app/admin/business-os/page.tsx` (always available) & optional `src/app/admin/page.tsx`
//! - `src/app/api/admin/users/route.ts` (dynamic Prisma `User` introspection CRM)
//! - `src/app/api/admin/operations/route.ts` (Audit Log, Support Inbox, Analytics Purge, Runtime Health)
//! - `src/app/api/admin/export/route.ts` (RFC-4180 CSV export)

use std::fs;
use std::path::Path;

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

pub fn generate_geo_globe_map_tsx() -> String {
    r##""use client";

import React, { useEffect, useRef, useState } from "react";

export interface GeoPoint {
  country: string;
  city: string;
  lat: number;
  lon: number;
  count: number;
  live: boolean;
  provider?: string;
}

function projectToSvg(lat: number, lon: number, width: number, height: number) {
  const x = ((lon + 180) / 360) * width;
  const y = ((90 - lat) / 180) * height;
  return { x, y };
}

export default function GeoGlobeMap({ geoPoints }: { geoPoints: GeoPoint[] }) {
  const [view, setView] = useState<"globe" | "map">("globe");
  const [globeError, setGlobeError] = useState(false);
  const [hovered, setHovered] = useState<GeoPoint | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const widthRef = useRef(280);
  const phiRef = useRef(0.35);
  const pointerDownRef = useRef<number | null>(null);

  const maxCount = Math.max(1, ...geoPoints.map((g) => g.count));

  useEffect(() => {
    if (view !== "globe" || !canvasRef.current) return;
    let destroyFn: (() => void) | undefined;
    let cancelled = false;

    const canvas = canvasRef.current;
    const updateWidth = () => {
      if (containerRef.current) {
        const w = Math.round(containerRef.current.offsetWidth || 280);
        if (w > 0) widthRef.current = w;
      }
    };
    updateWidth();
    window.addEventListener("resize", updateWidth);

    const markers = geoPoints.slice(0, 60).map((pt) => ({
      location: [pt.lat, pt.lon] as [number, number],
      size: Math.min(0.14, 0.035 + (pt.count / maxCount) * 0.09),
    }));

    const dpr = Math.min(2, window.devicePixelRatio || 1);

    import("cobe")
      .then((mod) => {
        if (cancelled || !canvasRef.current) return;
        const createGlobe = mod.default;
        const globe = createGlobe(canvas, {
          devicePixelRatio: dpr,
          width: widthRef.current * dpr,
          height: widthRef.current * dpr,
          phi: phiRef.current,
          theta: 0.28,
          dark: 1,
          diffuse: 1.25,
          scale: 0.96,
          mapSamples: 14000,
          mapBrightness: 6,
          baseColor: [0.16, 0.2, 0.34],
          markerColor: [0.38, 0.85, 0.65],
          glowColor: [0.22, 0.28, 0.56],
          markers,
          onRender: (state) => {
            if (pointerDownRef.current === null) {
              phiRef.current += 0.004;
            }
            state.phi = phiRef.current;
            state.width = widthRef.current * dpr;
            state.height = widthRef.current * dpr;
          },
        });
        destroyFn = () => globe.destroy();
        setGlobeError(false);
      })
      .catch(() => {
        if (!cancelled) {
          setGlobeError(true);
          setView("map");
        }
      });

    return () => {
      cancelled = true;
      window.removeEventListener("resize", updateWidth);
      if (destroyFn) destroyFn();
    };
  }, [view, geoPoints, maxCount]);

  return (
    <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-4">
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <div>
          <h3 className="text-sm font-semibold text-white">Live Visitor Geography</h3>
          <p className="text-xs text-slate-400">
            Provider-aware $0 geo detection (Vercel / Cloudflare / AWS / Fly / Timezone fallback)
          </p>
        </div>
        <div className="inline-flex rounded-lg bg-slate-950/80 border border-slate-800 p-0.5 text-xs">
          <button
            type="button"
            disabled={globeError}
            onClick={() => setView("globe")}
            className={`px-3 py-1 rounded-md transition ${
              view === "globe"
                ? "bg-indigo-500 text-white font-medium"
                : "text-slate-400 hover:text-white disabled:opacity-40"
            }`}
          >
            3D Globe
          </button>
          <button
            type="button"
            onClick={() => setView("map")}
            className={`px-3 py-1 rounded-md transition ${
              view === "map"
                ? "bg-indigo-500 text-white font-medium"
                : "text-slate-400 hover:text-white"
            }`}
          >
            2D World Map
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-5 gap-4 items-center">
        <div className="lg:col-span-3 relative flex items-center justify-center rounded-xl bg-slate-950/70 border border-slate-800/80 min-h-[260px] sm:min-h-[300px] overflow-hidden p-3 sm:p-4">
          {view === "globe" && !globeError ? (
            <div ref={containerRef} className="w-full max-w-[260px] sm:max-w-[320px] aspect-square relative mx-auto">
              <canvas
                ref={canvasRef}
                onPointerDown={(e) => {
                  pointerDownRef.current = e.clientX;
                }}
                onPointerUp={() => {
                  pointerDownRef.current = null;
                }}
                onPointerLeave={() => {
                  pointerDownRef.current = null;
                }}
                onPointerMove={(e) => {
                  if (pointerDownRef.current !== null) {
                    const delta = e.clientX - pointerDownRef.current;
                    pointerDownRef.current = e.clientX;
                    phiRef.current += delta * 0.008;
                  }
                }}
                className="w-full h-full block cursor-grab active:cursor-grabbing touch-none"
                style={{ contain: "layout paint size" }}
              />
            </div>
          ) : (
            <div className="w-full relative">
              <svg viewBox="0 0 800 400" className="w-full h-auto">
                <rect x="0" y="0" width="800" height="400" fill="#090d16" rx="8" />
                {[80, 160, 240, 320].map((y) => (
                  <line key={`h-${y}`} x1="0" y1={y} x2="800" y2={y} stroke="#1e293b" strokeWidth="0.7" />
                ))}
                {[100, 200, 300, 400, 500, 600, 700].map((x) => (
                  <line key={`v-${x}`} x1={x} y1="0" x2={x} y2="400" stroke="#1e293b" strokeWidth="0.7" />
                ))}
                {/* Simplified stylized continent silhouettes */}
                <g fill="#1e293b" stroke="#334155" strokeWidth="0.8">
                  <path d="M90,70 L210,60 L250,110 L210,165 L175,180 L145,155 L110,130 Z" />
                  <path d="M205,215 L265,220 L290,285 L265,355 L235,365 L215,305 L200,260 Z" />
                  <path d="M365,65 L455,60 L470,115 L430,135 L380,125 L360,95 Z" />
                  <path d="M380,145 L455,145 L495,215 L460,315 L415,320 L385,250 L365,190 Z" />
                  <path d="M465,60 L665,65 L695,130 L640,185 L555,195 L490,155 L465,110 Z" />
                  <path d="M625,255 L700,255 L715,305 L665,325 L620,295 Z" />
                </g>
                {geoPoints.slice(0, 80).map((pt, i) => {
                  const { x, y } = projectToSvg(pt.lat, pt.lon, 800, 400);
                  const r = Math.min(11, 3.5 + (pt.count / maxCount) * 7);
                  return (
                    <g
                      key={`${pt.country}-${pt.city}-${i}`}
                      onMouseEnter={() => setHovered(pt)}
                      onMouseLeave={() => setHovered(null)}
                      className="cursor-pointer"
                    >
                      {pt.live && (
                        <circle cx={x} cy={y} r={r + 5} fill="#10b981" opacity="0.25">
                          <animate attributeName="r" from={r} to={r + 12} dur="1.8s" repeatCount="indefinite" />
                          <animate attributeName="opacity" from="0.45" to="0" dur="1.8s" repeatCount="indefinite" />
                        </circle>
                      )}
                      <circle cx={x} cy={y} r={r} fill={pt.live ? "#34d399" : "#818cf8"} stroke="#0f172a" strokeWidth="1" />
                    </g>
                  );
                })}
              </svg>
              {hovered && (
                <div className="absolute top-3 left-3 px-2.5 py-1.5 rounded-lg bg-slate-900/95 border border-slate-700 text-[11px] text-white shadow-lg">
                  <span className="font-semibold">{hovered.city}</span> ({hovered.country}) — {hovered.count} visits
                  {hovered.live && <span className="ml-1.5 text-emerald-400">● Live</span>}
                </div>
              )}
            </div>
          )}
          {globeError && (
            <span className="absolute bottom-2 right-2 text-[10px] text-amber-300 bg-slate-900/90 px-2 py-0.5 rounded border border-amber-500/30">
              WebGL globe unavailable — showing 2D SVG map
            </span>
          )}
        </div>

        {/* Top Regions & Cities List */}
        <div className="lg:col-span-2 space-y-2.5 max-h-[290px] overflow-y-auto pr-1">
          <p className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Top Locations ({geoPoints.length})
          </p>
          {geoPoints.length === 0 ? (
            <div className="p-4 rounded-xl bg-slate-950/60 border border-slate-800 text-xs text-slate-400">
              No geo events recorded yet. Visit your public pages to populate live markers.
            </div>
          ) : (
            geoPoints.slice(0, 10).map((pt, idx) => (
              <div key={`${pt.country}-${pt.city}-${idx}`} className="space-y-1">
                <div className="flex items-center justify-between text-xs gap-2">
                  <span className="text-slate-200 truncate flex items-center gap-1.5">
                    <span className={`w-1.5 h-1.5 rounded-full ${pt.live ? "bg-emerald-400" : "bg-indigo-400"}`} />
                    <span className="font-mono text-[10px] text-slate-400">{pt.country}</span>
                    <span>{pt.city}</span>
                  </span>
                  <span className="font-mono text-[11px] text-slate-300 shrink-0">{pt.count}</span>
                </div>
                <div className="w-full h-1.5 bg-slate-800 rounded-full overflow-hidden">
                  <div
                    className={`h-full rounded-full ${pt.live ? "bg-emerald-400" : "bg-indigo-500"}`}
                    style={{ width: `${Math.max(4, Math.round((pt.count / maxCount) * 100))}%` }}
                  />
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
"##
    .to_string()
}

pub fn generate_admin_users_route_ts(proj_dir: &Path, has_prisma: bool) -> String {
    if !has_prisma {
        return r#"// Auto-generated by Axiom Forge — Users CRM API (No-Prisma fallback).
import { NextResponse } from "next/server";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  return NextResponse.json({ supported: false, users: [], total: 0, hasPlanField: false, planFieldName: null });
}

export async function PATCH(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  return NextResponse.json({ error: "Prisma User model not configured" }, { status: 400 });
}
"#
        .to_string();
    }

    let models = read_prisma_models(proj_dir);
    let Some(user_model) = find_model_ci(&models, "User") else {
        return r#"// Auto-generated by Axiom Forge — Users CRM API (No User model in schema.prisma).
import { NextResponse } from "next/server";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  return NextResponse.json({ supported: false, users: [], total: 0, hasPlanField: false, planFieldName: null });
}
"#
        .to_string();
    };

    let accessor = lower_first(&user_model.name);
    let has_name = model_has_field(user_model, "name");
    let has_role = model_has_field(user_model, "role");
    let has_created = model_has_field(user_model, "createdAt");
    let plan_field_opt = ["plan", "tier", "planTier", "subscriptionTier"]
        .iter()
        .find(|f| model_has_field(user_model, f))
        .copied();

    let mut select_fields = vec!["id: true".to_string(), "email: true".to_string()];
    if has_name {
        select_fields.push("name: true".to_string());
    }
    if has_role {
        select_fields.push("role: true".to_string());
    }
    if let Some(pf) = plan_field_opt {
        select_fields.push(format!("{}: true", pf));
    }
    if has_created {
        select_fields.push("createdAt: true".to_string());
    }
    let select_obj = select_fields.join(", ");
    let order_by = if has_created {
        "orderBy: { createdAt: \"desc\" },"
    } else {
        ""
    };

    let role_update_block = if has_role {
        "if (typeof body.role === \"string\" && body.role.trim()) data.role = body.role.trim();"
    } else {
        ""
    };
    let plan_update_block = if let Some(pf) = plan_field_opt {
        format!(
            "if (typeof body.plan === \"string\" && body.plan.trim()) data.{} = body.plan.trim();",
            pf
        )
    } else {
        String::new()
    };
    let plan_field_json = match plan_field_opt {
        Some(pf) => format!("\"{}\"", pf),
        None => "null".to_string(),
    };
    let has_plan_bool = if plan_field_opt.is_some() { "true" } else { "false" };
    let search_filter = if has_name {
        "const where = q ? { OR: [{ email: { contains: q } }, { name: { contains: q } }] } : {};"
    } else {
        "const where = q ? { email: { contains: q } } : {};"
    };

    format!(
        r#"// Auto-generated by Axiom Forge — Super-Admin Users CRM API.
import {{ NextResponse }} from "next/server";
import {{ prisma }} from "@/lib/prisma";
import {{ requireSuperAdmin }} from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {{
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {{
    return NextResponse.json({{ error: "Unauthorized" }}, {{ status: 401 }});
  }}
  const url = new URL(request.url);
  const q = (url.searchParams.get("q") || "").trim();
  const limit = Math.min(200, Math.max(10, Number(url.searchParams.get("limit") || 50)));

  try {{
    {search_filter}
    const [users, total] = await Promise.all([
      prisma.{accessor}.findMany({{
        where: where as Record<string, unknown>,
        select: {{ {select_obj} }},
        {order_by}
        take: limit,
      }}),
      prisma.{accessor}.count({{ where: where as Record<string, unknown> }}),
    ]);
    return NextResponse.json({{
      supported: true,
      users,
      total,
      hasRoleField: {has_role_bool},
      hasPlanField: {has_plan_bool},
      planFieldName: {plan_field_json},
    }});
  }} catch (err) {{
    return NextResponse.json({{
      supported: false,
      users: [],
      total: 0,
      error: err instanceof Error ? err.message : "Failed to load users",
    }});
  }}
}}

export async function PATCH(request: Request) {{
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {{
    return NextResponse.json({{ error: "Unauthorized" }}, {{ status: 401 }});
  }}
  const body = (await request.json().catch(() => null)) as {{
    userId?: string;
    role?: string;
    plan?: string;
  }} | null;
  if (!body?.userId) {{
    return NextResponse.json({{ error: "userId is required" }}, {{ status: 400 }});
  }}

  const data: Record<string, unknown> = {{}};
  {role_update_block}
  {plan_update_block}
  if (Object.keys(data).length === 0) {{
    return NextResponse.json({{ error: "No updatable fields provided" }}, {{ status: 400 }});
  }}

  try {{
    const updated = await prisma.{accessor}.update({{
      where: {{ id: String(body.userId) }},
      data,
      select: {{ {select_obj} }},
    }});

    await prisma.adminAuditLog
      .create({{
        data: {{
          actorEmail: actor.email,
          actorRole: actor.role,
          action: "USER_UPDATED",
          targetType: "User",
          targetId: String(body.userId),
          details: JSON.stringify(data),
        }},
      }})
      .catch(() => {{}});

    return NextResponse.json({{ ok: true, user: updated }});
  }} catch (err) {{
    return NextResponse.json(
      {{ error: err instanceof Error ? err.message : "Failed to update user" }},
      {{ status: 400 }}
    );
  }}
}}
"#,
        search_filter = search_filter,
        accessor = accessor,
        select_obj = select_obj,
        order_by = order_by,
        has_role_bool = if has_role { "true" } else { "false" },
        has_plan_bool = has_plan_bool,
        plan_field_json = plan_field_json,
        role_update_block = role_update_block,
        plan_update_block = plan_update_block,
    )
}

pub fn generate_admin_operations_route_ts(has_prisma: bool) -> String {
    if has_prisma {
        r#"// Auto-generated by Axiom Forge — Admin Audit Log, Support Inbox & Maintenance API.
import { NextResponse } from "next/server";
import { prisma } from "@/lib/prisma";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  let auditLogs: Array<Record<string, unknown>> = [];
  let inquiries: Array<Record<string, unknown>> = [];
  try {
    auditLogs = (await prisma.adminAuditLog.findMany({
      orderBy: { createdAt: "desc" },
      take: 50,
    })) as Array<Record<string, unknown>>;
  } catch {}
  try {
    inquiries = (await prisma.supportInquiry.findMany({
      orderBy: { createdAt: "desc" },
      take: 50,
    })) as Array<Record<string, unknown>>;
  } catch {}

  const mem = process.memoryUsage();
  return NextResponse.json({
    auditLogs,
    inquiries,
    runtime: {
      nodeVersion: process.version,
      uptimeSec: Math.round(process.uptime()),
      memoryMb: Math.round(mem.rss / (1024 * 1024)),
      platform: process.platform,
      dbMode: "prisma",
    },
  });
}

export async function PATCH(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }
  const body = (await request.json().catch(() => null)) as { id?: string; status?: string } | null;
  if (!body?.id || !body?.status) {
    return NextResponse.json({ error: "id and status are required" }, { status: 400 });
  }
  const status = ["open", "in_progress", "resolved"].includes(body.status) ? body.status : "open";
  const updated = await prisma.supportInquiry.update({
    where: { id: body.id },
    data: { status },
  });
  await prisma.adminAuditLog
    .create({
      data: {
        actorEmail: actor.email,
        actorRole: actor.role,
        action: "INQUIRY_UPDATED",
        targetType: "SupportInquiry",
        targetId: body.id,
        details: JSON.stringify({ status }),
      },
    })
    .catch(() => {});
  return NextResponse.json({ ok: true, inquiry: updated });
}

export async function POST(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }
  const body = (await request.json().catch(() => null)) as { action?: string; days?: number } | null;
  if (body?.action === "purge_old_analytics") {
    const days = Math.max(7, Math.min(365, Number(body.days || 90)));
    const cutoff = new Date(Date.now() - days * 86_400_000);
    const result = await prisma.analyticsEvent.deleteMany({
      where: { createdAt: { lt: cutoff } },
    });
    await prisma.adminAuditLog
      .create({
        data: {
          actorEmail: actor.email,
          actorRole: actor.role,
          action: "ANALYTICS_PURGED",
          targetType: "AnalyticsEvent",
          details: JSON.stringify({ days, deleted: result.count }),
        },
      })
      .catch(() => {});
    return NextResponse.json({ ok: true, deleted: result.count });
  }
  return NextResponse.json({ error: "Unknown action" }, { status: 400 });
}
"#
        .to_string()
    } else {
        r#"// Auto-generated by Axiom Forge — Admin Operations API (No-Prisma fallback).
import { NextResponse } from "next/server";
import fs from "fs";
import path from "path";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const LOG_PATH = path.join(process.cwd(), ".axiom-analytics.ndjson");

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  const mem = process.memoryUsage();
  return NextResponse.json({
    auditLogs: [],
    inquiries: [],
    runtime: {
      nodeVersion: process.version,
      uptimeSec: Math.round(process.uptime()),
      memoryMb: Math.round(mem.rss / (1024 * 1024)),
      platform: process.platform,
      dbMode: "ndjson_file",
    },
  });
}

export async function POST(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  const body = (await request.json().catch(() => null)) as { action?: string } | null;
  if (body?.action === "purge_old_analytics") {
    if (fs.existsSync(LOG_PATH)) fs.writeFileSync(LOG_PATH, "", "utf8");
    return NextResponse.json({ ok: true, deleted: 0 });
  }
  return NextResponse.json({ error: "Unknown action" }, { status: 400 });
}
"#
        .to_string()
    }
}

pub fn generate_admin_export_route_ts(proj_dir: &Path, has_prisma: bool) -> String {
    if !has_prisma {
        return r#"// Auto-generated by Axiom Forge — RFC-4180 CSV Export API (File fallback).
import { NextResponse } from "next/server";
import fs from "fs";
import path from "path";
import { requireSuperAdmin } from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const LOG_PATH = path.join(process.cwd(), ".axiom-analytics.ndjson");
const csvCell = (v: unknown) => `"${String(v ?? "").replace(/"/g, '""')}"`;

export async function GET(request: Request) {
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  const lines = fs.existsSync(LOG_PATH) ? fs.readFileSync(LOG_PATH, "utf8").split("\n").filter(Boolean) : [];
  const header = "createdAt,eventType,path,country,city,device,browser,utmSource,utmCampaign\n";
  const rows = lines
    .map((l) => {
      try {
        const e = JSON.parse(l);
        return [e.createdAt, e.eventType, e.path, e.country, e.city, e.device, e.browser, e.utmSource, e.utmCampaign]
          .map(csvCell)
          .join(",");
      } catch {
        return null;
      }
    })
    .filter(Boolean)
    .join("\n");
  return new Response(header + rows, {
    headers: {
      "Content-Type": "text/csv; charset=utf-8",
      "Content-Disposition": 'attachment; filename="analytics-export.csv"',
    },
  });
}
"#
        .to_string();
    }

    let models = read_prisma_models(proj_dir);
    let user_export_code = if let Some(um) = find_model_ci(&models, "User") {
        let accessor = lower_first(&um.name);
        let role_sel = if model_has_field(um, "role") { ", role: true" } else { "" };
        format!(
            r#"const rows = await prisma.{}.findMany({{ select: {{ id: true, email: true{} }}, take: 5000 }});
    const header = "id,email,role\n";
    const body = rows.map((r) => [r.id, r.email, (r as Record<string, unknown>).role ?? ""].map(csvCell).join(",")).join("\n");
    return new Response(header + body, {{
      headers: {{ "Content-Type": "text/csv; charset=utf-8", "Content-Disposition": 'attachment; filename="users-export.csv"' }},
    }});"#,
            accessor, role_sel
        )
    } else {
        r#"return new Response("id,email\n", { headers: { "Content-Type": "text/csv; charset=utf-8", "Content-Disposition": 'attachment; filename="users-export.csv"' } });"#.to_string()
    };

    format!(
        r#"// Auto-generated by Axiom Forge — RFC-4180 CSV Export API.
import {{ NextResponse }} from "next/server";
import {{ prisma }} from "@/lib/prisma";
import {{ requireSuperAdmin }} from "@/lib/admin-guard";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const csvCell = (v: unknown) => `"${{String(v ?? "").replace(/"/g, '""')}}"`;

export async function GET(request: Request) {{
  const actor = await requireSuperAdmin(request);
  if (!actor.authorized) {{
    return NextResponse.json({{ error: "Unauthorized" }}, {{ status: 401 }});
  }}
  const url = new URL(request.url);
  const type = url.searchParams.get("type") || "analytics";
  const range = url.searchParams.get("range") || "30d";
  const days = range === "7d" ? 7 : range === "90d" ? 90 : 30;
  const since = new Date(Date.now() - days * 86_400_000);

  if (type === "users") {{
    {user_export_code}
  }}

  if (type === "audit") {{
    const rows = await prisma.adminAuditLog.findMany({{ orderBy: {{ createdAt: "desc" }}, take: 2000 }});
    const header = "createdAt,actorEmail,actorRole,action,targetType,targetId,details\n";
    const body = rows
      .map((r) => [r.createdAt.toISOString(), r.actorEmail, r.actorRole, r.action, r.targetType, r.targetId, r.details].map(csvCell).join(","))
      .join("\n");
    return new Response(header + body, {{
      headers: {{ "Content-Type": "text/csv; charset=utf-8", "Content-Disposition": 'attachment; filename="audit-export.csv"' }},
    }});
  }}

  const events = await prisma.analyticsEvent.findMany({{
    where: {{ createdAt: {{ gte: since }} }},
    orderBy: {{ createdAt: "desc" }},
    take: 5000,
  }});
  const header = "createdAt,eventType,path,country,city,geoProvider,device,browser,utmSource,utmCampaign,referrer,label\n";
  const body = events
    .map((e) =>
      [e.createdAt.toISOString(), e.eventType, e.path, e.country, e.city, e.geoProvider, e.device, e.browser, e.utmSource, e.utmCampaign, e.referrer, e.label]
        .map(csvCell)
        .join(",")
    )
    .join("\n");
  return new Response(header + body, {{
    headers: {{ "Content-Type": "text/csv; charset=utf-8", "Content-Disposition": 'attachment; filename="analytics-export.csv"' }},
  }});
}}
"#,
        user_export_code = user_export_code
    )
}

pub fn generate_super_admin_dashboard_tsx() -> String {
    r##""use client";

import React, { useCallback, useEffect, useState } from "react";
import GeoGlobeMap, { GeoPoint } from "@/components/admin/GeoGlobeMap";

interface OverviewData {
  meta: { range: string; hasPrisma: boolean; hasAuth: boolean; actor: string | null; generatedAt: string };
  traffic: {
    totalViews: number;
    uniqueSessions: number;
    liveVisitors5m: number;
    bounceRate: number;
    avgScrollDepth: number;
    dailySeries: Array<{ date: string; views: number; unique: number }>;
  };
  geoPoints: GeoPoint[];
  referrers: Array<{ source: string; count: number }>;
  utmCampaigns: Array<{ campaign: string; count: number }>;
  funnel: Array<{ step: string; count: number }>;
  topPages: Array<{ path: string; views: number }>;
  topClicks: Array<{ label: string; count: number }>;
  devices: Array<{ name: string; count: number }>;
  browsers?: Array<{ name: string; count: number }>;
  tiers: Array<{ name: string; count: number }>;
  revenue: { mrrUsd: number; arrUsd: number; arpuUsd: number; totalUsers: number };
  systemHealth: {
    errors24h: number;
    modelCounts: Array<{ model: string; count: number }>;
    recentErrors: Array<{ path: string; message: string; createdAt: string }>;
  };
}

interface FlagItem {
  key: string;
  enabled: boolean;
  description: string;
  value: string;
}

interface UserRow {
  id: string;
  email: string;
  name?: string | null;
  role?: string | null;
  plan?: string | null;
  tier?: string | null;
  planTier?: string | null;
  subscriptionTier?: string | null;
  createdAt?: string;
}

interface OpsData {
  auditLogs: Array<{ id: string; actorEmail?: string | null; action: string; targetType?: string | null; targetId?: string | null; details?: string | null; createdAt: string }>;
  inquiries: Array<{ id: string; name?: string | null; email: string; subject?: string | null; message: string; status: string; createdAt: string }>;
  runtime: { nodeVersion: string; uptimeSec: number; memoryMb: number; platform: string; dbMode: string };
}

type TabKey = "overview" | "behavior" | "users" | "flags" | "inbox" | "health";

const TABS: Array<{ id: TabKey; label: string }> = [
  { id: "overview", label: "Overview & Globe" },
  { id: "behavior", label: "Acquisition & Behavior" },
  { id: "users", label: "Plans & Users CRM" },
  { id: "flags", label: "Feature Flags & Banner" },
  { id: "inbox", label: "Inbox & Audit Log" },
  { id: "health", label: "System Health & DB" },
];

export default function SuperAdminDashboard() {
  const [tab, setTab] = useState<TabKey>("overview");
  const [range, setRange] = useState<"7d" | "30d" | "90d">("30d");
  const [overview, setOverview] = useState<OverviewData | null>(null);
  const [flags, setFlags] = useState<FlagItem[]>([]);
  const [bannerDraft, setBannerDraft] = useState("");
  const [usersData, setUsersData] = useState<{ supported: boolean; users: UserRow[]; total: number; hasRoleField?: boolean; hasPlanField?: boolean; planFieldName?: string | null } | null>(null);
  const [userSearch, setUserSearch] = useState("");
  const [ops, setOps] = useState<OpsData | null>(null);
  const [loading, setLoading] = useState(true);
  const [unauthorized, setUnauthorized] = useState(false);
  const [accessKeyInput, setAccessKeyInput] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const loadAll = useCallback(async (selectedRange = range) => {
    setLoading(true);
    try {
      const [ovRes, flRes, opRes] = await Promise.all([
        fetch(`/api/admin/overview?range=${selectedRange}`),
        fetch("/api/admin/flags"),
        fetch("/api/admin/operations"),
      ]);
      if (ovRes.status === 401) {
        setUnauthorized(true);
        return;
      }
      setUnauthorized(false);
      if (ovRes.ok) setOverview(await ovRes.json());
      if (flRes.ok) {
        const fd = await flRes.json();
        setFlags(fd.flags || []);
        const bt = (fd.flags || []).find((f: FlagItem) => f.key === "global_banner_text");
        setBannerDraft(bt?.value || "");
      }
      if (opRes.ok) setOps(await opRes.json());
    } finally {
      setLoading(false);
    }
  }, [range]);

  const loadUsers = useCallback(async (q = userSearch) => {
    const res = await fetch(`/api/admin/users?q=${encodeURIComponent(q)}&limit=100`);
    if (res.ok) setUsersData(await res.json());
  }, [userSearch]);

  useEffect(() => {
    loadAll(range);
  }, [range, loadAll]);

  useEffect(() => {
    if (tab === "users" && !unauthorized) {
      loadUsers(userSearch);
    }
  }, [tab, unauthorized, loadUsers, userSearch]);

  const handleUnlockWithKey = () => {
    if (!accessKeyInput.trim()) return;
    document.cookie = `axon_admin_key=${encodeURIComponent(accessKeyInput.trim())}; path=/; SameSite=Lax`;
    loadAll(range);
  };

  const handleToggleFlag = async (flag: FlagItem) => {
    const res = await fetch("/api/admin/flags", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ key: flag.key, enabled: !flag.enabled, value: flag.value }),
    });
    if (res.ok) {
      setNotice(`Flag "${flag.key}" set to ${!flag.enabled ? "ON" : "OFF"}.`);
      loadAll(range);
    }
  };

  const handleSaveBanner = async () => {
    const res = await fetch("/api/admin/flags", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ key: "global_banner_text", enabled: true, value: bannerDraft }),
    });
    if (res.ok) {
      setNotice("Global banner text saved.");
      loadAll(range);
    }
  };

  const handleUpdateUser = async (userId: string, patch: { role?: string; plan?: string }) => {
    const res = await fetch("/api/admin/users", {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ userId, ...patch }),
    });
    if (res.ok) {
      setNotice("User updated and recorded in audit log.");
      loadUsers(userSearch);
    }
  };

  const handleUpdateInquiry = async (id: string, status: string) => {
    const res = await fetch("/api/admin/operations", {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id, status }),
    });
    if (res.ok) {
      setNotice(`Inquiry marked as ${status}.`);
      loadAll(range);
    }
  };

  const handlePurgeAnalytics = async () => {
    const res = await fetch("/api/admin/operations", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action: "purge_old_analytics", days: 90 }),
    });
    if (res.ok) {
      const data = await res.json();
      setNotice(`Purged ${data.deleted || 0} analytics events older than 90 days.`);
      loadAll(range);
    }
  };

  if (unauthorized) {
    return (
      <div className="min-h-screen bg-slate-950 text-white flex items-center justify-center p-6">
        <div className="max-w-md w-full rounded-2xl bg-slate-900 border border-slate-800 p-6 space-y-4">
          <h1 className="text-xl font-bold">Super-Admin Business OS</h1>
          <p className="text-xs text-slate-400">
            Sign in with a <code className="text-indigo-300">SUPER_ADMIN</code> account or enter your <code className="text-indigo-300">ADMIN_ACCESS_KEY</code>.
          </p>
          <div className="flex gap-2">
            <input
              type="password"
              value={accessKeyInput}
              onChange={(e) => setAccessKeyInput(e.target.value)}
              placeholder="ADMIN_ACCESS_KEY"
              className="flex-1 rounded-lg bg-slate-950 border border-slate-700 px-3 py-2 text-sm"
            />
            <button
              type="button"
              onClick={handleUnlockWithKey}
              className="px-4 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-sm font-medium"
            >
              Unlock
            </button>
          </div>
          <a href="/login" className="block text-center text-xs text-indigo-400 hover:text-indigo-300">
            Go to Sign In →
          </a>
        </div>
      </div>
    );
  }

  const maxDaily = Math.max(1, ...(overview?.traffic.dailySeries.map((d) => d.views) || [1]));
  const maxFunnel = Math.max(1, overview?.funnel[0]?.count || 1);

  return (
    <div className="min-h-screen bg-slate-950 text-slate-100 p-4 sm:p-6 lg:p-8">
      <div className="max-w-7xl mx-auto space-y-6">
        {/* Top Bar */}
        <header className="flex flex-col md:flex-row md:items-center justify-between gap-4 border-b border-slate-800 pb-4">
          <div>
            <div className="flex items-center gap-2.5">
              <span className="inline-flex h-2.5 w-2.5 rounded-full bg-emerald-400 animate-pulse" />
              <h1 className="text-2xl font-bold text-white">Super-Admin Business OS</h1>
              <span className="text-[11px] px-2 py-0.5 rounded-full bg-indigo-500/15 border border-indigo-500/30 text-indigo-300">
                {overview?.traffic.liveVisitors5m ?? 0} live now
              </span>
            </div>
            <p className="text-xs text-slate-400 mt-1">
              Zero-Edge provider-aware analytics · User CRM · Feature Flags · System Observability
            </p>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            <div className="inline-flex rounded-lg bg-slate-900 border border-slate-800 p-0.5 text-xs">
              {(["7d", "30d", "90d"] as const).map((r) => (
                <button
                  key={r}
                  type="button"
                  onClick={() => setRange(r)}
                  className={`px-3 py-1.5 rounded-md ${range === r ? "bg-indigo-600 text-white font-medium" : "text-slate-400 hover:text-white"}`}
                >
                  {r}
                </button>
              ))}
            </div>
            <a
              href={`/api/admin/export?type=analytics&range=${range}`}
              className="px-3 py-1.5 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200 hover:bg-slate-800"
            >
              Export CSV
            </a>
            <button
              type="button"
              onClick={() => loadAll(range)}
              className="px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-medium text-white"
            >
              {loading ? "Refreshing..." : "Refresh"}
            </button>
          </div>
        </header>

        {notice && (
          <div className="flex items-center justify-between px-4 py-2.5 rounded-xl bg-emerald-500/10 border border-emerald-500/30 text-xs text-emerald-300">
            <span>{notice}</span>
            <button type="button" onClick={() => setNotice(null)} className="font-semibold">✕</button>
          </div>
        )}

        {/* Navigation Tabs */}
        <nav className="flex gap-1.5 overflow-x-auto pb-1">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className={`px-3.5 py-2 rounded-xl text-xs font-medium whitespace-nowrap border transition ${
                tab === t.id
                  ? "bg-indigo-500/20 border-indigo-400/60 text-white"
                  : "bg-slate-900/70 border-slate-800 text-slate-400 hover:text-white hover:border-slate-700"
              }`}
            >
              {t.label}
            </button>
          ))}
        </nav>

        {/* TAB 1: Overview & Globe */}
        {tab === "overview" && (
          <div className="space-y-6">
            <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3">
              {[
                { label: "Total Views", val: overview?.traffic.totalViews ?? 0, accent: "text-white" },
                { label: "Unique Visitors", val: overview?.traffic.uniqueSessions ?? 0, accent: "text-indigo-300" },
                { label: "Live Now (5m)", val: overview?.traffic.liveVisitors5m ?? 0, accent: "text-emerald-300" },
                { label: "Registered Users", val: overview?.revenue.totalUsers ?? 0, accent: "text-sky-300" },
                { label: "Bounce Rate", val: `${overview?.traffic.bounceRate ?? 0}%`, accent: "text-amber-300" },
                { label: "Avg Scroll", val: `${overview?.traffic.avgScrollDepth ?? 0}%`, accent: "text-violet-300" },
              ].map((kpi) => (
                <div key={kpi.label} className="rounded-2xl bg-slate-900/80 border border-slate-800 p-4">
                  <p className="text-[11px] text-slate-400">{kpi.label}</p>
                  <p className={`text-2xl font-bold mt-1 ${kpi.accent}`}>{kpi.val}</p>
                </div>
              ))}
            </div>

            <GeoGlobeMap geoPoints={overview?.geoPoints || []} />

            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
              {/* Daily Traffic Bar Chart */}
              <div className="lg:col-span-2 rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
                <h3 className="text-sm font-semibold text-white">Traffic Trend ({range})</h3>
                <div className="flex items-end gap-1.5 h-44 pt-4">
                  {(overview?.traffic.dailySeries || []).length === 0 ? (
                    <p className="text-xs text-slate-500 m-auto">No daily traffic data yet.</p>
                  ) : (
                    overview!.traffic.dailySeries.map((d) => (
                      <div key={d.date} className="flex-1 flex flex-col items-center gap-1 group">
                        <div
                          className="w-full rounded-t bg-indigo-500/80 group-hover:bg-emerald-400 transition-all min-h-[4px]"
                          style={{ height: `${Math.max(3, Math.round((d.views / maxDaily) * 140))}px` }}
                          title={`${d.date}: ${d.views} views (${d.unique} unique)`}
                        />
                        <span className="text-[9px] text-slate-500 truncate max-w-full">{d.date.slice(5)}</span>
                      </div>
                    ))
                  )}
                </div>
              </div>

              {/* Conversion Funnel */}
              <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
                <h3 className="text-sm font-semibold text-white">Conversion Funnel</h3>
                <div className="space-y-3 pt-2">
                  {(overview?.funnel || []).map((step) => {
                    const pct = Math.min(100, Math.round((step.count / maxFunnel) * 100));
                    return (
                      <div key={step.step} className="space-y-1">
                        <div className="flex items-center justify-between text-xs">
                          <span className="text-slate-300">{step.step}</span>
                          <span className="font-mono text-white">
                            {step.count} <span className="text-slate-500">({pct}%)</span>
                          </span>
                        </div>
                        <div className="h-2.5 bg-slate-800 rounded-full overflow-hidden">
                          <div className="h-full bg-gradient-to-r from-indigo-500 to-emerald-400" style={{ width: `${Math.max(4, pct)}%` }} />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
        )}

        {/* TAB 2: Acquisition & Behavior */}
        {tab === "behavior" && (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            {[
              { title: "Top Pages", rows: (overview?.topPages || []).map((p) => ({ k: p.path, v: p.views })) },
              { title: "Top CTA Clicks (data-track)", rows: (overview?.topClicks || []).map((c) => ({ k: c.label, v: c.count })) },
              { title: "Referrers", rows: (overview?.referrers || []).map((r) => ({ k: r.source, v: r.count })) },
              { title: "UTM Campaigns", rows: (overview?.utmCampaigns || []).map((u) => ({ k: u.campaign, v: u.count })) },
              { title: "Devices", rows: (overview?.devices || []).map((d) => ({ k: d.name, v: d.count })) },
              { title: "Browsers", rows: (overview?.browsers || []).map((b) => ({ k: b.name, v: b.count })) },
            ].map((card) => (
              <div key={card.title} className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
                <h3 className="text-sm font-semibold text-white">{card.title}</h3>
                {card.rows.length === 0 ? (
                  <p className="text-xs text-slate-500">No data captured yet.</p>
                ) : (
                  <div className="space-y-2">
                    {card.rows.map((row) => (
                      <div key={row.k} className="flex items-center justify-between text-xs border-b border-slate-800/70 pb-1.5 last:border-0">
                        <span className="font-mono text-slate-300 truncate pr-3">{row.k}</span>
                        <span className="font-mono font-semibold text-indigo-300 shrink-0">{row.v}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}

        {/* TAB 3: Plans & Users CRM */}
        {tab === "users" && (
          <div className="space-y-4">
            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <div className="flex items-center justify-between flex-wrap gap-2">
                <h3 className="text-sm font-semibold text-white">Plans & Tier Distribution</h3>
                <a href="/api/admin/export?type=users" className="text-xs text-indigo-400 hover:text-indigo-300">
                  Export Users CSV →
                </a>
              </div>
              {(overview?.tiers || []).length === 0 ? (
                <p className="text-xs text-slate-500">No subscription/tier fields detected yet.</p>
              ) : (
                <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                  {overview!.tiers.map((t) => (
                    <div key={t.name} className="rounded-xl bg-slate-950/70 border border-slate-800 p-3">
                      <p className="text-[11px] text-slate-400 uppercase">{t.name}</p>
                      <p className="text-xl font-bold text-white mt-0.5">{t.count}</p>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <div className="flex items-center justify-between gap-3 flex-wrap">
                <h3 className="text-sm font-semibold text-white">Users ({usersData?.total ?? 0})</h3>
                <input
                  type="text"
                  value={userSearch}
                  onChange={(e) => setUserSearch(e.target.value)}
                  placeholder="Search email or name..."
                  className="rounded-lg bg-slate-950 border border-slate-700 px-3 py-1.5 text-xs w-64"
                />
              </div>
              {!usersData?.supported ? (
                <p className="text-xs text-slate-500">No Prisma User model found for this project.</p>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full text-left text-xs border-collapse">
                    <thead>
                      <tr className="border-b border-slate-800 text-slate-400">
                        <th className="py-2 pr-3">Email</th>
                        <th className="py-2 pr-3">Name</th>
                        {usersData.hasRoleField && <th className="py-2 pr-3">Role</th>}
                        {usersData.hasPlanField && <th className="py-2 pr-3">Plan</th>}
                      </tr>
                    </thead>
                    <tbody>
                      {usersData.users.map((u) => {
                        const planVal =
                          u.plan || u.tier || u.planTier || u.subscriptionTier || "FREE";
                        return (
                          <tr key={u.id} className="border-b border-slate-800/60 last:border-0">
                            <td className="py-2 pr-3 font-mono text-slate-200">{u.email}</td>
                            <td className="py-2 pr-3 text-slate-400">{u.name || "—"}</td>
                            {usersData.hasRoleField && (
                              <td className="py-2 pr-3">
                                <select
                                  value={u.role || "USER"}
                                  onChange={(e) => handleUpdateUser(u.id, { role: e.target.value })}
                                  className="rounded bg-slate-950 border border-slate-700 px-2 py-1 text-xs"
                                >
                                  <option value="USER">USER</option>
                                  <option value="ADMIN">ADMIN</option>
                                  <option value="SUPER_ADMIN">SUPER_ADMIN</option>
                                </select>
                              </td>
                            )}
                            {usersData.hasPlanField && (
                              <td className="py-2 pr-3">
                                <input
                                  defaultValue={planVal}
                                  onBlur={(e) => {
                                    if (e.target.value !== planVal) handleUpdateUser(u.id, { plan: e.target.value });
                                  }}
                                  className="rounded bg-slate-950 border border-slate-700 px-2 py-1 text-xs w-28"
                                />
                              </td>
                            )}
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </div>
        )}

        {/* TAB 4: Feature Flags & Banner */}
        {tab === "flags" && (
          <div className="space-y-4">
            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <h3 className="text-sm font-semibold text-white">Runtime Feature Flags (Zero Redeploy)</h3>
              <div className="space-y-2.5">
                {flags
                  .filter((f) => f.key !== "global_banner_text")
                  .map((f) => (
                    <div key={f.key} className="flex items-center justify-between gap-4 rounded-xl bg-slate-950/60 border border-slate-800 p-3.5">
                      <div>
                        <p className="text-xs font-mono font-semibold text-white">{f.key}</p>
                        <p className="text-[11px] text-slate-400">{f.description}</p>
                      </div>
                      <button
                        type="button"
                        onClick={() => handleToggleFlag(f)}
                        className={`px-3 py-1 rounded-full text-xs font-semibold border transition ${
                          f.enabled
                            ? "bg-emerald-500/20 border-emerald-400/50 text-emerald-300"
                            : "bg-slate-800 border-slate-700 text-slate-400"
                        }`}
                      >
                        {f.enabled ? "ON" : "OFF"}
                      </button>
                    </div>
                  ))}
              </div>
            </div>

            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <h3 className="text-sm font-semibold text-white">Global Announcement Banner</h3>
              <div className="flex gap-2">
                <input
                  type="text"
                  value={bannerDraft}
                  onChange={(e) => setBannerDraft(e.target.value)}
                  placeholder="e.g. Scheduled maintenance tonight at 02:00 CET"
                  className="flex-1 rounded-lg bg-slate-950 border border-slate-700 px-3 py-2 text-xs"
                />
                <button
                  type="button"
                  onClick={handleSaveBanner}
                  className="px-4 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 text-xs font-medium text-white"
                >
                  Save Banner Text
                </button>
              </div>
            </div>
          </div>
        )}

        {/* TAB 5: Inbox & Audit Log */}
        {tab === "inbox" && (
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <h3 className="text-sm font-semibold text-white">Support Inquiries</h3>
              {(ops?.inquiries || []).length === 0 ? (
                <p className="text-xs text-slate-500">Inbox is clean.</p>
              ) : (
                <div className="space-y-2.5 max-h-96 overflow-y-auto">
                  {ops!.inquiries.map((inq) => (
                    <div key={inq.id} className="rounded-xl bg-slate-950/60 border border-slate-800 p-3 space-y-1.5 text-xs">
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-semibold text-white">{inq.subject || "Inquiry"}</span>
                        <select
                          value={inq.status}
                          onChange={(e) => handleUpdateInquiry(inq.id, e.target.value)}
                          className="rounded bg-slate-900 border border-slate-700 px-2 py-0.5 text-[11px]"
                        >
                          <option value="open">open</option>
                          <option value="in_progress">in_progress</option>
                          <option value="resolved">resolved</option>
                        </select>
                      </div>
                      <p className="text-slate-400">{inq.message}</p>
                      <p className="text-[10px] text-slate-500 font-mono">{inq.email}</p>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-sm font-semibold text-white">Admin Audit Log</h3>
                <a href="/api/admin/export?type=audit" className="text-xs text-indigo-400 hover:text-indigo-300">
                  Export CSV →
                </a>
              </div>
              {(ops?.auditLogs || []).length === 0 ? (
                <p className="text-xs text-slate-500">No admin actions recorded yet.</p>
              ) : (
                <div className="space-y-2 max-h-96 overflow-y-auto text-xs">
                  {ops!.auditLogs.map((log) => (
                    <div key={log.id} className="border-b border-slate-800/70 pb-2 last:border-0">
                      <div className="flex items-center justify-between">
                        <span className="font-mono text-indigo-300">{log.action}</span>
                        <span className="text-[10px] text-slate-500">{log.createdAt.slice(0, 19).replace("T", " ")}</span>
                      </div>
                      <p className="text-[11px] text-slate-400">
                        {log.actorEmail || "system"} → {log.targetType || ""} {log.targetId || ""}
                      </p>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}

        {/* TAB 6: System Health & DB */}
        {tab === "health" && (
          <div className="space-y-4">
            <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
              {[
                { label: "Node Runtime", val: ops?.runtime.nodeVersion || "—" },
                { label: "Process Uptime", val: `${Math.round((ops?.runtime.uptimeSec || 0) / 60)} min` },
                { label: "RSS Memory", val: `${ops?.runtime.memoryMb || 0} MB` },
                { label: "Errors (24h)", val: overview?.systemHealth.errors24h ?? 0 },
              ].map((m) => (
                <div key={m.label} className="rounded-2xl bg-slate-900/80 border border-slate-800 p-4">
                  <p className="text-[11px] text-slate-400">{m.label}</p>
                  <p className="text-xl font-bold text-white mt-1 font-mono">{m.val}</p>
                </div>
              ))}
            </div>

            <div className="rounded-2xl bg-slate-900/80 border border-slate-800 p-5 space-y-3">
              <div className="flex items-center justify-between flex-wrap gap-2">
                <h3 className="text-sm font-semibold text-white">Prisma Model Row Counts</h3>
                <button
                  type="button"
                  onClick={handlePurgeAnalytics}
                  className="px-3 py-1.5 rounded-lg bg-rose-500/15 border border-rose-500/30 text-xs text-rose-300 hover:bg-rose-500/25"
                >
                  Purge 90d+ Analytics
                </button>
              </div>
              {(overview?.systemHealth.modelCounts || []).length === 0 ? (
                <p className="text-xs text-slate-500">No Prisma database detected ({ops?.runtime.dbMode}).</p>
              ) : (
                <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                  {overview!.systemHealth.modelCounts.map((mc) => (
                    <div key={mc.model} className="rounded-xl bg-slate-950/60 border border-slate-800 p-3">
                      <p className="text-[11px] font-mono text-slate-400">{mc.model}</p>
                      <p className="text-lg font-bold text-emerald-300">{mc.count}</p>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {(overview?.systemHealth.recentErrors || []).length > 0 && (
              <div className="rounded-2xl bg-slate-900/80 border border-rose-500/30 p-5 space-y-2">
                <h3 className="text-sm font-semibold text-rose-300">Recent Client / Runtime Errors</h3>
                {overview!.systemHealth.recentErrors.map((err, i) => (
                  <div key={i} className="text-xs border-b border-slate-800 pb-1.5 last:border-0">
                    <span className="font-mono text-slate-400">{err.path}</span> — <span className="text-rose-200">{err.message}</span>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
"##
    .to_string()
}

pub fn generate_admin_page_tsx() -> String {
    r#"// Auto-generated by Axiom Forge — Super-Admin Business OS Page.
import SuperAdminDashboard from "@/components/admin/SuperAdminDashboard";

export const dynamic = "force-dynamic";

export default function SuperAdminBusinessOsPage() {
  return <SuperAdminDashboard />;
}
"#
    .to_string()
}

pub fn collect_ui_and_ops_files(
    proj_dir: &Path,
    has_prisma: bool,
) -> Vec<(&'static str, String)> {
    vec![
        ("src/components/admin/GeoGlobeMap.tsx", generate_geo_globe_map_tsx()),
        ("src/components/admin/SuperAdminDashboard.tsx", generate_super_admin_dashboard_tsx()),
        ("src/app/admin/business-os/page.tsx", generate_admin_page_tsx()),
        ("src/app/api/admin/users/route.ts", generate_admin_users_route_ts(proj_dir, has_prisma)),
        ("src/app/api/admin/operations/route.ts", generate_admin_operations_route_ts(has_prisma)),
        ("src/app/api/admin/export/route.ts", generate_admin_export_route_ts(proj_dir, has_prisma)),
    ]
}
