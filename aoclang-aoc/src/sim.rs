//! Помощники симуляции и математики из раздела 9 спецификации.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use crate::seq::{AocCmp, OrdKey};

/// Повторяет `step`, пока значение не перестанет меняться: результат — «значение, число шагов».
pub fn fixpoint<T: PartialEq + Clone>(mut x: T, mut step: impl FnMut(&T) -> T) -> (T, i64) {
    let mut count = 0;
    loop {
        let next = step(&x);
        if next == x {
            return (x, count);
        }
        x = next;
        count += 1;
    }
}

/// Пара «длина бесциклового начала, период» для последовательности `x, step(x), step(step(x)), …`.
pub fn cycle<T: AocCmp + Clone>(x: T, mut step: impl FnMut(&T) -> T) -> (i64, i64) {
    let mut seen: BTreeMap<OrdKey<T>, i64> = BTreeMap::new();
    let mut current = x;
    let mut index = 0;
    loop {
        match seen.entry(OrdKey(current.clone())) {
            Entry::Occupied(entry) => {
                let first = *entry.get();
                return (first, index - first);
            }
            Entry::Vacant(entry) => {
                entry.insert(index);
            }
        }
        current = step(&current);
        index += 1;
    }
}

/// Применяет `step` `n` раз.
pub fn repeat<T>(x: T, mut step: impl FnMut(&T) -> T, count: i64) -> T {
    let mut current = x;
    for _ in 0..count.max(0) {
        current = step(&current);
    }
    current
}

fn gcd128(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

fn mod_inverse(a: i128, m: i128) -> Option<i128> {
    let (mut old_r, mut r) = (a.rem_euclid(m), m);
    let (mut old_s, mut s) = (1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    (old_r == 1).then(|| old_s.rem_euclid(m))
}

/// Китайская теорема об остатках: `x ≡ r1 (mod m1)`, `x ≡ r2 (mod m2)` — пара «остаток, модуль» или `None`.
pub fn crt(r1: i64, m1: i64, r2: i64, m2: i64) -> Option<(i64, i64)> {
    let (m1, m2) = ((m1 as i128).abs(), (m2 as i128).abs());
    if m1 == 0 || m2 == 0 {
        return None;
    }
    let g = gcd128(m1, m2);
    let (a, b) = ((r1 as i128).rem_euclid(m1), (r2 as i128).rem_euclid(m2));
    if (b - a).rem_euclid(g) != 0 {
        return None;
    }
    let lcm = (m1 / g).checked_mul(m2)?;
    let lcm_i64 = i64::try_from(lcm).ok()?;
    // решение сравнения (m1 / g) * t ≡ (b - a) / g (mod m2 / g)
    let diff = (b - a).div_euclid(g);
    let (m1g, m2g) = (m1 / g, m2 / g);
    let inverse = mod_inverse(m1g, m2g)?;
    let t = diff.rem_euclid(m2g) * inverse % m2g;
    let x = (a + m1 * t).rem_euclid(lcm);
    Some((x as i64, lcm_i64))
}

/// Решение системы `A x = b` методом Гаусса; `None`, если матрица вырождена.
pub fn solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if a.len() != n
        || a.iter()
            .any(|row| row.len() != n || row.iter().any(|x| !x.is_finite()))
        || b.iter().any(|x| !x.is_finite())
    {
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
    // Относительный размер ведущего элемента сохраняется при смене единиц
    // измерения отдельного уравнения. Масштаб берём по коэффициентам, без b.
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
        let rel = relative(pivot);
        if !rel.is_finite() || rel <= f64::EPSILON * n as f64 {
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
    let res: Vec<f64> = (0..n).map(|i| m[i][n]).collect();
    if res.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(res)
}

/// То же для целых чисел: система и результат приводятся к дробным.
pub fn solve_int(a: &[Vec<i64>], b: &[i64]) -> Option<Vec<f64>> {
    let a = a
        .iter()
        .map(|row| row.iter().map(|x| *x as f64).collect())
        .collect::<Vec<_>>();
    let b = b.iter().map(|x| *x as f64).collect::<Vec<_>>();
    solve(&a, &b)
}

pub fn extrapolate_int(ys: &[i64], x: f64) -> f64 {
    let ys = ys.iter().map(|y| *y as f64).collect::<Vec<_>>();
    extrapolate(&ys, x)
}

/// Продолжение ряда: многочлен через точки (0, ys[0]), (1, ys[1]), … в точке `x` (Лагранж).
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

pub use extrapolate as extrapolate_float;
pub use solve as solve_float;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixpoint_cycle_repeat() {
        assert_eq!(fixpoint(0, |x| (x + 7) / 2), (6, 3));
        let (start, period) = cycle(1, |x| x * 2 % 7);
        assert_eq!((start, period), (0, 3));
        let (start, period) = cycle(10, |x| if *x == 1 { 6 } else { x - 1 });
        assert_eq!((start, period), (4, 6));
        assert_eq!(repeat(3, |x| x * 2, 4), 48);

        let g = crate::Grid::from_text("ab\ncd", 1);
        assert_eq!(cycle(g, |grid| grid.rotate()), (0, 4));
        assert_eq!(
            cycle(0.5f64, |&x| if x < 2.0 { x + 0.5 } else { 1.0 }),
            (1, 3)
        );
        assert_eq!(cycle((0i64, 0.5f64), |&(n, f)| ((n + 1) % 3, -f)), (0, 6));
    }

    #[test]
    fn remainders_and_systems() {
        assert_eq!(crt(2, 3, 3, 5), Some((8, 15)));
        assert_eq!(crt(0, 4, 2, 6), Some((8, 12)));
        assert_eq!(crt(1, 4, 2, 6), None);
        assert_eq!(crt(1, 2, 2, 3), Some((5, 6)));
        assert_eq!(crt(1, 0, 2, 3), None);
        assert_eq!(crt(2, -3, 3, -5), Some((8, 15)));
        assert_eq!(crt(2, 6, 2, 6), Some((2, 6)));
        assert_eq!(crt(5, 12, 1, 4), Some((5, 12)));
        assert_eq!(crt(1, 4, 5, 12), Some((5, 12)));
        assert_eq!(
            crt(3, 1_000_000_007, 5, 1_000_000_009),
            Some((1_000_000_015_000_000_059, 1_000_000_016_000_000_063))
        );
        assert_eq!(crt(1, 4_000_000_000, 1, 4_000_000_001), None);

        assert_eq!(solve(&[vec![1e-13]], &[1e-13]), Some(vec![1.0]));
        assert_eq!(
            solve(&[vec![1e-100, 0.0], vec![0.0, 1e100]], &[1e-100, 1e100]),
            Some(vec![1.0, 1.0])
        );
        assert_eq!(
            solve(&[vec![1e-13, 2e-13], vec![1.0, 2.0]], &[1.0, 2.0]),
            None
        );
        let x = solve(&[vec![2.0, 1.0], vec![1.0, -3.0]], &[3.0, -2.0]).expect("решение есть");
        assert!(
            (x[0] - 1.0).abs() < 1e-9 && (x[1] - 1.0).abs() < 1e-9,
            "{x:?}"
        );
        assert_eq!(solve(&[vec![1.0, 2.0], vec![2.0, 4.0]], &[1.0, 2.0]), None);
        assert_eq!(solve_float(&[vec![2.0]], &[4.0]), Some(vec![2.0]));
        assert!((extrapolate(&[1.0, 4.0, 9.0], 4.0) - 25.0).abs() < 1e-9);
        assert!((extrapolate(&[0.0, 1.0, 4.0], -1.0) - 1.0).abs() < 1e-9);
        assert!((extrapolate_float(&[1.0, 4.0], 2.0) - 7.0).abs() < 1e-9);

        // #116: NaN / Infinity должны отклоняться и возвращать None
        assert_eq!(
            solve(&[vec![f64::NAN, 1.0], vec![0.0, 1.0]], &[1.0, 1.0]),
            None
        );
        assert_eq!(
            solve(&[vec![f64::INFINITY, 1.0], vec![0.0, 1.0]], &[1.0, 1.0]),
            None
        );
        assert_eq!(
            solve(&[vec![1.0, 0.0], vec![0.0, 1.0]], &[f64::NAN, 1.0]),
            None
        );
        assert_eq!(
            solve(&[vec![1.0, 0.0], vec![0.0, 1.0]], &[f64::INFINITY, 1.0]),
            None
        );
    }
}
