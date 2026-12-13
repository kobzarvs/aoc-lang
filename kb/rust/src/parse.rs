//! Разбор стандартного ввода Advent of Code: строки, абзацы, числа, сетки.
//!
//! Правило знака в `nums`: минус относится к числу, только если перед ним нет буквы или цифры.
//! Поэтому `x=-2` даёт `-2`, а диапазон `2-4` даёт `2` и `4`.

/// Все целые числа текста (включая отрицательные) в порядке появления.
pub fn nums(text: &str) -> Vec<i64> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let mut start = i;
            let signed = i > 0 && (b[i - 1] == b'-' || b[i - 1] == b'+');
            if signed && (i < 2 || !b[i - 2].is_ascii_alphanumeric()) {
                start = i - 1;
            }
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            out.push(text[start..j].parse().expect("число не влезает в i64"));
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// Все целые числа одной строки — самый частый способ разобрать строку вида
/// `Sensor at x=2, y=18: closest beacon is at x=-2, y=15`: `let (x1, y1, x2, y2) = ...`.
pub fn nums_in(line: &str) -> Vec<i64> {
    nums(line)
}

/// Строки текста без завершающего перевода строки (пустые строки внутри сохраняются).
pub fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .trim_end_matches('\n')
        .lines()
        .map(str::to_string)
        .collect()
}

/// Абзацы, разделённые пустой или пробельной строкой (как `text.blocks()` в aoclang): каждый абзац — список строк.
pub fn blocks(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.to_string());
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Матрица цифр из строк вида `30373`/`25512`.
pub fn digit_matrix(lines: &[&str]) -> Vec<Vec<u32>> {
    lines
        .iter()
        .map(|l| {
            l.chars()
                .map(|c| c.to_digit(10).expect("не цифра"))
                .collect()
        })
        .collect()
}

/// Числа через разделитель: `"1,2,3"` → `[1, 2, 3]`.
pub fn split_nums(line: &str, sep: char) -> Vec<i64> {
    line.split(sep)
        .map(|s| s.trim().parse().expect("не число"))
        .collect()
}

/// Слова строки через любые пробелы (срезы исходной строки, без копирования).
pub fn words(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

/// Целочисленное выражение со скобками и приоритетами (`* /` выше `+ -`).
/// Образец разбора методом Пратта: чтобы поменять приоритеты местами, достаточно
/// поменять числа в `prec` — приём для задач с «неправильной» математикой.
pub fn eval_math(src: &str) -> i64 {
    fn skip_spaces(b: &[u8], pos: &mut usize) {
        while *pos < b.len() && b[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
    }
    fn prec(op: u8) -> u8 {
        match op {
            b'*' | b'/' => 2,
            b'+' | b'-' => 1,
            _ => 0,
        }
    }
    fn apply(op: u8, a: i64, b: i64) -> i64 {
        match op {
            b'+' => a + b,
            b'-' => a - b,
            b'*' => a * b,
            _ => a / b,
        }
    }
    fn atom(b: &[u8], pos: &mut usize) -> i64 {
        skip_spaces(b, pos);
        assert!(*pos < b.len(), "eval_math: неожиданный конец выражения");
        match b[*pos] {
            b'(' => {
                *pos += 1;
                let v = expr(b, pos, 0);
                skip_spaces(b, pos);
                assert!(
                    *pos < b.len() && b[*pos] == b')',
                    "eval_math: ожидалась ')'"
                );
                *pos += 1;
                v
            }
            b'-' => {
                *pos += 1;
                -atom(b, pos)
            }
            _ => {
                let start = *pos;
                while *pos < b.len() && b[*pos].is_ascii_digit() {
                    *pos += 1;
                }
                assert!(*pos > start, "eval_math: ожидалось число");
                std::str::from_utf8(&b[start..*pos])
                    .unwrap()
                    .parse()
                    .unwrap()
            }
        }
    }
    /// Выражение, в котором все операторы имеют приоритет не ниже `min_prec`.
    fn expr(b: &[u8], pos: &mut usize, min_prec: u8) -> i64 {
        let mut lhs = atom(b, pos);
        loop {
            skip_spaces(b, pos);
            if *pos >= b.len() {
                break;
            }
            let op = b[*pos];
            let p = prec(op);
            if p == 0 || p < min_prec {
                break; // не оператор (конец, скобка) или приоритет ниже
            }
            *pos += 1;
            // `p + 1` делает операторы левоассоциативными
            lhs = apply(op, lhs, expr(b, pos, p + 1));
        }
        lhs
    }
    let b = src.as_bytes();
    let mut pos = 0;
    let res = expr(b, &mut pos, 0);
    skip_spaces(b, &mut pos);
    assert_eq!(pos, b.len(), "eval_math: лишний ввод в позиции {pos}");
    res
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn split_helpers() {
        assert_eq!(split_nums("1, 2,3", ','), vec![1, 2, 3]);
        assert_eq!(split_nums("4-5", '-'), vec![4, 5]);
        assert_eq!(words("  a  bb\tc "), vec!["a", "bb", "c"]);
    }

    #[test]
    fn pratt_expression_parser() {
        assert_eq!(eval_math("1 + 2 * 3"), 7);
        assert_eq!(eval_math("(1 + 2) * 3"), 9);
        assert_eq!(eval_math("2*(3+4)-5"), 9);
        assert_eq!(eval_math("10 - 2 - 3"), 5); // левоассоциативно
        assert_eq!(eval_math("8 / 2 / 2"), 2);
        assert_eq!(eval_math("-3 + 5"), 2);
        assert_eq!(eval_math("((7))"), 7);
        assert_eq!(eval_math("1\t+\n2 "), 3);
        assert!(std::panic::catch_unwind(|| eval_math("1 + 2 ) garbage")).is_err());
        assert!(std::panic::catch_unwind(|| eval_math("1 + ")).is_err());
        assert!(std::panic::catch_unwind(|| eval_math("(1 + 2")).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nums_handles_signs_and_ranges() {
        assert_eq!(
            nums("Sensor at x=2, y=18: closest beacon is at x=-2, y=15"),
            vec![2, 18, -2, 15]
        );
        assert_eq!(nums("2-4,6-8"), vec![2, 4, 6, 8]);
        assert_eq!(nums("ab-12"), vec![12]); // дефис внутри кода — не знак числа
        assert_eq!(nums("(-3, 4)"), vec![-3, 4]);
        assert_eq!(nums("step-5"), vec![5]);
        assert_eq!(nums("+7"), vec![7]);
        assert_eq!(nums("нет чисел"), vec![]);
    }

    #[test]
    fn lines_and_blocks() {
        assert_eq!(lines("a\n\nb\n"), vec!["a", "", "b"]);
        assert_eq!(lines("a\r\nb"), vec!["a", "b"]);
        assert_eq!(blocks("a\nb\n\nc\n"), vec![vec!["a", "b"], vec!["c"]]);
        assert_eq!(blocks("single"), vec![vec!["single"]]);
        assert_eq!(blocks(""), Vec::<Vec<String>>::new());
        assert_eq!(blocks("   \n\t\r\n"), Vec::<Vec<String>>::new());
        assert_eq!(blocks("a\r\n\r\nb\r\n"), vec![vec!["a"], vec!["b"]]);
        assert_eq!(blocks("a\n   \n\nb\n"), vec![vec!["a"], vec!["b"]]);
    }

    #[test]
    fn digit_matrix_parses() {
        assert_eq!(digit_matrix(&["12", "34"]), vec![vec![1, 2], vec![3, 4]]);
    }
}
