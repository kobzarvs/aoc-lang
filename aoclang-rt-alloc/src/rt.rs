//! Базовый `#![no_std]` + `alloc` рантайм: контейнеры, индексация, срезы, диапазоны и разбор строк.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Display;
use core::ops::Range;

pub use aoclang_rt_core::{
    RuntimeErrorKind, RuntimePolicy, ShowCore, check_unpack_len, check_unpack_len_policy,
    checked_add_i8, checked_add_i8_policy, checked_add_i16, checked_add_i16_policy,
    checked_add_i32, checked_add_i32_policy, checked_add_i64, checked_add_i64_policy,
    checked_add_i128, checked_add_i128_policy, checked_add_isize, checked_add_isize_policy,
    checked_add_u8, checked_add_u8_policy, checked_add_u16, checked_add_u16_policy,
    checked_add_u32, checked_add_u32_policy, checked_add_u64, checked_add_u64_policy,
    checked_add_u128, checked_add_u128_policy, checked_add_usize, checked_add_usize_policy,
    checked_mul_i8, checked_mul_i8_policy, checked_mul_i16, checked_mul_i16_policy,
    checked_mul_i32, checked_mul_i32_policy, checked_mul_i64, checked_mul_i64_policy,
    checked_mul_i128, checked_mul_i128_policy, checked_mul_isize, checked_mul_isize_policy,
    checked_mul_u8, checked_mul_u8_policy, checked_mul_u16, checked_mul_u16_policy,
    checked_mul_u32, checked_mul_u32_policy, checked_mul_u64, checked_mul_u64_policy,
    checked_mul_u128, checked_mul_u128_policy, checked_mul_usize, checked_mul_usize_policy,
    checked_neg_i8, checked_neg_i8_policy, checked_neg_i16, checked_neg_i16_policy,
    checked_neg_i32, checked_neg_i32_policy, checked_neg_i64, checked_neg_i64_policy,
    checked_neg_i128, checked_neg_i128_policy, checked_neg_isize, checked_neg_isize_policy,
    checked_neg_u8, checked_neg_u8_policy, checked_neg_u16, checked_neg_u16_policy,
    checked_neg_u32, checked_neg_u32_policy, checked_neg_u64, checked_neg_u64_policy,
    checked_neg_u128, checked_neg_u128_policy, checked_neg_usize, checked_neg_usize_policy,
    checked_sub_i8, checked_sub_i8_policy, checked_sub_i16, checked_sub_i16_policy,
    checked_sub_i32, checked_sub_i32_policy, checked_sub_i64, checked_sub_i64_policy,
    checked_sub_i128, checked_sub_i128_policy, checked_sub_isize, checked_sub_isize_policy,
    checked_sub_u8, checked_sub_u8_policy, checked_sub_u16, checked_sub_u16_policy,
    checked_sub_u32, checked_sub_u32_policy, checked_sub_u64, checked_sub_u64_policy,
    checked_sub_u128, checked_sub_u128_policy, checked_sub_usize, checked_sub_usize_policy,
    div_trunc_i8, div_trunc_i8_policy, div_trunc_i16, div_trunc_i16_policy, div_trunc_i32,
    div_trunc_i32_policy, div_trunc_i64, div_trunc_i64_policy, div_trunc_i128,
    div_trunc_i128_policy, div_trunc_isize, div_trunc_isize_policy, fail_core, idiv, idiv_i8,
    idiv_i8_policy, idiv_i16, idiv_i16_policy, idiv_i32, idiv_i32_policy, idiv_i64_policy,
    idiv_i128, idiv_i128_policy, idiv_isize, idiv_isize_policy, idiv_policy, imod, imod_i8,
    imod_i8_policy, imod_i16, imod_i16_policy, imod_i32, imod_i32_policy, imod_i64_policy,
    imod_i128, imod_i128_policy, imod_isize, imod_isize_policy, imod_policy, in_range, int_abs,
    int_abs_policy, ipow, ipow_policy, rem_trunc_i8, rem_trunc_i8_policy, rem_trunc_i16,
    rem_trunc_i16_policy, rem_trunc_i32, rem_trunc_i32_policy, rem_trunc_i64, rem_trunc_i64_policy,
    rem_trunc_i128, rem_trunc_i128_policy, rem_trunc_isize, rem_trunc_isize_policy, trap_abort,
    try_ipow, udiv_u8, udiv_u8_policy, udiv_u16, udiv_u16_policy, udiv_u32, udiv_u32_policy,
    udiv_u64, udiv_u64_policy, udiv_u128, udiv_u128_policy, udiv_usize, udiv_usize_policy, urem_u8,
    urem_u8_policy, urem_u16, urem_u16_policy, urem_u32, urem_u32_policy, urem_u64,
    urem_u64_policy, urem_u128, urem_u128_policy, urem_usize, urem_usize_policy,
};

pub use crate::{
    LocalFunc0, LocalFunc1, LocalFunc2, LocalFunc3, LocalFunc4, LocalFunc5, LocalFunc6, LocalFunc7,
    LocalFunc8, LocalFunc9, LocalFunc10, LocalFunc11, LocalFunc12, MAX_NATIVE_ALLOC_BYTES, Show,
    SyncFunc0, SyncFunc1, SyncFunc2, SyncFunc3, SyncFunc4, SyncFunc5, SyncFunc6, SyncFunc7,
    SyncFunc8, SyncFunc9, SyncFunc10, SyncFunc11, SyncFunc12, max_single_alloc_bytes, quoted,
    set_max_single_alloc_bytes, to_str, try_check_alloc, try_vec_with_capacity,
};

#[inline(never)]
pub fn fail_alloc(
    policy: RuntimePolicy,
    kind: RuntimeErrorKind,
    line: u32,
    message: impl Display,
) -> ! {
    let msg = format!("{message}");
    fail_core(policy, kind, line, &msg)
}

pub fn sign_float(x: f64) -> i64 {
    i64::from(x > 0.0) - i64::from(x < 0.0)
}

/// Соединение строк: `a + b`.
pub fn str_add(mut a: String, b: &str) -> String {
    a.push_str(b);
    a
}

fn signed_index(index: impl TryInto<i64>) -> Result<i64, String> {
    index
        .try_into()
        .map_err(|_| "индекс за пределами диапазона".to_string())
}

pub fn try_resolve_index(len: usize, index: impl TryInto<i64>) -> Result<usize, String> {
    let index = signed_index(index)?;
    let len128 = len as i128;
    let position = if index < 0 {
        len128 + i128::from(index)
    } else {
        i128::from(index)
    };
    if position < 0 || position >= len128 {
        return Err(format!("индекс {index} вне списка длины {len}"));
    }
    usize::try_from(position).map_err(|_| format!("индекс {index} вне диапазона"))
}

pub fn at_policy<T>(xs: &[T], index: impl TryInto<i64>, line: u32, policy: RuntimePolicy) -> &T {
    let idx = try_resolve_index(xs.len(), index).unwrap_or_else(|message| {
        fail_alloc(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
    });
    &xs[idx]
}

pub fn at<T>(xs: &[T], index: impl TryInto<i64>, line: u32) -> &T {
    at_policy(xs, index, line, RuntimePolicy::Panic)
}

pub fn at_mut_policy<T>(
    xs: &mut [T],
    index: impl TryInto<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> &mut T {
    let idx = try_resolve_index(xs.len(), index).unwrap_or_else(|message| {
        fail_alloc(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
    });
    &mut xs[idx]
}

pub fn at_mut<T>(xs: &mut [T], index: impl TryInto<i64>, line: u32) -> &mut T {
    at_mut_policy(xs, index, line, RuntimePolicy::Panic)
}

pub fn try_char_at(text: &str, index: impl TryInto<i64>) -> Result<char, String> {
    let index = signed_index(index)?;
    let found = if index < 0 {
        usize::try_from(index.unsigned_abs() - 1)
            .ok()
            .and_then(|i| text.chars().rev().nth(i))
    } else {
        usize::try_from(index)
            .ok()
            .and_then(|i| text.chars().nth(i))
    };
    found.ok_or_else(|| format!("индекс {index} вне списка длины {}", text.chars().count()))
}

pub fn char_at_policy(
    text: &str,
    index: impl TryInto<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> char {
    try_char_at(text, index).unwrap_or_else(|message| {
        fail_alloc(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
    })
}

pub fn char_at(text: &str, index: impl TryInto<i64>, line: u32) -> char {
    char_at_policy(text, index, line, RuntimePolicy::Panic)
}

pub fn try_dict_at<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
) -> Result<&'a V, String> {
    map.get(key)
        .ok_or_else(|| format!("в словаре нет ключа {key:?}"))
}

pub fn dict_at_policy<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
    line: u32,
    policy: RuntimePolicy,
) -> &'a V {
    try_dict_at(map, key)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::MissingKey, line, message))
}

pub fn dict_at<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a V {
    dict_at_policy(map, key, line, RuntimePolicy::Panic)
}

pub fn try_dict_at_mut<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
) -> Result<&'a mut V, String> {
    map.get_mut(key)
        .ok_or_else(|| format!("в словаре нет ключа {key:?}"))
}

pub fn dict_at_mut_policy<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
    line: u32,
    policy: RuntimePolicy,
) -> &'a mut V {
    try_dict_at_mut(map, key)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::MissingKey, line, message))
}

pub fn dict_at_mut<'a, K: Ord + core::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a mut V {
    dict_at_mut_policy(map, key, line, RuntimePolicy::Panic)
}

pub fn dict_insert<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) {
    map.insert(key, value);
}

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

pub fn dict_entry_mut<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    key: K,
    default: impl FnOnce() -> V,
) -> &mut V {
    map.entry(key).or_insert_with(default)
}

pub fn unwrap_opt_policy<T>(opt: Option<T>, line: u32, policy: RuntimePolicy) -> T {
    opt.unwrap_or_else(|| {
        fail_core(
            policy,
            RuntimeErrorKind::UnwrapNull,
            line,
            "разыменование null через «!»",
        )
    })
}

pub fn unwrap_opt<T>(opt: Option<T>, line: u32) -> T {
    unwrap_opt_policy(opt, line, RuntimePolicy::Panic)
}

pub fn match_failed_policy(line: u32, policy: RuntimePolicy) -> ! {
    fail_core(
        policy,
        RuntimeErrorKind::MatchFailed,
        line,
        "ни один вариант match не подошёл",
    )
}

pub fn match_failed(line: u32) -> ! {
    match_failed_policy(line, RuntimePolicy::Panic)
}

pub fn try_ishl(a: i64, b: i64) -> Result<i64, String> {
    if !(0..64).contains(&b) {
        return Err(format!("сдвиг влево на {b}: допустимо от 0 до 63"));
    }
    Ok(a.wrapping_shl(b as u32))
}

pub fn ishl_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_ishl(a, b)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::Overflow, line, message))
}

pub fn ishl(a: i64, b: i64, line: u32) -> i64 {
    ishl_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn try_ishr(a: i64, b: i64) -> Result<i64, String> {
    if !(0..64).contains(&b) {
        return Err(format!("сдвиг вправо на {b}: допустимо от 0 до 63"));
    }
    Ok(a.wrapping_shr(b as u32))
}

pub fn ishr_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_ishr(a, b)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::Overflow, line, message))
}

pub fn ishr(a: i64, b: i64, line: u32) -> i64 {
    ishr_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn check_alloc_at_policy<T>(
    count: u128,
    extra_bytes: u128,
    op: &str,
    line: u32,
    policy: RuntimePolicy,
) -> usize {
    try_check_alloc::<T>(count, extra_bytes, op)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn check_alloc_at<T>(count: u128, extra_bytes: u128, op: &str, line: u32) -> usize {
    check_alloc_at_policy::<T>(count, extra_bytes, op, line, RuntimePolicy::Panic)
}

pub fn try_char_range_vec(start: char, stop: char, inclusive: bool) -> Result<Vec<char>, String> {
    // Rust char ranges skip the surrogate interval.
    let ordinal = |c: char| u32::from(c) - if c >= '\u{e000}' { 0x800 } else { 0 };
    let count = (ordinal(stop) + u32::from(inclusive)).saturating_sub(ordinal(start));
    let cap = try_check_alloc::<char>(u128::from(count), 0, "range")?;
    let mut out = try_vec_with_capacity(cap, "range")?;
    if inclusive {
        out.extend(start..=stop);
    } else {
        out.extend(start..stop);
    }
    Ok(out)
}

pub fn char_range_vec_at_policy(
    start: char,
    stop: char,
    inclusive: bool,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<char> {
    try_char_range_vec(start, stop, inclusive)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn try_range_vec(start: i64, stop: i64, inclusive: bool) -> Result<Vec<i64>, String> {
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

pub fn range_vec_at_policy(
    start: i64,
    stop: i64,
    inclusive: bool,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<i64> {
    try_range_vec(start, stop, inclusive)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn range_vec_at(start: i64, stop: i64, inclusive: bool, line: u32) -> Vec<i64> {
    range_vec_at_policy(start, stop, inclusive, line, RuntimePolicy::Panic)
}

pub fn range_vec(start: i64, stop: i64, inclusive: bool) -> Vec<i64> {
    range_vec_at(start, stop, inclusive, 0)
}

pub use aoclang_rt_core::{StepRange, step_range_policy, try_step_range};

pub fn step_range(start: i64, stop: i64, step: i64, line: u32) -> StepRange {
    step_range_policy(start, stop, step, line, RuntimePolicy::Panic)
}

pub fn try_step_range_vec(start: i64, stop: i64, step: i64) -> Result<Vec<i64>, String> {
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
    out.extend(try_step_range(start, stop, step)?);
    Ok(out)
}

pub fn step_range_vec_policy(
    start: i64,
    stop: i64,
    step: i64,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<i64> {
    try_step_range_vec(start, stop, step)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn step_range_vec(start: i64, stop: i64, step: i64, line: u32) -> Vec<i64> {
    step_range_vec_policy(start, stop, step, line, RuntimePolicy::Panic)
}

pub fn slice_list<T: Clone>(xs: &[T], start: Option<i64>, stop: Option<i64>) -> Vec<T> {
    xs[range(xs.len(), start, stop)].to_vec()
}

pub fn slice_str(text: &str, start: Option<i64>, stop: Option<i64>) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars[range(chars.len(), start, stop)].iter().collect()
}

pub fn slice_list_step_policy<T: Clone>(
    xs: &[T],
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    if step == 0 {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "срез: шаг не может быть равен нулю",
        );
    }
    if step == 1 {
        return slice_list(xs, start, stop);
    }
    let (mut cur, _end, stride, count) = stepped_bounds(xs.len(), start, stop, step);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let idx = usize::try_from(cur).expect("индекс пошагового среза помещается в usize");
        out.push(xs[idx].clone());
        cur += stride;
    }
    out
}

pub fn slice_list_step<T: Clone>(
    xs: &[T],
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> Vec<T> {
    slice_list_step_policy(xs, start, stop, step, line, RuntimePolicy::Panic)
}

pub fn slice_str_step_policy(
    text: &str,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
    policy: RuntimePolicy,
) -> String {
    if step == 0 {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "срез: шаг не может быть равен нулю",
        );
    }
    let chars: Vec<char> = text.chars().collect();
    if step == 1 {
        return chars[range(chars.len(), start, stop)].iter().collect();
    }
    let (mut cur, _end, stride, count) = stepped_bounds(chars.len(), start, stop, step);
    let mut out = String::with_capacity(count);
    for _ in 0..count {
        let idx = usize::try_from(cur).expect("индекс пошагового среза помещается в usize");
        out.push(chars[idx]);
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
    slice_str_step_policy(text, start, stop, step, line, RuntimePolicy::Panic)
}

pub fn stepped_bounds(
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
            usize::try_from(((e - s - 1) / stride) + 1)
                .expect("длина пошагового среза помещается в usize")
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
            usize::try_from(((s - e - 1) / (-stride)) + 1)
                .expect("длина пошагового среза помещается в usize")
        } else {
            0
        };
        (s, e, stride, count)
    }
}

pub fn range(len: usize, start: Option<i64>, stop: Option<i64>) -> Range<usize> {
    let len128 = len as i128;
    let clamp = |v: i64| {
        let v = i128::from(v);
        let v = if v < 0 { len128 + v } else { v };
        usize::try_from(v.clamp(0, len128)).expect("ограниченная граница среза помещается в usize")
    };
    let a = start.map_or(0, clamp);
    let b = stop.map_or(len, clamp);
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

pub fn find_str(text: &str, part: &str) -> i64 {
    text.find(part)
        .map(|at| text[..at].chars().count() as i64)
        .unwrap_or(-1)
}

pub fn dict_from<K: Ord, V>(pairs: Vec<(K, V)>) -> BTreeMap<K, V> {
    pairs.into_iter().collect()
}

pub fn set_from<K: Ord>(items: Vec<K>) -> BTreeSet<K> {
    items.into_iter().collect()
}

pub fn try_nums(text: &str) -> Result<Vec<i64>, String> {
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

pub fn nums_policy(text: &str, line: u32, policy: RuntimePolicy) -> Vec<i64> {
    try_nums(text)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::InputError, line, message))
}

pub fn nums(text: &str, line: u32) -> Vec<i64> {
    nums_policy(text, line, RuntimePolicy::Panic)
}

pub fn blocks(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(core::mem::take(&mut current));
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

pub fn min_val<T: PartialOrd>(a: T, b: T) -> T {
    if b < a { b } else { a }
}

pub fn max_val<T: PartialOrd>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

pub fn try_repeat_count_for<T>(n: i64) -> Result<usize, String> {
    if n <= 0 {
        return Ok(0);
    }
    try_check_alloc::<T>(n as u128, 0, "repeat")
}

pub fn try_repeat_str(text: &str, count: i64) -> Result<String, String> {
    if count <= 0 || text.is_empty() {
        return Ok(String::new());
    }
    let count_u = count as u128;
    let total_bytes = (text.len() as u128).saturating_mul(count_u);
    let cap = try_check_alloc::<u8>(total_bytes, 0, "repeat")?;
    let mut out = String::new();
    out.try_reserve_exact(cap)
        .map_err(|_| "repeat: не удалось выделить память".to_string())?;
    let times = usize::try_from(count_u).map_err(|_| crate::limit_error("repeat"))?;
    for _ in 0..times {
        out.push_str(text);
    }
    Ok(out)
}

pub fn repeat_str_at_policy(text: &str, count: i64, line: u32, policy: RuntimePolicy) -> String {
    try_repeat_str(text, count)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn repeat_str_at(text: &str, count: i64, line: u32) -> String {
    repeat_str_at_policy(text, count, line, RuntimePolicy::Panic)
}

pub fn repeat_count_at_policy(n: i64, line: u32, policy: RuntimePolicy) -> usize {
    try_repeat_count_for::<u8>(n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn repeat_count_at(n: i64, line: u32) -> usize {
    repeat_count_at_policy(n, line, RuntimePolicy::Panic)
}

pub fn repeat_count(n: i64) -> usize {
    repeat_count_at(n, 0)
}

pub fn try_code_str(text: &str) -> Result<i64, &'static str> {
    match text.chars().next() {
        Some(c) => Ok(c as u32 as i64),
        None => Err("у пустой строки нет символа"),
    }
}

pub fn code_str_policy(text: &str, line: u32, policy: RuntimePolicy) -> i64 {
    try_code_str(text).unwrap_or_else(|message| {
        fail_core(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
    })
}

pub fn code_str(text: &str, line: u32) -> i64 {
    code_str_policy(text, line, RuntimePolicy::Panic)
}

pub fn try_chr(code: i64) -> Result<char, String> {
    u32::try_from(code)
        .ok()
        .and_then(char::from_u32)
        .ok_or_else(|| format!("число {code} не код символа"))
}

pub fn chr_policy(code: i64, line: u32, policy: RuntimePolicy) -> char {
    try_chr(code)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn chr(code: i64, line: u32) -> char {
    chr_policy(code, line, RuntimePolicy::Panic)
}

pub fn try_parse_int(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    trimmed.parse::<i64>().map_err(|err| {
        use core::num::IntErrorKind;
        match err.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => {
                format!("число не помещается в 64 бита: {trimmed}")
            }
            _ => format!("«{text}» не целое число"),
        }
    })
}

pub fn parse_int_policy(text: &str, line: u32, policy: RuntimePolicy) -> i64 {
    try_parse_int(text)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::InputError, line, message))
}

pub fn parse_int(text: &str, line: u32) -> i64 {
    parse_int_policy(text, line, RuntimePolicy::Panic)
}

pub fn try_parse_float(text: &str) -> Result<f64, String> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| format!("«{text}» не число"))
}

pub fn parse_float_policy(text: &str, line: u32, policy: RuntimePolicy) -> f64 {
    try_parse_float(text)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::InputError, line, message))
}

pub fn parse_float(text: &str, line: u32) -> f64 {
    parse_float_policy(text, line, RuntimePolicy::Panic)
}
