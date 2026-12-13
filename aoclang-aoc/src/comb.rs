//! Комбинаторика: перестановки, сочетания, декартовы произведения, подмножества, факториал.

use crate::rt::{
    MAX_NATIVE_ALLOC_BYTES, fail, max_single_alloc_bytes, try_check_alloc, try_vec_with_capacity,
};

fn comb_limit_error(op: &str) -> String {
    let limit = max_single_alloc_bytes();
    if limit == MAX_NATIVE_ALLOC_BYTES {
        format!("{op}: превышен лимит памяти (1 ГиБ)")
    } else {
        format!("{op}: превышен лимит памяти ({limit} байт)")
    }
}

fn try_check_comb_alloc<T>(
    card: Option<u128>,
    k: u128,
    extra_bytes: u128,
    op: &str,
) -> Result<usize, String> {
    let elem_size = (size_of::<T>().max(1)) as u128;
    let vec_hdr = size_of::<Vec<T>>() as u128;
    let total = card.and_then(|c| {
        let headers = c.checked_mul(vec_hdr)?;
        let elems = c.checked_mul(k)?.checked_mul(elem_size)?;
        headers.checked_add(elems)?.checked_add(extra_bytes)
    });
    let Some(bytes) = total else {
        return Err(comb_limit_error(op));
    };
    let _ = try_check_alloc::<u8>(bytes, 0, op)?;
    usize::try_from(card.unwrap_or(u128::MAX)).map_err(|_| comb_limit_error(op))
}

fn binom_u128(n: u128, k: u128) -> Option<u128> {
    if k > n {
        return Some(0);
    }
    let k_eff = k.min(n - k);
    let mut res = 1u128;
    for i in 1..=k_eff {
        let num = n - i + 1;
        let g = gcd_u128(res, i);
        let d = i / g;
        res = (res / g).checked_mul(num / d)?;
    }
    Some(res)
}

fn perm_count_u128(n: u128, k: u128) -> Option<u128> {
    if k > n {
        return Some(0);
    }
    let mut res = 1u128;
    for i in 0..k {
        res = res.checked_mul(n - i)?;
    }
    Some(res)
}

/// Все перестановки элементов `xs` в лексикографическом порядке индексов; пустой список даёт `[[]]`.
pub fn permutations<T: Clone>(xs: &[T]) -> Vec<Vec<T>> {
    permutations_at(xs, 0)
}

/// Все перестановки элементов `xs` с проверкой памяти и номером строки.
pub fn permutations_at<T: Clone>(xs: &[T], line: u32) -> Vec<Vec<T>> {
    try_permutations_k_usize(xs, xs.len()).unwrap_or_else(|message| fail(line, message))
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
    try_permutations_k_usize(xs, k)
}

fn try_permutations_k_usize<T: Clone>(xs: &[T], k: usize) -> Result<Vec<Vec<T>>, String> {
    if k == 0 {
        return Ok(vec![Vec::new()]);
    }
    let card = perm_count_u128(xs.len() as u128, k as u128);
    let cap = try_check_comb_alloc::<T>(card, k as u128, xs.len() as u128, "permutations")?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "permutations")?;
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
    Ok(out)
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
    if k > xs.len() {
        return Ok(Vec::new());
    }
    if k == 0 {
        return Ok(vec![Vec::new()]);
    }
    let card = binom_u128(xs.len() as u128, k as u128);
    let idx_bytes = (k as u128).saturating_mul(size_of::<usize>() as u128);
    let cap = try_check_comb_alloc::<T>(card, k as u128, idx_bytes, "combinations")?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "combinations")?;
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
    let k_u = k as u128;
    let n = xs.len();
    if n == 1 {
        let ku = try_check_alloc::<T>(k_u, size_of::<Vec<T>>() as u128, "comb_rep")?;
        let mut row = try_vec_with_capacity::<T>(ku, "comb_rep")?;
        row.resize_with(ku, || xs[0].clone());
        return Ok(vec![row]);
    }
    let card = (n as u128)
        .checked_add(k_u)
        .and_then(|s| s.checked_sub(1))
        .and_then(|top| binom_u128(top, k_u));
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let cap = try_check_comb_alloc::<T>(card, k_u, idx_bytes, "comb_rep")?;
    let ku = usize::try_from(k_u).map_err(|_| format!("comb_rep: слишком большая длина {k}"))?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "comb_rep")?;
    let mut idx = try_vec_with_capacity::<usize>(ku, "comb_rep")?;
    idx.resize(ku, 0);
    loop {
        out.push(idx.iter().map(|&i| xs[i].clone()).collect());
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

/// Декартово произведение двух списков.
pub fn product2<A: Clone, B: Clone>(a: &[A], b: &[B]) -> Vec<(A, B)> {
    product2_at(a, b, 0)
}

/// Декартово произведение двух списков с проверкой памяти и номером строки.
pub fn product2_at<A: Clone, B: Clone>(a: &[A], b: &[B], line: u32) -> Vec<(A, B)> {
    try_product2(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_product2<A: Clone, B: Clone>(a: &[A], b: &[B]) -> Result<Vec<(A, B)>, String> {
    let count = (a.len() as u128).saturating_mul(b.len() as u128);
    let cap = try_check_alloc::<(A, B)>(count, 0, "product")?;
    let mut out = try_vec_with_capacity::<(A, B)>(cap, "product")?;
    for x in a {
        for y in b {
            out.push((x.clone(), y.clone()));
        }
    }
    Ok(out)
}

/// Декартово произведение трёх списков.
pub fn product3<A: Clone, B: Clone, C: Clone>(a: &[A], b: &[B], c: &[C]) -> Vec<(A, B, C)> {
    product3_at(a, b, c, 0)
}

/// Декартово произведение трёх списков с проверкой памяти и номером строки.
pub fn product3_at<A: Clone, B: Clone, C: Clone>(
    a: &[A],
    b: &[B],
    c: &[C],
    line: u32,
) -> Vec<(A, B, C)> {
    try_product3(a, b, c).unwrap_or_else(|message| fail(line, message))
}

fn try_product3<A: Clone, B: Clone, C: Clone>(
    a: &[A],
    b: &[B],
    c: &[C],
) -> Result<Vec<(A, B, C)>, String> {
    let count = (a.len() as u128)
        .checked_mul(b.len() as u128)
        .and_then(|ab| ab.checked_mul(c.len() as u128))
        .unwrap_or(u128::MAX);
    let cap = try_check_alloc::<(A, B, C)>(count, 0, "product")?;
    let mut out = try_vec_with_capacity::<(A, B, C)>(cap, "product")?;
    for x in a {
        for y in b {
            for z in c {
                out.push((x.clone(), y.clone(), z.clone()));
            }
        }
    }
    Ok(out)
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
    let k_u = k as u128;
    let n = xs.len();
    if n == 1 {
        let ku = try_check_alloc::<T>(k_u, size_of::<Vec<T>>() as u128, "choices")?;
        let mut row = try_vec_with_capacity::<T>(ku, "choices")?;
        row.resize_with(ku, || xs[0].clone());
        return Ok(vec![row]);
    }
    let card = u32::try_from(k_u)
        .ok()
        .and_then(|exp| (n as u128).checked_pow(exp));
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let cap = try_check_comb_alloc::<T>(card, k_u, idx_bytes, "choices")?;
    let ku = usize::try_from(k_u).map_err(|_| format!("choices: слишком большая длина {k}"))?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "choices")?;
    let mut idx = try_vec_with_capacity::<usize>(ku, "choices")?;
    idx.resize(ku, 0);
    loop {
        out.push(idx.iter().map(|&i| xs[i].clone()).collect());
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

/// Все подмножества `xs` (по возрастанию размера, с сохранением порядка элементов).
/// Ограничивает суммарный размер заголовков и ячеек результата до выделения памяти.
pub fn subsets<T: Clone>(xs: &[T], line: u32) -> Vec<Vec<T>> {
    try_subsets(xs).unwrap_or_else(|message| fail(line, message))
}

fn try_subsets<T: Clone>(xs: &[T]) -> Result<Vec<Vec<T>>, String> {
    // На каждом уровне по 2^(n-1) копий каждого элемента, всего 2^n векторов.
    const MAX_BYTES: u128 = 64 * 1024 * 1024;
    let n = xs.len();
    let count = u32::try_from(n)
        .ok()
        .and_then(|bits| 1u128.checked_shl(bits));
    let bytes = count.and_then(|count| {
        let headers = count.checked_mul(size_of::<Vec<T>>() as u128)?;
        let elements = (count / 2)
            .checked_mul(n as u128)?
            .checked_mul(size_of::<T>() as u128)?;
        headers.checked_add(elements)
    });
    let limit = MAX_BYTES.min(max_single_alloc_bytes());
    if bytes.is_none_or(|size| size > limit || size > usize::MAX as u128) {
        if limit < MAX_BYTES {
            return Err(format!("subsets: превышен лимит памяти ({limit} байт)"));
        }
        return Err(format!(
            "subsets: слишком длинный список ({n}), результат превышает 64 МиБ"
        ));
    }
    let cap = usize::try_from(count.expect("размер результата проверен"))
        .map_err(|_| "subsets: превышен лимит памяти".to_string())?;
    let mut out = try_vec_with_capacity::<Vec<T>>(cap, "subsets")?;
    for k in 0..=xs.len() {
        push_combinations(xs, k, &mut out);
    }
    Ok(out)
}

/// Все неупорядоченные пары `(xs[i], xs[j])` с `i < j`.
pub fn all_pairs<T: Clone>(xs: &[T]) -> Vec<(T, T)> {
    all_pairs_at(xs, 0)
}

/// Все неупорядоченные пары `(xs[i], xs[j])` с `i < j`, проверкой памяти и номером строки.
pub fn all_pairs_at<T: Clone>(xs: &[T], line: u32) -> Vec<(T, T)> {
    try_all_pairs(xs).unwrap_or_else(|message| fail(line, message))
}

fn try_all_pairs<T: Clone>(xs: &[T]) -> Result<Vec<(T, T)>, String> {
    let n = xs.len();
    let count = (n as u128) * (n.saturating_sub(1) as u128) / 2;
    let cap = try_check_alloc::<(T, T)>(count, 0, "all_pairs")?;
    let mut out = try_vec_with_capacity::<(T, T)>(cap, "all_pairs")?;
    for i in 0..n {
        for j in (i + 1)..n {
            out.push((xs[i].clone(), xs[j].clone()));
        }
    }
    Ok(out)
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

    #[test]
    fn bulk_allocation_guards_reject_before_allocating() {
        assert_eq!(choices(&[42], 4, 1), vec![vec![42, 42, 42, 42]]);
        assert_eq!(comb_rep(&[42], 4, 1), vec![vec![42, 42, 42, 42]]);
        assert!(try_choices(&[1, 2], 100_000_000_000).is_err());
        assert!(try_choices(&[42], 100_000_000_000).is_err());
        assert!(try_comb_rep(&[1, 2], 100_000_000_000).is_err());
        assert!(try_comb_rep(&[42], 100_000_000_000).is_err());
        let forty: Vec<i64> = (0..40).collect();
        assert!(try_combinations(&forty, 20).is_err());
        let twenty: Vec<i64> = (0..20).collect();
        assert!(try_permutations_k(&twenty, twenty.len() as i64).is_err());
        assert!(try_permutations_k(&twenty, 15).is_err());
        let big: Vec<i64> = vec![0; 200_000];
        assert!(try_product2(&big, &big).is_err());
        let med: Vec<i64> = vec![0; 10_000];
        assert!(try_product3(&med, &med, &med).is_err());
        let pairs_big: Vec<i64> = vec![0; 300_000];
        let err = try_all_pairs(&pairs_big).expect_err("all_pairs должен проверять лимит памяти");
        assert_eq!(err, "all_pairs: превышен лимит памяти (1 ГиБ)");
    }
}
