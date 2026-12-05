//! WebAssembly compiler + in-browser AST evaluator for `aoclang`.

mod eval;
mod geom;
mod rect;
mod stdlib;
mod template;
mod value;

use aoclang_core::{codegen, infer, lexer, parser};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SymbolInfo {
    pub name: String,
    pub scope: String,
    pub kind: String,
    pub detail: String,
    pub ru_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LintResult {
    pub ok: bool,
    pub block_name: String,
    pub diagnostics: Vec<Diagnostic>,
    pub symbols: Vec<SymbolInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PartResult {
    pub output: String,
    pub ms: f64,
    #[serde(default)]
    pub interrupted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckResult {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub generated_rust: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunResult {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub generated_rust: String,
    #[serde(default)]
    pub setup_ms: f64,
    #[serde(default)]
    pub setup_output: Option<String>,
    pub part1: Option<PartResult>,
    pub part2: Option<PartResult>,
    pub runtime_error: Option<String>,
    #[serde(default)]
    pub runtime_error_line: Option<u32>,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn aoclang_now_ms() -> f64;
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> f64 {
    aoclang_now_ms()
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> f64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    start.elapsed().as_secs_f64() * 1000.0
}

fn is_valid_block_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Extracts `(block_name, body, line_offset)` from either:
/// - raw block body (`common:\n...\npart1:\n...`), or
/// - full Rust snippet (`use aoclang::aoc;\n\naoc! { day01 { ... } }` or `aoc! { day01 r#"..."# }`).
pub fn extract_playground_source(default_name: &str, raw: &str) -> (String, String, u32) {
    let trimmed = default_name.trim();
    let fallback_name = if is_valid_block_name(trimmed) {
        trimmed
    } else {
        "playground"
    };
    if let Some(extracted) = try_extract_aoc_macro(raw) {
        return extracted;
    }
    (fallback_name.to_string(), raw.to_string(), 0)
}

fn count_newlines(s: &str) -> u32 {
    s.bytes().filter(|&b| b == b'\n').count() as u32
}

fn try_extract_aoc_macro(raw: &str) -> Option<(String, String, u32)> {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Skip leading whitespace, comments, and `use ...;` items.
    loop {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if raw[i..].starts_with("use ") || raw[i..].starts_with("use\t") {
            let semi = raw[i..].find(';')?;
            i += semi + 1;
            continue;
        }
        break;
    }

    // Match optional `aoclang::` prefix + `aoc` + optional whitespace + `!`
    if raw[i..].starts_with("aoclang::") {
        i += "aoclang::".len();
    }
    if !raw[i..].starts_with("aoc") {
        return None;
    }
    let after_aoc = i + 3;
    if after_aoc < len && (bytes[after_aoc].is_ascii_alphanumeric() || bytes[after_aoc] == b'_') {
        return None;
    }
    i = after_aoc;
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len || bytes[i] != b'!' {
        return None;
    }
    i += 1;
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len {
        return None;
    }
    let outer_close = match bytes[i] {
        b'{' => b'}',
        b'(' => b')',
        b'[' => b']',
        _ => return None,
    };
    i += 1;

    // Read block identifier name
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let block_name = raw[name_start..i].to_string();
    if !is_valid_block_name(&block_name) {
        return None;
    }

    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len {
        return None;
    }

    // Form 1: brace block `{ ... }`
    if bytes[i] == b'{' {
        let open_brace = i;
        let close_brace = find_matching_brace(raw, open_brace)?;
        // Verify trailing outer closing delimiter (ignoring whitespace)
        let mut tail = close_brace + 1;
        while tail < len && bytes[tail].is_ascii_whitespace() {
            tail += 1;
        }
        if tail >= len || bytes[tail] != outer_close {
            return None;
        }
        let mut inner = &raw[open_brace + 1..close_brace];
        let mut offset = count_newlines(&raw[..open_brace + 1]);
        let trimmed_start = inner.trim_start_matches([' ', '\t']);
        if let Some(rest) = trimmed_start.strip_prefix("\r\n") {
            inner = rest;
            offset += 1;
        } else if let Some(rest) = trimmed_start.strip_prefix('\n') {
            inner = rest;
            offset += 1;
        } else {
            inner = trimmed_start.trim_end();
        }
        return Some((block_name, inner.to_string(), offset));
    }

    // Form 2: raw string `r#"..."#`
    if bytes[i] == b'r' {
        let mut j = i + 1;
        while j < len && bytes[j] == b'#' {
            j += 1;
        }
        let hashes = j - (i + 1);
        if j < len && bytes[j] == b'"' {
            let content_start = j + 1;
            let closing = format!("\"{}", "#".repeat(hashes));
            let rel_end = raw[content_start..].find(&closing)?;
            let mut inner = &raw[content_start..content_start + rel_end];
            let mut offset = count_newlines(&raw[..content_start]);
            let trimmed_start = inner.trim_start_matches([' ', '\t']);
            if let Some(rest) = trimmed_start.strip_prefix("\r\n") {
                inner = rest;
                offset += 1;
            } else if let Some(rest) = trimmed_start.strip_prefix('\n') {
                inner = rest;
                offset += 1;
            }
            return Some((block_name, inner.to_string(), offset));
        }
    }

    // Form 3: regular string literal `"..."`
    if bytes[i] == b'"' {
        let content_start = i + 1;
        let mut j = content_start;
        let mut out = String::new();
        while j < len {
            let ch = raw[j..].chars().next()?;
            if ch == '"' {
                let mut body = out.as_str();
                let mut offset = count_newlines(&raw[..content_start]);
                let trimmed = body.trim_start_matches([' ', '\t']);
                if let Some(rest) = trimmed.strip_prefix("\r\n") {
                    body = rest;
                    offset += 1;
                } else if let Some(rest) = trimmed.strip_prefix('\n') {
                    body = rest;
                    offset += 1;
                }
                return Some((block_name, body.to_string(), offset));
            }
            if ch == '\\' {
                j += 1;
                let esc = raw[j..].chars().next()?;
                j += esc.len_utf8();
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    '0' => out.push('\0'),
                    _ => {
                        out.push('\\');
                        out.push(esc);
                    }
                }
            } else {
                out.push(ch);
                j += ch.len_utf8();
            }
        }
    }

    None
}

/// Finds matching `}` starting from an opening `{`, skipping `//` comments and `"..."` strings.
fn find_matching_brace(s: &str, open_pos: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut depth = 0usize;
    let mut i = open_pos;
    while i < len {
        match bytes[i] {
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(len);
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn short_type(t: &aoclang_core::types::Type) -> String {
    use aoclang_core::types::Type;
    match t {
        Type::Int => "Int".to_string(),
        Type::Float => "Float".to_string(),
        Type::Bool => "Bool".to_string(),
        Type::Char => "Char".to_string(),
        Type::Str => "Str".to_string(),
        Type::Grid => "Grid".to_string(),
        Type::RectIndex => "RectIndex".to_string(),
        Type::AABox(2) => "Rectangle".to_string(),
        Type::AABox(d) => format!("Box{d}"),
        Type::Segment(2) => "Segment".to_string(),
        Type::Segment(d) => format!("Segment{d}"),
        Type::Ray(2) => "Ray".to_string(),
        Type::Ray(d) => format!("Ray{d}"),
        Type::Line(2) => "Line".to_string(),
        Type::Line(d) => format!("Line{d}"),
        Type::Ball(2) => "Circle".to_string(),
        Type::Ball(3) => "Sphere".to_string(),
        Type::Ball(d) => format!("Ball{d}"),
        Type::Unit => "Unit".to_string(),
        Type::Null => "Null".to_string(),
        Type::Error => "Error".to_string(),
        Type::List(x) => format!("List<{}>", short_type(x)),
        Type::Tuple(xs) => format!(
            "({})",
            xs.iter().map(short_type).collect::<Vec<_>>().join(", ")
        ),
        Type::Dict(k, v) => format!("Dict<{}, {}>", short_type(k), short_type(v)),
        Type::Set(x) => format!("Set<{}>", short_type(x)),
        Type::Func(ps, r) => format!(
            "({}) -> {}",
            ps.iter().map(short_type).collect::<Vec<_>>().join(", "),
            short_type(r)
        ),
        Type::Opt(x) => format!("{}?", short_type(x)),
        Type::Var(_) => "?".to_string(),
    }
}

fn scope_label(scope: &infer::Scope) -> String {
    use aoclang_core::ast::SectionKind;
    match scope {
        infer::Scope::Common => "common".to_string(),
        infer::Scope::Part(SectionKind::Const) => "const".to_string(),
        infer::Scope::Part(SectionKind::Common) => "common".to_string(),
        infer::Scope::Part(SectionKind::Part1) => "part1".to_string(),
        infer::Scope::Part(SectionKind::Part2) => "part2".to_string(),
        infer::Scope::Fn { name, .. } => format!("fn {name}"),
    }
}

fn type_specificity(t: &aoclang_core::types::Type) -> usize {
    use aoclang_core::types::Type;
    match t {
        Type::Var(_) | Type::Error | Type::Null => 0,
        Type::List(x) | Type::Set(x) | Type::Opt(x) => 1 + type_specificity(x),
        Type::Dict(k, v) => 1 + type_specificity(k) + type_specificity(v),
        Type::Tuple(xs) => 1 + xs.iter().map(type_specificity).sum::<usize>(),
        Type::Func(ps, r) => 1 + ps.iter().map(type_specificity).sum::<usize>() + type_specificity(r),
        _ => 2,
    }
}

fn collect_symbols(analysis: &infer::Analysis) -> Vec<SymbolInfo> {
    use std::collections::HashMap;

    let mut symbols = Vec::new();
    // Deduplicate shadowed loop/match bindings (`cur#1` -> `cur`) per `(scope, base_name)`,
    // preferring direct bindings over shadowed ones, and more concrete types over generic ones.
    let mut best_vars: HashMap<(String, String), (bool, usize, SymbolInfo)> = HashMap::new();

    for ((scope, name), ty) in &analysis.vars {
        if matches!(scope, infer::Scope::Fn { name: fn_name, .. } if fn_name.starts_with('λ')) {
            continue;
        }
        let (base_name, is_shadowed) = match name.split_once('#') {
            Some((prefix, _)) => (prefix, true),
            None => (name.as_str(), false),
        };
        if base_name.is_empty()
            || base_name == "_"
            || base_name.starts_with("__")
            || base_name.starts_with('λ')
        {
            continue;
        }
        let resolved = analysis.table.resolve(ty);
        let is_const =
            !is_shadowed && matches!(scope, infer::Scope::Common) && analysis.constants.contains(name);
        let scope_str = if is_const {
            "const".to_string()
        } else {
            scope_label(scope)
        };
        let specificity = type_specificity(&resolved);
        let info = SymbolInfo {
            name: base_name.to_string(),
            scope: scope_str.clone(),
            kind: if is_const {
                "const".to_string()
            } else {
                "var".to_string()
            },
            detail: short_type(&resolved),
            ru_type: aoclang_core::types::name(&resolved),
        };
        let key = (scope_str, base_name.to_string());
        let replace = match best_vars.get(&key) {
            None => true,
            Some((prev_shadowed, prev_spec, _)) => {
                (!is_shadowed && *prev_shadowed)
                    || (is_shadowed == *prev_shadowed && specificity > *prev_spec)
            }
        };
        if replace {
            best_vars.insert(key, (is_shadowed, specificity, info));
        }
    }

    symbols.extend(best_vars.into_values().map(|(_, _, info)| info));

    for ((scope, name), info) in &analysis.functions {
        if name.starts_with('λ')
            || matches!(scope, infer::Scope::Fn { name: fn_name, .. } if fn_name.starts_with('λ'))
        {
            continue;
        }
        let params_short = info
            .params
            .iter()
            .map(|p| short_type(&analysis.table.resolve(p)))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_resolved = analysis.table.resolve(&info.ret);
        let ret_short = if info.may_return_null && !matches!(ret_resolved, aoclang_core::types::Type::Opt(_)) {
            format!("{}?", short_type(&ret_resolved))
        } else {
            short_type(&ret_resolved)
        };
        let params_ru = info
            .params
            .iter()
            .map(|p| aoclang_core::types::name(&analysis.table.resolve(p)))
            .collect::<Vec<_>>()
            .join(", ");
        symbols.push(SymbolInfo {
            name: name.clone(),
            scope: scope_label(scope),
            kind: "fn".to_string(),
            detail: format!("fn({params_short}) -> {ret_short}"),
            ru_type: format!(
                "функция ({params_ru}) -> {}",
                aoclang_core::types::name(&ret_resolved)
            ),
        });
    }

    symbols.sort_by(|a, b| {
        (&a.scope, &a.kind, &a.name).cmp(&(&b.scope, &b.kind, &b.name))
    });
    symbols
}

fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut i = 0;
    while i < bytes.len() {
        if in_str {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn indent_width(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ' || b == b'\t').count()
}

fn starts_with_pipe_cont(trimmed: &str) -> bool {
    ["|?>>", "|?>", "|>>", "|>", "??"]
        .iter()
        .any(|op| trimmed.starts_with(op))
}

fn ends_with_pipe_cont(trimmed: &str) -> bool {
    ["|?>>", "|?>", "|>>", "|>", "??"]
        .iter()
        .any(|op| trimmed.ends_with(op))
}

fn try_replace_statement_with_pass(lines: &[&str], idx: usize) -> Option<String> {
    if idx >= lines.len() {
        return None;
    }
    let mut root_idx = idx;
    loop {
        let cur_trimmed = strip_line_comment(lines[root_idx]).trim();
        let mut prev_idx = root_idx;
        let mut found_prev = None;
        while prev_idx > 0 {
            prev_idx -= 1;
            let t = strip_line_comment(lines[prev_idx]).trim();
            if !t.is_empty() {
                found_prev = Some((prev_idx, t));
                break;
            }
        }
        let Some((p, prev_trimmed)) = found_prev else {
            break;
        };
        if starts_with_pipe_cont(cur_trimmed) || ends_with_pipe_cont(prev_trimmed) {
            root_idx = p;
        } else {
            break;
        }
    }

    let mut end_idx = root_idx;
    loop {
        let cur_trimmed = strip_line_comment(lines[end_idx]).trim();
        let mut next_idx = end_idx + 1;
        let mut found_next = None;
        while next_idx < lines.len() {
            let t = strip_line_comment(lines[next_idx]).trim();
            if !t.is_empty() {
                found_next = Some((next_idx, t));
                break;
            }
            next_idx += 1;
        }
        let Some((n, next_trimmed)) = found_next else {
            break;
        };
        if ends_with_pipe_cont(cur_trimmed) || starts_with_pipe_cont(next_trimmed) {
            end_idx = n;
        } else {
            break;
        }
    }

    let root_line = lines[root_idx];
    let code_part = strip_line_comment(root_line).trim_end();
    let trimmed = code_part.trim_start();
    if trimmed.is_empty() || trimmed.ends_with(':') {
        return None;
    }
    let cur_indent = indent_width(root_line);
    // Do not replace a header line whose following non-empty line is indented deeper.
    for next in &lines[end_idx + 1..] {
        let next_trimmed = strip_line_comment(next).trim();
        if !next_trimmed.is_empty() {
            if indent_width(next) > cur_indent {
                return None;
            }
            break;
        }
    }
    let indent_prefix = &root_line[..cur_indent];
    let mut patched: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    patched[root_idx] = format!("{indent_prefix}pass");
    for line in patched.iter_mut().take(end_idx + 1).skip(root_idx + 1) {
        line.clear();
    }
    Some(patched.join("\n"))
}

fn recover_symbols_for_lint(name: &str, source: &str, diagnostics: &[Diagnostic]) -> Vec<SymbolInfo> {
    let (block_name, body, line_offset) = extract_playground_source(name, source);
    let lines: Vec<&str> = body.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let mut candidate_indices: Vec<usize> = Vec::new();
    if let Some(first) = diagnostics.first()
        && let Some(body_line) = first.line.checked_sub(line_offset)
        && body_line >= 1
    {
        let idx = (body_line - 1) as usize;
        if idx < lines.len() {
            candidate_indices.push(idx);
        }
        if idx > 0 && idx - 1 < lines.len() {
            let prev_trimmed = strip_line_comment(lines[idx - 1]).trim();
            if prev_trimmed.ends_with('.') || ends_with_pipe_cont(prev_trimmed) {
                candidate_indices.push(idx - 1);
            }
        }
    }

    for idx in candidate_indices {
        if let Some(patched) = try_replace_statement_with_pass(&lines, idx)
            && let Ok((_, _, _, analysis)) = analyze_pipeline(&block_name, &patched)
        {
            return collect_symbols(&analysis);
        }
    }

    Vec::new()
}

fn analyze_pipeline(
    name: &str,
    source: &str,
) -> Result<(String, u32, aoclang_core::ast::Program, infer::Analysis), (String, Vec<Diagnostic>)> {
    let (block_name, body, line_offset) = extract_playground_source(name, source);
    let map_err = |stage: &str, e: aoclang_core::diag::CompileError| Diagnostic {
        line: if e.line > 0 { e.line + line_offset } else { 0 },
        col: e.col,
        stage: Some(stage.to_string()),
        message: e.message,
    };

    let tokens = lexer::lex(&body).map_err(|e| (block_name.clone(), vec![map_err("lex", e)]))?;
    let program =
        parser::parse(&tokens).map_err(|e| (block_name.clone(), vec![map_err("parse", e)]))?;
    let analysis = infer::analyze(&program).map_err(|errs| {
        (
            block_name.clone(),
            errs.into_iter().map(|e| map_err("type", e)).collect::<Vec<_>>(),
        )
    })?;
    Ok((block_name, line_offset, program, analysis))
}

fn compile_pipeline(
    name: &str,
    source: &str,
) -> Result<(String, u32, aoclang_core::ast::Program, infer::Analysis, String), Vec<Diagnostic>> {
    let (block_name, line_offset, program, analysis) =
        analyze_pipeline(name, source).map_err(|(_, diags)| diags)?;
    let generated_rust = codegen::generate(&block_name, &program, &analysis);
    Ok((block_name, line_offset, program, analysis, generated_rust))
}

pub fn lint_program_result(name: &str, source: &str) -> LintResult {
    match analyze_pipeline(name, source) {
        Ok((block_name, _, _, analysis)) => LintResult {
            ok: true,
            block_name,
            diagnostics: Vec::new(),
            symbols: collect_symbols(&analysis),
        },
        Err((block_name, diagnostics)) => {
            let symbols = recover_symbols_for_lint(name, source, &diagnostics);
            LintResult {
                ok: false,
                block_name,
                diagnostics,
                symbols,
            }
        }
    }
}

pub fn check_program_result(name: &str, source: &str) -> CheckResult {
    match compile_pipeline(name, source) {
        Ok((_, _, _, _, generated_rust)) => CheckResult {
            ok: true,
            diagnostics: Vec::new(),
            generated_rust,
        },
        Err(diagnostics) => CheckResult {
            ok: false,
            diagnostics,
            generated_rust: String::new(),
        },
    }
}

fn outcome_to_run_result(outcome: eval::RunOutcome, generated_rust: String) -> RunResult {
    RunResult {
        ok: outcome.runtime_error.is_none(),
        diagnostics: Vec::new(),
        generated_rust,
        setup_ms: outcome.setup_ms,
        setup_output: outcome.setup_output,
        part1: outcome.part1.map(|p| PartResult {
            output: p.output,
            ms: p.ms,
            interrupted: p.interrupted,
        }),
        part2: outcome.part2.map(|p| PartResult {
            output: p.output,
            ms: p.ms,
            interrupted: p.interrupted,
        }),
        runtime_error: outcome.runtime_error,
        runtime_error_line: outcome.runtime_error_line,
    }
}

pub fn run_program_part_result(
    name: &str,
    source: &str,
    input_text: &str,
    part_filter: Option<u8>,
    max_steps: u32,
) -> RunResult {
    match compile_pipeline(name, source) {
        Ok((block_name, line_offset, program, analysis, generated_rust)) => {
            let outcome = eval::Evaluator::execute(
                &program,
                &analysis,
                &block_name,
                line_offset,
                input_text,
                part_filter,
                max_steps,
                now_ms,
            );
            outcome_to_run_result(outcome, generated_rust)
        }
        Err(diagnostics) => RunResult {
            ok: false,
            diagnostics,
            generated_rust: String::new(),
            setup_ms: 0.0,
            setup_output: None,
            part1: None,
            part2: None,
            runtime_error: None,
            runtime_error_line: None,
        },
    }
}

pub fn run_program_result(
    name: &str,
    source: &str,
    input_text: &str,
    max_steps: u32,
) -> RunResult {
    run_program_part_result(name, source, input_text, None, max_steps)
}

/// Fast live lint + type inference (without Rust codegen) returning diagnostics and inferred symbols.
#[wasm_bindgen]
pub fn lint_program(name: &str, source: &str) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    let res = std::panic::catch_unwind(|| lint_program_result(name, source)).unwrap_or_else(|_| {
        LintResult {
            ok: false,
            block_name: name.to_string(),
            diagnostics: vec![Diagnostic {
                line: 0,
                col: None,
                stage: Some("internal".to_string()),
                message: "внутренняя ошибка компилятора".to_string(),
            }],
            symbols: Vec::new(),
        }
    });
    #[cfg(target_arch = "wasm32")]
    let res = lint_program_result(name, source);

    serde_json::to_string(&res).unwrap_or_else(|_| {
        r#"{"ok":false,"block_name":"playground","diagnostics":[{"line":0,"message":"ошибка сериализации результата"}],"symbols":[]}"#.to_string()
    })
}

/// Compile and type-check an `aoclang` program without executing it.
/// Note: `wasm32-unknown-unknown` compiles with `panic = "abort"`, so `catch_unwind` is host-only;
/// on WASM all compiler/evaluator errors return `Result` and unexpected VM traps are recovered by
/// Worker re-instantiation in the Playground UI.
#[wasm_bindgen]
pub fn check_program(name: &str, source: &str) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    let res =
        std::panic::catch_unwind(|| check_program_result(name, source)).unwrap_or_else(|_| {
            CheckResult {
                ok: false,
                diagnostics: vec![Diagnostic {
                    line: 0,
                    col: None,
                    stage: Some("internal".to_string()),
                    message: "внутренняя ошибка компилятора".to_string(),
                }],
                generated_rust: String::new(),
            }
        });
    #[cfg(target_arch = "wasm32")]
    let res = check_program_result(name, source);

    serde_json::to_string(&res).unwrap_or_else(|_| {
        r#"{"ok":false,"diagnostics":[{"line":0,"message":"ошибка сериализации результата"}],"generated_rust":""}"#.to_string()
    })
}

/// Compile, generate Rust, and execute an `aoclang` program in-browser with a step limit.
#[wasm_bindgen]
pub fn run_program(name: &str, source: &str, input_text: &str, max_steps: u32) -> String {
    run_program_part(name, source, input_text, 0, max_steps)
}

/// Compile, generate Rust, and execute either `part1` (`part_filter=1`), `part2` (`part_filter=2`),
/// or both (`part_filter=0`).
#[wasm_bindgen]
pub fn run_program_part(
    name: &str,
    source: &str,
    input_text: &str,
    part_filter: u8,
    max_steps: u32,
) -> String {
    let filter = match part_filter {
        1 => Some(1),
        2 => Some(2),
        _ => None,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let res = std::panic::catch_unwind(|| {
        run_program_part_result(name, source, input_text, filter, max_steps)
    })
    .unwrap_or_else(|_| RunResult {
        ok: false,
        diagnostics: Vec::new(),
        generated_rust: String::new(),
        setup_ms: 0.0,
        setup_output: None,
        part1: None,
        part2: None,
        runtime_error: Some("внутренняя ошибка выполнения".to_string()),
        runtime_error_line: None,
    });
    #[cfg(target_arch = "wasm32")]
    let res = run_program_part_result(name, source, input_text, filter, max_steps);

    serde_json::to_string(&res).unwrap_or_else(|_| {
        r#"{"ok":false,"diagnostics":[],"generated_rust":"","setup_ms":0,"setup_output":null,"part1":null,"part2":null,"runtime_error":"ошибка сериализации результата","runtime_error_line":null}"#.to_string()
    })
}

/// Pre-compiled `aoclang` program handle for running multi-case test suites without recompiling.
#[wasm_bindgen]
pub struct CompiledProgram {
    block_name: String,
    line_offset: u32,
    compiled: Option<(aoclang_core::ast::Program, infer::Analysis)>,
    check: CheckResult,
    symbols: Vec<SymbolInfo>,
}

#[wasm_bindgen]
pub fn compile_program(name: &str, source: &str) -> CompiledProgram {
    match compile_pipeline(name, source) {
        Ok((block_name, line_offset, program, analysis, generated_rust)) => {
            let symbols = collect_symbols(&analysis);
            CompiledProgram {
                block_name,
                line_offset,
                compiled: Some((program, analysis)),
                check: CheckResult {
                    ok: true,
                    diagnostics: Vec::new(),
                    generated_rust,
                },
                symbols,
            }
        }
        Err(diagnostics) => CompiledProgram {
            block_name: name.to_string(),
            line_offset: 0,
            compiled: None,
            check: CheckResult {
                ok: false,
                diagnostics,
                generated_rust: String::new(),
            },
            symbols: Vec::new(),
        },
    }
}

#[wasm_bindgen]
impl CompiledProgram {
    pub fn check_json(&self) -> String {
        serde_json::to_string(&self.check).unwrap_or_else(|_| {
            r#"{"ok":false,"diagnostics":[{"line":0,"message":"ошибка сериализации результата"}],"generated_rust":""}"#.to_string()
        })
    }

    pub fn symbols_json(&self) -> String {
        serde_json::to_string(&self.symbols).unwrap_or_else(|_| "[]".to_string())
    }

    pub fn run_case(&self, input_text: &str, part_filter: u8, max_steps: u32) -> String {
        let Some((program, analysis)) = &self.compiled else {
            let failed = RunResult {
                ok: false,
                diagnostics: self.check.diagnostics.clone(),
                generated_rust: String::new(),
                setup_ms: 0.0,
                setup_output: None,
                part1: None,
                part2: None,
                runtime_error: None,
                runtime_error_line: None,
            };
            return serde_json::to_string(&failed).unwrap_or_else(|_| {
                r#"{"ok":false,"diagnostics":[],"generated_rust":"","setup_ms":0,"setup_output":null,"part1":null,"part2":null,"runtime_error":"ошибка компиляции","runtime_error_line":null}"#.to_string()
            });
        };

        let filter = match part_filter {
            1 => Some(1),
            2 => Some(2),
            _ => None,
        };
        let outcome = eval::Evaluator::execute(
            program,
            analysis,
            &self.block_name,
            self.line_offset,
            input_text,
            filter,
            max_steps,
            now_ms,
        );
        let res = outcome_to_run_result(outcome, String::new());
        serde_json::to_string(&res).unwrap_or_else(|_| {
            r#"{"ok":false,"diagnostics":[],"generated_rust":"","setup_ms":0,"setup_output":null,"part1":null,"part2":null,"runtime_error":"ошибка сериализации результата","runtime_error_line":null}"#.to_string()
        })
    }
}

#[cfg(test)]
mod phase1_tests {
    use super::*;

    #[test]
    fn finding_1_common_init_reads_mutations_and_nested_scopes() {
        let code = r#"
const:
    SEED = [10, 20]
    SEED.append(30)

common:
    size = 8
    seen = set()

    fn read_size():
        return size + len(SEED)

    fn mark(v):
        seen.add(v)

    initial = read_size()
    last_seen = -1
    for i in 0..3:
        mark(i * 10)
        last_seen = i
    match last_seen:
        case 2:
            matched_tag = 42
        case _:
            matched_tag = 0

part1:
    print(initial, last_seen, matched_tag, seen)
    seen.add(99)
    print(seen)

part2:
    print(seen)
"#;
        let res = run_program_result("f1", code, "", 0);
        assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
        assert_eq!(
            res.part1.unwrap().output,
            "11 2 42 {0, 10, 20}\n{0, 10, 20, 99}\n"
        );
        assert_eq!(res.part2.unwrap().output, "{0, 10, 20}\n");
    }

    #[test]
    fn finding_2_compound_assign_and_mutating_arg_eval_order() {
        let code = r#"
common:
    log = []
    fn step(tag, val):
        log.append(tag)
        return val

part1:
    xs = [10, 20]
    xs[0] += xs.pop(0)
    print(xs)

    m = {"k": 1}
    m["k", default=0] += m.pop("k")
    print(m)

    m2 = {}
    m2["a", default=step("def", 5)] += step("rhs", 7)
    m2["a", default=step("def_skipped", 99)] += step("rhs2", 3)
    print(m2, log)

    // Octave vector += reads old `v` before `v.pop()` mutates `v`
    v = [10, 20]
    v += v.pop()
    print(v)

    // Loop source watcher survives `+=` rebinding
    loop_xs = [1, 2]
    visited = []
    for n in loop_xs:
        visited.append(n)
        if n == 1:
            loop_xs += 10
    print(visited, loop_xs)

    // Mutating builtin resolves first arg place before second arg
    rows = [[1, 2, 3], [4, 5, 6]]
    steps = rotate_to!(rows[step("first", 0)], rows[0][step("second", 1)])
    print(rows[0], steps, log[-2:])
"#;
        let res = run_program_result("f2", code, "", 0);
        assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
        assert_eq!(
            res.part1.unwrap().output,
            "[20]\n{\"k\": 2}\n{\"a\": 15} [\"def\", \"rhs\", \"rhs2\"]\n[30, 40]\n[1, 2] [11, 12]\n[2, 3, 1] 1 [\"first\", \"second\"]\n"
        );

        // OOB index must fail BEFORE evaluating RHS side effects
        let oob = r#"
part1:
    xs = [10]
    xs[5] += fail("rhs_evaluated")
"#;
        let err_res = run_program_result("oob", oob, "", 0);
        assert!(!err_res.ok);
        let msg = err_res.runtime_error.unwrap();
        assert!(msg.contains("индекс 5 вне списка"), "msg={msg}");
        assert!(!msg.contains("rhs_evaluated"));
    }

    #[test]
    fn finding_4_stored_lambda_common_capture_isolation_shadowing_and_fnmut() {
        let code = r#"
common:
    p = 1
    seen = set()

    fn add_p(x):
        return x + p

    fn get_p():
        return p

    fn mark_and_len(x):
        seen.add(x)
        return len(seen)

    fn run_shadowed(p):
        f = x => p + get_p() + x
        return f(3)

part1:
    h = x => add_p(x)
    p = 2
    print(h(5))

    f = x => mark_and_len(x)
    g = f
    print([10, 20, 10].map(f))
    print(g(30))
    print(seen)

    print(run_shadowed(10))
"#;
        let res = run_program_result("f4", code, "", 0);
        assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
        assert_eq!(
            res.part1.unwrap().output,
            "6\n[1, 2, 2]\n1\n{}\n15\n"
        );
    }

    #[test]
    fn finding_5_large_i64_coordinates_repeat_and_ragged_grid_safety() {
        let code = r##"
part1:
    g = Grid("a")
    big = 4294967296
    print((big, 0) in g, g.get(big, 0, "?"))
    print("" * 5000000000, "ab" * -3, repeat(1, -5))
"##;
        let res = run_program_result("f5", code, "", 0);
        assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
        assert_eq!(res.part1.unwrap().output, "false ?\n  []\n");

        let bad_set = r##"
part1:
    g = Grid("a")
    g[4294967296, 0] = "#"
"##;
        let r1 = run_program_result("f5_set", bad_set, "", 0);
        assert!(!r1.ok);
        assert!(r1.runtime_error.unwrap().contains("вне сетки"));

        let bad_mul = "part1:\n    print(\"ab\" * 4294967297)\n";
        let r2 = run_program_result("f5_mul", bad_mul, "", 0);
        assert!(!r2.ok);

        let bad_rep = "part1:\n    print(len(repeat(1, 4294967297)))\n";
        let r3 = run_program_result("f5_rep", bad_rep, "", 0);
        assert!(!r3.ok);

        let ragged = "part1:\n    g = Grid([\"a\" * 100000, \"b\"])\n    print(g.w)\n";
        let r4 = run_program_result("f5_rag", ragged, "", 0);
        assert!(!r4.ok);
        assert!(r4.runtime_error.unwrap().contains("не прямоугольна"));
    }

    #[test]
    fn finding_6_rc_cow_nested_isolation_nan_eq_and_linear_performance() {
        let code = r#"
common:
    big = repeat(1, 50000)

    fn dfs_chain(u, limit, visited):
        visited.add(u)
        if u < limit:
            dfs_chain(u + 1, limit, visited)

part1:
    a = [[1, 2], [3, 4]]
    b = a
    b[0][1] = 99
    print(a, b)

    // NaN equality inside aliased Rc<Vec<Value>> / Tuple must still be false!
    nan_list = [sqrt(-1.0)]
    nan_alias = nan_list
    print(nan_list == nan_alias, (nan_list, 1) == (nan_alias, 1))

    // Pass 2 benchmarks scaled to run in < 100ms even in debug builds
    seen = {(i, 0) for i in range(5000)}
    hits = 0
    for i in range(5000):
        if (i, 0) in seen:
            hits += 1

    f = x => x + 1
    acc = 0
    for i in range(5000):
        acc += f(i) + big[i]

    vis = set()
    dfs_chain(0, 300, vis)
    print(hits, acc, len(vis))
"#;
        let res = run_program_result("f6", code, "", 0);
        assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
        assert_eq!(
            res.part1.unwrap().output,
            "[[1, 2], [3, 4]] [[1, 99], [3, 4]]\n[false] false\n5000 12507500 301\n"
        );
    }

    #[test]
    fn oom_output_bomb_and_call_depth_guards() {
        // Exponential list doubling
        let list_oom = "part1:\n    xs = [1]\n    for _ in 0..30:\n        xs = xs ++ xs\n    print(len(xs))\n";
        let r1 = run_program_result("oom1", list_oom, "", 0);
        assert!(!r1.ok);
        assert!(r1.runtime_error.unwrap().contains("лимит памяти"));

        // Cartesian product pre-allocation guard
        let prod_oom = "part1:\n    xs = 0..10000\n    print(len(product(xs, xs)))\n";
        let r2 = run_program_result("oom2", prod_oom, "", 0);
        assert!(!r2.ok);
        assert!(r2.runtime_error.unwrap().contains("лимит памяти"));

        // comb_rep / choices huge k guard
        let comb_oom = "part1:\n    print(len(choices([1], 100000000)))\n";
        let r3 = run_program_result("oom3", comb_oom, "", 0);
        assert!(!r3.ok);
        assert!(r3.runtime_error.unwrap().contains("лимит памяти"));

        // Rc-DAG print output amplification guard (8 MiB)
        let dag_oom = "part1:\n    x = \"abcdefgh\"\n    for _ in 0..24:\n        x = x + x\n    print(x)\n";
        let r4 = run_program_result("oom4", dag_oom, "", 0);
        assert!(!r4.ok);
        assert!(r4.runtime_error.as_deref().unwrap().contains("лимит"));

        let rc_list_dag = r#"
part1:
    a0 = [1, 2, 3, 4]
    a1 = [a0, a0, a0, a0]
    a2 = [a1, a1, a1, a1]
    a3 = [a2, a2, a2, a2]
    a4 = [a3, a3, a3, a3]
    a5 = [a4, a4, a4, a4]
    a6 = [a5, a5, a5, a5]
    a7 = [a6, a6, a6, a6]
    a8 = [a7, a7, a7, a7]
    a9 = [a8, a8, a8, a8]
    a10 = [a9, a9, a9, a9]
    a11 = [a10, a10, a10, a10]
    print(a11)
"#;
        let r5 = run_program_result("oom_dag", rc_list_dag, "", 0);
        assert!(!r5.ok);
        assert!(r5.runtime_error.unwrap().contains("лимит объёма вывода"));

        // User fn recursion depth guard (MAX_CALL_DEPTH = 500)
        let deep_rec = r#"
part1:
    fn down(n):
        if n == 0:
            return 0
        return 1 + down(n - 1)
    print(down(600))
"#;
        let r6 = run_program_result("deep_fn", deep_rec, "", 0);
        assert!(!r6.ok);
        assert!(r6.runtime_error.unwrap().contains("глубина вызовов"));

        // Immediate callback lambda recursion guard
        let deep_imm = r#"
part1:
    fn bounce(n):
        if n == 0:
            return 0
        return [1].map(_ => bounce(n - 1))[0]
    print(bounce(300))
"#;
        let r7 = run_program_result("deep_imm", deep_imm, "", 0);
        assert!(!r7.ok);
        assert!(r7.runtime_error.unwrap().contains("глубина вызовов"));

        // Permutations stack guard on large input
        let deep_perm = "part1:\n    print(len(permutations(range(1000))))\n";
        let r8 = run_program_result("deep_perm", deep_perm, "", 0);
        assert!(!r8.ok);
    }

    #[test]
    fn finding_7_partial_stdout_setup_output_part_filter_and_block_name() {
        // Error in `common` preserves `setup_output`
        let common_err = r#"
common:
    print("setup_ok")
    assert 1 == 2
part1:
    print("unreachable")
"#;
        let r1 = run_program_result("c_err", common_err, "", 0);
        assert!(!r1.ok);
        assert_eq!(r1.setup_output.as_deref(), Some("setup_ok\n"));
        assert!(r1.part1.is_none());
        assert_eq!(r1.runtime_error_line, Some(4));

        // Error in `part1` with prior print sets `interrupted: true`; empty crash leaves `None`
        let p1_err = r#"
part1:
    print("debug_before")
    fail("boom")
"#;
        let r2 = run_program_result("p1_err", p1_err, "", 0);
        assert!(!r2.ok);
        assert!(r2.setup_output.is_none());
        let p1 = r2.part1.expect("partial part1");
        assert_eq!(p1.output, "debug_before\n");
        assert!(p1.interrupted);
        assert_eq!(r2.runtime_error_line, Some(4));

        let p1_empty_err = "part1:\n    fail(\"boom\")\n";
        let r3 = run_program_result("p1_empty", p1_empty_err, "", 0);
        assert!(!r3.ok);
        assert!(r3.part1.is_none());
        assert_eq!(r3.runtime_error_line, Some(2));

        // `run_program_part_result` with `Some(2)` prepends `common` stdout to `part2`
        let two_parts = r#"
common:
    print("from_common")
part1:
    print("p1")
part2:
    print("p2")
"#;
        let only_p2 = run_program_part_result("two", two_parts, "", Some(2), 0);
        assert!(only_p2.ok);
        assert!(only_p2.part1.is_none());
        let p2 = only_p2.part2.expect("part2");
        assert_eq!(p2.output, "from_common\np2\n");
        assert!(!p2.interrupted);

        // Block name validation
        let (bname, _, _) = extract_playground_source("123-bad!\n//inject", "part1:\n    pass\n");
        assert_eq!(bname, "playground");
        let (good, _, _) = extract_playground_source("day_01", "part1:\n    pass\n");
        assert_eq!(good, "day_01");
    }

    #[test]
    fn devtools_lint_and_compiled_program_suite() {
        let wrapped = r#"use aoclang::aoc;

aoc! { day03 {
const:
    FACTOR = 2

common:
    nums = input(2026).nums()

    fn scale(x):
        return x * FACTOR

part1:
    print(sum(scale(x) for x in nums))

part2:
    print(len(nums))
}}"#;
        let lint = lint_program_result("fallback", wrapped);
        assert!(lint.ok, "{:?}", lint.diagnostics);
        assert_eq!(lint.block_name, "day03");
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "FACTOR" && s.kind == "const" && s.detail == "Int")
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "nums" && s.scope == "common" && s.detail == "List<Int>")
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "scale" && s.kind == "fn" && s.detail == "fn(Int) -> Int")
        );

        // Parser error carries shifted line + column
        let bad = "use aoclang::aoc;\n\naoc! { day03 {\npart1:\n    x = (1 + )\n}}";
        let bad_lint = lint_program_result("day03", bad);
        assert!(!bad_lint.ok);
        assert_eq!(bad_lint.diagnostics.len(), 1);
        assert_eq!(bad_lint.diagnostics[0].line, 5);
        assert!(bad_lint.diagnostics[0].col.is_some());
        assert_eq!(bad_lint.diagnostics[0].stage.as_deref(), Some("parse"));

        // CompiledProgram executes multiple inputs without recompiling or state bleed
        let compiled = compile_program("day03", wrapped);
        let check: CheckResult = serde_json::from_str(&compiled.check_json()).unwrap();
        assert!(check.ok);
        assert!(check.generated_rust.contains("fn main"));

        let c1: RunResult = serde_json::from_str(&compiled.run_case("1 2 3", 1, 0)).unwrap();
        assert!(c1.ok);
        assert_eq!(c1.part1.unwrap().output, "12\n");
        assert!(c1.part2.is_none());

        let c2: RunResult = serde_json::from_str(&compiled.run_case("10 20", 0, 0)).unwrap();
        assert!(c2.ok);
        assert_eq!(c2.part1.unwrap().output, "60\n");
        assert_eq!(c2.part2.unwrap().output, "2\n");
    }

    #[test]
    fn lint_recovers_symbols_including_loop_vars_on_incomplete_dot_member() {
        let code = r##"
// AoC 2026 · Day 3
common:
    g = Grid(input(2026))

part1:
    pts = g.find_all("#")
    squares = []

    for cur in pts:
        for corner in pts:
            continue if cur == corner
            delta = corner - cur
            if delta[0] == delta[1]:
                squares.
            print(cur, corner, delta)

part2:
    pass
"##;
        let lint = lint_program_result("day03", code);
        assert!(!lint.ok);
        assert_eq!(lint.diagnostics.len(), 1);
        assert_eq!(lint.diagnostics[0].stage.as_deref(), Some("parse"));
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "g" && s.scope == "common" && s.detail == "Grid"),
            "missing g: {:?}",
            lint.symbols
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "pts" && s.scope == "part1" && s.detail == "List<(Int, Int)>"),
            "missing pts: {:?}",
            lint.symbols
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "squares" && s.scope == "part1" && s.detail == "List<?>"),
            "missing squares: {:?}",
            lint.symbols
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "cur" && s.scope == "part1" && s.detail == "(Int, Int)"),
            "missing loop var cur: {:?}",
            lint.symbols
        );
        assert!(
            lint.symbols
                .iter()
                .any(|s| s.name == "delta" && s.scope == "part1" && s.detail == "(Int, Int)"),
            "missing delta: {:?}",
            lint.symbols
        );
        // Internal lambda scopes or `#` suffixes must never leak into editor symbols
        assert!(
            lint.symbols
                .iter()
                .all(|s| !s.name.contains('#') && !s.scope.contains('λ')),
            "leaked internal symbols: {:?}",
            lint.symbols
        );

        // Incomplete multiline pipeline also recovers symbols without leaking `__pipe`
        let pipe_code = r#"
common:
    calories = input()
        |> blocks
        |>> nums
        |>> sum

part1:
    calories
        |> sorted
        |> 
"#;
        let pipe_lint = lint_program_result("day_pipe", pipe_code);
        assert!(!pipe_lint.ok);
        assert!(
            pipe_lint
                .symbols
                .iter()
                .any(|s| s.name == "calories" && s.scope == "common" && s.detail == "List<Int>"),
            "missing calories on incomplete pipe: {:?}",
            pipe_lint.symbols
        );
        assert!(
            pipe_lint
                .symbols
                .iter()
                .all(|s| !s.name.starts_with("__") && !s.name.contains('#')),
            "leaked synthetic pipe symbols: {:?}",
            pipe_lint.symbols
        );
    }
}
