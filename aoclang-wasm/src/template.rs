//! Template matching (`parse`, `scan`, `matches`, and `match` `parse(...)` patterns),
//! faithfully reproducing `aoclang::text` semantics on `aoclang_core::template::TemplatePart`.

use aoclang_core::template::{Placeholder, TemplatePart};

use crate::value::{EvalResult, Value, check_single_alloc};

const MISSING: usize = usize::MAX;

fn match_lit(s: &str, pos: usize, lit: &str) -> Option<usize> {
    let rest = s.get(pos..)?;
    if rest.starts_with(lit) {
        Some(pos + lit.len())
    } else {
        None
    }
}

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

    fn end(&self, slot: Placeholder, s: &str, pos: usize, ends: &Ends, last: bool) -> usize {
        let bytes = s.as_bytes();
        let signed = matches!(bytes[pos], b'+' | b'-') && slot != Placeholder::UInt;
        let first = pos + usize::from(signed);
        let int_end = self.digits[first];
        if int_end == first {
            return MISSING;
        }
        if slot != Placeholder::Float {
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
            if last && hi < int_end {
                return MISSING;
            }
            return ends.between(first + 1, hi);
        }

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

struct Boundaries {
    rows: Vec<Vec<usize>>,
}

impl Boundaries {
    fn new(s: &str, parts: &[TemplatePart], whole: bool, line: u32) -> EvalResult<Option<Self>> {
        let has_numbers = parts.iter().any(|p| {
            matches!(
                p,
                TemplatePart::Slot(Placeholder::Int | Placeholder::UInt | Placeholder::Float)
            )
        });
        let row_len = s.len().saturating_add(1);
        let layer_count = parts
            .len()
            .saturating_add(1)
            .saturating_add(if has_numbers { 2 } else { 0 });
        let table_bytes = layer_count
            .saturating_mul(row_len)
            .saturating_mul(size_of::<usize>());
        check_single_alloc(table_bytes, "parse", line)?;

        let numbers = has_numbers.then(|| Digits::new(s));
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
        for (i, part) in parts.iter().enumerate().rev() {
            let suffix = rows.last().expect("terminal layer");
            let mut row = vec![MISSING; s.len() + 1];
            match part {
                TemplatePart::Lit(lit) => {
                    for pos in s.char_indices().map(|(pos, _)| pos).chain([s.len()]) {
                        if let Some(end) = match_lit(s, pos, lit)
                            && suffix[end] != MISSING
                        {
                            row[pos] = end;
                        }
                    }
                }
                TemplatePart::Slot(Placeholder::Char) => {
                    for (pos, ch) in s.char_indices() {
                        let end = pos + ch.len_utf8();
                        if suffix[end] != MISSING {
                            row[pos] = end;
                        }
                    }
                }
                TemplatePart::Slot(
                    slot @ (Placeholder::Int | Placeholder::UInt | Placeholder::Float),
                ) => {
                    let ends = Ends::new(suffix, false);
                    let numbers = numbers.as_ref().expect("digits table");
                    for (pos, _) in s.char_indices() {
                        row[pos] = numbers.end(*slot, s, pos, &ends, i + 1 == parts.len());
                    }
                }
                TemplatePart::Slot(
                    slot @ (Placeholder::Word
                    | Placeholder::Ident
                    | Placeholder::Ws
                    | Placeholder::Rest
                    | Placeholder::Skip),
                ) => {
                    let shortest = matches!(
                        slot,
                        Placeholder::Rest | Placeholder::Skip | Placeholder::Word
                    ) && matches!(parts.get(i + 1), Some(TemplatePart::Lit(_)));
                    let ends = Ends::new(suffix, shortest);
                    let nullable = matches!(slot, Placeholder::Rest | Placeholder::Skip);
                    if nullable && suffix[s.len()] != MISSING {
                        row[s.len()] = s.len();
                    }
                    let mut run_end = s.len();
                    for (pos, ch) in s.char_indices().rev() {
                        let allowed = match slot {
                            Placeholder::Word => !ch.is_whitespace(),
                            Placeholder::Ident => ch.is_ascii_alphanumeric() || ch == '_',
                            Placeholder::Ws => matches!(ch, ' ' | '\t'),
                            _ => true,
                        };
                        if !allowed {
                            run_end = pos;
                        } else if *slot != Placeholder::Ident || !ch.is_ascii_digit() {
                            let min = if nullable { pos } else { pos + ch.len_utf8() };
                            row[pos] = ends.between(min, run_end);
                        }
                    }
                }
            }
            if row.iter().all(|&end| end == MISSING) {
                return Ok(None);
            }
            rows.push(row);
        }
        rows.reverse();
        Ok(Some(Self { rows }))
    }

    fn read(
        &self,
        s: &str,
        start: usize,
        parts: &[TemplatePart],
        is_scan: bool,
    ) -> Option<(Value, usize)> {
        if self.rows[0][start] == MISSING {
            return None;
        }
        let mut captured = Vec::new();
        let mut pos = start;
        for (row, part) in self.rows.iter().zip(parts) {
            let end = row[pos];
            if let TemplatePart::Slot(slot) = part {
                let slice = &s[pos..end];
                match slot {
                    Placeholder::Int | Placeholder::UInt => {
                        captured.push(Value::Int(slice.parse::<i64>().ok()?));
                    }
                    Placeholder::Float => {
                        captured.push(Value::Float(slice.parse::<f64>().ok()?));
                    }
                    Placeholder::Char => {
                        captured.push(Value::Char(slice.chars().next()?));
                    }
                    Placeholder::Ident | Placeholder::Word | Placeholder::Rest => {
                        captured.push(Value::str(slice));
                    }
                    Placeholder::Ws | Placeholder::Skip => {}
                }
            }
            pos = end;
        }
        let val = match captured.len() {
            0 if is_scan => Value::str(&s[start..pos]),
            0 => Value::Unit,
            1 => captured.into_iter().next().unwrap(),
            _ => Value::tuple(captured),
        };
        Some((val, pos))
    }
}

/// Match entire string against template.
/// Returns `None` if no match, `Some(Value::Unit)` if 0 captures, `Some(val)` if 1 capture,
/// or `Some(Value::Tuple(...))` if >= 2 captures.
pub fn parse_template_value(
    s: &str,
    parts: &[TemplatePart],
    line: u32,
) -> EvalResult<Option<Value>> {
    let Some(bounds) = Boundaries::new(s, parts, true, line)? else {
        return Ok(None);
    };
    Ok(bounds.read(s, 0, parts, false).map(|(v, _)| v))
}

/// Find all non-overlapping matches in `s`.
pub fn scan_template_values(
    s: &str,
    parts: &[TemplatePart],
    line: u32,
) -> EvalResult<Vec<Value>> {
    let Some(bounds) = Boundaries::new(s, parts, false, line)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < s.len() {
        if let Some((val, end)) = bounds.read(s, pos, parts, true)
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
    Ok(out)
}
