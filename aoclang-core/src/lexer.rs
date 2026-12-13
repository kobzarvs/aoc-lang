//! Лексер: текст блока -> токены. Отступы превращаются в токены `Indent` и `Dedent`,
//! поэтому парсеру не нужно знать о пробелах.

use crate::CompileProfile;
use crate::diag::CompileError;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(String),
    Float(String),
    Str(String),
    // Keep source escapes and offsets until the parser knows whether this is
    // an expression, a pattern, a macro argument or a parse/scan template.
    BracedStr { text: String, raw: Box<str> },
    Newline,
    Indent,
    Dedent,
    Eof,
    Kw(&'static str),
    Punct(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
    pub col: u32,
}

/// 21 общее жёсткое ключевое слово во всех профилях.
const KEYWORDS: &[&str] = &[
    "if", "elif", "else", "while", "for", "in", "fn", "return", "break", "continue", "pass",
    "assert", "and", "or", "not", "null", "true", "false", "match", "case", "const",
];

/// 15 ключевых слов модулей и ядра — ТОЛЬКО в `Profile::Core` и `Profile::NoStd`.
/// `own`, `ref`, `target`, `cfg` не являются жёсткими ключевыми словами ни в одном профиле.
pub(crate) const CORE_KEYWORDS: &[&str] = &[
    "import", "pub", "struct", "enum", "impl", "unsafe", "extern", "when", "type", "as", "let",
    "mut", "async", "await", "test",
];

/// Многосимвольные операторы стоят раньше коротких префиксов: `..=` раньше `..` и `.`,
/// `|?>>` раньше `|?>`, `|>>`, `|>` и `|`, `=>` не распадается на `=` и `>`, `->` раньше `-`,
/// `!=` раньше `!`, `<<`/`>>` раньше `<`/`>`, `::` раньше `:`, `?` после `??` и `|?>`.
const PUNCT: &[&str] = &[
    "..=", "..", "??", "<<", ">>", "::", "|?>>", "|?>", "|>>", "|>", "=>", "->", "++", "--", "**",
    "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "+", "-", "*", "/", "%", "<", ">", "=",
    "!", "(", ")", "[", "]", "{", "}", ",", ":", ";", ".", "&", "|", "^", "?", "@",
];

fn is_pipe_punct(p: &str) -> bool {
    matches!(p, "|>" | "|?>" | "|>>" | "|?>>" | "??")
}

fn starts_with_pipe(chars: &[char], pos: usize) -> bool {
    let rest = &chars[pos..];
    ["|?>>", "|?>", "|>>", "|>", "??"].iter().any(|op| {
        rest.len() >= op.len() && op.bytes().enumerate().all(|(k, b)| rest[k] == b as char)
    })
}

fn top(indents: &[u32]) -> u32 {
    *indents.last().expect("стек отступов не пуст")
}

/// Ширина начального отступа; табуляция доводит позицию до кратной четырём (4 колонки).
fn leading_indent(chars: &[char]) -> (u32, usize) {
    let (mut width, mut i) = (0u32, 0usize);
    while i < chars.len() {
        match chars[i] {
            ' ' => width += 1,
            '\t' => width += 4 - width % 4,
            _ => break,
        }
        i += 1;
    }
    (width, i)
}

/// Начало строчного комментария `//`.
fn is_comment(chars: &[char], pos: usize) -> bool {
    chars.get(pos) == Some(&'/') && chars.get(pos + 1) == Some(&'/')
}

/// Отступ первой содержательной строки (не пустой и не из одних комментариев).
fn base_indent(source: &str) -> u32 {
    for (index, raw) in source.split('\n').enumerate() {
        let raw = raw.trim_end_matches('\r');
        let chars: Vec<char> = raw.chars().collect();
        let offset = usize::from(index == 0 && chars.first() == Some(&'\u{feff}'));
        let (width, rel_start) = leading_indent(&chars[offset..]);
        let start = offset + rel_start;
        let blank = chars[start..].iter().all(|c| c.is_whitespace());
        if !blank && !is_comment(&chars, start) {
            return width;
        }
    }
    0
}

pub(crate) const MAX_NESTING: usize = 32;

enum GroupKind {
    Bracket(char),
    DoBrace {
        saved_indents: Vec<u32>,
        saved_last_line: u32,
        base_set: bool,
    },
}

fn matching_close(open: char) -> &'static str {
    match open {
        '(' => ")",
        '[' => "]",
        '{' => "}",
        _ => "",
    }
}

struct LexState {
    indents: Vec<u32>,
    last_line: u32,
    groups: Vec<(GroupKind, u32)>,
}

impl LexState {
    fn in_do_brace(&self) -> bool {
        matches!(self.groups.last(), Some((GroupKind::DoBrace { .. }, _)))
    }

    fn in_stmt_mode(&self) -> bool {
        self.groups.is_empty() || self.in_do_brace()
    }
}

fn is_do_open(out: &[Token]) -> bool {
    let mut idx = out.len();
    while idx > 0 && out[idx - 1].tok == Tok::Newline {
        idx -= 1;
    }
    if idx == 0 {
        return false;
    }
    if idx >= 2 && out[idx - 2].tok == Tok::Punct(".") {
        return false;
    }
    matches!(&out[idx - 1].tok, Tok::Ident(w) if w == "do")
        || matches!(&out[idx - 1].tok, Tok::Kw("unsafe" | "async"))
        || (idx >= 2
            && matches!(&out[idx - 2].tok, Tok::Kw("async"))
            && matches!(&out[idx - 1].tok, Tok::Ident(w) if w == "move"))
}

pub fn lex(source: &str) -> Result<Vec<Token>, CompileError> {
    lex_with_profile(source, CompileProfile::Aoc)
}

pub fn lex_with_profile(source: &str, profile: CompileProfile) -> Result<Vec<Token>, CompileError> {
    let prepared = crate::directives::prepare(source, crate::directives::Language::Aoc)?;
    let source = prepared.source.as_ref();
    let mut out: Vec<Token> = Vec::new();
    // блок обычно записан с отступом внутри вызова aoc!: отступ первой строки считается нулевым
    let base = base_indent(source);
    let mut state = LexState {
        indents: vec![0],
        last_line: 0,
        groups: Vec::new(),
    };
    for (index, raw) in source.split('\n').enumerate() {
        let line = index as u32 + 1;
        let raw = raw.trim_end_matches('\r');
        let chars: Vec<char> = raw.chars().collect();
        let offset = usize::from(index == 0 && chars.first() == Some(&'\u{feff}'));
        let (width, rel_start) = leading_indent(&chars[offset..]);
        let start = offset + rel_start;
        let rest_blank = chars[start..].iter().all(|c| c.is_whitespace());
        if rest_blank || is_comment(&chars, start) {
            continue; // пустые строки и комментарии не влияют на отступы
        }
        if state.groups.is_empty() {
            let indent = width.checked_sub(base).ok_or_else(|| {
                CompileError::new(line, "отступ не совпадает ни с одним из открытых блоков")
            })?;
            emit_line_indent(&mut state, &mut out, &chars, start, line, indent)?;
        } else if matches!(state.groups.last(), Some((GroupKind::DoBrace { .. }, _)))
            && chars.get(start) != Some(&'}')
        {
            let needs_base = matches!(
                state.groups.last(),
                Some((
                    GroupKind::DoBrace {
                        base_set: false,
                        ..
                    },
                    _
                ))
            );
            if needs_base {
                if let Some((GroupKind::DoBrace { base_set, .. }, _)) = state.groups.last_mut() {
                    *base_set = true;
                }
                state.indents = vec![width];
                state.last_line = line;
            } else {
                emit_line_indent(&mut state, &mut out, &chars, start, line, width)?;
            }
        }
        lex_line(&chars, start, width, line, profile, &mut out, &mut state)?;
    }
    if let Some((_, open_line)) = state.groups.first() {
        return Err(CompileError::new(*open_line, "не закрыта скобка"));
    }
    if state.last_line > 0 {
        out.push(Token {
            tok: Tok::Newline,
            line: state.last_line,
            col: 1,
        });
    }
    for _ in 1..state.indents.len() {
        out.push(Token {
            tok: Tok::Dedent,
            line: state.last_line,
            col: 1,
        });
    }
    out.push(Token {
        tok: Tok::Eof,
        line: state.last_line + 1,
        col: 1,
    });
    Ok(out)
}

fn emit_line_indent(
    state: &mut LexState,
    out: &mut Vec<Token>,
    chars: &[char],
    start: usize,
    line: u32,
    indent: u32,
) -> Result<(), CompileError> {
    let trailing_pipe = matches!(
        out.last(),
        Some(Token { tok: Tok::Punct(p), .. }) if is_pipe_punct(p)
    );
    let leading_pipe = state.last_line > 0
        && starts_with_pipe(chars, start)
        && !matches!(
            out.last(),
            Some(Token {
                tok: Tok::Punct(":"),
                ..
            })
        );
    if trailing_pipe || leading_pipe {
        if indent < top(&state.indents) {
            return Err(CompileError::new(
                line,
                "отступ продолжения конвейера меньше отступа текущего блока",
            ));
        }
        state.last_line = line;
    } else {
        if state.last_line > 0
            && !matches!(
                out.last().map(|t| &t.tok),
                Some(Tok::Newline | Tok::Punct(";"))
            )
        {
            out.push(Token {
                tok: Tok::Newline,
                line: state.last_line,
                col: 1,
            });
        }
        state.last_line = line;
        if indent > top(&state.indents) {
            state.indents.push(indent);
            out.push(Token {
                tok: Tok::Indent,
                line,
                col: 1,
            });
        } else {
            while state.indents.len() > 1 && indent < top(&state.indents) {
                state.indents.pop();
                out.push(Token {
                    tok: Tok::Dedent,
                    line,
                    col: 1,
                });
            }
            if indent != top(&state.indents) {
                return Err(CompileError::new(
                    line,
                    "отступ не совпадает ни с одним из открытых блоков",
                ));
            }
        }
    }
    Ok(())
}

fn lex_line(
    chars: &[char],
    start: usize,
    line_width: u32,
    line: u32,
    profile: CompileProfile,
    out: &mut Vec<Token>,
    state: &mut LexState,
) -> Result<(), CompileError> {
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        let col = i as u32 + 1;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if is_comment(chars, i) {
            break;
        }
        if c != '}'
            && matches!(
                state.groups.last(),
                Some((
                    GroupKind::DoBrace {
                        base_set: false,
                        ..
                    },
                    _
                ))
            )
        {
            if let Some((GroupKind::DoBrace { base_set, .. }, _)) = state.groups.last_mut() {
                *base_set = true;
            }
            state.indents = vec![line_width];
            state.last_line = line;
        }
        let (tok, next) = if c == '"' || c == '\'' {
            let (text, next) = lex_string(chars, i, line)?;
            let tok = if c == '"' && (text.contains('{') || text.contains("}}")) {
                Tok::BracedStr {
                    raw: chars[i + 1..next - 1]
                        .iter()
                        .collect::<String>()
                        .into_boxed_str(),
                    text,
                }
            } else {
                Tok::Str(text)
            };
            (tok, next)
        } else if c.is_ascii_digit() {
            let (is_float, text, next) = lex_number(chars, i);
            (
                if is_float {
                    Tok::Float(text)
                } else {
                    Tok::Int(text)
                },
                next,
            )
        } else if c.is_ascii_alphabetic() || c == '_' {
            let next = i
                + 1
                + chars[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .count();
            let word: String = chars[i..next].iter().collect();
            let after_dot = out.last().is_some_and(|t| t.tok == Tok::Punct("."));
            let found = KEYWORDS.iter().find(|k| **k == word).or_else(|| {
                if !after_dot && matches!(profile, CompileProfile::Core | CompileProfile::NoStd) {
                    CORE_KEYWORDS.iter().find(|k| **k == word)
                } else {
                    None
                }
            });
            (
                match found {
                    Some(k) => Tok::Kw(k),
                    None => Tok::Ident(word),
                },
                next,
            )
        } else {
            let rest = &chars[i..];
            let found = PUNCT.iter().copied().find(|p| {
                rest.len() >= p.len() && p.bytes().enumerate().all(|(k, b)| rest[k] == b as char)
            });
            let punct = found.ok_or_else(|| {
                CompileError::with_col(line, col, format!("неизвестный символ {c:?}"))
            })?;
            match punct {
                "(" | "[" | "{" => {
                    if state.groups.len() >= MAX_NESTING {
                        return Err(CompileError::with_col(
                            line,
                            col,
                            "слишком глубокая вложенность скобок",
                        ));
                    }
                    if punct == "{" && is_do_open(out) {
                        let saved_indents = std::mem::take(&mut state.indents);
                        let saved_last_line = state.last_line;
                        state.last_line = 0;
                        state.groups.push((
                            GroupKind::DoBrace {
                                saved_indents,
                                saved_last_line,
                                base_set: false,
                            },
                            line,
                        ));
                    } else {
                        state
                            .groups
                            .push((GroupKind::Bracket(punct.chars().next().unwrap()), line));
                    }
                }
                "}" => {
                    let Some((kind, _)) = state.groups.pop() else {
                        return Err(CompileError::with_col(
                            line,
                            col,
                            "лишняя закрывающая скобка",
                        ));
                    };
                    match kind {
                        GroupKind::Bracket('{') => {}
                        GroupKind::Bracket(open) => {
                            return Err(CompileError::with_col(
                                line,
                                col,
                                format!(
                                    "несовпадающая закрывающая скобка: ожидалась «{}», а найдена «}}»",
                                    matching_close(open)
                                ),
                            ));
                        }
                        GroupKind::DoBrace {
                            saved_indents,
                            saved_last_line,
                            ..
                        } => {
                            if state.indents.len() > 1
                                || (state.last_line > 0 && state.last_line != line)
                            {
                                if !matches!(
                                    out.last().map(|t| &t.tok),
                                    Some(Tok::Punct("{") | Tok::Punct(";") | Tok::Newline)
                                ) {
                                    out.push(Token {
                                        tok: Tok::Newline,
                                        line: state.last_line,
                                        col: 1,
                                    });
                                }
                                for _ in 1..state.indents.len() {
                                    out.push(Token {
                                        tok: Tok::Dedent,
                                        line,
                                        col,
                                    });
                                }
                            }
                            state.indents = saved_indents;
                            state.last_line = if state.in_stmt_mode() {
                                line
                            } else {
                                saved_last_line
                            };
                        }
                    }
                }
                ")" | "]" => {
                    if state.in_do_brace() {
                        return Err(CompileError::with_col(
                            line,
                            col,
                            "ожидалась «}» для закрытия блока «do {»",
                        ));
                    }
                    let Some((kind, _)) = state.groups.pop() else {
                        return Err(CompileError::with_col(
                            line,
                            col,
                            "лишняя закрывающая скобка",
                        ));
                    };
                    match kind {
                        GroupKind::Bracket(open) if matching_close(open) == punct => {}
                        GroupKind::Bracket(open) => {
                            return Err(CompileError::with_col(
                                line,
                                col,
                                format!(
                                    "несовпадающая закрывающая скобка: ожидалась «{}», а найдена «{punct}»",
                                    matching_close(open)
                                ),
                            ));
                        }
                        GroupKind::DoBrace { .. } => unreachable!("handled by in_do_brace"),
                    }
                }
                _ => {}
            }
            (Tok::Punct(punct), i + punct.len())
        };
        out.push(Token { tok, line, col });
        i = next;
    }
    Ok(())
}

/// Число: `42`, `1_000`, `3.14`, `2e9`, `1.5e-3`.
/// Точка относится к числу, только когда за ней идёт цифра: `xs[1:2]`, `m[1].f()`, `0..10` и `0..=10`
/// разбираются верно.
fn lex_number(chars: &[char], start: usize) -> (bool, String, usize) {
    let mut i = start;
    let mut is_float = false;
    let digits = |i: usize| i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_');
    while digits(i) {
        i += 1;
    }
    if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
        is_float = true;
        i += 1;
        while digits(i) {
            i += 1;
        }
    }
    if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
        let mut j = i + 1;
        if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
            j += 1;
        }
        if j < chars.len() && chars[j].is_ascii_digit() {
            is_float = true;
            i = j;
            while digits(i) {
                i += 1;
            }
        }
    }
    (is_float, chars[start..i].iter().collect(), i)
}

/// Строка в двойных или одинарных кавычках с escapes: `\n \t \r \0 \\ \" \' \xHH`.
fn lex_string(chars: &[char], start: usize, line: u32) -> Result<(String, usize), CompileError> {
    let quote = chars[start];
    let mut i = start + 1;
    let mut text = String::new();
    while i < chars.len() {
        let c = chars[i];
        if c == quote {
            return Ok((text, i + 1));
        }
        if c != '\\' {
            text.push(c);
            i += 1;
            continue;
        }
        let (decoded, len) = lex_escape(chars, i, line)?;
        text.push(decoded);
        i += len;
    }
    Err(CompileError::new(line, "незакрытая строка"))
}

pub(crate) fn lex_escape(
    chars: &[char],
    i: usize,
    line: u32,
) -> Result<(char, usize), CompileError> {
    let esc = *chars
        .get(i + 1)
        .ok_or_else(|| CompileError::new(line, "незакрытая строка"))?;
    Ok(match esc {
        'n' => ('\n', 2),
        't' => ('\t', 2),
        'r' => ('\r', 2),
        '0' => ('\0', 2),
        '\\' => ('\\', 2),
        '"' => ('"', 2),
        '\'' => ('\'', 2),
        'x' => {
            let slice = chars.get(i + 2..i + 4).ok_or_else(|| {
                CompileError::new(line, "после \\x ожидались две шестнадцатеричные цифры")
            })?;
            if !slice.iter().all(char::is_ascii_hexdigit) {
                return Err(CompileError::new(
                    line,
                    "после \\x ожидались две шестнадцатеричные цифры",
                ));
            }
            let hex: String = slice.iter().collect();
            let value = u32::from_str_radix(&hex, 16).map_err(|_| {
                CompileError::new(line, "после \\x ожидались две шестнадцатеричные цифры")
            })?;
            (
                char::from_u32(value)
                    .ok_or_else(|| CompileError::new(line, "недопустимый код символа в \\x"))?,
                4,
            )
        }
        other => {
            return Err(CompileError::new(
                line,
                format!("неизвестная escape-последовательность \\{other}"),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Только виды токенов: позиции проверяются отдельными тестами.
    fn kinds(source: &str) -> Vec<Tok> {
        lex(source)
            .expect("лексика без ошибок")
            .into_iter()
            .map(|t| t.tok)
            .collect()
    }

    fn err(source: &str) -> CompileError {
        lex(source).expect_err("ожидалась ошибка лексики")
    }

    #[test]
    fn sections_and_indentation() {
        let toks =
            kinds("part1:\n    x = 1\n    if x > 0:\n        x = 2\n    y = 3\npart2:\n    pass\n");
        assert_eq!(
            toks,
            vec![
                Tok::Ident("part1".into()),
                Tok::Punct(":"),
                Tok::Newline,
                Tok::Indent,
                Tok::Ident("x".into()),
                Tok::Punct("="),
                Tok::Int("1".into()),
                Tok::Newline,
                Tok::Kw("if"),
                Tok::Ident("x".into()),
                Tok::Punct(">"),
                Tok::Int("0".into()),
                Tok::Punct(":"),
                Tok::Newline,
                Tok::Indent,
                Tok::Ident("x".into()),
                Tok::Punct("="),
                Tok::Int("2".into()),
                Tok::Newline,
                Tok::Dedent,
                Tok::Ident("y".into()),
                Tok::Punct("="),
                Tok::Int("3".into()),
                Tok::Newline,
                Tok::Dedent,
                Tok::Ident("part2".into()),
                Tok::Punct(":"),
                Tok::Newline,
                Tok::Indent,
                Tok::Kw("pass"),
                Tok::Newline,
                Tok::Dedent,
                Tok::Eof,
            ]
        );
    }

    #[test]
    fn positions_are_one_based() {
        let toks = lex("x = 1\n  y = \"ab\"\n").unwrap();
        let y = toks
            .iter()
            .find(|t| t.tok == Tok::Ident("y".into()))
            .unwrap();
        assert_eq!((y.line, y.col), (2, 3));
        let s = toks
            .iter()
            .find(|t| t.tok == Tok::Str("ab".into()))
            .unwrap();
        assert_eq!((s.line, s.col), (2, 7));
    }

    #[test]
    fn blank_and_comment_lines_are_ignored() {
        let toks = kinds("\n// комментарий\nx = 1   // хвост\n\ny = 2\n");
        // x = 1, перевод строки, y = 2, перевод строки, конец: 9 токенов
        assert_eq!(toks.len(), 9, "{toks:?}");
        // деление, /= и «//» внутри строки по-прежнему разбираются корректно
        assert_eq!(
            kinds("a = 10 / 2 // comment\na /= 5\ns = \"https://example.com\"\n"),
            vec![
                Tok::Ident("a".into()),
                Tok::Punct("="),
                Tok::Int("10".into()),
                Tok::Punct("/"),
                Tok::Int("2".into()),
                Tok::Newline,
                Tok::Ident("a".into()),
                Tok::Punct("/="),
                Tok::Int("5".into()),
                Tok::Newline,
                Tok::Ident("s".into()),
                Tok::Punct("="),
                Tok::Str("https://example.com".into()),
                Tok::Newline,
                Tok::Eof,
            ]
        );
        // `#` вне строки больше не комментарий
        assert_eq!(err("x = 1 # old\n").message, "неизвестный символ '#'");
    }

    #[test]
    fn a_block_written_with_indent_reads_the_same() {
        let flat = kinds("part1:\n    x = 1\n    if x > 0:\n        x = 2\npart2:\n    pass\n");
        let indented = kinds(
            "    part1:\n        x = 1\n        if x > 0:\n            x = 2\n    part2:\n        pass\n    ",
        );
        assert_eq!(indented, flat);
    }

    #[test]
    fn windows_line_endings_are_ignored() {
        let toks = lex("part1:\r\n    x = 1\r\n").unwrap();
        assert_eq!(toks.iter().filter(|t| t.tok == Tok::Newline).count(), 2);
    }

    #[test]
    fn non_ascii_outside_strings_and_comments_is_an_error() {
        assert_eq!(
            err("part1:\n    сумма = 1\n").message,
            "неизвестный символ 'с'"
        );
    }

    #[test]
    fn brackets_continue_the_line() {
        let toks = kinds("x = f(1,\n      2) + [3,\n 4][0]\n");
        assert!(!toks.contains(&Tok::Indent));
        assert_eq!(toks.iter().filter(|t| *t == &Tok::Newline).count(), 1);
    }

    #[test]
    fn operators_need_no_spaces() {
        assert_eq!(
            kinds("a -- b\n")[..5],
            [
                Tok::Ident("a".into()),
                Tok::Punct("--"),
                Tok::Ident("b".into()),
                Tok::Newline,
                Tok::Eof
            ][..]
        );
        assert_eq!(
            kinds("a - -b\n")[..6],
            [
                Tok::Ident("a".into()),
                Tok::Punct("-"),
                Tok::Punct("-"),
                Tok::Ident("b".into()),
                Tok::Newline,
                Tok::Eof
            ][..]
        );
        assert_eq!(kinds("x => x + 1\n")[1], Tok::Punct("=>"));
        assert_eq!(kinds("x >= 1\n")[1], Tok::Punct(">="));
    }

    #[test]
    fn numbers_and_strings() {
        assert_eq!(
            kinds("1_000 3.14 2e9 1.5e-3 42\n")[..5],
            [
                Tok::Int("1_000".into()),
                Tok::Float("3.14".into()),
                Tok::Float("2e9".into()),
                Tok::Float("1.5e-3".into()),
                Tok::Int("42".into()),
            ]
        );
        assert_eq!(
            kinds("\"a\\n\\x41b\" 'c\\'d'\n")[..2],
            [Tok::Str("a\nAb".into()), Tok::Str("c'd".into()),]
        );
    }

    #[test]
    fn tab_counts_four_columns() {
        let toks = lex("if x:\n\ty = 1\n    z = 2\nelse:\n\t\tw = 3\n        q = 4\n").unwrap();
        assert_eq!(toks.iter().filter(|t| t.tok == Tok::Indent).count(), 2);
        assert_eq!(toks.iter().filter(|t| t.tok == Tok::Dedent).count(), 2);
        // рассогласование: 2 пробела против 1 табуляции (4 колонки)
        assert_eq!(
            err("if x:\n\ty = 1\n  z = 2\n").message,
            "отступ не совпадает ни с одним из открытых блоков"
        );
    }

    #[test]
    fn errors() {
        assert_eq!(err("x = \"abc\n").message, "незакрытая строка");
        assert_eq!(
            err("x = \"a\\q\"\n").message,
            "неизвестная escape-последовательность \\q"
        );
        // отступ 2 меньше открытого блока 4, но больше нулевого: ни с одним блоком не совпадает
        assert_eq!(err("if x:\n    y = 1\n  z = 2\n").line, 3);
        assert_eq!(
            err("if x:\n    y = 1\n  z = 2\n").message,
            "отступ не совпадает ни с одним из открытых блоков"
        );
        assert_eq!(err("x = 1 ~ 2\n").message, "неизвестный символ '~'");
        assert_eq!(err("x = (1 + 2\n").message, "не закрыта скобка");
        assert_eq!(err("x = 1)\n").message, "лишняя закрывающая скобка");
    }

    #[test]
    fn indent_less_than_base_is_rejected_except_blanks_and_comments() {
        // содержательная строка с отступом меньше базового (2 < 4 и 0 < 4) — ошибка
        let e1 = err("    part1:\n        x = 1\n  part2:\n        pass\n");
        assert_eq!(e1.line, 3);
        assert_eq!(
            e1.message,
            "отступ не совпадает ни с одним из открытых блоков"
        );

        let e2 = err("    part1:\n        x = 1\npart2:\n    pass\n");
        assert_eq!(e2.line, 3);
        assert_eq!(
            e2.message,
            "отступ не совпадает ни с одним из открытых блоков"
        );

        // пустые строки, комментарии на колонке 0 и продолжение внутри скобок допускаются
        let ok = lex(
            "    part1:\n\n// комментарий без отступа\n  // комментарий с меньшим отступом\n        x = (1 +\n2)\n    part2:\n        pass\n",
        );
        assert!(ok.is_ok(), "{ok:?}");
    }

    #[test]
    fn match_case_and_new_punct_tokens() {
        assert_eq!(
            kinds("match x:\n    case 0..10: a = b ?? c!\n    case 0..=10: d = 1 << 2 >> 1\n"),
            vec![
                Tok::Kw("match"),
                Tok::Ident("x".into()),
                Tok::Punct(":"),
                Tok::Newline,
                Tok::Indent,
                Tok::Kw("case"),
                Tok::Int("0".into()),
                Tok::Punct(".."),
                Tok::Int("10".into()),
                Tok::Punct(":"),
                Tok::Ident("a".into()),
                Tok::Punct("="),
                Tok::Ident("b".into()),
                Tok::Punct("??"),
                Tok::Ident("c".into()),
                Tok::Punct("!"),
                Tok::Newline,
                Tok::Kw("case"),
                Tok::Int("0".into()),
                Tok::Punct("..="),
                Tok::Int("10".into()),
                Tok::Punct(":"),
                Tok::Ident("d".into()),
                Tok::Punct("="),
                Tok::Int("1".into()),
                Tok::Punct("<<"),
                Tok::Int("2".into()),
                Tok::Punct(">>"),
                Tok::Int("1".into()),
                Tok::Newline,
                Tok::Dedent,
                Tok::Eof,
            ]
        );
        assert_eq!(
            kinds("0..10 0..=10 1.5..2.5 x! != y x!=y a; b\n")[..17],
            [
                Tok::Int("0".into()),
                Tok::Punct(".."),
                Tok::Int("10".into()),
                Tok::Int("0".into()),
                Tok::Punct("..="),
                Tok::Int("10".into()),
                Tok::Float("1.5".into()),
                Tok::Punct(".."),
                Tok::Float("2.5".into()),
                Tok::Ident("x".into()),
                Tok::Punct("!"),
                Tok::Punct("!="),
                Tok::Ident("y".into()),
                Tok::Ident("x".into()),
                Tok::Punct("!="),
                Tok::Ident("y".into()),
                Tok::Ident("a".into()),
            ]
        );
        assert_eq!(
            kinds("a; b\n")[..3],
            [
                Tok::Ident("a".into()),
                Tok::Punct(";"),
                Tok::Ident("b".into()),
            ]
        );
        assert_eq!(
            kinds("a<<1>>2 a<=b a>=b a<b a>b\n")[..17],
            [
                Tok::Ident("a".into()),
                Tok::Punct("<<"),
                Tok::Int("1".into()),
                Tok::Punct(">>"),
                Tok::Int("2".into()),
                Tok::Ident("a".into()),
                Tok::Punct("<="),
                Tok::Ident("b".into()),
                Tok::Ident("a".into()),
                Tok::Punct(">="),
                Tok::Ident("b".into()),
                Tok::Ident("a".into()),
                Tok::Punct("<"),
                Tok::Ident("b".into()),
                Tok::Ident("a".into()),
                Tok::Punct(">"),
                Tok::Ident("b".into()),
            ]
        );
        assert_eq!(err("x = a ~ b\n").message, "неизвестный символ '~'");
    }

    #[test]
    fn pipe_tokens_it_keyword_and_multiline_continuation() {
        assert_eq!(
            kinds("a|>b|?>c|>>d|?>>it\n"),
            vec![
                Tok::Ident("a".into()),
                Tok::Punct("|>"),
                Tok::Ident("b".into()),
                Tok::Punct("|?>"),
                Tok::Ident("c".into()),
                Tok::Punct("|>>"),
                Tok::Ident("d".into()),
                Tok::Punct("|?>>"),
                Tok::Ident("it".into()),
                Tok::Newline,
                Tok::Eof,
            ]
        );
        // Многострочное продолжение ведущим и висящим оператором конвейера (с пустыми строками и //)
        let leading = kinds(
            "part1:\n    x = input()\n\n        // шаг 1\n        |> blocks\n        |>> nums\n        |?>> parse(\"{int}\")\n    print(x)\n",
        );
        assert!(leading.contains(&Tok::Punct("|>")));
        assert!(leading.contains(&Tok::Punct("|>>")));
        assert!(leading.contains(&Tok::Punct("|?>>")));
        // Между input() и |> не должно быть Newline/Indent
        let pos_pipe = leading.iter().position(|t| *t == Tok::Punct("|>")).unwrap();
        assert_eq!(leading[pos_pipe - 1], Tok::Punct(")"));

        let trailing = kinds(
            "part1:\n    x = a |>\n\n        // комментарий\n        b |?>\n        c\n    print(x)\n",
        );
        let pos_b = trailing
            .iter()
            .position(|t| *t == Tok::Ident("b".into()))
            .unwrap();
        assert_eq!(trailing[pos_b - 1], Tok::Punct("|>"));
        let pos_c = trailing
            .iter()
            .position(|t| *t == Tok::Ident("c".into()))
            .unwrap();
        assert_eq!(trailing[pos_c - 1], Tok::Punct("|?>"));

        // Отступ продолжения конвейера меньше текущего блока -> ошибка
        let bad = err("part1:\n    if true:\n        x = a\n    |> b\n");
        assert_eq!(bad.line, 4);
        assert_eq!(
            bad.message,
            "отступ продолжения конвейера меньше отступа текущего блока"
        );
    }

    #[test]
    fn axis_constant_keywords() {
        assert_eq!(
            kinds("X Y Z x y z X1 XY\n"),
            vec![
                Tok::Ident("X".into()),
                Tok::Ident("Y".into()),
                Tok::Ident("Z".into()),
                Tok::Ident("x".into()),
                Tok::Ident("y".into()),
                Tok::Ident("z".into()),
                Tok::Ident("X1".into()),
                Tok::Ident("XY".into()),
                Tok::Newline,
                Tok::Eof,
            ]
        );
    }

    #[test]
    fn profile_keyword_separation_and_dot_fields() {
        // В Profile::Aoc 15 core-слов + common/part1/part2/target/own/ref/cfg — идентификаторы.
        let aoc_toks: Vec<Tok> = lex_with_profile(
            "import pub type let mut test target own ref cfg common part1 part2\n",
            CompileProfile::Aoc,
        )
        .unwrap()
        .into_iter()
        .map(|t| t.tok)
        .collect();
        assert!(aoc_toks[..13].iter().all(|t| matches!(t, Tok::Ident(_))));

        // В Profile::Core 15 core-слов становятся Kw (кроме позиции после `.`),
        // а target/own/ref/cfg/common/part1/part2 остаются Ident.
        let core_toks: Vec<Tok> = lex_with_profile(
            "import pub struct enum impl unsafe extern when type as let mut async await test obj.type obj.test target own ref cfg common part1 part2\n",
            CompileProfile::Core,
        )
        .unwrap()
        .into_iter()
        .map(|t| t.tok)
        .collect();
        for (i, tok) in core_toks.iter().enumerate().take(15) {
            assert!(matches!(tok, Tok::Kw(_)), "expected Kw at {i}, got {tok:?}");
        }
        assert_eq!(core_toks[16], Tok::Punct("."));
        assert_eq!(core_toks[17], Tok::Ident("type".into()));
        assert_eq!(core_toks[19], Tok::Punct("."));
        assert_eq!(core_toks[20], Tok::Ident("test".into()));
        for (i, tok) in core_toks.iter().enumerate().take(28).skip(21) {
            assert!(
                matches!(tok, Tok::Ident(_)),
                "expected Ident at {i}, got {tok:?}"
            );
        }
    }

    #[test]
    fn phase2_arrow_try_and_attr_tokens() {
        let toks: Vec<_> = lex_with_profile(
            "@repr(C)\nfn f(x: u8) -> Result<u8, str>:\n    return (x ?? 0)?\n",
            CompileProfile::Core,
        )
        .unwrap()
        .into_iter()
        .map(|t| t.tok)
        .collect();
        assert!(toks.contains(&Tok::Punct("@")));
        assert!(toks.contains(&Tok::Punct("->")));
        assert!(toks.contains(&Tok::Punct("??")));
        assert!(toks.contains(&Tok::Punct("?")));
    }

    #[test]
    fn utf8_bom_leading_skipped_with_exact_cols_and_midfile_rejected() {
        // Обычный файл с ведущим BOM: колонка первого токена строки 1 = 2 (после '\u{feff}'),
        // отступ игнорирует BOM, строка 2 начинается с колонки 1/5.
        let toks = lex("\u{feff}part1:\n    print(1)\n").expect("leading BOM allowed");
        assert_eq!(toks[0].tok, Tok::Ident("part1".into()));
        assert_eq!(toks[0].line, 1);
        assert_eq!(toks[0].col, 2);
        let print_tok = toks
            .iter()
            .find(|t| t.tok == Tok::Ident("print".into()))
            .expect("print token");
        assert_eq!(print_tok.line, 2);
        assert_eq!(print_tok.col, 5);

        // Ведущий BOM + общий отступ блока (как внутри aoc!).
        let indented = lex("\u{feff}    part1:\n        print(1)\n").expect("indented BOM");
        assert_eq!(indented[0].tok, Tok::Ident("part1".into()));
        assert_eq!(indented[0].col, 6);

        // BOM на пустой строке 1 и перед комментарием.
        let blank_line = lex("\u{feff}\npart1:\n    pass\n").expect("BOM blank line 1");
        assert_eq!(blank_line[0].tok, Tok::Ident("part1".into()));
        assert_eq!(blank_line[0].line, 2);
        assert_eq!(blank_line[0].col, 1);

        let comment_line = lex("\u{feff}// hi\npart1:\n    pass\n").expect("BOM comment line 1");
        assert_eq!(comment_line[0].tok, Tok::Ident("part1".into()));
        assert_eq!(comment_line[0].line, 2);

        let bom_only = lex("\u{feff}").expect("BOM-only file");
        assert_eq!(bom_only.len(), 1);
        assert_eq!(bom_only[0].tok, Tok::Eof);

        // Двойной BOM и BOM в середине файла по-прежнему отвергаются.
        assert!(lex("\u{feff}\u{feff}part1:\n    pass\n").is_err());
        assert!(lex("part1:\n    \u{feff}print(1)\n").is_err());
    }
}
