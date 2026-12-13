//! Арифметика, теория чисел, алгебра, геометрия.

/// Наибольший общий делитель.
pub fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i64::try_from(a).expect("gcd: результат не помещается в i64")
}

/// Наименьшее общее кратное (следите за переполнением при больших числах).
pub fn lcm(a: i64, b: i64) -> i64 {
    if a == 0 || b == 0 {
        return 0;
    }
    let ua = a.unsigned_abs();
    let ub = b.unsigned_abs();
    let (mut x, mut y) = (ua, ub);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    let res = u128::from(ua / x) * u128::from(ub);
    i64::try_from(res).expect("lcm: результат не помещается в i64")
}

/// НОК всех чисел списка.
pub fn lcm_all(xs: &[i64]) -> i64 {
    if xs.contains(&0) {
        return 0;
    }
    xs.iter().copied().fold(1, lcm)
}

/// `a ^ e mod m` за O(log e). Работает и для составного `m`.
pub fn mod_pow(a: i64, mut e: u64, m: i64) -> i64 {
    let m = m as i128;
    let mut result: i128 = 1 % m;
    let mut base: i128 = (a as i128).rem_euclid(m);
    while e > 0 {
        if e & 1 == 1 {
            result = result * base % m;
        }
        base = base * base % m;
        e >>= 1;
    }
    result as i64
}

/// Обратный элемент по модулю: `a * x ≡ 1 (mod m)`. `None`, если НОД(a, m) ≠ 1.
pub fn mod_inverse(a: i64, m: i64) -> Option<i64> {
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
    (old_r == 1).then(|| (old_s.rem_euclid(m128)) as i64)
}

/// Китайская теорема об остатках для двух сравнений `x ≡ r1 (mod m1)` и `x ≡ r2 (mod m2)`.
/// Возвращает `(r, m)`: все решения имеют вид `x ≡ r (mod m)`; минимальное неотрицательное — `r`.
/// `None`, если решения нет (модули не взаимно простые, а остатки несовместны).
/// Результаты можно соединять последовательно: `let (r, m) = crt(r1, m1, r2, m2)?; crt(r, m, r3, m3)?`.
pub fn crt(r1: i64, m1: i64, r2: i64, m2: i64) -> Option<(i64, i64)> {
    fn mul_mod_u128(mut a: u128, mut b: u128, m: u128) -> u128 {
        if m <= 1 {
            return 0;
        }
        a %= m;
        b %= m;
        if let Some(prod) = a.checked_mul(b) {
            return prod % m;
        }
        let mut res = 0u128;
        while b > 0 {
            if b & 1 == 1 {
                res = if res >= m - a { res - (m - a) } else { res + a };
            }
            b >>= 1;
            if b > 0 {
                a = if a >= m - a { a - (m - a) } else { a + a };
            }
        }
        res
    }
    fn gcd128(mut a: i128, mut b: i128) -> i128 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.abs()
    }
    fn mod_inverse128(a: i128, m: i128) -> Option<i128> {
        if m <= 0 {
            return None;
        }
        let (mut old_r, mut r) = (a.rem_euclid(m), m);
        let (mut old_s, mut s) = (1i128, 0i128);
        while r != 0 {
            let q = old_r / r;
            (old_r, r) = (r, old_r - q * r);
            (old_s, s) = (s, old_s - q * s);
        }
        (old_r == 1).then(|| old_s.rem_euclid(m))
    }

    let (m1, m2) = (i128::from(m1).abs(), i128::from(m2).abs());
    if m1 == 0 || m2 == 0 {
        return None;
    }
    let (r1, r2) = (i128::from(r1).rem_euclid(m1), i128::from(r2).rem_euclid(m2));
    let g = gcd128(m1, m2);
    if (r2 - r1).rem_euclid(g) != 0 {
        return None;
    }
    let lcm = (m1 / g).checked_mul(m2)?;
    let lcm_i64 = i64::try_from(lcm).ok()?;
    let (m1g, m2g) = (m1 / g, m2 / g);
    let inv = mod_inverse128(m1g, m2g)?;
    let diff = (r2 - r1).div_euclid(g).rem_euclid(m2g);
    let t = mul_mod_u128(diff as u128, inv as u128, m2g as u128);
    let step = mul_mod_u128(m1 as u128, t, lcm as u128) as i128;
    let x = (r1 + step).rem_euclid(lcm);
    Some((x as i64, lcm_i64))
}

/// Экстраполяция последовательности многочленом минимальной степени (метод конечных разностей).
/// `ys[i] = f(i)`; возвращает `f(x)` — в том числе для `x` за пределами таблицы и для отрицательных `x`.
/// Все вычисления целочисленные: верно, если значения `f` целые во всех целых точках.
pub fn extrapolate(ys: &[i64], x: i64) -> i64 {
    let mut diff: Vec<i128> = ys.iter().map(|&y| i128::from(y)).collect();
    let mut coeffs: Vec<i128> = Vec::new(); // coeffs[k] = Δ^k f(0)
    while !diff.is_empty() && diff.iter().any(|&d| d != 0) {
        coeffs.push(diff[0]);
        diff = diff
            .windows(2)
            .map(|w| {
                w[1].checked_sub(w[0])
                    .expect("extrapolate: переполнение разности")
            })
            .collect();
    }
    // f(x) = Σ coeffs[k] * C(x, k); биномиальный коэффициент считаем рекуррентно
    let (mut sum, mut binom) = (0i128, 1i128);
    for (k, &c) in coeffs.iter().enumerate() {
        if k > 0 {
            let num = i128::from(x) - (k as i128 - 1);
            let den = k as i128;
            let (mut a, mut b) = (num.unsigned_abs(), den.unsigned_abs());
            while b != 0 {
                (a, b) = (b, a % b);
            }
            let g = a as i128;
            binom = (binom / (den / g))
                .checked_mul(num / g)
                .expect("extrapolate: переполнение биномиального коэффициента");
        }
        let term = c
            .checked_mul(binom)
            .expect("extrapolate: переполнение члена суммы");
        sum = sum
            .checked_add(term)
            .expect("extrapolate: переполнение суммы");
    }
    i64::try_from(sum).expect("extrapolate: результат не помещается в i64")
}

/// Решение системы `A x = b` методом Гаусса с выбором ведущего элемента.
/// `None`, если матрица вырождена. Для точных дробей замените `f64` на рациональный тип.
pub fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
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
        .map(|(row, &r)| {
            let mut row = row.clone();
            row.push(r);
            row
        })
        .collect();
    let mut scales: Vec<f64> = a
        .iter()
        .map(|row| row.iter().fold(0.0_f64, |scale, x| scale.max(x.abs())))
        .collect();
    if scales.contains(&0.0) {
        return None;
    }
    for col in 0..n {
        let relative = |row: usize| m[row][col].abs() / scales[row];
        let pivot = (col..n).max_by(|&i, &j| relative(i).total_cmp(&relative(j)))?;
        let rel = relative(pivot);
        if !rel.is_finite() || rel <= f64::EPSILON * n as f64 {
            return None;
        }
        m.swap(col, pivot);
        scales.swap(col, pivot);
        let divisor = m[col][col];
        for value in &mut m[col][col..] {
            *value /= divisor;
        }
        let (above, rest) = m.split_at_mut(col);
        let (pivot_row, below) = rest.split_first_mut()?;
        for row in above.iter_mut().chain(below) {
            let f = row[col];
            for (value, pivot_value) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                *value -= f * pivot_value;
            }
        }
    }
    let res: Vec<f64> = (0..n).map(|r| m[r][n] / m[r][r]).collect();
    if res.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(res)
}

/// Наибольшее `r`, для которого `r * r <= n`.
pub fn integer_sqrt(n: i64) -> i64 {
    assert!(n >= 0, "integer_sqrt: требуется неотрицательное число");
    n.isqrt()
}

/// Десятичные цифры числа (для 0 — `[0]`).
pub fn digits(n: i64) -> Vec<i64> {
    let mut n = n.unsigned_abs();
    let mut out = vec![(n % 10) as i64];
    while n >= 10 {
        n /= 10;
        out.push((n % 10) as i64);
    }
    out.reverse();
    out
}

/// Сумма десятичных цифр числа.
pub fn digit_sum(n: i64) -> i64 {
    digits(n).into_iter().sum()
}

/// Медиана: элемент с номером `len / 2` после сортировки (при чётной длине — правый из двух средних).
pub fn median(xs: &mut [i64]) -> i64 {
    xs.sort_unstable();
    xs[xs.len() / 2]
}

/// Удвоенная площадь решётчатого многоугольника при любом направлении обхода.
pub fn shoelace_area2(points: &[(i64, i64)]) -> i128 {
    // Переносы промежуточной суммы могут сократиться к концу обхода.
    let (mut high, mut low) = (0i64, 0i128);
    for (&(x, y), &(next_x, next_y)) in points.iter().zip(points.iter().cycle().skip(1)) {
        let cross = i128::from(x) * i128::from(next_y) - i128::from(next_x) * i128::from(y);
        let (sum, carry) = low.overflowing_add(cross);
        if carry {
            high += if cross < 0 { -1 } else { 1 };
        }
        low = sum;
    }
    assert_eq!(high, 0, "удвоенная площадь не помещается в i128");
    low.checked_abs()
        .expect("удвоенная площадь не помещается в i128")
}

/// Точная площадь решётчатого многоугольника в целых и половинных единицах.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LatticeArea {
    pub whole: i128,
    pub half: bool,
}

impl From<i128> for LatticeArea {
    fn from(whole: i128) -> Self {
        Self { whole, half: false }
    }
}

pub fn shoelace_area(points: &[(i64, i64)]) -> LatticeArea {
    let twice = shoelace_area2(points);
    LatticeArea {
        whole: twice / 2,
        half: twice % 2 == 1,
    }
}

/// Принимает результат `shoelace_area` или известную целую площадь.
/// По теореме Пика дробные части площади и половины числа граничных точек совпадают.
pub fn pick_interior(area: impl Into<LatticeArea>, boundary: i64) -> i128 {
    area.into().whole - i128::from(boundary) / 2 + 1
}

/// Теорема Пика для простого решётчатого многоугольника. Вход — удвоенная площадь
/// из `shoelace_area2` и число решётчатых точек на границе.
pub fn pick_interior_from_area2(area2: i128, boundary: i64) -> i128 {
    (area2 - i128::from(boundary) + 2) / 2
}

/// Цифры числа в системе счисления `base`, от старших к младшим (для 0 — `[0]`).
pub fn to_digits(n: i64, base: i64) -> Vec<i64> {
    assert!(base >= 2, "to_digits: основание должно быть >= 2");
    let b = base as u64;
    let mut n = n.unsigned_abs();
    let mut out = vec![(n % b) as i64];
    n /= b;
    while n != 0 {
        out.push((n % b) as i64);
        n /= b;
    }
    out.reverse();
    out
}

/// Число по цифрам в системе счисления `base` (обратно к `to_digits`).
pub fn from_digits(digits: &[i64], base: i64) -> i64 {
    digits.iter().fold(0, |acc, &d| acc * base + d)
}

/// Произведение квадратных матриц по модулю `m`.
pub fn mat_mul(a: &[Vec<i64>], b: &[Vec<i64>], m: i64) -> Vec<Vec<i64>> {
    assert!(
        m > 0,
        "mat_mul: модуль должен быть положительным, получено {m}"
    );
    let n = a.len();
    let m128 = i128::from(m);
    let mut c = vec![vec![0i64; n]; n];
    for i in 0..n {
        for j in 0..n {
            let mut acc = 0i128;
            for k in 0..n {
                let av = i128::from(a[i][k]).rem_euclid(m128);
                let bv = i128::from(b[k][j]).rem_euclid(m128);
                acc = (acc + av * bv) % m128;
            }
            c[i][j] = acc as i64;
        }
    }
    c
}

/// `a ^ e` для квадратной матрицы: применить линейное преобразование `e` раз за O(n³ log e).
/// Спасает, когда шагов «10^18», а состояние — линейная комбинация предыдущего.
pub fn mat_pow(mut a: Vec<Vec<i64>>, mut e: u64, m: i64) -> Vec<Vec<i64>> {
    assert!(
        m > 0,
        "mat_pow: модуль должен быть положительным, получено {m}"
    );
    let n = a.len();
    let mut result = vec![vec![0i64; n]; n];
    let one = 1i64.rem_euclid(m);
    for (i, row) in result.iter_mut().enumerate() {
        row[i] = one;
    }
    while e > 0 {
        if e & 1 == 1 {
            result = mat_mul(&result, &a, m);
        }
        a = mat_mul(&a, &a, m);
        e >>= 1;
    }
    result
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn base_conversion() {
        assert_eq!(to_digits(255, 2), vec![1; 8]);
        assert_eq!(to_digits(255, 16), vec![15, 15]);
        assert_eq!(to_digits(0, 10), vec![0]);
        assert_eq!(to_digits(-255, 16), vec![15, 15]);
        assert_eq!(
            to_digits(i64::MIN, 16),
            vec![8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(from_digits(&to_digits(12345, 7), 7), 12345);
    }

    #[test]
    fn matrix_power_counts_fibonacci() {
        // [[1,1],[1,0]]^k = [[F(k+1), F(k)], [F(k), F(k-1)]]
        let fib = vec![vec![1, 1], vec![1, 0]];
        assert_eq!(
            mat_pow(fib.clone(), 10, 1_000_000_007),
            vec![vec![89, 55], vec![55, 34]]
        );
        assert_eq!(
            mat_pow(fib.clone(), 0, 1_000_000_007),
            vec![vec![1, 0], vec![0, 1]]
        );
        assert_eq!(mat_pow(fib, 0, 1), vec![vec![0, 0], vec![0, 0]]);
        let big = vec![vec![3_000_000_000_000_000_000i64; 20]; 20];
        let prod = mat_mul(&big, &big, 1_000_000_007);
        assert_eq!(prod.len(), 20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gcd_lcm() {
        assert_eq!(gcd(12, 18), 6);
        assert_eq!(gcd(-4, 6), 2);
        assert_eq!(gcd(i64::MIN, -1), 1);
        assert_eq!(lcm(4, 6), 12);
        assert_eq!(lcm_all(&[2, 3, 4]), 12);
        assert_eq!(lcm_all(&[]), 1);
        assert_eq!(lcm(-4, 6), 12);
        assert!(std::panic::catch_unwind(|| lcm(i64::MIN, 1)).is_err());
    }

    #[test]
    fn modular_power_and_inverse() {
        assert_eq!(mod_pow(2, 10, 1000), 24);
        assert_eq!(mod_pow(7, 0, 13), 1);
        assert_eq!(mod_pow(7, 0, 1), 0);
        assert_eq!(mod_pow(-2, 3, 5), 2);
        assert_eq!(mod_inverse(3, 11), Some(4));
        assert_eq!(mod_inverse(4, 8), None);
    }

    #[test]
    fn chinese_remainders() {
        assert_eq!(crt(2, 3, 3, 5), Some((8, 15)));
        assert_eq!(crt(1, 4, 2, 6), None);
        assert_eq!(crt(0, 4, 2, 6), Some((8, 12)));
        // соединяем три сравнения: x ≡ 2 (mod 3), x ≡ 3 (mod 5), x ≡ 2 (mod 7) → x ≡ 23 (mod 105)
        let (r, m) = crt(crt(2, 3, 3, 5).unwrap().0, 15, 2, 7).unwrap();
        assert_eq!((r, m), (23, 105));
        assert_eq!(crt(1, 0, 2, 3), None);
        assert_eq!(crt(1, i64::MAX, 2, i64::MAX - 1), None);
        let (r, m) = crt(1_000_000_000, 1_000_000_007, 999_999_999, 1_000_000_009).unwrap();
        assert_eq!(m, 1_000_000_007i64 * 1_000_000_009i64);
        assert_eq!(r.rem_euclid(1_000_000_007), 1_000_000_000);
        assert_eq!(r.rem_euclid(1_000_000_009), 999_999_999);
    }

    #[test]
    fn extrapolates_polynomials() {
        let triangular = [0, 1, 3, 6, 10];
        assert_eq!(extrapolate(&triangular, 5), 15);
        assert_eq!(extrapolate(&triangular, -1), 0);
        assert_eq!(extrapolate(&[1, 3, 5], 10), 21);
        assert_eq!(extrapolate(&[7, 7, 7], 100), 7);
        assert_eq!(
            extrapolate(&[0, i64::MAX / 2, -(i64::MAX / 2)], 2),
            -(i64::MAX / 2)
        );
        assert!(
            std::panic::catch_unwind(|| extrapolate(&[0, i64::MAX / 2, -(i64::MAX / 2)], 3))
                .is_err()
        );
        assert!(
            std::panic::catch_unwind(|| {
                extrapolate(&[0, 1_000_000_000, 2_000_000_000], 10_000_000_000)
            })
            .is_err()
        );
    }

    #[test]
    fn solves_linear_system() {
        assert_eq!(
            solve_linear(&[vec![1e-200, 0.0], vec![1e200, 2e200]], &[1e-200, 3e200]),
            Some(vec![1.0, 1.0])
        );
        let a = vec![vec![2.0, 1.0], vec![1.0, -1.0]];
        let x = solve_linear(&a, &[5.0, 0.0]).unwrap();
        assert!((x[0] - 5.0 / 3.0).abs() < 1e-9 && (x[1] - 5.0 / 3.0).abs() < 1e-9);
        assert!(solve_linear(&[vec![1.0, 2.0], vec![2.0, 4.0]], &[1.0, 2.0]).is_none());
        assert!(solve_linear(&[vec![f64::NAN, 1.0], vec![0.0, 1.0]], &[1.0, 1.0]).is_none());
        assert!(solve_linear(&[vec![1.0, 0.0], vec![0.0, 1.0]], &[f64::INFINITY, 1.0]).is_none());
    }

    #[test]
    fn sqrt_digits_median() {
        assert_eq!(integer_sqrt(17), 4);
        assert_eq!(integer_sqrt(16), 4);
        assert_eq!(integer_sqrt(0), 0);
        assert_eq!(integer_sqrt(i64::MAX), 3_037_000_499);
        assert!(std::panic::catch_unwind(|| integer_sqrt(-1)).is_err());
        assert_eq!(digits(120), vec![1, 2, 0]);
        assert_eq!(digits(0), vec![0]);
        assert_eq!(digit_sum(-1234), 10);
        assert_eq!(
            digits(i64::MIN),
            vec![9, 2, 2, 3, 3, 7, 2, 0, 3, 6, 8, 5, 4, 7, 7, 5, 8, 0, 8]
        );
        assert_eq!(median(&mut [16, 1, 2, 14]), 14);
    }

    #[test]
    fn geometry() {
        let mut square = [(0, 0), (2, 0), (2, 2), (0, 2)];
        for _ in 0..2 {
            let area2 = shoelace_area2(&square);
            assert_eq!(shoelace_area(&square), LatticeArea::from(4));
            assert_eq!(pick_interior(shoelace_area(&square), 8), 1);
            assert_eq!(area2, 8);
            assert_eq!(pick_interior_from_area2(area2, 8), 1);
            square.reverse();
        }
        let triangle = [(0, 0), (1, 0), (0, 1)];
        let area2 = shoelace_area2(&triangle);
        let half = shoelace_area(&triangle);
        assert_eq!(
            half,
            LatticeArea {
                whole: 0,
                half: true
            }
        );
        assert_eq!(pick_interior(half, 3), 0);
        assert_eq!(pick_interior(4, 8), 1);
        assert_eq!(area2, 1);
        assert_eq!(pick_interior_from_area2(area2, 3), 0);
        let triangle = [(0, 0), (3, 0), (0, 3)];
        assert_eq!(pick_interior_from_area2(shoelace_area2(&triangle), 9), 1);
    }
}

#[test]
fn lcm_list_sign_and_zero() {
    assert_eq!(lcm_all(&[-3]), 3);
    assert_eq!(lcm_all(&[]), 1);
    assert_eq!(lcm_all(&[i64::MAX, 2, 0]), 0);
}
