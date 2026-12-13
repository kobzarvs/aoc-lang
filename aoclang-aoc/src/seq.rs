//! Операции над наборами для профиля AoC: делегирует общую логику в `aoclang_rt_alloc::seq`,
//! добавляет `AocCmp` для `Grid`, `RectIndex`, `Bits` и геометрии, `shoelace*` и обёртки отказов через `Exit101`.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::rt::fail;

pub use aoclang_rt_alloc::seq::{
    AocCmp, DIR_LEFT, DIR_RIGHT, OrdKey, all_by, any_by, bsearch, common_dict, common_list, concat,
    count, count_by, count_distinct_by, count_if, cumsum_float, cumsum_int, dict_items, diff_float,
    diff_int, enumerate, exclude, filter, filter_map, find, find_first, flat_map, flatten_iter,
    fold, gcd, get_or, group_by, indices, intersect, join_any, join_any_policy, join_chars,
    join_chars_policy, lcm, map, mod_inv, pairs, partition, period_len_list, period_len_str,
    period_list, period_str, position, prod_float, prod_int, prod_set_int, reduce, reversed, rle,
    scan, set_all_by, set_any_by, set_count, set_count_distinct_by, set_count_if, set_exclude,
    set_filter, set_filter_map, set_find_first, set_flat_map, set_fold, set_intersect, set_map,
    set_partition, set_reduce, set_scan, set_symdiff, set_to_vec, set_union, sort, sort_by, sorted,
    sorted_by, sum_bool, sum_float, sum_int, sum_set_bool, sum_set_int, symdiff, to_set, triples,
    try_chunks, try_clamp_float, try_clamp_int, try_digits, try_divisors, try_drop,
    try_find_rotate_to, try_from_digits, try_insert_pos, try_isqrt, try_mod_pow, try_repeat,
    try_repeat_to_list, try_repeat_to_str, try_rotate_left_amount, try_sorted_by_first,
    try_sorted_first, try_take, try_transpose, try_windows, union, unique, zip2, zip3, zip4,
};

use std::collections::BTreeSet;

impl AocCmp for crate::Grid {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for crate::RectIndex {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

impl AocCmp for crate::Bits {
    fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.cmp(other)
    }
}

macro_rules! geometry_cmp {
    ($($name:ident),+) => {
        $(impl<const D: usize> AocCmp for crate::$name<D> {
            fn aoc_cmp(&self, other: &Self) -> Ordering {
                self.cmp(other)
            }
        })+
    };
}

geometry_cmp!(AABox, Segment, Ray, Line, Ball);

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
    aoclang_rt_alloc::seq::mean_int(xs, line)
}

pub fn mean_float(xs: &[f64], line: u32) -> f64 {
    if xs.is_empty() {
        fail(line, "среднее пустого списка");
    }
    aoclang_rt_alloc::seq::mean_float(xs, line)
}

/// Медиана: для чётного числа элементов — меньший из двух средних.
pub fn median<T: AocCmp + Clone>(xs: &[T], line: u32) -> T {
    if xs.is_empty() {
        fail(line, "медиана пустого списка");
    }
    aoclang_rt_alloc::seq::median(xs, line)
}

pub fn median_float(xs: &[f64], line: u32) -> f64 {
    if xs.is_empty() {
        fail(line, "медиана пустого списка");
    }
    aoclang_rt_alloc::seq::median_float(xs, line)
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

/// Строки и столбцы меняются местами; строки должны быть одной длины.
pub fn transpose<T: Clone>(rows: &[Vec<T>], line: u32) -> Vec<Vec<T>> {
    try_transpose(rows).unwrap_or_else(|message| fail(line, message))
}

pub fn repeat_at<T: Clone>(item: &T, count: i64, line: u32) -> Vec<T> {
    try_repeat(item, count).unwrap_or_else(|message| fail(line, message))
}

pub fn repeat<T: Clone>(item: &T, count: i64) -> Vec<T> {
    repeat_at(item, count, 0)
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
    aoclang_rt_alloc::seq::zip_with(a, b, line, f)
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
    aoclang_rt_alloc::seq::mask(xs, keep, line)
}

/// `pop()` или `pop(i)`: удалённый элемент.
pub fn pop_at<T>(xs: &mut Vec<T>, index: Option<i64>, line: u32) -> T {
    let position = match index {
        None => xs
            .len()
            .checked_sub(1)
            .unwrap_or_else(|| fail(line, "pop от пустого списка")),
        Some(i) => {
            crate::rt::try_resolve_index(xs.len(), i).unwrap_or_else(|message| fail(line, message))
        }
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

/// Скользящие окна длины `k`; `k <= 0` останавливает программу.
pub fn windows<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_windows(xs, k).unwrap_or_else(|message| fail(line, message))
}

/// Разбиение списка на куски длины `k` (последний может быть короче); `k <= 0` останавливает программу.
pub fn chunks<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_chunks(xs, k).unwrap_or_else(|message| fail(line, message))
}

/// Первые `n` элементов списка; отрицательное `n` останавливает программу.
pub fn take<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_take(xs, n).unwrap_or_else(|message| fail(line, message))
}

/// Список без первых `n` элементов; отрицательное `n` останавливает программу.
pub fn drop<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_drop(xs, n).unwrap_or_else(|message| fail(line, message))
}

/// Элементы списка по убыванию частоты; при равенстве сохраняется порядок первого появления.
pub fn most_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    common_list(xs, limit, true, "most_common").unwrap_or_else(|message| fail(line, message))
}

/// Элементы списка по возрастанию частоты; при равенстве сохраняется порядок первого появления.
pub fn least_common_list<T: Ord + Clone>(xs: &[T], limit: Option<i64>, line: u32) -> Vec<(T, i64)> {
    common_list(xs, limit, false, "least_common").unwrap_or_else(|message| fail(line, message))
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

/// НОД с проверкой результата в строке вызова.
pub fn gcd_at(a: i64, b: i64, line: u32) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i64::try_from(a).unwrap_or_else(|_| fail(line, "gcd: результат не помещается в целое число"))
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

/// Цифры `|n|` в системе счисления `base` (от старших к младшим; для `0` — `[0]`).
pub fn digits(n: i64, base: i64, line: u32) -> Vec<i64> {
    try_digits(n, base).unwrap_or_else(|message| fail(line, message))
}

/// Число по цифрам `ds` в системе счисления `base` (обратно к `digits`).
pub fn from_digits(ds: &[i64], base: i64, line: u32) -> i64 {
    try_from_digits(ds, base).unwrap_or_else(|message| fail(line, message))
}

/// Точный целочисленный квадратный корень (округление вниз); для `n < 0` останавливает программу.
pub fn isqrt(n: i64, line: u32) -> i64 {
    try_isqrt(n).unwrap_or_else(|message| fail(line, message))
}

/// Частное и остаток с делением вниз, как в языке (`idiv`, `imod`).
pub fn divmod(a: i64, b: i64, line: u32) -> (i64, i64) {
    (crate::rt::idiv(a, b, line), crate::rt::imod(a, b, line))
}

/// Ограничение целого значения отрезком `[lo, hi]`; при `lo > hi` останавливает программу.
pub fn clamp_int(x: i64, lo: i64, hi: i64, line: u32) -> i64 {
    try_clamp_int(x, lo, hi).unwrap_or_else(|message| fail(line, message))
}

/// Ограничение дробного значения отрезком `[lo, hi]`; при `lo > hi` останавливает программу.
pub fn clamp_float(x: f64, lo: f64, hi: f64, line: u32) -> f64 {
    try_clamp_float(x, lo, hi).unwrap_or_else(|message| fail(line, message))
}

/// Точная знаковая сумма определителей: high * 2^128 + low.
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

/// `insert(i, x)`: позиция вставки по индексу языка.
pub fn insert<T>(xs: &mut Vec<T>, index: i64, item: T, line: u32) {
    let pos = try_insert_pos(xs.len(), index).unwrap_or_else(|message| fail(line, message));
    xs.insert(pos, item);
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

/// Все положительные делители числа `n > 0` по возрастанию.
pub fn divisors(n: i64, line: u32) -> Vec<i64> {
    try_divisors(n).unwrap_or_else(|message| fail(line, message))
}

/// Повторение списка `xs` циклически до длины `n`.
pub fn repeat_to_list<T: Clone>(xs: &[T], n: i64, line: u32) -> Vec<T> {
    try_repeat_to_list(xs, n).unwrap_or_else(|message| fail(line, message))
}

/// Повторение строки `s` циклически до длины `n` символов.
pub fn repeat_to_str(s: &str, n: i64, line: u32) -> String {
    try_repeat_to_str(s, n).unwrap_or_else(|message| fail(line, message))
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

        // 32-bit usize boundary checks (>= 1i64 << 32)
        assert!(try_insert_pos(3, 1i64 << 32).is_err());
        assert!(try_insert_pos(3, -(1i64 << 32)).is_err());
        assert_eq!(try_insert_pos(3, -1), Ok(2));
        assert_eq!(try_insert_pos(3, 3), Ok(3));
        assert_eq!(
            try_rotate_left_amount(3, 1i64 << 32, DIR_LEFT, "rotate"),
            Ok(1)
        );
        assert!(try_repeat_to_list(&[1i64, 2], 1i64 << 32).is_err());
        assert!(try_repeat_to_str("ab", 1i64 << 32).is_err());
        assert_eq!(take(&[10, 20, 30], 1i64 << 32, 1), vec![10, 20, 30]);
        assert_eq!(drop(&[10, 20, 30], 1i64 << 32, 1), Vec::<i64>::new());
        assert_eq!(
            windows(&[10, 20, 30], 1i64 << 32, 1),
            Vec::<Vec<i64>>::new()
        );
        assert_eq!(chunks(&[10, 20, 30], 1i64 << 32, 1), vec![vec![10, 20, 30]]);
    }

    #[test]
    fn aoc_cmp_and_sorting_for_bits_across_representations() {
        let zero = crate::Bits::ZERO;
        let inline_lo = crate::Bits::from_slice(&[0, 3], 1);
        let inline_hi = crate::Bits::from_slice(&[511], 1);
        let sparse_lo = crate::Bits::from_slice(&[512], 1);
        let sparse_mid = crate::Bits::from_slice(&[0, 512], 1);
        let dense_780 = crate::Bits::from_slice(&(0..40).map(|i| i * 20).collect::<Vec<_>>(), 1);
        let sparse_1000 = crate::Bits::from_slice(&[1000], 1);
        let sparse_max = crate::Bits::from_slice(&[65_535], 1);
        let dense_big = crate::Bits::from_slice(&[70_000], 1);

        let expected = vec![
            zero.clone(),
            inline_lo.clone(),
            inline_hi.clone(),
            sparse_lo.clone(),
            sparse_mid.clone(),
            dense_780.clone(),
            sparse_1000.clone(),
            sparse_max.clone(),
            dense_big.clone(),
        ];
        let scrambled = vec![
            sparse_1000.clone(),
            inline_hi.clone(),
            dense_big.clone(),
            zero.clone(),
            dense_780.clone(),
            sparse_lo.clone(),
            sparse_max.clone(),
            inline_lo.clone(),
            sparse_mid.clone(),
        ];

        assert_eq!(sorted(&scrambled, false), expected);
        let expected_rev: Vec<_> = expected.iter().rev().cloned().collect();
        assert_eq!(sorted(&scrambled, true), expected_rev);

        let mut in_place = scrambled.clone();
        sort(&mut in_place, false);
        assert_eq!(in_place, expected);

        assert_eq!(
            sorted_first(&scrambled, 3, false, 1),
            vec![zero.clone(), inline_lo.clone(), inline_hi.clone()]
        );
        assert_eq!(median(&scrambled, 1), sparse_mid);
        assert_eq!(min_by(&scrambled, 1, |b| b.clone()), zero);
        assert_eq!(max_by(&scrambled, 1, |b| b.clone()), dense_big);

        // Проверка согласованности AocCmp и Ord для всех пар представлений.
        for a in &expected {
            for b in &expected {
                assert_eq!(a.aoc_cmp(b), a.cmp(b));
            }
        }
    }
}
