//! Диагностика компилятора: сообщение с номером строки внутри блока `aoc!`.
//! Строки нумеруются с единицы; строка 1 — первая строка тела блока (если после открывающей
//! скобки или кавычки сразу стоит перевод строки, отсчёт начинается со следующей физической строки).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeErrorKind {
    DivByZero,
    Overflow,
    IndexOutOfBounds,
    MissingKey,
    UnwrapNull,
    MatchFailed,
    UnpackLen,
    AssertFailed,
    NoReturn,
    AllocLimit,
    InputError,
    UserFail,
    ReentrantBorrow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    pub line: u32,
    pub col: Option<u32>,
    pub message: String,
}

impl CompileError {
    pub fn new(line: u32, message: impl Into<String>) -> Self {
        Self {
            line,
            col: None,
            message: message.into(),
        }
    }

    pub fn with_col(line: u32, col: u32, message: impl Into<String>) -> Self {
        Self {
            line,
            col: Some(col),
            message: message.into(),
        }
    }
}

/// Заголовок одной ошибки без фрагмента исходной строки (когда сам компилятор уже подчёркивает токен).
pub fn format_header(name: &str, error: &CompileError) -> String {
    format!("aoc! {name}, строка {}: {}", error.line, error.message)
}

/// Форматирует одну ошибку с фрагментом исходной строки (для строковых литералов `r#"..."#` и консоли).
pub fn render_one(name: &str, source: &str, error: &CompileError) -> String {
    let lines: Vec<&str> = source.split('\n').collect();
    let text = lines
        .get(error.line.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
        .trim_end();
    if text.is_empty() {
        format_header(name, error)
    } else {
        let caret_prefix = match error.col.filter(|&c| c > 1) {
            Some(col) => {
                let mut pad = String::new();
                for ch in text.chars().take((col - 1) as usize) {
                    if ch == '\t' {
                        pad.push('\t');
                    } else {
                        pad.push(' ');
                    }
                }
                pad
            }
            None => String::new(),
        };
        format!(
            "{}\n    {text}\n    {caret_prefix}^",
            format_header(name, error)
        )
    }
}

/// Собирает список ошибок в готовый для показа текст (по одной на строку).
pub fn render(name: &str, source: &str, errors: &[CompileError]) -> String {
    errors
        .iter()
        .map(|error| render_one(name, source, error))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_points_at_the_line() {
        let source = "x = 1\ny = \"a\" + 2\n";
        let text = render(
            "day01",
            source,
            &[CompileError::new(2, "типы не совпадают")],
        );
        assert_eq!(
            text,
            "aoc! day01, строка 2: типы не совпадают\n    y = \"a\" + 2\n    ^"
        );
    }

    #[test]
    fn render_aligns_caret_to_column_and_preserves_tabs() {
        let source = "\tprint(best)\n";
        let text = render_one(
            "day01",
            source,
            &CompileError::with_col(1, 8, "неизвестное имя «best»"),
        );
        assert_eq!(
            text,
            "aoc! day01, строка 1: неизвестное имя «best»\n    \tprint(best)\n    \t      ^"
        );
    }
}
