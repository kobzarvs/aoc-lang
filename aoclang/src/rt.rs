//! Помощники сгенерированного кода: арифметика с проверками, остановка с номером строки, таймер.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub use crate::rect::{
    LoopRectCache, count_in_rect_point, count_in_rect_point_box, count_in_rect_set,
    count_in_rect_set_box, count_in_rect_slice, count_in_rect_slice_box, in_rect_point,
    in_rect_point_box, in_rect_set, in_rect_set_box, in_rect_slice, in_rect_slice_box,
};

static PROGRAM: OnceLock<&'static str> = OnceLock::new();

/// Имя программы для сообщений во время выполнения.
pub fn set_program(name: &'static str) {
    let _ = PROGRAM.set(name);
}

fn program() -> &'static str {
    PROGRAM.get().copied().unwrap_or("aoc")
}

/// Останавливает программу с сообщением и номером строки в блоке `aoc!`.
pub fn fail(line: u32, message: impl std::fmt::Display) -> ! {
    eprintln!("aoc! {}, строка {line}: {message}", program());
    std::process::exit(101)
}

pub fn check_unpack_len(actual: usize, expected: usize, line: u32) {
    if actual != expected {
        fail(
            line,
            format!("список нельзя разобрать на {expected} части: в нём {actual}"),
        );
    }
}

pub fn sign_float(x: f64) -> i64 {
    i64::from(x > 0.0) - i64::from(x < 0.0)
}

/// Деление нацело вниз, как в Python: `-7 / 2` — это `-4`. (`div_euclid` не подходит:
/// при отрицательном делителе он округляет частное к нулю.)
pub fn idiv(a: i64, b: i64, line: u32) -> i64 {
    if b == 0 {
        fail(line, "деление на ноль");
    }
    let quotient = a
        .checked_div(b)
        .unwrap_or_else(|| fail(line, "переполнение при делении"));
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        quotient - 1
    } else {
        quotient
    }
}

/// Остаток со знаком делителя, как в Python: `-7 % 3` — это `2`.
pub fn imod(a: i64, b: i64, line: u32) -> i64 {
    if b == 0 {
        fail(line, "деление на ноль");
    }
    if b == -1 {
        return 0;
    }
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        remainder + b
    } else {
        remainder
    }
}

pub fn int_abs(value: i64, line: u32) -> i64 {
    value
        .checked_abs()
        .unwrap_or_else(|| fail(line, "abs: результат не помещается в целое число"))
}

/// Верхняя граница исключается: i64::MAX при переходе к f64 округляется до 2^63.
pub fn rounded_int(value: f64, line: u32) -> i64 {
    if !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&value) {
        fail(line, "результат округления не помещается в целое число");
    }
    value as i64
}

/// Деление дробных чисел: деление на ноль останавливает программу.
pub fn fdiv(a: f64, b: f64, line: u32) -> f64 {
    try_fdiv(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_fdiv(a: f64, b: f64) -> Result<f64, &'static str> {
    if b == 0.0 {
        return Err("деление на ноль");
    }
    Ok(a / b)
}

/// Остаток со знаком делителя для дробных: `-7.5 % 2` — это `0.5`.
pub fn fmod(a: f64, b: f64, line: u32) -> f64 {
    try_fmod(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_fmod(a: f64, b: f64) -> Result<f64, &'static str> {
    if b == 0.0 {
        return Err("деление на ноль");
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

/// `a ** b` для целых: отрицательная степень допустима только у `1` и `-1`.
pub fn ipow(a: i64, b: i64, line: u32) -> i64 {
    try_ipow(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_ipow(a: i64, b: i64) -> Result<i64, &'static str> {
    if b >= 0 {
        return match a {
            1 => Ok(1),
            0 => Ok(if b == 0 { 1 } else { 0 }),
            -1 => Ok(if b % 2 == 0 { 1 } else { -1 }),
            _ => {
                let exp = u32::try_from(b).map_err(|_| "переполнение при возведении в степень")?;
                a.checked_pow(exp)
                    .ok_or("переполнение при возведении в степень")
            }
        };
    }
    match a {
        1 => Ok(1),
        -1 if b % 2 == 0 => Ok(1),
        -1 => Ok(-1),
        _ => Err("целое число нельзя возвести в отрицательную степень"),
    }
}

pub fn fpow(a: f64, b: f64) -> f64 {
    a.powf(b)
}

/// Соединение строк: `a + b`.
pub fn str_add(mut a: String, b: &str) -> String {
    a.push_str(b);
    a
}

use std::collections::{BTreeMap, BTreeSet};

/// Элемент списка по индексу языка: отрицательные считаются с конца, выход за границы останавливает.
pub fn at<T>(xs: &[T], index: i64, line: u32) -> &T {
    let len = xs.len() as i64;
    let position = if index < 0 { len + index } else { index };
    if position < 0 || position >= len {
        fail(line, format!("индекс {index} вне списка длины {len}"));
    }
    &xs[position as usize]
}

/// То же для записи: `xs[i] = v`.
pub fn at_mut<T>(xs: &mut [T], index: i64, line: u32) -> &mut T {
    let len = xs.len() as i64;
    let position = if index < 0 { len + index } else { index };
    if position < 0 || position >= len {
        fail(line, format!("индекс {index} вне списка длины {len}"));
    }
    &mut xs[position as usize]
}

/// Символ строки по индексу языка.
pub fn char_at(text: &str, index: i64, line: u32) -> char {
    let found = if index < 0 {
        usize::try_from(index.unsigned_abs() - 1)
            .ok()
            .and_then(|i| text.chars().rev().nth(i))
    } else {
        usize::try_from(index)
            .ok()
            .and_then(|i| text.chars().nth(i))
    };
    found.unwrap_or_else(|| {
        fail(
            line,
            format!("индекс {index} вне списка длины {}", text.chars().count()),
        )
    })
}

/// Значение словаря по ключу; отсутствие ключа останавливает программу.
pub fn dict_at<'a, K: Ord + std::fmt::Debug, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a V {
    map.get(key)
        .unwrap_or_else(|| fail(line, format!("в словаре нет ключа {key:?}")))
}

/// Изменяемая ссылка на значение словаря по ключу; отсутствие ключа останавливает программу.
pub fn dict_at_mut<'a, K: Ord + std::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a mut V {
    try_dict_at_mut(map, key).unwrap_or_else(|message| fail(line, message))
}

fn try_dict_at_mut<'a, K: Ord + std::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
) -> Result<&'a mut V, String> {
    map.get_mut(key)
        .ok_or_else(|| format!("в словаре нет ключа {key:?}"))
}

/// Запись `m[k] = v`: новый ключ добавляется.
pub fn dict_insert<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) {
    map.insert(key, value);
}

/// Разыменование необязательного значения оператором `!`.
pub fn unwrap_opt<T>(opt: Option<T>, line: u32) -> T {
    opt.unwrap_or_else(|| fail(line, "разыменование null через «!»"))
}

/// Чтение из словаря с ленивым значением по умолчанию: `m[k, default=expr]`.
pub fn dict_get_lazy<K: Ord, V: Clone>(
    map: &BTreeMap<K, V>,
    key: &K,
    default: impl FnOnce() -> V,
) -> V {
    match map.get(key) {
        Some(v) => v.clone(),
        None => default(),
    }
}

/// Изменяемая ссылка на запись словаря с ленивой вставкой значения по умолчанию.
pub fn dict_entry_mut<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    key: K,
    default: impl FnOnce() -> V,
) -> &mut V {
    map.entry(key).or_insert_with(default)
}

/// Побитовый сдвиг влево `a << b`; допустим сдвиг в диапазоне `0..64`.
pub fn ishl(a: i64, b: i64, line: u32) -> i64 {
    try_ishl(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_ishl(a: i64, b: i64) -> Result<i64, String> {
    if !(0..64).contains(&b) {
        return Err(format!("сдвиг влево на {b}: допустимо от 0 до 63"));
    }
    Ok(a.wrapping_shl(b as u32))
}

/// Побитовый сдвиг вправо `a >> b` (арифметический); допустим сдвиг в диапазоне `0..64`.
pub fn ishr(a: i64, b: i64, line: u32) -> i64 {
    try_ishr(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_ishr(a: i64, b: i64) -> Result<i64, String> {
    if !(0..64).contains(&b) {
        return Err(format!("сдвиг вправо на {b}: допустимо от 0 до 63"));
    }
    Ok(a.wrapping_shr(b as u32))
}

/// Потолок памяти одной массовой аллокации нативного рантайма (1 ГиБ).
pub const MAX_NATIVE_ALLOC_BYTES: u128 = 1u128 << 30;

pub(crate) fn try_check_alloc<T>(
    count: u128,
    extra_bytes: u128,
    op: &str,
) -> Result<usize, String> {
    let elem_size = (std::mem::size_of::<T>().max(1)) as u128;
    let total = count
        .checked_mul(elem_size)
        .and_then(|bytes| bytes.checked_add(extra_bytes));
    if total.is_none_or(|bytes| bytes > MAX_NATIVE_ALLOC_BYTES) {
        return Err(format!("{op}: превышен лимит памяти (1 ГиБ)"));
    }
    usize::try_from(count).map_err(|_| format!("{op}: превышен лимит памяти (1 ГиБ)"))
}

/// Проверяет, что выделение `count` элементов типа `T` (+ `extra_bytes`) укладывается в лимит
/// памяти нативного рантайма и `usize`, иначе останавливает программу с номером строки.
pub fn check_alloc_at<T>(count: u128, extra_bytes: u128, op: &str, line: u32) -> usize {
    try_check_alloc::<T>(count, extra_bytes, op).unwrap_or_else(|message| fail(line, message))
}

pub(crate) fn try_vec_with_capacity<T>(cap: usize, op: &str) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    out.try_reserve_exact(cap)
        .map_err(|_| format!("{op}: не удалось выделить память"))?;
    Ok(out)
}

fn try_range_vec(start: i64, stop: i64, inclusive: bool) -> Result<Vec<i64>, String> {
    let diff = i128::from(stop) - i128::from(start);
    let count: u128 = if inclusive {
        if diff < 0 { 0 } else { (diff + 1) as u128 }
    } else if diff <= 0 {
        0
    } else {
        diff as u128
    };
    let cap = try_check_alloc::<i64>(count, 0, "range")?;
    let mut out = try_vec_with_capacity::<i64>(cap, "range")?;
    if inclusive {
        out.extend(start..=stop);
    } else {
        out.extend(start..stop);
    }
    Ok(out)
}

/// Список целых диапазона `start..stop` или `start..=stop` с контролем памяти и строкой.
pub fn range_vec_at(start: i64, stop: i64, inclusive: bool, line: u32) -> Vec<i64> {
    try_range_vec(start, stop, inclusive).unwrap_or_else(|message| fail(line, message))
}

/// Список целых диапазона `start..stop` или `start..=stop`.
pub fn range_vec(start: i64, stop: i64, inclusive: bool) -> Vec<i64> {
    range_vec_at(start, stop, inclusive, 0)
}

/// Принадлежность `x` диапазону `start..stop` или `start..=stop`.
pub fn in_range(x: i64, start: i64, stop: i64, inclusive: bool) -> bool {
    if inclusive {
        x >= start && x <= stop
    } else {
        x >= start && x < stop
    }
}

/// Ни одна ветка `match` не совпала.
pub fn match_failed(line: u32) -> ! {
    fail(line, "ни один вариант match не подошёл")
}

/// Итератор диапазона `range(start, stop, step)` с произвольным ненулевым шагом.
pub struct StepRange {
    cur: i128,
    stop: i128,
    step: i128,
}

impl Iterator for StepRange {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let active = if self.step > 0 {
            self.cur < self.stop
        } else {
            self.cur > self.stop
        };
        if !active {
            return None;
        }
        let out = self.cur as i64;
        self.cur += self.step;
        Some(out)
    }
}

pub fn step_range(start: i64, stop: i64, step: i64, line: u32) -> StepRange {
    if step == 0 {
        fail(line, "range: шаг не может быть равен нулю");
    }
    StepRange {
        cur: i128::from(start),
        stop: i128::from(stop),
        step: i128::from(step),
    }
}

fn try_step_range_vec(start: i64, stop: i64, step: i64) -> Result<Vec<i64>, String> {
    if step == 0 {
        return Err("range: шаг не может быть равен нулю".to_string());
    }
    let count: u128 = if step > 0 {
        if start >= stop {
            0
        } else {
            let span = (i128::from(stop) - i128::from(start)) as u128;
            (span - 1) / (step as u128) + 1
        }
    } else if start <= stop {
        0
    } else {
        let span = (i128::from(start) - i128::from(stop)) as u128;
        (span - 1) / u128::from(step.unsigned_abs()) + 1
    };
    let cap = try_check_alloc::<i64>(count, 0, "range")?;
    let mut out = try_vec_with_capacity::<i64>(cap, "range")?;
    out.extend(StepRange {
        cur: i128::from(start),
        stop: i128::from(stop),
        step: i128::from(step),
    });
    Ok(out)
}

/// Список целых `range(start, stop, step)` с проверкой шага и лимита памяти.
pub fn step_range_vec(start: i64, stop: i64, step: i64, line: u32) -> Vec<i64> {
    try_step_range_vec(start, stop, step).unwrap_or_else(|message| fail(line, message))
}

pub fn slice_list<T: Clone>(xs: &[T], start: Option<i64>, stop: Option<i64>) -> Vec<T> {
    xs[range(xs.len(), start, stop)].to_vec()
}

pub fn slice_str(text: &str, start: Option<i64>, stop: Option<i64>) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars[range(chars.len(), start, stop)].iter().collect()
}

pub fn slice_list_step<T: Clone>(
    xs: &[T],
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> Vec<T> {
    if step == 0 {
        fail(line, "срез: шаг не может быть равен нулю");
    }
    if step == 1 {
        return slice_list(xs, start, stop);
    }
    let (mut cur, _end, stride, count) = stepped_bounds(xs.len(), start, stop, step);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(xs[cur as usize].clone());
        cur += stride;
    }
    out
}

pub fn slice_str_step(
    text: &str,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> String {
    if step == 0 {
        fail(line, "срез: шаг не может быть равен нулю");
    }
    let chars: Vec<char> = text.chars().collect();
    if step == 1 {
        return chars[range(chars.len(), start, stop)].iter().collect();
    }
    let (mut cur, _end, stride, count) = stepped_bounds(chars.len(), start, stop, step);
    let mut out = String::with_capacity(count);
    for _ in 0..count {
        out.push(chars[cur as usize]);
        cur += stride;
    }
    out
}

fn stepped_bounds(
    len: usize,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
) -> (i128, i128, i128, usize) {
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
        (s, e, stride, count)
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
        (s, e, stride, count)
    }
}

/// Диапазон среза по правилам языка: границы могут быть отрицательными и выходить за пределы.
fn range(len: usize, start: Option<i64>, stop: Option<i64>) -> std::ops::Range<usize> {
    let len = len as i64;
    let clamp = |v: i64| {
        let v = if v < 0 { len + v } else { v };
        v.clamp(0, len) as usize
    };
    let a = clamp(start.unwrap_or(0));
    let b = clamp(stop.unwrap_or(len));
    a.min(b)..b
}

pub fn in_list<T: PartialEq>(xs: &[T], item: &T) -> bool {
    xs.contains(item)
}

pub fn in_set<T: Ord>(set: &BTreeSet<T>, item: &T) -> bool {
    set.contains(item)
}

pub fn in_dict<K: Ord, V>(map: &BTreeMap<K, V>, key: &K) -> bool {
    map.contains_key(key)
}

pub fn in_str(text: &str, part: &str) -> bool {
    text.contains(part)
}

/// Позиция подстроки в символах (не в байтах) или `-1`.
pub fn find_str(text: &str, part: &str) -> i64 {
    text.find(part)
        .map(|at| text[..at].chars().count() as i64)
        .unwrap_or(-1)
}

/// Словарь из пар: при повторах ключей остаётся последнее значение.
pub fn dict_from<K: Ord, V>(pairs: Vec<(K, V)>) -> BTreeMap<K, V> {
    pairs.into_iter().collect()
}

pub fn set_from<K: Ord>(items: Vec<K>) -> BTreeSet<K> {
    items.into_iter().collect()
}

/// Все целые числа текста со знаком, в порядке появления. Минус относится к числу, только если
/// перед ним нет буквы или цифры: `x=-2` даёт -2, а диапазон `2-4` даёт 2 и 4.
pub fn nums(text: &str, line: u32) -> Vec<i64> {
    try_nums(text).unwrap_or_else(|message| fail(line, message))
}

fn try_nums(text: &str) -> Result<Vec<i64>, String> {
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
                _ => return Err(format!("число не помещается в 64 бита: {digits}")),
            };
            out.push(value);
            index = end;
        } else {
            index += 1;
        }
    }
    Ok(out)
}

/// Абзацы через пустую строку; абзац — список строк.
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

/// Меньшее из двух значений (дробные сравниваются частично, поэтому `std::cmp::min` не подходит).
pub fn min_val<T: PartialOrd>(a: T, b: T) -> T {
    if b < a { b } else { a }
}

pub fn max_val<T: PartialOrd>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

pub(crate) fn try_repeat_count_for<T>(n: i64) -> Result<usize, String> {
    if n <= 0 {
        return Ok(0);
    }
    try_check_alloc::<T>(n as u128, 0, "repeat")
}

fn try_repeat_str(text: &str, count: i64) -> Result<String, String> {
    if count <= 0 || text.is_empty() {
        return Ok(String::new());
    }
    let count_u = count as u128;
    let total_bytes = (text.len() as u128).saturating_mul(count_u);
    let cap = try_check_alloc::<u8>(total_bytes, 0, "repeat")?;
    let mut out = String::new();
    out.try_reserve_exact(cap)
        .map_err(|_| "repeat: не удалось выделить память".to_string())?;
    let times = usize::try_from(count_u)
        .map_err(|_| "repeat: превышен лимит памяти (1 ГиБ)".to_string())?;
    for _ in 0..times {
        out.push_str(text);
    }
    Ok(out)
}

/// Повторение строки `count` раз с проверкой итогового размера в байтах и номером строки.
pub fn repeat_str_at(text: &str, count: i64, line: u32) -> String {
    try_repeat_str(text, count).unwrap_or_else(|message| fail(line, message))
}

/// Число повторов строки или списка с проверкой лимита памяти и номером строки.
pub fn repeat_count_at(n: i64, line: u32) -> usize {
    try_repeat_count_for::<u8>(n).unwrap_or_else(|message| fail(line, message))
}

/// Число повторов строки или списка: отрицательное считается нулём.
pub fn repeat_count(n: i64) -> usize {
    repeat_count_at(n, 0)
}

/// Код первого символа строки; пустая строка останавливает программу.
pub fn code_str(text: &str, line: u32) -> i64 {
    match text.chars().next() {
        Some(c) => c as u32 as i64,
        None => fail(line, "у пустой строки нет символа"),
    }
}

/// Символ по коду; вне диапазона Unicode останавливает программу.
pub fn chr(code: i64, line: u32) -> char {
    u32::try_from(code)
        .ok()
        .and_then(char::from_u32)
        .unwrap_or_else(|| fail(line, format!("число {code} не код символа")))
}

pub fn parse_int(text: &str, line: u32) -> i64 {
    let trimmed = text.trim();
    trimmed.parse::<i64>().unwrap_or_else(|err| {
        use std::num::IntErrorKind;
        match err.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => {
                fail(line, format!("число не помещается в 64 бита: {trimmed}"))
            }
            _ => fail(line, format!("«{text}» не целое число")),
        }
    })
}

pub fn parse_float(text: &str, line: u32) -> f64 {
    text.trim()
        .parse::<f64>()
        .unwrap_or_else(|_| fail(line, format!("«{text}» не число")))
}

/// Тело функции закончилось, а значения нет.
pub fn no_return(function: &str, line: u32) -> ! {
    fail(
        line,
        format!("функция «{function}» закончилась, не вернув значение"),
    )
}

/// Не выполненный `assert`; текст сообщения собирается только при неудаче.
pub fn assert_failed(line: u32, detail: impl FnOnce() -> String) -> ! {
    let detail = detail();
    if detail.is_empty() {
        fail(line, "assert не выполнено")
    } else {
        fail(line, format!("assert не выполнено: {detail}"))
    }
}

/// Продолжительность в текст: `0.4 ms`, `12.50 s`.
pub fn fmt_elapsed(elapsed: Duration) -> String {
    let ms = elapsed.as_secs_f64() * 1000.0;
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{ms:.1} ms")
    }
}

/// Запускает одну часть, если выбрана `AOC_PART` (пусто — все), и печатает время в поток ошибок.
/// Часть получает собственную копию общих значений.
pub fn run_part<C>(common: &C, label: &str, number: u8, part: impl FnOnce(&mut C))
where
    C: Clone,
{
    run_selected(
        std::env::var("AOC_PART").ok().as_deref(),
        common,
        label,
        number,
        part,
    );
}

/// Выбор части по значению `AOC_PART`: пусто — все; «1» или «2» — только она; иначе — ошибка запуска
/// (молча ничего не делать было бы хуже: решающий не узнал бы, что часть не считалась).
fn part_selected(wanted: Option<&str>, number: u8) -> Result<bool, String> {
    match wanted {
        None | Some("") => Ok(true),
        Some(wanted @ ("1" | "2")) => Ok(wanted == number.to_string()),
        Some(wanted) => Err(format!(
            "AOC_PART={wanted}: части с таким номером нет; укажите 1 или 2"
        )),
    }
}

/// `wanted` — значение `AOC_PART`; возвращает `false`, если часть не выбрана.
pub(crate) fn run_selected<C>(
    wanted: Option<&str>,
    common: &C,
    label: &str,
    number: u8,
    part: impl FnOnce(&mut C),
) -> bool
where
    C: Clone,
{
    match part_selected(wanted, number) {
        Ok(true) => {}
        Ok(false) => return false,
        Err(message) => {
            eprintln!("aoc! {}: {message}", program());
            std::process::exit(101)
        }
    }
    let start = Instant::now();
    let mut own = common.clone();
    part(&mut own);
    eprintln!("{label}: {}", fmt_elapsed(start.elapsed()));
    true
}

macro_rules! define_func_types {
    ($(($Trait:ident, $Struct:ident $(, ($arg:ident, $T:ident))*)),* $(,)?) => {
        $(
            pub trait $Trait<$($T,)* R> {
                #[allow(clippy::too_many_arguments)]
                fn call(&mut self $(, $arg: &$T)*) -> R;
                fn clone_box(&self) -> Box<dyn $Trait<$($T,)* R>>;
            }

            impl<$($T,)* R, F> $Trait<$($T,)* R> for F
            where
                F: FnMut($(&$T),*) -> R + Clone + 'static,
            {
                #[allow(clippy::too_many_arguments)]
                fn call(&mut self $(, $arg: &$T)*) -> R {
                    (self)($($arg),*)
                }

                fn clone_box(&self) -> Box<dyn $Trait<$($T,)* R>> {
                    Box::new(self.clone())
                }
            }

            pub struct $Struct<$($T: 'static,)* R: 'static>(
                std::cell::RefCell<Box<dyn $Trait<$($T,)* R>>>,
            );

            impl<$($T: 'static,)* R: 'static> $Struct<$($T,)* R> {
                pub fn new<F>(f: F) -> Self
                where
                    F: FnMut($(&$T),*) -> R + Clone + 'static,
                {
                    Self(std::cell::RefCell::new(Box::new(f)))
                }

                pub fn empty() -> Self {
                    Self::new(|$(_: &$T),*| -> R {
                        unreachable!("вызов неинициализированной стрелочной функции")
                    })
                }

                #[allow(clippy::too_many_arguments)]
                pub fn call(&self $(, $arg: &$T)*) -> R {
                    self.0.borrow_mut().call($($arg),*)
                }
            }

            impl<$($T: 'static,)* R: 'static> Clone for $Struct<$($T,)* R> {
                fn clone(&self) -> Self {
                    Self(std::cell::RefCell::new(self.0.borrow().clone_box()))
                }
            }
        )*
    };
}

define_func_types! {
    (CloneFn0, Func0),
    (CloneFn1, Func1, (a0, T0)),
    (CloneFn2, Func2, (a0, T0), (a1, T1)),
    (CloneFn3, Func3, (a0, T0), (a1, T1), (a2, T2)),
    (CloneFn4, Func4, (a0, T0), (a1, T1), (a2, T2), (a3, T3)),
    (CloneFn5, Func5, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4)),
    (CloneFn6, Func6, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5)),
    (CloneFn7, Func7, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6)),
    (CloneFn8, Func8, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7)),
    (CloneFn9, Func9, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8)),
    (CloneFn10, Func10, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9)),
    (CloneFn11, Func11, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10)),
    (CloneFn12, Func12, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10), (a11, T11)),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_rounds_down_and_remainder_follows_the_divisor() {
        // таблица из Python: (a, b, a // b, a % b)
        for (a, b, quotient, remainder) in [
            (7, 2, 3, 1),
            (-7, 2, -4, 1),
            (7, -2, -4, -1),
            (-7, -2, 3, -1),
            (7, 3, 2, 1),
            (-7, 3, -3, 2),
            (7, -3, -3, -2),
            (-7, -3, 2, -1),
            (6, 3, 2, 0),
            (-6, 3, -2, 0),
        ] {
            assert_eq!(idiv(a, b, 1), quotient, "{a} / {b}");
            assert_eq!(imod(a, b, 1), remainder, "{a} % {b}");
            assert_eq!(
                a,
                b * quotient + remainder,
                "{a} = {b} * {quotient} + {remainder}"
            );
        }
        assert_eq!(fmod(-7.5, 2.0, 1), 0.5);
        assert_eq!(fmod(7.5, -2.0, 1), -0.5);
    }

    #[test]
    fn powers() {
        assert_eq!(ipow(2, 10, 1), 1024);
        assert_eq!(ipow(-2, 3, 1), -8);
        assert_eq!(ipow(1, -5, 1), 1);
        assert_eq!(ipow(-1, -4, 1), 1);
        assert_eq!(ipow(-1, -3, 1), -1);
        assert_eq!(ipow(1, i64::MAX, 1), 1);
        assert_eq!(ipow(0, 0, 1), 1);
        assert_eq!(ipow(0, i64::MAX, 1), 0);
        assert_eq!(ipow(-1, 1i64 << 40, 1), 1);
        assert_eq!(ipow(-1, (1i64 << 40) + 1, 1), -1);
        assert_eq!(ipow(-2, 63, 1), i64::MIN);
        assert_eq!(
            try_ipow(2, 1i64 << 32),
            Err("переполнение при возведении в степень")
        );
        assert_eq!(
            try_ipow(2, 63),
            Err("переполнение при возведении в степень")
        );
        assert_eq!(
            try_ipow(2, -1),
            Err("целое число нельзя возвести в отрицательную степень")
        );
        assert_eq!(fpow(2.0, 0.5), 2f64.sqrt());
    }

    #[test]
    fn float_div_and_mod_precision_and_zero() {
        assert_eq!(fdiv(7.5, 2.0, 1), 3.75);
        assert_eq!(try_fdiv(1.0, 0.0), Err("деление на ноль"));
        assert_eq!(try_fdiv(1.0, -0.0), Err("деление на ноль"));
        assert_eq!(try_fmod(1.0, 0.0), Err("деление на ноль"));
        assert_eq!(fmod(1e20, 3.0, 1), 1.0);
        assert_eq!(fmod(1e17, 3.0, 1), 1.0);
        assert_eq!(fmod(-1e-17, 1.0, 1), 0.0);
    }

    #[test]
    fn dict_mut_and_nums_bounds() {
        let mut map = BTreeMap::from([(String::from("a"), vec![1i64])]);
        dict_at_mut(&mut map, &String::from("a"), 1).push(2);
        assert_eq!(map["a"], vec![1, 2]);
        assert_eq!(
            try_dict_at_mut(&mut map, &String::from("b")),
            Err("в словаре нет ключа \"b\"".to_string())
        );

        assert_eq!(
            nums("-9223372036854775808 9223372036854775807", 1),
            vec![i64::MIN, i64::MAX]
        );
        assert_eq!(nums("x=-9223372036854775808, 2-4", 1), vec![i64::MIN, 2, 4]);
        assert!(try_nums("9223372036854775808").is_err());
        assert!(try_nums("-9223372036854775809").is_err());
        assert!(try_nums("1-9223372036854775808").is_err());
    }

    #[test]
    fn elapsed_text() {
        assert_eq!(fmt_elapsed(Duration::from_micros(400)), "0.4 ms");
        assert_eq!(fmt_elapsed(Duration::from_nanos(100)), "0.0 ms");
        assert_eq!(fmt_elapsed(Duration::from_millis(12_500)), "12.50 s");
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_int("42", 1), 42);
        assert_eq!(parse_int(" -7\n", 1), -7);
        assert_eq!(parse_float("2.5", 1), 2.5);
        assert_eq!(repeat_count(-3), 0);
        assert_eq!(repeat_count(5), 5);
    }

    #[test]
    fn a_part_gets_its_own_copy_and_runs_only_when_selected() {
        let common = vec![1i64];
        let mut seen = Vec::new();
        let mut run = |wanted: Option<&str>, number: u8| {
            run_selected(
                wanted,
                &common,
                "test-part",
                number,
                |own: &mut Vec<i64>| {
                    own.push(2);
                    seen.push(own.clone());
                },
            )
        };
        assert!(run(None, 1));
        assert!(run(Some(""), 2));
        assert!(run(Some("2"), 2));
        assert!(!run(Some("1"), 2));
        assert_eq!(seen, vec![vec![1, 2], vec![1, 2], vec![1, 2]]);
        assert_eq!(common, vec![1]);
    }

    #[test]
    fn an_unknown_part_number_is_an_error() {
        assert_eq!(part_selected(None, 1), Ok(true));
        assert_eq!(part_selected(Some(""), 2), Ok(true));
        assert_eq!(part_selected(Some("2"), 1), Ok(false));
        assert_eq!(part_selected(Some("2"), 2), Ok(true));
        let error = part_selected(Some("3"), 1).expect_err("части 3 нет");
        assert!(
            error.starts_with("AOC_PART=3: части с таким номером нет"),
            "{error}"
        );
    }

    #[test]
    fn unwrap_lazy_dict_shifts_and_ranges() {
        assert_eq!(unwrap_opt(Some(42), 1), 42);

        let mut calls = 0;
        let map = BTreeMap::from([(String::from("a"), vec![1i64, 2])]);
        let hit = dict_get_lazy(&map, &String::from("a"), || {
            calls += 1;
            vec![99]
        });
        assert_eq!(hit, vec![1, 2]);
        assert_eq!(calls, 0);
        let miss = dict_get_lazy(&map, &String::from("b"), || {
            calls += 1;
            vec![99]
        });
        assert_eq!(miss, vec![99]);
        assert_eq!(calls, 1);

        let mut m2 = BTreeMap::from([(String::from("k"), 10i64)]);
        let mut entry_calls = 0;
        *dict_entry_mut(&mut m2, String::from("k"), || {
            entry_calls += 1;
            0
        }) += 5;
        assert_eq!(m2["k"], 15);
        assert_eq!(entry_calls, 0);
        *dict_entry_mut(&mut m2, String::from("new"), || {
            entry_calls += 1;
            7
        }) += 3;
        assert_eq!(m2["new"], 10);
        assert_eq!(entry_calls, 1);

        assert_eq!(ishl(1, 0, 1), 1);
        assert_eq!(ishl(1, 10, 1), 1024);
        assert_eq!(ishl(1, 63, 1), i64::MIN);
        assert!(try_ishl(1, -1).is_err());
        assert!(try_ishl(1, 64).is_err());

        assert_eq!(ishr(1024, 10, 1), 1);
        assert_eq!(ishr(-8, 1, 1), -4);
        assert_eq!(ishr(-1, 63, 1), -1);
        assert_eq!(ishr(1, 0, 1), 1);
        assert!(try_ishr(1, -1).is_err());
        assert!(try_ishr(1, 64).is_err());

        assert_eq!(range_vec(0, 4, false), vec![0, 1, 2, 3]);
        assert_eq!(range_vec(0, 4, true), vec![0, 1, 2, 3, 4]);
        assert_eq!(range_vec(4, 4, false), Vec::<i64>::new());
        assert_eq!(range_vec(4, 4, true), vec![4]);
        assert_eq!(range_vec(5, 2, false), Vec::<i64>::new());
        assert_eq!(range_vec(5, 2, true), Vec::<i64>::new());
        assert_eq!(range_vec(i64::MAX, i64::MAX, true), vec![i64::MAX]);

        assert!(in_range(0, 0, 5, false));
        assert!(in_range(4, 0, 5, false));
        assert!(!in_range(5, 0, 5, false));
        assert!(!in_range(-1, 0, 5, false));
        assert!(in_range(5, 0, 5, true));
        assert!(!in_range(6, 0, 5, true));
        assert!(!in_range(3, 5, 2, true));
        assert!(!in_range(5, 5, 5, false));
        assert!(in_range(5, 5, 5, true));
    }

    #[test]
    fn repeat_count_handles_nonpositive_and_valid_counts() {
        assert_eq!(repeat_count(0), 0);
        assert_eq!(repeat_count(-1), 0);
        assert_eq!(repeat_count(i64::MIN), 0);
        assert_eq!(repeat_count(7), 7);
    }

    #[test]
    fn stepped_slices_and_step_ranges() {
        let xs = vec![10, 20, 30, 40, 50];
        assert_eq!(slice_list_step(&xs, None, None, 2, 1), vec![10, 30, 50]);
        assert_eq!(slice_list_step(&xs, Some(1), None, 2, 1), vec![20, 40]);
        assert_eq!(
            slice_list_step(&xs, None, None, -1, 1),
            vec![50, 40, 30, 20, 10]
        );
        assert_eq!(slice_list_step(&xs, Some(3), Some(0), -2, 1), vec![40, 20]);
        assert_eq!(slice_str_step("rgbrgbrgbr", Some(0), None, 3, 1), "rrrr");
        assert_eq!(slice_str_step("привет", None, None, -1, 1), "тевирп");
        assert_eq!(step_range(1, 10, 3, 1).collect::<Vec<_>>(), vec![1, 4, 7]);
        assert_eq!(step_range(5, 0, -2, 1).collect::<Vec<_>>(), vec![5, 3, 1]);
        assert_eq!(
            step_range(5, 5, -1, 1).collect::<Vec<_>>(),
            Vec::<i64>::new()
        );
    }

    #[test]
    fn alloc_guards_reject_huge_ranges_and_repeats() {
        assert!(try_repeat_count_for::<u8>(1i64 << 32).is_err());
        assert!(try_repeat_count_for::<i64>(1i64 << 30).is_err());
        assert_eq!(try_repeat_str("", 5_000_000_000).unwrap(), "");
        assert_eq!(try_repeat_str("ab", 3).unwrap(), "ababab");
        assert_eq!(
            try_repeat_str("abcd", 500_000_000).unwrap_err(),
            "repeat: превышен лимит памяти (1 ГиБ)"
        );
        assert!(try_range_vec(i64::MIN, i64::MAX, true).is_err());
        assert!(try_step_range_vec(0, 10, 0).is_err());
        assert!(try_step_range_vec(i64::MIN, i64::MAX, 1).is_err());
        assert_eq!(
            try_step_range_vec(i64::MIN, i64::MAX, i64::MAX).unwrap(),
            vec![i64::MIN, -1, i64::MAX - 1]
        );
    }
}
