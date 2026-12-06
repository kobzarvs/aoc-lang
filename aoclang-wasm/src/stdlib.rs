//! Standard library helpers & algorithms for the `aoclang-wasm` evaluator,
//! mirroring `aoclang/src/{rt,seq,comb,grid,algo,sim}.rs`.
// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::rc::Rc;

use crate::value::{
    EvalError, EvalResult, MAX_CALL_DEPTH, MAX_SINGLE_ALLOC_BYTES, OrdValue, Value,
};

pub const DIR_LEFT: i64 = -1;
pub const DIR_RIGHT: i64 = 1;

// ---------------------------------------------------------------------------
// Arithmetic & runtime primitives
// ---------------------------------------------------------------------------

pub fn idiv(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    let quotient = a
        .checked_div(b)
        .ok_or_else(|| EvalError::runtime(line, "переполнение при делении"))?;
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        Ok(quotient - 1)
    } else {
        Ok(quotient)
    }
}

pub fn imod(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    if b == -1 {
        return Ok(0);
    }
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        Ok(remainder + b)
    } else {
        Ok(remainder)
    }
}

pub fn fdiv(a: f64, b: f64, line: u32) -> EvalResult<f64> {
    if b == 0.0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    Ok(a / b)
}

pub fn fmod(a: f64, b: f64, line: u32) -> EvalResult<f64> {
    if b == 0.0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    let mut r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r += b;
        if r == b {
            r = 0.0;
        }
    }
    Ok(r)
}

pub fn ipow(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b >= 0 {
        return match a {
            1 => Ok(1),
            0 => Ok(if b == 0 { 1 } else { 0 }),
            -1 => Ok(if b % 2 == 0 { 1 } else { -1 }),
            _ => {
                let exp = u32::try_from(b).map_err(|_| {
                    EvalError::runtime(line, "переполнение при возведении в степень")
                })?;
                a.checked_pow(exp).ok_or_else(|| {
                    EvalError::runtime(line, "переполнение при возведении в степень")
                })
            }
        };
    }
    match a {
        1 => Ok(1),
        -1 if b % 2 == 0 => Ok(1),
        -1 => Ok(-1),
        _ => Err(EvalError::runtime(
            line,
            "целое число нельзя возвести в отрицательную степень",
        )),
    }
}

pub fn ishl(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if !(0..64).contains(&b) {
        return Err(EvalError::runtime(
            line,
            format!("сдвиг влево на {b}: допустимо от 0 до 63"),
        ));
    }
    Ok(a.wrapping_shl(b as u32))
}

pub fn ishr(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if !(0..64).contains(&b) {
        return Err(EvalError::runtime(
            line,
            format!("сдвиг вправо на {b}: допустимо от 0 до 63"),
        ));
    }
    Ok(a.wrapping_shr(b as u32))
}

pub fn int_abs(value: i64, line: u32) -> EvalResult<i64> {
    value
        .checked_abs()
        .ok_or_else(|| EvalError::runtime(line, "abs: результат не помещается в целое число"))
}

pub fn rounded_int(value: f64, line: u32) -> EvalResult<i64> {
    if !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&value) {
        return Err(EvalError::runtime(
            line,
            "результат округления не помещается в целое число",
        ));
    }
    Ok(value as i64)
}

pub fn sign_float(x: f64) -> i64 {
    i64::from(x > 0.0) - i64::from(x < 0.0)
}

pub fn usize_at(len: usize, index: i64, line: u32) -> EvalResult<usize> {
    let len_i = len as i64;
    let pos = if index < 0 { len_i + index } else { index };
    if pos < 0 || pos >= len_i {
        return Err(EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {len_i}"),
        ));
    }
    Ok(pos as usize)
}

pub fn insert_pos(len: usize, index: i64, line: u32) -> EvalResult<usize> {
    let len_i = len as i64;
    let pos = if index < 0 { len_i + index } else { index };
    if pos < 0 || pos > len_i {
        return Err(EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {len_i}"),
        ));
    }
    Ok(pos as usize)
}

pub fn slice_range(len: usize, start: Option<i64>, stop: Option<i64>) -> std::ops::Range<usize> {
    let len = len as i64;
    let clamp = |v: i64| {
        let v = if v < 0 { len + v } else { v };
        v.clamp(0, len) as usize
    };
    let a = clamp(start.unwrap_or(0));
    let b = clamp(stop.unwrap_or(len));
    a.min(b)..b
}

pub fn stepped_slice_bounds(
    len: usize,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> EvalResult<(i128, i128, usize)> {
    if step == 0 {
        return Err(EvalError::runtime(
            line,
            "срез: шаг не может быть равен нулю",
        ));
    }
    let len128 = len as i128;
    let stride = i128::from(step);
    if stride > 0 {
        let s = match start {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(0, len128)
            }
            None => 0,
        };
        let e = match stop {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(0, len128)
            }
            None => len128,
        };
        let count = if s < e {
            (((e - s - 1) / stride) + 1) as usize
        } else {
            0
        };
        Ok((s, stride, count))
    } else {
        let s = match start {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(-1, len128 - 1)
            }
            None => len128 - 1,
        };
        let e = match stop {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(-1, len128 - 1)
            }
            None => -1,
        };
        let count = if s > e {
            (((s - e - 1) / (-stride)) + 1) as usize
        } else {
            0
        };
        Ok((s, stride, count))
    }
}

pub fn char_at(text: &str, index: i64, line: u32) -> EvalResult<char> {
    let found = if index < 0 {
        usize::try_from(index.unsigned_abs() - 1)
            .ok()
            .and_then(|i| text.chars().rev().nth(i))
    } else {
        usize::try_from(index)
            .ok()
            .and_then(|i| text.chars().nth(i))
    };
    found.ok_or_else(|| {
        EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {}", text.chars().count()),
        )
    })
}

pub fn find_str(text: &str, part: &str) -> i64 {
    text.find(part)
        .map(|at| text[..at].chars().count() as i64)
        .unwrap_or(-1)
}

pub fn code_str(text: &str, line: u32) -> EvalResult<i64> {
    match text.chars().next() {
        Some(c) => Ok(c as u32 as i64),
        None => Err(EvalError::runtime(line, "у пустой строки нет символа")),
    }
}

pub fn chr(code: i64, line: u32) -> EvalResult<char> {
    u32::try_from(code)
        .ok()
        .and_then(char::from_u32)
        .ok_or_else(|| EvalError::runtime(line, format!("число {code} не код символа")))
}

pub fn parse_int(text: &str, line: u32) -> EvalResult<i64> {
    let trimmed = text.trim();
    trimmed.parse::<i64>().map_err(|err| {
        use std::num::IntErrorKind;
        match err.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => {
                EvalError::runtime(line, format!("число не помещается в 64 бита: {trimmed}"))
            }
            _ => EvalError::runtime(line, format!("«{text}» не целое число")),
        }
    })
}

pub fn parse_float(text: &str, line: u32) -> EvalResult<f64> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| EvalError::runtime(line, format!("«{text}» не число")))
}

pub fn nums(text: &str, line: u32) -> EvalResult<Vec<i64>> {
    const MIN_MAG: u64 = i64::MIN.unsigned_abs();
    const MAX_MAG: u64 = i64::MAX as u64;
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() {
            let mut end = index + 1;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            let negative = index > 0
                && chars[index - 1] == '-'
                && (index < 2 || !chars[index - 2].is_alphanumeric());
            let digits: String = chars[index..end].iter().collect();
            let value = match digits.parse::<u64>() {
                Ok(mag) if negative && mag == MIN_MAG => i64::MIN,
                Ok(mag) if negative && mag <= MAX_MAG => -(mag as i64),
                Ok(mag) if !negative && mag <= MAX_MAG => mag as i64,
                _ => {
                    return Err(EvalError::runtime(
                        line,
                        format!("число не помещается в 64 бита: {digits}"),
                    ));
                }
            };
            out.push(value);
            index = end;
        } else {
            index += 1;
        }
    }
    Ok(out)
}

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

pub fn in_range(x: i64, start: i64, stop: i64, inclusive: bool) -> bool {
    if inclusive {
        x >= start && x <= stop
    } else {
        x >= start && x < stop
    }
}

// ---------------------------------------------------------------------------
// Deduplicated rotation helpers (shared across all 5 builtin/method forms)
// ---------------------------------------------------------------------------

fn check_rotate_dir(dir: i64, name: &str, line: u32) -> EvalResult<()> {
    if dir == DIR_LEFT || dir == DIR_RIGHT {
        Ok(())
    } else {
        Err(EvalError::runtime(
            line,
            format!(
                "{name}: направление dir должно быть LEFT/FORWARD (-1) или RIGHT/BACK (1), получено {dir}"
            ),
        ))
    }
}

pub fn rotate_left_amount(
    len: usize,
    k: i64,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<usize> {
    check_rotate_dir(dir, name, line)?;
    if len == 0 {
        return Ok(0);
    }
    let shift = if dir == DIR_LEFT {
        k as i128
    } else {
        -(k as i128)
    };
    Ok(shift.rem_euclid(len as i128) as usize)
}

pub fn find_rotate_to_val(
    xs: &[Value],
    target: &Value,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<Option<(usize, i64)>> {
    check_rotate_dir(dir, name, line)?;
    if xs.is_empty() {
        return Ok(None);
    }
    let n = xs.len();
    for steps in 1..=n {
        let idx = if dir == DIR_LEFT {
            steps % n
        } else {
            n - steps
        };
        if xs[idx].aoc_eq(target) {
            return Ok(Some((idx, steps as i64)));
        }
    }
    Ok(None)
}

pub fn find_rotate_to_char(
    chars: &[char],
    target: char,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<Option<(usize, i64)>> {
    check_rotate_dir(dir, name, line)?;
    if chars.is_empty() {
        return Ok(None);
    }
    let n = chars.len();
    for steps in 1..=n {
        let idx = if dir == DIR_LEFT {
            steps % n
        } else {
            n - steps
        };
        if chars[idx] == target {
            return Ok(Some((idx, steps as i64)));
        }
    }
    Ok(None)
}

pub fn rotate_val(val: Value, k: i64, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => {
            let shift = rotate_left_amount(rc.len(), k, dir, "rotate", line)?;
            let mut xs = Rc::unwrap_or_clone(rc);
            xs.rotate_left(shift);
            Ok(Value::list(xs))
        }
        Value::Str(s) => {
            let mut chars: Vec<char> = s.chars().collect();
            let shift = rotate_left_amount(chars.len(), k, dir, "rotate", line)?;
            chars.rotate_left(shift);
            Ok(Value::str(chars.into_iter().collect::<String>()))
        }
        _ => Err(EvalError::runtime(line, "rotate требует список или строку")),
    }
}

pub fn rotate_to_val(val: Value, target: &Value, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => match find_rotate_to_val(&rc, target, dir, "rotate_to", line)? {
            Some((idx, steps)) => {
                let mut xs = Rc::unwrap_or_clone(rc);
                xs.rotate_left(idx);
                Ok(Value::tuple(vec![Value::list(xs), Value::Int(steps)]))
            }
            None => Ok(Value::tuple(vec![Value::list(Vec::new()), Value::Int(0)])),
        },
        Value::Str(s) => {
            let ch = target.as_char(line)?;
            let mut chars: Vec<char> = s.chars().collect();
            match find_rotate_to_char(&chars, ch, dir, "rotate_to", line)? {
                Some((idx, steps)) => {
                    chars.rotate_left(idx);
                    Ok(Value::tuple(vec![
                        Value::str(chars.into_iter().collect::<String>()),
                        Value::Int(steps),
                    ]))
                }
                None => Ok(Value::tuple(vec![Value::str(String::new()), Value::Int(0)])),
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate_to требует список или строку",
        )),
    }
}

pub fn rotate_val_in_place(val: &mut Value, k: i64, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => {
            let shift = rotate_left_amount(rc.len(), k, dir, "rotate!", line)?;
            if shift != 0 {
                Rc::make_mut(rc).rotate_left(shift);
            }
            Ok(Value::Unit)
        }
        Value::Str(rc) => {
            let mut chars: Vec<char> = rc.chars().collect();
            let shift = rotate_left_amount(chars.len(), k, dir, "rotate!", line)?;
            chars.rotate_left(shift);
            *Rc::make_mut(rc) = chars.into_iter().collect();
            Ok(Value::Unit)
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate! требует список или строку",
        )),
    }
}

pub fn rotate_to_val_in_place(
    val: &mut Value,
    target: &Value,
    dir: i64,
    line: u32,
) -> EvalResult<Value> {
    match val {
        Value::List(rc) => match find_rotate_to_val(rc, target, dir, "rotate_to!", line)? {
            Some((idx, steps)) => {
                if idx != 0 {
                    Rc::make_mut(rc).rotate_left(idx);
                }
                Ok(Value::Int(steps))
            }
            None => {
                if !rc.is_empty() {
                    Rc::make_mut(rc).clear();
                }
                Ok(Value::Int(0))
            }
        },
        Value::Str(rc) => {
            let ch = target.as_char(line)?;
            let mut chars: Vec<char> = rc.chars().collect();
            match find_rotate_to_char(&chars, ch, dir, "rotate_to!", line)? {
                Some((idx, steps)) => {
                    chars.rotate_left(idx);
                    *Rc::make_mut(rc) = chars.into_iter().collect();
                    Ok(Value::Int(steps))
                }
                None => {
                    if !rc.is_empty() {
                        Rc::make_mut(rc).clear();
                    }
                    Ok(Value::Int(0))
                }
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate_to! требует список или строку",
        )),
    }
}

// ---------------------------------------------------------------------------
// Set / list algebra
// ---------------------------------------------------------------------------

pub fn list_exclude(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if !in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_intersect(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_unique(xs: &[Value]) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in xs {
        if seen.insert(OrdValue(x.clone())) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_symdiff(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_a: BTreeSet<OrdValue> = a.iter().cloned().map(OrdValue).collect();
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if !in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    for x in b {
        let k = OrdValue(x.clone());
        if !in_a.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Sequence helpers
// ---------------------------------------------------------------------------

pub fn most_or_least_common_list(
    xs: &[Value],
    limit: Option<i64>,
    descending: bool,
    name: &str,
    line: u32,
) -> EvalResult<Vec<Value>> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: число элементов не может быть отрицательным: {n}"),
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut positions: BTreeMap<OrdValue, usize> = BTreeMap::new();
    let mut entries: Vec<(Value, i64)> = Vec::new();
    for x in xs {
        let key = OrdValue(x.clone());
        if let Some(&idx) = positions.get(&key) {
            entries[idx].1 += 1;
        } else {
            let idx = entries.len();
            positions.insert(key, idx);
            entries.push((x.clone(), 1));
        }
    }
    if descending {
        entries.sort_by_key(|e| Reverse(e.1));
    } else {
        entries.sort_by_key(|e| e.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries
        .into_iter()
        .map(|(v, c)| Value::tuple(vec![v, Value::Int(c)]))
        .collect())
}

pub fn most_or_least_common_dict(
    map: &BTreeMap<OrdValue, Value>,
    limit: Option<i64>,
    descending: bool,
    name: &str,
    line: u32,
) -> EvalResult<Vec<Value>> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: число элементов не может быть отрицательным: {n}"),
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut entries: Vec<(Value, i64)> = Vec::with_capacity(map.len());
    for (k, v) in map {
        entries.push((k.0.clone(), v.as_int(line)?));
    }
    if descending {
        entries.sort_by_key(|e| Reverse(e.1));
    } else {
        entries.sort_by_key(|e| e.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries
        .into_iter()
        .map(|(k, v)| Value::tuple(vec![k, Value::Int(v)]))
        .collect())
}

// ---------------------------------------------------------------------------
// Combinatorics (with step-limit, call-depth, and allocation charging)
// ---------------------------------------------------------------------------

fn binom_u128_bounded(n: u128, k: u128) -> Option<u128> {
    if k > n {
        return Some(0);
    }
    let k_eff = k.min(n - k);
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = n - i + 1;
        let g = gcd_u128(res, i);
        res = (res / g).checked_mul(num / (i / g))?;
        if res > usize::MAX as u128 {
            return None;
        }
    }
    Some(res)
}

fn comb_output_bytes_u128(count: Option<u128>, k: u128, extra_bytes: u128) -> usize {
    let total = count.and_then(|c| {
        let cells = c.checked_mul(k.checked_add(1)?)?;
        let elem_bytes = cells.checked_mul(size_of::<Value>() as u128)?;
        elem_bytes.checked_add(extra_bytes)
    });
    total
        .and_then(|b| usize::try_from(b).ok())
        .unwrap_or(usize::MAX)
}

fn binom_bounded(n: usize, k: usize) -> Option<usize> {
    if k > n {
        return Some(0);
    }
    let k_eff = k.min(n - k);
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = (n - i + 1) as u128;
        let den = i as u128;
        let g = gcd_u128(res, den);
        res = (res / g).checked_mul(num / (den / g))?;
        if res > usize::MAX as u128 {
            return None;
        }
    }
    usize::try_from(res).ok()
}

fn comb_output_bytes(count: Option<usize>, k: usize) -> usize {
    count
        .and_then(|c| c.checked_mul(k.saturating_add(1)))
        .and_then(|cells| cells.checked_mul(size_of::<Value>()))
        .unwrap_or(usize::MAX)
}

pub fn permutations(
    xs: &[Value],
    k: Option<i64>,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let k_usize = match k {
        None => xs.len(),
        Some(kv) => {
            if kv < 0 {
                return Err(EvalError::runtime(
                    line,
                    format!("permutations: отрицательная длина {kv}"),
                ));
            }
            let Ok(ku) = usize::try_from(kv) else {
                return Ok(Vec::new());
            };
            if ku > xs.len() {
                return Ok(Vec::new());
            }
            ku
        }
    };
    if k_usize == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if k_usize > MAX_CALL_DEPTH as usize {
        return Err(EvalError::runtime(
            line,
            format!("permutations: превышена максимальная глубина ({MAX_CALL_DEPTH})"),
        ));
    }
    let mut perm_count: Option<usize> = Some(1);
    for i in 0..k_usize {
        perm_count = perm_count.and_then(|c| c.checked_mul(xs.len() - i));
        if perm_count.is_none_or(|c| c > MAX_SINGLE_ALLOC_BYTES / size_of::<Value>()) {
            perm_count = None;
            break;
        }
    }
    reserve(comb_output_bytes(perm_count, k_usize), "permutations", line)?;

    let mut out = Vec::with_capacity(perm_count.unwrap_or(0));
    let mut used = vec![false; xs.len()];
    let mut current = Vec::with_capacity(k_usize);
    fn go(
        xs: &[Value],
        k: usize,
        used: &mut [bool],
        current: &mut Vec<Value>,
        out: &mut Vec<Value>,
        tick: &mut impl FnMut() -> EvalResult<()>,
    ) -> EvalResult<()> {
        if current.len() == k {
            tick()?;
            out.push(Value::list(current.clone()));
            return Ok(());
        }
        for i in 0..xs.len() {
            if !used[i] {
                used[i] = true;
                current.push(xs[i].clone());
                go(xs, k, used, current, out, tick)?;
                current.pop();
                used[i] = false;
            }
        }
        Ok(())
    }
    go(xs, k_usize, &mut used, &mut current, &mut out, tick)?;
    Ok(out)
}

fn push_combinations(
    xs: &[Value],
    k: usize,
    out: &mut Vec<Value>,
    tick: &mut impl FnMut() -> EvalResult<()>,
) -> EvalResult<()> {
    let n = xs.len();
    if k > n {
        return Ok(());
    }
    if k == 0 {
        tick()?;
        out.push(Value::list(Vec::new()));
        return Ok(());
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        tick()?;
        out.push(Value::list(idx.iter().map(|&i| xs[i].clone()).collect()));
        let mut pos = k;
        while pos > 0 && idx[pos - 1] == n - k + pos - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        idx[pos - 1] += 1;
        for j in pos..k {
            idx[j] = idx[j - 1] + 1;
        }
    }
    Ok(())
}

pub fn combinations(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("combinations: отрицательная длина {k}"),
        ));
    }
    let Ok(ku) = usize::try_from(k) else {
        return Ok(Vec::new());
    };
    if ku > xs.len() {
        return Ok(Vec::new());
    }
    let count = binom_bounded(xs.len(), ku);
    reserve(comb_output_bytes(count, ku), "combinations", line)?;
    let mut out = Vec::with_capacity(count.unwrap_or(0));
    push_combinations(xs, ku, &mut out, tick)?;
    Ok(out)
}

pub fn comb_rep(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("comb_rep: отрицательная длина {k}"),
        ));
    }
    if k == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k_u = k as u128;
    let n = xs.len();
    let count = if n == 1 {
        Some(1u128)
    } else {
        (n as u128)
            .checked_add(k_u)
            .and_then(|s| s.checked_sub(1))
            .and_then(|top| binom_u128_bounded(top, k_u))
    };
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let total_bytes = comb_output_bytes_u128(count, k_u, idx_bytes);
    reserve(total_bytes, "comb_rep", line)?;
    let ku = usize::try_from(k_u)
        .map_err(|_| EvalError::runtime(line, "comb_rep: превышен лимит памяти (1 ГиБ)"))?;
    let cap = count.and_then(|c| usize::try_from(c).ok()).unwrap_or(0);

    let mut out = Vec::with_capacity(cap);
    let mut idx = vec![0usize; ku];
    loop {
        tick()?;
        out.push(Value::list(
            idx.iter()
                .map(|&i| xs[i].clone().fork_if_shared())
                .collect(),
        ));
        let mut pos = ku;
        while pos > 0 && idx[pos - 1] == n - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        let next = idx[pos - 1] + 1;
        for slot in &mut idx[(pos - 1)..ku] {
            *slot = next;
        }
    }
    Ok(out)
}

pub fn choices(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("choices: отрицательная длина {k}"),
        ));
    }
    if k == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k_u = k as u128;
    let n = xs.len();
    let count = if n == 1 {
        Some(1u128)
    } else {
        u32::try_from(k_u)
            .ok()
            .and_then(|exp| (n as u128).checked_pow(exp))
    };
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let total_bytes = comb_output_bytes_u128(count, k_u, idx_bytes);
    reserve(total_bytes, "choices", line)?;
    let ku = usize::try_from(k_u)
        .map_err(|_| EvalError::runtime(line, "choices: превышен лимит памяти (1 ГиБ)"))?;
    let cap = count.and_then(|c| usize::try_from(c).ok()).unwrap_or(0);

    let mut out = Vec::with_capacity(cap);
    let mut idx = vec![0usize; ku];
    loop {
        tick()?;
        out.push(Value::list(
            idx.iter()
                .map(|&i| xs[i].clone().fork_if_shared())
                .collect(),
        ));
        let mut pos = ku;
        while pos > 0 {
            idx[pos - 1] += 1;
            if idx[pos - 1] < n {
                break;
            }
            idx[pos - 1] = 0;
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
    }
    Ok(out)
}

pub fn subsets(
    xs: &[Value],
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let n = xs.len();
    let count = u32::try_from(n)
        .ok()
        .and_then(|bits| 1usize.checked_shl(bits));
    let bytes = count
        .and_then(|count| {
            let headers = count.checked_mul(size_of::<Value>() + size_of::<Vec<Value>>())?;
            let elements = (count / 2)
                .checked_mul(n)?
                .checked_mul(size_of::<Value>())?;
            headers.checked_add(elements)
        })
        .unwrap_or(usize::MAX);
    const MAX_SUBSETS_BYTES: usize = 64 * 1024 * 1024;
    if bytes > MAX_SUBSETS_BYTES {
        return Err(EvalError::runtime(
            line,
            format!("subsets: слишком длинный список ({n}), результат превышает 64 МиБ"),
        ));
    }
    reserve(bytes, "subsets", line)?;
    let mut out = Vec::with_capacity(count.unwrap_or(0));
    for k in 0..=xs.len() {
        push_combinations(xs, k, &mut out, tick)?;
    }
    Ok(out)
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub fn choose(n: i64, k: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("choose: отрицательное n ({n})"),
        ));
    }
    if k < 0 || k > n {
        return Ok(0);
    }
    let k_eff = k.min(n - k) as u128;
    let n_u = n as u128;
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = n_u - i + 1;
        let g = gcd_u128(res, i);
        let d = i / g;
        res = (res / g).checked_mul(num / d).ok_or_else(|| {
            EvalError::runtime(line, format!("choose({n}, {k}): переполнение i64"))
        })?;
        if res > i64::MAX as u128 {
            return Err(EvalError::runtime(
                line,
                format!("choose({n}, {k}): переполнение i64"),
            ));
        }
    }
    Ok(res as i64)
}

pub fn factorial(n: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("factorial: отрицательный аргумент {n}"),
        ));
    }
    let mut acc: i64 = 1;
    for i in 2..=n {
        acc = acc
            .checked_mul(i)
            .ok_or_else(|| EvalError::runtime(line, format!("factorial({n}): переполнение i64")))?;
    }
    Ok(acc)
}

// ---------------------------------------------------------------------------
// Number theory, linear systems, geometry
// ---------------------------------------------------------------------------

pub fn gcd(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    let g = gcd_u128(a.unsigned_abs() as u128, b.unsigned_abs() as u128);
    i64::try_from(g)
        .map_err(|_| EvalError::runtime(line, "gcd: результат не помещается в целое число"))
}

pub fn lcm(xs: &[i64], line: u32) -> EvalResult<i64> {
    if xs.contains(&0) {
        return Ok(0);
    }
    let mut result = 1i64;
    for &value in xs {
        let value = value.checked_abs().ok_or_else(|| {
            EvalError::runtime(line, "lcm: результат не помещается в целое число")
        })?;
        let g = gcd(result, value, line)?;
        result = (result / g).checked_mul(value).ok_or_else(|| {
            EvalError::runtime(line, "lcm: результат не помещается в целое число")
        })?;
    }
    Ok(result)
}

pub fn mod_pow(a: i64, e: i64, m: i64, line: u32) -> EvalResult<i64> {
    if m <= 0 {
        return Err(EvalError::runtime(
            line,
            format!("mod_pow: модуль должен быть положительным, получено {m}"),
        ));
    }
    if e < 0 {
        return Err(EvalError::runtime(
            line,
            format!("mod_pow: степень не может быть отрицательной: {e}"),
        ));
    }
    let m128 = m as i128;
    let mut result: i128 = 1 % m128;
    let mut base: i128 = (a as i128).rem_euclid(m128);
    let mut exp = e as u64;
    while exp > 0 {
        if exp & 1 == 1 {
            result = result * base % m128;
        }
        base = base * base % m128;
        exp >>= 1;
    }
    Ok(result as i64)
}

pub fn mod_inv(a: i64, m: i64) -> Option<i64> {
    if m <= 0 {
        return None;
    }
    let m128 = m as i128;
    mod_inv128((a as i128).rem_euclid(m128), m128).map(|v| v as i64)
}

fn mod_inv128(a: i128, m: i128) -> Option<i128> {
    let (mut old_r, mut r) = (a.rem_euclid(m), m);
    let (mut old_s, mut s) = (1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    (old_r == 1).then(|| old_s.rem_euclid(m))
}

pub fn crt(r1: i64, m1: i64, r2: i64, m2: i64) -> Option<(i64, i64)> {
    let (m1, m2) = ((m1 as i128).abs(), (m2 as i128).abs());
    if m1 == 0 || m2 == 0 {
        return None;
    }
    let g = gcd_u128(m1.unsigned_abs(), m2.unsigned_abs()) as i128;
    let (a, b) = ((r1 as i128).rem_euclid(m1), (r2 as i128).rem_euclid(m2));
    if (b - a).rem_euclid(g) != 0 {
        return None;
    }
    let lcm = (m1 / g).checked_mul(m2)?;
    let lcm_i64 = i64::try_from(lcm).ok()?;
    let diff = (b - a).div_euclid(g);
    let (m1g, m2g) = (m1 / g, m2 / g);
    let inverse = mod_inv128(m1g, m2g)?;
    let t = diff.rem_euclid(m2g) * inverse % m2g;
    let x = (a + m1 * t).rem_euclid(lcm);
    Some((x as i64, lcm_i64))
}

pub fn digits(n: i64, base: i64, line: u32) -> EvalResult<Vec<i64>> {
    if base < 2 {
        return Err(EvalError::runtime(
            line,
            format!("digits: основание должно быть не меньше 2, получено {base}"),
        ));
    }
    let b = base as u64;
    let mut value = n.unsigned_abs();
    if value == 0 {
        return Ok(vec![0]);
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push((value % b) as i64);
        value /= b;
    }
    out.reverse();
    Ok(out)
}

pub fn from_digits(ds: &[i64], base: i64, line: u32) -> EvalResult<i64> {
    if base < 2 {
        return Err(EvalError::runtime(
            line,
            format!("from_digits: основание должно быть не меньше 2, получено {base}"),
        ));
    }
    let mut acc = 0i64;
    for &d in ds {
        acc = acc
            .checked_mul(base)
            .and_then(|v| v.checked_add(d))
            .ok_or_else(|| EvalError::runtime(line, "from_digits: переполнение целого числа"))?;
    }
    Ok(acc)
}

pub fn isqrt(n: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("isqrt: корень из отрицательного числа {n}"),
        ));
    }
    Ok((n as u64).isqrt() as i64)
}

pub fn clamp_int(x: i64, lo: i64, hi: i64, line: u32) -> EvalResult<i64> {
    if lo > hi {
        return Err(EvalError::runtime(
            line,
            format!("clamp: нижняя граница {lo} больше верхней {hi}"),
        ));
    }
    Ok(x.clamp(lo, hi))
}

pub fn clamp_float(x: f64, lo: f64, hi: f64, line: u32) -> EvalResult<f64> {
    if lo > hi {
        return Err(EvalError::runtime(
            line,
            format!("clamp: нижняя граница {lo} больше верхней {hi}"),
        ));
    }
    if lo.is_nan() || hi.is_nan() {
        return Err(EvalError::runtime(line, "clamp: границы не могут быть NaN"));
    }
    Ok(if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    })
}

pub fn solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if a.len() != n || a.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, value)| {
            let mut extended = row.clone();
            extended.push(*value);
            extended
        })
        .collect();
    let mut scales: Vec<f64> = a
        .iter()
        .map(|row| row.iter().fold(0.0_f64, |scale, x| scale.max(x.abs())))
        .collect();
    if scales.contains(&0.0) {
        return None;
    }
    for column in 0..n {
        let relative = |row: usize| m[row][column].abs() / scales[row];
        let pivot = (column..n).max_by(|&x, &y| relative(x).total_cmp(&relative(y)))?;
        if relative(pivot) <= f64::EPSILON * n as f64 {
            return None;
        }
        m.swap(column, pivot);
        scales.swap(column, pivot);
        let divisor = m[column][column];
        for value in &mut m[column] {
            *value /= divisor;
        }
        let pivot_row = m[column].clone();
        for (index, row) in m.iter_mut().enumerate() {
            if index == column {
                continue;
            }
            let factor = row[column];
            for (k, value) in row.iter_mut().enumerate().skip(column) {
                *value -= factor * pivot_row[k];
            }
        }
    }
    Some((0..n).map(|i| m[i][n]).collect())
}

pub fn extrapolate(ys: &[f64], x: f64) -> f64 {
    let mut total = 0.0;
    for (i, yi) in ys.iter().enumerate() {
        let mut term = *yi;
        for j in 0..ys.len() {
            if i != j {
                term *= (x - j as f64) / (i as f64 - j as f64);
            }
        }
        total += term;
    }
    total
}

fn shoelace_sum(points: &[(i64, i64)]) -> (i64, i128) {
    let (mut high, mut low) = (0i64, 0i128);
    if points.len() < 3 {
        return (0, 0);
    }
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let cross = i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1);
        let (next, overflow) = low.overflowing_add(cross);
        if overflow {
            high += if cross < 0 { -1 } else { 1 };
        }
        low = next;
    }
    (high, low)
}

pub fn shoelace2(points: &[(i64, i64)], line: u32) -> EvalResult<i64> {
    let (high, low) = shoelace_sum(points);
    if high == 0
        && let Ok(area) = i64::try_from(low.unsigned_abs())
    {
        return Ok(area);
    }
    Err(EvalError::runtime(
        line,
        "shoelace2: удвоенная площадь не помещается в i64",
    ))
}

pub fn shoelace(points: &[(i64, i64)]) -> f64 {
    let (high, low) = shoelace_sum(points);
    (high as f64 * 2f64.powi(128) + low as f64).abs() / 2.0
}

pub fn manhattan2(p: (i64, i64), q: (i64, i64), line: u32) -> EvalResult<i64> {
    let total = u128::from(p.0.abs_diff(q.0)) + u128::from(p.1.abs_diff(q.1));
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "manhattan: расстояние не помещается в i64"))
}

pub fn manhattan3(p: (i64, i64, i64), q: (i64, i64, i64), line: u32) -> EvalResult<i64> {
    let total = u128::from(p.0.abs_diff(q.0))
        + u128::from(p.1.abs_diff(q.1))
        + u128::from(p.2.abs_diff(q.2));
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "manhattan: расстояние не помещается в i64"))
}

// ---------------------------------------------------------------------------
// Graphs & intervals
// ---------------------------------------------------------------------------

pub fn build_graph(edges: &[(OrdValue, OrdValue)], directed: bool) -> BTreeMap<OrdValue, Value> {
    let mut adj: BTreeMap<OrdValue, Vec<Value>> = BTreeMap::new();
    let mut seen: BTreeMap<OrdValue, BTreeSet<OrdValue>> = BTreeMap::new();
    for (u, v) in edges {
        let u_list = adj.entry(u.clone()).or_default();
        if seen.entry(u.clone()).or_default().insert(v.clone()) {
            u_list.push(v.0.clone());
        }
        if directed {
            adj.entry(v.clone()).or_default();
        } else {
            let v_list = adj.entry(v.clone()).or_default();
            if seen.entry(v.clone()).or_default().insert(u.clone()) {
                v_list.push(u.0.clone());
            }
        }
    }
    adj.into_iter().map(|(k, v)| (k, Value::list(v))).collect()
}

pub fn build_wgraph(
    edges: &[(OrdValue, OrdValue, i64)],
    directed: bool,
) -> BTreeMap<OrdValue, Value> {
    let mut adj: BTreeMap<OrdValue, Vec<Value>> = BTreeMap::new();
    for (u, v, w) in edges {
        adj.entry(u.clone())
            .or_default()
            .push(Value::tuple(vec![v.0.clone(), Value::Int(*w)]));
        if directed {
            adj.entry(v.clone()).or_default();
        } else if u != v {
            adj.entry(v.clone())
                .or_default()
                .push(Value::tuple(vec![u.0.clone(), Value::Int(*w)]));
        }
    }
    adj.into_iter().map(|(k, v)| (k, Value::list(v))).collect()
}

pub fn toposort(
    nodes: &[OrdValue],
    edges: &BTreeMap<OrdValue, Vec<OrdValue>>,
    tick: &mut impl FnMut() -> EvalResult<()>,
) -> EvalResult<Option<Vec<Value>>> {
    let node_set: BTreeSet<OrdValue> = nodes.iter().cloned().collect();
    let mut degree: BTreeMap<OrdValue, usize> = node_set.iter().map(|v| (v.clone(), 0)).collect();
    for (u, targets) in edges {
        if !node_set.contains(u) {
            continue;
        }
        for w in targets {
            if let Some(d) = degree.get_mut(w) {
                *d += 1;
            }
        }
    }
    let mut ready: BinaryHeap<Reverse<OrdValue>> = degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(v, _)| Reverse(v.clone()))
        .collect();
    let mut order = Vec::with_capacity(node_set.len());
    while let Some(Reverse(v)) = ready.pop() {
        tick()?;
        order.push(v.0.clone());
        if let Some(targets) = edges.get(&v) {
            for w in targets {
                if let Some(d) = degree.get_mut(w) {
                    *d -= 1;
                    if *d == 0 {
                        ready.push(Reverse(w.clone()));
                    }
                }
            }
        }
    }
    Ok((order.len() == node_set.len()).then_some(order))
}

fn intersect_sorted(a: &[usize], b: &[usize]) -> Vec<usize> {
    if a.len() > b.len() {
        return intersect_sorted(b, a);
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

fn count_intersect_sorted(a: &[usize], b: &[usize]) -> usize {
    if a.len() > b.len() {
        return count_intersect_sorted(b, a);
    }
    let mut count = 0;
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                count += 1;
                i += 1;
                j += 1;
            }
        }
    }
    count
}

pub fn max_clique(
    adj: &BTreeMap<OrdValue, Vec<OrdValue>>,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let mut node_set: BTreeSet<OrdValue> = BTreeSet::new();
    for (u, neighbors) in adj {
        node_set.insert(u.clone());
        for v in neighbors {
            node_set.insert(v.clone());
        }
    }
    let nodes: Vec<OrdValue> = node_set.into_iter().collect();
    let n = nodes.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut adj_idx: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (u, neighbors) in adj {
        let ui = nodes.binary_search(u).expect("node exists");
        for v in neighbors {
            let vi = nodes.binary_search(v).expect("node exists");
            if ui != vi {
                adj_idx[ui].push(vi);
                adj_idx[vi].push(ui);
            }
        }
    }
    for list in &mut adj_idx {
        list.sort_unstable();
        list.dedup();
    }

    struct BkCtx<'a, F> {
        adj: &'a [Vec<usize>],
        best: Vec<usize>,
        line: u32,
        tick: &'a mut F,
    }

    impl<F: FnMut() -> EvalResult<()>> BkCtx<'_, F> {
        fn run(
            &mut self,
            r: &mut Vec<usize>,
            mut p: Vec<usize>,
            mut x: Vec<usize>,
            depth: u32,
        ) -> EvalResult<()> {
            if depth > MAX_CALL_DEPTH {
                return Err(EvalError::runtime(
                    self.line,
                    format!(
                        "max_clique: превышена максимальная глубина вызовов ({MAX_CALL_DEPTH})"
                    ),
                ));
            }
            (self.tick)()?;
            if r.len() + p.len() <= self.best.len() {
                return Ok(());
            }
            if p.is_empty() {
                if x.is_empty() && r.len() > self.best.len() {
                    self.best = r.clone();
                }
                return Ok(());
            }
            let mut pivot = p[0];
            let mut max_common = count_intersect_sorted(&p, &self.adj[pivot]);
            for &u in p.iter().skip(1).chain(x.iter()) {
                let common = count_intersect_sorted(&p, &self.adj[u]);
                if common > max_common {
                    max_common = common;
                    pivot = u;
                }
            }
            let pivot_neighbors = &self.adj[pivot];
            let candidates: Vec<usize> = p
                .iter()
                .copied()
                .filter(|v| pivot_neighbors.binary_search(v).is_err())
                .collect();
            for v in candidates {
                r.push(v);
                let next_p = intersect_sorted(&p, &self.adj[v]);
                let next_x = intersect_sorted(&x, &self.adj[v]);
                self.run(r, next_p, next_x, depth + 1)?;
                r.pop();
                if let Ok(idx) = p.binary_search(&v) {
                    p.remove(idx);
                }
                if let Err(idx) = x.binary_search(&v) {
                    x.insert(idx, v);
                }
                if r.len() + p.len() <= self.best.len() {
                    return Ok(());
                }
            }
            Ok(())
        }
    }

    let mut r = Vec::new();
    let p: Vec<usize> = (0..n).collect();
    let x = Vec::new();
    let mut ctx = BkCtx {
        adj: &adj_idx,
        best: Vec::new(),
        line,
        tick,
    };
    ctx.run(&mut r, p, x, 1)?;
    ctx.best.sort_unstable();
    Ok(ctx.best.into_iter().map(|i| nodes[i].0.clone()).collect())
}

pub fn merge_intervals(ivs: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut sorted: Vec<(i64, i64)> = ivs.iter().copied().filter(|&(lo, hi)| lo < hi).collect();
    sorted.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (lo, hi) in sorted {
        match out.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

pub fn subtract_intervals(from: &[(i64, i64)], what: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let base = merge_intervals(from);
    let sub = merge_intervals(what);
    let mut out = Vec::new();
    let mut j = 0;
    for (mut lo, hi) in base {
        while j < sub.len() && sub[j].1 <= lo {
            j += 1;
        }
        while j < sub.len() && sub[j].0 < hi {
            let (slo, shi) = sub[j];
            if lo < slo {
                out.push((lo, slo));
            }
            if shi >= hi {
                lo = hi;
                break;
            }
            lo = shi;
            j += 1;
        }
        if lo < hi {
            out.push((lo, hi));
        }
    }
    out
}

pub fn covered_len(ivs: &[(i64, i64)], line: u32) -> EvalResult<i64> {
    let mut total = 0i128;
    for (lo, hi) in merge_intervals(ivs) {
        total += i128::from(hi) - i128::from(lo);
    }
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "covered_len: суммарная длина не помещается в i64"))
}

pub fn result_cost(distance: i128, algorithm: &str, line: u32) -> EvalResult<i64> {
    i64::try_from(distance).map_err(|_| {
        EvalError::runtime(
            line,
            format!("{algorithm}: стоимость пути не помещается в i64"),
        )
    })
}

pub fn result_distances(
    distances: BTreeMap<OrdValue, i128>,
    algorithm: &str,
    line: u32,
) -> EvalResult<BTreeMap<OrdValue, Value>> {
    distances
        .into_iter()
        .map(|(v, d)| Ok((v, Value::Int(result_cost(d, algorithm, line)?))))
        .collect()
}

pub fn divisors(
    n: i64,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<Vec<i64>> {
    if n <= 0 {
        return Err(EvalError::runtime(
            line,
            format!("divisors: число должно быть положительным, получено {n}"),
        ));
    }
    let val = n as u64;
    let root = val.isqrt();
    let mut small = Vec::new();
    let mut large = Vec::new();
    for d in 1..=root {
        if d & 0x3f == 0 {
            tick_n(64)?;
        }
        if val.is_multiple_of(d) {
            small.push(d as i64);
            let q = val / d;
            if q != d {
                large.push(q as i64);
            }
        }
    }
    small.extend(large.into_iter().rev());
    Ok(small)
}

fn kmp_period_len_val(xs: &[Value]) -> usize {
    let n = xs.len();
    if n == 0 {
        return 0;
    }
    let mut pi = vec![0usize; n];
    for i in 1..n {
        let mut j = pi[i - 1];
        while j > 0 && !xs[i].aoc_eq(&xs[j]) {
            j = pi[j - 1];
        }
        if xs[i].aoc_eq(&xs[j]) {
            j += 1;
        }
        pi[i] = j;
    }
    n - pi[n - 1]
}

fn kmp_period_len_char(xs: &[char]) -> usize {
    let n = xs.len();
    if n == 0 {
        return 0;
    }
    let mut pi = vec![0usize; n];
    for i in 1..n {
        let mut j = pi[i - 1];
        while j > 0 && xs[i] != xs[j] {
            j = pi[j - 1];
        }
        if xs[i] == xs[j] {
            j += 1;
        }
        pi[i] = j;
    }
    n - pi[n - 1]
}

pub fn period_len_val(
    seq: &Value,
    wild: Option<&Value>,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<i64> {
    match seq {
        Value::List(xs) => match wild {
            None => Ok(kmp_period_len_val(xs) as i64),
            Some(w) => {
                let n = xs.len();
                if n == 0 {
                    return Ok(0);
                }
                let known: Vec<usize> = xs
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| !x.aoc_eq(w))
                    .map(|(i, _)| i)
                    .collect();
                if known.is_empty() {
                    return Ok(1);
                }
                let mut stamp = vec![(0usize, 0usize); n];
                let mut batch: u32 = 0;
                for k in 1..=n {
                    batch = batch.wrapping_add(1);
                    if batch & 0x3f == 0 {
                        tick_n(64)?;
                    }
                    let mut ok = true;
                    for &idx in &known {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let r = idx % k;
                        if stamp[r].0 != k {
                            stamp[r] = (k, idx);
                        } else if !xs[stamp[r].1].aoc_eq(&xs[idx]) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        return Ok(k as i64);
                    }
                }
                Ok(n as i64)
            }
        },
        Value::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            match wild {
                None => Ok(kmp_period_len_char(&chars) as i64),
                Some(w_val) => {
                    let w = w_val.as_char(line)?;
                    let n = chars.len();
                    if n == 0 {
                        return Ok(0);
                    }
                    let known: Vec<usize> = chars
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c != w)
                        .map(|(i, _)| i)
                        .collect();
                    if known.is_empty() {
                        return Ok(1);
                    }
                    let mut stamp = vec![(0usize, 0usize); n];
                    let mut batch: u32 = 0;
                    for k in 1..=n {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let mut ok = true;
                        for &idx in &known {
                            batch = batch.wrapping_add(1);
                            if batch & 0x3f == 0 {
                                tick_n(64)?;
                            }
                            let r = idx % k;
                            if stamp[r].0 != k {
                                stamp[r] = (k, idx);
                            } else if chars[stamp[r].1] != chars[idx] {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            return Ok(k as i64);
                        }
                    }
                    Ok(n as i64)
                }
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "period_len требует список или строку",
        )),
    }
}

pub fn period_val(
    seq: &Value,
    wild: Option<&Value>,
    fill: Option<&Value>,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<Value> {
    match seq {
        Value::List(xs) => match wild {
            None => {
                let k = kmp_period_len_val(xs);
                Ok(Value::list(xs[..k].to_vec()))
            }
            Some(w) => {
                let n = xs.len();
                if n == 0 {
                    return Ok(Value::list(Vec::new()));
                }
                let fallback = fill.unwrap_or(w);
                let known: Vec<usize> = xs
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| !x.aoc_eq(w))
                    .map(|(i, _)| i)
                    .collect();
                if known.is_empty() {
                    return Ok(Value::list(vec![fallback.clone()]));
                }
                let mut stamp = vec![(0usize, 0usize); n];
                let mut batch: u32 = 0;
                for k in 1..=n {
                    batch = batch.wrapping_add(1);
                    if batch & 0x3f == 0 {
                        tick_n(64)?;
                    }
                    let mut ok = true;
                    for &idx in &known {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let r = idx % k;
                        if stamp[r].0 != k {
                            stamp[r] = (k, idx);
                        } else if !xs[stamp[r].1].aoc_eq(&xs[idx]) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        let pat = (0..k)
                            .map(|r| {
                                if stamp[r].0 == k {
                                    xs[stamp[r].1].clone()
                                } else {
                                    fallback.clone()
                                }
                            })
                            .collect();
                        return Ok(Value::list(pat));
                    }
                }
                Ok(Value::list(xs.to_vec()))
            }
        },
        Value::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            match wild {
                None => {
                    let k = kmp_period_len_char(&chars);
                    Ok(Value::str(chars[..k].iter().collect::<String>()))
                }
                Some(w_val) => {
                    let w = w_val.as_char(line)?;
                    let fallback = match fill {
                        Some(f_val) => f_val.as_char(line)?,
                        None => w,
                    };
                    let n = chars.len();
                    if n == 0 {
                        return Ok(Value::str(String::new()));
                    }
                    let known: Vec<usize> = chars
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c != w)
                        .map(|(i, _)| i)
                        .collect();
                    if known.is_empty() {
                        return Ok(Value::str(fallback.to_string()));
                    }
                    let mut stamp = vec![(0usize, 0usize); n];
                    let mut batch: u32 = 0;
                    for k in 1..=n {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let mut ok = true;
                        for &idx in &known {
                            batch = batch.wrapping_add(1);
                            if batch & 0x3f == 0 {
                                tick_n(64)?;
                            }
                            let r = idx % k;
                            if stamp[r].0 != k {
                                stamp[r] = (k, idx);
                            } else if chars[stamp[r].1] != chars[idx] {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            let pat: String = (0..k)
                                .map(|r| {
                                    if stamp[r].0 == k {
                                        chars[stamp[r].1]
                                    } else {
                                        fallback
                                    }
                                })
                                .collect();
                            return Ok(Value::str(pat));
                        }
                    }
                    Ok(Value::str((**s).clone()))
                }
            }
        }
        _ => Err(EvalError::runtime(line, "period требует список или строку")),
    }
}
