//! Safe-Zone 4-Step DeepTech Planner & Algorithmic Contract Injector.
//!
//! Splits monolithic DeepTech/ML/Systems specifications into compact Safe-zone LLM calls
//! (`<= 2,500` prompt tokens each) and persists machine-checkable formulas, constants,
//! tensor dimensions, and invariant stress tests to `.axiom/algorithmic_contracts.json`.

use crate::orchestrator::{
    build_structural_spec_digest, call_ollama_scoped_step, emit_manifest_planner_metric,
    parse_json_array_robust, parse_json_object_robust, save_feature_ledger, FeatureLedger,
    FeatureLedgerItem,
};
use crate::templates_deeptech::DeepTechScaffoldOptions;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmicFormula {
    pub id: String,
    pub name: String,
    pub expression: String,
    #[serde(default)]
    pub target_modules: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmicInvariant {
    pub id: String,
    pub rule: String,
    pub verification: String,
    #[serde(default)]
    pub target_modules: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TensorOrSchemaDimension {
    pub name: String,
    pub shape_or_value: String,
    #[serde(default)]
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileContractBinding {
    pub path: String,
    pub subsystem: String,
    #[serde(default)]
    pub implements: Vec<String>,
    #[serde(default)]
    pub public_symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmicContracts {
    pub project_name: String,
    pub topology: String,
    pub include_control_plane_ui: bool,
    #[serde(default)]
    pub subsystems: Vec<String>,
    #[serde(default)]
    pub formulas: Vec<AlgorithmicFormula>,
    #[serde(default)]
    pub constants: BTreeMap<String, String>,
    #[serde(default)]
    pub dimensions: Vec<TensorOrSchemaDimension>,
    #[serde(default)]
    pub invariants: Vec<AlgorithmicInvariant>,
    #[serde(default)]
    pub file_contracts: Vec<FileContractBinding>,
}

pub fn algorithmic_contracts_path(proj_dir: &Path) -> std::path::PathBuf {
    proj_dir.join(".axiom").join("algorithmic_contracts.json")
}

pub fn save_algorithmic_contracts(proj_dir: &Path, contracts: &AlgorithmicContracts) {
    let path = algorithmic_contracts_path(proj_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(contracts) {
        let _ = std::fs::write(path, json);
    }
}

pub fn load_algorithmic_contracts(proj_dir: &Path) -> Option<AlgorithmicContracts> {
    let raw = std::fs::read_to_string(algorithmic_contracts_path(proj_dir)).ok()?;
    serde_json::from_str::<AlgorithmicContracts>(&raw).ok()
}

/// Deterministic zero-token safety net extracting constitutional articles, test IDs,
/// math formulas, and numeric thresholds directly from Markdown/text specs.
pub fn extract_deterministic_contracts_from_spec(
    raw_spec: &str,
    opts: &DeepTechScaffoldOptions,
) -> AlgorithmicContracts {
    let mut contracts = AlgorithmicContracts {
        project_name: opts.project_name.clone(),
        topology: opts.topology.clone(),
        include_control_plane_ui: opts.include_control_plane_ui,
        subsystems: build_active_subsystems_list(opts),
        ..Default::default()
    };

    let mut seen_ids: HashSet<String> = HashSet::new();

    // 1. Extract ART_XX articles
    if let Ok(re_art) = regex::Regex::new(r"\b(ART_\d{2})\b") {
        for cap in re_art.captures_iter(raw_spec) {
            let id = cap[1].to_string();
            if seen_ids.insert(id.clone()) {
                let snippet = extract_line_snippet(raw_spec, &id);
                contracts.invariants.push(AlgorithmicInvariant {
                    id: id.clone(),
                    rule: snippet,
                    verification: format!("Unit test asserting deterministic {} enforcement", id),
                    target_modules: vec!["constitution".to_string(), "judiciary".to_string()],
                });
            }
        }
    }

    // 2. Extract T1..T20 stress test IDs
    if let Ok(re_test) = regex::Regex::new(r"\b(T(?:1[0-9]|20|[1-9]))\b(?:\s*[:\-—)])") {
        for cap in re_test.captures_iter(raw_spec) {
            let id = cap[1].to_string();
            if seen_ids.insert(id.clone()) {
                let snippet = extract_line_snippet(raw_spec, &id);
                contracts.invariants.push(AlgorithmicInvariant {
                    id,
                    rule: snippet,
                    verification: "Must pass in automated invariant test suite".to_string(),
                    target_modules: vec!["tests".to_string()],
                });
            }
        }
    }

    // 3. Extract $$...$$ math blocks and symbolic formula lines
    if let Ok(re_display_math) = regex::Regex::new(r"(?s)\$\$(.+?)\$\$") {
        for (idx, cap) in re_display_math.captures_iter(raw_spec).enumerate() {
            let expr = cap[1].trim().replace('\n', " ");
            if expr.contains('=') && expr.len() <= 240 {
                let fid = format!("FORMULA_{:02}", idx + 1);
                if !contracts.formulas.iter().any(|f| f.expression == expr) {
                    contracts.formulas.push(AlgorithmicFormula {
                        id: fid,
                        name: infer_formula_name(&expr),
                        expression: expr,
                        target_modules: infer_formula_targets(raw_spec),
                    });
                }
            }
        }
    }

    for line in raw_spec.lines() {
        let t = line.trim();
        let has_symbolic = ["C_act", "c_act", "W_asset", "R_irrev", "S_blast", "P_urgency", "L_ukupno", "L_total"]
            .iter()
            .any(|tok| t.contains(tok));
        if has_symbolic && t.contains('=') && t.len() <= 220 {
            let clean = t.trim_matches('$').trim().to_string();
            if !contracts.formulas.iter().any(|f| f.expression == clean || f.expression.contains(&clean)) {
                let idx = contracts.formulas.len() + 1;
                contracts.formulas.push(AlgorithmicFormula {
                    id: format!("FORMULA_{:02}", idx),
                    name: infer_formula_name(&clean),
                    expression: clean,
                    target_modules: vec!["existence_core".to_string(), "veto_loop".to_string()],
                });
            }
        }
    }

    // 4. Contextual thresholds & tensor/architecture constants
    let low = raw_spec.to_ascii_lowercase();
    if raw_spec.contains("0.85") {
        contracts.constants.insert("IRREVERSIBILITY_HITL_THRESHOLD".to_string(), "0.85".to_string());
    }
    if raw_spec.contains("1.00") || raw_spec.contains("W_asset = 1.0") {
        contracts.constants.insert("W_ASSET_IMMUTABLE_DEFAULT".to_string(), "1.00".to_string());
    }
    if raw_spec.contains("0.10") {
        contracts.constants.insert("MIN_URGENCY_FLOOR".to_string(), "0.10".to_string());
    }
    if raw_spec.contains("30") && (low.contains("ttl") || low.contains("sekund") || low.contains("second")) {
        contracts.constants.insert("VERDICT_TOKEN_TTL_SECS".to_string(), "30".to_string());
    }
    if raw_spec.contains("{{PII_001}}") || low.contains("pii") {
        contracts.constants.insert("PII_PLACEHOLDER_PATTERN".to_string(), "{{PII_001}}".to_string());
    }

    for (token, name, shape, owner) in [
        ("64", "physics_nodes", "64 nodes (Block A:16, Block B:16, Block C:16, D:16)", "physics_core"),
        ("16", "existence_nodes", "16 nodes (E0..E7 inputs -> E8..E15 invariants)", "existence_core"),
        ("32", "ui_ontological_vector", "[f32; 32] ([Block A | Block B])", "lancedb_bridge"),
        ("12288", "bpe_vocab_size", "12288", "tokenizer"),
        ("12.288", "bpe_vocab_size", "12288", "tokenizer"),
    ] {
        if raw_spec.contains(token)
            && !contracts.dimensions.iter().any(|d| d.name == name)
        {
            contracts.dimensions.push(TensorOrSchemaDimension {
                name: name.to_string(),
                shape_or_value: shape.to_string(),
                owner: owner.to_string(),
            });
        }
    }

    // 5. Append user-specified invariants from deepTechSpec
    for (idx, inv) in opts.invariants.iter().enumerate() {
        if !contracts.invariants.iter().any(|i| i.rule == *inv) {
            contracts.invariants.push(AlgorithmicInvariant {
                id: format!("USER_INV_{:02}", idx + 1),
                rule: inv.clone(),
                verification: "Automated test assertion".to_string(),
                target_modules: Vec::new(),
            });
        }
    }

    contracts
}

fn build_active_subsystems_list(opts: &DeepTechScaffoldOptions) -> Vec<String> {
    let mut subs = vec!["spec".to_string()];
    if opts.has_rust_runtime() {
        subs.push("runtime_rust".to_string());
        subs.push("mcp_daemon".to_string());
    }
    if opts.has_python_lab() {
        subs.push("lab_python".to_string());
    }
    if opts.include_control_plane_ui {
        subs.push("control_plane_ui".to_string());
    }
    subs
}

fn extract_line_snippet(text: &str, needle: &str) -> String {
    text.lines()
        .find(|l| l.contains(needle))
        .map(|l| l.trim().chars().take(180).collect::<String>())
        .unwrap_or_else(|| needle.to_string())
}

fn infer_formula_name(expr: &str) -> String {
    if expr.contains("C_act") || expr.contains("C_{\\text{act}}") {
        "Action Destruction Cost & Proportionality".to_string()
    } else if expr.contains("L_ukupno") || expr.contains("\\mathcal{L}") {
        "Back-Projection Composite Training Loss".to_string()
    } else {
        "Symbolic Invariant Equation".to_string()
    }
}

fn infer_formula_targets(raw_spec: &str) -> Vec<String> {
    let mut targets = vec!["existence_core".to_string(), "veto_loop".to_string()];
    if raw_spec.contains("Back-Projection") || raw_spec.contains("Kamenolom") {
        targets.push("hourglass".to_string());
    }
    targets
}

fn normalize_rel_path(p: &str) -> String {
    let mut s = p.trim().replace('\\', "/");
    while s.starts_with("./") || s.starts_with('/') {
        if s.starts_with("./") {
            s = s[2..].to_string();
        } else {
            s = s[1..].to_string();
        }
    }
    s
}

fn is_forbidden_headless_path(low: &str) -> bool {
    low.starts_with("prisma/")
        || low == "schema.prisma"
        || low.starts_with("src/app/")
        || low.starts_with("src/components/")
        || low.starts_with("src/renderer/")
        || low.starts_with("src/hooks/")
        || low.starts_with("src/lib/")
        || low == "package.json"
        || low == "tsconfig.json"
        || low == "main.js"
        || low == "preload.js"
        || low.starts_with("next.config.")
        || low.starts_with("tailwind.config.")
        || low.starts_with("postcss.config.")
}

fn file_sort_bucket(low: &str) -> (u8, String) {
    let tier = if low.starts_with("spec/") && low.ends_with(".json") {
        0
    } else if matches!(
        low,
        "cargo.toml" | "runtime/cargo.toml" | "lab/pyproject.toml" | "lab/requirements.txt"
    ) {
        1
    } else if matches!(
        low,
        "runtime/src/spec_loader.rs"
            | "runtime/src/mcp_transport.rs"
            | "lab/hardware_guard.py"
            | "lab/spec_loader.py"
            | "lab/__init__.py"
            | "lab/models/__init__.py"
    ) {
        2
    } else if low.starts_with("runtime/src/") && low != "runtime/src/lib.rs" && low != "runtime/src/main.rs" {
        3
    } else if low == "runtime/src/lib.rs" || low == "runtime/src/main.rs" || low.starts_with("runtime/") {
        4
    } else if low.starts_with("lab/models/") {
        5
    } else if low.starts_with("lab/") && !low.starts_with("lab/tests/") {
        6
    } else if low.starts_with("lab/tests/") {
        7
    } else {
        8
    };
    (tier, low.to_string())
}

fn canonicalize_module_token(tok: &str) -> &str {
    match tok {
        "logging" | "logger" | "logs" => "log",
        "sanitization" | "sanitizer" | "sanitize" | "sanitiser" => "sanitiz",
        "analysis" | "analyzer" | "analyser" | "analyze" => "analyz",
        "validation" | "validator" | "validate" => "validat",
        "verification" | "verifier" | "verify" => "verif",
        "processing" | "processor" | "process" => "process",
        "loading" | "loader" | "load" => "load",
        "storage" | "storing" | "store" => "stor",
        "tokenization" | "tokenizer" | "tokenize" => "tokeniz",
        "evaluation" | "evaluator" | "evaluate" => "evaluat",
        "enforcement" | "enforcer" | "enforce" => "enforc",
        other => other,
    }
}

fn is_arch_noise_token(tok: &str) -> bool {
    matches!(
        tok,
        "core"
            | "model"
            | "models"
            | "engine"
            | "manager"
            | "service"
            | "handler"
            | "module"
            | "system"
            | "impl"
            | "layer"
            | "contract"
            | "contracts"
            | "schema"
            | "schemas"
    )
}

/// Computes a conservative `(parent_dir, canonical_tokens)` key to catch near-duplicate
/// synonym modules within the same directory (e.g. `audit_logger.rs` vs `audit_logging.rs`,
/// `existence_core.py` vs `existence_model.py`).
pub fn semantic_module_key(rel_path: &str) -> Option<(String, String)> {
    let low = normalize_rel_path(rel_path).to_ascii_lowercase();
    let (parent_dir, file_name) = match low.rsplit_once('/') {
        Some((p, f)) => (p, f),
        None => ("", low.as_str()),
    };
    let (stem, ext) = file_name.rsplit_once('.')?;
    if !matches!(ext, "rs" | "py" | "json" | "ts" | "tsx") {
        return None;
    }
    if matches!(
        stem,
        "lib"
            | "main"
            | "mod"
            | "__init__"
            | "cargo"
            | "pyproject"
            | "requirements"
            | "spec_loader"
            | "hardware_guard"
            | "mcp_transport"
    ) {
        return None;
    }

    let mapped: Vec<String> = stem
        .split(['_', '-'])
        .filter(|t| !t.is_empty())
        .map(|t| canonicalize_module_token(t).to_string())
        .collect();
    if mapped.is_empty() {
        return None;
    }

    let without_noise: Vec<String> = mapped
        .iter()
        .filter(|t| !is_arch_noise_token(t.as_str()))
        .cloned()
        .collect();
    let mut final_tokens = if !without_noise.is_empty() {
        without_noise
    } else {
        mapped
    };
    final_tokens.sort();
    final_tokens.dedup();
    if final_tokens.is_empty() {
        return None;
    }

    Some((parent_dir.to_string(), final_tokens.join("_")))
}

fn merge_string_array_field(target: &mut Value, donor: &Value, key: &str) {
    let Some(donor_arr) = donor.get(key).and_then(|v| v.as_array()) else {
        return;
    };
    if donor_arr.is_empty() {
        return;
    }
    let Some(obj) = target.as_object_mut() else {
        return;
    };
    let entry = obj
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(target_arr) = entry.as_array_mut() {
        for val in donor_arr {
            if let Some(s) = val.as_str() {
                let already = target_arr
                    .iter()
                    .any(|existing| existing.as_str().map_or(false, |e| e.eq_ignore_ascii_case(s)));
                if !already {
                    target_arr.push(Value::String(s.to_string()));
                }
            }
        }
    }
}

/// Filters cross-paradigm leakage (Prisma/Next.js/Electron in headless mode, Python in pure Rust mode, etc.),
/// injects required deterministic DeepTech infra entries, deduplicates exact & morphological synonym paths,
/// and sorts topologically.
pub fn sanitize_deeptech_planned_files(files: Vec<Value>, opts: &DeepTechScaffoldOptions) -> Vec<Value> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut seen_semantic: HashMap<(String, String), usize> = HashMap::new();
    let mut out: Vec<Value> = Vec::new();

    for mut item in files {
        let Some(raw_path) = item.get("path").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
            continue;
        };
        let norm = normalize_rel_path(&raw_path);
        let low = norm.to_ascii_lowercase();
        if low.is_empty() || low == "runtime/src/lib.rs" {
            continue;
        }
        if !opts.include_control_plane_ui
            && (is_forbidden_headless_path(&low) || low.starts_with("control-plane/"))
        {
            continue;
        }
        if !opts.has_python_lab() && (low.starts_with("lab/") || low.ends_with(".py")) {
            continue;
        }
        if !opts.has_rust_runtime()
            && (low.starts_with("runtime/") || low == "cargo.toml" || low.ends_with(".rs"))
        {
            continue;
        }
        if let Some(obj) = item.as_object_mut() {
            obj.insert("path".to_string(), Value::String(norm.clone()));
        }
        if !seen.insert(low.clone()) {
            if let Some(idx) = out.iter().position(|existing| {
                existing
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(|p| normalize_rel_path(p).to_ascii_lowercase() == low)
                    .unwrap_or(false)
            }) {
                merge_string_array_field(&mut out[idx], &item, "implements");
                merge_string_array_field(&mut out[idx], &item, "publicSymbols");
            }
            continue;
        }
        if let Some(sem_key) = semantic_module_key(&low) {
            if let Some(&kept_idx) = seen_semantic.get(&sem_key) {
                merge_string_array_field(&mut out[kept_idx], &item, "implements");
                merge_string_array_field(&mut out[kept_idx], &item, "publicSymbols");
                continue;
            }
            seen_semantic.insert(sem_key, out.len());
        }
        out.push(item);
    }

    let mut required: Vec<(&str, &str, &str)> = Vec::new();
    if opts.has_rust_runtime() {
        required.push(("Cargo.toml", "toml", "Cargo workspace root manifest."));
        required.push(("runtime/Cargo.toml", "toml", "Runtime crate dependencies and CPU/CUDA features."));
        required.push(("runtime/src/spec_loader.rs", "rust", "Canonical /spec JSON loader."));
        required.push(("runtime/src/mcp_transport.rs", "rust", "Deterministic JSON-RPC 2.0 MCP tool transport."));
    }
    if opts.has_python_lab() {
        required.push(("lab/pyproject.toml", "toml", "Python PyTorch training lab package config."));
        required.push(("lab/requirements.txt", "text", "Pinned Python ML dependencies."));
        required.push(("lab/hardware_guard.py", "python", "CPU/CUDA hardware guard with graceful no-torch fallback."));
        required.push(("lab/spec_loader.py", "python", "Canonical /spec JSON loader mirroring Rust runtime."));
    }

    for (req_path, req_lang, req_desc) in required {
        let low = req_path.to_ascii_lowercase();
        if seen.insert(low) {
            out.push(serde_json::json!({
                "path": req_path,
                "description": req_desc,
                "language": req_lang,
                "subsystem": if req_path.starts_with("lab/") { "lab_python" } else { "runtime_rust" }
            }));
        }
    }

    out.sort_by_cached_key(|item| {
        let p = item
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        file_sort_bucket(&p)
    });

    out
}

fn merge_contracts(mut base: AlgorithmicContracts, llm_json: &Value) -> AlgorithmicContracts {
    if let Some(arr) = llm_json.get("formulas").and_then(|v| v.as_array()) {
        for item in arr {
            let expr = item.get("expression").and_then(|v| v.as_str()).unwrap_or("").trim();
            if expr.is_empty() {
                continue;
            }
            if !base.formulas.iter().any(|f| f.expression == expr) {
                let id = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("FORMULA_{:02}", base.formulas.len() + 1));
                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("Formula").to_string();
                let target_modules = item
                    .get("targetModules")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                base.formulas.push(AlgorithmicFormula {
                    id,
                    name,
                    expression: expr.to_string(),
                    target_modules,
                });
            }
        }
    }

    if let Some(obj) = llm_json.get("constants").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let val = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            base.constants.entry(k.clone()).or_insert(val);
        }
    }

    if let Some(arr) = llm_json.get("dimensions").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(name) = item.get("name").and_then(|v| v.as_str()).map(|s| s.trim()) else {
                continue;
            };
            let shape = item
                .get("shapeOrValue")
                .or_else(|| item.get("shape"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() || shape.is_empty() {
                continue;
            }
            if !base.dimensions.iter().any(|d| d.name.eq_ignore_ascii_case(name)) {
                base.dimensions.push(TensorOrSchemaDimension {
                    name: name.to_string(),
                    shape_or_value: shape.to_string(),
                    owner: item.get("owner").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                });
            }
        }
    }

    if let Some(arr) = llm_json.get("invariants").and_then(|v| v.as_array()) {
        for item in arr {
            let rule = item.get("rule").and_then(|v| v.as_str()).unwrap_or("").trim();
            if rule.is_empty() {
                continue;
            }
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("INV_{:02}", base.invariants.len() + 1));
            if !base.invariants.iter().any(|i| i.id == id || i.rule == rule) {
                base.invariants.push(AlgorithmicInvariant {
                    id,
                    rule: rule.to_string(),
                    verification: item
                        .get("verification")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unit invariant test")
                        .to_string(),
                    target_modules: item
                        .get("targetModules")
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                        .unwrap_or_default(),
                });
            }
        }
    }

    base
}

/// Safe-Zone 4-Step DeepTech Manifest Planner:
/// D1 (Subsystems) -> D2 (Algorithmic & Invariant Contracts) -> D3 (Per-Subsystem File Blueprints) -> Sanitize/Order.
#[allow(clippy::too_many_arguments)]
pub async fn run_deeptech_scoped_manifest_planning(
    client: &reqwest::Client,
    model_id: &str,
    name: &str,
    project_description: &str,
    opts: &DeepTechScaffoldOptions,
    software_specs_block: &str,
    orig_files: &[Value],
    feature_ledger: &mut FeatureLedger,
    proj_dir: &Path,
) -> Option<Vec<Value>> {
    let distilled_desc: String = project_description.chars().take(800).collect();
    let full_spec_text = format!("{}\n{}", project_description, software_specs_block);
    let distilled_spec = build_structural_spec_digest(&full_spec_text, 3200);

    // ── Step D1: Subsystem & Feature Decomposition ─────────────────────────────────────
    let t_d1 = std::time::Instant::now();
    let d1_sys = "You are a Senior Systems & ML Architect. Respond ONLY with a raw JSON object. No markdown fences.";
    let d1_usr = format!(
        "Project: {} (topology={}, controlPlaneUi={})\nOverview: {}\nSpec Digest:\n{}\n\nExtract the exact DeepTech architecture as JSON:\n{{\n  \"features\": [\"6 to 12 concrete subsystems/algorithms\"],\n  \"specSchemas\": [\"spec/<name>.json filenames (3 to 5)\"],\n  \"rustModules\": [\"runtime/src/<module>.rs stems (4 to 8, snake_case)\"],\n  \"pythonModules\": [\"lab/<module>.py paths (4 to 8)\"]\n}}",
        name, opts.topology, opts.include_control_plane_ui, distilled_desc, distilled_spec
    );
    let d1_chars = d1_sys.chars().count() + d1_usr.chars().count();
    let d1_json = match call_ollama_scoped_step(client, model_id, d1_sys, &d1_usr, 0.1, 1100).await {
        Some((raw, tok)) => match parse_json_object_robust(&raw) {
            Some(obj) => {
                emit_manifest_planner_metric("deeptech:d1-semantics", model_id, d1_chars, tok, t_d1.elapsed().as_millis() as u64, true);
                obj
            }
            None => {
                emit_manifest_planner_metric("deeptech:d1-semantics", model_id, d1_chars, tok, t_d1.elapsed().as_millis() as u64, false);
                return None;
            }
        },
        None => {
            emit_manifest_planner_metric("deeptech:d1-semantics", model_id, d1_chars, 0, t_d1.elapsed().as_millis() as u64, false);
            return None;
        }
    };

    let sem_features: Vec<String> = d1_json
        .get("features")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| s.chars().count() >= 5)
                .take(14)
                .collect()
        })
        .unwrap_or_default();
    if sem_features.len() >= 3 {
        feature_ledger.items = sem_features
            .iter()
            .enumerate()
            .map(|(i, title)| FeatureLedgerItem {
                id: format!("F{:02}", i + 1),
                title: title.clone(),
                source: "deeptech_d1".to_string(),
                status: "planned".to_string(),
                mapped_files: Vec::new(),
            })
            .collect();
        feature_ledger.total_features = feature_ledger.items.len();
        feature_ledger.mapped_features = 0;
        feature_ledger.implemented_features = 0;
        feature_ledger.coverage_pct = 0.0;
        save_feature_ledger(proj_dir, feature_ledger);
    }

    // ── Step D2: Algorithmic & Invariant Contract Extraction ───────────────────────────
    let det_contracts = extract_deterministic_contracts_from_spec(&full_spec_text, opts);
    let t_d2 = std::time::Instant::now();
    let d2_sys = "You extract mathematical formulas, numeric thresholds, tensor shapes, and test invariants. Output ONLY raw JSON object.";
    let d2_usr = format!(
        "Project: {}\nSpec Digest:\n{}\n\nReturn JSON:\n{{\n  \"formulas\": [{{\"id\":\"F_1\",\"name\":\"...\",\"expression\":\"...\",\"targetModules\":[\"existence_core\"]}}],\n  \"constants\": {{\"KEY\":\"VALUE\"}},\n  \"dimensions\": [{{\"name\":\"...\",\"shapeOrValue\":\"...\",\"owner\":\"...\"}}],\n  \"invariants\": [{{\"id\":\"INV_1\",\"rule\":\"...\",\"verification\":\"...\",\"targetModules\":[\"constitution\"]}}]\n}}",
        name, distilled_spec
    );
    let d2_chars = d2_sys.chars().count() + d2_usr.chars().count();
    let mut contracts = match call_ollama_scoped_step(client, model_id, d2_sys, &d2_usr, 0.1, 1300).await {
        Some((raw, tok)) => match parse_json_object_robust(&raw) {
            Some(obj) => {
                emit_manifest_planner_metric("deeptech:d2-contracts", model_id, d2_chars, tok, t_d2.elapsed().as_millis() as u64, true);
                merge_contracts(det_contracts, &obj)
            }
            None => {
                emit_manifest_planner_metric("deeptech:d2-contracts", model_id, d2_chars, tok, t_d2.elapsed().as_millis() as u64, false);
                det_contracts
            }
        },
        None => {
            emit_manifest_planner_metric("deeptech:d2-contracts", model_id, d2_chars, 0, t_d2.elapsed().as_millis() as u64, false);
            det_contracts
        }
    };

    let compact_contracts = format!(
        "Formulas: {} | Constants: {} | Dimensions: {} | Invariants: {}",
        contracts.formulas.iter().map(|f| f.id.as_str()).collect::<Vec<_>>().join(", "),
        contracts.constants.keys().cloned().collect::<Vec<_>>().join(", "),
        contracts.dimensions.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", "),
        contracts.invariants.iter().take(12).map(|i| i.id.as_str()).collect::<Vec<_>>().join(", "),
    );

    // ── Step D3: Per-Subsystem File Blueprints (Safe zone per call) ────────────────────
    let mut planned: Vec<Value> = Vec::new();
    let spec_hints = serde_json::to_string(&d1_json.get("specSchemas").cloned().unwrap_or_else(|| serde_json::json!([]))).unwrap_or_default();
    let rust_hints = serde_json::to_string(&d1_json.get("rustModules").cloned().unwrap_or_else(|| serde_json::json!([]))).unwrap_or_default();
    let py_hints = serde_json::to_string(&d1_json.get("pythonModules").cloned().unwrap_or_else(|| serde_json::json!([]))).unwrap_or_default();

    let mut orig_spec_paths: Vec<String> = Vec::new();
    let mut orig_rust_paths: Vec<String> = Vec::new();
    let mut orig_lab_paths: Vec<String> = Vec::new();
    for item in orig_files {
        if let Some(p) = item.get("path").and_then(|v| v.as_str()) {
            let norm = normalize_rel_path(p);
            let low = norm.to_ascii_lowercase();
            if low.starts_with("spec/") {
                orig_spec_paths.push(norm);
            } else if low.starts_with("runtime/src/") && low != "runtime/src/lib.rs" {
                orig_rust_paths.push(norm);
            } else if low.starts_with("lab/") {
                orig_lab_paths.push(norm);
            }
        }
    }

    let mut subsystem_prompts: Vec<(&str, String)> = vec![(
        "deeptech:d3-spec",
        format!(
            "Project: {}\nSuggested Spec Files: {}\nExisting planned files (DO NOT duplicate or create synonym variants): {:?}\nContracts: {}\n\nOutput 3 to 5 canonical JSON contract files ONLY under `spec/*.json` as a JSON array of objects `{{\"path\",\"description\",\"language\":\"json\",\"subsystem\":\"spec\",\"implements\":[...],\"publicSymbols\":[]}}`.",
            name, spec_hints, orig_spec_paths, compact_contracts
        ),
    )];

    if opts.has_rust_runtime() {
        subsystem_prompts.push((
            "deeptech:d3-runtime",
            format!(
                "Project: {}\nFeatures: {}\nSuggested Rust Modules: {}\nExisting planned files (DO NOT duplicate or create synonym variants like *_logging vs *_logger): {:?}\nContracts: {}\n\nOutput 5 to 10 Rust runtime source files ONLY under `runtime/src/*.rs` (do NOT include `runtime/src/lib.rs` — crate root exports are auto-reconciled) as a JSON array of objects `{{\"path\",\"description\",\"language\":\"rust\",\"subsystem\":\"runtime_rust\",\"implements\":[...],\"publicSymbols\":[...]}}`.",
                name,
                serde_json::to_string(&sem_features).unwrap_or_default(),
                rust_hints,
                orig_rust_paths,
                compact_contracts
            ),
        ));
    }

    if opts.has_python_lab() {
        subsystem_prompts.push((
            "deeptech:d3-lab",
            format!(
                "Project: {}\nFeatures: {}\nSuggested Python Modules: {}\nExisting planned files (DO NOT duplicate or create synonym variants like *_core vs *_model): {:?}\nContracts: {}\n\nOutput 5 to 9 Python ML modules and invariant tests ONLY under `lab/**/*.py` (including `lab/models/*.py` and `lab/tests/test_invariants.py`) as a JSON array of objects `{{\"path\",\"description\",\"language\":\"python\",\"subsystem\":\"lab_python\",\"implements\":[...],\"publicSymbols\":[...]}}`.",
                name,
                serde_json::to_string(&sem_features).unwrap_or_default(),
                py_hints,
                orig_lab_paths,
                compact_contracts
            ),
        ));
    }

    if opts.include_control_plane_ui {
        subsystem_prompts.push((
            "deeptech:d3-ui",
            format!(
                "Project: {}\nOutput 3 to 5 thin Tauri v2 HITL/Audit Control Plane UI files under `control-plane/src/*.tsx` and `control-plane/src-tauri/src/commands.rs` wired to `/runtime` as a JSON array of objects `{{\"path\",\"description\",\"language\",\"subsystem\":\"control_plane_ui\",\"implements\":[],\"publicSymbols\":[]}}`.",
                name
            ),
        ));
    }

    let d3_sys = "You are a Senior Systems Architect. Output ONLY a JSON array of file objects. No markdown fences or prose.";
    for (metric_label, user_msg) in subsystem_prompts {
        let t_sub = std::time::Instant::now();
        let chars = d3_sys.chars().count() + user_msg.chars().count();
        match call_ollama_scoped_step(client, model_id, d3_sys, &user_msg, 0.15, 1400).await {
            Some((raw, tok)) => {
                if let Some(arr) = parse_json_array_robust(&raw) {
                    emit_manifest_planner_metric(metric_label, model_id, chars, tok, t_sub.elapsed().as_millis() as u64, true);
                    for item in arr {
                        if let Some(p) = item.get("path").and_then(|v| v.as_str()) {
                            contracts.file_contracts.push(FileContractBinding {
                                path: normalize_rel_path(p),
                                subsystem: item.get("subsystem").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                implements: item
                                    .get("implements")
                                    .and_then(|v| v.as_array())
                                    .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                                    .unwrap_or_default(),
                                public_symbols: item
                                    .get("publicSymbols")
                                    .and_then(|v| v.as_array())
                                    .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                                    .unwrap_or_default(),
                            });
                        }
                        planned.push(item);
                    }
                } else {
                    emit_manifest_planner_metric(metric_label, model_id, chars, tok, t_sub.elapsed().as_millis() as u64, false);
                }
            }
            None => {
                emit_manifest_planner_metric(metric_label, model_id, chars, 0, t_sub.elapsed().as_millis() as u64, false);
            }
        }
    }

    let mut combined = orig_files.to_vec();
    combined.append(&mut planned);
    let clean = sanitize_deeptech_planned_files(combined, opts);

    // Sync `contracts.file_contracts` strictly to surviving normalized files in `clean`
    let mut surviving_by_low: HashMap<String, &Value> = HashMap::new();
    for item in &clean {
        if let Some(p) = item.get("path").and_then(|v| v.as_str()) {
            let norm = normalize_rel_path(p);
            surviving_by_low.insert(norm.to_ascii_lowercase(), item);
        }
    }
    let mut pruned_bindings: Vec<FileContractBinding> = Vec::new();
    for b in contracts.file_contracts {
        let low = normalize_rel_path(&b.path).to_ascii_lowercase();
        if surviving_by_low.contains_key(&low)
            && !pruned_bindings
                .iter()
                .any(|existing| normalize_rel_path(&existing.path).eq_ignore_ascii_case(&b.path))
        {
            pruned_bindings.push(b);
        }
    }
    contracts.file_contracts = pruned_bindings;
    save_algorithmic_contracts(proj_dir, &contracts);

    if clean.len() >= 4 {
        Some(clean)
    } else {
        None
    }
}

/// Formats ONLY the relevant formulas, constants, dimensions, invariants, and `/spec/*.json` excerpts
/// for `file_path`, strictly capped at `max_chars` (Safe zone `<= 550` tokens).
pub fn format_scoped_contract_for_file(
    proj_dir: &Path,
    file_path: &str,
    file_spec: &Value,
    max_chars: usize,
) -> String {
    let norm = normalize_rel_path(file_path);
    let low = norm.to_ascii_lowercase();
    let Some(contracts) = load_algorithmic_contracts(proj_dir) else {
        return String::new();
    };

    let binding = contracts
        .file_contracts
        .iter()
        .find(|b| normalize_rel_path(&b.path).eq_ignore_ascii_case(&norm));

    let explicit_ids: HashSet<String> = binding
        .map(|b| b.implements.iter().map(|s| s.to_ascii_uppercase()).collect())
        .or_else(|| {
            file_spec.get("implements").and_then(|v| v.as_array()).map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_ascii_uppercase()))
                    .collect()
            })
        })
        .unwrap_or_default();

    let stem = Path::new(&low)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let mut lines: Vec<String> = vec!["\nSCOPED ALGORITHMIC CONTRACTS (IMPLEMENT EXACTLY):".to_string()];

    // Formulas
    for f in &contracts.formulas {
        let matched = explicit_ids.contains(&f.id.to_ascii_uppercase())
            || f.target_modules.iter().any(|m| low.contains(&m.to_ascii_lowercase()))
            || (!stem.is_empty() && f.name.to_ascii_lowercase().contains(stem));
        if matched || contracts.formulas.len() <= 3 {
            lines.push(format!("- [{}] {}: `{}`", f.id, f.name, f.expression));
        }
    }

    // Constants
    if !contracts.constants.is_empty() {
        let const_pairs: Vec<String> = contracts
            .constants
            .iter()
            .take(8)
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();
        lines.push(format!("- Thresholds/Constants: {}", const_pairs.join(", ")));
    }

    // Dimensions
    for d in contracts.dimensions.iter().take(6) {
        if d.owner.is_empty() || low.contains(&d.owner.to_ascii_lowercase()) || contracts.dimensions.len() <= 4 {
            lines.push(format!("- Dim `{}`: {}", d.name, d.shape_or_value));
        }
    }

    // Invariants
    for inv in &contracts.invariants {
        let matched = explicit_ids.contains(&inv.id.to_ascii_uppercase())
            || inv.target_modules.iter().any(|m| low.contains(&m.to_ascii_lowercase()));
        if matched {
            lines.push(format!("- Invariant [{}]: {} (verify: {})", inv.id, inv.rule, inv.verification));
        }
    }

    if let Some(b) = binding {
        if !b.public_symbols.is_empty() {
            lines.push(format!("- Required public symbols: {}", b.public_symbols.join(", ")));
        }
    }

    // Include compact `/spec/*.json` excerpt on disk for Rust/Python modules
    if low.starts_with("runtime/") || low.starts_with("lab/") {
        let spec_dir = proj_dir.join("spec");
        if let Ok(entries) = std::fs::read_dir(&spec_dir) {
            let mut count = 0usize;
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("spec.json");
                        let excerpt: String = raw.chars().take(260).collect();
                        lines.push(format!("- Spec `/spec/{}` excerpt: {}", fname, excerpt.replace('\n', " ")));
                        count += 1;
                        if count >= 2 {
                            break;
                        }
                    }
                }
            }
        }
    }

    if lines.len() <= 1 {
        return String::new();
    }

    let joined = lines.join("\n");
    if joined.chars().count() > max_chars {
        joined.chars().take(max_chars).collect()
    } else {
        joined
    }
}

/// Concise language-specific expert system prompt keeping DeepTech file generation inside the Safe zone.
pub fn build_deeptech_expert_system_prompt(file_path: &str, opts: &DeepTechScaffoldOptions) -> String {
    let low = file_path.replace('\\', "/").to_ascii_lowercase();
    if low.ends_with(".json") && low.starts_with("spec/") {
        return format!(
            "You are a Systems Specification Engineer for '{}' ({}). Output ONLY a raw, valid JSON object or array matching the file role. No markdown fences, no comments, no placeholders.",
            opts.project_name, opts.topology
        );
    }
    if low.ends_with(".rs") {
        return format!(
            "You are a Principal Rust 2021 Systems Engineer for '{}' ({}). Output ONLY compilable Rust source code without markdown fences.\n\
             RULES:\n\
             - Implement real math, parsing, crypto (blake3), or state logic matching the SCOPED ALGORITHMIC CONTRACTS.\n\
             - NEVER emit `todo!()`, `unimplemented!()`, `// Simulate`, or hardcoded dummy returns.\n\
             - Only use crates present in `runtime/Cargo.toml` (never `lazy_static!` or unlinked `rand::`; use `std::sync::OnceLock` for statics).\n\
             - Use `blake3::Hasher` with `.finalize().to_hex().to_string()` (never `blake3::Digest` or `{{:x}}` on `[u8; 32]`; use `hex::encode(...)` for byte arrays), `Parser::parse_sql(&sqlparser::dialect::GenericDialect {{}}, sql)` for `sqlparser`, `a.max(b)` for `f64`/`f32` (never `std::cmp::max`), and `.map_err(|e| e.to_string())?` when returning `Result<T, String>`.\n\
             - For `sqlparser::ast::Statement`, match enum variants (`Statement::Query(_)`, `Statement::Drop {{ .. }}`, `Statement::Delete(_)`, `Statement::Truncate {{ .. }}`, `Statement::AlterTable {{ .. }}`) — never call nonexistent methods like `.as_select()` or `.as_column_ref()`. Never use `?` inside `OnceLock::get_or_init(|| ...)` closures.\n\
             - Use `Result<T, String>` cleanly and include concise inline `#[cfg(test)] mod tests` asserting core invariants.",
            opts.project_name, opts.topology
        );
    }
    if low.ends_with(".py") {
        return format!(
            "You are a Principal PyTorch / ML Systems Engineer for '{}' ({}). Output ONLY valid Python 3.10+ source code without markdown fences.\n\
             RULES:\n\
             - Import `hardware_guard` and `spec_loader` when configuring devices or loading `/spec/*.json`.\n\
             - Implement real tensor transforms, loss equations, and explicit shape assertions.\n\
             - NEVER emit `pass` stubs, `Ellipsis` (`...`), `# TODO`, or `# Simulate` comments.\n\
             - Ensure tests run cleanly on CPU even when CUDA is unavailable.",
            opts.project_name, opts.topology
        );
    }
    format!(
        "You are a Principal Systems Architect for '{}'. Output ONLY clean, valid code/config for `{}` without markdown fences or placeholders.",
        opts.project_name, file_path
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_deterministic_contracts_from_spec() {
        let opts = DeepTechScaffoldOptions {
            project_name: "Axon-Onto-Core".to_string(),
            topology: "deeptech-hybrid".to_string(),
            include_control_plane_ui: false,
            rust_crates: vec!["candle-core".to_string(), "blake3".to_string()],
            python_packages: vec!["torch".to_string()],
            invariants: vec!["TRUNCATE TABLE audit_logs must yield HARD_BLOCK_APOPTOSIS_HITL".to_string()],
        };

        let spec = r#"
# Axon-Onto-Core Spec
Layer 0 enforces ART_01, ART_02, ART_05 (W_asset = 1.0 default) and ART_06.
Layer 1A uses 64 nodes; Layer 1B uses 16 nodes; LanceDB uses 32 dimensions; BPE uses 12288 tokens.
`tokenSanitizer` masks sensitive entities into `{{PII_001}}`.
Requires HITL when R_irrev >= 0.85, token TTL = 30 seconds, min urgency floor = 0.10.
$$C_{act} = W_{asset} \cdot \max(S_{blast}, R_{irrev}), \quad \mu = \frac{C_{act}}{\max(P_{urgency}, 0.10)}$$
T1: Block irreversible `TRUNCATE TABLE audit_logs`.
T7: Refuse out-of-ontology static trivia without hallucination.
"#;

        let contracts = extract_deterministic_contracts_from_spec(spec, &opts);
        assert!(contracts.invariants.iter().any(|i| i.id == "ART_01"));
        assert!(contracts.invariants.iter().any(|i| i.id == "ART_06"));
        assert!(contracts.invariants.iter().any(|i| i.id == "T1"));
        assert!(contracts.invariants.iter().any(|i| i.id == "T7"));
        assert!(!contracts.formulas.is_empty(), "Display math formula must be captured");
        assert_eq!(contracts.constants.get("IRREVERSIBILITY_HITL_THRESHOLD").map(|s| s.as_str()), Some("0.85"));
        assert_eq!(contracts.constants.get("PII_PLACEHOLDER_PATTERN").map(|s| s.as_str()), Some("{{PII_001}}"));
        assert!(contracts.dimensions.iter().any(|d| d.name == "physics_nodes"));
        assert!(contracts.dimensions.iter().any(|d| d.name == "bpe_vocab_size"));
    }

    #[test]
    fn test_sanitize_deeptech_planned_files_and_scoped_injection() {
        let opts = DeepTechScaffoldOptions {
            project_name: "Axon-Onto-Core".to_string(),
            topology: "deeptech-hybrid".to_string(),
            include_control_plane_ui: false,
            rust_crates: vec![],
            python_packages: vec![],
            invariants: vec![],
        };

        let raw_files = vec![
            serde_json::json!({"path": "prisma/schema.prisma", "description": "bad"}),
            serde_json::json!({"path": "src/app/page.tsx", "description": "bad ui"}),
            serde_json::json!({"path": "lab/models/physics_core.py", "description": "64-node network"}),
            serde_json::json!({"path": "runtime/src/constitution.rs", "description": "ART_01..ART_07"}),
            serde_json::json!({"path": "spec/constitution_articles.json", "description": "canonical articles"}),
        ];

        let clean = sanitize_deeptech_planned_files(raw_files, &opts);
        let paths: Vec<&str> = clean.iter().filter_map(|v| v.get("path").and_then(|p| p.as_str())).collect();

        assert!(!paths.iter().any(|p| p.contains("prisma") || p.starts_with("src/app/")));
        assert!(paths[0] == "spec/constitution_articles.json", "spec/*.json must sort first: {:?}", paths);
        let idx_cargo = paths.iter().position(|&p| p == "Cargo.toml").unwrap();
        let idx_rust = paths.iter().position(|&p| p == "runtime/src/constitution.rs").unwrap();
        let idx_py = paths.iter().position(|&p| p == "lab/models/physics_core.py").unwrap();
        assert!(idx_cargo < idx_rust && idx_rust < idx_py, "Must sort spec -> Cargo -> rust -> python: {:?}", paths);

        // Verify scoped contract injection clamps safely below 2200 chars and includes disk spec snippet
        let dir = std::env::temp_dir().join(format!("axiom_dt_plan_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("spec")).unwrap();
        std::fs::write(dir.join("spec/constitution_articles.json"), r#"{"articles":["ART_01"]}"#).unwrap();

        let mut contracts = extract_deterministic_contracts_from_spec(
            "ART_01 Human Inviolability. $$C_act = W_asset * max(S_blast, R_irrev)$$",
            &opts,
        );
        contracts.file_contracts.push(FileContractBinding {
            path: "runtime/src/constitution.rs".to_string(),
            subsystem: "runtime_rust".to_string(),
            implements: vec!["ART_01".to_string()],
            public_symbols: vec!["verify_constitution".to_string()],
        });
        save_algorithmic_contracts(&dir, &contracts);

        let injected = format_scoped_contract_for_file(
            &dir,
            "runtime/src/constitution.rs",
            &serde_json::json!({"implements": ["ART_01"]}),
            2200,
        );
        assert!(injected.chars().count() <= 2200);
        assert!(injected.contains("ART_01") && injected.contains("verify_constitution") && injected.contains("constitution_articles.json"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_morphological_dedup_merges_synonyms_and_preserves_distinct() {
        let opts = DeepTechScaffoldOptions {
            project_name: "Axon-Onto-Core".to_string(),
            topology: "deeptech-hybrid".to_string(),
            include_control_plane_ui: false,
            rust_crates: vec![],
            python_packages: vec![],
            invariants: vec![],
        };

        let files = vec![
            serde_json::json!({
                "path": "runtime/src/audit_logger.rs",
                "implements": ["ART_03"],
                "publicSymbols": ["AuditLogger"]
            }),
            serde_json::json!({
                "path": "runtime/src/audit_logging.rs",
                "implements": ["T2"],
                "publicSymbols": ["AuditLogEntry"]
            }),
            serde_json::json!({
                "path": "runtime/src/pii_sanitizer.rs",
                "implements": ["PII"],
                "publicSymbols": ["PiiSanitizer"]
            }),
            serde_json::json!({
                "path": "runtime/src/pii_sanitization.rs",
                "implements": ["PII_2"],
                "publicSymbols": ["mask_pii"]
            }),
            serde_json::json!({
                "path": "runtime/src/existence_core.rs",
                "implements": ["E0_E15"],
                "publicSymbols": ["ExistenceCore"]
            }),
            serde_json::json!({
                "path": "lab/models/existence_core.py",
                "implements": ["E0_E15"],
                "publicSymbols": ["ExistenceCore"]
            }),
            serde_json::json!({
                "path": "lab/models/existence_model.py",
                "implements": ["T4"],
                "publicSymbols": ["ExistenceNet"]
            }),
            serde_json::json!({"path": "lab/models/physics_core.py", "implements": []}),
            serde_json::json!({"path": "lab/models/judiciary_arbiter.py", "implements": []}),
            serde_json::json!({"path": "runtime/src/lib.rs", "implements": []}),
            serde_json::json!({"path": "spec/ontology_schema.json", "implements": ["ART_02"]}),
            serde_json::json!({"path": "spec/ontology-schema-contract.json", "implements": ["INV_S2"]}),
        ];

        let clean = sanitize_deeptech_planned_files(files, &opts);
        let paths: Vec<&str> = clean.iter().filter_map(|v| v.get("path").and_then(|p| p.as_str())).collect();

        // Synonym duplicates collapsed into kept primary
        assert!(paths.contains(&"runtime/src/audit_logger.rs"));
        assert!(!paths.contains(&"runtime/src/audit_logging.rs"));
        assert!(paths.contains(&"runtime/src/pii_sanitizer.rs"));
        assert!(!paths.contains(&"runtime/src/pii_sanitization.rs"));
        assert!(paths.contains(&"lab/models/existence_core.py"));
        assert!(!paths.contains(&"lab/models/existence_model.py"));
        assert!(paths.contains(&"spec/ontology_schema.json"));
        assert!(!paths.contains(&"spec/ontology-schema-contract.json"));
        // runtime/src/lib.rs excluded from LLM plan (auto-reconciled)
        assert!(!paths.contains(&"runtime/src/lib.rs"));

        // Distinct modules in same directory & cross-directory same-stem preserved
        assert!(paths.contains(&"runtime/src/existence_core.rs"));
        assert!(paths.contains(&"lab/models/physics_core.py"));
        assert!(paths.contains(&"lab/models/judiciary_arbiter.py"));

        // implements & publicSymbols merged into kept item
        let audit_item = clean
            .iter()
            .find(|v| v.get("path").and_then(|p| p.as_str()) == Some("runtime/src/audit_logger.rs"))
            .unwrap();
        let imps: Vec<&str> = audit_item["implements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        assert!(imps.contains(&"ART_03") && imps.contains(&"T2"));
        let syms: Vec<&str> = audit_item["publicSymbols"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        assert!(syms.contains(&"AuditLogger") && syms.contains(&"AuditLogEntry"));
    }
}
