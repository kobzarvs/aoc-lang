//! Разбор шаблонов текста на этапе компиляции для `s.parse("...")`, `s.scan("...")`,
//! `s.matches("...")` и шаблона `parse("...", pat)` в `match`.

use crate::diag::CompileError;

/// Вид заполнителя в шаблоне разбора текста.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placeholder {
    Int,
    UInt,
    Float,
    Ident,
    Word,
    Char,
    Rest,
    Ws,
    Skip,
}

impl Placeholder {
    /// Возвращает `true`, если заполнитель захватывает значение (все кроме `{ws}` и `{_}`).
    pub fn is_capture(self) -> bool {
        !matches!(self, Self::Ws | Self::Skip)
    }

    /// Имя заполнителя в тексте шаблона.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::UInt => "uint",
            Self::Float => "float",
            Self::Ident => "ident",
            Self::Word => "word",
            Self::Char => "char",
            Self::Rest => "rest",
            Self::Ws => "ws",
            Self::Skip => "_",
        }
    }
}

/// Элемент разобранного шаблона текста: буквальный фрагмент или заполнитель.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplatePart {
    Lit(String),
    Slot(Placeholder),
}

/// Разбирает строку шаблона вида `"Button A: X+{int}, Y+{int}"`.
///
/// - `{{` и `}}` дают буквальные `{` и `}`.
/// - Допустимые заполнители: `{int}`, `{uint}`, `{float}`, `{ident}`, `{word}`, `{char}`,
///   `{rest}`, `{ws}`, `{_}`.
/// - После `{rest}` и `{_}` обязан идти буквальный разделитель или конец шаблона.
pub fn parse_template(raw: &str, line: u32) -> Result<Vec<TemplatePart>, CompileError> {
    let mut parts: Vec<TemplatePart> = Vec::new();
    let mut lit = String::new();
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    lit.push('{');
                    continue;
                }
                if !lit.is_empty() {
                    parts.push(TemplatePart::Lit(std::mem::take(&mut lit)));
                }
                let mut name = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '}' {
                        closed = true;
                        break;
                    }
                    if ch == '{' {
                        return Err(CompileError::new(
                            line,
                            "незакрытая «{» в шаблоне разбора (для буквальной скобки пишите «{{»)",
                        ));
                    }
                    name.push(ch);
                }
                if !closed {
                    return Err(CompileError::new(
                        line,
                        "незакрытая «{» в шаблоне разбора (для буквальной скобки пишите «{{»)",
                    ));
                }
                let slot = match name.as_str() {
                    "int" => Placeholder::Int,
                    "uint" => Placeholder::UInt,
                    "float" => Placeholder::Float,
                    "ident" => Placeholder::Ident,
                    "word" => Placeholder::Word,
                    "char" => Placeholder::Char,
                    "rest" => Placeholder::Rest,
                    "ws" => Placeholder::Ws,
                    "_" => Placeholder::Skip,
                    "" => {
                        return Err(CompileError::new(
                            line,
                            "пустое поле «{}» в шаблоне разбора (допустимы: int, uint, float, ident, word, char, rest, ws, _)",
                        ));
                    }
                    other => {
                        return Err(CompileError::new(
                            line,
                            format!(
                                "неизвестное поле «{{{other}}}» в шаблоне разбора (допустимы: int, uint, float, ident, word, char, rest, ws, _)"
                            ),
                        ));
                    }
                };
                parts.push(TemplatePart::Slot(slot));
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    lit.push('}');
                } else {
                    return Err(CompileError::new(
                        line,
                        "лишняя «}» в шаблоне разбора (для буквальной скобки пишите «}}»)",
                    ));
                }
            }
            other => lit.push(other),
        }
    }

    if !lit.is_empty() {
        parts.push(TemplatePart::Lit(lit));
    }

    for pair in parts.windows(2) {
        if let [
            TemplatePart::Slot(first @ (Placeholder::Rest | Placeholder::Skip)),
            TemplatePart::Slot(_),
        ] = pair
        {
            return Err(CompileError::new(
                line,
                format!(
                    "после «{{{}}}» должен идти буквальный разделитель или конец шаблона",
                    first.as_str()
                ),
            ));
        }
    }

    Ok(parts)
}

/// Возвращает список захватываемых заполнителей шаблона (все кроме `Ws` и `Skip`).
pub fn captures(parts: &[TemplatePart]) -> Vec<Placeholder> {
    parts
        .iter()
        .filter_map(|part| match part {
            TemplatePart::Slot(slot) if slot.is_capture() => Some(*slot),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_empty_templates() {
        assert_eq!(parse_template("", 1).unwrap(), vec![]);
        assert_eq!(
            parse_template("hello world", 1).unwrap(),
            vec![TemplatePart::Lit("hello world".into())]
        );
        assert_eq!(captures(&parse_template("hello", 1).unwrap()), vec![]);
    }

    #[test]
    fn parses_all_placeholders_and_captures() {
        let tpl = "{int},{uint},{float},{ident},{word},{char},{ws},{_}:{rest}";
        let parts = parse_template(tpl, 5).unwrap();
        assert_eq!(
            parts,
            vec![
                TemplatePart::Slot(Placeholder::Int),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::UInt),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Float),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Ident),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Word),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Char),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Ws),
                TemplatePart::Lit(",".into()),
                TemplatePart::Slot(Placeholder::Skip),
                TemplatePart::Lit(":".into()),
                TemplatePart::Slot(Placeholder::Rest),
            ]
        );
        assert_eq!(
            captures(&parts),
            vec![
                Placeholder::Int,
                Placeholder::UInt,
                Placeholder::Float,
                Placeholder::Ident,
                Placeholder::Word,
                Placeholder::Char,
                Placeholder::Rest,
            ]
        );
    }

    #[test]
    fn escaped_braces() {
        assert_eq!(
            parse_template("{{a}} = {{{int}}}", 2).unwrap(),
            vec![
                TemplatePart::Lit("{a} = {".into()),
                TemplatePart::Slot(Placeholder::Int),
                TemplatePart::Lit("}".into()),
            ]
        );
        assert_eq!(
            parse_template("{{{{}}}}", 2).unwrap(),
            vec![TemplatePart::Lit("{{}}".into())]
        );
    }

    #[test]
    fn rest_and_skip_allowed_at_end_or_before_literal() {
        assert_eq!(
            parse_template("{rest}: {int}", 3).unwrap(),
            vec![
                TemplatePart::Slot(Placeholder::Rest),
                TemplatePart::Lit(": ".into()),
                TemplatePart::Slot(Placeholder::Int),
            ]
        );
        assert_eq!(
            parse_template("{_} -> {word}", 3).unwrap(),
            vec![
                TemplatePart::Slot(Placeholder::Skip),
                TemplatePart::Lit(" -> ".into()),
                TemplatePart::Slot(Placeholder::Word),
            ]
        );
        assert_eq!(
            parse_template("prefix {ws}{rest}", 3).unwrap(),
            vec![
                TemplatePart::Lit("prefix ".into()),
                TemplatePart::Slot(Placeholder::Ws),
                TemplatePart::Slot(Placeholder::Rest),
            ]
        );
        assert_eq!(
            parse_template("prefix {_}", 3).unwrap(),
            vec![
                TemplatePart::Lit("prefix ".into()),
                TemplatePart::Slot(Placeholder::Skip),
            ]
        );
    }

    #[test]
    fn rejects_invalid_templates_with_russian_errors() {
        let err = |s: &str, line: u32| parse_template(s, line).expect_err("ожидалась ошибка");

        let e = err("x = {int", 10);
        assert_eq!(e.line, 10);
        assert!(e.message.contains("незакрытая «{»"), "{}", e.message);

        let e = err("{{{", 11);
        assert_eq!(e.line, 11);
        assert!(e.message.contains("незакрытая «{»"), "{}", e.message);

        let e = err("{a{b}", 12);
        assert_eq!(e.line, 12);
        assert!(e.message.contains("незакрытая «{»"), "{}", e.message);

        let e = err("a}b", 13);
        assert_eq!(e.line, 13);
        assert!(e.message.contains("лишняя «}»"), "{}", e.message);

        let e = err("}}}", 14);
        assert_eq!(e.line, 14);
        assert!(e.message.contains("лишняя «}»"), "{}", e.message);

        let e = err("{}", 15);
        assert_eq!(e.line, 15);
        assert!(e.message.contains("пустое поле"), "{}", e.message);

        let e = err("{foo}", 16);
        assert_eq!(e.line, 16);
        assert!(
            e.message.contains("неизвестное поле «{foo}»"),
            "{}",
            e.message
        );

        let e = err("{rest}{int}", 17);
        assert_eq!(e.line, 17);
        assert!(e.message.contains("{rest}"), "{}", e.message);

        let e = err("{_}{word}", 18);
        assert_eq!(e.line, 18);
        assert!(e.message.contains("{_}"), "{}", e.message);

        let e = err("{rest}{ws}", 19);
        assert_eq!(e.line, 19);
        assert!(e.message.contains("{rest}"), "{}", e.message);

        let e = err("{_}{_}", 20);
        assert_eq!(e.line, 20);
        assert!(e.message.contains("{_}"), "{}", e.message);
    }
}
