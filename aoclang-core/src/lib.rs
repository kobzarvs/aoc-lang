//! Компилятор aoclang как обычная библиотека: чтение текста блока, лексер, парсер, вывод типов,
//! генерация Rust.
//! Процедурный макрос `aoc!` из `aoclang-macros` только вызывает её.

pub mod ast;
pub mod codegen;
pub mod diag;
pub mod directives;
pub mod hir;
pub mod infer;
pub mod lexer;
pub mod map;
pub mod math;
pub mod meta;
pub mod module_graph;
pub mod params;
pub mod parser;
pub mod template;
pub mod types;

use std::path::PathBuf;

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CompileProfile {
    Core,
    NoStd,
    #[default]
    Aoc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EntryMode {
    #[default]
    AocBinary,
    Bin,
    Lib,
    Tests,
    ProgramBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RuntimePolicy {
    #[default]
    Exit101,
    Panic,
    TrapAbort,
    ReturnResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OverflowPolicy {
    #[default]
    CargoDefault,
    Checked,
    Wrapping,
    Saturating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CrateKind {
    #[default]
    Bin,
    Rlib,
    Staticlib,
    Cdylib,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetSpec {
    pub os: String,
    pub arch: String,
    pub family: String,
    pub env: String,
    pub pointer_width: u8,
    pub features: Vec<String>,
}

impl TargetSpec {
    pub fn host() -> Self {
        let env = if cfg!(target_env = "gnu") {
            "gnu"
        } else if cfg!(target_env = "musl") {
            "musl"
        } else if cfg!(target_env = "msvc") {
            "msvc"
        } else {
            ""
        };
        let pointer_width = if cfg!(target_pointer_width = "32") {
            32
        } else {
            64
        };
        Self {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            family: std::env::consts::FAMILY.to_string(),
            env: env.to_string(),
            pointer_width,
            features: Vec::new(),
        }
    }
}

impl Default for TargetSpec {
    fn default() -> Self {
        Self::host()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileOptions {
    pub profile: CompileProfile,
    pub entry_mode: EntryMode,
    pub runtime_policy: RuntimePolicy,
    pub overflow: OverflowPolicy,
    pub crate_kind: CrateKind,
    pub alloc: bool,
    pub forbid_implicit_panics: bool,
    pub fpu_forbid: bool,
    /// Изолированный FPU-подкрейт (`fpu = "enabled"`): разрешены только `extern "C"` границы с указателями/целыми (без `f32`/`f64` по значению).
    pub fpu_isolated: bool,
    /// Статический запрет рекурсии в драйвере (`E_DRIVER_RECURSION`).
    pub forbid_recursion: bool,
    /// Запрет `unsafe` в коде прикладного крейта (`#![forbid(unsafe_code)]` в `Core`).
    pub forbid_unsafe_in_app: bool,
    /// Лимит одной аллокации в байтах (`Some(u64::MAX)` — без искусственного лимита 1 ГиБ).
    pub max_single_alloc_bytes: Option<u64>,
    /// Подсистема Windows (`"windows"` -> `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`).
    pub windows_subsystem: Option<String>,
    /// Сериализация `i64`/`u64` как JSON-строк (`json_i64 = "string"`).
    pub json_i64_string: bool,
    pub target: TargetSpec,
    pub target_triple: Option<String>,
    pub target_endian: String,
    pub debug_assertions: bool,
    pub import_roots: Vec<PathBuf>,
    /// Прямая линковка `aoclang-rt-{core,alloc,std}` без фасада `aoclang` (для `aoc build`).
    pub standalone_rt: bool,
    /// Метаданные внешних Rust/C/C++ зависимостей (`aoclang-rustmeta` -> CLI -> core).
    pub extern_crates: Vec<meta::ExternCrateMeta>,
    /// Метаданные внешних `.aocmeta` модулей (включая признак `effects.server_only`).
    pub extern_metas: Vec<meta::AocMeta>,
}

impl CompileOptions {
    pub fn aoc_default() -> Self {
        Self {
            profile: CompileProfile::Aoc,
            entry_mode: EntryMode::AocBinary,
            runtime_policy: RuntimePolicy::Exit101,
            overflow: OverflowPolicy::CargoDefault,
            crate_kind: CrateKind::Bin,
            alloc: true,
            forbid_implicit_panics: false,
            fpu_forbid: false,
            fpu_isolated: false,
            forbid_recursion: false,
            forbid_unsafe_in_app: false,
            max_single_alloc_bytes: None,
            windows_subsystem: None,
            json_i64_string: false,
            target: TargetSpec::host(),
            target_triple: None,
            target_endian: if cfg!(target_endian = "big") {
                "big"
            } else {
                "little"
            }
            .into(),
            debug_assertions: cfg!(debug_assertions),
            import_roots: Vec::new(),
            standalone_rt: false,
            extern_crates: Vec::new(),
            extern_metas: Vec::new(),
        }
    }

    pub fn core_default() -> Self {
        Self {
            profile: CompileProfile::Core,
            entry_mode: EntryMode::Bin,
            runtime_policy: RuntimePolicy::Panic,
            overflow: OverflowPolicy::Checked,
            crate_kind: CrateKind::Bin,
            alloc: true,
            forbid_implicit_panics: false,
            fpu_forbid: false,
            fpu_isolated: false,
            forbid_recursion: false,
            forbid_unsafe_in_app: false,
            max_single_alloc_bytes: Some(u64::MAX),
            windows_subsystem: None,
            json_i64_string: false,
            target: TargetSpec::host(),
            target_triple: None,
            target_endian: if cfg!(target_endian = "big") {
                "big"
            } else {
                "little"
            }
            .into(),
            debug_assertions: cfg!(debug_assertions),
            import_roots: Vec::new(),
            standalone_rt: false,
            extern_crates: Vec::new(),
            extern_metas: Vec::new(),
        }
    }

    pub fn nostd_default() -> Self {
        Self {
            profile: CompileProfile::NoStd,
            entry_mode: EntryMode::Bin,
            runtime_policy: RuntimePolicy::TrapAbort,
            overflow: OverflowPolicy::Wrapping,
            crate_kind: CrateKind::Bin,
            alloc: false,
            forbid_implicit_panics: false,
            fpu_forbid: false,
            fpu_isolated: false,
            forbid_recursion: false,
            forbid_unsafe_in_app: false,
            max_single_alloc_bytes: None,
            windows_subsystem: None,
            json_i64_string: false,
            target: TargetSpec::host(),
            target_triple: None,
            target_endian: if cfg!(target_endian = "big") {
                "big"
            } else {
                "little"
            }
            .into(),
            debug_assertions: cfg!(debug_assertions),
            import_roots: Vec::new(),
            standalone_rt: true,
            extern_crates: Vec::new(),
            extern_metas: Vec::new(),
        }
    }

    pub fn for_profile(profile: CompileProfile) -> Self {
        match profile {
            CompileProfile::Aoc => Self::aoc_default(),
            CompileProfile::Core => Self::core_default(),
            CompileProfile::NoStd => Self::nostd_default(),
        }
    }
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self::aoc_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileArtifact {
    /// Доменный рантайм нужен также для импортов из транзитивных локальных модулей.
    pub needs_aoc_runtime: bool,
    pub rust_code: String,
    pub aocmap: Option<String>,
    pub aocmeta: Option<String>,
    pub tracked_files: Vec<PathBuf>,
}

/// Сообщение об ошибке, когда `Span::source_text()` вернул `None` (например, внутри `macro_rules!`
/// или в сервере процедурных макросов IDE).
pub const SOURCE_TEXT_UNAVAILABLE: &str = "не удалось получить исходный текст блока: вызов aoc! должен быть записан прямо в файле, \
     а не развёрнут другим макросом";

#[derive(Clone, Debug)]
struct TokenSpan {
    span: Span,
    start_line: usize,
    start_col: usize,
    end_line: usize,
    end_col: usize,
    is_group: bool,
}

#[derive(Clone, Debug)]
struct LiteralSource {
    lit: proc_macro2::Literal,
    prefix_bytes: usize,
    body: String,
}

impl LiteralSource {
    fn subspan_for(&self, line: u32, col: Option<u32>) -> Option<Span> {
        let target_line = line.max(1) as usize;
        let mut line_start = 0usize;
        let mut found: Option<(usize, &str)> = None;
        for (cur_line, raw_line) in (1usize..).zip(self.body.split('\n')) {
            if cur_line == target_line {
                let text = raw_line.strip_suffix('\r').unwrap_or(raw_line);
                found = Some((line_start, text));
                break;
            }
            line_start += raw_line.len() + 1;
        }
        let (line_start, line_text) = found?;
        let (rel_start, rel_end) = if let Some(c) = col {
            let char_idx = c.saturating_sub(1) as usize;
            let rel_start = line_text
                .char_indices()
                .nth(char_idx)
                .map(|(b, _)| b)
                .unwrap_or(line_text.len());
            let rest = &line_text[rel_start..];
            let token_len = if let Some(first) = rest.chars().next() {
                if first.is_alphabetic() || first == '_' {
                    let mut len = 0usize;
                    for (b, ch) in rest.char_indices() {
                        if ch.is_alphanumeric() || ch == '_' {
                            len = b + ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if rest[len..].starts_with('!') {
                        len += 1;
                    }
                    len
                } else if first.is_ascii_digit() {
                    let mut len = 0usize;
                    for (b, ch) in rest.char_indices() {
                        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                            len = b + ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    len
                } else {
                    const MULTI: &[&str] = &[
                        "|?>>", "|?>", "|>>", "|>", "..=", "..", "??", "<<", ">>", "=>", "++",
                        "--", "**", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=",
                    ];
                    MULTI
                        .iter()
                        .find(|op| rest.starts_with(**op))
                        .map_or(first.len_utf8(), |op| op.len())
                }
            } else {
                0
            };
            (rel_start, (rel_start + token_len).min(line_text.len()))
        } else {
            let trimmed_start = line_text.len() - line_text.trim_start().len();
            let trimmed_end = line_text.trim_end().len();
            if trimmed_start < trimmed_end {
                (trimmed_start, trimmed_end)
            } else if !line_text.is_empty() {
                (0, line_text.chars().next().map_or(0, char::len_utf8))
            } else {
                return None;
            }
        };
        if rel_start >= rel_end {
            return None;
        }
        let start = self.prefix_bytes + line_start + rel_start;
        let end = self.prefix_bytes + line_start + rel_end;
        self.lit.subspan(start..end)
    }
}

/// Карта позиций токенов внутри блока `aoc!`: переводит `(строка, колонка)` ошибки компилятора
/// `aoclang` в реальный `proc_macro2::Span` в исходном `.rs`-файле.
#[derive(Clone, Debug)]
pub struct SourceMap {
    body_span: Span,
    open_span: Span,
    close_span: Span,
    open_line: usize,
    close_line: usize,
    first_line: usize,
    first_col_offset: usize,
    has_inner_spans: bool,
    tokens: Vec<TokenSpan>,
    literal: Option<LiteralSource>,
}

impl SourceMap {
    /// Есть ли точные спаны отдельных токенов (для `{ ... }` и `r#"..."#` с поддержкой `subspan` — да).
    pub fn has_inner_spans(&self) -> bool {
        self.has_inner_spans
    }

    /// Спаны для целого тела блока (запасной вариант для литералов и общих ошибок).
    pub fn body_span(&self) -> Span {
        self.body_span
    }

    /// Смещение номера первой строки тела блока относительно начала исходного `.rs`-файла
    /// (`file_line = line_offset() + body_line`).
    pub fn line_offset(&self) -> u32 {
        if self.first_line > 0 {
            (self.first_line - 1) as u32
        } else if self.open_line > 0 {
            (self.open_line - 1) as u32
        } else {
            0
        }
    }

    /// Возвращает `Span` токена, соответствующего `(line, col)` внутри тела блока (оба с 1).
    pub fn span_for(&self, line: u32, col: Option<u32>) -> Span {
        if let Some(literal) = &self.literal {
            if let Some(span) = literal.subspan_for(line, col) {
                return span;
            }
            return self.body_span;
        }
        if !self.has_inner_spans || self.tokens.is_empty() || self.first_line == 0 {
            return self.body_span;
        }
        let body_line = line.max(1) as usize;
        let file_line = self.first_line + body_line - 1;
        let col_offset = if body_line == 1 {
            self.first_col_offset
        } else {
            0
        };

        if let Some(body_col) = col {
            let file_col = col_offset + body_col.saturating_sub(1) as usize;
            // 1. Точное совпадение начала токена (группу `[...]`/`(...)` предпочитаем, если она
            //    начинается прямо в этой позиции, т. к. покрывает всё составное выражение).
            if let Some(exact) = self
                .tokens
                .iter()
                .filter(|t| t.start_line == file_line && t.start_col == file_col)
                .max_by_key(|t| t.is_group)
            {
                return exact.span;
            }
            // 2. Листовой токен на той же строке, содержащий нужную колонку (например, внутри литерала или `==`).
            if let Some(containing) = self.tokens.iter().find(|t| {
                !t.is_group
                    && t.start_line == file_line
                    && t.end_line == file_line
                    && t.start_col <= file_col
                    && file_col < t.end_col
            }) {
                return containing.span;
            }
            // 3. Ближайший токен на той же строке (при равном расстоянии — листовой).
            if let Some(nearest) = self
                .tokens
                .iter()
                .filter(|t| t.start_line == file_line)
                .min_by_key(|t| (t.start_col.abs_diff(file_col), t.is_group))
            {
                return nearest.span;
            }
        } else if let Some(first_on_line) = self
            .tokens
            .iter()
            .filter(|t| t.start_line == file_line)
            .min_by_key(|t| (t.start_col, t.is_group))
        {
            return first_on_line.span;
        }

        if self.close_line > 0 && file_line >= self.close_line {
            return self.close_span;
        }
        if self.open_line > 0 && file_line <= self.open_line {
            return self.open_span;
        }
        if let Some(prev) = self
            .tokens
            .iter()
            .filter(|t| t.start_line < file_line)
            .max_by_key(|t| (t.start_line, t.start_col))
        {
            return prev.span;
        }
        self.body_span
    }
}

fn collect_token_spans(stream: TokenStream, out: &mut Vec<TokenSpan>) {
    for tt in stream {
        match tt {
            TokenTree::Group(group) => {
                let start = group.span_open().start();
                let end = group.span_close().end();
                out.push(TokenSpan {
                    span: group.span(),
                    start_line: start.line,
                    start_col: start.column,
                    end_line: end.line,
                    end_col: end.column,
                    is_group: true,
                });
                collect_token_spans(group.stream(), out);
            }
            other => {
                let span = other.span();
                let start = span.start();
                let end = span.end();
                out.push(TokenSpan {
                    span,
                    start_line: start.line,
                    start_col: start.column,
                    end_line: end.line,
                    end_col: end.column,
                    is_group: false,
                });
            }
        }
    }
}

/// Исходный текст именованного блока: `aoc! { day01 { … } }` или `aoc! { day01 r#" … "# }` -> (`day01`, `…`).
///
/// Компилятор Rust передаёт макросу поток токенов без пробелов, поэтому для блока в фигурных
/// скобках текст берётся из диапазона исходника (`source_text()` стабилен и возвращает текст с
/// переводами строк и отступами). Для строкового или сырого строкового литерала текст извлекается
/// из самого литерала, что позволяет использовать произвольные символы (например, строковые
/// литералы в одинарных кавычках `'abc'`).
pub fn extract_source(input: TokenStream) -> Result<(String, String), String> {
    extract_source_with_spans(input).map(|(name, source, _)| (name, source))
}

/// То же, что [`extract_source`], но дополнительно возвращает [`SourceMap`] для точной привязки
/// ошибок компилятора к строкам и токенам исходного файла.
pub fn extract_source_with_spans(
    input: TokenStream,
) -> Result<(String, String, SourceMap), String> {
    let mut trees = input.into_iter();
    let name = match trees.next() {
        Some(TokenTree::Ident(ident)) => ident.to_string(),
        _ => return Err("после aoc! ожидается имя блока: aoc! { day01 { … } }".to_string()),
    };
    enum Body {
        Brace(proc_macro2::Group),
        Literal {
            text: String,
            lit: proc_macro2::Literal,
            direct_prefix_bytes: Option<usize>,
        },
    }
    let expected_body = || {
        format!("после имени {name} ожидается блок в фигурных скобках: aoc! {{ {name} {{ … }} }}")
    };
    let body_token = match trees.next() {
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
            Body::Brace(group)
        }
        Some(TokenTree::Literal(lit)) => {
            let raw = lit.to_string();
            match parse_string_literal_with_prefix(&raw) {
                Some((text, direct_prefix_bytes)) => Body::Literal {
                    text,
                    lit,
                    direct_prefix_bytes,
                },
                None => return Err(expected_body()),
            }
        }
        _ => return Err(expected_body()),
    };
    if trees.next().is_some() {
        return Err("внутри aoc! должен быть только один именованный блок".to_string());
    }
    match body_token {
        Body::Brace(group) => {
            let text = group
                .span()
                .source_text()
                .ok_or_else(|| SOURCE_TEXT_UNAVAILABLE.to_string())?;
            let (body, line_delta, inline_col_offset) = block_body_with_offset(&text)
                .ok_or_else(|| "не удалось распознать текст блока".to_string())?;
            let open_span = group.span_open();
            let close_span = group.span_close();
            let open_start = open_span.start();
            let close_start = close_span.start();
            let mut tokens = Vec::new();
            collect_token_spans(group.stream(), &mut tokens);
            let has_inner_spans = open_start.line > 0 && !tokens.is_empty();
            let first_line = if open_start.line > 0 {
                open_start.line + line_delta
            } else {
                0
            };
            let first_col_offset = if line_delta == 0 {
                open_start.column + inline_col_offset
            } else {
                0
            };
            let map = SourceMap {
                body_span: group.span(),
                open_span,
                close_span,
                open_line: open_start.line,
                close_line: close_start.line,
                first_line,
                first_col_offset,
                has_inner_spans,
                tokens,
                literal: None,
            };
            Ok((name, body.to_string(), map))
        }
        Body::Literal {
            text,
            lit,
            direct_prefix_bytes,
        } => {
            let span = lit.span();
            let stripped = strip_leading_newline(&text);
            let leading_stripped = text.len() - stripped.len();
            let line_delta = usize::from(leading_stripped > 0);
            let open_line = span.start().line;
            let first_line = if open_line > 0 {
                open_line + line_delta
            } else {
                0
            };
            let body = stripped.to_string();
            let literal = direct_prefix_bytes.map(|open_len| LiteralSource {
                lit: lit.clone(),
                prefix_bytes: open_len + leading_stripped,
                body: body.clone(),
            });
            let has_inner_spans = open_line > 0
                && literal
                    .as_ref()
                    .is_some_and(|src| src.lit.subspan(0..1).is_some());
            let map = SourceMap {
                body_span: span,
                open_span: span,
                close_span: span,
                open_line,
                close_line: span.end().line,
                first_line,
                first_col_offset: 0,
                has_inner_spans,
                tokens: Vec::new(),
                literal,
            };
            Ok((name, body, map))
        }
    }
}

/// Текст внутри скобок блока и смещение первой строки тела относительно `{`:
/// `(body, line_delta, inline_col_offset)`.
/// Когда после `{` сразу стоит перевод строки, `line_delta = 1` и `inline_col_offset = 0`,
/// так что `part1:` на следующей физической строке — это строка 1.
fn block_body_with_offset(text: &str) -> Option<(&str, usize, usize)> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let trimmed = inner.trim_start_matches([' ', '\t']);
    let stripped_ws = inner.len() - trimmed.len();
    match trimmed.as_bytes().first() {
        None => Some(("", 0, 1 + stripped_ws)),
        Some(b'\n') => Some((&trimmed[1..], 1, 0)),
        Some(b'\r') if trimmed.starts_with("\r\n") => Some((&trimmed[2..], 1, 0)),
        Some(_) => Some((trimmed.trim_end(), 0, 1 + stripped_ws)),
    }
}

#[cfg(test)]
fn block_body(text: &str) -> Option<&str> {
    block_body_with_offset(text).map(|(body, _, _)| body)
}

/// Убирает начальные пробелы/табы и перевод строки сразу после открывающей кавычки литерала,
/// чтобы строка 1 совпадала с первой строкой кода внутри `r#"..."#` / `"..."`.
fn strip_leading_newline(text: &str) -> &str {
    let after_spaces = text.trim_start_matches([' ', '\t']);
    if let Some(rest) = after_spaces.strip_prefix("\r\n") {
        rest
    } else if let Some(rest) = after_spaces.strip_prefix('\n') {
        rest
    } else {
        text
    }
}

/// Разбирает строковый (`"..."`) или сырой строковый (`r"..."`, `r#"..."#`, …) литерал Rust,
/// возвращая текст и (когда байты тела 1-к-1 совпадают с исходным литералом) длину открывающего префикса.
fn parse_string_literal_with_prefix(raw: &str) -> Option<(String, Option<usize>)> {
    if let Some(rest) = raw.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        let after_open = rest[hashes..].strip_prefix('"')?;
        let closing = format!("\"{}", "#".repeat(hashes));
        let body = after_open.strip_suffix(&closing)?;
        if body.contains(&closing) {
            return None;
        }
        return Some((body.to_string(), Some(hashes + 2)));
    }
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let parsed = parse_quoted_string(inner)?;
    let direct_prefix = (!inner.contains('\\')).then_some(1);
    Some((parsed, direct_prefix))
}

#[cfg(test)]
fn parse_string_literal(raw: &str) -> Option<String> {
    parse_string_literal_with_prefix(raw).map(|(text, _)| text)
}

fn parse_quoted_string(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            return None;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        let esc = chars.next()?;
        match esc {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '0' => out.push('\0'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'x' => {
                let h1 = chars.next()?;
                let h2 = chars.next()?;
                if !h1.is_ascii_hexdigit() || !h2.is_ascii_hexdigit() {
                    return None;
                }
                let val = u8::from_str_radix(&format!("{h1}{h2}"), 16).ok()?;
                if val > 0x7f {
                    return None;
                }
                out.push(val as char);
            }
            'u' => {
                if chars.next()? != '{' {
                    return None;
                }
                let mut hex = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '}' {
                        closed = true;
                        break;
                    }
                    if ch == '_' {
                        if hex.is_empty() {
                            return None;
                        }
                        continue;
                    }
                    if !ch.is_ascii_hexdigit() || hex.len() >= 6 {
                        return None;
                    }
                    hex.push(ch);
                }
                if !closed || hex.is_empty() {
                    return None;
                }
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            '\n' | '\r' => {
                if esc == '\r' && chars.next() != Some('\n') {
                    return None;
                }
                while matches!(chars.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                    chars.next();
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

/// Компилирует программу с заданными параметрами [`CompileOptions`]: лексер, парсер,
/// разрешение локальных модулей, вывод типов, понижение в HIR и генерация Rust.
pub fn compile_with_options(
    name: &str,
    source: &str,
    opts: &CompileOptions,
) -> Result<CompileArtifact, Vec<diag::CompileError>> {
    compile_with_options_and_entry(name, source, opts, None)
}

/// То же, что [`compile_with_options`], с явным путём входного файла `entry_file` для
/// разрешения относительных импортов (`import ./math`, `import ../shared`).
pub fn compile_with_options_and_entry(
    name: &str,
    source: &str,
    opts: &CompileOptions,
    entry_file: Option<&std::path::Path>,
) -> Result<CompileArtifact, Vec<diag::CompileError>> {
    let tokens = lexer::lex_with_profile(source, opts.profile).map_err(|e| vec![e])?;
    let mut program = parser::parse_with_profile(&tokens, opts.profile).map_err(|e| vec![e])?;
    let module_graph =
        module_graph::load_module_graph_with_options(&mut program, opts, entry_file)?;
    let analysis = infer::analyze_with_options(&program, opts, &module_graph)?;
    let hir_prog = hir::lower_program_with_modules(
        &program,
        &module_graph.modules,
        &analysis,
        &analysis.param_modes,
    );
    hir::verify_hir_ffi_and_lifetimes_with_modules(
        &program,
        &module_graph.modules,
        &hir_prog,
        &analysis,
        opts,
    )?;
    let aocmeta = analysis.aocmeta.clone().map(|mut m| {
        m.module_name = name.to_string();
        m.to_json()
    });
    let entry_aoc_file = entry_file
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| {
            if name.is_empty() || name == "main" {
                "main.aoc".to_string()
            } else {
                format!("{name}.aoc")
            }
        });
    let (rust_code, aocmap_json) = codegen::generate_with_options_and_map_with_entry(
        name,
        &program,
        &analysis,
        opts,
        &module_graph.modules,
        "src/main.rs",
        &entry_aoc_file,
    );
    Ok(CompileArtifact {
        needs_aoc_runtime: analysis.needs_aoc_runtime,
        rust_code,
        aocmap: Some(aocmap_json),
        aocmeta,
        tracked_files: module_graph.tracked_files,
    })
}

/// Компилирует программу: лексер, парсер, вывод типов, генерация Rust.
/// Ошибки — с номерами строк внутри блока.
pub fn compile(name: &str, source: &str) -> Result<String, Vec<diag::CompileError>> {
    compile_with_options(name, source, &CompileOptions::aoc_default())
        .map(|artifact| artifact.rust_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(text: &str) -> Result<(String, String), String> {
        extract_source(text.parse::<TokenStream>().unwrap())
    }

    #[test]
    fn source_text_is_unavailable_for_synthetic_group() {
        // синтетическая группа со Span::call_site() (как из macro_rules!) не имеет source_text()
        let synthetic = TokenStream::from_iter([
            TokenTree::Ident(proc_macro2::Ident::new("day01", Span::call_site())),
            TokenTree::Group(proc_macro2::Group::new(
                Delimiter::Brace,
                "x = 1".parse().unwrap(),
            )),
        ]);
        assert_eq!(
            extract_source(synthetic).unwrap_err(),
            SOURCE_TEXT_UNAVAILABLE
        );
    }

    #[test]
    fn body_lines_match_what_the_user_sees() {
        // после скобки сразу перевод строки: первая строка блока — следующая
        assert_eq!(
            block_body("{\n    part1:\n        pass\n}"),
            Some("    part1:\n        pass\n")
        );
        assert_eq!(block_body("{\r\n    pass\r\n}"), Some("    pass\r\n"));
        // всё в одну строку
        assert_eq!(block_body("{ part1: pass }"), Some("part1: pass"));
        // пустой блок
        assert_eq!(block_body("{}"), Some(""));
        assert_eq!(block_body("{ \n}"), Some(""));
        // не блок
        assert_eq!(block_body("(x)"), None);
    }

    #[test]
    fn shape_errors() {
        assert_eq!(
            source("42").unwrap_err(),
            "после aoc! ожидается имя блока: aoc! { day01 { … } }"
        );
        assert_eq!(
            source("day01 (x = 1)").unwrap_err(),
            "после имени day01 ожидается блок в фигурных скобках: aoc! { day01 { … } }"
        );
        assert_eq!(
            source("day01 {} {}").unwrap_err(),
            "внутри aoc! должен быть только один именованный блок"
        );
        assert_eq!(
            source("day01 42").unwrap_err(),
            "после имени day01 ожидается блок в фигурных скобках: aoc! { day01 { … } }"
        );
        assert_eq!(
            source("day01 b\"part1:\"").unwrap_err(),
            "после имени day01 ожидается блок в фигурных скобках: aoc! { day01 { … } }"
        );
        assert_eq!(
            source("day01 r#\"part1:\"# extra").unwrap_err(),
            "внутри aoc! должен быть только один именованный блок"
        );
    }

    #[test]
    fn extract_raw_string_literals_and_comments() {
        let input = "day01 r#\"\n    part1:\n        print(1) // скобка ) и тире —\n\"#";
        let (name, body) = source(input).expect("сырая строка r#\"...\"#");
        assert_eq!(name, "day01");
        assert_eq!(body, "    part1:\n        print(1) // скобка ) и тире —\n");
        assert!(compile(&name, &body).is_ok());

        // Пробелы/табы + CRLF после открывающей кавычки сдвигают строку 1 на следующую строку
        let (name, body) = source("day02 r#\"  \t\r\n    part1:\r\n        pass\r\n\"#").unwrap();
        assert_eq!(name, "day02");
        assert_eq!(body, "    part1:\r\n        pass\r\n");

        // r"..." без решёток
        let (name, body) = source("day03 r\"\npart1:\n    pass // ) — '\n\"").unwrap();
        assert_eq!(name, "day03");
        assert_eq!(body, "part1:\n    pass // ) — '\n");

        // r##"..."## с вложенным `"#` внутри
        let (name, body) =
            source("day04 r##\"\n    part1:\n        print(\"a\" + \"#\") // \"# ) —\n\"##")
                .unwrap();
        assert_eq!(name, "day04");
        assert_eq!(
            body,
            "    part1:\n        print(\"a\" + \"#\") // \"# ) —\n"
        );
        assert!(compile(&name, &body).is_ok());
    }

    #[test]
    fn extract_regular_string_literal_with_escapes() {
        let input = r#"day05 "\n    part1:\n        s = \"a\\tb\"\n        print(s) // \u{2014} \x29 \'\0\n""#;
        let (name, body) = source(input).expect("обычная строка \"...\"");
        assert_eq!(name, "day05");
        assert_eq!(
            body,
            "    part1:\n        s = \"a\\tb\"\n        print(s) // — ) '\0\n"
        );
        assert!(compile(&name, &body).is_ok());

        // Перенос строки через обратный слэш в обычном литерале Rust
        let continued = "day06 \"part1:\\n    \\\n        print(1)\\n\"";
        let (name, body) = source(continued).unwrap();
        assert_eq!(name, "day06");
        assert_eq!(body, "part1:\n    print(1)\n");
        assert!(compile(&name, &body).is_ok());

        // Прямая проверка некорректных литералов
        assert_eq!(parse_string_literal("r#\"abc\"#suffix"), None);
        assert_eq!(parse_string_literal("r#\"abc\"##"), None);
        assert_eq!(parse_string_literal("\"abc\"suffix"), None);
        assert_eq!(parse_string_literal("\"\\x80\""), None);
        assert_eq!(parse_string_literal("\"\\u{_1}\""), None);
    }

    #[test]
    fn raw_string_source_map_resolves_exact_subspan_and_line_offset() {
        let input: TokenStream = "day01 r#\"\n    part1:\n        print(best)\n\"#"
            .parse()
            .unwrap();
        let (name, body, map) = extract_source_with_spans(input).unwrap();
        assert_eq!(name, "day01");
        assert!(body.contains("print(best)"));
        assert!(map.has_inner_spans());
        assert_eq!(map.line_offset(), 1);
        let span = map.span_for(2, Some(15));
        assert_eq!(span.start().line, 3);
        assert_eq!(span.source_text().as_deref(), Some("best"));

        // CRLF (`\r\n`) в raw-строке не должен смещать ни line_offset, ни байтовые границы subspan
        let crlf_input: TokenStream = "day01 r#\"\r\n    part1:\r\n        print(best)\r\n\"#"
            .parse()
            .unwrap();
        let (_, _, crlf_map) = extract_source_with_spans(crlf_input).unwrap();
        assert!(crlf_map.has_inner_spans());
        assert_eq!(crlf_map.line_offset(), 1);
        let crlf_span = crlf_map.span_for(2, Some(15));
        assert_eq!(crlf_span.start().line, 3);
        assert_eq!(crlf_span.source_text().as_deref(), Some("best"));

        // Обычный литерал с экранированием откатывается к body_span
        let escaped: TokenStream = "day02 \"part1:\\n    print(best)\\n\"".parse().unwrap();
        let (_, _, esc_map) = extract_source_with_spans(escaped).unwrap();
        assert!(!esc_map.has_inner_spans());
        assert_eq!(
            esc_map.span_for(2, Some(11)).start(),
            esc_map.body_span().start()
        );
    }

    #[test]
    fn line_offset_works_on_empty_and_comment_only_brace_blocks() {
        let empty: TokenStream = "\n\nday01 {}".parse().unwrap();
        let (_, _, map_empty) = extract_source_with_spans(empty).unwrap();
        assert_eq!(map_empty.line_offset(), 2);

        let comment_only: TokenStream = "\nday01 {\n    // comment\n}".parse().unwrap();
        let (_, _, map_comment) = extract_source_with_spans(comment_only).unwrap();
        assert_eq!(map_comment.line_offset(), 2);
    }

    #[test]
    fn brace_source_map_resolves_exact_token_and_line_spans() {
        let input: TokenStream =
            "day02 {\n    part1:\n        result = colors.sorted(reverse=true, first='r')\n}"
                .parse()
                .unwrap();
        let (name, body, map) = extract_source_with_spans(input).unwrap();
        assert_eq!(name, "day02");
        assert!(map.has_inner_spans());
        let errors = compile(&name, &body).unwrap_err();
        let err = &errors[0];
        let span = map.span_for(err.line, err.col);
        assert_eq!(span.start().line, 3);
        assert_eq!(span.source_text().as_deref(), Some("colors"));
    }

    #[test]
    fn block_body_offset_distinguishes_inline_and_multiline_blocks() {
        assert_eq!(
            block_body_with_offset("{\n    part1:\n}"),
            Some(("    part1:\n", 1, 0))
        );
        assert_eq!(
            block_body_with_offset("{  \t\r\n    part1:\r\n}"),
            Some(("    part1:\r\n", 1, 0))
        );
        assert_eq!(
            block_body_with_offset("{ part1: pass }"),
            Some(("part1: pass", 0, 2))
        );
    }

    #[test]
    fn compile_options_and_compile_with_options_match_default_compile() {
        let opts = CompileOptions::aoc_default();
        assert_eq!(opts.profile, CompileProfile::Aoc);
        assert_eq!(opts.entry_mode, EntryMode::AocBinary);
        assert_eq!(opts.runtime_policy, RuntimePolicy::Exit101);
        assert_eq!(opts.overflow, OverflowPolicy::CargoDefault);
        assert_eq!(opts.crate_kind, CrateKind::Bin);
        assert!(opts.alloc);
        assert!(!opts.forbid_implicit_panics);
        assert!(!opts.fpu_forbid);
        assert!(opts.import_roots.is_empty());
        assert!(opts.target.pointer_width == 32 || opts.target.pointer_width == 64);

        let src = "part1:\n    xs = [1, 2, 3]\n    print(sum(xs))\n";
        let legacy = compile("day01", src).unwrap();
        let artifact = compile_with_options("day01", src, &opts).unwrap();
        assert_eq!(artifact.rust_code, legacy);
        let aocmap_json = artifact
            .aocmap
            .as_deref()
            .expect("aocmap should be emitted");
        assert!(crate::map::AocMap::from_json(aocmap_json).is_ok());
        assert!(artifact.aocmeta.is_some());
        assert!(artifact.tracked_files.is_empty());
    }
}
