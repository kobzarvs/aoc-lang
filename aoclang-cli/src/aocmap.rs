//! Сохранение `.aocmap` и обратное отображение JSON-диагностик `rustc`
//! в координаты `.aoc` и исходные имена символов (`UserBinding`, `CompilerTemp`, `HiddenCtx`).

use std::collections::HashSet;

use aoclang_core::map::{AocMap, SpanMapEntry, SymbolMapEntry, SymbolOrigin};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct CargoJsonLine {
    reason: Option<String>,
    message: Option<RustcDiagnostic>,
}

#[derive(Debug, Deserialize)]
struct RustcDiagnostic {
    level: String,
    message: String,
    #[serde(default)]
    spans: Vec<RustcSpan>,
    #[serde(default)]
    children: Vec<RustcDiagnostic>,
    #[serde(default)]
    rendered: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RustcSpan {
    file_name: String,
    byte_start: usize,
    byte_end: usize,
    line_start: u32,
    #[serde(default)]
    is_primary: bool,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    suggested_replacement: Option<String>,
}

fn lookup_span_with_fallback<'a>(
    map: &'a AocMap,
    rs_file: &str,
    byte_start: usize,
    byte_end: usize,
    rs_line: u32,
) -> Option<&'a SpanMapEntry> {
    map.lookup_span(rs_file, byte_start, byte_end)
        .or_else(|| map.lookup_span("src/main.rs", byte_start, byte_end))
        .or_else(|| map.lookup_span("src/lib.rs", byte_start, byte_end))
        .or_else(|| map.lookup_span_by_rs_line(rs_file, rs_line))
        .or_else(|| map.lookup_span_by_rs_line("src/main.rs", rs_line))
        .or_else(|| map.lookup_span_by_rs_line("src/lib.rs", rs_line))
}

fn rs_file_matches_or_fallback(entry_file: &str, diag_file: &str) -> bool {
    if entry_file == diag_file {
        return true;
    }
    let norm = |s: &str| s.replace('\\', "/");
    let a = norm(entry_file);
    let b = norm(diag_file);
    a == b
        || b.ends_with(&format!("/{a}"))
        || a.ends_with(&format!("/{b}"))
        || ((a == "src/main.rs" || a == "src/lib.rs")
            && (b.starts_with("src/bin/") || b == "src/main.rs" || b == "src/lib.rs"))
}

fn collect_symbols_for_span<'a>(
    map: &'a AocMap,
    rs_file: &str,
    byte_start: usize,
    byte_end: usize,
    out: &mut Vec<&'a SymbolMapEntry>,
    seen_names: &mut HashSet<String>,
) {
    if let Some(best) = map
        .lookup_symbol(rs_file, byte_start, byte_end)
        .or_else(|| map.lookup_symbol("src/main.rs", byte_start, byte_end))
        .or_else(|| map.lookup_symbol("src/lib.rs", byte_start, byte_end))
        && seen_names.insert(best.rs_name.clone())
    {
        out.push(best);
    }
    // Собираем также все символы, попадающие внутрь охватывающего спана rustc.
    let mut inner: Vec<&'a SymbolMapEntry> = map
        .symbols
        .iter()
        .filter(|s| {
            rs_file_matches_or_fallback(&s.rs_file, rs_file)
                && ((byte_start <= s.rs_start && s.rs_end <= byte_end)
                    || (s.rs_start <= byte_start && byte_end <= s.rs_end))
        })
        .collect();
    inner.sort_by_key(|s| s.rs_end.saturating_sub(s.rs_start));
    for sym in inner {
        if seen_names.insert(sym.rs_name.clone()) {
            out.push(sym);
        }
    }
}

fn is_shadowed_binding(map: &AocMap, aoc_name: &str, decl_line: u32) -> bool {
    map.symbols.iter().any(|entry| {
        matches!(
            &entry.origin,
            SymbolOrigin::UserBinding {
                aoc_name: other_name,
                decl_line: other_line,
                ..
            } if other_name == aoc_name && *other_line != decl_line
        )
    })
}

fn format_symbol_replacement(map: &AocMap, sym: &SymbolMapEntry) -> String {
    match &sym.origin {
        SymbolOrigin::UserBinding {
            aoc_name,
            decl_line,
            ..
        } => {
            if is_shadowed_binding(map, aoc_name, *decl_line) {
                format!("«{aoc_name}» (объявлена в строке {decl_line})")
            } else {
                format!("«{aoc_name}»")
            }
        }
        SymbolOrigin::CompilerTemp { role } => {
            if role.is_empty() || role == "temp" {
                "<временное значение>".to_string()
            } else {
                format!("<временное значение ({role})>")
            }
        }
        SymbolOrigin::HiddenCtx => "<контекст common>".to_string(),
    }
}

/// Заменяет в тексте цельные вхождения идентификатора `needle` на `replacement`.
fn replace_ident_token(text: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let is_ident_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    let nbytes = needle.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + nbytes.len() <= bytes.len() && &bytes[i..i + nbytes.len()] == nbytes {
            let left_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let right_ok =
                i + nbytes.len() == bytes.len() || !is_ident_char(bytes[i + nbytes.len()]);
            if left_ok && right_ok {
                out.push_str(replacement);
                i += nbytes.len();
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn sanitize_hidden_ctx(text: &str) -> String {
    replace_ident_token(text, "__ctx", "<контекст common>")
}

fn collect_span_symbols<'a>(
    map: &'a AocMap,
    diag: &RustcDiagnostic,
    out: &mut Vec<&'a SymbolMapEntry>,
    seen_names: &mut HashSet<String>,
) {
    for sp in diag.spans.iter().filter(|s| s.is_primary) {
        collect_symbols_for_span(
            map,
            &sp.file_name,
            sp.byte_start,
            sp.byte_end,
            out,
            seen_names,
        );
    }
    for sp in diag.spans.iter().filter(|s| !s.is_primary) {
        collect_symbols_for_span(
            map,
            &sp.file_name,
            sp.byte_start,
            sp.byte_end,
            out,
            seen_names,
        );
    }
    for ch in &diag.children {
        collect_span_symbols(map, ch, out, seen_names);
    }
}

fn is_unambiguous_symbol(map: &AocMap, sym: &SymbolMapEntry) -> bool {
    match &sym.origin {
        SymbolOrigin::CompilerTemp { .. } | SymbolOrigin::HiddenCtx => true,
        SymbolOrigin::UserBinding {
            aoc_name,
            decl_line,
            ..
        } => map.symbols.iter().all(|other| {
            if other.rs_name != sym.rs_name {
                return true;
            }
            matches!(
                &other.origin,
                SymbolOrigin::UserBinding {
                    aoc_name: o_name,
                    decl_line: o_line,
                    ..
                } if o_name == aoc_name && o_line == decl_line
            )
        }),
    }
}

fn rewrite_text_with_symbols(map: &AocMap, raw: &str, syms: &[&SymbolMapEntry]) -> String {
    let mut text = raw.to_string();
    let mut combined: Vec<&SymbolMapEntry> = syms.to_vec();
    let mut seen_names: HashSet<&str> = syms.iter().map(|s| s.rs_name.as_str()).collect();
    for sym in &map.symbols {
        if !seen_names.contains(sym.rs_name.as_str()) && is_unambiguous_symbol(map, sym) {
            seen_names.insert(sym.rs_name.as_str());
            combined.push(sym);
        }
    }
    // Сначала заменяем более длинные имена, чтобы избежать частичных коллизий.
    combined.sort_by_key(|a| std::cmp::Reverse(a.rs_name.len()));
    for sym in combined {
        let repl = format_symbol_replacement(map, sym);
        text = replace_ident_token(&text, &sym.rs_name, &repl);
    }
    sanitize_hidden_ctx(&text)
}

/// Отображает JSON-вывод `cargo build --message-format=json` через `.aocmap` в человекочитаемые
/// ошибки с координатами `.aoc` и исходными именами переменных.
/// Если JSON-ошибок не найдено, возвращает `None` (вызывающая сторона использует raw stderr).
pub fn map_cargo_json_errors(
    aocmap: &AocMap,
    aoc_label: &str,
    cargo_stdout: &str,
) -> Option<String> {
    let mut rendered_errors: Vec<String> = Vec::new();

    for line in cargo_stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<CargoJsonLine>(trimmed) else {
            continue;
        };
        if parsed.reason.as_deref() != Some("compiler-message") {
            continue;
        }
        let Some(diag) = parsed.message else {
            continue;
        };
        if diag.level != "error" {
            continue;
        }

        let mut syms = Vec::new();
        let mut seen = HashSet::new();
        collect_span_symbols(aocmap, &diag, &mut syms, &mut seen);

        let primary = diag
            .spans
            .iter()
            .find(|s| s.is_primary)
            .or_else(|| diag.spans.first());

        let mapped_loc = primary.and_then(|sp| {
            lookup_span_with_fallback(
                aocmap,
                &sp.file_name,
                sp.byte_start,
                sp.byte_end,
                sp.line_start,
            )
            .map(|entry| {
                let file = if entry.aoc_file == "main.aoc" {
                    aoc_label
                } else {
                    entry.aoc_file.as_str()
                };
                format!("{file}:{}:{}", entry.aoc_line, entry.aoc_col)
            })
        });

        let mapped_msg = rewrite_text_with_symbols(aocmap, &diag.message, &syms);
        let mut block = match mapped_loc {
            Some(loc) => format!("{loc}: ошибка: {mapped_msg}"),
            None => format!("{aoc_label}: ошибка: {mapped_msg}"),
        };

        if let Some(sp) = primary
            && let Some(label) = &sp.label
            && !label.trim().is_empty()
        {
            let mapped_label = rewrite_text_with_symbols(aocmap, label, &syms);
            block.push_str(&format!("\n  причина: {mapped_label}"));
        }

        for sp in diag.spans.iter().filter(|s| !s.is_primary) {
            if let Some(label) = &sp.label
                && !label.trim().is_empty()
            {
                let mut sp_syms = Vec::new();
                let mut sp_seen = HashSet::new();
                collect_symbols_for_span(
                    aocmap,
                    &sp.file_name,
                    sp.byte_start,
                    sp.byte_end,
                    &mut sp_syms,
                    &mut sp_seen,
                );
                for sym in &syms {
                    if sp_seen.insert(sym.rs_name.clone()) {
                        sp_syms.push(sym);
                    }
                }
                let mapped_label = rewrite_text_with_symbols(aocmap, label, &sp_syms);
                if let Some(entry) = lookup_span_with_fallback(
                    aocmap,
                    &sp.file_name,
                    sp.byte_start,
                    sp.byte_end,
                    sp.line_start,
                ) {
                    let file = if entry.aoc_file == "main.aoc" {
                        aoc_label
                    } else {
                        entry.aoc_file.as_str()
                    };
                    block.push_str(&format!(
                        "\n  примечание ({file}:{}:{}): {mapped_label}",
                        entry.aoc_line, entry.aoc_col
                    ));
                } else {
                    block.push_str(&format!("\n  примечание: {mapped_label}"));
                }
            }
        }

        // Подавляем внутренние упоминания `__ctx` и переписываем подсказки `note:` / `help:`.
        for child in &diag.children {
            if child.level == "note" || child.level == "help" {
                let mut child_syms = Vec::new();
                let mut child_seen = HashSet::new();
                collect_span_symbols(aocmap, child, &mut child_syms, &mut child_seen);
                for sym in &syms {
                    if child_seen.insert(sym.rs_name.clone()) {
                        child_syms.push(sym);
                    }
                }
                let note = rewrite_text_with_symbols(aocmap, &child.message, &child_syms);
                if !note.trim().is_empty() {
                    block.push_str(&format!("\n  {}: {note}", child.level));
                }
                for sp in &child.spans {
                    if let Some(repl) = &sp.suggested_replacement
                        && !repl.trim().is_empty()
                    {
                        let mapped_repl = rewrite_text_with_symbols(aocmap, repl, &child_syms);
                        if !mapped_repl.trim().is_empty() {
                            block.push_str(&format!("\n  {}: {mapped_repl}", child.level));
                        }
                    }
                }
            }
        }

        if block.trim().is_empty()
            && let Some(raw) = &diag.rendered
        {
            block = rewrite_text_with_symbols(aocmap, raw, &syms);
        }
        rendered_errors.push(block);
    }

    if rendered_errors.is_empty() {
        None
    } else {
        Some(rendered_errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disambiguates_shadowed_bindings_and_suppresses_temps_and_hidden_ctx() {
        let mut map = AocMap::new();
        map.push_span("src/main.rs", 200, 260, 18, "src/main.aoc", 10, 5, "Call");
        map.push_span("src/main.rs", 210, 215, 18, "src/main.aoc", 10, 9, "Name");
        map.push_symbol(
            "src/main.rs",
            100,
            105,
            "v_x_1",
            SymbolOrigin::UserBinding {
                aoc_name: "x".to_string(),
                decl_line: 3,
                scope_id: "main".to_string(),
            },
        );
        map.push_symbol(
            "src/main.rs",
            210,
            215,
            "v_x_2",
            SymbolOrigin::UserBinding {
                aoc_name: "x".to_string(),
                decl_line: 7,
                scope_id: "main".to_string(),
            },
        );
        map.push_symbol(
            "src/main.rs",
            220,
            224,
            "__t3",
            SymbolOrigin::CompilerTemp {
                role: "call_arg".to_string(),
            },
        );
        map.push_symbol("src/main.rs", 230, 235, "__ctx", SymbolOrigin::HiddenCtx);

        let fake_cargo_json = concat!(
            "{\"reason\":\"compiler-message\",\"message\":{",
            "\"level\":\"error\",",
            "\"message\":\"cannot borrow `v_x_2` while `__t3` and `__ctx` are borrowed\",",
            "\"spans\":[",
            "{\"file_name\":\"src/bin/app.rs\",\"byte_start\":210,\"byte_end\":215,\"line_start\":18,\"is_primary\":true,\"label\":\"problem with `v_x_2`\"},",
            "{\"file_name\":\"src/bin/app.rs\",\"byte_start\":220,\"byte_end\":224,\"line_start\":18,\"is_primary\":false,\"label\":null},",
            "{\"file_name\":\"src/bin/app.rs\",\"byte_start\":230,\"byte_end\":235,\"line_start\":18,\"is_primary\":false,\"label\":null}",
            "],",
            "\"children\":[",
            "{\"level\":\"note\",\"message\":\"internal `__ctx` reference\",\"spans\":[],\"children\":[]},",
            "{\"level\":\"help\",\"message\":\"consider using `v_x_1` instead of `v_x_2`\",\"spans\":[{\"file_name\":\"src/bin/app.rs\",\"byte_start\":100,\"byte_end\":105,\"line_start\":10,\"is_primary\":false,\"label\":null,\"suggested_replacement\":\"v_x_1\"}],\"children\":[]}",
            "]",
            "}}\n"
        );

        let mapped = map_cargo_json_errors(&map, "src/main.aoc", fake_cargo_json)
            .expect("error should be mapped");
        assert!(
            mapped.contains("src/main.aoc:10:9: ошибка:"),
            "expected .aoc coordinates: {mapped}"
        );
        assert!(
            mapped.contains("«x» (объявлена в строке 7)"),
            "expected shadowed var disambiguation: {mapped}"
        );
        assert!(
            mapped.contains("help: consider using `«x» (объявлена в строке 3)` instead of `«x» (объявлена в строке 7)`"),
            "expected rewritten help line: {mapped}"
        );
        assert!(
            !mapped.contains("v_x_1")
                && !mapped.contains("v_x_2")
                && !mapped.contains("__t3")
                && !mapped.contains("__ctx"),
            "internal symbols must never leak: {mapped}"
        );
        assert!(
            mapped.contains("<временное значение (call_arg)>"),
            "expected rewritten compiler temp: {mapped}"
        );
        assert!(
            mapped.contains("<контекст common>"),
            "expected rewritten HiddenCtx: {mapped}"
        );
    }
}
