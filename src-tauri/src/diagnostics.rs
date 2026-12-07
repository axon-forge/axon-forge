use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAdaptationInfo {
    pub model_id: String,
    pub estimated_size_gb: f64,
    pub param_tier: String, // "small" | "medium" | "large"
    pub profile_tier: String,
    pub num_ctx: u32,
    pub max_files_per_recovery: usize,
    pub strategy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralCheckItem {
    pub id: String,
    pub title: String,
    pub status: String, // "passed" | "warning" | "failed" | "skipped"
    pub summary: String,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BugLoopAlert {
    pub file_path: String,
    pub attempts: usize,
    pub unresolved_errors: Vec<String>,
    pub suppressed_katastar_ids: Vec<String>,
    pub verified_hints: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KatastarSummaryStats {
    pub total_entries: usize,
    pub verified_entries: usize,
    pub failed_entries: usize,
    pub disabled_entries: usize,
    pub pending_repairs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStep {
    pub step_id: String,
    pub action: String, // "deterministic_hygiene" | "ai_loop_break" | "api_route_missing" | "prisma_fix"
    pub target_file: Option<String>,
    pub title: String,
    pub rationale: String,
    pub prompt_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralDiagnosticsReport {
    pub project_id: String,
    pub generated_at: String,
    pub overall_status: String, // "healthy" | "warnings" | "failed"
    pub tsc_error_count: usize,
    pub adaptation: ModelAdaptationInfo,
    pub checks: Vec<GeneralCheckItem>,
    pub bug_loops: Vec<BugLoopAlert>,
    pub katastar_stats: KatastarSummaryStats,
    pub recovery_plan: Vec<RecoveryStep>,
    pub ai_diagnosis: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticRecoveryResult {
    pub success: bool,
    pub fixed_files: Vec<String>,
    pub rolled_back_files: Vec<String>,
    pub before_tsc_errors: usize,
    pub after_tsc_errors: usize,
    pub summary: String,
    pub updated_report: GeneralDiagnosticsReport,
}

pub fn build_model_adaptation_info(model_id: &str) -> ModelAdaptationInfo {
    let eff_model = if model_id.trim().is_empty() {
        "qwen2.5-coder:7b"
    } else {
        model_id.trim()
    };
    let size_gb = crate::hardware::estimate_model_size_gb(eff_model);
    let rt = crate::hardware::get_ollama_runtime_config(eff_model);

    let (param_tier, max_files_per_recovery, strategy) = if size_gb <= 6.5 {
        (
            "small".to_string(),
            2usize,
            "Focused single-file surgical triage (strictly scoped contracts + explicit Katastar loop suppression)".to_string(),
        )
    } else if size_gb <= 12.0 {
        (
            "medium".to_string(),
            4usize,
            "Balanced module-pair triage across failing pages, hooks, and API routes".to_string(),
        )
    } else {
        (
            "large".to_string(),
            6usize,
            "Multi-file root-cause synthesis across UI, hooks, API handlers, and schema contracts".to_string(),
        )
    };

    ModelAdaptationInfo {
        model_id: eff_model.to_string(),
        estimated_size_gb: size_gb,
        param_tier,
        profile_tier: rt.profile_tier,
        num_ctx: rt.num_ctx,
        max_files_per_recovery,
        strategy,
    }
}

fn collect_code_files_recursive(dir: &Path, base_dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if name.starts_with('.') || name == "node_modules" || name == ".next" || name == "dist" || name == "build" {
                continue;
            }
            collect_code_files_recursive(&p, base_dir, out);
        } else if p.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if matches!(ext.as_str(), "ts" | "tsx" | "js" | "jsx") {
                out.push(p);
            }
        }
    }
}

fn api_route_exists(proj_dir: &Path, api_path: &str) -> bool {
    let trimmed = api_path.trim().trim_start_matches('/').split('?').next().unwrap_or("");
    let Some(rel_after_api) = trimmed.strip_prefix("api/").or_else(|| trimmed.strip_prefix("api")) else {
        return true;
    };
    let rel_clean = rel_after_api.trim_matches('/');
    if rel_clean.is_empty() || rel_clean == "auth" || rel_clean.starts_with("auth/") {
        return true;
    }

    let parts: Vec<&str> = rel_clean.split('/').filter(|s| !s.is_empty()).collect();
    for api_base_rel in ["src/app/api", "app/api"] {
        let base = proj_dir.join(api_base_rel);
        if !base.is_dir() {
            continue;
        }
        if match_api_segments(&base, &parts) {
            return true;
        }
    }
    false
}

fn match_api_segments(cur_dir: &Path, remaining: &[&str]) -> bool {
    if remaining.is_empty() {
        return cur_dir.join("route.ts").is_file()
            || cur_dir.join("route.js").is_file()
            || cur_dir.join("route.tsx").is_file()
            || cur_dir.join("route.jsx").is_file();
    }
    let direct = cur_dir.join(remaining[0]);
    if direct.is_dir() && match_api_segments(&direct, &remaining[1..]) {
        return true;
    }
    // Check dynamic Next.js route folders such as `[id]`, `[slug]`, `[...all]`
    if let Ok(entries) = std::fs::read_dir(cur_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with('[') && name.ends_with(']') {
                    if name.starts_with("[...") && match_api_segments(&p, &[]) {
                        return true;
                    }
                    if match_api_segments(&p, &remaining[1..]) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingApiCall {
    pub caller: String,
    pub endpoint: String,
    pub methods: Vec<String>,
}

/// Scans client/hook files under `src/` (and `app/`) for static AND template-literal
/// (`fetch(`/api/.../${id}/...`)`, `axios.<verb>(...)`) calls whose backend route handler
/// does not exist on disk, returning normalized endpoints (`[id]` for template segments)
/// along with inferred HTTP methods.
pub fn scan_missing_api_endpoints_detailed(proj_dir: &Path) -> Vec<MissingApiCall> {
    let mut files = Vec::new();
    for root in ["src", "app", "hooks", "components"] {
        let d = proj_dir.join(root);
        if d.is_dir() {
            collect_code_files_recursive(&d, proj_dir, &mut files);
        }
    }

    let Ok(re_api_call) = regex::Regex::new(
        r#"(fetch|axios(?:\.([a-z]+))?)\s*\(\s*(['"`])(/api/[^'"`\r\n)]+)(['"`])"#,
    ) else {
        return Vec::new();
    };
    let Ok(re_interp) = regex::Regex::new(r"\$\{[^}]+\}") else {
        return Vec::new();
    };
    let Ok(re_method_opt) = regex::Regex::new(r#"(?i)\bmethod\s*:\s*['"]([A-Z]+)['"]"#) else {
        return Vec::new();
    };

    let mut missing: Vec<MissingApiCall> = Vec::new();
    let mut index_by_key: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();

    for abs in files {
        let rel = abs
            .strip_prefix(proj_dir)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let rel_low = rel.to_ascii_lowercase();
        if rel_low.contains("/api/") || rel_low.ends_with("/route.ts") || rel_low.ends_with("/route.js") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&abs) else { continue };
        for cap in re_api_call.captures_iter(&content) {
            let Some(m0) = cap.get(0) else { continue };
            let axios_verb = cap.get(2).map(|m| m.as_str().to_ascii_uppercase());
            let quote = cap.get(3).map_or("", |m| m.as_str());
            let raw_ep = cap.get(4).map_or("", |m| m.as_str());
            let no_query = raw_ep.split('?').next().unwrap_or(raw_ep);
            let normalized = if quote == "`" && no_query.contains("${") {
                re_interp.replace_all(no_query, "[id]").into_owned()
            } else {
                no_query.to_string()
            };
            let norm_ep = normalized.trim_end_matches('/').to_string();
            if norm_ep.is_empty() || norm_ep == "/api" {
                continue;
            }
            if api_route_exists(proj_dir, &norm_ep) {
                continue;
            }

            let method = if let Some(verb) = axios_verb {
                match verb.as_str() {
                    "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => verb,
                    _ => "GET".to_string(),
                }
            } else {
                let win_end = (m0.end() + 180).min(content.len());
                // Find char boundary safely
                let mut safe_end = win_end;
                while safe_end > m0.end() && !content.is_char_boundary(safe_end) {
                    safe_end -= 1;
                }
                let lookahead = &content[m0.end()..safe_end];
                re_method_opt
                    .captures(lookahead)
                    .and_then(|mc| mc.get(1).map(|m| m.as_str().to_ascii_uppercase()))
                    .filter(|m| matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE"))
                    .unwrap_or_else(|| "GET".to_string())
            };

            let key = (rel.clone(), norm_ep.clone());
            if let Some(&idx) = index_by_key.get(&key) {
                if !missing[idx].methods.contains(&method) {
                    missing[idx].methods.push(method);
                }
            } else {
                index_by_key.insert(key, missing.len());
                missing.push(MissingApiCall {
                    caller: rel.clone(),
                    endpoint: norm_ep,
                    methods: vec![method],
                });
            }
        }
    }
    missing
}

/// Scans client/hook files under `src/` (and `app/`) for `fetch('/api/...')` and `axios.<verb>('/api/...')`
/// calls whose backend route handler does not exist on disk.
pub fn scan_missing_api_endpoints(proj_dir: &Path) -> Vec<(String, String)> {
    scan_missing_api_endpoints_detailed(proj_dir)
        .into_iter()
        .map(|c| (c.caller, c.endpoint))
        .collect()
}

pub fn detect_bug_loops_from_ledger(
    ledger: &crate::katastar::ProjectHealLedger,
    katastar_store: &crate::katastar::KatastarStore,
    tsc_diags: &[crate::self_healing::TscDiagnostic],
    recent_logs: &[String],
    proj_dir: &Path,
) -> Vec<BugLoopAlert> {
    let mut alerts = Vec::new();
    let mut covered_files: BTreeSet<String> = BTreeSet::new();

    // 1. Inspect project heal ledger for repeatedly attempted unresolved files
    for (file_path, entry) in &ledger.files {
        let norm_fp = file_path.trim().replace('\\', "/").trim_start_matches("./").to_string();
        let matching_tsc: Vec<String> = tsc_diags
            .iter()
            .filter(|d| {
                let d_resolved = resolve_project_file_candidate(proj_dir, &d.file)
                    .unwrap_or_else(|| d.file.replace('\\', "/"));
                d_resolved.eq_ignore_ascii_case(&norm_fp)
            })
            .map(|d| format!("L{}: [{}] {}", d.line, d.code, d.message))
            .collect();

        let unresolved = if !matching_tsc.is_empty() {
            matching_tsc
        } else {
            entry.unresolved.clone()
        };

        if entry.attempts.len() >= 2 && !unresolved.is_empty() {
            let raw_err = unresolved.join("\n");
            let file_src = std::fs::read_to_string(proj_dir.join(&norm_fp)).unwrap_or_default();
            let lookup = crate::katastar::lookup_katastar_at(
                &crate::katastar::get_katastar_path(),
                "compile",
                &raw_err,
                &norm_fp,
                &file_src,
                &[],
            );
            let sig = crate::katastar::normalize_error_signature("compile", &raw_err, Some(&norm_fp));
            let suppressed: Vec<String> = katastar_store
                .entries
                .iter()
                .filter(|k| {
                    (k.status == "disabled" || k.consecutive_failures >= 2)
                        && (k.error_signature == sig.error_signature
                            || (k.error_code == sig.error_code && k.error_code.is_some()))
                })
                .map(|k| k.id.clone())
                .take(5)
                .collect();

            covered_files.insert(norm_fp.to_ascii_lowercase());
            alerts.push(BugLoopAlert {
                file_path: norm_fp,
                attempts: entry.attempts.len(),
                unresolved_errors: unresolved.into_iter().take(5).collect(),
                suppressed_katastar_ids: suppressed,
                verified_hints: lookup.hints.into_iter().take(3).collect(),
                reason: format!(
                    "File remained unresolved after {} automated healing attempts — eligible for loop-breaking recovery.",
                    entry.attempts.len()
                ),
            });
        }
    }

    // 2. Inspect recent runtime/compile server logs for repeated exceptions mentioning project files
    if !recent_logs.is_empty() {
        let mut log_hits: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let Ok(re_src) = regex::Regex::new(r"(?i)(src/[A-Za-z0-9_/\-\[\].]+\.(?:tsx|ts|jsx|js))") else {
            return alerts;
        };
        for line in recent_logs {
            let low = line.to_ascii_lowercase();
            let is_err = low.contains("error") || low.contains("exception") || low.contains("500") || low.contains("failed");
            if !is_err {
                continue;
            }
            if let Some(cap) = re_src.captures(line) {
                let fp = cap[1].replace('\\', "/");
                if !covered_files.contains(&fp.to_ascii_lowercase()) {
                    let list = log_hits.entry(fp).or_default();
                    let clipped: String = line.trim().chars().take(160).collect();
                    if !list.contains(&clipped) && list.len() < 4 {
                        list.push(clipped);
                    }
                }
            }
        }
        for (fp, msgs) in log_hits {
            if msgs.len() >= 2 {
                alerts.push(BugLoopAlert {
                    file_path: fp,
                    attempts: msgs.len(),
                    unresolved_errors: msgs,
                    suppressed_katastar_ids: Vec::new(),
                    verified_hints: Vec::new(),
                    reason: "Repeated runtime/bundler error observed in live dev server logs.".to_string(),
                });
            }
        }
    }

    alerts
}

fn scan_ast_and_jsx_placeholder_issues(proj_dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for root in ["src", "app"] {
        let d = proj_dir.join(root);
        if d.is_dir() {
            collect_code_files_recursive(&d, proj_dir, &mut files);
        }
    }
    let re_empty_jsx = regex::Regex::new(
        r"(?s)\b[A-Za-z_$][A-Za-z0-9_$]*\s*=\s*\{\s*/\*[^*]*\*+(?:[^/*][^*]*\*+)*/\s*\}",
    )
    .ok();

    let mut issues = Vec::new();
    for abs in files {
        let rel = abs
            .strip_prefix(proj_dir)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let Ok(src) = std::fs::read_to_string(&abs) else { continue };
        if let Some(tree) = crate::ast_engine::parse_source(&rel, &src) {
            if tree.root_node().has_error() {
                issues.push(format!("{}: syntax error detected by tree-sitter AST", rel));
                continue;
            }
        }
        let low = rel.to_ascii_lowercase();
        if (low.ends_with(".tsx") || low.ends_with(".jsx")) && !low.contains("/api/") {
            if let Some(ref re) = re_empty_jsx {
                if re.is_match(&src) {
                    issues.push(format!("{}: empty comment-only JSX attribute expression (TS17000)", rel));
                }
            }
        }
    }
    issues
}

fn build_recovery_plan(
    tsc_diags: &[crate::self_healing::TscDiagnostic],
    missing_imports: &[String],
    missing_apis: &[(String, String)],
    ast_issues: &[String],
    bug_loops: &[BugLoopAlert],
    prisma_failed_details: &[String],
    proj_dir: &Path,
    adaptation: &ModelAdaptationInfo,
) -> Vec<RecoveryStep> {
    let mut steps = Vec::new();

    if !prisma_failed_details.is_empty() {
        steps.push(RecoveryStep {
            step_id: "prisma-validate".to_string(),
            action: "prisma_fix".to_string(),
            target_file: Some("prisma/schema.prisma".to_string()),
            title: "Repair Prisma Schema Validation Errors".to_string(),
            rationale: prisma_failed_details.first().cloned().unwrap_or_else(|| "prisma validate failed".to_string()),
            prompt_hint: "Ensure datasource/generator blocks, opposite relations, and scalar FKs are valid.".to_string(),
        });
    }

    if !tsc_diags.is_empty() || !missing_imports.is_empty() || !ast_issues.is_empty() {
        steps.push(RecoveryStep {
            step_id: "hygiene-pass".to_string(),
            action: "deterministic_hygiene".to_string(),
            target_file: None,
            title: "Run Deterministic Hygiene, Hook Type Dedup & Contract Map Refresh".to_string(),
            rationale: format!(
                "{} TypeScript issue(s), {} missing import(s), {} AST syntax warning(s) can be partially resolved without AI.",
                tsc_diags.len(),
                missing_imports.len(),
                ast_issues.len()
            ),
            prompt_hint: "Reconcile shared types in hooks, strip comment-only JSX expressions, and refresh axiom-contracts.json.".to_string(),
        });
    }

    let mut queued_files: BTreeSet<String> = BTreeSet::new();
    for alert in bug_loops {
        if queued_files.insert(alert.file_path.clone()) {
            let hint = if !alert.verified_hints.is_empty() {
                alert.verified_hints.join(" | ")
            } else {
                alert.unresolved_errors.first().cloned().unwrap_or_default()
            };
            steps.push(RecoveryStep {
                step_id: format!("loop-{}", queued_files.len()),
                action: "ai_loop_break".to_string(),
                target_file: Some(alert.file_path.clone()),
                title: format!("Break Bug Loop in {}", alert.file_path),
                rationale: alert.reason.clone(),
                prompt_hint: hint,
            });
        }
    }

    let mut per_file_errs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in tsc_diags {
        let resolved = resolve_project_file_candidate(proj_dir, &d.file)
            .unwrap_or_else(|| d.file.replace('\\', "/"));
        per_file_errs
            .entry(resolved)
            .or_default()
            .push(format!("L{}: [{}] {}", d.line, d.code, d.message));
    }
    for (fp, errs) in per_file_errs {
        if queued_files.len() >= adaptation.max_files_per_recovery.saturating_add(4) {
            break;
        }
        if queued_files.insert(fp.clone()) {
            steps.push(RecoveryStep {
                step_id: format!("tsc-{}", queued_files.len()),
                action: "ai_loop_break".to_string(),
                target_file: Some(fp.clone()),
                title: format!("Fix {} TypeScript Error(s) in {}", errs.len(), fp),
                rationale: errs.first().cloned().unwrap_or_default(),
                prompt_hint: errs.into_iter().take(3).collect::<Vec<_>>().join(" | "),
            });
        }
    }

    for (caller, ep) in missing_apis.iter().take(6) {
        steps.push(RecoveryStep {
            step_id: format!("api-{}", steps.len() + 1),
            action: "api_route_missing".to_string(),
            target_file: Some(caller.clone()),
            title: format!("Unimplemented Endpoint Called: {}", ep),
            rationale: format!("{} fetches `{}` which has no matching Route Handler on disk.", caller, ep),
            prompt_hint: format!("Either create src/app{}/route.ts or wire {} to an existing API endpoint.", ep, caller),
        });
    }

    steps
}

async fn run_general_diagnostics_core(
    proj_dir: &Path,
    project_id: &str,
    model_id: &str,
    recent_logs: &[String],
) -> (GeneralDiagnosticsReport, Vec<crate::self_healing::TscDiagnostic>) {
    let adaptation = build_model_adaptation_info(model_id);
    let mut checks: Vec<GeneralCheckItem> = Vec::new();
    let is_expo = crate::templates_expo::is_expo_project_dir(proj_dir);
    let nm_dir = proj_dir.join("node_modules");

    // Check 1: dependencies & env
    let pkg_exists = proj_dir.join("package.json").is_file();
    let nm_exists = nm_dir.is_dir();
    let env_exists = proj_dir.join(".env").is_file() || proj_dir.join(".env.local").is_file();
    let deps_status = if !pkg_exists || !nm_exists {
        "failed"
    } else if !is_expo && !env_exists {
        "warning"
    } else {
        "passed"
    };
    let mut dep_details = Vec::new();
    if !pkg_exists { dep_details.push("Missing package.json".to_string()); }
    if !nm_exists { dep_details.push("node_modules directory missing".to_string()); }
    if !is_expo && !env_exists { dep_details.push("Missing .env / .env.local".to_string()); }
    checks.push(GeneralCheckItem {
        id: "deps_env".to_string(),
        title: "Dependencies & Runtime Environment".to_string(),
        status: deps_status.to_string(),
        summary: if deps_status == "passed" {
            "package.json, node_modules, and .env verified".to_string()
        } else {
            dep_details.join("; ")
        },
        details: dep_details,
    });

    // Check 2: Prisma Schema Validation
    let has_prisma = proj_dir.join("prisma/schema.prisma").is_file() || proj_dir.join("schema.prisma").is_file();
    let mut prisma_err_details: Vec<String> = Vec::new();
    if !has_prisma {
        checks.push(GeneralCheckItem {
            id: "prisma_schema".to_string(),
            title: "Prisma Schema Validation".to_string(),
            status: "skipped".to_string(),
            summary: "No schema.prisma in project".to_string(),
            details: Vec::new(),
        });
    } else {
        let local_prisma_js = nm_dir.join("prisma").join("build").join("index.js");
        if !local_prisma_js.is_file() {
            checks.push(GeneralCheckItem {
                id: "prisma_schema".to_string(),
                title: "Prisma Schema Validation".to_string(),
                status: "warning".to_string(),
                summary: "Prisma CLI not found in node_modules".to_string(),
                details: Vec::new(),
            });
        } else {
            let mut cmd = std::process::Command::new("node");
            cmd.arg(&local_prisma_js).arg("validate").current_dir(proj_dir);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    checks.push(GeneralCheckItem {
                        id: "prisma_schema".to_string(),
                        title: "Prisma Schema Validation".to_string(),
                        status: "passed".to_string(),
                        summary: "prisma validate passed cleanly".to_string(),
                        details: Vec::new(),
                    });
                }
                Ok(out) => {
                    let combined = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    prisma_err_details = combined
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .take(8)
                        .collect();
                    checks.push(GeneralCheckItem {
                        id: "prisma_schema".to_string(),
                        title: "Prisma Schema Validation".to_string(),
                        status: "failed".to_string(),
                        summary: "prisma validate failed".to_string(),
                        details: prisma_err_details.clone(),
                    });
                }
                Err(e) => {
                    prisma_err_details.push(format!("Failed to execute prisma validate: {}", e));
                    checks.push(GeneralCheckItem {
                        id: "prisma_schema".to_string(),
                        title: "Prisma Schema Validation".to_string(),
                        status: "failed".to_string(),
                        summary: "Could not execute prisma validate".to_string(),
                        details: prisma_err_details.clone(),
                    });
                }
            }
        }
    }

    // Check 3: TypeScript typecheck (tsc --noEmit)
    let local_tsc_js = nm_dir.join("typescript").join("bin").join("tsc");
    let mut tsc_diags: Vec<crate::self_healing::TscDiagnostic> = Vec::new();
    if !local_tsc_js.is_file() {
        checks.push(GeneralCheckItem {
            id: "typescript_tsc".to_string(),
            title: "TypeScript Typecheck (tsc --noEmit)".to_string(),
            status: "skipped".to_string(),
            summary: "Local TypeScript compiler not installed".to_string(),
            details: Vec::new(),
        });
    } else {
        let enriched_path = ensure_node_toolchain_ready(None, "general-diagnostics").await;
        match crate::self_healing::run_tsc_check(proj_dir, &local_tsc_js, &enriched_path) {
            Ok((true, _, _)) => {
                checks.push(GeneralCheckItem {
                    id: "typescript_tsc".to_string(),
                    title: "TypeScript Typecheck (tsc --noEmit)".to_string(),
                    status: "passed".to_string(),
                    summary: "0 TypeScript errors".to_string(),
                    details: Vec::new(),
                });
            }
            Ok((false, _, diags)) => {
                let sample: Vec<String> = diags
                    .iter()
                    .take(15)
                    .map(|d| format!("{}:{} [{}] {}", d.file, d.line, d.code, d.message))
                    .collect();
                let count = diags.len();
                tsc_diags = diags;
                checks.push(GeneralCheckItem {
                    id: "typescript_tsc".to_string(),
                    title: "TypeScript Typecheck (tsc --noEmit)".to_string(),
                    status: "failed".to_string(),
                    summary: format!("{} TypeScript error(s) found", count),
                    details: sample,
                });
            }
            Err(e) => {
                checks.push(GeneralCheckItem {
                    id: "typescript_tsc".to_string(),
                    title: "TypeScript Typecheck (tsc --noEmit)".to_string(),
                    status: "failed".to_string(),
                    summary: format!("Failed to run tsc: {}", e),
                    details: Vec::new(),
                });
            }
        }
    }

    // Check 4: Import resolution, axiom-map refresh, & API endpoint parity
    let _ = crate::orchestrator::generate_axiom_map(proj_dir);
    let mut missing_imports: Vec<String> = Vec::new();
    let src_dir = proj_dir.join("src");
    if src_dir.is_dir() {
        let mut raw_missing: Vec<crate::self_healing::MissingImport> = Vec::new();
        crate::self_healing::collect_missing_imports(&src_dir, &src_dir, &mut raw_missing);
        for m in raw_missing {
            let target_rel = m
                .target_path
                .strip_prefix(proj_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| m.target_path.to_string_lossy().replace('\\', "/"));
            let importer_rel = m
                .importing_file_path
                .strip_prefix(proj_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| m.importing_file_path.to_string_lossy().replace('\\', "/"));
            missing_imports.push(format!("{} (imported by {})", target_rel, importer_rel));
        }
    }
    let missing_apis = if is_expo {
        Vec::new()
    } else {
        scan_missing_api_endpoints(proj_dir)
    };
    let mut contract_details = Vec::new();
    for mi in missing_imports.iter().take(10) {
        contract_details.push(format!("Missing import: {}", mi));
    }
    for (caller, ep) in missing_apis.iter().take(10) {
        contract_details.push(format!("Missing API handler {} (called by {})", ep, caller));
    }
    let contract_status = if !missing_imports.is_empty() {
        "failed"
    } else if !missing_apis.is_empty() {
        "warning"
    } else {
        "passed"
    };
    checks.push(GeneralCheckItem {
        id: "imports_contracts".to_string(),
        title: "Imports, Axiom Map & API Route Parity".to_string(),
        status: contract_status.to_string(),
        summary: if contract_status == "passed" {
            "All local imports and client-referenced API routes verified".to_string()
        } else {
            format!(
                "{} missing local import(s), {} unimplemented API route(s)",
                missing_imports.len(),
                missing_apis.len()
            )
        },
        details: contract_details,
    });

    // Check 5: Tree-sitter AST & JSX Syntax Hygiene
    let ast_issues = scan_ast_and_jsx_placeholder_issues(proj_dir);
    checks.push(GeneralCheckItem {
        id: "ast_syntax".to_string(),
        title: "AST Syntax & JSX Attribute Integrity".to_string(),
        status: if ast_issues.is_empty() { "passed" } else { "failed" }.to_string(),
        summary: if ast_issues.is_empty() {
            "All TS/TSX/JS/JSX files parse cleanly".to_string()
        } else {
            format!("{} syntax / JSX attribute issue(s) found", ast_issues.len())
        },
        details: ast_issues.iter().take(12).cloned().collect(),
    });

    // Check 6: Katastar & Heal-Ledger Bug-Loop Audit
    let katastar_store = crate::katastar::load_katastar_store_at(&crate::katastar::get_katastar_path());
    let ledger = crate::katastar::load_project_heal_ledger(proj_dir);
    let bug_loops = detect_bug_loops_from_ledger(&ledger, &katastar_store, &tsc_diags, recent_logs, proj_dir);
    let katastar_stats = KatastarSummaryStats {
        total_entries: katastar_store.entries.len(),
        verified_entries: katastar_store.entries.iter().filter(|e| e.status == "verified").count(),
        failed_entries: katastar_store.entries.iter().filter(|e| e.status == "failed").count(),
        disabled_entries: katastar_store.entries.iter().filter(|e| e.status == "disabled").count(),
        pending_repairs: katastar_store.pending_repairs.len(),
    };
    let loop_details: Vec<String> = bug_loops
        .iter()
        .map(|b| format!("{} ({} attempts): {}", b.file_path, b.attempts, b.reason))
        .collect();
    checks.push(GeneralCheckItem {
        id: "katastar_loop_audit".to_string(),
        title: "Katastar & Heal-Ledger Bug-Loop Audit".to_string(),
        status: if bug_loops.is_empty() { "passed" } else { "warning" }.to_string(),
        summary: if bug_loops.is_empty() {
            format!(
                "No stuck bug loops ({} Katastar entries: {} verified, {} disabled)",
                katastar_stats.total_entries, katastar_stats.verified_entries, katastar_stats.disabled_entries
            )
        } else {
            format!(
                "{} file(s) stuck in bug loops across {} Katastar entries",
                bug_loops.len(),
                katastar_stats.total_entries
            )
        },
        details: loop_details,
    });

    let recovery_plan = build_recovery_plan(
        &tsc_diags,
        &missing_imports,
        &missing_apis,
        &ast_issues,
        &bug_loops,
        &prisma_err_details,
        proj_dir,
        &adaptation,
    );

    let has_failed = checks.iter().any(|c| c.status == "failed");
    let has_warn = checks.iter().any(|c| c.status == "warning");
    let overall_status = if has_failed {
        "failed"
    } else if has_warn {
        "warnings"
    } else {
        "healthy"
    }
    .to_string();

    let report = GeneralDiagnosticsReport {
        project_id: project_id.to_string(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        overall_status,
        tsc_error_count: tsc_diags.len(),
        adaptation,
        checks,
        bug_loops,
        katastar_stats,
        recovery_plan,
        ai_diagnosis: None,
    };
    (report, tsc_diags)
}

async fn synthesize_diagnostics_summary_with_llm(
    report: &GeneralDiagnosticsReport,
    recent_logs: &[String],
) -> Option<String> {
    if report.overall_status == "healthy" {
        return Some("All deterministic checks passed with zero compiler, import, schema, or bug-loop issues.".to_string());
    }
    let failed_checks: Vec<String> = report
        .checks
        .iter()
        .filter(|c| c.status == "failed" || c.status == "warning")
        .map(|c| format!("- [{}] {}: {}\n  Details: {}", c.status, c.title, c.summary, c.details.iter().take(4).cloned().collect::<Vec<_>>().join(" | ")))
        .collect();
    let loop_summary: Vec<String> = report
        .bug_loops
        .iter()
        .take(4)
        .map(|b| format!("- {} ({} attempts): {} | Hints: {}", b.file_path, b.attempts, b.unresolved_errors.join("; "), b.verified_hints.join("; ")))
        .collect();
    let logs_tail: Vec<String> = recent_logs.iter().rev().take(8).cloned().collect();

    let prompt = format!(
        "Model Tier: {} ({})\nOverall Status: {} (TSC errors: {})\nKatastar: total={}, verified={}, disabled={}\n\nFailing/Warning Checks:\n{}\n\nDetected Bug Loops:\n{}\n\nRecent Logs:\n{}\n\nProvide a concise 3-4 bullet root-cause diagnosis and priority fix order in plain text.",
        report.adaptation.param_tier,
        report.adaptation.model_id,
        report.overall_status,
        report.tsc_error_count,
        report.katastar_stats.total_entries,
        report.katastar_stats.verified_entries,
        report.katastar_stats.disabled_entries,
        failed_checks.join("\n"),
        if loop_summary.is_empty() { "None".to_string() } else { loop_summary.join("\n") },
        if logs_tail.is_empty() { "None".to_string() } else { logs_tail.join("\n") },
    );

    let client = reqwest::Client::new();
    let req_body = serde_json::json!({
        "model": &report.adaptation.model_id,
        "messages": [
            { "role": "system", "content": "You are a Principal Full-Stack Diagnostics Engineer. Summarize root causes concisely in 3-4 short bullets without writing full code files." },
            { "role": "user", "content": prompt }
        ],
        "stream": false,
        "options": build_ollama_options(&report.adaptation.model_id, 0.15, Some(450))
    });

    if let Ok(Ok(resp)) = tokio::time::timeout(
        std::time::Duration::from_secs(35),
        client.post("http://127.0.0.1:11434/api/chat").json(&req_body).send(),
    )
    .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(txt) = val.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_str()) {
                    let clean = txt.trim().to_string();
                    if !clean.is_empty() {
                        return Some(clean);
                    }
                }
            }
        }
    }
    None
}

#[tauri::command]
pub async fn project_run_general_diagnostics(
    project_id: String,
    model_id: Option<String>,
    recent_logs: Option<Vec<String>>,
    include_ai_analysis: Option<bool>,
) -> Result<GeneralDiagnosticsReport, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project directory does not exist: {}", proj_dir.display()));
    }
    let eff_model = model_id.unwrap_or_else(|| "qwen2.5-coder:7b".to_string());
    let logs = recent_logs.unwrap_or_default();

    let (mut report, _) = run_general_diagnostics_core(&proj_dir, &project_id, &eff_model, &logs).await;
    if include_ai_analysis.unwrap_or(true) {
        report.ai_diagnosis = synthesize_diagnostics_summary_with_llm(&report, &logs).await;
    }
    Ok(report)
}

#[tauri::command]
pub async fn project_apply_diagnostic_recovery(
    project_id: String,
    model_id: Option<String>,
    target_files: Option<Vec<String>>,
    recent_logs: Option<Vec<String>>,
) -> Result<DiagnosticRecoveryResult, String> {
    let proj_dir = get_project_path(&project_id);
    if !proj_dir.exists() {
        return Err(format!("Project directory does not exist: {}", proj_dir.display()));
    }
    let eff_model = model_id.unwrap_or_else(|| "qwen2.5-coder:7b".to_string());
    let logs = recent_logs.unwrap_or_default();

    // 1. Always run deterministic hygiene + axiom-map/contract refresh first
    crate::self_healing::run_hygiene_pass_on_project(&proj_dir);
    let _ = crate::orchestrator::generate_axiom_map(&proj_dir);

    let (pre_report, pre_diags) = run_general_diagnostics_core(&proj_dir, &project_id, &eff_model, &logs).await;
    let before_tsc_errors = pre_diags.len();

    let local_tsc_js = proj_dir.join("node_modules").join("typescript").join("bin").join("tsc");
    let has_tsc = local_tsc_js.is_file();
    let enriched_path = ensure_node_toolchain_ready(None, "general-recovery").await;
    let has_tailwind = proj_dir.join("tailwind.config.js").is_file() || proj_dir.join("tailwind.config.ts").is_file();

    let mut per_file_errs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in &pre_diags {
        let resolved = resolve_project_file_candidate(&proj_dir, &d.file)
            .unwrap_or_else(|| d.file.replace('\\', "/"));
        per_file_errs
            .entry(resolved)
            .or_default()
            .push(format!("Line {}, Col {}: [{}] {}", d.line, d.col, d.code, d.message));
    }

    let mut candidate_order: Vec<String> = Vec::new();
    if let Some(explicit) = target_files {
        for f in explicit {
            let norm = f.trim().replace('\\', "/").trim_start_matches("./").to_string();
            if !norm.is_empty() && !candidate_order.contains(&norm) {
                candidate_order.push(norm);
            }
        }
    }
    for loop_alert in &pre_report.bug_loops {
        if !candidate_order.contains(&loop_alert.file_path) {
            candidate_order.push(loop_alert.file_path.clone());
        }
    }
    for fp in per_file_errs.keys() {
        if !candidate_order.contains(fp) {
            candidate_order.push(fp.clone());
        }
    }
    candidate_order.truncate(pre_report.adaptation.max_files_per_recovery);

    let client = reqwest::Client::new();
    let mut fixed_files = Vec::new();
    let mut rolled_back_files = Vec::new();

    for rel_path in candidate_order {
        let abs_path = proj_dir.join(&rel_path);
        if !abs_path.starts_with(&proj_dir) || !abs_path.is_file() {
            continue;
        }
        let Ok(orig_content) = std::fs::read_to_string(&abs_path) else { continue };
        let file_errs = per_file_errs.get(&rel_path).cloned().unwrap_or_else(|| {
            pre_report
                .bug_loops
                .iter()
                .find(|b| b.file_path == rel_path)
                .map(|b| b.unresolved_errors.clone())
                .unwrap_or_default()
        });
        if file_errs.is_empty() {
            continue;
        }

        let err_block = file_errs.join("\n");
        let suppressed_ids: Vec<String> = pre_report
            .bug_loops
            .iter()
            .find(|b| b.file_path == rel_path)
            .map(|b| b.suppressed_katastar_ids.clone())
            .unwrap_or_default();
        let lookup = crate::katastar::lookup_katastar("compile", &err_block, &rel_path, &orig_content, &suppressed_ids);
        let coi = crate::katastar::format_chain_of_information_prompt(&proj_dir, &rel_path, &file_errs, 99);
        let contracts_prompt = crate::orchestrator::format_axiom_contracts_prompt(&proj_dir, &rel_path);
        let verified_hints_str = if lookup.hints.is_empty() {
            String::new()
        } else {
            format!("\nVERIFIED KATASTAR HINTS:\n- {}\n", lookup.hints.join("\n- "))
        };

        let sys_prompt = format!(
            "You are a Senior Full-Stack Engineer breaking a persistent compile/runtime bug loop.\n\
             Model Adaptation Tier: {} ({})\n\
             RULES:\n\
             1. Return ONLY the COMPLETE updated file content (no markdown prose).\n\
             2. Use ONLY symbols/exports that actually exist in the project contracts below.\n\
             3. Preserve all existing UI features and layout; never introduce dummy stubs.",
            pre_report.adaptation.param_tier, pre_report.adaptation.strategy
        );
        let user_prompt = format!(
            "Target File: {}\n\nErrors:\n{}\n{}\n{}\n{}\nCurrent File Content:\n```\n{}\n```\nReturn ONLY the complete repaired file.",
            rel_path, err_block, verified_hints_str, coi, contracts_prompt, orig_content
        );

        let req_body = serde_json::json!({
            "model": &eff_model,
            "messages": [
                { "role": "system", "content": sys_prompt },
                { "role": "user", "content": user_prompt }
            ],
            "stream": false,
            "options": build_ollama_options(&eff_model, 0.2, Some(4096))
        });

        let Ok(Ok(resp)) = tokio::time::timeout(
            std::time::Duration::from_secs(90),
            client.post("http://127.0.0.1:11434/api/chat").json(&req_body).send(),
        )
        .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(val) = resp.json::<serde_json::Value>().await else { continue };
        let Some(raw_ai) = val.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_str()) else {
            continue;
        };
        let extracted = extract_code_content(raw_ai);
        let processed = crate::sanitizer::post_process_generated_file(&rel_path, &extracted, &serde_json::json!({}), has_tailwind);
        if processed == orig_content || !crate::healer::looks_like_code_payload(&processed) {
            continue;
        }
        if let Some(drop_reason) = crate::healer::detect_destructive_code_drop(&rel_path, &orig_content, &processed) {
            debug_log_to_file(format!("[GeneralRecovery] Rejected destructive drop for {}: {}", rel_path, drop_reason));
            rolled_back_files.push(rel_path);
            continue;
        }
        if let Some(tree) = crate::ast_engine::parse_source(&rel_path, &processed) {
            if tree.root_node().has_error() {
                rolled_back_files.push(rel_path);
                continue;
            }
        }

        let atomic_patch = crate::katastar::extract_safe_atomic_patch(&rel_path, &orig_content, &processed);
        let entry_id = crate::katastar::register_repair_attempt(
            "compile",
            &err_block,
            &rel_path,
            "ai",
            if atomic_patch.is_some() { "search_replace" } else { "ai_edit" },
            atomic_patch.clone(),
            "",
            &eff_model,
        );

        if std::fs::write(&abs_path, &processed).is_err() {
            continue;
        }

        if has_tsc {
            if let Ok((_ok, _, post_diags)) = crate::self_healing::run_tsc_check(&proj_dir, &local_tsc_js, &enriched_path) {
                let post_file_count = post_diags
                    .iter()
                    .filter(|d| {
                        resolve_project_file_candidate(&proj_dir, &d.file)
                            .unwrap_or_else(|| d.file.replace('\\', "/"))
                            .eq_ignore_ascii_case(&rel_path)
                    })
                    .count();
                let total_spiked = post_diags.len() > before_tsc_errors + 1;
                if post_file_count < file_errs.len() && !total_spiked {
                    crate::katastar::finalize_katastar_outcome(
                        &entry_id,
                        true,
                        "ai",
                        "tsc_noemit",
                        atomic_patch,
                        None,
                        &eff_model,
                    );
                    fixed_files.push(rel_path);
                } else {
                    let _ = std::fs::write(&abs_path, &orig_content);
                    crate::katastar::finalize_katastar_outcome(
                        &entry_id,
                        false,
                        "ai",
                        "tsc_noemit",
                        None,
                        None,
                        &eff_model,
                    );
                    rolled_back_files.push(rel_path);
                }
            }
        } else {
            fixed_files.push(rel_path);
        }
    }

    let _ = crate::orchestrator::generate_axiom_map(&proj_dir);
    let (updated_report, post_diags) = run_general_diagnostics_core(&proj_dir, &project_id, &eff_model, &logs).await;
    let after_tsc_errors = post_diags.len();
    if after_tsc_errors == 0 {
        crate::katastar::complete_pending_project_repairs(&project_id, None, true, "tsc_noemit", &eff_model);
    }

    let summary = format!(
        "Recovery finished (TSC errors: {} -> {}). Fixed: {}; Rolled back: {}.",
        before_tsc_errors,
        after_tsc_errors,
        if fixed_files.is_empty() { "none".to_string() } else { fixed_files.join(", ") },
        if rolled_back_files.is_empty() { "none".to_string() } else { rolled_back_files.join(", ") }
    );

    Ok(DiagnosticRecoveryResult {
        success: after_tsc_errors < before_tsc_errors || !fixed_files.is_empty(),
        fixed_files,
        rolled_back_files,
        before_tsc_errors,
        after_tsc_errors,
        summary,
        updated_report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_temp_diag_proj(suffix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axiom-diag-test-{}-{}", suffix, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_model_adaptation_tiers_small_medium_large() {
        let small = build_model_adaptation_info("qwen2.5-coder:7b");
        assert_eq!(small.param_tier, "small");
        assert_eq!(small.max_files_per_recovery, 2);

        let medium = build_model_adaptation_info("qwen2.5-coder:14b");
        assert_eq!(medium.param_tier, "medium");
        assert_eq!(medium.max_files_per_recovery, 4);

        let large = build_model_adaptation_info("qwen2.5-coder:32b");
        assert_eq!(large.param_tier, "large");
        assert_eq!(large.max_files_per_recovery, 6);
    }

    #[test]
    fn test_scan_missing_api_endpoints_detects_unimplemented_routes_and_allows_dynamic_and_auth() {
        let dir = mk_temp_diag_proj("missing_api");
        std::fs::create_dir_all(dir.join("src/app/api/issues/[id]")).unwrap();
        std::fs::create_dir_all(dir.join("src/hooks")).unwrap();
        std::fs::write(
            dir.join("src/app/api/issues/[id]/route.ts"),
            "export async function GET() { return Response.json({}); }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/hooks/useFinance.ts"),
            r#"
export async function load() {
  await fetch('/api/auth/session');
  await fetch('/api/issues/123');
  await fetch('/api/financial-transactions');
}
"#,
        )
        .unwrap();

        let missing = scan_missing_api_endpoints(&dir);
        assert_eq!(missing.len(), 1, "Only unimplemented /api/financial-transactions must be flagged: {:?}", missing);
        assert_eq!(missing[0].1, "/api/financial-transactions");

        std::fs::write(
            dir.join("src/hooks/useProcessCtrl.ts"),
            r#"
export async function ctrl(id: string) {
  await fetch(`/api/processes/${id}/start`, { method: 'POST' });
  await axios.get('/api/firewall/rules');
}
"#,
        )
        .unwrap();
        let detailed = scan_missing_api_endpoints_detailed(&dir);
        assert!(
            detailed.iter().any(|c| c.endpoint == "/api/processes/[id]/start" && c.methods.contains(&"POST".to_string())),
            "Template literal dynamic path + POST method must be detected: {:?}",
            detailed
        );
        assert!(
            detailed.iter().any(|c| c.endpoint == "/api/firewall/rules" && c.methods.contains(&"GET".to_string())),
            "Static axios GET endpoint must be detected: {:?}",
            detailed
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_detect_bug_loops_from_heal_ledger_and_katastar_suppression() {
        let dir = mk_temp_diag_proj("loop_detect");
        let mut ledger = crate::katastar::ProjectHealLedger::default();
        ledger.files.insert(
            "src/app/dashboard/page.tsx".to_string(),
            crate::katastar::FileErrorLedger {
                file_path: "src/app/dashboard/page.tsx".to_string(),
                resolved: Vec::new(),
                unresolved: vec!["Line 75, Col 10: [TS2552] Cannot find name 'NotificationSystem'.".to_string()],
                attempts: vec![
                    crate::katastar::FileHealAttemptRecord {
                        round: 1,
                        source: "ai".to_string(),
                        outcome: "rolled_back".to_string(),
                        resolved: Vec::new(),
                        unresolved: vec!["Line 75, Col 10: [TS2552] Cannot find name 'NotificationSystem'.".to_string()],
                        summary: "rolled back".to_string(),
                        timestamp: "2026-12-02T00:00:00Z".to_string(),
                    },
                    crate::katastar::FileHealAttemptRecord {
                        round: 2,
                        source: "ai_full_regen".to_string(),
                        outcome: "unchanged".to_string(),
                        resolved: Vec::new(),
                        unresolved: vec!["Line 75, Col 10: [TS2552] Cannot find name 'NotificationSystem'.".to_string()],
                        summary: "unchanged".to_string(),
                        timestamp: "2026-12-02T00:01:00Z".to_string(),
                    },
                ],
            },
        );

        let store = crate::katastar::KatastarStore::default();
        let diags = vec![crate::self_healing::TscDiagnostic {
            file: "src/app/dashboard/page.tsx".to_string(),
            line: 75,
            col: 10,
            code: "TS2552".to_string(),
            message: "Cannot find name 'NotificationSystem'.".to_string(),
        }];
        let logs = vec![
            "ReferenceError: NotificationSystem is not defined at src/app/dashboard/page.tsx:75:10".to_string(),
        ];

        let alerts = detect_bug_loops_from_ledger(&ledger, &store, &diags, &logs, &dir);
        assert_eq!(alerts.len(), 1, "Repeatedly failing file must trigger BugLoopAlert: {:?}", alerts);
        assert_eq!(alerts[0].attempts, 2);
        assert!(alerts[0].unresolved_errors[0].contains("TS2552"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
