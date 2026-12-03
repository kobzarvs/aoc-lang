//! Примитивы сопоставления текстовых шаблонов (`parse`, `scan`, `matches`) в духе Ravel.
//!
//! Все функции принимают строку `s` и смещение `pos` в байтах UTF-8 на границе символа.

/// Ожидает точное совпадение подстроки `lit` в позиции `pos`.
pub fn match_lit(s: &str, pos: usize, lit: &str) -> Option<usize> {
    let rest = s.get(pos..)?;
    if rest.starts_with(lit) {
        Some(pos + lit.len())
    } else {
        None
    }
}

/// Целое число со знаком: необязательный `+` или `-` и одна или более цифр ASCII.
pub fn match_int(s: &str, pos: usize) -> Option<(i64, usize)> {
    let rest = s.get(pos..)?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    if bytes.first().is_some_and(|&b| b == b'+' || b == b'-') {
        i = 1;
    }
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return None;
    }
    let val = rest[..i].parse::<i64>().ok()?;
    Some((val, pos + i))
}

/// Беззнаковое целое (одна или более цифр ASCII), разобранное в `i64`.
pub fn match_uint(s: &str, pos: usize) -> Option<(i64, usize)> {
    let rest = s.get(pos..)?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let val = rest[..i].parse::<i64>().ok()?;
    Some((val, pos + i))
}

/// Дробное число: необязательный знак, цифры, необязательные `.цифры` и `e/E[+-]цифры`.
pub fn match_float(s: &str, pos: usize) -> Option<(f64, usize)> {
    let rest = s.get(pos..)?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    if bytes.first().is_some_and(|&b| b == b'+' || b == b'-') {
        i = 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == int_start {
        return None;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    if bytes.get(i).is_some_and(|&b| b == b'e' || b == b'E') {
        let mut j = i + 1;
        if bytes.get(j).is_some_and(|&b| b == b'+' || b == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    let val = rest[..i].parse::<f64>().ok()?;
    Some((val, pos + i))
}

/// Идентификатор `[A-Za-z_][A-Za-z0-9_]*`.
pub fn match_ident(s: &str, pos: usize) -> Option<(String, usize)> {
    let rest = s.get(pos..)?;
    let bytes = rest.as_bytes();
    let first = *bytes.first()?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    Some((rest[..i].to_string(), pos + i))
}

/// Слово: один или более непробельных символов с ранней остановкой перед `stop_lit`.
pub fn match_word(s: &str, pos: usize, stop_lit: Option<&str>) -> Option<(String, usize)> {
    let rest = s.get(pos..)?;
    let mut end = 0;
    for (idx, ch) in rest.char_indices() {
        if let Some(stop) = stop_lit
            && rest[idx..].starts_with(stop)
        {
            break;
        }
        if ch.is_whitespace() {
            break;
        }
        end = idx + ch.len_utf8();
    }
    if end == 0 {
        return None;
    }
    Some((rest[..end].to_string(), pos + end))
}

/// Один символ Unicode.
pub fn match_char(s: &str, pos: usize) -> Option<(char, usize)> {
    let rest = s.get(pos..)?;
    let ch = rest.chars().next()?;
    Some((ch, pos + ch.len_utf8()))
}

/// Один или более пробелов `' '` или табуляций `'\t'`.
pub fn match_ws(s: &str, pos: usize) -> Option<usize> {
    let rest = s.get(pos..)?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    Some(pos + i)
}

/// Текст до первого вхождения `stop_lit` в `&s[pos..]` или весь остаток, если `stop_lit` равен `None`.
pub fn match_until(s: &str, pos: usize, stop_lit: Option<&str>) -> Option<(String, usize)> {
    let rest = s.get(pos..)?;
    match stop_lit {
        Some(lit) => {
            let found = rest.find(lit)?;
            Some((rest[..found].to_string(), pos + found))
        }
        None => Some((rest.to_string(), s.len())),
    }
}

/// Все непересекающиеся совпадения `matcher` в строке `s`.
/// Совпадения нулевой длины не зацикливают поиск.
pub fn scan_all<T>(s: &str, mut matcher: impl FnMut(&str, usize) -> Option<(T, usize)>) -> Vec<T> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < s.len() {
        if let Some((val, end)) = matcher(s, pos)
            && end > pos
            && end <= s.len()
            && s.is_char_boundary(end)
        {
            out.push(val);
            pos = end;
        } else if let Some(ch) = s[pos..].chars().next() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Литерал или заполнитель проверенного компилятором шаблона.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field<'a> {
    Lit(&'a str),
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

const MISSING: usize = usize::MAX;

/// Для каждой позиции хранит ближайшую слева или справа границу, от которой
/// подходит остаток шаблона. Выбор конца поля в диапазоне занимает O(1).
struct Ends {
    nearest: Vec<usize>,
    shortest: bool,
}

impl Ends {
    fn new(suffix: &[usize], shortest: bool) -> Self {
        let mut nearest = vec![MISSING; suffix.len()];
        let mut seen = MISSING;
        for i in 0..suffix.len() {
            let at = if shortest { suffix.len() - 1 - i } else { i };
            if suffix[at] != MISSING {
                seen = at;
            }
            nearest[at] = seen;
        }
        Self { nearest, shortest }
    }

    fn between(&self, lo: usize, hi: usize) -> usize {
        let at = self.nearest[if self.shortest { lo } else { hi }];
        if (lo..=hi).contains(&at) { at } else { MISSING }
    }
}

/// Концы цепочек цифр и ведущих нулей. Длина текстового представления числа
/// не ограничена: даже тысяча нулей перед 42 всё ещё обозначает 42.
struct Digits {
    digits: Vec<usize>,
    zeros: Vec<usize>,
}

impl Digits {
    fn new(s: &str) -> Self {
        let mut digits: Vec<_> = (0..=s.len()).collect();
        let mut zeros = digits.clone();
        for (i, b) in s.bytes().enumerate().rev() {
            if b.is_ascii_digit() {
                digits[i] = digits[i + 1];
            }
            if b == b'0' {
                zeros[i] = zeros[i + 1];
            }
        }
        Self { digits, zeros }
    }

    fn end(&self, field: Field<'_>, s: &str, pos: usize, ends: &Ends, last: bool) -> usize {
        let bytes = s.as_bytes();
        let signed = matches!(bytes[pos], b'+' | b'-') && field != Field::UInt;
        let first = pos + usize::from(signed);
        let int_end = self.digits[first];
        if int_end == first {
            return MISSING;
        }
        if field != Field::Float {
            let significant = self.zeros[first];
            let mut hi = int_end;
            if hi - significant >= 19 {
                let max = if bytes[pos] == b'-' {
                    b"9223372036854775808"
                } else {
                    b"9223372036854775807"
                };
                hi = significant + 19;
                if &bytes[significant..hi] > max {
                    hi -= 1;
                }
            }
            // Без последующего поля число остаётся одним токеном. При
            // переполнении scan ищет следующее начало, не разрезая токен.
            if last && hi < int_end {
                return MISSING;
            }
            return ends.between(first + 1, hi);
        }

        // У дроби допустимы только окончания после цифры (в целой части,
        // дробной части или экспоненте). Точка, e и знак сами не завершают число.
        let mut best = ends.between(first + 1, int_end);
        let mut mantissa_end = int_end;
        if bytes.get(int_end) == Some(&b'.') && self.digits[int_end + 1] > int_end + 1 {
            mantissa_end = self.digits[int_end + 1];
            let fraction = ends.between(int_end + 2, mantissa_end);
            if fraction != MISSING {
                best = fraction;
            }
        }
        if matches!(bytes.get(mantissa_end), Some(b'e' | b'E')) {
            let mut exp = mantissa_end + 1;
            if matches!(bytes.get(exp), Some(b'+' | b'-')) {
                exp += 1;
            }
            if self.digits[exp] > exp {
                let power = ends.between(exp + 1, self.digits[exp]);
                if power != MISSING {
                    best = power;
                }
            }
        }
        best
    }
}

/// Для каждого поля и начала хранится выбранная граница конца. Заполнение
/// справа налево проверяет суффикс до выбора захвата. Все начала scan делят
/// одну таблицу, поэтому не сканируют заново один и тот же хвост строки.
struct Boundaries {
    rows: Vec<Vec<usize>>,
}

impl Boundaries {
    fn new(s: &str, fields: &[Field<'_>], whole: bool) -> Option<Self> {
        let numbers = fields
            .iter()
            .any(|f| matches!(f, Field::Int | Field::UInt | Field::Float))
            .then(|| Digits::new(s));
        let terminal: Vec<usize> = (0..=s.len())
            .map(|i| {
                if i == s.len() || (!whole && s.is_char_boundary(i)) {
                    i
                } else {
                    MISSING
                }
            })
            .collect();
        let mut rows = vec![terminal];
        for (i, &field) in fields.iter().enumerate().rev() {
            let suffix = rows
                .last()
                .expect("таблица оканчивается терминальным слоем");
            let mut row = vec![MISSING; s.len() + 1];
            match field {
                Field::Lit(lit) => {
                    for pos in s.char_indices().map(|(pos, _)| pos).chain([s.len()]) {
                        if let Some(end) = match_lit(s, pos, lit)
                            && suffix[end] != MISSING
                        {
                            row[pos] = end;
                        }
                    }
                }
                Field::Char => {
                    for (pos, ch) in s.char_indices() {
                        let end = pos + ch.len_utf8();
                        if suffix[end] != MISSING {
                            row[pos] = end;
                        }
                    }
                }
                Field::Int | Field::UInt | Field::Float => {
                    let ends = Ends::new(suffix, false);
                    let numbers = numbers.as_ref().expect("числовой заполнитель");
                    for (pos, _) in s.char_indices() {
                        row[pos] = numbers.end(field, s, pos, &ends, i + 1 == fields.len());
                    }
                }
                Field::Word | Field::Ident | Field::Ws | Field::Rest | Field::Skip => {
                    let shortest = matches!(field, Field::Rest | Field::Skip | Field::Word)
                        && matches!(fields.get(i + 1), Some(Field::Lit(_)));
                    let ends = Ends::new(suffix, shortest);
                    let nullable = matches!(field, Field::Rest | Field::Skip);
                    if nullable && suffix[s.len()] != MISSING {
                        row[s.len()] = s.len();
                    }
                    let mut run_end = s.len();
                    for (pos, ch) in s.char_indices().rev() {
                        let allowed = match field {
                            Field::Word => !ch.is_whitespace(),
                            Field::Ident => ch.is_ascii_alphanumeric() || ch == '_',
                            Field::Ws => matches!(ch, ' ' | '\t'),
                            _ => true,
                        };
                        if !allowed {
                            run_end = pos;
                        } else if field != Field::Ident || !ch.is_ascii_digit() {
                            let min = if nullable { pos } else { pos + ch.len_utf8() };
                            row[pos] = ends.between(min, run_end);
                        }
                    }
                }
            }
            if row.iter().all(|&end| end == MISSING) {
                return None;
            }
            rows.push(row);
        }
        rows.reverse();
        Some(Self { rows })
    }

    fn read<'s, T>(
        &self,
        s: &'s str,
        start: usize,
        fields: &[Field<'_>],
        decode: &impl Fn(&'s str, &[&'s str]) -> T,
    ) -> Option<(T, usize)> {
        if self.rows[0][start] == MISSING {
            return None;
        }
        let mut parts = Vec::new();
        let mut pos = start;
        for (row, field) in self.rows.iter().zip(fields) {
            let end = row[pos];
            if !matches!(field, Field::Lit(_) | Field::Ws | Field::Skip) {
                parts.push(&s[pos..end]);
            }
            pos = end;
        }
        Some((decode(&s[start..pos], &parts), pos))
    }
}

pub fn parse_template<'s, T>(
    s: &'s str,
    fields: &[Field<'_>],
    decode: impl Fn(&'s str, &[&'s str]) -> T,
) -> Option<T> {
    Boundaries::new(s, fields, true)?
        .read(s, 0, fields, &decode)
        .map(|(value, _)| value)
}

pub fn scan_template<'s, T>(
    s: &'s str,
    fields: &[Field<'_>],
    decode: impl Fn(&'s str, &[&'s str]) -> T,
) -> Vec<T> {
    let Some(bounds) = Boundaries::new(s, fields, false) else {
        return Vec::new();
    };
    scan_all(s, |_, pos| bounds.read(s, pos, fields, &decode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_and_whitespace() {
        assert_eq!(match_lit("hello world", 0, "hello"), Some(5));
        assert_eq!(match_lit("hello world", 5, " "), Some(6));
        assert_eq!(match_lit("hello world", 6, "earth"), None);
        assert_eq!(match_lit("привет!", 0, "привет"), Some("привет".len()));
        assert_eq!(match_lit("abc", 3, ""), Some(3));
        assert_eq!(match_lit("abc", 4, ""), None);
        assert_eq!(match_lit("привет", 1, "р"), None); // не граница символа

        assert_eq!(match_ws("  \t x", 0), Some(4));
        assert_eq!(match_ws("  \n x", 0), Some(2));
        assert_eq!(match_ws("\nx", 0), None);
        assert_eq!(match_ws("x", 0), None);
        assert_eq!(match_ws("", 0), None);
    }

    #[test]
    fn integers_and_uints() {
        assert_eq!(match_int("42abc", 0), Some((42, 2)));
        assert_eq!(match_int("+42abc", 0), Some((42, 3)));
        assert_eq!(match_int("-42abc", 0), Some((-42, 3)));
        assert_eq!(match_int("x=-123, y=4", 2), Some((-123, 6)));
        assert_eq!(match_int("123-456", 0), Some((123, 3)));
        assert_eq!(match_int("-9223372036854775808", 0), Some((i64::MIN, 20)));
        assert_eq!(match_int("9223372036854775807", 0), Some((i64::MAX, 19)));
        assert_eq!(match_int("9223372036854775808", 0), None);
        assert_eq!(match_int("-", 0), None);
        assert_eq!(match_int("+a", 0), None);
        assert_eq!(match_int("", 0), None);

        assert_eq!(match_uint("42abc", 0), Some((42, 2)));
        assert_eq!(match_uint("007", 0), Some((7, 3)));
        assert_eq!(match_uint("-42", 0), None);
        assert_eq!(match_uint("+42", 0), None);
        assert_eq!(match_uint("9223372036854775808", 0), None);
        assert_eq!(match_uint("abc", 0), None);
    }

    #[test]
    fn floats() {
        assert_eq!(match_float("42", 0), Some((42.0, 2)));
        assert_eq!(match_float("-3.25xyz", 0), Some((-3.25, 5)));
        assert_eq!(match_float("+1.5e-2!", 0), Some((0.015, 7)));
        assert_eq!(match_float("2E+3", 0), Some((2000.0, 4)));
        assert_eq!(match_float("2e3", 0), Some((2000.0, 3)));
        // точка или экспонента без цифр не поглощаются
        assert_eq!(match_float("3..5", 0), Some((3.0, 1)));
        assert_eq!(match_float("3.abc", 0), Some((3.0, 1)));
        assert_eq!(match_float("3end", 0), Some((3.0, 1)));
        assert_eq!(match_float("3e+end", 0), Some((3.0, 1)));
        assert_eq!(match_float(".5", 0), None);
        assert_eq!(match_float("-", 0), None);
        assert_eq!(match_float("inf", 0), None);
        assert_eq!(match_float("NaN", 0), None);
    }

    #[test]
    fn idents_words_chars_and_until() {
        assert_eq!(match_ident("foo_123+bar", 0), Some(("foo_123".into(), 7)));
        assert_eq!(match_ident("_x ", 0), Some(("_x".into(), 2)));
        assert_eq!(match_ident("123abc", 0), None);
        assert_eq!(match_ident("привет", 0), None);

        assert_eq!(match_word("foo bar", 0, None), Some(("foo".into(), 3)));
        assert_eq!(match_word(" foo", 0, None), None);
        assert_eq!(
            match_word("foo:bar baz", 0, Some(":")),
            Some(("foo".into(), 3))
        );
        assert_eq!(match_word(":bar", 0, Some(":")), None);
        assert_eq!(
            match_word("foo-bar->baz", 0, Some("->")),
            Some(("foo-bar".into(), 7))
        );
        assert_eq!(
            match_word("foo bar->baz", 0, Some("->")),
            Some(("foo".into(), 3))
        );
        assert_eq!(
            match_word("абв:где", 0, Some(":")),
            Some(("абв".into(), "абв".len()))
        );

        assert_eq!(match_char("abc", 0), Some(('a', 1)));
        assert_eq!(match_char("я!", 0), Some(('я', 2)));
        assert_eq!(match_char("🦀x", 0), Some(('🦀', 4)));
        assert_eq!(match_char("", 0), None);

        assert_eq!(
            match_until("key=val;next", 4, Some(";")),
            Some(("val".into(), 7))
        );
        assert_eq!(match_until("key=;next", 4, Some(";")), Some(("".into(), 4)));
        assert_eq!(match_until("key=val", 4, Some(";")), None);
        assert_eq!(match_until("key=val", 4, None), Some(("val".into(), 7)));
        assert_eq!(match_until("key=", 4, None), Some(("".into(), 4)));
    }

    #[test]
    fn template_boundaries_respect_suffix_and_utf8() {
        use Field::*;
        let split = |text: &str, fields: &[Field<'_>]| {
            parse_template(text, fields, |_, xs| {
                xs.iter().map(|x| x.to_string()).collect::<Vec<_>>()
            })
        };
        assert_eq!(split("123", &[UInt, UInt]).unwrap(), ["12", "3"]);
        assert_eq!(
            split("a-b-c", &[Rest, Lit("-"), Word]).unwrap(),
            ["a", "b-c"]
        );
        assert_eq!(split("a-b-c", &[Skip, Lit("-"), Char]).unwrap(), ["c"]);
        assert_eq!(split("λ🦀", &[Word, Char]).unwrap(), ["λ", "🦀"]);
        assert_eq!(split("1.23e-40", &[Float, Lit("0")]).unwrap(), ["1.23e-4"]);
        assert_eq!(split("1.x", &[Float, Lit(".x")]).unwrap(), ["1"]);
        assert!(split("1.e2", &[Float]).is_none());
        let signed_min = "-0009223372036854775808";
        assert_eq!(split(signed_min, &[Int]).unwrap(), [signed_min]);
        assert!(split("0009223372036854775808", &[UInt]).is_none());
        assert_eq!(
            scan_template("9223372036854775808", &[Int], |_, xs| xs[0].to_owned()),
            ["223372036854775808"]
        );
        assert_eq!(split("", &[Rest]).unwrap(), [""]);
        assert_eq!(split("", &[]).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn template_scan_shares_suffixes_across_start_positions() {
        use Field::*;
        let fields = [Word, Lit("="), Int];
        let text = "x".repeat(20_000);
        assert!(scan_template(&text, &fields, |_, _| ()).is_empty());
        let text = text + "=oops key=-3";
        let found = scan_template(&text, &fields, |matched, _| matched.to_owned());
        assert_eq!(found, ["key=-3"]);
    }

    #[test]
    fn scan_all_handles_templates_unicode_and_zero_width() {
        // шаблон mul({int},{int})
        let found = scan_all("xmul(2,4)%&mul[3,7]!mul(11,8)mul(-3,5)", |s, pos| {
            let p = match_lit(s, pos, "mul(")?;
            let (a, p) = match_int(s, p)?;
            let p = match_lit(s, p, ",")?;
            let (b, p) = match_int(s, p)?;
            let p = match_lit(s, p, ")")?;
            Some(((a, b), p))
        });
        assert_eq!(found, vec![(2, 4), (11, 8), (-3, 5)]);

        // многобайтовый UTF-8 между совпадениями
        let unicode = scan_all("аб🦀=10, яя=20", |s, pos| {
            let p = match_lit(s, pos, "=")?;
            match_int(s, p)
        });
        assert_eq!(unicode, vec![10, 20]);

        // совпадение нулевой длины не зацикливается
        let zero = scan_all("абв", |_s, pos| Some((pos, pos)));
        assert!(zero.is_empty());

        // пустая строка
        let empty = scan_all("", match_int);
        assert!(empty.is_empty());
    }
}
