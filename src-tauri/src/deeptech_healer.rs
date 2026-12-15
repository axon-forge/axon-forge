//! Phase 5: Multi-Toolchain Verification & Bounded Safe-Zone Self-Healing Pipeline.
//!
//! 1. Spec Parity Gate (`/spec/*.json` + `load_spec_json(...)` cross-runtime links).
//! 2. Rust `cargo check --workspace --tests` + `cargo test --workspace` with shared `CARGO_TARGET_DIR`.
//! 3. Python `py_compile` + `ast` check with conditional `pytest` (when `torch` + `pytest` exist)
//!    or graceful degradation emitting an actionable install recommendation.

use crate::deeptech_validator::{sanitize_deeptech_python_file, sanitize_deeptech_rust_file};
use crate::orchestrator::{call_ollama_scoped_step, emit_manifest_planner_metric};
use crate::templates_deeptech::{
    reconcile_deeptech_runtime_modules, shared_deeptech_target_dir, validate_spec_json_files,
    DeepTechScaffoldOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SpecParityReport {
    pub ok: bool,
    pub spec_files_checked: usize,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RustVerifyReport {
    pub skipped: bool,
    pub cargo_available: bool,
    pub compiled: bool,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub heal_rounds: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PythonVerifyReport {
    pub skipped: bool,
    pub python_available: bool,
    pub torch_available: bool,
    pub pytest_available: bool,
    pub syntax_ok: bool,
    pub pytest_ok: Option<bool>,
    pub degraded_mode: bool,
    pub install_recommendation: Option<String>,
    pub heal_rounds: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeepTechVerifySummary {
    pub spec_parity: SpecParityReport,
    pub rust: RustVerifyReport,
    pub python: PythonVerifyReport,
    pub all_warnings: Vec<String>,
}

fn collect_files_with_ext(root: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !matches!(name, "target" | "__pycache__" | ".pytest_cache" | "node_modules") {
                collect_files_with_ext(&p, ext, out);
            }
        } else if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

/// Stage 1: Validates `/spec/*.json` schemas and checks every `load_spec_json("...")`
/// call in Rust `/runtime` and Python `/lab` resolves to an existing JSON file under `/spec`.
pub fn run_spec_parity_check(proj_dir: &Path) -> SpecParityReport {
    let mut issues = validate_spec_json_files(proj_dir);
    let spec_dir = proj_dir.join("spec");

    let spec_files_checked = std::fs::read_dir(&spec_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("json"))
                .count()
        })
        .unwrap_or(0);

    let mut code_files = Vec::new();
    collect_files_with_ext(&proj_dir.join("runtime").join("src"), "rs", &mut code_files);
    collect_files_with_ext(&proj_dir.join("lab"), "py", &mut code_files);

    if let Ok(re_spec_ref) = regex::Regex::new(r#"load_spec_json\(\s*['"]([A-Za-z0-9_.\-]+\.json)['"]\s*\)"#) {
        let mut checked_refs: HashSet<String> = HashSet::new();
        for cf in code_files {
            let Ok(raw) = std::fs::read_to_string(&cf) else { continue };
            let rel_cf = cf
                .strip_prefix(proj_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| cf.to_string_lossy().to_string());
            for cap in re_spec_ref.captures_iter(&raw) {
                let target_spec = &cap[1];
                let key = format!("{}::{}", rel_cf, target_spec);
                if checked_refs.insert(key) && !spec_dir.join(target_spec).is_file() {
                    issues.push(format!(
                        "Spec parity mismatch: `{}` calls load_spec_json(\"{}\") but `/spec/{}` does not exist.",
                        rel_cf, target_spec, target_spec
                    ));
                }
            }
        }
    }

    SpecParityReport {
        ok: issues.is_empty(),
        spec_files_checked,
        issues,
    }
}

/// Parses `cargo check --message-format=json` output into `rel_file -> Vec<rendered_error>`.
pub fn parse_cargo_json_errors_by_file(stdout: &str, proj_dir: &Path) -> BTreeMap<String, Vec<String>> {
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let proj_norm = proj_dir.to_string_lossy().replace('\\', "/").to_ascii_lowercase();

    for line in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
            continue;
        }
        let Some(msg) = v.get("message") else { continue };
        if msg.get("level").and_then(|l| l.as_str()) != Some("error") {
            continue;
        }
        let rendered = msg
            .get("rendered")
            .and_then(|r| r.as_str())
            .or_else(|| msg.get("message").and_then(|m| m.as_str()))
            .unwrap_or("Rust compile error");

        let span_file = msg
            .get("spans")
            .and_then(|s| s.as_array())
            .and_then(|arr| arr.iter().find(|sp| sp.get("is_primary").and_then(|b| b.as_bool()) == Some(true)).or_else(|| arr.first()))
            .and_then(|sp| sp.get("file_name").and_then(|f| f.as_str()))
            .unwrap_or("runtime/src/lib.rs");

        let mut rel = span_file.replace('\\', "/");
        if rel.to_ascii_lowercase().starts_with(&proj_norm) {
            rel = rel[proj_norm.len()..].trim_start_matches('/').to_string();
        }
        if !rel.starts_with("runtime/") && rel.starts_with("src/") {
            rel = format!("runtime/{}", rel);
        }

        let entry = by_file.entry(rel).or_default();
        if entry.len() < 6 {
            entry.push(rendered.chars().take(420).collect());
        }
    }

    by_file
}

/// Sums `(passed, failed)` counts across all `test result: ... X passed; Y failed` lines from `cargo test`.
pub fn parse_cargo_test_counts(output: &str) -> (usize, usize) {
    let mut total_passed = 0usize;
    let mut total_failed = 0usize;
    let Ok(re) = regex::Regex::new(r"test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed") else {
        return (0, 0);
    };
    for cap in re.captures_iter(output) {
        total_passed += cap[1].parse::<usize>().unwrap_or(0);
        total_failed += cap[2].parse::<usize>().unwrap_or(0);
    }
    (total_passed, total_failed)
}

fn configure_silent_cmd(cmd: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

/// Stage 2: Runs `cargo check --workspace --tests` + `cargo test --workspace` with shared `CARGO_TARGET_DIR`
/// and up to 3 bounded Safe-Zone repair rounds grouped by failing `.rs` file.
pub async fn run_deeptech_rust_check_test_and_heal(
    proj_dir: &Path,
    opts: &DeepTechScaffoldOptions,
    model_id: &str,
) -> RustVerifyReport {
    if !opts.has_rust_runtime() || !proj_dir.join("runtime").join("Cargo.toml").is_file() {
        return RustVerifyReport {
            skipped: true,
            ..Default::default()
        };
    }

    let mut rs_files = Vec::new();
    collect_files_with_ext(&proj_dir.join("runtime").join("src"), "rs", &mut rs_files);
    for rs_path in rs_files {
        let is_lib = rs_path.file_name().and_then(|n| n.to_str()) == Some("lib.rs");
        if is_lib {
            continue;
        }
        if let Ok(src) = std::fs::read_to_string(&rs_path) {
            let rel = rs_path
                .strip_prefix(proj_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| rs_path.to_string_lossy().to_string());
            let clean = sanitize_deeptech_rust_file(&rel, &src);
            if clean != src {
                let _ = std::fs::write(&rs_path, clean);
            }
        }
    }

    reconcile_deeptech_runtime_modules(proj_dir);
    let mut cargo_probe = std::process::Command::new("cargo");
    cargo_probe.arg("--version");
    configure_silent_cmd(&mut cargo_probe);
    let cargo_available = cargo_probe.output().map(|o| o.status.success()).unwrap_or(false);
    if !cargo_available {
        return RustVerifyReport {
            cargo_available: false,
            warnings: vec![
                "Rust toolchain (`cargo`) not found on PATH — install rustup/cargo for automated DeepTech compilation and testing.".to_string(),
            ],
            ..Default::default()
        };
    }

    let shared_target = shared_deeptech_target_dir();
    let _ = std::fs::create_dir_all(&shared_target);
    let runtime_cargo_toml = std::fs::read_to_string(proj_dir.join("runtime").join("Cargo.toml"))
        .unwrap_or_default()
        .chars()
        .take(1200)
        .collect::<String>();

    let run_cargo_check = || -> Result<(bool, String), String> {
        let mut cmd = std::process::Command::new("cargo");
        cmd.args(["check", "--workspace", "--tests", "--message-format=json"])
            .current_dir(proj_dir)
            .env("CARGO_TARGET_DIR", &shared_target);
        configure_silent_cmd(&mut cmd);
        let out = cmd.output().map_err(|e| format!("cargo check spawn error: {}", e))?;
        Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).to_string()))
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut report = RustVerifyReport {
        cargo_available: true,
        ..Default::default()
    };

    const MAX_HEAL_ROUNDS: usize = 3;
    for attempt in 1..=(MAX_HEAL_ROUNDS + 1) {
        match run_cargo_check() {
            Ok((true, _)) => {
                report.compiled = true;
                break;
            }
            Ok((false, stdout)) => {
                let by_file = parse_cargo_json_errors_by_file(&stdout, proj_dir);
                if attempt > MAX_HEAL_ROUNDS || by_file.is_empty() {
                    let summary: Vec<String> = by_file
                        .into_iter()
                        .flat_map(|(f, errs)| errs.into_iter().take(1).map(move |e| format!("{}: {}", f, e)))
                        .take(4)
                        .collect();
                    report.warnings.push(format!("DeepTech Rust cargo check errors: {}", summary.join(" | ")));
                    return report;
                }

                report.heal_rounds = attempt;
                let heal_temp = match attempt {
                    1 => 0.1,
                    2 => 0.25,
                    _ => 0.4,
                };
                let mut err_summary: Vec<String> = Vec::new();
                for (f, errs) in &by_file {
                    if let Some(first_err) = errs.first() {
                        err_summary.push(format!("{}: {}", f, first_err));
                    }
                    if err_summary.len() >= 4 {
                        break;
                    }
                }
                let mut repaired_any = false;
                for (rel_file, errs) in by_file.into_iter().take(8) {
                    if !rel_file.starts_with("runtime/src/") {
                        continue;
                    }
                    let disk_path = proj_dir.join(&rel_file);
                    let Ok(current_src) = std::fs::read_to_string(&disk_path) else {
                        continue;
                    };
                    let sys = "You are a Senior Rust 2021 Systems Engineer. Return ONLY the complete fixed Rust source file with no markdown fences or explanations. Never emit `todo!()` or `unimplemented!()`. No `lazy_static!` or unlinked `rand::`; `blake3` has no `Digest` (use `.to_hex().to_string()` or `hex::encode(...)`); `sqlparser` uses `Parser::parse_sql(&sqlparser::dialect::GenericDialect {}, sql)`; use `a.max(b)` for floats; use `.map_err(|e| e.to_string())?` for `Result<T, String>`. For `sqlparser::ast::Statement`, match enum variants (`Statement::Query(_)`, `Statement::Drop { .. }`, `Statement::Delete(_)`, `Statement::Truncate { .. }`, `Statement::AlterTable { .. }`) — never call nonexistent methods like `.as_select()` or `.as_column_ref()`. Never use `?` inside `OnceLock::get_or_init(|| ...)` closures.";
                    let usr = format!(
                        "Fix these Rust compiler errors in `{}`:\n{}\n\nWorkspace runtime/Cargo.toml:\n{}\n\nCurrent `{}`:\n{}",
                        rel_file,
                        errs.join("\n"),
                        runtime_cargo_toml,
                        rel_file,
                        current_src.chars().take(5000).collect::<String>()
                    );
                    let stem = std::path::Path::new(&rel_file)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("module");
                    let t_heal = std::time::Instant::now();
                    let prompt_chars = sys.chars().count() + usr.chars().count();
                    match call_ollama_scoped_step(&client, model_id, sys, &usr, heal_temp, 2400).await {
                        Some((raw, out_tok)) => {
                            let clean = sanitize_deeptech_rust_file(&rel_file, &raw);
                            let applied = !clean.trim().is_empty()
                                && !clean.contains("unimplemented!(")
                                && !clean.contains("todo!(")
                                && clean != current_src;
                            emit_manifest_planner_metric(
                                &format!("deeptech:rust-heal:{}", stem),
                                model_id,
                                prompt_chars,
                                out_tok,
                                t_heal.elapsed().as_millis() as u64,
                                applied,
                            );
                            if applied {
                                let _ = std::fs::write(&disk_path, clean);
                                repaired_any = true;
                            }
                        }
                        None => {
                            emit_manifest_planner_metric(
                                &format!("deeptech:rust-heal:{}", stem),
                                model_id,
                                prompt_chars,
                                0,
                                t_heal.elapsed().as_millis() as u64,
                                false,
                            );
                        }
                    }
                }
                if repaired_any {
                    reconcile_deeptech_runtime_modules(proj_dir);
                } else {
                    if !err_summary.is_empty() {
                        report.warnings.push(format!("DeepTech Rust cargo check errors: {}", err_summary.join(" | ")));
                    }
                    break;
                }
            }
            Err(e) => {
                report.warnings.push(e);
                return report;
            }
        }
    }

    if !report.compiled {
        return report;
    }

    // Run `cargo test --workspace` with up to 1 healing retry if unit/invariant tests fail.
    for test_round in 1..=2usize {
        let mut cmd = std::process::Command::new("cargo");
        cmd.args(["test", "--workspace", "--", "--nocapture"])
            .current_dir(proj_dir)
            .env("CARGO_TARGET_DIR", &shared_target);
        configure_silent_cmd(&mut cmd);

        match cmd.output() {
            Ok(out) => {
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                let (passed, failed) = parse_cargo_test_counts(&combined);
                report.tests_passed = passed;
                report.tests_failed = failed;

                if out.status.success() && failed == 0 {
                    return report;
                }
                if test_round == 2 {
                    report.warnings.push(format!(
                        "DeepTech `cargo test --workspace` failed ({} passed, {} failed).",
                        passed, failed
                    ));
                    return report;
                }

                // Locate panic file (`runtime/src/<file>.rs`) and run 1 Safe-zone fix round.
                let failing_file = regex::Regex::new(r"(runtime[/\\]src[/\\][A-Za-z0-9_]+\.rs)")
                    .ok()
                    .and_then(|re| re.captures(&combined))
                    .map(|c| c[1].replace('\\', "/"));
                if let Some(rel_file) = failing_file {
                    let disk_path = proj_dir.join(&rel_file);
                    if let Ok(current_src) = std::fs::read_to_string(&disk_path) {
                        report.heal_rounds += 1;
                        let tail: String = combined.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                        let sys = "You are a Senior Rust 2021 Systems Engineer. Fix the failing unit test or bug in the provided module. Output ONLY the full updated `.rs` file without markdown fences.";
                        let usr = format!(
                            "Fix failing tests in `{}`:\n{}\n\nCurrent source:\n{}",
                            rel_file,
                            tail,
                            current_src.chars().take(5000).collect::<String>()
                        );
                        let stem = std::path::Path::new(&rel_file)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("module");
                        let t_heal = std::time::Instant::now();
                        let prompt_chars = sys.chars().count() + usr.chars().count();
                        match call_ollama_scoped_step(&client, model_id, sys, &usr, 0.1, 2400).await {
                            Some((raw, out_tok)) => {
                                let clean = sanitize_deeptech_rust_file(&rel_file, &raw);
                                let applied = !clean.trim().is_empty() && clean != current_src;
                                emit_manifest_planner_metric(
                                    &format!("deeptech:rust-test-heal:{}", stem),
                                    model_id,
                                    prompt_chars,
                                    out_tok,
                                    t_heal.elapsed().as_millis() as u64,
                                    applied,
                                );
                                if applied {
                                    let _ = std::fs::write(&disk_path, clean);
                                    continue;
                                }
                            }
                            None => {
                                emit_manifest_planner_metric(
                                    &format!("deeptech:rust-test-heal:{}", stem),
                                    model_id,
                                    prompt_chars,
                                    0,
                                    t_heal.elapsed().as_millis() as u64,
                                    false,
                                );
                            }
                        }
                    }
                }
                report.warnings.push(format!(
                    "DeepTech `cargo test --workspace` failed ({} passed, {} failed).",
                    passed, failed
                ));
                return report;
            }
            Err(e) => {
                report.warnings.push(format!("cargo test spawn error: {}", e));
                return report;
            }
        }
    }

    report
}

pub fn build_python_degraded_recommendation(torch_available: bool, pytest_available: bool) -> String {
    let missing = match (torch_available, pytest_available) {
        (false, false) => "PyTorch (`torch`) and `pytest`",
        (false, true) => "PyTorch (`torch`)",
        (true, false) => "`pytest`",
        (true, true) => "",
    };
    let verb = if !torch_available && !pytest_available { "are" } else { "is" };
    format!(
        "Python /lab passed `py_compile` + AST syntax verification cleanly (degraded mode because {} {} not installed locally). Recommended for full tensor and `.safetensors` verification: `pip install -r lab/requirements.txt` (or `pip install torch safetensors tokenizers pydantic pytest`).",
        missing, verb
    )
}

fn find_python_binary() -> Option<(String, Vec<String>)> {
    for (prog, prefix_args) in [
        ("python", vec![]),
        ("py", vec!["-3".to_string()]),
        ("python3", vec![]),
    ] {
        let mut cmd = std::process::Command::new(prog);
        cmd.args(&prefix_args).arg("--version");
        configure_silent_cmd(&mut cmd);
        if cmd.output().map(|o| o.status.success()).unwrap_or(false) {
            return Some((prog.to_string(), prefix_args));
        }
    }
    None
}

fn run_python_syntax_ast_check(
    prog: &str,
    prefix_args: &[String],
    lab_dir: &Path,
) -> Result<Vec<(String, String)>, String> {
    let script = r#"
import ast, json, os, py_compile, sys
errs = []
root = sys.argv[1]
for dirpath, dirnames, filenames in os.walk(root):
    dirnames[:] = [d for d in dirnames if d not in ('__pycache__', '.pytest_cache', '.venv')]
    for fn in sorted(filenames):
        if not fn.endswith('.py'):
            continue
        p = os.path.join(dirpath, fn)
        rel = os.path.relpath(p, os.path.dirname(root)).replace('\\', '/')
        try:
            src = open(p, 'r', encoding='utf-8').read()
            ast.parse(src, filename=p)
            py_compile.compile(p, doraise=True)
        except Exception as exc:
            errs.append([rel, str(exc)])
print(json.dumps(errs))
"#;
    let mut cmd = std::process::Command::new(prog);
    cmd.args(prefix_args).arg("-c").arg(script).arg(lab_dir);
    configure_silent_cmd(&mut cmd);
    let out = cmd.output().map_err(|e| format!("python syntax probe failed: {}", e))?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let parsed: Vec<Vec<String>> = serde_json::from_str(raw.trim()).unwrap_or_default();
    let pairs = parsed
        .into_iter()
        .filter_map(|v| {
            if v.len() >= 2 {
                Some((v[0].clone(), v[1].clone()))
            } else {
                None
            }
        })
        .collect();
    Ok(pairs)
}

pub fn apply_ml_guardrail_fallback(report: &mut PythonVerifyReport, guardrail_res: Result<(), String>) -> bool {
    if let Err(msg) = guardrail_res {
        report.degraded_mode = true;
        report.pytest_ok = None;
        report.install_recommendation = Some(msg.clone());
        report.warnings.push(msg);
        return false;
    }
    true
}

/// Stage 3: Verifies `/lab/**/*.py` via `py_compile` + `ast` (with 2-round healing), runs `pytest -q` when
/// `torch` + `pytest` are available and thermal/load guardrails pass, or degrades cleanly.
pub async fn run_deeptech_python_verify_and_heal(
    proj_dir: &Path,
    opts: &DeepTechScaffoldOptions,
    model_id: &str,
) -> PythonVerifyReport {
    let lab_dir = proj_dir.join("lab");
    if !opts.has_python_lab() || !lab_dir.is_dir() {
        return PythonVerifyReport {
            skipped: true,
            ..Default::default()
        };
    }

    let Some((prog, prefix_args)) = find_python_binary() else {
        let rec = "Python 3.10+ not found on PATH — skipping py_compile/pytest verification. Install Python 3.10+ and run: `pip install -r lab/requirements.txt`.".to_string();
        return PythonVerifyReport {
            python_available: false,
            degraded_mode: true,
            install_recommendation: Some(rec.clone()),
            warnings: vec![rec],
            ..Default::default()
        };
    };

    // Probe torch & pytest availability
    let mut probe = std::process::Command::new(&prog);
    probe
        .args(&prefix_args)
        .arg("-c")
        .arg("import importlib.util as u; print(int(bool(u.find_spec('torch'))), int(bool(u.find_spec('pytest'))))");
    configure_silent_cmd(&mut probe);
    let (torch_available, pytest_available) = probe
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            let parts: Vec<&str> = s.split_whitespace().collect();
            (
                parts.first().copied() == Some("1"),
                parts.get(1).copied() == Some("1"),
            )
        })
        .unwrap_or((false, false));

    let mut report = PythonVerifyReport {
        python_available: true,
        torch_available,
        pytest_available,
        ..Default::default()
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    // Bounded py_compile + AST check & 2-round healing loop
    for round in 1..=2usize {
        match run_python_syntax_ast_check(&prog, &prefix_args, &lab_dir) {
            Ok(errs) if errs.is_empty() => {
                report.syntax_ok = true;
                break;
            }
            Ok(errs) => {
                if round == 2 {
                    let msg = errs
                        .iter()
                        .take(3)
                        .map(|(f, e)| format!("{}: {}", f, e))
                        .collect::<Vec<_>>()
                        .join(" | ");
                    report.warnings.push(format!("Python py_compile/AST errors: {}", msg));
                    return report;
                }
                report.heal_rounds = round;
                for (rel_file, err) in errs.into_iter().take(3) {
                    let disk_path = proj_dir.join(&rel_file);
                    let Ok(current_src) = std::fs::read_to_string(&disk_path) else {
                        continue;
                    };
                    let sys = "You are a Principal Python 3.10+ & PyTorch Engineer. Return ONLY the complete fixed Python file without markdown fences or placeholders.";
                    let usr = format!(
                        "Fix Python syntax/AST error in `{}`:\n{}\n\nCurrent file:\n{}",
                        rel_file,
                        err,
                        current_src.chars().take(5000).collect::<String>()
                    );
                    let stem = std::path::Path::new(&rel_file)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("module");
                    let t_heal = std::time::Instant::now();
                    let prompt_chars = sys.chars().count() + usr.chars().count();
                    match call_ollama_scoped_step(&client, model_id, sys, &usr, 0.1, 2200).await {
                        Some((raw, out_tok)) => {
                            let clean = sanitize_deeptech_python_file(&rel_file, &raw);
                            let applied = !clean.trim().is_empty() && clean != current_src;
                            emit_manifest_planner_metric(
                                &format!("deeptech:py-heal:{}", stem),
                                model_id,
                                prompt_chars,
                                out_tok,
                                t_heal.elapsed().as_millis() as u64,
                                applied,
                            );
                            if applied {
                                let _ = std::fs::write(&disk_path, clean);
                            }
                        }
                        None => {
                            emit_manifest_planner_metric(
                                &format!("deeptech:py-heal:{}", stem),
                                model_id,
                                prompt_chars,
                                0,
                                t_heal.elapsed().as_millis() as u64,
                                false,
                            );
                        }
                    }
                }
            }
            Err(e) => {
                report.warnings.push(e);
                return report;
            }
        }
    }

    if !report.syntax_ok {
        return report;
    }

    if !torch_available || !pytest_available {
        let rec = build_python_degraded_recommendation(torch_available, pytest_available);
        report.degraded_mode = true;
        report.pytest_ok = None;
        report.install_recommendation = Some(rec.clone());
        report.warnings.push(rec);
        return report;
    }

    if !apply_ml_guardrail_fallback(&mut report, crate::resource_guard::check_ml_thermal_and_load_guardrail()) {
        return report;
    }

    // Full pytest dry-run (CPU / SPEC_DIR)
    for pt_round in 1..=2usize {
        let mut cmd = std::process::Command::new(&prog);
        cmd.args(&prefix_args)
            .args(["-m", "pytest", "-q"])
            .current_dir(&lab_dir)
            .env("SPEC_DIR", proj_dir.join("spec"));
        configure_silent_cmd(&mut cmd);

        match cmd.output() {
            Ok(out) => {
                if out.status.success() {
                    report.pytest_ok = Some(true);
                    return report;
                }
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                if pt_round == 2 {
                    report.pytest_ok = Some(false);
                    let snippet: String = combined.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
                    report.warnings.push(format!("Python pytest failed: {}", snippet));
                    return report;
                }

                let failing_py = regex::Regex::new(r"([A-Za-z0-9_./\\]+\.py):\d+")
                    .ok()
                    .and_then(|re| re.captures(&combined))
                    .map(|c| {
                        let raw_p = c[1].replace('\\', "/");
                        if raw_p.starts_with("lab/") {
                            raw_p
                        } else {
                            format!("lab/{}", raw_p.trim_start_matches("./"))
                        }
                    });
                if let Some(rel_py) = failing_py {
                    let disk_path = proj_dir.join(&rel_py);
                    if let Ok(current_src) = std::fs::read_to_string(&disk_path) {
                        report.heal_rounds += 1;
                        let tail: String = combined.lines().rev().take(35).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                        let sys = "You are a Principal PyTorch ML Engineer. Fix the failing pytest/shape issue in this file. Output ONLY the complete updated Python code without markdown fences.";
                        let usr = format!(
                            "Fix pytest failure in `{}`:\n{}\n\nCurrent file:\n{}",
                            rel_py,
                            tail,
                            current_src.chars().take(5000).collect::<String>()
                        );
                        let stem = std::path::Path::new(&rel_py)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("module");
                        let t_heal = std::time::Instant::now();
                        let prompt_chars = sys.chars().count() + usr.chars().count();
                        match call_ollama_scoped_step(&client, model_id, sys, &usr, 0.1, 2200).await {
                            Some((raw, out_tok)) => {
                                let clean = sanitize_deeptech_python_file(&rel_py, &raw);
                                let applied = !clean.trim().is_empty() && clean != current_src;
                                emit_manifest_planner_metric(
                                    &format!("deeptech:pytest-heal:{}", stem),
                                    model_id,
                                    prompt_chars,
                                    out_tok,
                                    t_heal.elapsed().as_millis() as u64,
                                    applied,
                                );
                                if applied {
                                    let _ = std::fs::write(&disk_path, clean);
                                    continue;
                                }
                            }
                            None => {
                                emit_manifest_planner_metric(
                                    &format!("deeptech:pytest-heal:{}", stem),
                                    model_id,
                                    prompt_chars,
                                    0,
                                    t_heal.elapsed().as_millis() as u64,
                                    false,
                                );
                            }
                        }
                    }
                }
                report.pytest_ok = Some(false);
                report.warnings.push("Python pytest failed; inspect `.axiom/deeptech_verify_report.json`.".to_string());
                return report;
            }
            Err(e) => {
                report.pytest_ok = Some(false);
                report.warnings.push(format!("pytest spawn error: {}", e));
                return report;
            }
        }
    }

    report
}

/// Top-level Phase 5 suite: Spec Parity -> Rust cargo check/test -> Python py_compile/AST/pytest.
/// Persists structured summary to `.axiom/deeptech_verify_report.json`.
pub async fn run_deeptech_verification_suite(
    proj_dir: &Path,
    opts: &DeepTechScaffoldOptions,
    model_id: &str,
) -> DeepTechVerifySummary {
    let spec_parity = run_spec_parity_check(proj_dir);
    let rust = run_deeptech_rust_check_test_and_heal(proj_dir, opts, model_id).await;
    let python = run_deeptech_python_verify_and_heal(proj_dir, opts, model_id).await;

    let mut all_warnings = Vec::new();
    all_warnings.extend(spec_parity.issues.clone());
    all_warnings.extend(rust.warnings.clone());
    all_warnings.extend(python.warnings.clone());

    let summary = DeepTechVerifySummary {
        spec_parity,
        rust,
        python,
        all_warnings,
    };

    let report_path = proj_dir.join(".axiom").join("deeptech_verify_report.json");
    if let Some(parent) = report_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(pretty) = serde_json::to_string_pretty(&summary) {
        let _ = std::fs::write(report_path, pretty);
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spec_parity_check_and_cargo_parsers() {
        let dir = std::env::temp_dir().join(format!("axiom_dt_heal_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("spec")).unwrap();
        std::fs::create_dir_all(dir.join("runtime/src")).unwrap();
        std::fs::write(dir.join("spec/constitution_articles.json"), r#"{"ART_01":"Human Inviolability"}"#).unwrap();
        std::fs::write(
            dir.join("runtime/src/constitution.rs"),
            r#"pub fn init() { let _ = crate::spec_loader::load_spec_json("missing_file.json"); }"#,
        )
        .unwrap();

        let bad_rep = run_spec_parity_check(&dir);
        assert!(!bad_rep.ok);
        assert!(bad_rep.issues.iter().any(|i| i.contains("missing_file.json")));

        std::fs::write(
            dir.join("runtime/src/constitution.rs"),
            r#"pub fn init() { let _ = crate::spec_loader::load_spec_json("constitution_articles.json"); }"#,
        )
        .unwrap();
        let ok_rep = run_spec_parity_check(&dir);
        assert!(ok_rep.ok, "Expected parity check to pass: {:?}", ok_rep.issues);
        assert_eq!(ok_rep.spec_files_checked, 1);

        let cargo_json = concat!(
            r#"{"reason":"compiler-message","message":{"level":"error","rendered":"error[E0308]: mismatched types","spans":[{"file_name":"runtime\\src\\veto_loop.rs","is_primary":true}]}}"#,
            "\n",
            r#"{"reason":"compiler-message","message":{"level":"warning","rendered":"unused variable","spans":[{"file_name":"runtime/src/veto_loop.rs","is_primary":true}]}}"#
        );
        let parsed = parse_cargo_json_errors_by_file(cargo_json, &dir);
        assert_eq!(parsed.get("runtime/src/veto_loop.rs").map(|v| v.len()), Some(1));

        let test_out = "test result: ok. 7 passed; 0 failed; 0 ignored\ntest result: FAILED. 3 passed; 2 failed; 0 ignored\n";
        assert_eq!(parse_cargo_test_counts(test_out), (10, 2));

        let rec = build_python_degraded_recommendation(false, false);
        assert!(rec.contains("PyTorch (`torch`) and `pytest`") && rec.contains("pip install -r lab/requirements.txt"));

        let mut ml_rep = PythonVerifyReport {
            python_available: true,
            torch_available: true,
            pytest_available: true,
            syntax_ok: true,
            ..Default::default()
        };
        let allow_hot = apply_ml_guardrail_fallback(&mut ml_rep, Err("Thermal guardrail active: 82°C".to_string()));
        assert!(!allow_hot);
        assert!(ml_rep.degraded_mode);
        assert!(ml_rep.syntax_ok);
        assert_eq!(ml_rep.pytest_ok, None);
        assert!(ml_rep.warnings.iter().any(|w| w.contains("Thermal guardrail")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_deeptech_tauri_hitl_control_plane_scaffold_and_spec_parity() {
        let dir = std::env::temp_dir().join(format!("axiom_dt_hitl_{}", uuid::Uuid::new_v4()));
        let manifest = serde_json::json!({
            "projectType": "deeptech-hybrid",
            "softwareSpecs": {
                "deepTechSpec": {
                    "runtimeTopology": "deeptech-hybrid",
                    "includeControlPlaneUi": true,
                    "rustCrates": ["candle-core", "blake3", "serde_json"],
                    "pythonPackages": ["torch", "safetensors", "pytest"]
                }
            }
        });
        let opts = crate::templates_deeptech::extract_deeptech_options(&manifest, "AxonVault", "deeptech-hybrid");
        assert!(opts.include_control_plane_ui);
        crate::templates_deeptech::ensure_deeptech_scaffold(&dir, &opts);

        let planned = vec![
            serde_json::json!({"path":"spec/constitution_articles.json","subsystem":"spec","language":"json"}),
            serde_json::json!({"path":"runtime/src/constitution.rs","subsystem":"rust_runtime","language":"rust"}),
            serde_json::json!({"path":"lab/src/models/physics_core.py","subsystem":"python_lab","language":"python"}),
            serde_json::json!({"path":"control-plane/src/App.tsx","subsystem":"control_plane_ui","language":"tsx"}),
            serde_json::json!({"path":"control-plane/src-tauri/src/commands.rs","subsystem":"control_plane_ui","language":"rust"})
        ];
        let sanitized = crate::deeptech_planner::sanitize_deeptech_planned_files(planned, &opts);
        let paths: Vec<String> = sanitized
            .iter()
            .filter_map(|v| v.get("path").and_then(|p| p.as_str()).map(|s| s.to_string()))
            .collect();
        assert!(paths.contains(&"control-plane/src/App.tsx".to_string()));
        assert!(paths.contains(&"control-plane/src-tauri/src/commands.rs".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
