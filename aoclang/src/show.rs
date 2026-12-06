//! Печать значений: числа — как есть, строка — без кавычек, внутри контейнера — в кавычках.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub trait Show {
    /// Представление внутри контейнера.
    fn show(&self, out: &mut String);
    /// Печать самого значения.
    fn show_top(&self, out: &mut String) {
        self.show(out);
    }
}

/// Текст значения — так, как его напечатал бы `print`.
pub fn to_str(value: &dyn Show) -> String {
    let mut out = String::new();
    value.show_top(&mut out);
    out
}

/// `print(a, b, …)`: значения через пробел, в конце перевод строки.
pub fn print(args: &[&dyn Show]) {
    let mut out = String::new();
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        arg.show_top(&mut out);
    }
    out.push('\n');
    // в поток вывода — одной записью, чтобы строки разных частей не перемешивались
    use std::io::Write as _;
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

/// `dbg(x)`: печатает значение без перевода строки в конце.
pub fn dbg_write(value: &dyn Show) {
    let mut out = String::new();
    value.show_top(&mut out);
    use std::io::Write as _;
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

/// `dbg(a, b, …)`: склеивает строковые представления аргументов без разделителя и без `\n`,
/// печатает получившуюся строку в stdout и возвращает её.
pub fn dbg_concat(args: &[&dyn Show], line: u32) -> String {
    let mut out = String::new();
    for arg in args {
        arg.show_top(&mut out);
        crate::rt::check_alloc_at::<u8>(out.len() as u128, 0, "dbg", line);
    }
    use std::io::Write as _;
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    out
}

fn quoted(text: &str, quote: char, out: &mut String) {
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' if quote == '"' => out.push_str("\\\""),
            '\'' if quote == '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out.push(quote);
}

impl Show for i64 {
    fn show(&self, out: &mut String) {
        let _ = write!(out, "{self}");
    }
}

impl Show for f64 {
    fn show(&self, out: &mut String) {
        if self.is_finite() {
            let _ = write!(out, "{self:?}");
        } else if self.is_nan() {
            out.push_str("nan");
        } else if *self > 0.0 {
            out.push_str("inf");
        } else {
            out.push_str("-inf");
        }
    }
}

impl Show for bool {
    fn show(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" });
    }
}

impl Show for char {
    fn show(&self, out: &mut String) {
        quoted(&self.to_string(), '\'', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push(*self);
    }
}

impl Show for String {
    fn show(&self, out: &mut String) {
        quoted(self, '"', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl Show for str {
    fn show(&self, out: &mut String) {
        quoted(self, '"', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl Show for () {
    fn show(&self, out: &mut String) {
        out.push_str("()");
    }
}

impl<T: Show + ?Sized> Show for &T {
    fn show(&self, out: &mut String) {
        (**self).show(out);
    }
    fn show_top(&self, out: &mut String) {
        (**self).show_top(out);
    }
}

/// «Может отсутствовать»: `null` печатается словом null.
impl<T: Show> Show for Option<T> {
    fn show(&self, out: &mut String) {
        match self {
            None => out.push_str("null"),
            Some(value) => value.show(out),
        }
    }
    fn show_top(&self, out: &mut String) {
        match self {
            None => out.push_str("null"),
            Some(value) => value.show_top(out),
        }
    }
}

impl<T: Show> Show for Vec<T> {
    fn show(&self, out: &mut String) {
        out.push('[');
        for (index, item) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            item.show(out);
        }
        out.push(']');
    }
}

impl<K: Show, V: Show> Show for BTreeMap<K, V> {
    fn show(&self, out: &mut String) {
        out.push('{');
        for (index, (key, value)) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            key.show(out);
            out.push_str(": ");
            value.show(out);
        }
        out.push('}');
    }
}

impl<T: Show> Show for BTreeSet<T> {
    fn show(&self, out: &mut String) {
        out.push('{');
        for (index, item) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            item.show(out);
        }
        out.push('}');
    }
}

/// Кортеж из одного элемента печатается с запятой, как в Rust.
impl<A: Show> Show for (A,) {
    fn show(&self, out: &mut String) {
        out.push('(');
        self.0.show(out);
        out.push_str(",)");
    }
}

macro_rules! impl_show_for_tuple {
    ($($t:ident => $i:tt),*) => {
        impl<$($t: Show),*> Show for ($($t,)*) {
            fn show(&self, out: &mut String) {
                out.push('(');
                let mut first = true;
                $(
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    self.$i.show(out);
                )*
                out.push(')');
            }
        }
    };
}

impl_show_for_tuple!(A => 0, B => 1);
impl_show_for_tuple!(A => 0, B => 1, C => 2);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10, L => 11);

#[cfg(test)]
mod tests {
    use super::*;

    fn top(value: &dyn Show) -> String {
        to_str(value)
    }

    fn nested(value: &dyn Show) -> String {
        let mut out = String::new();
        value.show(&mut out);
        out
    }

    #[test]
    fn scalars() {
        assert_eq!(top(&7i64), "7");
        assert_eq!(top(&2.5f64), "2.5");
        assert_eq!(top(&1.0f64), "1.0");
        assert_eq!(top(&f64::INFINITY), "inf");
        assert_eq!(top(&f64::NAN), "nan");
        assert_eq!(top(&(-0.5f64)), "-0.5");
        assert_eq!(top(&true), "true");
        assert_eq!(top(&'a'), "a");
        assert_eq!(nested(&'a'), "'a'");
        assert_eq!(top(&String::from("a\"b\\c\n")), "a\"b\\c\n");
        assert_eq!(nested(&String::from("a\"b\\c\n")), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(top(&()), "()");
        assert_eq!(top(&None::<i64>), "null");
        assert_eq!(top(&Some(3i64)), "3");
        assert_eq!(nested(&None::<String>), "null");
        assert_eq!(nested(&Some(String::from("x"))), "\"x\"");
    }

    #[test]
    fn containers() {
        let xs = vec![1i64, 2, 3];
        assert_eq!(top(&xs), "[1, 2, 3]");
        assert_eq!(top(&Vec::<i64>::new()), "[]");
        let words = vec![String::from("a"), String::from("b")];
        assert_eq!(top(&words), "[\"a\", \"b\"]");
        let mut m = BTreeMap::new();
        m.insert(String::from("b"), 1i64);
        m.insert(String::from("a"), 2);
        assert_eq!(top(&m), "{\"a\": 2, \"b\": 1}");
        let s = BTreeSet::from([3i64, 1, 2]);
        assert_eq!(top(&s), "{1, 2, 3}");
        assert_eq!(top(&(1i64, "x".to_string())), "(1, \"x\")");
        assert_eq!(top(&(1i64, 2, 3, 4, 5, 6)), "(1, 2, 3, 4, 5, 6)");
        assert_eq!(top(&(1i64, 2, 3, 4, 5, 6, 7)), "(1, 2, 3, 4, 5, 6, 7)");
        assert_eq!(
            top(&(1i64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)),
            "(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)"
        );
        assert_eq!(top(&(1i64,)), "(1,)");
        let grid = vec![vec![1i64], vec![2]];
        assert_eq!(top(&grid), "[[1], [2]]");
    }

    #[test]
    fn list_of_lists_with_optionals() {
        let xs = vec![Some(1i64), None];
        assert_eq!(top(&xs), "[1, null]");
    }
}
