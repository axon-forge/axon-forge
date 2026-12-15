use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

fn default_widget_placement() -> String {
    "floating_drawer_and_root_layout".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DigitalTwinEmbedSpec {
    pub enabled: bool,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub embed_url: String,
    #[serde(default)]
    pub iframe_html: String,
    #[serde(default = "default_widget_placement")]
    pub widget_placement: String,
    #[serde(default)]
    pub implementation_instructions: Vec<String>,
}

/// Validates that the embed URL uses a safe HTTP(S) origin and contains no injection characters.
pub fn is_safe_embed_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return false;
    }
    let low = trimmed.to_lowercase();
    let valid_scheme = low.starts_with("https://")
        || low.starts_with("http://localhost")
        || low.starts_with("http://127.0.0.1");
    if !valid_scheme {
        return false;
    }
    !trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '"' | '\'' | '<' | '>' | '`' | '\\')
    })
}

/// Extracts, validates, and persists `.axiom/digital_twin.json` from `manifest.digitalTwinEmbed`
/// (or `manifest.softwareSpecs.digitalTwinEmbed`) strictly for Web targets when `enabled === true`.
pub fn resolve_and_save_digital_twin(
    proj_dir: &Path,
    manifest: &Value,
    resolved_platform: &str,
) -> Option<DigitalTwinEmbedSpec> {
    let dt_path = proj_dir.join(".axiom/digital_twin.json");
    if !resolved_platform.eq_ignore_ascii_case("web") {
        if dt_path.is_file() {
            let _ = std::fs::remove_file(&dt_path);
        }
        return None;
    }

    let raw_spec = manifest
        .get("digitalTwinEmbed")
        .or_else(|| manifest.get("softwareSpecs").and_then(|s| s.get("digitalTwinEmbed")));

    let Some(val) = raw_spec else {
        if dt_path.is_file() {
            let _ = std::fs::remove_file(&dt_path);
        }
        return None;
    };

    let Ok(mut spec) = serde_json::from_value::<DigitalTwinEmbedSpec>(val.clone()) else {
        if dt_path.is_file() {
            let _ = std::fs::remove_file(&dt_path);
        }
        return None;
    };

    spec.embed_url = spec.embed_url.trim().to_string();
    spec.slug = spec.slug.trim().to_string();

    if !spec.enabled || !is_safe_embed_url(&spec.embed_url) {
        if dt_path.is_file() {
            let _ = std::fs::remove_file(&dt_path);
        }
        return None;
    }

    let _ = std::fs::create_dir_all(proj_dir.join(".axiom"));
    if let Ok(json) = serde_json::to_string_pretty(&spec) {
        let _ = std::fs::write(&dt_path, json);
    }
    Some(spec)
}

pub fn load_digital_twin_config(proj_dir: &Path) -> Option<DigitalTwinEmbedSpec> {
    let raw = std::fs::read_to_string(proj_dir.join(".axiom/digital_twin.json")).ok()?;
    let spec = serde_json::from_str::<DigitalTwinEmbedSpec>(&raw).ok()?;
    if spec.enabled && is_safe_embed_url(&spec.embed_url) {
        Some(spec)
    } else {
        None
    }
}

fn escape_js_double(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', " ")
        .replace('\n', " ")
}

fn escape_tsx_text(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('{', "&#123;")
        .replace('}', "&#125;")
}

/// Generates a zero-dependency client-side floating chat drawer rendering the live Axon Digital Twin iframe.
pub fn render_digital_twin_widget_tsx(cfg: &DigitalTwinEmbedSpec, proj_name: &str) -> String {
    let url_escaped = escape_js_double(&cfg.embed_url);
    let title_safe = escape_tsx_text(if proj_name.trim().is_empty() {
        "AI Business Twin"
    } else {
        proj_name.trim()
    });
    format!(
r##""use client";

import React, {{ useEffect, useState }} from "react";

const FALLBACK_EMBED_URL = "{url_escaped}";
const EMBED_URL = process.env.NEXT_PUBLIC_AXON_TWIN_EMBED_URL || FALLBACK_EMBED_URL;

export function DigitalTwinWidget() {{
  const [open, setOpen] = useState(false);

  useEffect(() => {{
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {{
      if (e.key === "Escape") setOpen(false);
    }};
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }}, [open]);

  if (!EMBED_URL) return null;

  return (
    <div
      data-axiom-component="DigitalTwinWidget"
      data-axiom-file="src/components/DigitalTwinWidget.tsx"
      className="fixed bottom-5 right-5 z-40 flex flex-col items-end gap-3"
    >
      {{open && (
        <div
          role="dialog"
          aria-label="{title_safe} Digital Twin Chat"
          className="w-[380px] max-w-[calc(100vw-2rem)] h-[560px] max-h-[80vh] rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 shadow-2xl overflow-hidden flex flex-col"
        >
          <div className="flex items-center justify-between gap-3 px-4 py-3 border-b border-slate-200 dark:border-slate-800 bg-slate-900 text-white">
            <div className="flex items-center gap-2 min-w-0">
              <span className="inline-block w-2 h-2 rounded-full bg-emerald-400 shrink-0" />
              <span className="text-sm font-semibold truncate">{title_safe} · AI Assistant</span>
            </div>
            <button
              type="button"
              onClick={{() => setOpen(false)}}
              aria-label="Close AI Assistant"
              className="p-1 rounded-lg text-slate-300 hover:text-white hover:bg-slate-800 transition-colors"
            >
              <svg className="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
                <path strokeLinecap="round" strokeLinejoin="round" d="M6 18L18 6M6 6l12 12" />
              </svg>
            </button>
          </div>
          <iframe
            src={{EMBED_URL}}
            title="{title_safe} AI Business Twin"
            className="w-full flex-1 border-0 bg-white"
            allow="clipboard-write"
            loading="lazy"
          />
        </div>
      )}}

      <button
        type="button"
        onClick={{() => setOpen((prev) => !prev)}}
        aria-expanded={{open}}
        aria-label={{open ? "Close AI Business Twin" : "Open AI Business Twin"}}
        className="inline-flex items-center gap-2 rounded-full px-4 py-3 text-sm font-semibold bg-slate-900 hover:bg-slate-800 text-white border border-slate-700 shadow-xl transition-transform hover:scale-105"
      >
        <svg className="w-4 h-4 text-emerald-400 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
          <path strokeLinecap="round" strokeLinejoin="round" d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
        </svg>
        <span>{{open ? "Close Assistant" : "Ask AI Twin"}}</span>
      </button>
    </div>
  );
}}

export default DigitalTwinWidget;
"##
    )
}

fn upsert_env_var(env_path: &Path, key: &str, value: &str, create_if_missing: bool) {
    if !env_path.is_file() && !create_if_missing {
        return;
    }
    let existing = std::fs::read_to_string(env_path).unwrap_or_default();
    let needle = format!("{}=", key);
    if existing.lines().any(|l| l.trim_start().starts_with(&needle)) {
        return;
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!("{}=\"{}\"\n", key, escape_js_double(value)));
    let _ = std::fs::write(env_path, updated);
}

fn ensure_layout_mounts_widget(layout_path: &Path, use_src_alias: bool) {
    let Ok(src) = std::fs::read_to_string(layout_path) else {
        return;
    };
    if src.contains("<DigitalTwinWidget") {
        return;
    }
    let import_line = if use_src_alias {
        "import DigitalTwinWidget from \"@/components/DigitalTwinWidget\";\n"
    } else {
        "import DigitalTwinWidget from \"../components/DigitalTwinWidget\";\n"
    };

    let mut updated = src;
    if !updated.contains("DigitalTwinWidget") {
        if let Some(pos) = updated.rfind("import ") {
            if let Some(nl) = updated[pos..].find('\n') {
                let insert_at = pos + nl + 1;
                updated.insert_str(insert_at, import_line);
            } else {
                updated = format!("{}{}", import_line, updated);
            }
        } else {
            updated = format!("{}{}", import_line, updated);
        }
    }

    if let Some(idx) = updated.rfind("</Providers>") {
        updated.insert_str(idx, "          <DigitalTwinWidget />\n        ");
    } else if let Some(idx) = updated.rfind("</body>") {
        updated.insert_str(idx, "        <DigitalTwinWidget />\n      ");
    }
    let _ = std::fs::write(layout_path, updated);
}

/// Guarantees `.env.example` / `.env.local`, `src/components/DigitalTwinWidget.tsx`, and root `layout.tsx`
/// mount when `digitalTwinEmbed` is enabled in the manifest.
pub fn ensure_digital_twin_embed_files(proj_dir: &Path, proj_name: &str) {
    let Some(cfg) = load_digital_twin_config(proj_dir) else {
        return;
    };

    let uses_src = proj_dir.join("src").is_dir();
    let comp_dir = if uses_src {
        proj_dir.join("src/components")
    } else {
        proj_dir.join("components")
    };
    let _ = std::fs::create_dir_all(&comp_dir);
    let widget_path = comp_dir.join("DigitalTwinWidget.tsx");
    let has_jsx_variant = comp_dir.join("DigitalTwinWidget.jsx").is_file();
    if !widget_path.is_file() && !has_jsx_variant {
        let _ = std::fs::write(&widget_path, render_digital_twin_widget_tsx(&cfg, proj_name));
    } else if widget_path.is_file() {
        if let Ok(cur) = std::fs::read_to_string(&widget_path) {
            if !cur.contains("NEXT_PUBLIC_AXON_TWIN_EMBED_URL") {
                let _ = std::fs::write(&widget_path, render_digital_twin_widget_tsx(&cfg, proj_name));
            }
        }
    }

    upsert_env_var(&proj_dir.join(".env.example"), "NEXT_PUBLIC_AXON_TWIN_EMBED_URL", &cfg.embed_url, true);
    upsert_env_var(&proj_dir.join(".env.local"), "NEXT_PUBLIC_AXON_TWIN_EMBED_URL", &cfg.embed_url, false);

    for rel in ["src/app/layout.tsx", "src/app/layout.jsx", "app/layout.tsx", "app/layout.jsx"] {
        let cand = proj_dir.join(rel);
        if cand.is_file() {
            ensure_layout_mounts_widget(&cand, uses_src || rel.starts_with("src/"));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_proj(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "axiom_dt_{}_{}",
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
    fn resolves_valid_manifest_digital_twin_and_writes_widget_env_and_layout_mount() {
        let dir = temp_proj("valid");
        std::fs::create_dir_all(dir.join("src/app")).unwrap();
        std::fs::write(
            dir.join("src/app/layout.tsx"),
            "import './globals.css';\nexport default function RootLayout({ children }: { children: React.ReactNode }) {\n  return <html><body>{children}</body></html>;\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join(".env.local"), "NEXTAUTH_URL=\"http://localhost:3000\"\n").unwrap();

        let manifest = serde_json::json!({
            "digitalTwinEmbed": {
                "enabled": true,
                "slug": "developer-tool-automated-educ",
                "embedUrl": "https://www.axon-forge.com/en/agent/v/developer-tool-automated-educ",
                "iframeHtml": "<iframe src=\"...\"></iframe>",
                "widgetPlacement": "floating_drawer_and_root_layout",
                "implementationInstructions": ["Mount widget"]
            }
        });
        let saved = resolve_and_save_digital_twin(&dir, &manifest, "web").expect("valid web digital twin");
        assert!(saved.enabled);

        ensure_digital_twin_embed_files(&dir, "DevLearn");

        let widget = std::fs::read_to_string(dir.join("src/components/DigitalTwinWidget.tsx")).unwrap();
        assert!(widget.contains("NEXT_PUBLIC_AXON_TWIN_EMBED_URL"));
        assert!(widget.contains("https://www.axon-forge.com/en/agent/v/developer-tool-automated-educ"));
        assert!(widget.contains("export function DigitalTwinWidget"));

        let env_ex = std::fs::read_to_string(dir.join(".env.example")).unwrap();
        let env_loc = std::fs::read_to_string(dir.join(".env.local")).unwrap();
        assert!(env_ex.contains("NEXT_PUBLIC_AXON_TWIN_EMBED_URL=\"https://www.axon-forge.com/en/agent/v/developer-tool-automated-educ\""));
        assert!(env_loc.contains("NEXT_PUBLIC_AXON_TWIN_EMBED_URL="));

        let layout = std::fs::read_to_string(dir.join("src/app/layout.tsx")).unwrap();
        assert!(layout.contains("import DigitalTwinWidget from \"@/components/DigitalTwinWidget\";"));
        assert!(layout.contains("<DigitalTwinWidget />"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unsafe_embed_urls_and_ignores_non_web_platforms() {
        let dir = temp_proj("unsafe");
        let unsafe_manifest = serde_json::json!({
            "digitalTwinEmbed": {
                "enabled": true,
                "slug": "xss",
                "embedUrl": "javascript:alert(1)"
            }
        });
        assert!(resolve_and_save_digital_twin(&dir, &unsafe_manifest, "web").is_none());

        let desktop_manifest = serde_json::json!({
            "digitalTwinEmbed": {
                "enabled": true,
                "slug": "valid",
                "embedUrl": "https://www.axon-forge.com/en/agent/v/valid"
            }
        });
        assert!(resolve_and_save_digital_twin(&dir, &desktop_manifest, "desktop").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
