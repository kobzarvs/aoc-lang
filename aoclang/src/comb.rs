//! Комбинаторика: перестановки, сочетания, декартовы произведения, подмножества, факториал.

use crate::rt::fail;

/// Все перестановки элементов `xs` в лексикографическом порядке индексов; пустой список даёт `[[]]`.
pub fn permutations<T: Clone>(xs: &[T]) -> Vec<Vec<T>> {
    permutations_k_inner(xs, xs.len())
}

/// Все `k`-перестановки из `xs` в лексикографическом порядке индексов.
pub fn permutations_k<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_permutations_k(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_permutations_k<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k < 0 {
        return Err(format!("permutations: отрицательная длина {k}"));
    }
    let Ok(k) = usize::try_from(k) else {
        return Ok(Vec::new());
    };
    if k > xs.len() {
        return Ok(Vec::new());
    }
    Ok(permutations_k_inner(xs, k))
}

fn permutations_k_inner<T: Clone>(xs: &[T], k: usize) -> Vec<Vec<T>> {
    if k == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    let mut used = vec![false; xs.len()];
    let mut current = Vec::with_capacity(k);
    fn go<T: Clone>(
        xs: &[T],
        k: usize,
        used: &mut [bool],
        current: &mut Vec<T>,
        out: &mut Vec<Vec<T>>,
    ) {
        if current.len() == k {
            out.push(current.clone());
            return;
        }
        for i in 0..xs.len() {
            if !used[i] {
                used[i] = true;
                current.push(xs[i].clone());
                go(xs, k, used, current, out);
                current.pop();
                used[i] = false;
            }
        }
    }
    go(xs, k, &mut used, &mut current, &mut out);
    out
}

/// Все `k`-элементные сочетания из `xs` (порядок элементов сохраняется).
pub fn combinations<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_combinations(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_combinations<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k < 0 {
        return Err(format!("combinations: отрицательная длина {k}"));
    }
    let Ok(k) = usize::try_from(k) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    push_combinations(xs, k, &mut out);
    Ok(out)
}

fn push_combinations<T: Clone>(xs: &[T], k: usize, out: &mut Vec<Vec<T>>) {
    let n = xs.len();
    if k > n {
        return;
    }
    if k == 0 {
        out.push(Vec::new());
        return;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        out.push(idx.iter().map(|&i| xs[i].clone()).collect());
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
}

/// Все `k`-элементные сочетания с повторениями из `xs` в лексикографическом порядке индексов.
pub fn comb_rep<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_comb_rep(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_comb_rep<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k < 0 {
        return Err(format!("comb_rep: отрицательная длина {k}"));
    }
    if k == 0 {
        return Ok(vec![Vec::new()]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k = usize::try_from(k).map_err(|_| format!("comb_rep: слишком большая длина {k}"))?;
    let n = xs.len();
    let mut out = Vec::new();
    let mut idx = vec![0usize; k];
    loop {
        out.push(idx.iter().map(|&i| xs[i].clone()).collect());
        let mut pos = k;
        while pos > 0 && idx[pos - 1] == n - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        let next = idx[pos - 1] + 1;
        for slot in &mut idx[(pos - 1)..k] {
            *slot = next;
        }
    }
    Ok(out)
}

/// Декартово произведение двух списков.
pub fn product2<A: Clone, B: Clone>(a: &[A], b: &[B]) -> Vec<(A, B)> {
    let mut out = Vec::with_capacity(a.len().saturating_mul(b.len()));
    for x in a {
        for y in b {
            out.push((x.clone(), y.clone()));
        }
    }
    out
}

/// Декартово произведение трёх списков.
pub fn product3<A: Clone, B: Clone, C: Clone>(a: &[A], b: &[B], c: &[C]) -> Vec<(A, B, C)> {
    let cap = a.len().saturating_mul(b.len()).saturating_mul(c.len());
    let mut out = Vec::with_capacity(cap);
    for x in a {
        for y in b {
            for z in c {
                out.push((x.clone(), y.clone(), z.clone()));
            }
        }
    }
    out
}

/// Декартова степень `xs^k`: все последовательности длины `k` из элементов `xs`.
pub fn choices<T: Clone>(xs: &[T], k: i64, line: u32) -> Vec<Vec<T>> {
    try_choices(xs, k).unwrap_or_else(|message| fail(line, message))
}

fn try_choices<T: Clone>(xs: &[T], k: i64) -> Result<Vec<Vec<T>>, String> {
    if k < 0 {
        return Err(format!("choices: отрицательная длина {k}"));
    }
    if k == 0 {
        return Ok(vec![Vec::new()]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k = usize::try_from(k).map_err(|_| format!("choices: слишком большая длина {k}"))?;
    let n = xs.len();
    let mut out = Vec::new();
    let mut idx = vec![0usize; k];
    loop {
        out.push(idx.iter().map(|&i| xs[i].clone()).collect());
        let mut pos = k;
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

/// Все подмножества `xs` (по возрастанию размера, с сохранением порядка элементов).
/// Ограничивает суммарный размер заголовков и ячеек результата до выделения памяти.
pub fn subsets<T: Clone>(xs: &[T], line: u32) -> Vec<Vec<T>> {
    try_subsets(xs).unwrap_or_else(|message| fail(line, message))
}

fn try_subsets<T: Clone>(xs: &[T]) -> Result<Vec<Vec<T>>, String> {
    // На каждом уровне по 2^(n-1) копий каждого элемента, всего 2^n векторов.
    const MAX_BYTES: usize = 64 * 1024 * 1024;
    let n = xs.len();
    let count = u32::try_from(n).ok().and_then(|bits| 1usize.checked_shl(bits));
    let bytes = count.and_then(|count| {
        let headers = count.checked_mul(size_of::<Vec<T>>())?;
        let elements = (count / 2).checked_mul(n)?.checked_mul(size_of::<T>())?;
        headers.checked_add(elements)
    });
    if bytes.is_none_or(|size| size > MAX_BYTES) {
        return Err(format!("subsets: слишком длинный список ({n}), результат превышает 64 МиБ"));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(count.expect("размер результата проверен"))
        .map_err(|_| "subsets: не удалось выделить память".to_string())?;
    for k in 0..=xs.len() {
        push_combinations(xs, k, &mut out);
    }
    Ok(out)
}

/// Все неупорядоченные пары `(xs[i], xs[j])` с `i < j`.
pub fn all_pairs<T: Clone>(xs: &[T]) -> Vec<(T, T)> {
    let n = xs.len();
    let mut out = Vec::with_capacity(n.saturating_mul(n.saturating_sub(1)) / 2);
    for i in 0..n {
        for j in (i + 1)..n {
            out.push((xs[i].clone(), xs[j].clone()));
        }
    }
    out
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Биномиальный коэффициент `C(n, k)`.
pub fn choose(n: i64, k: i64, line: u32) -> i64 {
    try_choose(n, k).unwrap_or_else(|message| fail(line, message))
}

fn try_choose(n: i64, k: i64) -> Result<i64, String> {
    if n < 0 {
        return Err(format!("choose: отрицательное n ({n})"));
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
        res = (res / g)
            .checked_mul(num / d)
            .ok_or_else(|| format!("choose({n}, {k}): переполнение i64"))?;
        if res > i64::MAX as u128 {
            return Err(format!("choose({n}, {k}): переполнение i64"));
        }
    }
    Ok(res as i64)
}

/// Факториал `n!`; `0! = 1`.
pub fn factorial(n: i64, line: u32) -> i64 {
    try_factorial(n).unwrap_or_else(|message| fail(line, message))
}

fn try_factorial(n: i64) -> Result<i64, String> {
    if n < 0 {
        return Err(format!("factorial: отрицательный аргумент {n}"));
    }
    let mut acc: i64 = 1;
    for i in 2..=n {
        acc = acc
            .checked_mul(i)
            .ok_or_else(|| format!("factorial({n}): переполнение i64"))?;
    }
    Ok(acc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permutations_lexicographic_and_k() {
        assert_eq!(permutations::<i64>(&[]), vec![Vec::<i64>::new()]);
        assert_eq!(permutations(&[42]), vec![vec![42]]);
        assert_eq!(
            permutations(&[1, 2, 3]),
            vec![
                vec![1, 2, 3],
                vec![1, 3, 2],
                vec![2, 1, 3],
                vec![2, 3, 1],
                vec![3, 1, 2],
                vec![3, 2, 1],
            ]
        );
        assert_eq!(
            permutations_k(&['a', 'b', 'c'], 2, 1),
            vec![
                vec!['a', 'b'],
                vec!['a', 'c'],
                vec!['b', 'a'],
                vec!['b', 'c'],
                vec!['c', 'a'],
                vec!['c', 'b'],
            ]
        );
        assert_eq!(permutations_k(&[1, 2], 0, 1), vec![Vec::<i64>::new()]);
        assert_eq!(permutations_k::<i64>(&[], 0, 1), vec![Vec::<i64>::new()]);
        assert!(permutations_k(&[1, 2], 3, 1).is_empty());
        assert!(try_permutations_k(&[1, 2], -1).is_err());
    }

    #[test]
    fn combinations_and_with_replacement() {
        assert_eq!(
            combinations(&[1, 2, 3, 4], 2, 1),
            vec![
                vec![1, 2],
                vec![1, 3],
                vec![1, 4],
                vec![2, 3],
                vec![2, 4],
                vec![3, 4],
            ]
        );
        assert_eq!(combinations(&[1, 2, 3], 0, 1), vec![Vec::<i64>::new()]);
        assert_eq!(combinations::<i64>(&[], 0, 1), vec![Vec::<i64>::new()]);
        assert!(combinations(&[1, 2], 5, 1).is_empty());
        assert!(try_combinations(&[1, 2], -2).is_err());

        assert_eq!(
            comb_rep(&[1, 2, 3], 2, 1),
            vec![
                vec![1, 1],
                vec![1, 2],
                vec![1, 3],
                vec![2, 2],
                vec![2, 3],
                vec![3, 3],
            ]
        );
        assert_eq!(comb_rep(&[1, 2], 0, 1), vec![Vec::<i64>::new()]);
        assert_eq!(comb_rep::<i64>(&[], 0, 1), vec![Vec::<i64>::new()]);
        assert!(comb_rep::<i64>(&[], 2, 1).is_empty());
        assert!(try_comb_rep(&[1], -1).is_err());
    }

    #[test]
    fn products_choices_subsets_and_pairs() {
        assert_eq!(
            product2(&[1, 2], &['a', 'b']),
            vec![(1, 'a'), (1, 'b'), (2, 'a'), (2, 'b')]
        );
        assert!(product2::<i64, char>(&[], &['a']).is_empty());

        assert_eq!(
            product3(&[1, 2], &['x'], &[true, false]),
            vec![
                (1, 'x', true),
                (1, 'x', false),
                (2, 'x', true),
                (2, 'x', false)
            ]
        );
        assert!(product3::<i64, i64, i64>(&[1], &[], &[2]).is_empty());

        assert_eq!(
            choices(&[0, 1], 3, 1),
            vec![
                vec![0, 0, 0],
                vec![0, 0, 1],
                vec![0, 1, 0],
                vec![0, 1, 1],
                vec![1, 0, 0],
                vec![1, 0, 1],
                vec![1, 1, 0],
                vec![1, 1, 1],
            ]
        );
        assert_eq!(choices(&[1, 2], 0, 1), vec![Vec::<i64>::new()]);
        assert_eq!(choices::<i64>(&[], 0, 1), vec![Vec::<i64>::new()]);
        assert!(choices::<i64>(&[], 3, 1).is_empty());
        assert!(try_choices(&[1, 2], -1).is_err());

        assert_eq!(subsets::<i64>(&[], 1), vec![Vec::<i64>::new()]);
        assert_eq!(
            subsets(&[1, 2, 3], 1),
            vec![
                vec![],
                vec![1],
                vec![2],
                vec![3],
                vec![1, 2],
                vec![1, 3],
                vec![2, 3],
                vec![1, 2, 3],
            ]
        );
        assert!(try_subsets(&[0i64; 30]).is_err());

        assert_eq!(
            all_pairs(&[10, 20, 30, 40]),
            vec![(10, 20), (10, 30), (10, 40), (20, 30), (20, 40), (30, 40)]
        );
        assert!(all_pairs(&[1]).is_empty());
        assert!(all_pairs::<i64>(&[]).is_empty());
    }

    #[test]
    fn binomial_and_factorial() {
        assert_eq!(choose(0, 0, 1), 1);
        assert_eq!(choose(5, 2, 1), 10);
        assert_eq!(choose(5, 0, 1), 1);
        assert_eq!(choose(5, 5, 1), 1);
        assert_eq!(choose(5, -1, 1), 0);
        assert_eq!(choose(5, 6, 1), 0);
        assert_eq!(choose(66, 33, 1), 7_219_428_434_016_265_740);
        assert_eq!(choose(i64::MAX, 1, 1), i64::MAX);
        assert_eq!(choose(i64::MAX, i64::MAX, 1), 1);
        assert_eq!(choose(i64::MAX, i64::MAX - 1, 1), i64::MAX);
        assert!(try_choose(-1, 0).is_err());
        assert!(try_choose(67, 33).is_err());
        assert!(try_choose(i64::MAX, 2).is_err());
        assert!(try_choose(1_000_000_000_000, 500_000_000_000).is_err());

        assert_eq!(factorial(0, 1), 1);
        assert_eq!(factorial(1, 1), 1);
        assert_eq!(factorial(5, 1), 120);
        assert_eq!(factorial(20, 1), 2_432_902_008_176_640_000);
        assert!(try_factorial(-1).is_err());
        assert!(try_factorial(21).is_err());
        assert!(try_factorial(i64::MAX).is_err());
    }
}
