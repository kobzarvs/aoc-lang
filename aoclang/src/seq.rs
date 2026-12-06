//! Операции над наборами: суммы, минимумы, сортировка, группировка — то, что в сгенерированном
//! коде неудобно записывать цепочками методов стандартной библиотеки.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::rt::fail;

/// Тотальное сравнение для всех значений языка, включая `f64` (`total_cmp`) и `Grid`.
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

impl AocCmp for i64 {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for f64 {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.total_cmp(other)
    }
}

impl AocCmp for bool {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for char {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for String {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for str {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl<T: AocCmp + ?Sized> AocCmp for &T {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        (**self).aoc_cmp(*other)
    }
}

impl AocCmp for () {
    fn aoc_cmp(&self, _other: &Self) -> Ordering {
        Ordering::Equal
    }
}

impl AocCmp for crate::Grid {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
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
pub fn min_of<T: PartialOrd + Clone>(xs: &[T], line: u32) -> T {
    xs.iter()
        .cloned()
        .reduce(|a, b| if b < a { b } else { a })
        .unwrap_or_else(|| fail(line, "min от пустого списка"))
}

pub fn max_of<T: PartialOrd + Clone>(xs: &[T], line: u32) -> T {
    xs.iter()
        .cloned()
        .reduce(|a, b| if b > a { b } else { a })
        .unwrap_or_else(|| fail(line, "max от пустого списка"))
}

pub fn mean_int(xs: &[i64], line: u32) -> f64 {
    if xs.is_empty() {
        fail(line, "среднее пустого списка");
    }
    xs.iter().map(|&x| i128::from(x)).sum::<i128>() as f64 / xs.len() as f64
}

pub fn mean_float(xs: &[f64], line: u32) -> f64 {
    if xs.is_empty() {
        fail(line, "среднее пустого списка");
    }
    xs.iter().sum::<f64>() / xs.len() as f64
}

/// Медиана: для чётного числа элементов — меньший из двух средних.
pub fn median<T: AocCmp + Clone>(xs: &[T], line: u32) -> T {
    if xs.is_empty() {
        fail(line, "медиана пустого списка");
    }
    let mut out = xs.to_vec();
    sort(&mut out, false);
    out[(out.len() - 1) / 2].clone()
}

pub fn median_float(xs: &[f64], line: u32) -> f64 {
    if xs.is_empty() {
        fail(line, "медиана пустого списка");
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

/// Копия списка в возрастающем порядке; `reverse` — в убывающем. Устойчиво: равные элементы
/// сохраняют порядок (как в Python).
pub fn sorted<T: AocCmp + Clone>(xs: &[T], reverse: bool) -> Vec<T> {
    let mut out = xs.to_vec();
    sort(&mut out, reverse);
    out
}

/// Копия списка, упорядоченного по ключу.
/// Вычисляет `key` ровно по одному разу на элемент слева направо (включая список длины 1).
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
/// Вычисляет `key` ровно по одному разу на элемент слева направо (включая список длины 1),
/// не требуя `T: Clone`.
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

/// Элемент с наименьшим ключом — первый из равных; пустой список останавливает программу.
pub fn min_by<T: Clone, K: AocCmp>(xs: &[T], line: u32, mut key: impl FnMut(&T) -> K) -> T {
    let Some(first) = xs.first() else {
        fail(line, "min от пустого списка");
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

/// Элемент с наибольшим ключом — первый из равных, как в Python.
pub fn max_by<T: Clone, K: AocCmp>(xs: &[T], line: u32, mut key: impl FnMut(&T) -> K) -> T {
    let Some(first) = xs.first() else {
        fail(line, "max от пустого списка");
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

/// «элемент → число вхождений».
pub fn count_by<T: Ord + Clone>(xs: &[T]) -> BTreeMap<T, i64> {
    let mut counts = BTreeMap::new();
    for x in xs {
        *counts.entry(x.clone()).or_insert(0) += 1;
    }
    counts
}

/// «ключ → список элементов».
pub fn group_by<T: Clone, K: Ord>(xs: &[T], mut key: impl FnMut(&T) -> K) -> BTreeMap<K, Vec<T>> {
    let mut groups: BTreeMap<K, Vec<T>> = BTreeMap::new();
    for x in xs {
        groups.entry(key(x)).or_default().push(x.clone());
    }
    groups
}

/// Без повторов, в порядке появления.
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

/// Строки и столбцы меняются местами; строки должны быть одной длины.
pub fn transpose<T: Clone>(rows: &[Vec<T>], line: u32) -> Vec<Vec<T>> {
    let width = rows.first().map(Vec::len).unwrap_or(0);
    if rows.iter().any(|row| row.len() != width) {
        fail(line, "transpose: строки разной длины");
    }
    let mut out = vec![Vec::with_capacity(rows.len()); width];
    for row in rows {
        for (column, item) in row.iter().enumerate() {
            out[column].push(item.clone());
        }
    }
    out
}

pub fn to_set<T: Ord + Clone>(xs: &[T]) -> BTreeSet<T> {
    xs.iter().cloned().collect()
}

pub fn repeat_at<T: Clone>(item: &T, count: i64, line: u32) -> Vec<T> {
    try_repeat(item, count).unwrap_or_else(|message| fail(line, message))
}

fn try_repeat<T: Clone>(item: &T, count: i64) -> Result<Vec<T>, String> {
    let cap = crate::rt::try_repeat_count_for::<T>(count)?;
    let mut out = crate::rt::try_vec_with_capacity::<T>(cap, "repeat")?;
    out.resize_with(cap, || item.clone());
    Ok(out)
}

pub fn repeat<T: Clone>(item: &T, count: i64) -> Vec<T> {
    repeat_at(item, count, 0)
}

// ---- операции над наборами данных

/// `a ++ b`: сначала `a`, затем `b`, повторы сохраняются.
pub fn concat<T: Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let mut out = a.to_vec();
    out.extend(b.iter().cloned());
    out
}

/// `a -- b`: значения из `a`, которых нет в `b`; порядок — по первому вхождению, повторы убраны.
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

/// `a & b`: значения, которые есть в обоих.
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

/// `a | b`: все значения из обоих, без повторов.
pub fn union<T: Ord + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    unique(&concat(a, b))
}

/// `a ^ b`: значения, которые есть ровно в одном из списков.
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

pub fn min_of_set<T: Clone>(s: &BTreeSet<T>, line: u32) -> T {
    s.iter()
        .next()
        .cloned()
        .unwrap_or_else(|| fail(line, "min от пустого множества"))
}

pub fn max_of_set<T: Clone>(s: &BTreeSet<T>, line: u32) -> T {
    s.iter()
        .next_back()
        .cloned()
        .unwrap_or_else(|| fail(line, "max от пустого множества"))
}

pub fn set_remove<T: Ord>(s: &mut BTreeSet<T>, value: &T, line: u32) {
    if !s.remove(value) {
        fail(line, "remove: значения в множестве нет");
    }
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

/// Поэлементная операция над двумя списками одной длины.
pub fn zip_with<A, B, R>(a: &[A], b: &[B], line: u32, f: impl FnMut(&A, &B) -> R) -> Vec<R> {
    if a.len() != b.len() {
        fail(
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

/// `xs[mask]`: элементы, для которых маска истинна.
pub fn mask<T: Clone>(xs: &[T], keep: &[bool], line: u32) -> Vec<T> {
    if xs.len() != keep.len() {
        fail(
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

/// `pop()` или `pop(i)`: удалённый элемент.
pub fn pop_at<T>(xs: &mut Vec<T>, index: Option<i64>, line: u32) -> T {
    let position = match index {
        None => xs
            .len()
            .checked_sub(1)
            .unwrap_or_else(|| fail(line, "pop от пустого списка")),
        Some(i) => usize_at(xs, i, line),
    };
    xs.remove(position)
}

pub fn remove_value<T: PartialEq>(xs: &mut Vec<T>, value: &T, line: u32) {
    let position = xs
        .iter()
        .position(|x| x == value)
        .unwrap_or_else(|| fail(line, "remove: значения в списке нет"));
    xs.remove(position);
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

/// Свёртка списка с произвольным типом аккумулятора (синоним `reduce`).
pub fn fold<T, S>(xs: &[T], init: S, step: impl FnMut(&S, &T) -> S) -> S {
    reduce(xs, init, step)
}

/// Промежуточные состояния свёртки после каждого элемента (длина равна `xs.len()`).
pub fn scan<T, S: Clone>(xs: &[T], mut acc: S, mut step: impl FnMut(&S, &T) -> S) -> Vec<S> {
    let mut out = Vec::with_capacity(xs.len());
    for x in xs {
        acc = step(&acc, x);
        out.push(acc.clone());
    }
    out
}

/// Скользящие окна длины `k`; `k <= 0` останавливает программу.
pub fn windows<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_windows(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_windows<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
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
    Ok(xs.windows(size).map(|w| w.to_vec()).collect())
}

/// Разбиение списка на куски длины `k` (последний может быть короче); `k <= 0` останавливает программу.
pub fn chunks<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_chunks(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_chunks<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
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

/// Первые `n` элементов списка; отрицательное `n` останавливает программу.
pub fn take<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_take(xs, n).unwrap_or_else(|message| fail(line, message))
}

fn try_take<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "take: число элементов не может быть отрицательным: {n}"
        ));
    }
    let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
    Ok(xs[..count].to_vec())
}

/// Список без первых `n` элементов; отрицательное `n` останавливает программу.
pub fn drop<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_drop(xs, n).unwrap_or_else(|message| fail(line, message))
}

fn try_drop<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
    if n < 0 {
        return Err(format!(
            "drop: число элементов не может быть отрицательным: {n}"
        ));
    }
    let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
    Ok(xs[count..].to_vec())
}

/// Пары `(индекс, элемент)`.
pub fn enumerate<T: Clone>(xs: &[T]) -> Vec<(i64, T)> {
    xs.iter()
        .enumerate()
        .map(|(i, x)| (i as i64, x.clone()))
        .collect()
}

/// Индексы `0..xs.len()`.
pub fn indices<T>(xs: &[T]) -> Vec<i64> {
    (0..xs.len() as i64).collect()
}

/// Преобразование каждого элемента в последовательность с последующим разворачиванием.
pub fn flat_map<T, R, C: IntoIterator<Item = R>>(xs: &[T], mut f: impl FnMut(&T) -> C) -> Vec<R> {
    let mut out = Vec::new();
    for x in xs {
        out.extend(f(x));
    }
    out
}

/// Преобразование с отбрасыванием `None`.
pub fn filter_map<T, R>(xs: &[T], f: impl FnMut(&T) -> Option<R>) -> Vec<R> {
    xs.iter().filter_map(f).collect()
}

/// Первый элемент, удовлетворяющий условию `pred`.
pub fn find_first<T: Clone>(xs: &[T], mut pred: impl FnMut(&T) -> bool) -> Option<T> {
    xs.iter().find(|x| pred(x)).cloned()
}

/// Разделение на два списка: удовлетворяющие `pred` и остальные.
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

/// Кодирование длин серий подряд идущих равных элементов.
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

/// Число элементов, для которых `pred` истинно.
pub fn count_if<T>(xs: &[T], mut pred: impl FnMut(&T) -> bool) -> i64 {
    xs.iter().filter(|x| pred(x)).count() as i64
}

/// Число различных значений `key(x)` в списке.
pub fn count_distinct_by<T, K: Ord>(xs: &[T], mut key: impl FnMut(&T) -> K) -> i64 {
    let mut seen = BTreeSet::new();
    for x in xs {
        seen.insert(key(x));
    }
    seen.len() as i64
}

/// Истинно, если хотя бы для одного элемента `pred` истинно (с коротким замыканием).
pub fn any_by<T>(xs: &[T], pred: impl FnMut(&T) -> bool) -> bool {
    xs.iter().any(pred)
}

/// Истинно, если для всех элементов `pred` истинно (с коротким замыканием).
pub fn all_by<T>(xs: &[T], pred: impl FnMut(&T) -> bool) -> bool {
    xs.iter().all(pred)
}

fn common_list<T: Ord + Clone>(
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
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    } else {
        entries.sort_by_key(|entry| entry.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries)
}

/// Элементы списка по убыванию частоты; при равенстве сохраняется порядок первого появления.
pub fn most_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    common_list(xs, limit, true, "most_common").unwrap_or_else(|message| fail(line, message))
}

/// Элементы списка по возрастанию частоты; при равенстве сохраняется порядок первого появления.
pub fn least_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    common_list(xs, limit, false, "least_common").unwrap_or_else(|message| fail(line, message))
}

fn common_dict<K: Ord + Clone>(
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
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    } else {
        entries.sort_by_key(|entry| entry.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries)
}

/// Пары словаря по убыванию значения; при равенстве сохраняется порядок ключей.
pub fn most_common_dict<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
) -> Vec<(K, i64)> {
    common_dict(map, limit, true, "most_common").unwrap_or_else(|message| fail(line, message))
}

/// Пары словаря по возрастанию значения; при равенстве сохраняется порядок ключей.
pub fn least_common_dict<K: Ord + Clone>(
    map: &BTreeMap<K, i64>,
    limit: Option<i64>,
    line: u32,
) -> Vec<(K, i64)> {
    common_dict(map, limit, false, "least_common").unwrap_or_else(|message| fail(line, message))
}

/// Первые `n` элементов отсортированного списка (устойчиво).
pub fn sorted_first<T: AocCmp + Clone>(xs: &[T], n: i64, reverse: bool, line: u32) -> Vec<T> {
    try_sorted_first(xs, n, reverse).unwrap_or_else(|message| fail(line, message))
}

/// Сортировка на месте с оставлением первых `n` элементов (устойчиво).
pub fn sort_first<T: AocCmp + Clone>(xs: &mut Vec<T>, n: i64, reverse: bool, line: u32) {
    *xs = sorted_first(xs, n, reverse, line);
}

/// Сортировка на месте по ключу с оставлением первых `n` элементов (устойчиво).
pub fn sort_by_first<T: Clone, K: AocCmp>(
    xs: &mut Vec<T>,
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
) {
    *xs = sorted_by_first(xs, key, n, reverse, line);
}

fn try_sorted_first<T: AocCmp + Clone>(xs: &[T], n: i64, reverse: bool) -> Result<Vec<T>, String> {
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

/// Первые `n` элементов списка, упорядоченного по ключу (устойчиво; при `n == 0` ключ не вызывается).
pub fn sorted_by_first<T: Clone, K: AocCmp>(
    xs: &[T],
    key: impl FnMut(&T) -> K,
    n: i64,
    reverse: bool,
    line: u32,
) -> Vec<T> {
    try_sorted_by_first(xs, key, n, reverse).unwrap_or_else(|message| fail(line, message))
}

fn try_sorted_by_first<T: Clone, K: AocCmp>(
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

/// Пары `(ключ, значение)` словаря.
pub fn dict_items<K: Clone, V: Clone>(map: &BTreeMap<K, V>) -> Vec<(K, V)> {
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Значение по ключу или значение по умолчанию.
pub fn get_or<'a, K: Ord, V>(map: &'a BTreeMap<K, V>, key: &K, default: &'a V) -> &'a V {
    map.get(key).unwrap_or(default)
}

pub fn gcd(a: i64, b: i64) -> i64 {
    gcd_at(a, b, 0)
}

/// НОД с проверкой результата в строке вызова.
pub fn gcd_at(a: i64, b: i64, line: u32) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i64::try_from(a).unwrap_or_else(|_| fail(line, "gcd: результат не помещается в целое число"))
}

/// Наименьшее общее кратное списка (по модулю); пустой список даёт 1, наличие нуля даёт 0.
pub fn lcm(xs: &[i64]) -> i64 {
    lcm_at(xs, 0)
}

/// Вариант для вызовов из программы с номером строки.
pub fn lcm_at(xs: &[i64], line: u32) -> i64 {
    if xs.contains(&0) {
        return 0;
    }
    let mut result = 1i64;
    for &value in xs {
        let value = value
            .checked_abs()
            .unwrap_or_else(|| fail(line, "lcm: результат не помещается в целое число"));
        result = (result / gcd(result, value))
            .checked_mul(value)
            .unwrap_or_else(|| fail(line, "lcm: результат не помещается в целое число"));
    }
    result
}

/// Возведение в степень по модулю: `a^e mod m` с промежуточной арифметикой в `i128`.
pub fn mod_pow(a: i64, e: i64, m: i64, line: u32) -> i64 {
    try_mod_pow(a, e, m).unwrap_or_else(|message| fail(line, message))
}

fn try_mod_pow(a: i64, e: i64, m: i64) -> Result<i64, String> {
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

/// Обратный элемент по модулю: `a * x ≡ 1 (mod m)`; `None`, если `m <= 0` или `gcd(a, m) != 1`.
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

/// Цифры `|n|` в системе счисления `base` (от старших к младшим; для `0` — `[0]`).
pub fn digits(n: i64, base: i64, line: u32) -> Vec<i64> {
    try_digits(n, base).unwrap_or_else(|message| fail(line, message))
}

fn try_digits(n: i64, base: i64) -> Result<Vec<i64>, String> {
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

/// Число по цифрам `ds` в системе счисления `base` (обратно к `digits`).
pub fn from_digits(ds: &[i64], base: i64, line: u32) -> i64 {
    try_from_digits(ds, base).unwrap_or_else(|message| fail(line, message))
}

fn try_from_digits(ds: &[i64], base: i64) -> Result<i64, String> {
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

/// Точный целочисленный квадратный корень (округление вниз); для `n < 0` останавливает программу.
pub fn isqrt(n: i64, line: u32) -> i64 {
    try_isqrt(n).unwrap_or_else(|message| fail(line, message))
}

fn try_isqrt(n: i64) -> Result<i64, String> {
    if n < 0 {
        return Err(format!("isqrt: корень из отрицательного числа {n}"));
    }
    Ok((n as u64).isqrt() as i64)
}

/// Частное и остаток с делением вниз, как в языке (`idiv`, `imod`).
pub fn divmod(a: i64, b: i64, line: u32) -> (i64, i64) {
    (crate::rt::idiv(a, b, line), crate::rt::imod(a, b, line))
}

/// Ограничение целого значения отрезком `[lo, hi]`; при `lo > hi` останавливает программу.
pub fn clamp_int(x: i64, lo: i64, hi: i64, line: u32) -> i64 {
    try_clamp_int(x, lo, hi).unwrap_or_else(|message| fail(line, message))
}

fn try_clamp_int(x: i64, lo: i64, hi: i64) -> Result<i64, String> {
    if lo > hi {
        return Err(format!("clamp: нижняя граница {lo} больше верхней {hi}"));
    }
    Ok(x.clamp(lo, hi))
}

/// Ограничение дробного значения отрезком `[lo, hi]`; при `lo > hi` останавливает программу.
pub fn clamp_float(x: f64, lo: f64, hi: f64, line: u32) -> f64 {
    try_clamp_float(x, lo, hi).unwrap_or_else(|message| fail(line, message))
}

fn try_clamp_float(x: f64, lo: f64, hi: f64) -> Result<f64, String> {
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

/// Точная знаковая сумма определителей: high * 2^128 + low.
/// Определитель двух пар i64 помещается в i128, но сумма может выйти за его границы
/// и впоследствии снова уменьшиться. Старшая часть меняется не чаще раза на вершину.
fn shoelace_sum(points: &[(i64, i64)]) -> (i64, i128) {
    let (mut high, mut low) = (0i64, 0i128);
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

/// Точная удвоенная площадь многоугольника (без знака) по формуле шнурования.
pub fn shoelace2(points: &[(i64, i64)]) -> i64 {
    shoelace2_at(points, 0)
}

/// Вариант для сгенерированного кода с номером строки вызова.
pub fn shoelace2_at(points: &[(i64, i64)], line: u32) -> i64 {
    let (high, low) = shoelace_sum(points);
    if high == 0
        && let Ok(area) = i64::try_from(low.unsigned_abs())
    {
        return area;
    }
    fail(line, "shoelace2: удвоенная площадь не помещается в i64")
}

/// Площадь многоугольника (без знака) по формуле шнурования.
pub fn shoelace(points: &[(i64, i64)]) -> f64 {
    let (high, low) = shoelace_sum(points);
    (high as f64 * 2f64.powi(128) + low as f64).abs() / 2.0
}

/// Позиция в списке по индексу языка: отрицательные считаются с конца.
/// `insert(i, x)`: позиция вставки по индексу языка.
pub fn insert<T>(xs: &mut Vec<T>, index: i64, item: T, line: u32) {
    let len = xs.len() as i64;
    let position = if index < 0 { len + index } else { index };
    if position < 0 || position > len {
        fail(line, format!("индекс {index} вне списка длины {len}"));
    }
    xs.insert(position as usize, item);
}

fn usize_at<T>(xs: &[T], index: i64, line: u32) -> usize {
    let len = xs.len() as i64;
    let position = if index < 0 { len + index } else { index };
    if position < 0 || position >= len {
        fail(line, format!("индекс {index} вне списка длины {len}"));
    }
    position as usize
}

/// Направления вращения для `rotate`/`roll` и `rotate_to`/`roll_to`.
pub const DIR_LEFT: i64 = -1;
pub const DIR_RIGHT: i64 = 1;

fn check_rotate_dir(dir: i64, name: &str) -> Result<(), String> {
    if dir == DIR_LEFT || dir == DIR_RIGHT {
        Ok(())
    } else {
        Err(format!(
            "{name}: направление dir должно быть LEFT/FORWARD (-1) или RIGHT/BACK (1), получено {dir}"
        ))
    }
}

fn try_rotate_left_amount(len: usize, k: i64, dir: i64, name: &str) -> Result<usize, String> {
    check_rotate_dir(dir, name)?;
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

fn try_find_rotate_to<T: PartialEq>(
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

/// Циклический сдвиг списка на `k` в направлении `dir` (`LEFT`/`FORWARD` = -1, `RIGHT`/`BACK` = 1).
pub fn rotate_list<T: Clone>(xs: &[T], k: i64, dir: i64, line: u32) -> Vec<T> {
    let shift = try_rotate_left_amount(xs.len(), k, dir, "rotate")
        .unwrap_or_else(|message| fail(line, message));
    let mut out = xs.to_vec();
    out.rotate_left(shift);
    out
}

/// Циклический сдвиг списка на месте.
pub fn rotate_list_mut<T>(xs: &mut [T], k: i64, dir: i64, line: u32) {
    let shift = try_rotate_left_amount(xs.len(), k, dir, "rotate!")
        .unwrap_or_else(|message| fail(line, message));
    xs.rotate_left(shift);
}

/// Циклический сдвиг строки (по символам Unicode) на `k` в направлении `dir`.
pub fn rotate_str(s: &str, k: i64, dir: i64, line: u32) -> String {
    let mut chars: Vec<char> = s.chars().collect();
    let shift = try_rotate_left_amount(chars.len(), k, dir, "rotate")
        .unwrap_or_else(|message| fail(line, message));
    chars.rotate_left(shift);
    chars.into_iter().collect()
}

/// Циклический сдвиг строки на месте.
pub fn rotate_str_mut(s: &mut String, k: i64, dir: i64, line: u32) {
    let mut chars: Vec<char> = s.chars().collect();
    let shift = try_rotate_left_amount(chars.len(), k, dir, "rotate!")
        .unwrap_or_else(|message| fail(line, message));
    chars.rotate_left(shift);
    *s = chars.into_iter().collect();
}

/// Вращение списка в направлении `dir` до первого вхождения `target` (строго >= 1 шаг).
/// Возвращает `(новый_список, число_шагов)`; если `target` нет — `([], 0)`.
pub fn rotate_to_list<T: PartialEq + Clone>(
    xs: &[T],
    target: &T,
    dir: i64,
    line: u32,
) -> (Vec<T>, i64) {
    match try_find_rotate_to(xs, target, dir, "rotate_to")
        .unwrap_or_else(|message| fail(line, message))
    {
        Some((idx, steps)) => {
            let mut out = xs.to_vec();
            out.rotate_left(idx);
            (out, steps)
        }
        None => (Vec::new(), 0),
    }
}

/// Вращение списка на месте до первого вхождения `target` (строго >= 1 шаг).
/// Возвращает число шагов; если `target` нет — очищает список и возвращает `0`.
pub fn rotate_to_list_mut<T: PartialEq>(xs: &mut Vec<T>, target: &T, dir: i64, line: u32) -> i64 {
    match try_find_rotate_to(xs, target, dir, "rotate_to!")
        .unwrap_or_else(|message| fail(line, message))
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

/// Вращение строки в направлении `dir` до первого вхождения символа `target` (строго >= 1 шаг).
/// Возвращает `(новая_строка, число_шагов)`; если `target` нет — `("", 0)`.
pub fn rotate_to_str(s: &str, target: char, dir: i64, line: u32) -> (String, i64) {
    let mut chars: Vec<char> = s.chars().collect();
    match try_find_rotate_to(&chars, &target, dir, "rotate_to")
        .unwrap_or_else(|message| fail(line, message))
    {
        Some((idx, steps)) => {
            chars.rotate_left(idx);
            (chars.into_iter().collect(), steps)
        }
        None => (String::new(), 0),
    }
}

/// Вращение строки на месте до первого вхождения символа `target` (строго >= 1 шаг).
/// Возвращает число шагов; если `target` нет — очищает строку и возвращает `0`.
pub fn rotate_to_str_mut(s: &mut String, target: char, dir: i64, line: u32) -> i64 {
    let mut chars: Vec<char> = s.chars().collect();
    match try_find_rotate_to(&chars, &target, dir, "rotate_to!")
        .unwrap_or_else(|message| fail(line, message))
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

/// Склейка списка символов через разделитель `sep`.
pub fn join_chars(xs: &[char], sep: &str) -> String {
    if xs.is_empty() {
        return String::new();
    }
    let cap = xs
        .len()
        .saturating_add(xs.len().saturating_sub(1).saturating_mul(sep.len()));
    let mut out = String::with_capacity(cap);
    for (i, &c) in xs.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

/// Склейка списка любых отображаемых значений через разделитель `sep` (как `str(x)` для каждого элемента).
pub fn join_any<T: crate::show::Show>(xs: &[T], sep: &str) -> String {
    if xs.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (i, item) in xs.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        item.show_top(&mut out);
    }
    out
}

/// Все положительные делители числа `n > 0` по возрастанию.
pub fn divisors(n: i64, line: u32) -> Vec<i64> {
    try_divisors(n).unwrap_or_else(|message| fail(line, message))
}

fn try_divisors(n: i64) -> Result<Vec<i64>, String> {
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

/// Повторение списка `xs` циклически до длины `n`.
pub fn repeat_to_list<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_repeat_to_list(xs, n).unwrap_or_else(|message| fail(line, message))
}

fn try_repeat_to_list<T: Clone>(xs: &[T], n: i64) -> Result<Vec<T>, String> {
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
    let target = crate::rt::try_check_alloc::<T>(n as u128, 0, "repeat_to")?;
    let mut out = crate::rt::try_vec_with_capacity::<T>(target, "repeat_to")?;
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

/// Повторение строки `s` циклически до длины `n` символов.
pub fn repeat_to_str(s: &str, n: i64, line: u32) -> String {
    try_repeat_to_str(s, n).unwrap_or_else(|message| fail(line, message))
}

fn try_repeat_to_str(s: &str, n: i64) -> Result<String, String> {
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
    let rem_u = (n_u % char_len_u) as usize;
    let rem_bytes = if rem_u == 0 {
        0
    } else {
        s.char_indices().nth(rem_u).map_or(s.len(), |(idx, _)| idx)
    };
    let cap_u = full_u
        .checked_mul(s.len() as u128)
        .and_then(|b| b.checked_add(rem_bytes as u128))
        .unwrap_or(u128::MAX);
    let cap = crate::rt::try_check_alloc::<u8>(cap_u, 0, "repeat_to")?;
    let full = usize::try_from(full_u)
        .map_err(|_| "repeat_to: превышен лимит памяти (1 ГиБ)".to_string())?;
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

/// Минимальная длина периода среза без джокеров за `O(n)` через префикс-функцию Кнута–Морриса–Пратта.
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

/// Минимальный период среза с джокером `wild` (и подстановкой `fill` на свободных позициях).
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

/// Минимальная длина периода списка `xs` (с необязательным джокером `wild`).
pub fn period_len_list<T: PartialEq + Clone>(xs: &[T], wild: Option<&T>) -> i64 {
    match wild {
        None => kmp_period_len(xs) as i64,
        Some(w) => wildcard_period(xs, w, None).0 as i64,
    }
}

/// Минимальный шаблон периода списка `xs` (с необязательными `wild` и `fill`).
pub fn period_list<T: PartialEq + Clone>(xs: &[T], wild: Option<&T>, fill: Option<&T>) -> Vec<T> {
    match wild {
        None => {
            let k = kmp_period_len(xs);
            xs[..k].to_vec()
        }
        Some(w) => wildcard_period(xs, w, fill).1.unwrap_or_default(),
    }
}

/// Минимальная длина периода строки `s` (в символах, с необязательным джокером `wild`).
pub fn period_len_str(s: &str, wild: Option<char>) -> i64 {
    let chars: Vec<char> = s.chars().collect();
    period_len_list(&chars, wild.as_ref())
}

/// Минимальный шаблон периода строки `s` (с необязательными `wild` и `fill`).
pub fn period_str(s: &str, wild: Option<char>, fill: Option<char>) -> String {
    let chars: Vec<char> = s.chars().collect();
    period_list(&chars, wild.as_ref(), fill.as_ref())
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_differences() {
        assert_eq!(sum_int(&[1, 2, 3]), 6);
        assert_eq!(sum_bool(&[true, false, true]), 2);
        assert!((sum_float(&[1.5, 2.0]) - 3.5).abs() < 1e-12);
        assert_eq!(prod_int(&[2, 3, 4]), 24);
        assert_eq!(cumsum_int(&[1, 2, 3]), vec![1, 3, 6]);
        assert_eq!(diff_int(&[1, 4, 9]), vec![3, 5]);
    }

    #[test]
    fn aggregates() {
        assert_eq!(min_of(&[3, 1, 2], 1), 1);
        assert_eq!(max_of(&[3, 1, 2], 1), 3);
        assert_eq!(mean_int(&[1, 2], 1), 1.5);
        assert_eq!(median(&[3, 1, 2], 1), 2);
        assert_eq!(median(&[4, 1, 3, 2], 1), 2);
        assert!((median_float(&[1.0, 2.0, 4.0, 5.0], 1) - 3.0).abs() < 1e-12);
        assert_eq!(find(&[true, false, true]), vec![0, 2]);
    }

    #[test]
    fn reverse_keeps_the_order_of_equal_elements() {
        let pts = vec![(1, "b"), (1, "a"), (0, "c")];
        assert_eq!(sorted(&pts, true), vec![(1, "b"), (1, "a"), (0, "c")]);
        let mut xs = pts.clone();
        sort_by(&mut xs, |p| p.0, true);
        assert_eq!(xs, vec![(1, "b"), (1, "a"), (0, "c")]);
        assert_eq!(min_by(&pts, 1, |p| p.1), (1, "a"));
        assert_eq!(max_by(&pts, 1, |p| p.1), (0, "c"));
    }

    #[test]
    fn ordering() {
        assert_eq!(sorted(&[3, 1, 2], false), vec![1, 2, 3]);
        assert_eq!(sorted(&[3, 1, 2], true), vec![3, 2, 1]);
        assert_eq!(sorted_by(&[3i64, 1, 2], |x| -x, false), vec![3, 2, 1]);
        assert_eq!(reversed(&[1, 2]), vec![2, 1]);
        let mut xs = vec![3, 1, 2];
        sort_by(&mut xs, |x| *x, false);
        assert_eq!(xs, vec![1, 2, 3]);
    }

    #[test]
    fn pairs_groups_and_sets() {
        assert_eq!(zip2(&[1, 2], &['a', 'b']), vec![(1, 'a'), (2, 'b')]);
        assert_eq!(zip3(&[1], &[2], &[3]), vec![(1, 2, 3)]);
        assert_eq!(zip4(&[1], &[2], &[3], &[4]), vec![(1, 2, 3, 4)]);
        assert_eq!(pairs(&[1, 2, 3]), vec![(1, 2), (2, 3)]);
        assert_eq!(triples(&[1, 2, 3, 4]), vec![(1, 2, 3), (2, 3, 4)]);
        let counts = count_by(&[1, 2, 1]);
        assert_eq!(counts[&1], 2);
        let groups = group_by(&[1, 2, 3, 4], |x| x % 2);
        assert_eq!(groups[&0], vec![2, 4]);
        assert_eq!(unique(&[1, 2, 1, 3]), vec![1, 2, 3]);
        assert_eq!(
            transpose(&[vec![1, 2], vec![3, 4]], 1),
            vec![vec![1, 3], vec![2, 4]]
        );
        assert_eq!(to_set(&[1, 2, 1]).len(), 2);
        assert_eq!(repeat(&7, 3), vec![7, 7, 7]);
    }

    #[test]
    fn list_editing() {
        let mut xs = vec![1, 2, 3];
        assert_eq!(pop_at(&mut xs, None, 1), 3);
        assert_eq!(pop_at(&mut xs, Some(0), 1), 1);
        assert_eq!(xs, vec![2]);
        remove_value(&mut xs, &2, 1);
        assert!(xs.is_empty());
        assert_eq!(position(&[1, 2], &2), 1);
        assert_eq!(position(&[1, 2], &5), -1);
        assert_eq!(count(&[1, 2, 1], &1), 2);
        assert_eq!(map(&[1, 2], |x| x * 2), vec![2, 4]);
        assert_eq!(filter(&[1, 2, 3], |x| *x > 1), vec![2, 3]);
        assert_eq!(reduce(&[1, 2, 3], 10, |acc, x| *acc + *x), 16);
    }

    #[test]
    fn dataset_operations_follow_the_specification_examples() {
        assert_eq!(concat(&[1, 2], &[2, 3]), vec![1, 2, 2, 3]);
        assert_eq!(exclude(&[1, 2, 2, 3], &[2]), vec![1, 3]);
        assert_eq!(intersect(&[1, 2, 3], &[2, 3, 4]), vec![2, 3]);
        assert_eq!(symdiff(&[1, 2, 3], &[2, 3, 4]), vec![1, 4]);
        assert_eq!(union(&[1, 2], &[2, 3]), vec![1, 2, 3]);
        let a = BTreeSet::from([1, 2, 3]);
        let b = BTreeSet::from([2, 3, 4]);
        assert_eq!(set_exclude(&a, &b), BTreeSet::from([1]));
        assert_eq!(set_intersect(&a, &b), BTreeSet::from([2, 3]));
        assert_eq!(set_union(&a, &b), BTreeSet::from([1, 2, 3, 4]));
        assert_eq!(set_symdiff(&a, &b), BTreeSet::from([1, 4]));
        assert_eq!(zip_with(&[3, 1], &[1, 2], 1, |x, y| x + y), vec![4, 3]);
        assert_eq!(mask(&[3, 1, 4], &[true, false, true], 1), vec![3, 4]);
    }

    #[test]
    fn number_theory() {
        assert_eq!(gcd(12, 18), 6);
        assert_eq!(lcm(&[4, 6]), 12);
        assert_eq!(lcm(&[-4, 6]), 12);
        assert_eq!(lcm(&[]), 1);
        assert_eq!(lcm(&[0]), 0);
        assert_eq!(lcm(&[0, 6]), 0);
        assert_eq!(lcm(&[6, 0]), 0);
    }

    #[test]
    fn aoc_cmp_sorting_and_extremes_for_floats_grids_and_tuples() {
        let mut floats = vec![1.5f64, 0.5, -2.0, 0.5];
        sort(&mut floats, false);
        assert_eq!(floats, vec![-2.0, 0.5, 0.5, 1.5]);
        sort(&mut floats, true);
        assert_eq!(floats, vec![1.5, 0.5, 0.5, -2.0]);

        let pairs_f = vec![(1i64, 2.5f64), (1, 0.5), (0, 9.0)];
        assert_eq!(sorted(&pairs_f, false), vec![(0, 9.0), (1, 0.5), (1, 2.5)]);

        // stability and first-of-equals with float keys
        let tagged = vec![(1.0f64, "first"), (1.0, "second"), (0.5, "small")];
        assert_eq!(
            sorted_by(&tagged, |p| p.0, true),
            vec![(1.0, "first"), (1.0, "second"), (0.5, "small")]
        );
        assert_eq!(min_by(&tagged, 1, |p| p.0), (0.5, "small"));
        assert_eq!(max_by(&tagged, 1, |p| p.0), (1.0, "first"));
        assert_eq!(min_by(&[4i64, 9, 4], 1, |&x| (x as f64).sqrt()), 4);

        // grids, containers, options, unit, 1-tuple, 12-tuple
        let g1 = crate::Grid::from_text("ab\ncd", 1);
        let g2 = crate::Grid::from_text("cd\nab", 1);
        assert_eq!(sorted(&[g2.clone(), g1.clone()], false), vec![g1, g2]);
        assert_eq!(
            sorted(&[Some(2.0f64), None, Some(1.0)], false),
            vec![None, Some(1.0), Some(2.0)]
        );
        assert_eq!(
            sorted(&[vec![1.0f64, 2.0], vec![1.0]], false),
            vec![vec![1.0], vec![1.0, 2.0]]
        );
        assert_eq!(
            sorted(&[BTreeSet::from([2i64]), BTreeSet::from([1i64])], false),
            vec![BTreeSet::from([1i64]), BTreeSet::from([2i64])]
        );
        let m1 = BTreeMap::from([(String::from("a"), 1.0f64)]);
        let m2 = BTreeMap::from([(String::from("a"), 2.0f64)]);
        assert_eq!(sorted(&[m2.clone(), m1.clone()], false), vec![m1, m2]);
        assert_eq!(sorted(&[(), ()], false), vec![(), ()]);
        assert_eq!(sorted(&[(2.0f64,), (1.0f64,)], false), vec![(1.0,), (2.0,)]);
        let t1 = (1i64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 1.0f64);
        let t2 = (1i64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 2.0f64);
        assert_eq!(sorted(&[t2, t1], false), vec![t1, t2]);
    }

    #[test]
    fn set_list_ops_preserve_order_and_deduplicate() {
        assert_eq!(exclude(&[3, 1, 3, 2, 1], &[2, 4]), vec![3, 1]);
        assert_eq!(intersect(&[3, 1, 3, 2, 1], &[1, 3, 3]), vec![3, 1]);
        assert_eq!(symdiff(&[3, 1, 3, 2], &[2, 4, 4, 5]), vec![3, 1, 4, 5]);
        let a: Vec<i64> = (0..5_000).collect();
        let b: Vec<i64> = (2_500..7_500).collect();
        assert_eq!(exclude(&a, &b).len(), 2_500);
        assert_eq!(intersect(&a, &b).len(), 2_500);
        assert_eq!(symdiff(&a, &b).len(), 5_000);
    }

    #[test]
    fn fold_scan_windows_chunks_take_drop() {
        // полиморфные reduce и fold: аккумулятор отличается от типа элемента
        assert_eq!(
            reduce(&["a", "bb", "ccc"], 0i64, |acc, s| *acc + s.len() as i64),
            6
        );
        assert_eq!(
            fold(&[1i64, 2, 3], String::new(), |acc, x| format!("{acc}{x}")),
            "123"
        );
        assert_eq!(scan(&[1, 2, 3], 10, |acc, x| *acc + *x), vec![11, 13, 16]);
        assert_eq!(
            scan(&[] as &[i64], 10, |acc, x| *acc + *x),
            Vec::<i64>::new()
        );

        assert_eq!(
            windows(&[1, 2, 3, 4], 2, 1),
            vec![vec![1, 2], vec![2, 3], vec![3, 4]]
        );
        assert_eq!(windows(&[1, 2], 3, 1), Vec::<Vec<i64>>::new());
        assert_eq!(windows(&[] as &[i64], 1, 1), Vec::<Vec<i64>>::new());
        assert!(try_windows(&[1, 2], 0).is_err());
        assert!(try_windows(&[1, 2], -1).is_err());

        assert_eq!(
            chunks(&[1, 2, 3, 4, 5], 2, 1),
            vec![vec![1, 2], vec![3, 4], vec![5]]
        );
        assert_eq!(chunks(&[] as &[i64], 2, 1), Vec::<Vec<i64>>::new());
        assert!(try_chunks(&[1, 2], 0).is_err());
        assert!(try_chunks(&[1, 2], -3).is_err());

        assert_eq!(take(&[1, 2, 3], 2, 1), vec![1, 2]);
        assert_eq!(take(&[1, 2, 3], 0, 1), Vec::<i64>::new());
        assert_eq!(take(&[1, 2, 3], 10, 1), vec![1, 2, 3]);
        assert!(try_take(&[1, 2], -1).is_err());

        assert_eq!(drop(&[1, 2, 3], 2, 1), vec![3]);
        assert_eq!(drop(&[1, 2, 3], 0, 1), vec![1, 2, 3]);
        assert_eq!(drop(&[1, 2, 3], 10, 1), Vec::<i64>::new());
        assert!(try_drop(&[1, 2], -1).is_err());
    }

    #[test]
    fn sequence_combinators_and_predicates() {
        assert_eq!(enumerate(&['a', 'b']), vec![(0, 'a'), (1, 'b')]);
        assert_eq!(indices(&['a', 'b', 'c']), vec![0, 1, 2]);
        assert_eq!(indices(&[] as &[i64]), Vec::<i64>::new());

        assert_eq!(
            flat_map(&[1, 2, 3], |&x| vec![x, x * 10]),
            vec![1, 10, 2, 20, 3, 30]
        );
        assert_eq!(
            filter_map(&[1, 2, 3, 4], |&x| (x % 2 == 0).then_some(x * 10)),
            vec![20, 40]
        );

        let mut seen_find = 0;
        assert_eq!(
            find_first(&[1, 3, 4, 6], |&x| {
                seen_find += 1;
                x % 2 == 0
            }),
            Some(4)
        );
        assert_eq!(seen_find, 3);
        assert_eq!(find_first(&[1, 3, 5], |&x| x % 2 == 0), None);

        assert_eq!(
            partition(&[1, 2, 3, 4, 5], |&x| x % 2 == 0),
            (vec![2, 4], vec![1, 3, 5])
        );

        assert_eq!(
            rle(&['a', 'a', 'b', 'a', 'a', 'a']),
            vec![('a', 2), ('b', 1), ('a', 3)]
        );
        assert_eq!(rle(&[] as &[i64]), Vec::<(i64, i64)>::new());

        assert_eq!(count_if(&[1, 2, 3, 4, 5], |&x| x > 2), 3);
        assert_eq!(count_distinct_by(&[-2i64, -1, 0, 1, 2], |&x| x.abs()), 3);

        // короткое замыкание any_by / all_by
        let mut any_calls = 0;
        assert!(any_by(&[1, 2, 3, 4], |&x| {
            any_calls += 1;
            x == 2
        }));
        assert_eq!(any_calls, 2);
        assert!(!any_by(&[] as &[i64], |_| true));

        let mut all_calls = 0;
        assert!(!all_by(&[2, 4, 5, 6], |&x| {
            all_calls += 1;
            x % 2 == 0
        }));
        assert_eq!(all_calls, 3);
        assert!(all_by(&[] as &[i64], |_| false));

        let m = BTreeMap::from([("a", 1), ("b", 2)]);
        assert_eq!(dict_items(&m), vec![("a", 1), ("b", 2)]);
    }

    #[test]
    fn most_and_least_common_and_sorted_first() {
        // равные частоты в списке сохраняют порядок ПЕРВОГО появления (z раньше a, хотя 'a' < 'z')
        let xs = ["z", "a", "m", "z", "a", "k"];
        assert_eq!(
            most_common_list(&xs, None, 1),
            vec![("z", 2), ("a", 2), ("m", 1), ("k", 1)]
        );
        assert_eq!(most_common_list(&xs, Some(2), 1), vec![("z", 2), ("a", 2)]);
        assert_eq!(most_common_list(&xs, Some(0), 1), vec![]);
        assert_eq!(
            least_common_list(&xs, None, 1),
            vec![("m", 1), ("k", 1), ("z", 2), ("a", 2)]
        );
        assert_eq!(
            least_common_list(&xs, Some(3), 1),
            vec![("m", 1), ("k", 1), ("z", 2)]
        );
        assert_eq!(least_common_list(&xs, Some(0), 1), vec![]);
        assert!(common_list(&xs, Some(-1), true, "most_common").is_err());
        assert!(common_list(&[] as &[i64], Some(-1), false, "least_common").is_err());

        // словарь: при равных значениях сохраняется порядок ключей
        let map = BTreeMap::from([("c", 2), ("a", 2), ("b", 5), ("d", -1)]);
        assert_eq!(
            most_common_dict(&map, None, 1),
            vec![("b", 5), ("a", 2), ("c", 2), ("d", -1)]
        );
        assert_eq!(most_common_dict(&map, Some(2), 1), vec![("b", 5), ("a", 2)]);
        assert_eq!(most_common_dict(&map, Some(0), 1), vec![]);
        assert_eq!(
            least_common_dict(&map, None, 1),
            vec![("d", -1), ("a", 2), ("c", 2), ("b", 5)]
        );
        assert_eq!(
            least_common_dict(&map, Some(2), 1),
            vec![("d", -1), ("a", 2)]
        );
        assert!(common_dict(&map, Some(-1), true, "most_common").is_err());

        // sorted_first: устойчивость при прямом и обратном порядке и границах
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Tagged(i64, &'static str);
        impl AocCmp for Tagged {
            fn aoc_cmp(&self, other: &Self) -> Ordering {
                self.0.cmp(&other.0)
            }
        }
        let tagged = vec![
            Tagged(1, "first"),
            Tagged(1, "second"),
            Tagged(1, "third"),
            Tagged(0, "zero"),
        ];
        assert_eq!(
            sorted_first(&tagged, 2, false, 1),
            vec![Tagged(0, "zero"), Tagged(1, "first")]
        );
        assert_eq!(
            sorted_first(&tagged, 2, true, 1),
            vec![Tagged(1, "first"), Tagged(1, "second")]
        );
        assert_eq!(sorted_first(&tagged, 0, false, 1), vec![]);
        assert_eq!(sorted_first(&tagged, 10, false, 1).len(), 4);
        assert!(try_sorted_first(&tagged, -1, false).is_err());

        // sorted_by_first: при n == 0 ключ НЕ вызывается; иначе ровно по разу на элемент
        let items = vec![(1, "first"), (1, "second"), (1, "third"), (0, "zero")];
        let mut key_calls = 0;
        let empty = sorted_by_first(
            &items,
            |x| {
                key_calls += 1;
                x.0
            },
            0,
            false,
            1,
        );
        assert!(empty.is_empty());
        assert_eq!(key_calls, 0);

        let top2 = sorted_by_first(
            &items,
            |x| {
                key_calls += 1;
                x.0
            },
            2,
            true,
            1,
        );
        assert_eq!(key_calls, items.len());
        assert_eq!(top2, vec![(1, "first"), (1, "second")]);
        assert!(try_sorted_by_first(&items, |x| x.0, -1, false).is_err());
    }

    #[test]
    fn math_and_geometry_helpers() {
        assert_eq!(mod_pow(2, 10, 1000, 1), 24);
        assert_eq!(mod_pow(7, 0, 13, 1), 1);
        assert_eq!(mod_pow(7, 0, 1, 1), 0);
        assert_eq!(mod_pow(-2, 3, 5, 1), 2);
        assert_eq!(mod_pow(i64::MAX - 1, 2, i64::MAX, 1), 1);
        assert!(try_mod_pow(2, -1, 5).is_err());
        assert!(try_mod_pow(2, 3, 0).is_err());
        assert!(try_mod_pow(2, 3, -5).is_err());

        assert_eq!(mod_inv(3, 11), Some(4));
        assert_eq!(mod_inv(-3, 11), Some(7));
        assert_eq!(mod_inv(4, 8), None);
        assert_eq!(mod_inv(0, 5), None);
        assert_eq!(mod_inv(5, 1), Some(0));
        assert_eq!(mod_inv(3, 0), None);
        assert_eq!(mod_inv(3, -11), None);

        assert_eq!(digits(0, 10, 1), vec![0]);
        assert_eq!(digits(120, 10, 1), vec![1, 2, 0]);
        assert_eq!(digits(-255, 16, 1), vec![15, 15]);
        assert_eq!(digits(255, 2, 1), vec![1; 8]);
        assert_eq!(digits(i64::MIN, 16, 1)[0], 8);
        assert!(try_digits(10, 1).is_err());
        assert!(try_digits(10, -2).is_err());

        assert_eq!(from_digits(&[], 10, 1), 0);
        assert_eq!(from_digits(&[1, 2, 3], 10, 1), 123);
        assert_eq!(from_digits(&[15, 15], 16, 1), 255);
        assert_eq!(from_digits(&[1, -2, 0], 5, 1), 15);
        assert!(try_from_digits(&[1, 2], 1).is_err());
        assert!(try_from_digits(&[i64::MAX, 1], 10).is_err());

        assert_eq!(isqrt(0, 1), 0);
        assert_eq!(isqrt(16, 1), 4);
        assert_eq!(isqrt(17, 1), 4);
        assert_eq!(isqrt(i64::MAX, 1), 3_037_000_499);
        assert!(try_isqrt(-1).is_err());

        assert_eq!(divmod(7, 2, 1), (3, 1));
        assert_eq!(divmod(-7, 2, 1), (-4, 1));
        assert_eq!(divmod(7, -3, 1), (-3, -2));

        assert_eq!(clamp_int(5, 0, 10, 1), 5);
        assert_eq!(clamp_int(-3, 0, 10, 1), 0);
        assert_eq!(clamp_int(20, 0, 10, 1), 10);
        assert!(try_clamp_int(5, 10, 0).is_err());

        assert_eq!(clamp_float(1.5, 0.0, 2.0, 1), 1.5);
        assert_eq!(clamp_float(-1.0, 0.0, 2.0, 1), 0.0);
        assert_eq!(clamp_float(5.0, 0.0, 2.0, 1), 2.0);
        assert!(try_clamp_float(1.0, 2.0, 0.0).is_err());
        assert!(try_clamp_float(1.0, f64::NAN, 2.0).is_err());

        // квадрат 2×2 (против и по часовой стрелке) и треугольник с полуцелой площадью
        let square = [(0, 0), (2, 0), (2, 2), (0, 2)];
        let square_cw = [(0, 0), (0, 2), (2, 2), (2, 0)];
        // Большая рамка в двух направлениях: промежуточная сумма шире i128,
        // хотя итоговая знаковая площадь равна нулю.
        let (lo, hi) = (i64::MIN, i64::MAX);
        let frame = [(lo, lo), (hi, lo), (hi, hi), (lo, hi)];
        assert_eq!(shoelace(&frame), (hi as f64 - lo as f64).powi(2));
        let there_and_back: Vec<_> = frame.iter().chain(frame.iter().rev()).copied().collect();
        assert_eq!(shoelace2(&there_and_back), 0);
        assert_eq!(shoelace2(&square), 8);
        assert_eq!(shoelace2(&square_cw), 8);
        assert_eq!(shoelace(&square), 4.0);
        assert_eq!(shoelace2(&[(0, 0), (1, 0), (0, 1)]), 1);
        assert_eq!(shoelace(&[(0, 0), (1, 0), (0, 1)]), 0.5);
        assert_eq!(shoelace2(&[]), 0);
        assert_eq!(shoelace2(&[(0, 0), (1, 1)]), 0);
    }

    #[test]
    fn rotate_and_rotate_to_lists_and_strings() {
        assert_eq!(rotate_list(&[1, 2, 3, 4], 1, DIR_LEFT, 1), vec![2, 3, 4, 1]);
        assert_eq!(
            rotate_list(&[1, 2, 3, 4], -1, DIR_LEFT, 1),
            vec![4, 1, 2, 3]
        );
        assert_eq!(
            rotate_list(&[1, 2, 3, 4], 1, DIR_RIGHT, 1),
            vec![4, 1, 2, 3]
        );
        assert_eq!(
            rotate_list(&[1, 2, 3, 4], -1, DIR_RIGHT, 1),
            vec![2, 3, 4, 1]
        );
        assert_eq!(rotate_list(&[1, 2, 3, 4], 6, DIR_LEFT, 1), vec![3, 4, 1, 2]);
        assert_eq!(
            rotate_list(&[1, 2, 3, 4], i64::MIN, DIR_LEFT, 1),
            vec![1, 2, 3, 4]
        );
        assert_eq!(rotate_list::<i64>(&[], 5, DIR_LEFT, 1), Vec::<i64>::new());
        assert!(try_rotate_left_amount(4, 1, 0, "rotate").is_err());

        let mut xs = vec![1, 2, 3, 4];
        rotate_list_mut(&mut xs, 1, DIR_RIGHT, 1);
        assert_eq!(xs, vec![4, 1, 2, 3]);

        assert_eq!(rotate_str("roygbv", 1, DIR_LEFT, 1), "oygbvr");
        assert_eq!(rotate_str("roygbv", 1, DIR_RIGHT, 1), "vroygb");
        assert_eq!(rotate_str("абвг", 1, DIR_LEFT, 1), "бвга");
        let mut s = "roygbv".to_string();
        rotate_str_mut(&mut s, 2, DIR_LEFT, 1);
        assert_eq!(s, "ygbvro");

        // rotate_to: строго >= 1 шаг (если уже первый — до следующего / полный круг)
        assert_eq!(
            rotate_to_str("roygbv", 'o', DIR_LEFT, 1),
            ("oygbvr".to_string(), 1)
        );
        assert_eq!(
            rotate_to_str("roygbv", 'r', DIR_LEFT, 1),
            ("roygbv".to_string(), 6)
        );
        assert_eq!(
            rotate_to_str("roygbv", 'v', DIR_RIGHT, 1),
            ("vroygb".to_string(), 1)
        );
        assert_eq!(
            rotate_to_str("roygbv", 'r', DIR_RIGHT, 1),
            ("roygbv".to_string(), 6)
        );
        assert_eq!(
            rotate_to_str("roygbv", 'z', DIR_LEFT, 1),
            (String::new(), 0)
        );
        assert_eq!(
            rotate_to_list(&[1, 2, 1, 3], &1, DIR_LEFT, 1),
            (vec![1, 3, 1, 2], 2)
        );
        assert_eq!(
            rotate_to_list(&[1, 2, 1, 3], &1, DIR_RIGHT, 1),
            (vec![1, 3, 1, 2], 2)
        );
        assert_eq!(rotate_to_list(&[1, 2, 3], &9, DIR_LEFT, 1), (Vec::new(), 0));

        let mut ring = "roygbv".to_string();
        let total: i64 = "obbvb"
            .chars()
            .map(|c| rotate_to_str_mut(&mut ring, c, DIR_LEFT, 1))
            .sum();
        assert_eq!(total, 16);
        assert_eq!(ring, "bvroyg");

        assert_eq!(rotate_to_str_mut(&mut ring, 'z', DIR_LEFT, 1), 0);
        assert!(ring.is_empty());

        let mut ys = vec![5, 3, 2, 1, 0, 0];
        assert_eq!(rotate_to_list_mut(&mut ys, &0, DIR_LEFT, 1), 4);
        assert_eq!(ys, vec![0, 0, 5, 3, 2, 1]);
        assert_eq!(rotate_to_list_mut(&mut ys, &99, DIR_LEFT, 1), 0);
        assert!(ys.is_empty());
    }

    #[test]
    fn periods_repeat_to_join_chars_and_divisors() {
        assert_eq!(join_chars(&['r', 'g', 'b'], "-"), "r-g-b");
        assert_eq!(join_chars(&[], "-"), "");
        assert_eq!(join_any(&[1i64, 2, 3], ""), "123");
        assert_eq!(join_any(&[1i64, 2, 3], ","), "1,2,3");
        assert_eq!(join_any(&[(1i64, 2i64), (3, 4)], "; "), "(1, 2); (3, 4)");
        assert_eq!(join_any::<i64>(&[], ","), "");
        assert_eq!(divisors(1, 1), vec![1]);
        assert_eq!(divisors(12, 1), vec![1, 2, 3, 4, 6, 12]);
        assert_eq!(divisors(25, 1), vec![1, 5, 25]);

        assert_eq!(repeat_to_str("vr", 3, 1), "vrv");
        assert_eq!(repeat_to_str("rgb", 10, 1), "rgbrgbrgbr");
        assert_eq!(repeat_to_str("rgb", 0, 1), "");
        assert_eq!(repeat_to_list(&[1, 2], 5, 1), vec![1, 2, 1, 2, 1]);

        assert_eq!(period_len_str("", None), 0);
        assert_eq!(period_str("", None, None), "");
        assert_eq!(period_len_str("rgbrgbrgbr", None), 3);
        assert_eq!(period_str("rgbrgbrgbr", None, None), "rgb");

        assert_eq!(period_len_str("rgbrgbrgbr", Some('?')), 3);
        assert_eq!(period_len_str("?rv", Some('?')), 2);
        assert_eq!(period_str("?rv", Some('?'), None), "vr");
        assert_eq!(period_len_str("o??v???y", Some('?')), 5);
        assert_eq!(period_str("o??v???y", Some('?'), None), "o?yv?");
        assert_eq!(period_str("??bg?v??", Some('?'), Some('b')), "bvbg");
        assert_eq!(period_len_str("??b?????", Some('?')), 1);
        assert_eq!(period_str("??b?????", Some('?'), None), "b");
        assert_eq!(period_len_str("???", Some('?')), 1);
        assert_eq!(period_str("???", Some('?'), Some('b')), "b");
    }

    #[test]
    fn sort_by_evaluates_keys_once_left_to_right_without_clone_and_wrapping_int_ops() {
        // А6/Б6: key evaluated once per element left-to-right, including len == 1
        let mut seen = Vec::new();
        let single = sorted_by(
            &[42],
            |&x| {
                seen.push(x);
                x
            },
            false,
        );
        assert_eq!(single, vec![42]);
        assert_eq!(seen, vec![42]);

        let mut order = Vec::new();
        let xs = vec![(3, "a"), (1, "b"), (3, "c"), (2, "d")];
        let res = sorted_by(
            &xs,
            |&(k, tag)| {
                order.push(tag);
                k
            },
            false,
        );
        assert_eq!(order, vec!["a", "b", "c", "d"]);
        assert_eq!(res, vec![(1, "b"), (2, "d"), (3, "a"), (3, "c")]);

        // sort_by works in-place on a non-Clone type and evaluates key once per item
        #[derive(Debug, PartialEq, Eq)]
        struct NonClone(i64, &'static str);
        let mut nc = vec![
            NonClone(2, "x"),
            NonClone(1, "y"),
            NonClone(2, "z"),
            NonClone(0, "w"),
        ];
        let mut nc_order = Vec::new();
        sort_by(
            &mut nc,
            |item| {
                nc_order.push(item.1);
                item.0
            },
            false,
        );
        assert_eq!(nc_order, vec!["x", "y", "z", "w"]);
        assert_eq!(
            nc,
            vec![
                NonClone(0, "w"),
                NonClone(1, "y"),
                NonClone(2, "x"),
                NonClone(2, "z")
            ]
        );

        let mut nc_single = vec![NonClone(7, "only")];
        let mut single_calls = 0usize;
        sort_by(
            &mut nc_single,
            |item| {
                single_calls += 1;
                item.0
            },
            true,
        );
        assert_eq!(single_calls, 1);

        // NEW-B8: wrapping arithmetic in debug matches release & WASM
        assert_eq!(sum_int(&[i64::MAX, 1]), i64::MIN);
        assert_eq!(prod_int(&[i64::MAX, 2]), -2);
        assert_eq!(cumsum_int(&[i64::MAX, 1]), vec![i64::MAX, i64::MIN]);
        assert_eq!(diff_int(&[i64::MIN, i64::MAX]), vec![-1]);
        let s: BTreeSet<i64> = [i64::MAX, 1].into_iter().collect();
        assert_eq!(sum_set_int(&s), i64::MIN);
        let sp: BTreeSet<i64> = [i64::MAX, 2].into_iter().collect();
        assert_eq!(prod_set_int(&sp), -2);

        // Б10: repeat allocation guard
        assert!(try_repeat(&1i64, 1_000_000_000_000).is_err());
    }
}
