//! Deterministic DeepTech / ML / Systems workspace templates (`/spec`, `/lab`, `/runtime`),
//! Cargo/PyTorch scaffolding, runtime module reconciler, and `/spec/*.json` schema validator.
//!
//! All structural configuration, JSON-RPC MCP transport framing, spec loaders, hardware guards,
//! and Cargo/Python manifests are generated deterministically (0 LLM tokens), leaving local 7B
//! models focused strictly on domain algorithms, invariants, and neural modules inside the Safe zone.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Returns `true` when `project_type` targets a DeepTech / ML / Systems workspace.
pub fn is_deeptech_project_type(project_type: &str) -> bool {
    matches!(
        project_type.trim().to_ascii_lowercase().as_str(),
        "deeptech-hybrid" | "rust-systems" | "python-ml" | "ml-rust-runtime" | "deeptech"
    )
}

/// Returns `true` when `proj_dir` has an active DeepTech layout (`/runtime`, `/lab`, or `/spec` without Next.js).
pub fn is_deeptech_project_dir(proj_dir: &Path) -> bool {
    if proj_dir.join("runtime").join("Cargo.toml").is_file() {
        return true;
    }
    if proj_dir.join("lab").join("pyproject.toml").is_file() {
        return true;
    }
    proj_dir.join("spec").is_dir() && !proj_dir.join("next.config.js").is_file()
}

/// Shared `CARGO_TARGET_DIR` cache path under local app data so `candle`, `sqlparser`,
/// `blake3`, and workspace tests reuse compiled dependencies across generated projects.
pub fn shared_deeptech_target_dir() -> PathBuf {
    let base = crate::project::get_base_dir();
    base.parent()
        .map(|p| p.join("deeptech-target-cache"))
        .unwrap_or_else(|| std::env::temp_dir().join("axiom-forge-deeptech-target-cache"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeepTechScaffoldOptions {
    pub project_name: String,
    pub topology: String,
    pub include_control_plane_ui: bool,
    pub rust_crates: Vec<String>,
    pub python_packages: Vec<String>,
    pub invariants: Vec<String>,
}

impl DeepTechScaffoldOptions {
    pub fn has_rust_runtime(&self) -> bool {
        self.topology != "python-ml"
    }

    pub fn has_python_lab(&self) -> bool {
        self.topology != "rust-systems"
    }
}

fn normalize_topology(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "rust-systems" | "rust_systems" => "rust-systems".to_string(),
        "python-ml" | "python_ml" => "python-ml".to_string(),
        _ => "deeptech-hybrid".to_string(),
    }
}

fn sanitize_pkg_or_crate_list(arr: Option<&Vec<Value>>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(items) = arr else {
        return out;
    };
    for v in items {
        let Some(raw) = v.as_str() else { continue };
        let clean = raw.trim().to_ascii_lowercase();
        let valid = !clean.is_empty()
            && clean.len() <= 64
            && clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if valid && !out.contains(&clean) {
            out.push(clean);
        }
    }
    out
}

pub fn extract_deeptech_options(manifest: &Value, project_name: &str, project_type: &str) -> DeepTechScaffoldOptions {
    let dt = manifest
        .get("softwareSpecs")
        .and_then(|s| s.get("deepTechSpec"));

    let raw_topology = dt
        .and_then(|d| d.get("runtimeTopology"))
        .and_then(|v| v.as_str())
        .or_else(|| manifest.get("runtimeTopology").and_then(|v| v.as_str()))
        .unwrap_or(project_type);

    let include_control_plane_ui = dt
        .and_then(|d| d.get("includeControlPlaneUi"))
        .and_then(|v| v.as_bool())
        .or_else(|| {
            manifest
                .get("includeControlPlaneUi")
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(false);

    let rust_crates = sanitize_pkg_or_crate_list(dt.and_then(|d| d.get("rustCrates")).and_then(|v| v.as_array()));
    let python_packages =
        sanitize_pkg_or_crate_list(dt.and_then(|d| d.get("pythonPackages")).and_then(|v| v.as_array()));

    let invariants = dt
        .and_then(|d| d.get("invariants"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .take(24)
                .collect()
        })
        .unwrap_or_default();

    DeepTechScaffoldOptions {
        project_name: project_name.to_string(),
        topology: normalize_topology(raw_topology),
        include_control_plane_ui,
        rust_crates,
        python_packages,
        invariants,
    }
}

fn to_snake_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !slug.is_empty() {
            slug.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = slug.trim_matches('_').to_string();
    if trimmed.is_empty() || trimmed.chars().next().map_or(true, |c| c.is_ascii_digit()) {
        format!("axiom_{}", trimmed)
    } else {
        trimmed
    }
}

fn to_kebab_slug(raw: &str) -> String {
    to_snake_slug(raw).replace('_', "-")
}

pub fn render_workspace_cargo_toml(opts: &DeepTechScaffoldOptions) -> String {
    let members = if opts.include_control_plane_ui {
        "[\n    \"runtime\",\n    \"control-plane/src-tauri\",\n]"
    } else {
        "[\n    \"runtime\",\n]"
    };
    format!(
        "[workspace]\nresolver = \"2\"\nmembers = {}\n",
        members
    )
}

pub fn render_runtime_cargo_toml(opts: &DeepTechScaffoldOptions) -> String {
    let base_slug = to_kebab_slug(&opts.project_name);
    let crate_name = if base_slug.ends_with("-runtime") {
        base_slug
    } else {
        format!("{}-runtime", base_slug)
    };
    let lib_name = to_snake_slug(&crate_name);
    let desc = opts.project_name.replace('"', "'");

    let needs_ml = opts.topology == "deeptech-hybrid"
        || opts
            .rust_crates
            .iter()
            .any(|c| c.contains("candle") || c == "safetensors");
    let needs_rusqlite = opts.rust_crates.iter().any(|c| c == "rusqlite");

    let mut deps = String::from(
        r#"serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "1"
anyhow = "1"
tokio = { version = "1", features = ["full"] }
chrono = { version = "0.4", features = ["serde"] }
blake3 = "1.5"
hex = "0.4"
regex = "1"
sqlparser = "0.50"
"#,
    );

    if needs_ml {
        deps.push_str(
            "candle-core = \"0.8\"\ncandle-nn = \"0.8\"\nsafetensors = \"0.4\"\n",
        );
    }
    if needs_rusqlite {
        deps.push_str("rusqlite = { version = \"0.32\", features = [\"bundled\"] }\n");
    }

    format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
description = "{desc} — Deterministic Systems Runtime"
edition = "2021"

[lib]
name = "{lib_name}"
path = "src/lib.rs"

[features]
default = []
cuda = []

[dependencies]
{deps}"#,
        crate_name = crate_name,
        desc = desc,
        lib_name = lib_name,
        deps = deps
    )
}

pub fn render_runtime_spec_loader_rs() -> String {
    r#"//! Canonical `/spec/*.json` contract loader shared identically with Python `/lab`.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// Resolves the canonical `/spec` directory using `SPEC_DIR` env override or walking up from CWD/CARGO_MANIFEST_DIR.
pub fn resolve_spec_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("SPEC_DIR") {
        let p = PathBuf::from(explicit);
        if p.is_dir() {
            return p;
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let mut cursor: Option<&Path> = Some(cwd.as_path());
        for _ in 0..4 {
            if let Some(dir) = cursor {
                let candidate = dir.join("spec");
                if candidate.is_dir() {
                    return candidate;
                }
                cursor = dir.parent();
            }
        }
    }

    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.join("spec"))
        .unwrap_or_else(|| PathBuf::from("spec"))
}

/// Loads and parses a canonical JSON schema/contract file from `/spec`.
pub fn load_spec_json(file_name: &str) -> Result<Value, String> {
    if file_name.contains("..") || file_name.contains('/') || file_name.contains('\\') {
        return Err(format!("Invalid spec file name '{}'", file_name));
    }
    let path = resolve_spec_dir().join(file_name);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read spec file '{}': {}", path.display(), e))?;
    serde_json::from_str::<Value>(&raw)
        .map_err(|e| format!("Invalid JSON in spec file '{}': {}", path.display(), e))
}

/// Lists all `.json` schema filenames currently present inside `/spec`.
pub fn list_spec_files() -> Result<Vec<String>, String> {
    let dir = resolve_spec_dir();
    let entries = std::fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read spec directory '{}': {}", dir.display(), e))?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                files.push(name.to_string());
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_path_traversal_in_spec_loader() {
        let err = load_spec_json("../Cargo.toml").unwrap_err();
        assert!(err.contains("Invalid spec file name"));
    }
}
"#
    .to_string()
}

pub fn render_runtime_mcp_transport_rs() -> String {
    r##"//! Deterministic JSON-RPC 2.0 MCP tool transport & schema-checked dispatcher.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type McpToolHandler = Box<dyn Fn(Value) -> Result<Value, String> + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    pub irreversibility_tier: u8,
    pub requires_hitl: bool,
    pub input_schema: Value,
}

pub struct McpToolRegistry {
    definitions: BTreeMap<String, McpToolDefinition>,
    handlers: BTreeMap<String, McpToolHandler>,
}

impl Default for McpToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl McpToolRegistry {
    pub fn new() -> Self {
        Self {
            definitions: BTreeMap::new(),
            handlers: BTreeMap::new(),
        }
    }

    pub fn register<F>(&mut self, def: McpToolDefinition, handler: F)
    where
        F: Fn(Value) -> Result<Value, String> + Send + Sync + 'static,
    {
        let name = def.name.clone();
        self.definitions.insert(name.clone(), def);
        self.handlers.insert(name, Box::new(handler));
    }

    pub fn list_tools(&self) -> Vec<McpToolDefinition> {
        self.definitions.values().cloned().collect()
    }

    pub fn handle_request(&self, req: JsonRpcRequest) -> JsonRpcResponse {
        let id = req.id.unwrap_or(Value::Null);
        match req.method.as_str() {
            "tools/list" => JsonRpcResponse {
                jsonrpc: "2.0".to_string(),
                id,
                result: Some(serde_json::json!({ "tools": self.list_tools() })),
                error: None,
            },
            "tools/call" => {
                let tool_name = req
                    .params
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = req
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Default::default()));
                let Some(handler) = self.handlers.get(tool_name) else {
                    return JsonRpcResponse {
                        jsonrpc: "2.0".to_string(),
                        id,
                        result: None,
                        error: Some(JsonRpcError {
                            code: -32601,
                            message: format!("Unknown MCP tool '{}'", tool_name),
                        }),
                    };
                };
                match handler(args) {
                    Ok(output) => JsonRpcResponse {
                        jsonrpc: "2.0".to_string(),
                        id,
                        result: Some(output),
                        error: None,
                    },
                    Err(err_msg) => JsonRpcResponse {
                        jsonrpc: "2.0".to_string(),
                        id,
                        result: None,
                        error: Some(JsonRpcError {
                            code: -32001,
                            message: err_msg,
                        }),
                    },
                }
            }
            other => JsonRpcResponse {
                jsonrpc: "2.0".to_string(),
                id,
                result: None,
                error: Some(JsonRpcError {
                    code: -32601,
                    message: format!("Unsupported JSON-RPC method '{}'", other),
                }),
            },
        }
    }

    pub fn parse_and_dispatch(&self, raw_line: &str) -> String {
        match serde_json::from_str::<JsonRpcRequest>(raw_line) {
            Ok(req) => serde_json::to_string(&self.handle_request(req)).unwrap_or_default(),
            Err(e) => serde_json::to_string(&JsonRpcResponse {
                jsonrpc: "2.0".to_string(),
                id: Value::Null,
                result: None,
                error: Some(JsonRpcError {
                    code: -32700,
                    message: format!("Parse error: {}", e),
                }),
            })
            .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_tools_list_and_call() {
        let mut reg = McpToolRegistry::new();
        reg.register(
            McpToolDefinition {
                name: "health.ping".to_string(),
                description: "Read-only diagnostics ping".to_string(),
                irreversibility_tier: 1,
                requires_hitl: false,
                input_schema: serde_json::json!({ "type": "object" }),
            },
            |args| Ok(serde_json::json!({ "ok": true, "echo": args })),
        );

        let listed = reg.parse_and_dispatch(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
        assert!(listed.contains("health.ping"));

        let called = reg.parse_and_dispatch(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"health.ping","arguments":{"x":1}}}"#,
        );
        assert!(called.contains("\"ok\":true"));
    }
}
"##
    .to_string()
}

pub fn render_runtime_lib_rs(module_names: &[String]) -> String {
    let mut sorted: Vec<String> = module_names
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s != "lib"
                && s != "main"
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !s.chars().next().map_or(true, |c| c.is_ascii_digit())
        })
        .collect();
    sorted.sort();
    sorted.dedup();

    let mut out = String::from("//! Runtime crate root — auto-reconciled module exports.\n\n");
    for m in &sorted {
        out.push_str(&format!("pub mod {};\n", m));
    }
    out
}

fn merge_python_packages(opts: &DeepTechScaffoldOptions) -> Vec<String> {
    let mut pkgs: Vec<String> = vec![
        "torch>=2.2.0".to_string(),
        "safetensors>=0.4.3".to_string(),
        "tokenizers>=0.19.0".to_string(),
        "pydantic>=2.6.0".to_string(),
        "pytest>=8.0.0".to_string(),
    ];
    for extra in &opts.python_packages {
        let base = extra.split(['>', '<', '=', '~']).next().unwrap_or(extra).trim();
        let already = pkgs.iter().any(|p| {
            p.split(['>', '<', '=', '~'])
                .next()
                .unwrap_or(p)
                .eq_ignore_ascii_case(base)
        });
        if !already && !base.is_empty() {
            pkgs.push(extra.clone());
        }
    }
    pkgs
}

pub fn render_lab_pyproject_toml(opts: &DeepTechScaffoldOptions) -> String {
    let pkg_name = format!("{}-lab", to_kebab_slug(&opts.project_name));
    let desc = opts.project_name.replace('"', "'");
    let deps = merge_python_packages(opts)
        .into_iter()
        .map(|d| format!("    \"{}\",", d))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"[build-system]
requires = ["setuptools>=68.0"]
build-backend = "setuptools.build_meta"

[project]
name = "{pkg_name}"
version = "0.1.0"
description = "{desc} — PyTorch Training & Invariant Lab"
requires-python = ">=3.10"
dependencies = [
{deps}
]

[tool.pytest.ini_options]
testpaths = ["tests"]
pythonpath = ["."]
"#,
        pkg_name = pkg_name,
        desc = desc,
        deps = deps
    )
}

pub fn render_lab_requirements_txt(opts: &DeepTechScaffoldOptions) -> String {
    let mut out = merge_python_packages(opts).join("\n");
    out.push('\n');
    out
}

pub fn render_lab_hardware_guard_py() -> String {
    r#"""Deterministic GPU/CPU Hardware Guard with graceful degradation when torch is absent."""

from __future__ import annotations

from dataclasses import dataclass

try:
    import torch  # type: ignore

    TORCH_AVAILABLE = True
except ImportError:  # pragma: no cover
    torch = None
    TORCH_AVAILABLE = False


INSTALL_HINT = "pip install torch safetensors tokenizers pydantic pytest"


@dataclass(frozen=True)
class HardwareProfile:
    device: str
    torch_available: bool
    cuda_available: bool
    vram_budget_mb: int
    dtype_name: str
    recommendation: str | None = None


def install_hint() -> str:
    return INSTALL_HINT


def detect_hardware_profile(max_vram_mb: int = 5500) -> HardwareProfile:
    if not TORCH_AVAILABLE or torch is None:
        return HardwareProfile(
            device="cpu",
            torch_available=False,
            cuda_available=False,
            vram_budget_mb=0,
            dtype_name="float32",
            recommendation=f"PyTorch is not installed; running syntax/AST checks only. Install with: {INSTALL_HINT}",
        )

    if torch.cuda.is_available():
        props = torch.cuda.get_device_properties(0)
        total_mb = int(props.total_memory // (1024 * 1024))
        capped_mb = min(total_mb, max_vram_mb)
        dtype_name = "bfloat16" if torch.cuda.is_bf16_supported() else "float16"
        return HardwareProfile(
            device="cuda:0",
            torch_available=True,
            cuda_available=True,
            vram_budget_mb=capped_mb,
            dtype_name=dtype_name,
            recommendation=None,
        )

    return HardwareProfile(
        device="cpu",
        torch_available=True,
        cuda_available=False,
        vram_budget_mb=0,
        dtype_name="float32",
        recommendation=None,
    )


def select_device() -> str:
    return detect_hardware_profile().device
"#
    .to_string()
}

pub fn render_lab_spec_loader_py() -> String {
    r#"""Canonical `/spec/*.json` contract loader mirroring `runtime/src/spec_loader.rs`."""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any


def resolve_spec_dir() -> Path:
    explicit = os.environ.get("SPEC_DIR")
    if explicit:
        p = Path(explicit)
        if p.is_dir():
            return p

    lab_root = Path(__file__).resolve().parent
    for candidate in (lab_root.parent / "spec", Path.cwd() / "spec"):
        if candidate.is_dir():
            return candidate
    return lab_root.parent / "spec"


def load_spec_json(file_name: str) -> Any:
    if ".." in file_name or "/" in file_name or "\\" in file_name:
        raise ValueError(f"Invalid spec file name: {file_name}")
    target = resolve_spec_dir() / file_name
    if not target.is_file():
        raise FileNotFoundError(f"Canonical spec file not found: {target}")
    return json.loads(target.read_text(encoding="utf-8"))


def list_spec_files() -> list[str]:
    spec_dir = resolve_spec_dir()
    if not spec_dir.is_dir():
        return []
    return sorted(p.name for p in spec_dir.iterdir() if p.is_file() and p.suffix == ".json")
"#
    .to_string()
}

/// Returns deterministic scaffold file contents (0 LLM tokens) for recognized DeepTech infra paths.
/// Returns `None` for domain `.rs`/`.py` modules or `spec/*.json` contracts so the LLM generates them with scoped contracts.
pub fn render_deeptech_deterministic_file(
    proj_dir: &Path,
    opts: &DeepTechScaffoldOptions,
    rel_path: &str,
) -> Option<String> {
    let norm = rel_path
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_ascii_lowercase();

    match norm.as_str() {
        "cargo.toml" if opts.has_rust_runtime() => Some(render_workspace_cargo_toml(opts)),
        "runtime/cargo.toml" if opts.has_rust_runtime() => Some(render_runtime_cargo_toml(opts)),
        "runtime/src/spec_loader.rs" if opts.has_rust_runtime() => Some(render_runtime_spec_loader_rs()),
        "runtime/src/mcp_transport.rs" if opts.has_rust_runtime() => {
            Some(render_runtime_mcp_transport_rs())
        }
        "runtime/src/lib.rs" if opts.has_rust_runtime() => {
            let mut modules = vec!["spec_loader".to_string(), "mcp_transport".to_string()];
            if let Ok(entries) = std::fs::read_dir(proj_dir.join("runtime").join("src")) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            if stem != "lib" && stem != "main" {
                                modules.push(stem.to_string());
                            }
                        }
                    } else if path.is_dir() && path.join("mod.rs").is_file() {
                        if let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) {
                            modules.push(dir_name.to_string());
                        }
                    }
                }
            }
            Some(render_runtime_lib_rs(&modules))
        }
        "lab/pyproject.toml" if opts.has_python_lab() => Some(render_lab_pyproject_toml(opts)),
        "lab/requirements.txt" if opts.has_python_lab() => Some(render_lab_requirements_txt(opts)),
        "lab/hardware_guard.py" if opts.has_python_lab() => Some(render_lab_hardware_guard_py()),
        "lab/spec_loader.py" if opts.has_python_lab() => Some(render_lab_spec_loader_py()),
        _ => None,
    }
}

/// Scans `runtime/src/*.rs` (and `*/mod.rs`), prunes dead external `mod <missing>;` declarations,
/// and synchronizes `pub mod <stem>;` exports inside `runtime/src/lib.rs`.
pub fn reconcile_deeptech_runtime_modules(proj_dir: &Path) -> usize {
    let src_dir = proj_dir.join("runtime").join("src");
    if !src_dir.is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&src_dir) else {
        return 0;
    };

    let mut modules = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if stem != "lib" && stem != "main" {
                    modules.push(stem.to_string());
                }
            }
        } else if path.is_dir() && path.join("mod.rs").is_file() {
            if let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) {
                modules.push(dir_name.to_string());
            }
        }
    }
    modules.sort();
    modules.dedup();
    let valid_set: std::collections::HashSet<String> = modules.iter().cloned().collect();

    let rendered = render_runtime_lib_rs(&modules);
    let lib_path = src_dir.join("lib.rs");
    let existing = std::fs::read_to_string(&lib_path).unwrap_or_default();

    // If an authored lib.rs already exists, prune dead `mod <missing>;` lines while keeping
    // inline `mod tests { ... }` / custom items, and append any missing `pub mod <name>;` lines.
    if !existing.trim().is_empty() && !existing.starts_with("//! Runtime crate root") {
        let re_ext_mod = regex::Regex::new(
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;\s*$",
        )
        .ok();
        let mut kept_lines: Vec<&str> = Vec::new();
        let mut removed = 0usize;
        for line in existing.lines() {
            if let Some(mod_name) = re_ext_mod
                .as_ref()
                .and_then(|re| re.captures(line))
                .map(|c| c[1].to_string())
            {
                if !valid_set.contains(&mod_name) {
                    removed += 1;
                    continue;
                }
            }
            kept_lines.push(line);
        }

        let mut updated = kept_lines.join("\n");
        if existing.ends_with('\n') && !updated.ends_with('\n') {
            updated.push('\n');
        }

        let mut added = 0usize;
        for m in &modules {
            let decl = format!("mod {};", m);
            if !updated.contains(&decl) {
                if !updated.is_empty() && !updated.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push_str(&format!("pub mod {};\n", m));
                added += 1;
            }
        }
        if (added + removed) > 0 && std::fs::write(&lib_path, updated).is_ok() {
            return added + removed;
        }
        return 0;
    }

    if existing != rendered && std::fs::write(&lib_path, &rendered).is_ok() {
        return 1;
    }
    0
}

/// Ensures all canonical DeepTech workspace directories and missing deterministic infrastructure files exist on disk.
/// Never overwrites authored files.
pub fn ensure_deeptech_scaffold(proj_dir: &Path, opts: &DeepTechScaffoldOptions) {
    let _ = std::fs::create_dir_all(proj_dir.join("spec"));

    let write_if_missing_or_empty = |path: &Path, content: String| {
        let needs_write = !path.is_file()
            || std::fs::read_to_string(path)
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
        if needs_write {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, content);
        }
    };

    if opts.has_rust_runtime() {
        let _ = std::fs::create_dir_all(proj_dir.join("runtime").join("src"));
        write_if_missing_or_empty(&proj_dir.join("Cargo.toml"), render_workspace_cargo_toml(opts));
        write_if_missing_or_empty(
            &proj_dir.join("runtime").join("Cargo.toml"),
            render_runtime_cargo_toml(opts),
        );
        write_if_missing_or_empty(
            &proj_dir.join("runtime").join("src").join("spec_loader.rs"),
            render_runtime_spec_loader_rs(),
        );
        write_if_missing_or_empty(
            &proj_dir.join("runtime").join("src").join("mcp_transport.rs"),
            render_runtime_mcp_transport_rs(),
        );
        reconcile_deeptech_runtime_modules(proj_dir);
    }

    if opts.has_python_lab() {
        let lab_dir = proj_dir.join("lab");
        let _ = std::fs::create_dir_all(lab_dir.join("models"));
        let _ = std::fs::create_dir_all(lab_dir.join("tests"));
        write_if_missing_or_empty(&lab_dir.join("pyproject.toml"), render_lab_pyproject_toml(opts));
        write_if_missing_or_empty(
            &lab_dir.join("requirements.txt"),
            render_lab_requirements_txt(opts),
        );
        write_if_missing_or_empty(
            &lab_dir.join("hardware_guard.py"),
            render_lab_hardware_guard_py(),
        );
        write_if_missing_or_empty(&lab_dir.join("spec_loader.py"), render_lab_spec_loader_py());
        write_if_missing_or_empty(&lab_dir.join("__init__.py"), String::from("\"\"\"DeepTech training lab.\"\"\"\n"));
        write_if_missing_or_empty(&lab_dir.join("models").join("__init__.py"), String::from("\"\"\"Neural models package.\"\"\"\n"));
    }
}

/// Validates every `.json` contract inside `/spec` for syntax and non-empty object/array payloads.
pub fn validate_spec_json_files(proj_dir: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    let spec_dir = proj_dir.join("spec");
    if !spec_dir.is_dir() {
        warnings.push("Missing canonical `/spec` directory.".to_string());
        return warnings;
    }

    let Ok(entries) = std::fs::read_dir(&spec_dir) else {
        warnings.push("Unable to read `/spec` directory.".to_string());
        return warnings;
    };

    let mut json_count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        json_count += 1;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.json");
        let Ok(raw) = std::fs::read_to_string(&path) else {
            warnings.push(format!("spec/{}: unreadable file", name));
            continue;
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) if map.is_empty() => {
                warnings.push(format!("spec/{}: empty JSON object", name));
            }
            Ok(Value::Array(arr)) if arr.is_empty() => {
                warnings.push(format!("spec/{}: empty JSON array", name));
            }
            Ok(Value::Object(_)) | Ok(Value::Array(_)) => {}
            Ok(_) => {
                warnings.push(format!("spec/{}: root value must be JSON object or array", name));
            }
            Err(err) => {
                warnings.push(format!("spec/{}: invalid JSON ({})", name, err));
            }
        }
    }

    if json_count == 0 {
        warnings.push("No `.json` contract files found in `/spec`.".to_string());
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deeptech_detection_options_and_scaffold() {
        assert!(is_deeptech_project_type("deeptech-hybrid"));
        assert!(is_deeptech_project_type("rust-systems"));
        assert!(is_deeptech_project_type("python-ml"));
        assert!(!is_deeptech_project_type("tauri"));
        assert!(!is_deeptech_project_type("nextjs"));

        // Default manifest stays strictly headless (include_control_plane_ui == false)
        let headless_manifest = serde_json::json!({
            "projectType": "deeptech-hybrid",
            "softwareSpecs": {
                "deepTechSpec": {
                    "runtimeTopology": "deeptech-hybrid",
                    "rustCrates": ["candle-core", "blake3", "sqlparser"],
                    "pythonPackages": ["torch", "safetensors"]
                }
            }
        });
        let opts = extract_deeptech_options(&headless_manifest, "Axon Onto Core", "deeptech-hybrid");
        assert_eq!(opts.topology, "deeptech-hybrid");
        assert!(!opts.include_control_plane_ui);
        assert!(opts.has_rust_runtime() && opts.has_python_lab());

        // Explicit UI opt-in puts control-plane/src-tauri in workspace Cargo.toml
        let ui_manifest = serde_json::json!({
            "projectType": "rust-systems",
            "includeControlPlaneUi": true
        });
        let ui_opts = extract_deeptech_options(&ui_manifest, "Guard Engine", "rust-systems");
        assert!(ui_opts.include_control_plane_ui);
        assert!(ui_opts.has_rust_runtime() && !ui_opts.has_python_lab());
        assert!(render_workspace_cargo_toml(&ui_opts).contains("\"control-plane/src-tauri\""));

        let dir = std::env::temp_dir().join(format!("axiom_dt_scaffold_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        ensure_deeptech_scaffold(&dir, &opts);
        assert!(is_deeptech_project_dir(&dir));

        let root_cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(!root_cargo.contains("control-plane"), "Headless workspace must omit UI crate");
        let rt_cargo = std::fs::read_to_string(dir.join("runtime/Cargo.toml")).unwrap();
        assert!(rt_cargo.contains("candle-core") && rt_cargo.contains("blake3") && rt_cargo.contains("sqlparser"));
        assert!(!rt_cargo.contains("prisma") && !rt_cargo.contains("electron"));

        // Add custom domain module and verify lib.rs auto-reconciliation + deterministic lib.rs render
        std::fs::write(dir.join("runtime/src/constitution.rs"), "pub const ART_01: &str = \"Human Inviolability\";\n").unwrap();
        let det_lib = render_deeptech_deterministic_file(&dir, &opts, "runtime/src/lib.rs").unwrap();
        assert!(det_lib.contains("pub mod constitution;") && det_lib.contains("pub mod spec_loader;"));

        let updated = reconcile_deeptech_runtime_modules(&dir);
        assert!(updated >= 1);
        let lib_rs = std::fs::read_to_string(dir.join("runtime/src/lib.rs")).unwrap();
        assert!(lib_rs.contains("pub mod constitution;") && lib_rs.contains("pub mod spec_loader;") && lib_rs.contains("pub mod mcp_transport;"));

        // Verify custom lib.rs keeps custom code & inline tests while pruning nonexistent external `mod ghost;`
        std::fs::write(
            dir.join("runtime/src/lib.rs"),
            "pub mod ghost_module;\nmod missing_helper;\npub fn health_ok() -> bool { true }\n#[cfg(test)]\nmod tests { #[test] fn ok() {} }\n",
        )
        .unwrap();
        let pruned = reconcile_deeptech_runtime_modules(&dir);
        assert!(pruned >= 2);
        let repaired_lib = std::fs::read_to_string(dir.join("runtime/src/lib.rs")).unwrap();
        assert!(!repaired_lib.contains("ghost_module") && !repaired_lib.contains("missing_helper"));
        assert!(repaired_lib.contains("pub fn health_ok()") && repaired_lib.contains("mod tests"));
        assert!(repaired_lib.contains("pub mod constitution;"));

        // Verify hardware_guard.py contains graceful install hint & no-torch fallback
        let hw_guard = std::fs::read_to_string(dir.join("lab/hardware_guard.py")).unwrap();
        assert!(hw_guard.contains("TORCH_AVAILABLE = False") && hw_guard.contains("pip install torch"));

        // Verify spec validator catches broken/missing JSON vs passes valid JSON
        assert!(!validate_spec_json_files(&dir).is_empty());
        std::fs::write(dir.join("spec/constitution_articles.json"), r#"{"articles":["ART_01"]}"#).unwrap();
        assert!(validate_spec_json_files(&dir).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
