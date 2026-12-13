//! Операции над наборами данных (`#![no_std]` + `alloc`): суммы, минимумы, сортировка,
//! группировка, операции над множествами, сдвиги и базовые целочисленные алгоритмы.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::{Ordering, Reverse};

use crate::rt::{
    fail_alloc, fail_core, try_check_alloc, try_repeat_count_for, try_resolve_index,
    try_vec_with_capacity,
};
use aoclang_rt_core::{RuntimeErrorKind, RuntimePolicy};

/// Тотальное сравнение для всех значений языка, включая `f64` (`total_cmp`).
pub trait AocCmp {
    fn aoc_cmp(&self, other: &Self) -> Ordering;
}

/// Обёртка с `Ord`/`Eq` поверх `AocCmp` — для `BTreeMap`, `sort_by_key` и `cycle`.
#[derive(Clone, Debug)]
pub struct OrdKey<T>(pub T);

impl<T: AocCmp> PartialEq for OrdKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0.aoc_cmp(&other.0).is_eq()
    }
}

impl<T: AocCmp> Eq for OrdKey<T> {}

impl<T: AocCmp> PartialOrd for OrdKey<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T: AocCmp> Ord for OrdKey<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.aoc_cmp(&other.0)
    }
}

macro_rules! impl_aoc_cmp_ord {
    ($($ty:ty),* $(,)?) => {
        $(
            impl AocCmp for $ty {
                fn aoc_cmp(&self, other: &Self) -> Ordering {
                    self.cmp(other)
                }
            }
        )*
    };
}

impl_aoc_cmp_ord!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, bool, char, String, str
);

impl AocCmp for f32 {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.total_cmp(other)
    }
}

impl AocCmp for f64 {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.total_cmp(other)
    }
}

impl<T: AocCmp + ?Sized> AocCmp for &T {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        (**self).aoc_cmp(*other)
    }
}

impl<T: AocCmp + ?Sized> AocCmp for &mut T {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        (**self).aoc_cmp(&**other)
    }
}

impl AocCmp for () {
    fn aoc_cmp(&self, _other: &Self) -> Ordering {
        Ordering::Equal
    }
}

impl<T: AocCmp> AocCmp for Option<T> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(a), Some(b)) => a.aoc_cmp(b),
        }
    }
}

impl<T: AocCmp> AocCmp for Vec<T> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        for (a, b) in self.iter().zip(other.iter()) {
            match a.aoc_cmp(b) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        self.len().cmp(&other.len())
    }
}

impl<T: AocCmp> AocCmp for BTreeSet<T> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        for (a, b) in self.iter().zip(other.iter()) {
            match a.aoc_cmp(b) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        self.len().cmp(&other.len())
    }
}

impl<K: AocCmp, V: AocCmp> AocCmp for BTreeMap<K, V> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        for ((k1, v1), (k2, v2)) in self.iter().zip(other.iter()) {
            match k1.aoc_cmp(k2).then_with(|| v1.aoc_cmp(v2)) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        self.len().cmp(&other.len())
    }
}

macro_rules! impl_aoc_cmp_for_tuple {
    ($($t:ident => $i:tt),+ $(,)?) => {
        impl<$($t: AocCmp),+> AocCmp for ($($t,)+) {
            fn aoc_cmp(&self, other: &Self) -> Ordering {
                Ordering::Equal
                    $(.then_with(|| self.$i.aoc_cmp(&other.$i)))+
            }
        }
    };
}

impl_aoc_cmp_for_tuple!(A => 0);
impl_aoc_cmp_for_tuple!(A => 0, B => 1);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10);
impl_aoc_cmp_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10, L => 11);

impl<T: AocCmp> AocCmp for [T] {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        for (a, b) in self.iter().zip(other.iter()) {
            match a.aoc_cmp(b) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        self.len().cmp(&other.len())
    }
}

impl<T: AocCmp, const N: usize> AocCmp for [T; N] {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.as_slice().aoc_cmp(other.as_slice())
    }
}

impl<T: AocCmp, E: AocCmp> AocCmp for Result<T, E> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Ok(a), Ok(b)) => a.aoc_cmp(b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(a), Err(b)) => a.aoc_cmp(b),
        }
    }
}

impl<T> AocCmp for *const T {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        (*self).cmp(other)
    }
}

impl<T> AocCmp for *mut T {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        (*self).cmp(other)
    }
}

impl<T> AocCmp for core::ptr::NonNull<T> {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for core::ffi::CStr {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for alloc::ffi::CString {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

/// Сумма целых, логических (число истинных) и дробных.
pub fn sum_int(xs: &[i64]) -> i64 {
    xs.iter().copied().fold(0i64, i64::wrapping_add)
}

pub fn sum_bool(xs: &[bool]) -> i64 {
    xs.iter().filter(|b| **b).count() as i64
}

pub fn sum_float(xs: &[f64]) -> f64 {
    xs.iter().sum()
}

pub fn prod_int(xs: &[i64]) -> i64 {
    xs.iter().copied().fold(1i64, i64::wrapping_mul)
}

pub fn prod_float(xs: &[f64]) -> f64 {
    xs.iter().product()
}

pub fn cumsum_int(xs: &[i64]) -> Vec<i64> {
    let mut total = 0i64;
    xs.iter()
        .map(|&x| {
            total = total.wrapping_add(x);
            total
        })
        .collect()
}

pub fn cumsum_float(xs: &[f64]) -> Vec<f64> {
    let mut total = 0.0;
    xs.iter()
        .map(|x| {
            total += x;
            total
        })
        .collect()
}

pub fn diff_int(xs: &[i64]) -> Vec<i64> {
    xs.windows(2).map(|w| w[1].wrapping_sub(w[0])).collect()
}

pub fn diff_float(xs: &[f64]) -> Vec<f64> {
    xs.windows(2).map(|w| w[1] - w[0]).collect()
}

/// Минимум и максимум списка; пустой список останавливает программу.
pub fn min_of_policy<T: PartialOrd + Clone>(xs: &[T], line: u32, policy: RuntimePolicy) -> T {
    xs.iter()
        .cloned()
        .reduce(|a, b| if b < a { b } else { a })
        .unwrap_or_else(|| {
            fail_core(
                policy,
                RuntimeErrorKind::UserFail,
                line,
                "min от пустого списка",
            )
        })
}

pub fn min_of<T: PartialOrd + Clone>(xs: &[T], line: u32) -> T {
    min_of_policy(xs, line, RuntimePolicy::Panic)
}

pub use min_of as min_seq;

pub fn max_of_policy<T: PartialOrd + Clone>(xs: &[T], line: u32, policy: RuntimePolicy) -> T {
    xs.iter()
        .cloned()
        .reduce(|a, b| if b > a { b } else { a })
        .unwrap_or_else(|| {
            fail_core(
                policy,
                RuntimeErrorKind::UserFail,
                line,
                "max от пустого списка",
            )
        })
}

pub fn max_of<T: PartialOrd + Clone>(xs: &[T], line: u32) -> T {
    max_of_policy(xs, line, RuntimePolicy::Panic)
}

pub use max_of as max_seq;

pub fn mean_int_policy(xs: &[i64], line: u32, policy: RuntimePolicy) -> f64 {
    if xs.is_empty() {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "среднее пустого списка",
        );
    }
    xs.iter().map(|&x| i128::from(x)).sum::<i128>() as f64 / xs.len() as f64
}

pub fn mean_int(xs: &[i64], line: u32) -> f64 {
    mean_int_policy(xs, line, RuntimePolicy::Panic)
}

pub fn mean_float_policy(xs: &[f64], line: u32, policy: RuntimePolicy) -> f64 {
    if xs.is_empty() {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "среднее пустого списка",
        );
    }
    xs.iter().sum::<f64>() / xs.len() as f64
}

pub fn mean_float(xs: &[f64], line: u32) -> f64 {
    mean_float_policy(xs, line, RuntimePolicy::Panic)
}

/// Медиана: для чётного числа элементов — меньший из двух средних.
pub fn median_policy<T: AocCmp + Clone>(xs: &[T], line: u32, policy: RuntimePolicy) -> T {
    if xs.is_empty() {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "медиана пустого списка",
        );
    }
    let mut out = xs.to_vec();
    sort(&mut out, false);
    out[(out.len() - 1) / 2].clone()
}

pub fn median<T: AocCmp + Clone>(xs: &[T], line: u32) -> T {
    median_policy(xs, line, RuntimePolicy::Panic)
}

pub fn median_float_policy(xs: &[f64], line: u32, policy: RuntimePolicy) -> f64 {
    if xs.is_empty() {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "медиана пустого списка",
        );
    }
    let mut out = xs.to_vec();
    out.sort_by(f64::total_cmp);
    let n = out.len();
    if n % 2 == 1 {
        out[n / 2]
    } else {
        (out[n / 2 - 1] + out[n / 2]) / 2.0
    }
}

pub fn median_float(xs: &[f64], line: u32) -> f64 {
    median_float_policy(xs, line, RuntimePolicy::Panic)
}

/// Номера истинных элементов маски.
pub fn find(mask: &[bool]) -> Vec<i64> {
    mask.iter()
        .enumerate()
        .filter(|(_, b)| **b)
        .map(|(i, _)| i as i64)
        .collect()
}

/// Сортировка на месте; `reverse` — в убывающем порядке. Устойчиво.
pub fn sort<T: AocCmp>(xs: &mut [T], reverse: bool) {
    if reverse {
        xs.sort_by(|a, b| b.aoc_cmp(a));
    } else {
        xs.sort_by(|a, b| a.aoc_cmp(b));
    }
}

/// Копия списка в возрастающем порядке; `reverse` — в убывающем. Устойчиво.
pub fn sorted<T: AocCmp + Clone>(xs: &[T], reverse: bool) -> Vec<T> {
    let mut out = xs.to_vec();
    sort(&mut out, reverse);
    out
}

/// Копия списка, упорядоченного по ключу.
pub fn sorted_by<T: Clone, K: AocCmp>(
    xs: &[T],
    mut key: impl FnMut(&T) -> K,
    reverse: bool,
) -> Vec<T> {
    let mut keyed: Vec<(K, usize)> = xs.iter().enumerate().map(|(i, x)| (key(x), i)).collect();
    keyed.sort_by(|a, b| {
        let ord = if reverse {
            b.0.aoc_cmp(&a.0)
        } else {
            a.0.aoc_cmp(&b.0)
        };
        ord.then_with(|| a.1.cmp(&b.1))
    });
    keyed.into_iter().map(|(_, i)| xs[i].clone()).collect()
}

/// Сортировка на месте по ключу.
pub fn sort_by<T, K: AocCmp>(xs: &mut [T], mut key: impl FnMut(&T) -> K, reverse: bool) {
    let mut keyed: Vec<(K, usize)> = xs.iter().enumerate().map(|(i, x)| (key(x), i)).collect();
    if xs.len() <= 1 {
        return;
    }
    keyed.sort_by(|a, b| {
        let ord = if reverse {
            b.0.aoc_cmp(&a.0)
        } else {
            a.0.aoc_cmp(&b.0)
        };
        ord.then_with(|| a.1.cmp(&b.1))
    });
    let mut perm: Vec<usize> = keyed.into_iter().map(|(_, i)| i).collect();
    for start in 0..perm.len() {
        let mut cur = start;
        loop {
            let next = perm[cur];
            perm[cur] = cur;
            if next == start {
                break;
            }
            xs.swap(cur, next);
            cur = next;
        }
    }
}

pub fn min_by_policy<T: Clone, K: AocCmp>(
    xs: &[T],
    line: u32,
    mut key: impl FnMut(&T) -> K,
    policy: RuntimePolicy,
) -> T {
    let Some(first) = xs.first() else {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "min от пустого списка",
        );
    };
    let mut best_index = 0;
    let mut best_key = key(first);
    for (index, item) in xs.iter().enumerate().skip(1) {
        let candidate = key(item);
        if candidate.aoc_cmp(&best_key).is_lt() {
            best_index = index;
            best_key = candidate;
        }
    }
    xs[best_index].clone()
}

pub fn min_by<T: Clone, K: AocCmp>(xs: &[T], line: u32, key: impl FnMut(&T) -> K) -> T {
    min_by_policy(xs, line, key, RuntimePolicy::Panic)
}

pub fn max_by_policy<T: Clone, K: AocCmp>(
    xs: &[T],
    line: u32,
    mut key: impl FnMut(&T) -> K,
    policy: RuntimePolicy,
) -> T {
    let Some(first) = xs.first() else {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "max от пустого списка",
        );
    };
    let mut best_index = 0;
    let mut best_key = key(first);
    for (index, item) in xs.iter().enumerate().skip(1) {
        let candidate = key(item);
        if candidate.aoc_cmp(&best_key).is_gt() {
            best_index = index;
            best_key = candidate;
        }
    }
    xs[best_index].clone()
}

pub fn max_by<T: Clone, K: AocCmp>(xs: &[T], line: u32, key: impl FnMut(&T) -> K) -> T {
    max_by_policy(xs, line, key, RuntimePolicy::Panic)
}

pub fn reversed<T: Clone>(xs: &[T]) -> Vec<T> {
    let mut out = xs.to_vec();
    out.reverse();
    out
}

pub fn zip2<A: Clone, B: Clone>(a: &[A], b: &[B]) -> Vec<(A, B)> {
    a.iter().cloned().zip(b.iter().cloned()).collect()
}

pub fn zip3<A: Clone, B: Clone, C: Clone>(a: &[A], b: &[B], c: &[C]) -> Vec<(A, B, C)> {
    a.iter()
        .cloned()
        .zip(b.iter().cloned())
        .zip(c.iter().cloned())
        .map(|((a, b), c)| (a, b, c))
        .collect()
}

pub fn zip4<A: Clone, B: Clone, C: Clone, D: Clone>(
    a: &[A],
    b: &[B],
    c: &[C],
    d: &[D],
) -> Vec<(A, B, C, D)> {
    a.iter()
        .cloned()
        .zip(zip3(b, c, d))
        .map(|(a, (b, c, d))| (a, b, c, d))
        .collect()
}

pub fn pairs<T: Clone>(xs: &[T]) -> Vec<(T, T)> {
    xs.windows(2)
        .map(|w| (w[0].clone(), w[1].clone()))
        .collect()
}

pub fn triples<T: Clone>(xs: &[T]) -> Vec<(T, T, T)> {
    xs.windows(3)
        .map(|w| (w[0].clone(), w[1].clone(), w[2].clone()))
        .collect()
}

pub fn count_by<T: Ord + Clone>(xs: &[T]) -> BTreeMap<T, i64> {
    let mut counts = BTreeMap::new();
    for x in xs {
        *counts.entry(x.clone()).or_insert(0) += 1;
    }
    counts
}

pub fn group_by<T: Clone, K: Ord>(xs: &[T], mut key: impl FnMut(&T) -> K) -> BTreeMap<K, Vec<T>> {
    let mut groups: BTreeMap<K, Vec<T>> = BTreeMap::new();
    for x in xs {
        groups.entry(key(x)).or_default().push(x.clone());
    }
    groups
}

pub fn unique<T: Ord + Clone>(xs: &[T]) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in xs {
        if seen.insert(x.clone()) {
            out.push(x.clone());
        }
    }
    out
}

pub fn try_transpose<T: Clone>(rows: &[Vec<T>]) -> Result<Vec<Vec<T>>, &'static str> {
    let width = rows.first().map(Vec::len).unwrap_or(0);
    if rows.iter().any(|row| row.len() != width) {
        return Err("transpose: строки разной длины");
    }
    let mut out = vec![Vec::with_capacity(rows.len()); width];
    for row in rows {
        for (column, item) in row.iter().enumerate() {
            out[column].push(item.clone());
        }
    }
    Ok(out)
}

pub fn transpose_policy<T: Clone>(
    rows: &[Vec<T>],
    line: u32,
    policy: RuntimePolicy,
) -> Vec<Vec<T>> {
    try_transpose(rows)
        .unwrap_or_else(|message| fail_core(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn transpose<T: Clone>(rows: &[Vec<T>], line: u32) -> Vec<Vec<T>> {
    transpose_policy(rows, line, RuntimePolicy::Panic)
}

pub fn to_set<T: Ord + Clone>(xs: &[T]) -> BTreeSet<T> {
    xs.iter().cloned().collect()
}

pub fn try_repeat<T: Clone>(item: &T, count: i64) -> Result<Vec<T>, String> {
    let cap = try_repeat_count_for::<T>(count)?;
    let mut out = try_vec_with_capacity::<T>(cap, "repeat")?;
    out.resize_with(cap, || item.clone());
    Ok(out)
}

pub fn repeat_at_policy<T: Clone>(
    item: &T,
    count: i64,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    try_repeat(item, count)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn repeat_at<T: Clone>(item: &T, count: i64, line: u32) -> Vec<T> {
    repeat_at_policy(item, count, line, RuntimePolicy::Panic)
}

pub fn repeat<T: Clone>(item: &T, count: i64) -> Vec<T> {
    repeat_at(item, count, 0)
}

pub fn concat<T: Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let mut out = a.to_vec();
    out.extend(b.iter().cloned());
    out
}

pub fn exclude<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let in_b: BTreeSet<&T> = b.iter().collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        if !in_b.contains(&x) && seen.insert(x) {
            out.push(x.clone());
        }
    }
    out
}

pub fn intersect<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let in_b: BTreeSet<&T> = b.iter().collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        if in_b.contains(&x) && seen.insert(x) {
            out.push(x.clone());
        }
    }
    out
}

pub fn union<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    unique(&concat(a, b))
}

pub fn symdiff<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let in_a: BTreeSet<&T> = a.iter().collect();
    let in_b: BTreeSet<&T> = b.iter().collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        if !in_b.contains(&x) && seen.insert(x) {
            out.push(x.clone());
        }
    }
    for x in b {
        if !in_a.contains(&x) && seen.insert(x) {
            out.push(x.clone());
        }
    }
    out
}

pub fn set_exclude<T: Ord + Clone>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> BTreeSet<T> {
    a.difference(b).cloned().collect()
}

pub fn set_intersect<T: Ord + Clone>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> BTreeSet<T> {
    a.intersection(b).cloned().collect()
}

pub fn set_union<T: Ord + Clone>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> BTreeSet<T> {
    a.union(b).cloned().collect()
}

pub fn set_to_vec<T: Clone>(s: &BTreeSet<T>) -> Vec<T> {
    s.iter().cloned().collect()
}

pub fn sum_set_int(s: &BTreeSet<i64>) -> i64 {
    s.iter().copied().fold(0i64, i64::wrapping_add)
}

pub fn sum_set_bool(s: &BTreeSet<bool>) -> i64 {
    s.iter().filter(|b| **b).count() as i64
}

pub fn prod_set_int(s: &BTreeSet<i64>) -> i64 {
    s.iter().copied().fold(1i64, i64::wrapping_mul)
}

pub fn min_of_set_policy<T: Clone>(s: &BTreeSet<T>, line: u32, policy: RuntimePolicy) -> T {
    s.iter().next().cloned().unwrap_or_else(|| {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "min от пустого множества",
        )
    })
}

pub fn min_of_set<T: Clone>(s: &BTreeSet<T>, line: u32) -> T {
    min_of_set_policy(s, line, RuntimePolicy::Panic)
}

pub fn max_of_set_policy<T: Clone>(s: &BTreeSet<T>, line: u32, policy: RuntimePolicy) -> T {
    s.iter().next_back().cloned().unwrap_or_else(|| {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "max от пустого множества",
        )
    })
}

pub fn max_of_set<T: Clone>(s: &BTreeSet<T>, line: u32) -> T {
    max_of_set_policy(s, line, RuntimePolicy::Panic)
}

pub fn set_remove_policy<T: Ord>(s: &mut BTreeSet<T>, value: &T, line: u32, policy: RuntimePolicy) {
    if !s.remove(value) {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "remove: значения в множестве нет",
        );
    }
}

pub fn set_remove<T: Ord>(s: &mut BTreeSet<T>, value: &T, line: u32) {
    set_remove_policy(s, value, line, RuntimePolicy::Panic);
}

pub fn set_count<T: Ord>(s: &BTreeSet<T>, value: &T) -> i64 {
    i64::from(s.contains(value))
}

pub fn set_map<T, R>(s: &BTreeSet<T>, f: impl FnMut(&T) -> R) -> Vec<R> {
    s.iter().map(f).collect()
}

pub fn set_filter<T: Ord + Clone>(
    s: &BTreeSet<T>,
    mut keep: impl FnMut(&T) -> bool,
) -> BTreeSet<T> {
    s.iter().filter(|x| keep(x)).cloned().collect()
}

pub fn set_reduce<T, S>(s: &BTreeSet<T>, mut acc: S, mut step: impl FnMut(&S, &T) -> S) -> S {
    for x in s {
        acc = step(&acc, x);
    }
    acc
}

pub fn set_fold<T, S>(s: &BTreeSet<T>, init: S, step: impl FnMut(&S, &T) -> S) -> S {
    set_reduce(s, init, step)
}

pub fn set_scan<T, S: Clone>(
    s: &BTreeSet<T>,
    mut acc: S,
    mut step: impl FnMut(&S, &T) -> S,
) -> Vec<S> {
    let mut out = Vec::with_capacity(s.len());
    for x in s {
        acc = step(&acc, x);
        out.push(acc.clone());
    }
    out
}

pub fn set_flat_map<T, R, C: IntoIterator<Item = R>>(
    s: &BTreeSet<T>,
    mut f: impl FnMut(&T) -> C,
) -> Vec<R> {
    let mut out = Vec::new();
    for x in s {
        out.extend(f(x));
    }
    out
}

pub fn set_filter_map<T, R>(s: &BTreeSet<T>, f: impl FnMut(&T) -> Option<R>) -> Vec<R> {
    s.iter().filter_map(f).collect()
}

pub fn set_find_first<T: Clone>(s: &BTreeSet<T>, mut pred: impl FnMut(&T) -> bool) -> Option<T> {
    s.iter().find(|x| pred(x)).cloned()
}

pub fn set_partition<T: Ord + Clone>(
    s: &BTreeSet<T>,
    mut pred: impl FnMut(&T) -> bool,
) -> (BTreeSet<T>, BTreeSet<T>) {
    let mut yes = BTreeSet::new();
    let mut no = BTreeSet::new();
    for x in s {
        if pred(x) {
            yes.insert(x.clone());
        } else {
            no.insert(x.clone());
        }
    }
    (yes, no)
}

pub fn set_count_if<T>(s: &BTreeSet<T>, mut pred: impl FnMut(&T) -> bool) -> i64 {
    s.iter().filter(|x| pred(x)).count() as i64
}

pub fn set_count_distinct_by<T, K: Ord>(s: &BTreeSet<T>, mut key: impl FnMut(&T) -> K) -> i64 {
    let mut seen = BTreeSet::new();
    for x in s {
        seen.insert(key(x));
    }
    seen.len() as i64
}

pub fn set_any_by<T>(s: &BTreeSet<T>, pred: impl FnMut(&T) -> bool) -> bool {
    s.iter().any(pred)
}

pub fn set_all_by<T>(s: &BTreeSet<T>, pred: impl FnMut(&T) -> bool) -> bool {
    s.iter().all(pred)
}

pub fn flatten_iter<'a, C, T>(xss: &'a [C]) -> Vec<T>
where
    &'a C: IntoIterator<Item = &'a T>,
    T: Clone + 'a,
{
    let mut out = Vec::new();
    for xs in xss {
        out.extend(xs.into_iter().cloned());
    }
    out
}

pub fn set_symdiff<T: Ord + Clone>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> BTreeSet<T> {
    a.symmetric_difference(b).cloned().collect()
}

pub fn zip_with_policy<A, B, R>(
    a: &[A],
    b: &[B],
    line: u32,
    f: impl FnMut(&A, &B) -> R,
    policy: RuntimePolicy,
) -> Vec<R> {
    if a.len() != b.len() {
        fail_alloc(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            format!(
                "длины списков в поэлементной операции не совпадают: {} и {}",
                a.len(),
                b.len()
            ),
        );
    }
    let mut f = f;
    a.iter().zip(b).map(|(x, y)| f(x, y)).collect()
}

pub fn zip_with<A, B, R>(a: &[A], b: &[B], line: u32, f: impl FnMut(&A, &B) -> R) -> Vec<R> {
    zip_with_policy(a, b, line, f, RuntimePolicy::Panic)
}

pub fn mask_policy<T: Clone>(xs: &[T], keep: &[bool], line: u32, policy: RuntimePolicy) -> Vec<T> {
    if xs.len() != keep.len() {
        fail_alloc(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            format!(
                "длина маски не совпадает с длиной списка: {} и {}",
                keep.len(),
                xs.len()
            ),
        );
    }
    xs.iter()
        .zip(keep)
        .filter(|(_, k)| **k)
        .map(|(x, _)| x.clone())
        .collect()
}

pub fn mask<T: Clone>(xs: &[T], keep: &[bool], line: u32) -> Vec<T> {
    mask_policy(xs, keep, line, RuntimePolicy::Panic)
}

pub fn pop_at_policy<T>(
    xs: &mut Vec<T>,
    index: Option<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> T {
    let position = match index {
        None => xs.len().checked_sub(1).unwrap_or_else(|| {
            fail_core(
                policy,
                RuntimeErrorKind::IndexOutOfBounds,
                line,
                "pop от пустого списка",
            )
        }),
        Some(i) => try_resolve_index(xs.len(), i).unwrap_or_else(|message| {
            fail_alloc(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
        }),
    };
    xs.remove(position)
}

pub fn pop_at<T>(xs: &mut Vec<T>, index: Option<i64>, line: u32) -> T {
    pop_at_policy(xs, index, line, RuntimePolicy::Panic)
}

pub fn remove_value_policy<T: PartialEq>(
    xs: &mut Vec<T>,
    value: &T,
    line: u32,
    policy: RuntimePolicy,
) {
    let position = xs.iter().position(|x| x == value).unwrap_or_else(|| {
        fail_core(
            policy,
            RuntimeErrorKind::UserFail,
            line,
            "remove: значения в списке нет",
        )
    });
    xs.remove(position);
}

pub fn remove_value<T: PartialEq>(xs: &mut Vec<T>, value: &T, line: u32) {
    remove_value_policy(xs, value, line, RuntimePolicy::Panic);
}

pub fn position<T: PartialEq>(xs: &[T], value: &T) -> i64 {
    xs.iter()
        .position(|x| x == value)
        .map(|i| i as i64)
        .unwrap_or(-1)
}

pub fn count<T: PartialEq>(xs: &[T], value: &T) -> i64 {
    xs.iter().filter(|x| *x == value).count() as i64
}

pub fn map<T, R>(xs: &[T], f: impl FnMut(&T) -> R) -> Vec<R> {
    xs.iter().map(f).collect()
}

pub fn filter<T: Clone>(xs: &[T], mut keep: impl FnMut(&T) -> bool) -> Vec<T> {
    xs.iter().filter(|x| keep(x)).cloned().collect()
}

pub fn reduce<T, S>(xs: &[T], mut acc: S, mut step: impl FnMut(&S, &T) -> S) -> S {
    for x in xs {
        acc = step(&acc, x);
    }
    acc
}

pub fn fold<T, S>(xs: &[T], init: S, step: impl FnMut(&S, &T) -> S) -> S {
    reduce(xs, init, step)
}

pub fn scan<T, S: Clone>(xs: &[T], mut acc: S, mut step: impl FnMut(&S, &T) -> S) -> Vec<S> {
    let mut out = Vec::with_capacity(xs.len());
    for x in xs {
        acc = step(&acc, x);
        out.push(acc.clone());
    }
    out
}

pub fn try_windows<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k <= 0 {
        return Err(format!(
            "windows: размер окна должен быть положительным, получено {k}"
        ));
    }
    let Ok(size) = usize::try_from(k) else {
        return Ok(Vec::new());
    };
    if size > xs.len() {
        return Ok(Vec::new());
    }
    let n_win = xs.len() - size + 1;
    let total_elems = (n_win as u128)
        .checked_mul(size as u128)
        .ok_or_else(|| crate::limit_error("windows"))?;
    let extra_headers = (n_win as u128)
        .checked_mul(core::mem::size_of::<Vec<T>>() as u128)
        .ok_or_else(|| crate::limit_error("windows"))?;
    let _ = try_check_alloc::<T>(total_elems, extra_headers, "windows")?;
    let cap = try_check_alloc::<Vec<T>>(n_win as u128, 0, "windows")?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "windows")?;
    for w in xs.windows(size) {
        let mut row = try_vec_with_capacity::<T>(size, "windows")?;
        row.extend_from_slice(w);
        out.push(row);
    }
    Ok(out)
}

pub fn windows_policy<T: Clone>(xs: &[T], k: i64, line: u32, policy: RuntimePolicy) -> Vec<Vec<T>> {
    try_windows(xs, k)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn windows<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    windows_policy(xs, k, line, RuntimePolicy::Panic)
}

pub fn try_chunks<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k <= 0 {
        return Err(format!(
            "chunks: размер куска должен быть положительным, получено {k}"
        ));
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(size) = usize::try_from(k) else {
        return Ok(vec![xs.to_vec()]);
    };
    Ok(xs.chunks(size).map(|c| c.to_vec()).collect())
}

pub fn chunks_policy<T: Clone>(xs: &[T], k: i64, line: u32, policy: RuntimePolicy) -> Vec<Vec<T>> {
    try_chunks(xs, k)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn chunks<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    chunks_policy(xs, k, line, RuntimePolicy::Panic)
}

pub fn try_take<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "take: число элементов не может быть отрицательным: {n}"
        ));
    }
    let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
    Ok(xs[..count].to_vec())
}

pub fn take_policy<T: Clone>(xs: &[T], n: i64, line: u32, policy: RuntimePolicy) -> Vec<T> {
    try_take(xs, n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn take<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    take_policy(xs, n, line, RuntimePolicy::Panic)
}

pub fn try_drop<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "drop: число элементов не может быть отрицательным: {n}"
        ));
    }
    let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
    Ok(xs[count..].to_vec())
}

pub fn drop_policy<T: Clone>(xs: &[T], n: i64, line: u32, policy: RuntimePolicy) -> Vec<T> {
    try_drop(xs, n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn drop<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    drop_policy(xs, n, line, RuntimePolicy::Panic)
}

pub fn enumerate<T: Clone>(xs: &[T]) -> Vec<(i64, T)> {
    xs.iter()
        .enumerate()
        .map(|(i, x)| (i as i64, x.clone()))
        .collect()
}

pub fn indices<T>(xs: &[T]) -> Vec<i64> {
    (0..xs.len() as i64).collect()
}

pub fn flat_map<T, R, C: IntoIterator<Item = R>>(xs: &[T], mut f: impl FnMut(&T) -> C) -> Vec<R> {
    let mut out = Vec::new();
    for x in xs {
        out.extend(f(x));
    }
    out
}

pub fn filter_map<T, R>(xs: &[T], f: impl FnMut(&T) -> Option<R>) -> Vec<R> {
    xs.iter().filter_map(f).collect()
}

pub fn find_first<T: Clone>(xs: &[T], mut pred: impl FnMut(&T) -> bool) -> Option<T> {
    xs.iter().find(|x| pred(x)).cloned()
}

pub fn partition<T: Clone>(xs: &[T], mut pred: impl FnMut(&T) -> bool) -> (Vec<T>, Vec<T>) {
    let mut yes = Vec::new();
    let mut no = Vec::new();
    for x in xs {
        if pred(x) {
            yes.push(x.clone());
        } else {
            no.push(x.clone());
        }
    }
    (yes, no)
}

pub fn rle<T: PartialEq + Clone>(xs: &[T]) -> Vec<(T, i64)> {
    let mut out: Vec<(T, i64)> = Vec::new();
    for x in xs {
        if let Some((last, count)) = out.last_mut()
            && last == x
        {
            *count += 1;
        } else {
            out.push((x.clone(), 1));
        }
    }
    out
}

pub fn count_if<T>(xs: &[T], mut pred: impl FnMut(&T) -> bool) -> i64 {
    xs.iter().filter(|x| pred(x)).count() as i64
}

pub fn count_distinct_by<T, K: Ord>(xs: &[T], mut key: impl FnMut(&T) -> K) -> i64 {
    let mut seen = BTreeSet::new();
    for x in xs {
        seen.insert(key(x));
    }
    seen.len() as i64
}

pub fn any_by<T>(xs: &[T], pred: impl FnMut(&T) -> bool) -> bool {
    xs.iter().any(pred)
}

pub fn all_by<T>(xs: &[T], pred: impl FnMut(&T) -> bool) -> bool {
    xs.iter().all(pred)
}

pub use all_by as all;
pub use any_by as any;

pub fn common_list<T: Ord + Clone>(
    xs: &[T],
    limit: Option<i64>,
    descending: bool,
    name: &str,
) -> Result<Vec<(T, i64)>, String> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(format!(
                "{name}: число элементов не может быть отрицательным: {n}"
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut positions: BTreeMap<&T, usize> = BTreeMap::new();
    let mut entries: Vec<(T, i64)> = Vec::new();
    for x in xs {
        if let Some(&idx) = positions.get(x) {
            entries[idx].1 += 1;
        } else {
            let idx = entries.len();
            positions.insert(x, idx);
            entries.push((x.clone(), 1));
        }
    }
    if descending {
        entries.sort_by_key(|entry| Reverse(entry.1));
    } else {
        entries.sort_by_key(|entry| entry.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries)
}

pub fn most_common_list_policy<T: Ord + Clone>(
    xs: &[T],
    limit: Option<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<(T, i64)> {
    common_list(xs, limit, true, "most_common")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn most_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    most_common_list_policy(xs, limit, line, RuntimePolicy::Panic)
}

pub fn least_common_list_policy<T: Ord + Clone>(
    xs: &[T],
    limit: Option<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<(T, i64)> {
    common_list(xs, limit, false, "least_common")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn least_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    least_common_list_policy(xs, limit, line, RuntimePolicy::Panic)
}

pub fn common_dict<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    descending: bool,
    name: &str,
) -> Result<Vec<(K, i64)>, String> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(format!(
                "{name}: число элементов не может быть отрицательным: {n}"
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut entries: Vec<(K, i64)> = map.iter().map(|(k, &v)| (k.clone(), v)).collect();
    if descending {
        entries.sort_by_key(|entry| Reverse(entry.1));
    } else {
        entries.sort_by_key(|entry| entry.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries)
}

pub fn most_common_dict_policy<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<(K, i64)> {
    common_dict(map, limit, true, "most_common")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn most_common_dict<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
) -> Vec<(K, i64)> {
    most_common_dict_policy(map, limit, line, RuntimePolicy::Panic)
}

pub fn least_common_dict_policy<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<(K, i64)> {
    common_dict(map, limit, false, "least_common")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn least_common_dict<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
) -> Vec<(K, i64)> {
    least_common_dict_policy(map, limit, line, RuntimePolicy::Panic)
}

pub fn try_sorted_first<T: AocCmp + Clone>(
    xs: &[T],
    n: i64,
    reverse: bool,
) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "sorted: число элементов не может быть отрицательным: {n}"
        ));
    }
    if n == 0 || xs.is_empty() {
        return Ok(Vec::new());
    }
    let mut order: Vec<usize> = (0..xs.len()).collect();
    let cmp = |&a: &usize, &b: &usize| {
        let ord = if reverse {
            xs[b].aoc_cmp(&xs[a])
        } else {
            xs[a].aoc_cmp(&xs[b])
        };
        ord.then_with(|| a.cmp(&b))
    };
    let take = usize::try_from(n).unwrap_or(usize::MAX);
    if take < order.len() {
        order.select_nth_unstable_by(take, cmp);
        order.truncate(take);
    }
    order.sort_unstable_by(cmp);
    Ok(order.into_iter().map(|i| xs[i].clone()).collect())
}

pub fn sorted_first_policy<T: AocCmp + Clone>(
    xs: &[T],
    n: i64,
    reverse: bool,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    try_sorted_first(xs, n, reverse)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn sorted_first<T: AocCmp + Clone>(xs: &[T], n: i64, reverse: bool, line: u32) -> Vec<T> {
    sorted_first_policy(xs, n, reverse, line, RuntimePolicy::Panic)
}

pub fn sort_first_policy<T: AocCmp + Clone>(
    xs: &mut Vec<T>,
    n: i64,
    reverse: bool,
    line: u32,
    policy: RuntimePolicy,
) {
    *xs = sorted_first_policy(xs, n, reverse, line, policy);
}

pub fn sort_first<T: AocCmp + Clone>(xs: &mut Vec<T>, n: i64, reverse: bool, line: u32) {
    *xs = sorted_first(xs, n, reverse, line);
}

pub fn try_sorted_by_first<T: Clone, K: AocCmp>(
    xs: &[T],
    mut key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "sorted: число элементов не может быть отрицательным: {n}"
        ));
    }
    if n == 0 || xs.is_empty() {
        return Ok(Vec::new());
    }
    let mut keyed: Vec<(K, usize)> = xs.iter().enumerate().map(|(i, x)| (key(x), i)).collect();
    let cmp = |a: &(K, usize), b: &(K, usize)| {
        let ord = if reverse {
            b.0.aoc_cmp(&a.0)
        } else {
            a.0.aoc_cmp(&b.0)
        };
        ord.then_with(|| a.1.cmp(&b.1))
    };
    let take = usize::try_from(n).unwrap_or(usize::MAX);
    if take < keyed.len() {
        keyed.select_nth_unstable_by(take, cmp);
        keyed.truncate(take);
    }
    keyed.sort_unstable_by(cmp);
    Ok(keyed.into_iter().map(|(_, i)| xs[i].clone()).collect())
}

pub fn sorted_by_first_policy<T: Clone, K: AocCmp>(
    xs: &[T],
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    try_sorted_by_first(xs, key, n, reverse)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn sorted_by_first<T: Clone, K: AocCmp>(
    xs: &[T],
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
) -> Vec<T> {
    sorted_by_first_policy(xs, key, n, reverse, line, RuntimePolicy::Panic)
}

pub fn sort_by_first_policy<T: Clone, K: AocCmp>(
    xs: &mut Vec<T>,
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
    policy: RuntimePolicy,
) {
    *xs = sorted_by_first_policy(xs, key, n, reverse, line, policy);
}

pub fn sort_by_first<T: Clone, K: AocCmp>(
    xs: &mut Vec<T>,
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
) {
    *xs = sorted_by_first(xs, key, n, reverse, line);
}

pub fn dict_items<K: Clone, V: Clone>(map: &BTreeMap<K, V>) -> Vec<(K, V)> {
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn get_or<'a, K: Ord, V>(map: &'a BTreeMap<K, V>, key: &K, default: &'a V) -> &'a V {
    map.get(key).unwrap_or(default)
}

pub fn gcd(a: i64, b: i64) -> i64 {
    gcd_at(a, b, 0)
}

pub fn gcd_at_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i64::try_from(a).unwrap_or_else(|_| {
        fail_core(
            policy,
            RuntimeErrorKind::Overflow,
            line,
            "gcd: результат не помещается в целое число",
        )
    })
}

pub fn gcd_at(a: i64, b: i64, line: u32) -> i64 {
    gcd_at_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn lcm(xs: &[i64]) -> i64 {
    lcm_at(xs, 0)
}

pub fn lcm_at_policy(xs: &[i64], line: u32, policy: RuntimePolicy) -> i64 {
    if xs.contains(&0) {
        return 0;
    }
    let mut result = 1i64;
    for &value in xs {
        let value = value.checked_abs().unwrap_or_else(|| {
            fail_core(
                policy,
                RuntimeErrorKind::Overflow,
                line,
                "lcm: результат не помещается в целое число",
            )
        });
        result = (result / gcd(result, value))
            .checked_mul(value)
            .unwrap_or_else(|| {
                fail_core(
                    policy,
                    RuntimeErrorKind::Overflow,
                    line,
                    "lcm: результат не помещается в целое число",
                )
            });
    }
    result
}

pub fn lcm_at(xs: &[i64], line: u32) -> i64 {
    lcm_at_policy(xs, line, RuntimePolicy::Panic)
}

pub fn try_mod_pow(a: i64, e: i64, m: i64) -> Result<i64, String> {
    if m <= 0 {
        return Err(format!(
            "mod_pow: модуль должен быть положительным, получено {m}"
        ));
    }
    if e < 0 {
        return Err(format!("mod_pow: степень не может быть отрицательной: {e}"));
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

pub fn mod_pow_policy(a: i64, e: i64, m: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_mod_pow(a, e, m)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn mod_pow(a: i64, e: i64, m: i64, line: u32) -> i64 {
    mod_pow_policy(a, e, m, line, RuntimePolicy::Panic)
}

pub fn mod_inv(a: i64, m: i64) -> Option<i64> {
    if m <= 0 {
        return None;
    }
    let m128 = m as i128;
    let (mut old_r, mut r) = ((a as i128).rem_euclid(m128), m128);
    let (mut old_s, mut s) = (1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    (old_r == 1).then(|| old_s.rem_euclid(m128) as i64)
}

pub fn try_digits(n: i64, base: i64) -> Result<Vec<i64>, String> {
    if base < 2 {
        return Err(format!(
            "digits: основание должно быть не меньше 2, получено {base}"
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

pub fn digits_policy(n: i64, base: i64, line: u32, policy: RuntimePolicy) -> Vec<i64> {
    try_digits(n, base)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn digits(n: i64, base: i64, line: u32) -> Vec<i64> {
    digits_policy(n, base, line, RuntimePolicy::Panic)
}

pub fn try_from_digits(ds: &[i64], base: i64) -> Result<i64, String> {
    if base < 2 {
        return Err(format!(
            "from_digits: основание должно быть не меньше 2, получено {base}"
        ));
    }
    let mut acc = 0i64;
    for &d in ds {
        acc = acc
            .checked_mul(base)
            .and_then(|v| v.checked_add(d))
            .ok_or_else(|| "from_digits: переполнение целого числа".to_string())?;
    }
    Ok(acc)
}

pub fn from_digits_policy(ds: &[i64], base: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_from_digits(ds, base)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::Overflow, line, message))
}

pub fn from_digits(ds: &[i64], base: i64, line: u32) -> i64 {
    from_digits_policy(ds, base, line, RuntimePolicy::Panic)
}

pub fn try_isqrt(n: i64) -> Result<i64, String> {
    if n < 0 {
        return Err(format!("isqrt: корень из отрицательного числа {n}"));
    }
    Ok((n as u64).isqrt() as i64)
}

pub fn isqrt_policy(n: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_isqrt(n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn isqrt(n: i64, line: u32) -> i64 {
    isqrt_policy(n, line, RuntimePolicy::Panic)
}

pub fn divmod_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> (i64, i64) {
    (
        crate::rt::idiv_policy(a, b, line, policy),
        crate::rt::imod_policy(a, b, line, policy),
    )
}

pub fn divmod(a: i64, b: i64, line: u32) -> (i64, i64) {
    divmod_policy(a, b, line, RuntimePolicy::Panic)
}

pub fn try_clamp_int(x: i64, lo: i64, hi: i64) -> Result<i64, String> {
    if lo > hi {
        return Err(format!("clamp: нижняя граница {lo} больше верхней {hi}"));
    }
    Ok(x.clamp(lo, hi))
}

pub fn clamp_int_policy(x: i64, lo: i64, hi: i64, line: u32, policy: RuntimePolicy) -> i64 {
    try_clamp_int(x, lo, hi)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn clamp_int(x: i64, lo: i64, hi: i64, line: u32) -> i64 {
    clamp_int_policy(x, lo, hi, line, RuntimePolicy::Panic)
}

pub fn try_clamp_float(x: f64, lo: f64, hi: f64) -> Result<f64, String> {
    if lo > hi {
        return Err(format!("clamp: нижняя граница {lo} больше верхней {hi}"));
    }
    if lo.is_nan() || hi.is_nan() {
        return Err("clamp: границы не могут быть NaN".to_string());
    }
    Ok(if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    })
}

pub fn clamp_float_policy(x: f64, lo: f64, hi: f64, line: u32, policy: RuntimePolicy) -> f64 {
    try_clamp_float(x, lo, hi)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn clamp_float(x: f64, lo: f64, hi: f64, line: u32) -> f64 {
    clamp_float_policy(x, lo, hi, line, RuntimePolicy::Panic)
}

pub fn try_insert_pos(len: usize, index: i64) -> Result<usize, String> {
    let len128 = len as i128;
    let position = if index < 0 {
        len128 + i128::from(index)
    } else {
        i128::from(index)
    };
    if position < 0 || position > len128 {
        return Err(format!("индекс {index} вне списка длины {len}"));
    }
    usize::try_from(position).map_err(|_| format!("индекс {index} вне диапазона"))
}

pub fn insert_policy<T>(xs: &mut Vec<T>, index: i64, item: T, line: u32, policy: RuntimePolicy) {
    let pos = try_insert_pos(xs.len(), index).unwrap_or_else(|message| {
        fail_alloc(policy, RuntimeErrorKind::IndexOutOfBounds, line, message)
    });
    xs.insert(pos, item);
}

pub fn insert<T>(xs: &mut Vec<T>, index: i64, item: T, line: u32) {
    insert_policy(xs, index, item, line, RuntimePolicy::Panic);
}

/// Направления вращения для `rotate`/`roll` и `rotate_to`/`roll_to`.
pub const DIR_LEFT: i64 = -1;
pub const DIR_RIGHT: i64 = 1;

pub fn check_rotate_dir(dir: i64, name: &str) -> Result<(), String> {
    if dir == DIR_LEFT || dir == DIR_RIGHT {
        Ok(())
    } else {
        Err(format!(
            "{name}: направление dir должно быть LEFT/FORWARD (-1) или RIGHT/BACK (1), получено {dir}"
        ))
    }
}

pub fn try_rotate_left_amount(len: usize, k: i64, dir: i64, name: &str) -> Result<usize, String> {
    check_rotate_dir(dir, name)?;
    if len == 0 {
        return Ok(0);
    }
    let shift = if dir == DIR_LEFT {
        k as i128
    } else {
        -(k as i128)
    };
    usize::try_from(shift.rem_euclid(len as i128))
        .map_err(|_| format!("{name}: индекс вне диапазона"))
}

pub fn try_find_rotate_to<T: PartialEq>(
    xs: &[T],
    target: &T,
    dir: i64,
    name: &str,
) -> Result<Option<(usize, i64)>, String> {
    check_rotate_dir(dir, name)?;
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
        if &xs[idx] == target {
            return Ok(Some((idx, steps as i64)));
        }
    }
    Ok(None)
}

pub fn rotate_list_policy<T: Clone>(
    xs: &[T],
    k: i64,
    dir: i64,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    let shift = try_rotate_left_amount(xs.len(), k, dir, "rotate")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message));
    let mut out = xs.to_vec();
    out.rotate_left(shift);
    out
}

pub fn rotate_list<T: Clone>(xs: &[T], k: i64, dir: i64, line: u32) -> Vec<T> {
    rotate_list_policy(xs, k, dir, line, RuntimePolicy::Panic)
}

pub fn rotate_list_mut_policy<T>(xs: &mut [T], k: i64, dir: i64, line: u32, policy: RuntimePolicy) {
    let shift = try_rotate_left_amount(xs.len(), k, dir, "rotate!")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message));
    xs.rotate_left(shift);
}

pub fn rotate_list_mut<T>(xs: &mut [T], k: i64, dir: i64, line: u32) {
    rotate_list_mut_policy(xs, k, dir, line, RuntimePolicy::Panic);
}

pub fn rotate_str_policy(s: &str, k: i64, dir: i64, line: u32, policy: RuntimePolicy) -> String {
    let mut chars: Vec<char> = s.chars().collect();
    let shift = try_rotate_left_amount(chars.len(), k, dir, "rotate")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message));
    chars.rotate_left(shift);
    chars.into_iter().collect()
}

pub fn rotate_str(s: &str, k: i64, dir: i64, line: u32) -> String {
    rotate_str_policy(s, k, dir, line, RuntimePolicy::Panic)
}

pub fn rotate_str_mut_policy(s: &mut String, k: i64, dir: i64, line: u32, policy: RuntimePolicy) {
    let mut chars: Vec<char> = s.chars().collect();
    let shift = try_rotate_left_amount(chars.len(), k, dir, "rotate!")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message));
    chars.rotate_left(shift);
    *s = chars.into_iter().collect();
}

pub fn rotate_str_mut(s: &mut String, k: i64, dir: i64, line: u32) {
    rotate_str_mut_policy(s, k, dir, line, RuntimePolicy::Panic);
}

pub fn rotate_to_list_policy<T: PartialEq + Clone>(
    xs: &[T],
    target: &T,
    dir: i64,
    line: u32,
    policy: RuntimePolicy,
) -> (Vec<T>, i64) {
    match try_find_rotate_to(xs, target, dir, "rotate_to")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
    {
        Some((idx, steps)) => {
            let mut out = xs.to_vec();
            out.rotate_left(idx);
            (out, steps)
        }
        None => (Vec::new(), 0),
    }
}

pub fn rotate_to_list<T: PartialEq + Clone>(
    xs: &[T],
    target: &T,
    dir: i64,
    line: u32,
) -> (Vec<T>, i64) {
    rotate_to_list_policy(xs, target, dir, line, RuntimePolicy::Panic)
}

pub fn rotate_to_list_mut_policy<T: PartialEq>(
    xs: &mut Vec<T>,
    target: &T,
    dir: i64,
    line: u32,
    policy: RuntimePolicy,
) -> i64 {
    match try_find_rotate_to(xs, target, dir, "rotate_to!")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
    {
        Some((idx, steps)) => {
            xs.rotate_left(idx);
            steps
        }
        None => {
            xs.clear();
            0
        }
    }
}

pub fn rotate_to_list_mut<T: PartialEq>(xs: &mut Vec<T>, target: &T, dir: i64, line: u32) -> i64 {
    rotate_to_list_mut_policy(xs, target, dir, line, RuntimePolicy::Panic)
}

pub fn rotate_to_str_policy(
    s: &str,
    target: char,
    dir: i64,
    line: u32,
    policy: RuntimePolicy,
) -> (String, i64) {
    let mut chars: Vec<char> = s.chars().collect();
    match try_find_rotate_to(&chars, &target, dir, "rotate_to")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
    {
        Some((idx, steps)) => {
            chars.rotate_left(idx);
            (chars.into_iter().collect(), steps)
        }
        None => (String::new(), 0),
    }
}

pub fn rotate_to_str(s: &str, target: char, dir: i64, line: u32) -> (String, i64) {
    rotate_to_str_policy(s, target, dir, line, RuntimePolicy::Panic)
}

pub fn rotate_to_str_mut_policy(
    s: &mut String,
    target: char,
    dir: i64,
    line: u32,
    policy: RuntimePolicy,
) -> i64 {
    let mut chars: Vec<char> = s.chars().collect();
    match try_find_rotate_to(&chars, &target, dir, "rotate_to!")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
    {
        Some((idx, steps)) => {
            chars.rotate_left(idx);
            *s = chars.into_iter().collect();
            steps
        }
        None => {
            s.clear();
            0
        }
    }
}

pub fn rotate_to_str_mut(s: &mut String, target: char, dir: i64, line: u32) -> i64 {
    rotate_to_str_mut_policy(s, target, dir, line, RuntimePolicy::Panic)
}

pub fn join_chars_policy(xs: &[char], sep: &str, line: u32, policy: RuntimePolicy) -> String {
    if xs.is_empty() {
        return String::new();
    }
    let mut chars_bytes = 0u128;
    for &c in xs {
        chars_bytes = chars_bytes.saturating_add(c.len_utf8() as u128);
    }
    let sep_bytes = ((xs.len() - 1) as u128).saturating_mul(sep.len() as u128);
    let total_bytes = chars_bytes.saturating_add(sep_bytes);
    let cap = try_check_alloc::<u8>(total_bytes, 0, "join")
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message));
    let mut out = String::new();
    if out.try_reserve_exact(cap).is_err() {
        fail_alloc(
            policy,
            RuntimeErrorKind::AllocLimit,
            line,
            "join: не удалось выделить память",
        );
    }
    for (i, &c) in xs.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

pub fn join_chars(xs: &[char], sep: &str) -> String {
    join_chars_policy(xs, sep, 0, RuntimePolicy::Panic)
}

pub fn join_any_policy<T: crate::Show>(
    xs: &[T],
    sep: &str,
    line: u32,
    policy: RuntimePolicy,
) -> String {
    if xs.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let mut scratch = String::new();
    for (i, item) in xs.iter().enumerate() {
        let text = item.as_top_str().unwrap_or_else(|| {
            scratch.clear();
            item.show_top(&mut scratch);
            &scratch
        });
        let separator = if i == 0 { "" } else { sep };
        let total = out.len() as u128 + separator.len() as u128 + text.len() as u128;
        let needed = try_check_alloc::<u8>(total, 0, "join")
            .unwrap_or_else(|err| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, err));
        if needed > out.capacity() {
            let limit = crate::max_single_alloc_bytes().min(isize::MAX as u128) as usize;
            let target = needed.max(out.capacity().saturating_mul(2).min(limit));
            if out.try_reserve_exact(target - out.len()).is_err() {
                fail_alloc(
                    policy,
                    RuntimeErrorKind::AllocLimit,
                    line,
                    "join: не удалось выделить память",
                );
            }
        }
        out.push_str(separator);
        out.push_str(text);
    }
    out
}

pub fn join_any<T: crate::Show>(xs: &[T], sep: &str) -> String {
    join_any_policy(xs, sep, 0, RuntimePolicy::Panic)
}

pub fn try_divisors(n: i64) -> Result<Vec<i64>, String> {
    if n <= 0 {
        return Err(format!(
            "divisors: число должно быть положительным, получено {n}"
        ));
    }
    let val = n as u64;
    let root = val.isqrt();
    let mut small = Vec::new();
    let mut large = Vec::new();
    for d in 1..=root {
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

pub fn divisors_policy(n: i64, line: u32, policy: RuntimePolicy) -> Vec<i64> {
    try_divisors(n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::UserFail, line, message))
}

pub fn divisors(n: i64, line: u32) -> Vec<i64> {
    divisors_policy(n, line, RuntimePolicy::Panic)
}

pub fn try_repeat_to_list<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!("repeat_to: длина не может быть отрицательной: {n}"));
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    if xs.is_empty() {
        return Err(format!(
            "repeat_to: нельзя повторить пустую последовательность до длины {n}"
        ));
    }
    let target = try_check_alloc::<T>(n as u128, 0, "repeat_to")?;
    let mut out = try_vec_with_capacity::<T>(target, "repeat_to")?;
    let full = target / xs.len();
    let rem = target % xs.len();
    for _ in 0..full {
        out.extend_from_slice(xs);
    }
    if rem > 0 {
        out.extend_from_slice(&xs[..rem]);
    }
    Ok(out)
}

pub fn repeat_to_list_policy<T: Clone>(
    xs: &[T],
    n: i64,
    line: u32,
    policy: RuntimePolicy,
) -> Vec<T> {
    try_repeat_to_list(xs, n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn repeat_to_list<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    repeat_to_list_policy(xs, n, line, RuntimePolicy::Panic)
}

pub fn try_repeat_to_str(s: &str, n: i64) -> Result<String, String> {
    if n < 0 {
        return Err(format!("repeat_to: длина не может быть отрицательной: {n}"));
    }
    if n == 0 {
        return Ok(String::new());
    }
    let char_len = s.chars().count();
    if char_len == 0 {
        return Err(format!(
            "repeat_to: нельзя повторить пустую последовательность до длины {n}"
        ));
    }
    let n_u = n as u128;
    let char_len_u = char_len as u128;
    let full_u = n_u / char_len_u;
    let rem_u = usize::try_from(n_u % char_len_u).map_err(|_| crate::limit_error("repeat_to"))?;
    let rem_bytes = if rem_u == 0 {
        0
    } else {
        s.char_indices().nth(rem_u).map_or(s.len(), |(idx, _)| idx)
    };
    let cap_u = full_u
        .checked_mul(s.len() as u128)
        .and_then(|b| b.checked_add(rem_bytes as u128))
        .unwrap_or(u128::MAX);
    let cap = try_check_alloc::<u8>(cap_u, 0, "repeat_to")?;
    let full = usize::try_from(full_u).map_err(|_| crate::limit_error("repeat_to"))?;
    let mut out = String::new();
    out.try_reserve_exact(cap)
        .map_err(|_| "repeat_to: не удалось выделить память".to_string())?;
    for _ in 0..full {
        out.push_str(s);
    }
    if rem_bytes > 0 {
        out.push_str(&s[..rem_bytes]);
    }
    Ok(out)
}

pub fn repeat_to_str_policy(s: &str, n: i64, line: u32, policy: RuntimePolicy) -> String {
    try_repeat_to_str(s, n)
        .unwrap_or_else(|message| fail_alloc(policy, RuntimeErrorKind::AllocLimit, line, message))
}

pub fn repeat_to_str(s: &str, n: i64, line: u32) -> String {
    repeat_to_str_policy(s, n, line, RuntimePolicy::Panic)
}

fn kmp_period_len<T: PartialEq>(xs: &[T]) -> usize {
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

fn wildcard_period<T: PartialEq + Clone>(
    xs: &[T],
    wild: &T,
    fill: Option<&T>,
) -> (usize, Option<Vec<T>>) {
    let n = xs.len();
    if n == 0 {
        return (0, Some(Vec::new()));
    }
    let known: Vec<(usize, usize)> = xs
        .iter()
        .enumerate()
        .filter(|(_, x)| *x != wild)
        .map(|(i, _)| (i, i))
        .collect();
    let fallback = fill.unwrap_or(wild);
    if known.is_empty() {
        return (1, Some(vec![fallback.clone()]));
    }
    let mut stamp = vec![(0usize, 0usize); n];
    for k in 1..=n {
        let mut ok = true;
        for &(idx, val_idx) in &known {
            let r = idx % k;
            if stamp[r].0 != k {
                stamp[r] = (k, val_idx);
            } else if xs[stamp[r].1] != xs[val_idx] {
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
            return (k, Some(pat));
        }
    }
    unreachable!("k = n всегда подходит")
}

pub fn period_len_list<T: PartialEq + Clone>(xs: &[T], wild: Option<&T>) -> i64 {
    match wild {
        None => kmp_period_len(xs) as i64,
        Some(w) => wildcard_period(xs, w, None).0 as i64,
    }
}

pub fn period_list<T: PartialEq + Clone>(xs: &[T], wild: Option<&T>, fill: Option<&T>) -> Vec<T> {
    match wild {
        None => {
            let k = kmp_period_len(xs);
            xs[..k].to_vec()
        }
        Some(w) => wildcard_period(xs, w, fill).1.unwrap_or_default(),
    }
}

pub fn period_len_str(s: &str, wild: Option<char>) -> i64 {
    let chars: Vec<char> = s.chars().collect();
    period_len_list(&chars, wild.as_ref())
}

pub fn period_str(s: &str, wild: Option<char>, fill: Option<char>) -> String {
    let chars: Vec<char> = s.chars().collect();
    period_list(&chars, wild.as_ref(), fill.as_ref())
        .into_iter()
        .collect()
}

/// Первый индекс в `[lo, hi)`, где монотонный предикат `pred` истинен, или `hi` (если `lo >= hi`, то `lo`).
pub fn bsearch(mut lo: i64, mut hi: i64, mut pred: impl FnMut(i64) -> bool) -> i64 {
    while lo < hi {
        let mid = (lo as i128 + (hi as i128 - lo as i128) / 2) as i64;
        if pred(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}
