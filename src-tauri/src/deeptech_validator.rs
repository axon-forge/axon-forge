//! Phase 4: Anti-Placeholder Validator, Algorithmic Contract Fulfillment Gate,
//! and Deterministic Sanitizers for Rust, Python, JSON `/spec`, and TS domain engines.

use serde_json::Value;
use std::path::Path;

fn strip_markdown_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("```") {
        let mut lines: Vec<&str> = trimmed.lines().collect();
        if !lines.is_empty() && lines[0].trim_start().starts_with("```") {
            lines.remove(0);
        }
        if let Some(last) = lines.last() {
            if last.trim() == "```" {
                lines.pop();
            }
        }
        return format!("{}\n", lines.join("\n"));
    }
    raw.to_string()
}

fn contains_word(src: &str, word: &str) -> bool {
    let Ok(re) = regex::Regex::new(&format!(r"\b{}\b", regex::escape(word))) else {
        return false;
    };
    re.is_match(src)
}

/// Advances past Rust string literals, raw strings (`r#"..."#`), char literals, or comments.
fn skip_rust_non_code(bytes: &[u8], i: usize) -> Option<usize> {
    let n = bytes.len();
    if i >= n {
        return None;
    }
    // Line comment
    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
        let mut j = i + 2;
        while j < n && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }
    // Block comment
    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
        let mut j = i + 2;
        while j + 1 < n {
            if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                return Some(j + 2);
            }
            j += 1;
        }
        return Some(n);
    }
    // Raw string `r"..."` or `r#"..."#`
    if bytes[i] == b'r' {
        let mut j = i + 1;
        let mut hashes = 0usize;
        while j < n && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if j < n && bytes[j] == b'"' {
            j += 1;
            while j < n {
                if bytes[j] == b'"' {
                    let mut h = 0usize;
                    while h < hashes && bytes.get(j + 1 + h) == Some(&b'#') {
                        h += 1;
                    }
                    if h == hashes {
                        return Some(j + 1 + hashes);
                    }
                }
                j += 1;
            }
            return Some(n);
        }
    }
    // Regular string literal `"..."`
    if bytes[i] == b'"' {
        let mut j = i + 1;
        while j < n {
            if bytes[j] == b'\\' {
                j += 2;
                continue;
            }
            if bytes[j] == b'"' {
                return Some(j + 1);
            }
            j += 1;
        }
        return Some(n);
    }
    // Char literal `'x'` or `'\n'` (does not match lifetimes like `'a` or `'static`)
    if bytes[i] == b'\'' {
        if bytes.get(i + 1) == Some(&b'\\') {
            let mut j = i + 2;
            while j < n && j < i + 6 {
                if bytes[j] == b'\'' {
                    return Some(j + 1);
                }
                j += 1;
            }
        } else if i + 2 < n && bytes[i + 2] == b'\'' && bytes[i + 1] != b'\'' {
            return Some(i + 3);
        }
    }
    None
}

/// Finds the matching delimiter (`open_ch` -> `close_ch`) starting at `open_idx`, respecting strings and comments.
fn find_matching_delim(src: &str, open_idx: usize, open_ch: u8, close_ch: u8) -> Option<usize> {
    let bytes = src.as_bytes();
    if bytes.get(open_idx) != Some(&open_ch) {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < bytes.len() {
        if let Some(next_i) = skip_rust_non_code(bytes, i) {
            i = next_i;
            continue;
        }
        if bytes[i] == open_ch {
            depth += 1;
        } else if bytes[i] == close_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn split_top_level_args(inner: &str) -> Vec<&str> {
    let bytes = inner.as_bytes();
    let mut args = Vec::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next_i) = skip_rust_non_code(bytes, i) {
            i = next_i;
            continue;
        }
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b',' if paren == 0 && bracket == 0 && brace == 0 => {
                let seg = inner[start..i].trim();
                if !seg.is_empty() {
                    args.push(seg);
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        args.push(tail);
    }
    args
}

/// Pass A: Removes nonexistent `blake3::Digest` imports from `use blake3::...`.
fn strip_blake3_digest_import(src: &str) -> String {
    let mut out = src.to_string();
    if let Ok(re_single) = regex::Regex::new(r"(?m)^\s*use\s+blake3::Digest\s*;\s*\r?\n?") {
        out = re_single.replace_all(&out, "").to_string();
    }
    if let Ok(re_braced) = regex::Regex::new(r"(?m)^([ \t]*)use\s+blake3::\{([^}]+)\}\s*;") {
        let mut rebuilt = String::with_capacity(out.len());
        let mut last = 0usize;
        for cap in re_braced.captures_iter(&out) {
            let m = cap.get(0).unwrap();
            rebuilt.push_str(&out[last..m.start()]);
            let indent = &cap[1];
            let kept: Vec<&str> = cap[2]
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "Digest")
                .collect();
            if kept.len() == 1 {
                rebuilt.push_str(&format!("{}use blake3::{};", indent, kept[0]));
            } else if kept.len() > 1 {
                rebuilt.push_str(&format!("{}use blake3::{{{}}};", indent, kept.join(", ")));
            }
            last = m.end();
        }
        rebuilt.push_str(&out[last..]);
        out = rebuilt;
    }
    out
}

/// Pass B: Ensures `.to_hex()` yields `String` where expected and fixes `format!("{:x}", hash_or_bytes)`
/// without touching integer hex formatting (`format!("{:x}", 255u32)`).
fn fix_blake3_formatting(src: &str) -> String {
    let mut out = src.to_string();

    if out.contains("blake3") {
        if let Ok(re_to_hex) = regex::Regex::new(r"\.to_hex\(\)") {
            let mut rebuilt = String::with_capacity(out.len() + 64);
            let mut last = 0usize;
            for m in re_to_hex.find_iter(&out) {
                rebuilt.push_str(&out[last..m.end()]);
                let after = out[m.end()..].trim_start();
                let already_converted = after.starts_with(".to_string(")
                    || after.starts_with(".as_str(")
                    || after.starts_with(".as_bytes(")
                    || after.starts_with(".chars(");
                if !already_converted {
                    rebuilt.push_str(".to_string()");
                }
                last = m.end();
            }
            rebuilt.push_str(&out[last..]);
            out = rebuilt;
        }
    }

    // Extract field/variable identifiers declared as `[u8; N]` or `blake3::Hash` / `.finalize()`
    let mut byte_arr_idents: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut hash_idents: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(re_byte_arr) = regex::Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?:&\s*)?\[u8(?:\s*;\s*\d+)?\]") {
        for cap in re_byte_arr.captures_iter(&out) {
            byte_arr_idents.insert(cap[1].to_string());
        }
    }
    if let Ok(re_hash_ty) = regex::Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?:blake3::)?Hash\b") {
        for cap in re_hash_ty.captures_iter(&out) {
            hash_idents.insert(cap[1].to_string());
        }
    }
    if let Ok(re_hash_let) = regex::Regex::new(r"(?m)\blet\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=[^\n;]*(?:\.finalize\(\)|blake3::hash\()") {
        for cap in re_hash_let.captures_iter(&out) {
            hash_idents.insert(cap[1].to_string());
        }
    }

    if let Ok(re_fmt) = regex::Regex::new(r#"format!\s*\(\s*"\{:(?:02)?[xX]\}"\s*,\s*"#) {
        let mut rebuilt = String::with_capacity(out.len() + 32);
        let mut cursor = 0usize;
        while let Some(m) = re_fmt.find_at(&out, cursor) {
            let open_paren = match out[m.start()..m.end()].find('(') {
                Some(off) => m.start() + off,
                None => break,
            };
            let Some(close_paren) = find_matching_delim(&out, open_paren, b'(', b')') else {
                break;
            };
            rebuilt.push_str(&out[cursor..m.start()]);
            let expr = out[m.end()..close_paren].trim();
            let clean_expr = expr.trim_start_matches('&').trim();
            let trailing_ident = clean_expr.rsplit('.').next().unwrap_or(clean_expr).trim();

            if expr.ends_with(".finalize()") {
                rebuilt.push_str(&format!("{}.to_hex().to_string()", expr));
            } else if byte_arr_idents.contains(trailing_ident) {
                rebuilt.push_str(&format!("hex::encode({})", expr));
            } else if hash_idents.contains(trailing_ident) {
                rebuilt.push_str(&format!("{}.to_hex().to_string()", clean_expr));
            } else {
                rebuilt.push_str(&out[m.start()..=close_paren]);
            }
            cursor = close_paren + 1;
        }
        rebuilt.push_str(&out[cursor..]);
        out = rebuilt;
    }

    out
}

/// Pass C: Removes `lazy_static` crate imports and converts indented local `lazy_static! { static ref X: T = ...; }`
/// blocks inside functions into plain `let X: T = ...;` bindings.
fn fix_local_lazy_static(src: &str) -> String {
    let mut out = src.to_string();
    if let Ok(re_ext) = regex::Regex::new(r"(?m)^\s*#\[macro_use\]\s*extern\s+crate\s+lazy_static\s*;\s*\r?\n?") {
        out = re_ext.replace_all(&out, "").to_string();
    }
    if let Ok(re_use) = regex::Regex::new(r"(?m)^\s*use\s+lazy_static::lazy_static\s*;\s*\r?\n?") {
        out = re_use.replace_all(&out, "").to_string();
    }

    if let Ok(re_macro) = regex::Regex::new(r"(?m)^([ \t]{4,})lazy_static!\s*\{") {
        let mut rebuilt = String::with_capacity(out.len());
        let mut cursor = 0usize;
        while let Some(cap) = re_macro.captures_at(&out, cursor) {
            let m = cap.get(0).unwrap();
            let open_brace = m.end() - 1;
            let Some(close_brace) = find_matching_delim(&out, open_brace, b'{', b'}') else {
                break;
            };
            let indent = &cap[1];
            let body = out[open_brace + 1..close_brace].trim();
            if let Ok(re_ref) = regex::Regex::new(
                r"(?s)^(?:pub\s+)?static\s+ref\s+([A-Za-z_][A-Za-z0-9_]*)\s*:\s*([^=]+?)\s*=\s*(.+?);\s*$",
            ) {
                if let Some(rcap) = re_ref.captures(body) {
                    let ident = rcap[1].trim();
                    let ty = rcap[2].trim();
                    let expr = rcap[3].trim();
                    // Only rewrite single-ref blocks
                    if !expr.contains("static ref ") {
                        rebuilt.push_str(&out[cursor..m.start()]);
                        rebuilt.push_str(&format!("{}let {}: {} = {};", indent, ident, ty, expr));
                        cursor = close_brace + 1;
                        continue;
                    }
                }
            }
            rebuilt.push_str(&out[cursor..=close_brace]);
            cursor = close_brace + 1;
        }
        rebuilt.push_str(&out[cursor..]);
        out = rebuilt;
    }

    out
}

/// Pass D: Fixes single-argument `Parser::parse_sql(sql)` into `Parser::parse_sql(&sqlparser::dialect::GenericDialect {}, sql)`.
fn fix_sqlparser_single_arg(src: &str) -> String {
    let mut rebuilt = String::with_capacity(src.len() + 64);
    let needle = "Parser::parse_sql(";
    let mut cursor = 0usize;
    while let Some(rel) = src[cursor..].find(needle) {
        let start = cursor + rel;
        let open_paren = start + needle.len() - 1;
        let Some(close_paren) = find_matching_delim(src, open_paren, b'(', b')') else {
            break;
        };
        rebuilt.push_str(&src[cursor..start]);
        let inner = &src[open_paren + 1..close_paren];
        let args = split_top_level_args(inner);
        if args.len() == 1 {
            rebuilt.push_str(&format!(
                "Parser::parse_sql(&sqlparser::dialect::GenericDialect {{}}, {})",
                args[0]
            ));
        } else {
            rebuilt.push_str(&src[start..=close_paren]);
        }
        cursor = close_paren + 1;
    }
    rebuilt.push_str(&src[cursor..]);
    rebuilt
}

/// Pass E: Rewrites `std::cmp::max(a, b)` / `cmp::max(a, b)` (and `min`) on floats to `f64::max`/`min`.
fn fix_float_cmp_max_min(src: &str) -> String {
    if !contains_word(src, "f64") && !contains_word(src, "f32") {
        return src.to_string();
    }
    let mut float_vars: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(re_ty) = regex::Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?:f64|f32)\b") {
        for cap in re_ty.captures_iter(src) {
            float_vars.insert(cap[1].to_string());
        }
    }
    if let Ok(re_let) = regex::Regex::new(r"\blet\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*-?\d+\.\d+") {
        for cap in re_let.captures_iter(src) {
            float_vars.insert(cap[1].to_string());
        }
    }

    let re_float_lit = regex::Regex::new(r"\d+\.\d+").unwrap();
    let re_bare_num = regex::Regex::new(r"^-?\d+(?:\.\d+)?$").unwrap();
    let is_float_arg = |expr: &str| -> bool {
        if re_float_lit.is_match(expr) || expr.contains("f64") || expr.contains("f32") {
            return true;
        }
        float_vars.iter().any(|v| contains_word(expr, v))
    };

    let Ok(re_cmp) = regex::Regex::new(r"(?:std::)?cmp::(max|min)\s*\(") else {
        return src.to_string();
    };
    let mut rebuilt = String::with_capacity(src.len() + 16);
    let mut cursor = 0usize;
    while let Some(cap) = re_cmp.captures_at(src, cursor) {
        let m = cap.get(0).unwrap();
        let open_paren = m.end() - 1;
        let Some(close_paren) = find_matching_delim(src, open_paren, b'(', b')') else {
            break;
        };
        rebuilt.push_str(&src[cursor..m.start()]);
        let op = &cap[1];
        let inner = &src[open_paren + 1..close_paren];
        let args = split_top_level_args(inner);
        if args.len() == 2 && (is_float_arg(args[0]) || is_float_arg(args[1])) {
            let lhs = args[0];
            let rhs = args[1];
            if re_bare_num.is_match(lhs) && !re_bare_num.is_match(rhs) {
                rebuilt.push_str(&format!("({}).{}({})", rhs, op, lhs));
            } else if re_bare_num.is_match(lhs) && re_bare_num.is_match(rhs) {
                let lhs_typed = if lhs.contains('.') {
                    format!("{}_f64", lhs)
                } else {
                    format!("{}.0_f64", lhs)
                };
                rebuilt.push_str(&format!("({}).{}({})", lhs_typed, op, rhs));
            } else {
                rebuilt.push_str(&format!("({}).{}({})", lhs, op, rhs));
            }
        } else {
            rebuilt.push_str(&src[m.start()..=close_paren]);
        }
        cursor = close_paren + 1;
    }
    rebuilt.push_str(&src[cursor..]);
    rebuilt
}

/// Pass F: Converts bare `?` on `Regex::new(...)`, `serde_json::...(...)`, and `fs::...(...)`
/// strictly inside functions returning `Result<..., String>` / `Result<..., std::string::String>`.
fn fix_result_string_try_errors(src: &str) -> String {
    let Ok(re_fn_sig) = regex::Regex::new(
        r"(?s)\bfn\s+[A-Za-z_][A-Za-z0-9_]*[^{;]*->\s*(?:std::result::)?Result\s*<[^>]+,\s*(?:std::string::)?String\s*>\s*\{",
    ) else {
        return src.to_string();
    };
    let Ok(re_call) = regex::Regex::new(
        r"(?:(?:regex::)?Regex::new|serde_json::(?:to_string_pretty|to_string|to_vec|from_str|from_slice|to_value|from_value)(?:::<[^>]+>)?|(?:std::)?fs::(?:read_to_string|read|write|create_dir_all|remove_file))\s*\(",
    ) else {
        return src.to_string();
    };

    let mut fn_spans: Vec<(usize, usize)> = Vec::new();
    let mut scan = 0usize;
    while let Some(m) = re_fn_sig.find_at(src, scan) {
        let open_brace = m.end() - 1;
        if let Some(close_brace) = find_matching_delim(src, open_brace, b'{', b'}') {
            fn_spans.push((open_brace, close_brace));
            scan = close_brace + 1;
        } else {
            scan = m.end();
        }
    }
    if fn_spans.is_empty() {
        return src.to_string();
    }

    let rewrite_body = |body: &str| -> String {
        let mut out = String::with_capacity(body.len() + 64);
        let mut pos = 0usize;
        while let Some(m) = re_call.find_at(body, pos) {
            let open_paren = m.end() - 1;
            let Some(close_paren) = find_matching_delim(body, open_paren, b'(', b')') else {
                break;
            };
            let rest = &body[close_paren + 1..];
            let ws_len = rest.len() - rest.trim_start().len();
            if rest[ws_len..].starts_with('?') {
                let q_pos = close_paren + 1 + ws_len;
                out.push_str(&body[pos..=close_paren]);
                out.push_str(".map_err(|e| e.to_string())?");
                pos = q_pos + 1;
            } else {
                out.push_str(&body[pos..=close_paren]);
                pos = close_paren + 1;
            }
        }
        out.push_str(&body[pos..]);
        out
    };

    let mut rebuilt = String::with_capacity(src.len() + 64);
    let mut cursor = 0usize;
    for (start, end) in fn_spans {
        if start < cursor || end >= src.len() {
            continue;
        }
        rebuilt.push_str(&src[cursor..start]);
        rebuilt.push_str(&rewrite_body(&src[start..=end]));
        cursor = end + 1;
    }
    rebuilt.push_str(&src[cursor..]);
    rebuilt
}

/// Pass G: Replaces invalid `?` (including `.map_err(...)?`) inside `OnceLock::get_or_init(|| ...)`
/// closures with `.expect("OnceLock initialization failed")`. Leaves `.get_or_try_init(...)` untouched.
fn fix_oncelock_try_in_closure(src: &str) -> String {
    let needle = ".get_or_init(";
    let mut rebuilt = String::with_capacity(src.len() + 32);
    let mut cursor = 0usize;
    while let Some(rel) = src[cursor..].find(needle) {
        let start = cursor + rel;
        let open_paren = start + needle.len() - 1;
        let Some(close_paren) = find_matching_delim(src, open_paren, b'(', b')') else {
            break;
        };
        rebuilt.push_str(&src[cursor..=open_paren]);
        let inner = &src[open_paren + 1..close_paren];
        if inner.trim_start().starts_with("||") {
            let bytes = inner.as_bytes();
            let mut fixed_inner = String::with_capacity(inner.len() + 32);
            let mut i = 0usize;
            while i < bytes.len() {
                if let Some(next_i) = skip_rust_non_code(bytes, i) {
                    fixed_inner.push_str(&inner[i..next_i]);
                    i = next_i;
                    continue;
                }
                if inner[i..].starts_with(".map_err(") {
                    let map_open = i + ".map_err(".len() - 1;
                    if let Some(map_close) = find_matching_delim(inner, map_open, b'(', b')') {
                        let after = &inner[map_close + 1..];
                        let ws = after.len() - after.trim_start().len();
                        if after[ws..].starts_with('?') {
                            fixed_inner.push_str(".expect(\"OnceLock initialization failed\")");
                            i = map_close + 1 + ws + 1;
                            continue;
                        }
                    }
                }
                if bytes[i] == b'?' {
                    fixed_inner.push_str(".expect(\"OnceLock initialization failed\")");
                    i += 1;
                    continue;
                }
                fixed_inner.push(bytes[i] as char);
                i += 1;
            }
            rebuilt.push_str(&fixed_inner);
        } else {
            rebuilt.push_str(inner);
        }
        rebuilt.push(')');
        cursor = close_paren + 1;
    }
    rebuilt.push_str(&src[cursor..]);
    rebuilt
}

/// Pass H: Strips standalone bare `use rand;` imports when `rand::` is never referenced in the file.
fn strip_unused_bare_rand_import(src: &str) -> String {
    if src.contains("rand::") {
        return src.to_string();
    }
    if let Ok(re_bare_rand) = regex::Regex::new(r"(?m)^\s*use\s+rand\s*;\s*\r?\n?") {
        return re_bare_rand.replace_all(src, "").to_string();
    }
    src.to_string()
}

/// Pass I: Adds `Clone` derive to locally declared structs/enums used inside `vec![Type...; N]`
/// whenever `Clone` is missing and no non-Clone OS/sync handle field is present.
fn fix_vec_repeat_missing_clone(src: &str) -> String {
    let Ok(re_vec) = regex::Regex::new(
        r"vec!\s*\[\s*([A-Z][A-Za-z0-9_]*)\s*(?:::[A-Za-z_][A-Za-z0-9_]*\s*\([^;\]]*\)|\{[^;\]]*\})\s*;\s*[^\]]+\]",
    ) else {
        return src.to_string();
    };
    let mut candidate_types: Vec<String> = Vec::new();
    for cap in re_vec.captures_iter(src) {
        let ty = cap[1].to_string();
        if !candidate_types.contains(&ty) {
            candidate_types.push(ty);
        }
    }
    if candidate_types.is_empty() {
        return src.to_string();
    }

    let non_clone_handles = [
        "File", "Mutex", "RwLock", "Receiver", "Sender", "JoinHandle", "TcpStream", "BufReader", "BufWriter",
    ];
    let mut out = src.to_string();

    for ty in candidate_types {
        if let Ok(re_impl_clone) = regex::Regex::new(&format!(r"\bimpl\s+(?:<[^>]*>\s+)?Clone\s+for\s+{}\b", regex::escape(&ty))) {
            if re_impl_clone.is_match(&out) {
                continue;
            }
        }
        let Ok(re_decl) = regex::Regex::new(&format!(
            r"(?m)^([ \t]*)(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum)\s+{}\b",
            regex::escape(&ty)
        )) else {
            continue;
        };
        let Some(m) = re_decl.find(&out) else {
            continue;
        };
        let decl_start = m.start();
        let cap = re_decl.captures(&out[decl_start..]).unwrap();
        let indent = cap[1].to_string();

        // Check body for non-Clone handles
        let rest_after_header = &out[decl_start + m.len()..];
        let next_brace = rest_after_header.find('{');
        let next_semi = rest_after_header.find(';');
        if let Some(b_rel) = next_brace {
            if next_semi.map_or(true, |s_rel| b_rel < s_rel) {
                if let Some(close_b) = find_matching_delim(&out, decl_start + m.len() + b_rel, b'{', b'}') {
                    let body = &out[decl_start + m.len() + b_rel..=close_b];
                    if non_clone_handles.iter().any(|h| contains_word(body, h)) {
                        continue;
                    }
                }
            }
        }

        // Inspect attribute/doc lines immediately above `decl_start`
        let prefix_lines: Vec<&str> = out[..decl_start].split_inclusive('\n').collect();
        let mut derive_line_start: Option<usize> = None;
        let mut already_has_clone = false;
        let mut cur_end = decl_start;
        for raw_line in prefix_lines.iter().rev() {
            let line_start = cur_end - raw_line.len();
            let t = raw_line.trim();
            if t.is_empty() || t.starts_with("///") || t.starts_with("//!") {
                cur_end = line_start;
                continue;
            }
            if t.starts_with("#[derive(") {
                if contains_word(t, "Clone") {
                    already_has_clone = true;
                } else {
                    derive_line_start = Some(line_start);
                }
                break;
            }
            if t.starts_with("#[") {
                cur_end = line_start;
                continue;
            }
            break;
        }

        if already_has_clone {
            continue;
        }
        if let Some(d_start) = derive_line_start {
            if let Some(rel_derive) = out[d_start..decl_start].find("#[derive(") {
                let insert_at = d_start + rel_derive + "#[derive(".len();
                out.insert_str(insert_at, "Clone, ");
            }
        } else {
            out.insert_str(decl_start, &format!("{}#[derive(Clone)]\n", indent));
        }
    }

    out
}

fn is_benign_domain_placeholder_comment(c_low: &str) -> bool {
    c_low.contains("pii placeholder")
        || c_low.contains("placeholder pattern")
        || c_low.contains("placeholder token")
        || c_low.contains("placeholder string")
        || c_low.contains("{{pii")
}

/// Deterministic Rust sanitizer for `/runtime/src/*.rs`:
/// strips markdown fences, delegates Tauri command fixes if applicable,
/// cleans common crate API idioms (`blake3::Digest`, `{:x}` byte arrays, local `lazy_static!`,
/// 1-arg `sqlparser::Parser::parse_sql`, float `cmp::max`, `?` -> `Result<T, String>`),
/// and auto-imports missing `std::collections`, `std::path`, and `serde` derives.
pub fn sanitize_deeptech_rust_file(rel_path: &str, content: &str) -> String {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if !norm.ends_with(".rs") {
        return content.to_string();
    }

    let mut out = strip_markdown_fences(content);
    if out.contains("spawn_blocking(") || out.contains("#[tauri::command]") || out.contains("#[command]") {
        out = crate::templates_tauri::sanitize_rust_tauri_file(rel_path, &out);
    }

    out = strip_unused_bare_rand_import(&out);
    out = strip_blake3_digest_import(&out);
    out = fix_blake3_formatting(&out);
    out = fix_local_lazy_static(&out);
    out = fix_sqlparser_single_arg(&out);
    out = fix_float_cmp_max_min(&out);
    out = fix_oncelock_try_in_closure(&out);
    out = fix_result_string_try_errors(&out);
    out = fix_vec_repeat_missing_clone(&out);

    let mut missing_imports: Vec<String> = Vec::new();

    // 1. serde::{Serialize, Deserialize} when used in #[derive(...)]
    if out.contains("#[derive(") {
        let needs_ser = contains_word(&out, "Serialize")
            && !out.contains("serde::Serialize")
            && !regex::Regex::new(r"(?m)^\s*use\s+serde::[^;]*\bSerialize\b")
                .ok()
                .map_or(false, |r| r.is_match(&out));
        let needs_de = contains_word(&out, "Deserialize")
            && !out.contains("serde::Deserialize")
            && !regex::Regex::new(r"(?m)^\s*use\s+serde::[^;]*\bDeserialize\b")
                .ok()
                .map_or(false, |r| r.is_match(&out));
        match (needs_ser, needs_de) {
            (true, true) => missing_imports.push("use serde::{Deserialize, Serialize};".to_string()),
            (true, false) => missing_imports.push("use serde::Serialize;".to_string()),
            (false, true) => missing_imports.push("use serde::Deserialize;".to_string()),
            (false, false) => {}
        }
    }

    // 2. std::collections::{HashMap, BTreeMap, HashSet}
    let mut coll_needed: Vec<&str> = Vec::new();
    for sym in ["BTreeMap", "HashMap", "HashSet"] {
        let imported = out.contains(&format!("std::collections::{}", sym))
            || regex::Regex::new(&format!(r"(?m)^\s*use\s+std::collections::\{{[^}}]*\b{}\b", sym))
                .ok()
                .map_or(false, |r| r.is_match(&out))
            || out.contains("std::collections::*");
        if !imported && contains_word(&out, sym) {
            coll_needed.push(sym);
        }
    }
    if coll_needed.len() == 1 {
        missing_imports.push(format!("use std::collections::{};", coll_needed[0]));
    } else if coll_needed.len() > 1 {
        missing_imports.push(format!("use std::collections::{{{}}};", coll_needed.join(", ")));
    }

    // 3. std::path::{Path, PathBuf}
    let mut path_needed: Vec<&str> = Vec::new();
    for sym in ["Path", "PathBuf"] {
        let imported = out.contains(&format!("std::path::{}", sym))
            || regex::Regex::new(&format!(r"(?m)^\s*use\s+std::path::\{{[^}}]*\b{}\b", sym))
                .ok()
                .map_or(false, |r| r.is_match(&out))
            || regex::Regex::new(&format!(r"(?m)^\s*(?:pub\s+)?(?:struct|enum|trait|type)\s+{}\b", sym))
                .ok()
                .map_or(false, |r| r.is_match(&out));
        if !imported && contains_word(&out, sym) {
            path_needed.push(sym);
        }
    }
    if path_needed.len() == 1 {
        missing_imports.push(format!("use std::path::{};", path_needed[0]));
    } else if path_needed.len() > 1 {
        missing_imports.push(format!("use std::path::{{{}}};", path_needed.join(", ")));
    }

    // 4. std::io::{Write, Read} when `.write_all(` / `.write_fmt(` or `.read_to_end(` are called
    let has_io_prelude = out.contains("std::io::prelude::*");
    let mut io_needed: Vec<&str> = Vec::new();
    let uses_write = out.contains(".write_all(") || out.contains(".write_fmt(");
    let write_imported = has_io_prelude
        || out.contains("std::io::Write")
        || regex::Regex::new(r"(?m)^\s*use\s+std::io::\{[^}]*\bWrite\b")
            .ok()
            .map_or(false, |r| r.is_match(&out));
    if uses_write && !write_imported {
        io_needed.push("Write");
    }
    let uses_read = out.contains(".read_to_end(");
    let read_imported = has_io_prelude
        || out.contains("std::io::Read")
        || regex::Regex::new(r"(?m)^\s*use\s+std::io::\{[^}]*\bRead\b")
            .ok()
            .map_or(false, |r| r.is_match(&out));
    if uses_read && !read_imported {
        io_needed.push("Read");
    }
    if io_needed.len() == 1 {
        missing_imports.push(format!("use std::io::{};", io_needed[0]));
    } else if io_needed.len() > 1 {
        missing_imports.push(format!("use std::io::{{{}}};", io_needed.join(", ")));
    }

    if !missing_imports.is_empty() {
        let header = missing_imports.join("\n");
        let trimmed_start = out.trim_start();
        if trimmed_start.starts_with("//!") {
            if let Some(pos) = out.find('\n') {
                out.insert_str(pos + 1, &format!("\n{}\n", header));
            } else {
                out = format!("{}\n{}", header, out);
            }
        } else {
            out = format!("{}\n{}", header, out);
        }
    }

    out
}

/// Deterministic Python sanitizer for `/lab/**/*.py`:
/// strips markdown fences and injects `from __future__ import annotations` when union `|` types appear.
pub fn sanitize_deeptech_python_file(rel_path: &str, content: &str) -> String {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if !norm.ends_with(".py") {
        return content.to_string();
    }
    let mut out = strip_markdown_fences(content);

    let uses_pipe_union = regex::Regex::new(r"(?m)(?::|->)\s*[A-Za-z_][A-Za-z0-9_\[\], ]*\|")
        .ok()
        .map_or(false, |r| r.is_match(&out));
    if uses_pipe_union && !out.contains("from __future__ import annotations") {
        let lines: Vec<&str> = out.lines().collect();
        let mut insert_idx = 0usize;
        while insert_idx < lines.len() {
            let l = lines[insert_idx].trim();
            if l.starts_with("#!") || l.starts_with("# -*-") || l.is_empty() {
                insert_idx += 1;
            } else {
                break;
            }
        }
        // Skip leading triple-quoted module docstring
        if insert_idx < lines.len() {
            let l = lines[insert_idx].trim_start();
            for quote in ["\"\"\"", "'''"] {
                if l.starts_with(quote) {
                    let rest = &l[3..];
                    if rest.contains(quote) {
                        insert_idx += 1;
                    } else {
                        insert_idx += 1;
                        while insert_idx < lines.len() {
                            if lines[insert_idx].contains(quote) {
                                insert_idx += 1;
                                break;
                            }
                            insert_idx += 1;
                        }
                    }
                    break;
                }
            }
        }
        let mut rebuilt = Vec::with_capacity(lines.len() + 2);
        rebuilt.extend_from_slice(&lines[..insert_idx]);
        rebuilt.push("from __future__ import annotations");
        rebuilt.extend_from_slice(&lines[insert_idx..]);
        out = format!("{}\n", rebuilt.join("\n"));
    }

    out
}

/// Strips markdown fences and trims stray prose outside the outermost `{...}` / `[...]` JSON payload.
pub fn sanitize_deeptech_json_file(rel_path: &str, content: &str) -> String {
    let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
    if !norm.ends_with(".json") {
        return content.to_string();
    }
    let unfenced = strip_markdown_fences(content);
    let trimmed = unfenced.trim();
    let start_obj = trimmed.find('{');
    let start_arr = trimmed.find('[');
    let (start_idx, close_ch) = match (start_obj, start_arr) {
        (Some(o), Some(a)) => {
            if o <= a {
                (o, '}')
            } else {
                (a, ']')
            }
        }
        (Some(o), None) => (o, '}'),
        (None, Some(a)) => (a, ']'),
        (None, None) => return unfenced,
    };
    if let Some(end_idx) = trimmed.rfind(close_ch) {
        if end_idx >= start_idx {
            return format!("{}\n", &trimmed[start_idx..=end_idx]);
        }
    }
    unfenced
}

fn validate_spec_json_content(file_path: &str, content: &str) -> Result<(), String> {
    match serde_json::from_str::<Value>(content) {
        Ok(Value::Object(map)) if map.is_empty() => Err(format!(
            "Spec file `{}` must NOT be an empty JSON object `{{}}`. Populate canonical contract fields.",
            file_path
        )),
        Ok(Value::Array(arr)) if arr.is_empty() => Err(format!(
            "Spec file `{}` must NOT be an empty JSON array `[]`. Populate canonical entries.",
            file_path
        )),
        Ok(Value::Object(_)) | Ok(Value::Array(_)) => Ok(()),
        Ok(_) => Err(format!(
            "Spec file `{}` root must be a JSON object or array.",
            file_path
        )),
        Err(e) => Err(format!("Spec file `{}` contains invalid JSON: {}", file_path, e)),
    }
}

fn validate_rust_runtime_content(proj_dir: &Path, file_path: &str, content: &str) -> Result<(), String> {
    let low_file = file_path.replace('\\', "/").to_ascii_lowercase();
    if content.contains("unimplemented!(") || content.contains("todo!(") {
        return Err(format!(
            "Rust runtime file `{}` must NOT contain `unimplemented!()` or `todo!()`. Implement real domain logic.",
            file_path
        ));
    }
    if content.contains("lazy_static!(") || content.contains("lazy_static! {") {
        return Err(format!(
            "Rust runtime file `{}` uses `lazy_static!` which is not a Cargo dependency. Use `std::sync::OnceLock` or local variables instead of `lazy_static!`.",
            file_path
        ));
    }
    let uses_rand = regex::Regex::new(r"(?m)^\s*use\s+rand(?:\s*;|::)")
        .ok()
        .map_or(false, |r| r.is_match(content))
        || content.contains("rand::thread_rng")
        || content.contains("rand::random")
        || content.contains("rand::Rng");
    if uses_rand {
        let cargo_path = proj_dir.join("runtime").join("Cargo.toml");
        if let Ok(cargo_toml) = std::fs::read_to_string(&cargo_path) {
            if !cargo_toml.contains("rand") {
                return Err(format!(
                    "Rust runtime file `{}` references `rand` which is NOT declared in `runtime/Cargo.toml`. Use deterministic hashing (`blake3`) or standard library logic instead.",
                    file_path
                ));
            }
        }
    }

    for line in content.lines() {
        let t = line.trim();
        if let Some(comment) = t.strip_prefix("//") {
            let c_low = comment.to_ascii_lowercase();
            let is_placeholder_stub = c_low.contains("placeholder") && !is_benign_domain_placeholder_comment(&c_low);
            if c_low.contains("simulate")
                || c_low.contains("replace with actual")
                || is_placeholder_stub
                || c_low.contains("todo: implement")
                || c_low.contains("your logic")
            {
                return Err(format!(
                    "Rust runtime file `{}` contains placeholder comment (`// {}`). Replace with complete implementation.",
                    file_path,
                    comment.trim()
                ));
            }
        }
    }

    let is_governance = low_file.contains("constitution")
        || low_file.contains("judiciary")
        || low_file.contains("veto")
        || low_file.contains("ast_analyzer")
        || low_file.contains("firewall");
    if is_governance && (content.contains("input.contains(\"destructive\")") || content.contains("cmd.contains(\"destructive\")")) {
        return Err(format!(
            "Governance module `{}` used a toy `.contains(\"destructive\")` check. Implement real AST / invariant / constitutional article logic.",
            file_path
        ));
    }

    if (low_file.contains("audit_log") || low_file.contains("boot_guard"))
        && !content.to_ascii_lowercase().contains("blake3")
    {
        return Err(format!(
            "Cryptographic audit/boot module `{}` MUST use `blake3` hashing rather than plain unhashed writes.",
            file_path
        ));
    }

    // Algorithmic contract fulfillment check
    if let Some(contracts) = crate::deeptech_planner::load_algorithmic_contracts(proj_dir) {
        let norm_target = low_file.trim_start_matches("./");
        if let Some(binding) = contracts
            .file_contracts
            .iter()
            .find(|b| b.path.replace('\\', "/").trim_start_matches("./").eq_ignore_ascii_case(norm_target))
        {
            if low_file.contains("constitution") {
                let art_ids: Vec<&String> = binding
                    .implements
                    .iter()
                    .filter(|id| id.to_ascii_uppercase().starts_with("ART_"))
                    .collect();
                if !art_ids.is_empty() && !art_ids.iter().any(|id| content.contains(id.as_str())) {
                    return Err(format!(
                        "Constitution module `{}` must explicitly implement its bound articles ({}).",
                        file_path,
                        art_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                    ));
                }
            }

            if !binding.public_symbols.is_empty() {
                let has_any_contracted = binding.public_symbols.iter().any(|sym| {
                    regex::Regex::new(&format!(r"\bpub\s+(?:async\s+)?(?:fn|struct|enum|trait|const|type)\s+{}\b", regex::escape(sym)))
                        .ok()
                        .map_or(false, |r| r.is_match(content))
                });
                let has_any_real_pub = regex::Regex::new(
                    r"\bpub\s+(?:async\s+)?(?:fn|struct|enum|trait|const|type)\s+[A-Za-z_][A-Za-z0-9_]*\b",
                )
                .ok()
                .map_or(false, |r| r.is_match(content));
                if !has_any_contracted && !has_any_real_pub {
                    return Err(format!(
                        "Rust module `{}` is missing all contracted public symbols ({}). Declare the contracted `pub` symbols.",
                        file_path,
                        binding.public_symbols.join(", ")
                    ));
                }
            }
        }
    }

    Ok(())
}

fn validate_python_lab_content(file_path: &str, content: &str) -> Result<(), String> {
    let low_file = file_path.replace('\\', "/").to_ascii_lowercase();
    for line in content.lines() {
        let t = line.trim();
        if let Some(comment) = t.strip_prefix('#') {
            let c_low = comment.to_ascii_lowercase();
            let is_placeholder_stub = c_low.contains("placeholder") && !is_benign_domain_placeholder_comment(&c_low);
            if c_low.contains("todo")
                || c_low.contains("simulate")
                || is_placeholder_stub
                || c_low.contains("replace with actual")
            {
                return Err(format!(
                    "Python file `{}` contains placeholder comment (`# {}`). Replace with real code.",
                    file_path,
                    comment.trim()
                ));
            }
        }
    }

    if content.contains("NotImplementedError") {
        return Err(format!(
            "Python file `{}` must NOT raise `NotImplementedError`. Implement real logic.",
            file_path
        ));
    }

    // Reject single-line or empty stub `def foo(...): pass` / `...` (never flags `class CustomError(Exception): pass`).
    if let Ok(re_inline_stub) = regex::Regex::new(r"(?m)^\s*(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\([^)]*\)\s*(?:->[^:]+)?:\s*(?:pass|\.\.\.)\s*(?:#.*)?$") {
        if let Some(cap) = re_inline_stub.captures(content) {
            return Err(format!(
                "Python function `{}` in `{}` is an empty `pass`/`...` stub. Provide a real implementation.",
                &cap[1], file_path
            ));
        }
    }
    if let Ok(re_block_stub) = regex::Regex::new(r"(?m)^([ \t]*)(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\([^)]*\)\s*(?:->[^:]+)?:\s*\r?\n[ \t]+(?:pass|\.\.\.)\s*(?:#.*)?$") {
        if let Some(cap) = re_block_stub.captures(content) {
            return Err(format!(
                "Python function `{}` in `{}` has an empty `pass`/`...` body. Implement real logic.",
                &cap[2], file_path
            ));
        }
    }

    if low_file.contains("lab/models/") && content.contains("nn.Module") && !content.contains("def forward(") {
        return Err(format!(
            "PyTorch model `{}` defines an `nn.Module` without a `forward(...)` method.",
            file_path
        ));
    }

    Ok(())
}

fn validate_ts_engine_anti_placeholder(file_path: &str, content: &str) -> Result<(), String> {
    let low = content.to_ascii_lowercase();
    let has_stub_comment = low.contains("// placeholder")
        || low.contains("// simulate")
        || low.contains("// your logic")
        || low.contains("// implementation to");
    if has_stub_comment && (content.contains("return true;") || low.contains("goes here")) {
        return Err(format!(
            "Domain engine module `{}` contains an unimplemented placeholder stub (`// Placeholder`/`// Your logic`). Implement real deterministic validation logic.",
            file_path
        ));
    }
    Ok(())
}

/// Phase 4 validator entry point routed by path/subsystem.
pub fn validate_deeptech_file(proj_dir: &Path, file_path: &str, content: &str) -> Result<(), String> {
    let norm = file_path.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase();

    if norm.starts_with("spec/") && norm.ends_with(".json") {
        return validate_spec_json_content(file_path, content);
    }
    if norm.ends_with(".rs") && (norm.starts_with("runtime/") || crate::templates_deeptech::is_deeptech_project_dir(proj_dir)) {
        return validate_rust_runtime_content(proj_dir, file_path, content);
    }
    if norm.ends_with(".py") {
        return validate_python_lab_content(file_path, content);
    }
    if norm.starts_with("src/lib/engine/") && (norm.ends_with(".ts") || norm.ends_with(".js")) {
        return validate_ts_engine_anti_placeholder(file_path, content);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deeptech_planner::{save_algorithmic_contracts, AlgorithmicContracts, FileContractBinding};

    #[test]
    fn test_deeptech_sanitizers_auto_imports_and_fences() {
        let rust_raw = "```rust\n#[derive(Serialize, Deserialize)]\npub struct AuditEntry {\n    pub meta: HashMap<String, PathBuf>,\n}\n```";
        let rust_clean = sanitize_deeptech_rust_file("runtime/src/audit_logger.rs", rust_raw);
        assert!(!rust_clean.contains("```"));
        assert!(rust_clean.contains("use serde::{Deserialize, Serialize};"));
        assert!(rust_clean.contains("use std::collections::HashMap;"));
        assert!(rust_clean.contains("use std::path::PathBuf;"));

        let py_raw = "```python\n\"\"\"Model doc.\"\"\"\ndef score(x: dict | None) -> float:\n    return 0.5\n```";
        let py_clean = sanitize_deeptech_python_file("lab/models/existence.py", py_raw);
        assert!(!py_clean.contains("```"));
        assert!(py_clean.contains("from __future__ import annotations"));

        let json_raw = "Here is schema:\n```json\n{\"articles\":[\"ART_01\"]}\n```\n";
        let json_clean = sanitize_deeptech_json_file("spec/constitution_articles.json", json_raw);
        assert_eq!(json_clean.trim(), r#"{"articles":["ART_01"]}"#);
    }

    #[test]
    fn test_validate_deeptech_rust_python_json_and_contracts() {
        let dir = std::env::temp_dir().join(format!("axiom_dt_val_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("runtime/src")).unwrap();
        std::fs::write(dir.join("runtime/Cargo.toml"), "[package]\nname=\"rt\"\nversion=\"0.1.0\"\n").unwrap();

        let mut contracts = AlgorithmicContracts::default();
        contracts.file_contracts.push(FileContractBinding {
            path: "runtime/src/constitution.rs".to_string(),
            subsystem: "runtime_rust".to_string(),
            implements: vec!["ART_01".to_string(), "ART_05".to_string()],
            public_symbols: vec!["verify_constitution".to_string()],
        });
        save_algorithmic_contracts(&dir, &contracts);

        // Spec JSON checks
        assert!(validate_deeptech_file(&dir, "spec/a.json", "{}").is_err());
        assert!(validate_deeptech_file(&dir, "spec/a.json", "{\"articles\":[\"ART_01\"]}").is_ok());

        // Rust anti-placeholder + blake3 + contract checks
        assert!(validate_deeptech_file(&dir, "runtime/src/eval.rs", "pub fn run() { todo!() }").is_err());
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/audit_logger.rs",
            "pub fn write_log(msg: &str) -> String { msg.to_string() }"
        )
        .is_err());
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/audit_logger.rs",
            "pub fn write_log(msg: &str) -> String { blake3::hash(msg.as_bytes()).to_hex().to_string() }"
        )
        .is_ok());
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/constitution.rs",
            "pub fn verify_constitution() -> bool { true }"
        )
        .is_err());
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/constitution.rs",
            "pub const ART_01: &str = \"Human Inviolability\";\npub fn verify_constitution() -> bool { !ART_01.is_empty() }"
        )
        .is_ok());

        // Python anti-stub & nn.Module check
        assert!(validate_deeptech_file(
            &dir,
            "lab/models/physics_core.py",
            "class Core(nn.Module):\n    def forward(self, x):\n        pass\n"
        )
        .is_err());
        assert!(validate_deeptech_file(
            &dir,
            "lab/models/physics_core.py",
            "class SpecError(Exception): pass\nclass Core(nn.Module):\n    def forward(self, x):\n        return x * 2\n"
        )
        .is_ok());

        // TS engine placeholder check
        assert!(validate_deeptech_file(
            &dir,
            "src/lib/engine/evaluator.ts",
            "function isValid() { return true; // Placeholder for actual validation }"
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_deeptech_rust_idiom_sanitizers_and_guardrails() {
        let raw = r#"
use blake3::{Hasher, Digest};
use blake3::Digest;
use lazy_static::lazy_static;
use regex::Regex;
use sqlparser::parser::Parser;

struct Entry {
    digest_bytes: [u8; 32],
    blake_hash: blake3::Hash,
}

impl Entry {
    fn hex_digest(&self) -> String {
        format!("{:x}", self.digest_bytes)
    }

    fn hex_hash(&self) -> String {
        format!("{:x}", self.blake_hash)
    }

    fn hash_str(data: &[u8]) -> String {
        let mut h = Hasher::new();
        h.update(data);
        h.finalize().to_hex()
    }

    fn int_hex_preserved(n: u32) -> String {
        format!("{:x}", n)
    }
}

fn analyze(sql: &str, text: &str, p_urgency: f64) -> Result<(usize, f64), String> {
    lazy_static! {
        static ref PII_RE: Regex = Regex::new(r"\b(\d{3}-\d{2}-\d{4})\b")?;
    }
    let _st = Parser::parse_sql(sql).map_err(|e| e.to_string())?;
    let _st2 = Parser::parse_sql(&sqlparser::dialect::GenericDialect {}, sql);
    let _json = serde_json::to_string_pretty(&text)?;
    let _int_max = std::cmp::max(1usize, 4usize);
    let denom = std::cmp::max(0.10, p_urgency);
    let count = PII_RE.find_iter(text).count();
    Ok((count, denom))
}

fn anyhow_untouched(raw: &str) -> anyhow::Result<String> {
    let val = serde_json::from_str::<serde_json::Value>(raw)?;
    Ok(val.to_string())
}

fn oncelock_and_write(cell: &std::sync::OnceLock<std::fs::File>, cell2: &std::sync::OnceLock<std::fs::File>) {
    cell.get_or_init(|| std::fs::File::create("x.jsonl").map_err(|e| e.to_string())?)
        .write_all(b"hi")
        .ok();
    let _ = cell2.get_or_try_init(|| std::fs::File::create("y.jsonl"));
}
"#;
        let clean = sanitize_deeptech_rust_file("runtime/src/ast_analyzer.rs", raw);

        // Pass A: blake3::Digest stripped cleanly
        assert!(!clean.contains("Digest"), "Digest import must be removed:\n{}", clean);
        assert!(clean.contains("use blake3::Hasher;"));

        // Pass B: [u8; 32], blake3::Hash, .to_hex() fixed while preserving integer format!("{:x}", n)
        assert!(clean.contains("hex::encode(self.digest_bytes)"), "Expected hex::encode:\n{}", clean);
        assert!(clean.contains("self.blake_hash.to_hex().to_string()"), "Expected blake_hash.to_hex().to_string():\n{}", clean);
        assert!(clean.contains("h.finalize().to_hex().to_string()"), "Expected finalize.to_hex().to_string():\n{}", clean);
        assert!(clean.contains(r#"format!("{:x}", n)"#), "Integer hex formatting must remain untouched:\n{}", clean);

        // Pass C: local lazy_static! rewritten to let binding with regex `?` converted
        assert!(!clean.contains("lazy_static"), "lazy_static must be removed:\n{}", clean);
        assert!(clean.contains("let PII_RE: Regex = Regex::new(r\"\\b(\\d{3}-\\d{2}-\\d{4})\\b\").map_err(|e| e.to_string())?;"), "Expected local let + map_err:\n{}", clean);

        // Pass D: 1-arg Parser::parse_sql fixed, 2-arg untouched
        assert!(clean.contains("Parser::parse_sql(&sqlparser::dialect::GenericDialect {}, sql)"));
        assert!(!clean.contains("GenericDialect {}, &sqlparser"));

        // Pass E: float cmp::max converted to f64::max while integer std::cmp::max untouched
        assert!(clean.contains("(p_urgency).max(0.10)"), "Expected (p_urgency).max(0.10):\n{}", clean);
        assert!(clean.contains("std::cmp::max(1usize, 4usize)"), "Integer cmp::max must remain untouched:\n{}", clean);

        // Pass F: Result<..., String> serde_json `?` converted while anyhow::Result `?` untouched
        assert!(clean.contains("serde_json::to_string_pretty(&text).map_err(|e| e.to_string())?;"));
        assert!(clean.contains("let val = serde_json::from_str::<serde_json::Value>(raw)?;"));

        // Pass G & auto std::io::Write: OnceLock::get_or_init `?` rewritten, get_or_try_init preserved
        assert!(clean.contains("use std::io::Write;"), "Expected std::io::Write import:\n{}", clean);
        assert!(clean.contains(r#"std::fs::File::create("x.jsonl").expect("OnceLock initialization failed")"#), "Expected OnceLock expect:\n{}", clean);
        assert!(clean.contains(r#"cell2.get_or_try_init(|| std::fs::File::create("y.jsonl"))"#), "get_or_try_init must remain untouched:\n{}", clean);

        // Pass H & I: unused bare `use rand;` stripped; `vec![Node::default(); 64]` injects `Clone` while skipping File handle
        let rand_and_clone_raw = r#"
use rand;
#[derive(Default)]
struct Node {
    val: f64,
}
struct Cell {
    v: f64,
}
struct LockedHandle {
    f: std::fs::File,
}
pub fn build() -> (Vec<Node>, Vec<Cell>) {
    (vec![Node::default(); 64], vec![Cell { v: 1.0 }; 16])
}
"#;
        let rand_clone_clean = sanitize_deeptech_rust_file("runtime/src/constitution.rs", rand_and_clone_raw);
        assert!(!rand_clone_clean.contains("use rand;"), "Unused bare rand import must be stripped:\n{}", rand_clone_clean);
        assert!(rand_clone_clean.contains("#[derive(Clone, Default)]"), "Expected Clone derive added to Node:\n{}", rand_clone_clean);
        assert!(rand_clone_clean.contains("#[derive(Clone)]\nstruct Cell"), "Expected Clone derive inserted on Cell:\n{}", rand_clone_clean);
        assert!(!rand_clone_clean.contains("Clone)]\nstruct LockedHandle"), "Non-Clone File struct must be skipped");

        // Validator guardrails: rejects lazy_static! and bare/scoped unlinked rand; domain PII placeholder comment passes
        let dir = std::env::temp_dir().join(format!("axiom_dt_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("runtime/src")).unwrap();
        std::fs::write(dir.join("runtime/Cargo.toml"), "[package]\nname=\"rt\"\n[dependencies]\nblake3 = \"1.5\"\n").unwrap();
        assert!(validate_deeptech_file(&dir, "runtime/src/x.rs", "lazy_static! { static ref X: usize = 1; }").is_err());
        assert!(validate_deeptech_file(&dir, "runtime/src/x.rs", "use rand;\npub fn roll() -> u32 { 1 }").is_err());
        assert!(validate_deeptech_file(&dir, "runtime/src/x.rs", "use rand::Rng;\npub fn roll() -> u32 { 1 }").is_err());
        assert!(validate_deeptech_file(
            &dir,
            "lab/security_engine.py",
            "# Replace PII placeholders with {{PII_001}}\ndef scrub(x: str) -> str:\n    return x.replace('@', '{{PII_001}}')\n"
        )
        .is_ok());
        assert!(validate_deeptech_file(
            &dir,
            "lab/security_engine.py",
            "# Placeholder logic for model\ndef scrub(x: str) -> str:\n    return x\n"
        )
        .is_err());

        let mut sym_contracts = AlgorithmicContracts::default();
        sym_contracts.file_contracts.push(FileContractBinding {
            path: "runtime/src/pii_sanitizer.rs".to_string(),
            subsystem: "runtime_rust".to_string(),
            implements: vec!["PII".to_string()],
            public_symbols: vec!["sanitize_pii".to_string()],
        });
        save_algorithmic_contracts(&dir, &sym_contracts);
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/pii_sanitizer.rs",
            "pub struct PiiSanitizer;\nimpl PiiSanitizer { pub fn scrub(&self, s: &str) -> String { s.to_string() } }"
        )
        .is_ok());
        assert!(validate_deeptech_file(
            &dir,
            "runtime/src/pii_sanitizer.rs",
            "struct PrivateOnly;\nfn scrub(s: &str) -> String { s.to_string() }"
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
