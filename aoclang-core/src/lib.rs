//! Компилятор aoclang как обычная библиотека: чтение текста блока, лексер, парсер, вывод типов,
//! генерация Rust.
//! Процедурный макрос `aoc!` из `aoclang-macros` только вызывает её.

pub mod ast;
pub mod codegen;
pub mod diag;
pub mod infer;
pub mod lexer;
pub mod params;
pub mod parser;
pub mod template;
pub mod types;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// Сообщение об ошибке, когда `Span::source_text()` вернул `None` (например, внутри `macro_rules!`
/// или в сервере процедурных макросов IDE).
pub const SOURCE_TEXT_UNAVAILABLE: &str =
    "не удалось получить исходный текст блока: вызов aoc! должен быть записан прямо в файле, \
     а не развёрнут другим макросом";

/// Исходный текст именованного блока: `aoc! { day01 { … } }` или `aoc! { day01 r#" … "# }` -> (`day01`, `…`).
///
/// Компилятор Rust передаёт макросу поток токенов без пробелов, поэтому для блока в фигурных
/// скобках текст берётся из диапазона исходника (`source_text()` стабилен и возвращает текст с
/// переводами строк и отступами). Для строкового или сырого строкового литерала текст извлекается
/// из самого литерала, что позволяет использовать произвольные символы (например, строковые
/// литералы в одинарных кавычках `'abc'`).
pub fn extract_source(input: TokenStream) -> Result<(String, String), String> {
    let mut trees = input.into_iter();
    let name = match trees.next() {
        Some(TokenTree::Ident(ident)) => ident.to_string(),
        _ => return Err("после aoc! ожидается имя блока: aoc! { day01 { … } }".to_string()),
    };
    enum Body {
        Brace(proc_macro2::Group),
        Literal(String),
    }
    let expected_body = || {
        format!("после имени {name} ожидается блок в фигурных скобках: aoc! {{ {name} {{ … }} }}")
    };
    let body_token = match trees.next() {
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
            Body::Brace(group)
        }
        Some(TokenTree::Literal(lit)) => match parse_string_literal(&lit.to_string()) {
            Some(text) => Body::Literal(text),
            None => return Err(expected_body()),
        },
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
            let body =
                block_body(&text).ok_or_else(|| "не удалось распознать текст блока".to_string())?;
            Ok((name, body.to_string()))
        }
        Body::Literal(text) => Ok((name, strip_leading_newline(&text).to_string())),
    }
}

/// Текст внутри скобок блока. Когда после открывающей скобки сразу стоит перевод строки,
/// первая строка блока — следующая физическая строка, чтобы нумерация совпадала с тем,
/// что видит решающий: `part1:` на первой строке блока — это строка 1.
fn block_body(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('{')?.strip_suffix('}')?;
    let rest = rest.trim_start_matches([' ', '\t']);
    match rest.as_bytes().first() {
        None => Some(""),
        Some(b'\n') => Some(&rest[1..]),
        Some(b'\r') if rest.starts_with("\r\n") => Some(&rest[2..]),
        Some(_) => Some(rest.trim_end()),
    }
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

/// Разбирает строковый (`"..."`) или сырой строковый (`r"..."`, `r#"..."#`, …) литерал Rust.
fn parse_string_literal(raw: &str) -> Option<String> {
    if let Some(rest) = raw.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        let after_open = rest[hashes..].strip_prefix('"')?;
        let closing = format!("\"{}", "#".repeat(hashes));
        let body = after_open.strip_suffix(&closing)?;
        if body.contains(&closing) {
            return None;
        }
        return Some(body.to_string());
    }
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    parse_quoted_string(inner)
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

/// Компилирует программу: лексер, парсер, вывод типов, генерация Rust.
/// Ошибки — с номерами строк внутри блока.
pub fn compile(name: &str, source: &str) -> Result<String, Vec<diag::CompileError>> {
    let tokens = lexer::lex(source).map_err(|e| vec![e])?;
    let program = parser::parse(&tokens).map_err(|e| vec![e])?;
    let analysis = infer::analyze(&program)?;
    Ok(codegen::generate(name, &program, &analysis))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(text: &str) -> Result<(String, String), String> {
        extract_source(text.parse::<TokenStream>().unwrap())
    }

    #[test]
    fn source_text_is_unavailable_outside_a_macro() {
        // вне настоящего вызова макроса исходный текст недоступен: проверяем текст ошибки
        assert_eq!(
            source("day01 { x = 1 }").unwrap_err(),
            "не удалось получить исходный текст блока: вызов aoc! должен быть записан прямо в файле, \
             а не развёрнут другим макросом"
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
        assert_eq!(body, "    part1:\n        print(\"a\" + \"#\") // \"# ) —\n");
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
}
