//! Перебор и бинарный поиск.

/// Первый индекс в `[lo, hi)`, где монотонный предикат `pred` истинен
/// (ложь…ложь, истина…истина). Если таких нет — `hi`.
pub fn first_true(lo: i64, hi: i64, mut pred: impl FnMut(i64) -> bool) -> i64 {
    let (mut lo, mut hi) = (lo, hi);
    while lo < hi {
        let mid = (i128::from(lo) + i128::from(hi)).div_euclid(2) as i64;
        if pred(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// Все перестановки `items` (алгоритм Хипа).
pub fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    let mut a = items.to_vec();
    let n = a.len();
    let mut c = vec![0usize; n];
    let mut out = vec![a.clone()];
    let mut i = 0;
    while i < n {
        if c[i] < i {
            a.swap(if i % 2 == 0 { 0 } else { c[i] }, i);
            out.push(a.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}

/// Все `k`-элементные сочетания из `items` (порядок элементов сохраняется).
pub fn combinations<T: Clone>(items: &[T], k: usize) -> Vec<Vec<T>> {
    let n = items.len();
    let mut out = Vec::new();
    if k > n {
        return out;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        out.push(idx.iter().map(|&i| items[i].clone()).collect());
        // следующее сочетание: крайний индекс, который ещё можно увеличить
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
    out
}

/// Все подмножества битовой маски `mask` (включая пустое и само `mask`), от большого к малому.
pub fn subsets_of(mask: u32) -> impl Iterator<Item = u32> {
    let mut sub = mask;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let cur = sub;
        if sub == 0 {
            done = true;
        } else {
            sub = (sub - 1) & mask;
        }
        Some(cur)
    })
}

/// Бэктрекинг: перебор всех последовательностей длины `n` из значений `0..values`
/// с отсечением. `ok(prefix)` проверяет частичное решение (false — ветка отбрасывается сразу),
/// `visit(full)` вызывается для каждого полного решения.
pub fn backtrace(
    n: usize,
    values: usize,
    mut ok: impl FnMut(&[usize]) -> bool,
    mut visit: impl FnMut(&[usize]),
) {
    fn go(
        prefix: &mut Vec<usize>,
        n: usize,
        values: usize,
        ok: &mut impl FnMut(&[usize]) -> bool,
        visit: &mut impl FnMut(&[usize]),
    ) {
        if prefix.len() == n {
            visit(prefix);
            return;
        }
        for v in 0..values {
            prefix.push(v);
            if ok(prefix) {
                go(prefix, n, values, ok, visit);
            }
            prefix.pop();
        }
    }
    let mut prefix = Vec::with_capacity(n);
    go(&mut prefix, n, values, &mut ok, &mut visit);
}

/// Номера установленных битов маски, от младших к старшим.
pub fn bits_set(mut mask: u64) -> Vec<u32> {
    let mut out = Vec::new();
    while mask != 0 {
        out.push(mask.trailing_zeros());
        mask &= mask - 1; // сбрасываем младший установленный бит
    }
    out
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn lists_set_bits() {
        assert_eq!(bits_set(0b1010), vec![1, 3]);
        assert_eq!(bits_set(0), vec![]);
        assert_eq!(bits_set(1 << 40), vec![40]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_true_finds_boundary() {
        // первый квадрат, который не меньше 50: 8 * 8 = 64
        assert_eq!(first_true(0, 100, |i| i * i >= 50), 8);
        assert_eq!(first_true(0, 10, |_| false), 10);
        assert_eq!(first_true(0, 10, |_| true), 0);
        assert_eq!(first_true(i64::MIN, i64::MAX, |i| i >= 0), 0);
        assert_eq!(first_true(i64::MIN, i64::MAX, |i| i >= -7), -7);
        assert_eq!(first_true(i64::MIN, i64::MAX, |_| true), i64::MIN);
        assert_eq!(first_true(i64::MIN, i64::MAX, |_| false), i64::MAX);
    }

    #[test]
    fn permutations_and_combinations() {
        let ps = permutations(&[1, 2, 3]);
        assert_eq!(ps.len(), 6);
        assert!(ps.contains(&vec![3, 2, 1]));
        assert_eq!(combinations(&[1, 2, 3, 4, 5], 2).len(), 10);
        assert_eq!(combinations(&[1, 2, 3], 0), vec![vec![]]);
        assert!(combinations(&[1], 5).is_empty());
        assert_eq!(
            combinations(&[1, 2, 3], 2),
            vec![vec![1, 2], vec![1, 3], vec![2, 3]]
        );
    }

    #[test]
    fn subsets_enumerate_all() {
        assert_eq!(subsets_of(0b101).collect::<Vec<_>>(), vec![5, 4, 1, 0]);
        assert_eq!(subsets_of(0).count(), 1);
        assert_eq!(
            subsets_of(0xFFFF_FFFF).take(3).collect::<Vec<_>>(),
            vec![u32::MAX, u32::MAX - 1, u32::MAX - 2]
        );
    }

    #[test]
    fn backtrace_counts_nqueens() {
        let queens = |n: usize| {
            let mut count = 0;
            backtrace(
                n,
                n,
                |p| {
                    (0..p.len()).all(|i| {
                        (i + 1..p.len()).all(|j| p[i] != p[j] && j - i != p[i].abs_diff(p[j]))
                    })
                },
                |_| count += 1,
            );
            count
        };
        assert_eq!(queens(4), 2);
        assert_eq!(queens(8), 92);
    }
}
