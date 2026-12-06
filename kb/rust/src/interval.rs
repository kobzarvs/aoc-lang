//! Интервалы `[lo, hi)` (полуоткрытые): слияние, вычитание, покрытие.
//!
//! Полуоткрытые интервалы удобнее замкнутых: стык `..5)` и `[5..` не требует `+1`/`-1`,
//! а длина равна `hi - lo`.

/// Полуоткрытый интервал `[lo, hi)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub fn new(lo: i64, hi: i64) -> Self {
        Self { lo, hi }
    }

    pub fn len(&self) -> i64 {
        let diff = i128::from(self.hi) - i128::from(self.lo);
        if diff <= 0 {
            0
        } else {
            i64::try_from(diff).expect("Interval::len: длина не помещается в i64")
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hi <= self.lo
    }
}

/// Слияние пересекающихся и соприкасающихся интервалов; результат отсортирован.
pub fn merge(mut ivs: Vec<Interval>) -> Vec<Interval> {
    ivs.retain(|iv| !iv.is_empty());
    ivs.sort_by_key(|i| (i.lo, i.hi));
    let mut out: Vec<Interval> = Vec::new();
    for iv in ivs {
        match out.last_mut() {
            Some(last) if iv.lo <= last.hi => last.hi = last.hi.max(iv.hi),
            _ => out.push(iv),
        }
    }
    out
}

/// Вычитание `b` из `a`: от нуля до двух кусков.
pub fn subtract(a: Interval, b: Interval) -> Vec<Interval> {
    if a.is_empty() {
        return Vec::new();
    }
    if b.is_empty() || b.hi <= a.lo || b.lo >= a.hi {
        return vec![a];
    }
    let mut out = Vec::new();
    if a.lo < b.lo {
        out.push(Interval::new(a.lo, b.lo));
    }
    if b.hi < a.hi {
        out.push(Interval::new(b.hi, a.hi));
    }
    out
}

/// Вычитание набора интервалов из набора интервалов (результат отсортирован, без пересечений).
pub fn subtract_all(from: &[Interval], what: &[Interval]) -> Vec<Interval> {
    let mut cur = merge(from.to_vec());
    for &b in what {
        cur = merge(cur.into_iter().flat_map(|a| subtract(a, b)).collect());
    }
    cur
}

/// Общая длина покрытия набором интервалов.
pub fn covered_len(ivs: &[Interval]) -> i64 {
    let mut total = 0i128;
    for iv in merge(ivs.to_vec()) {
        total += i128::from(iv.hi) - i128::from(iv.lo);
    }
    i64::try_from(total).expect("covered_len: суммарная длина не помещается в i64")
}

/// Максимальное число интервалов, покрывающих одну точку (сканирующая прямая).
pub fn max_overlap(ivs: &[Interval]) -> i64 {
    let mut events: Vec<(i64, i64)> = ivs
        .iter()
        .filter(|i| !i.is_empty())
        .flat_map(|i| [(i.lo, 1), (i.hi, -1)])
        .collect();
    events.sort(); // в одной точке сначала закрываются (−1), потом открываются (+1)
    let (mut cur, mut best) = (0, 0);
    for (_, d) in events {
        cur += d;
        best = best.max(cur);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iv(lo: i64, hi: i64) -> Interval {
        Interval::new(lo, hi)
    }

    #[test]
    fn merge_joins_touching() {
        assert_eq!(merge(vec![iv(5, 10), iv(0, 3), iv(3, 5)]), vec![iv(0, 10)]);
        assert_eq!(
            merge(vec![iv(0, 4), iv(4, 6), iv(8, 9)]),
            vec![iv(0, 6), iv(8, 9)]
        );
        assert_eq!(merge(vec![iv(0, 10), iv(2, 4)]), vec![iv(0, 10)]);
        assert_eq!(covered_len(&[iv(0, 10), iv(2, 4), iv(10, 12)]), 12);
    }

    #[test]
    fn subtract_cuts_hole() {
        assert_eq!(subtract(iv(0, 10), iv(3, 7)), vec![iv(0, 3), iv(7, 10)]);
        assert_eq!(subtract(iv(0, 10), iv(-5, 20)), vec![]);
        assert_eq!(subtract(iv(0, 10), iv(5, 20)), vec![iv(0, 5)]);
        assert_eq!(subtract(iv(0, 10), iv(-5, 5)), vec![iv(5, 10)]);
        assert_eq!(
            subtract_all(&[iv(0, 10)], &[iv(2, 3), iv(5, 7)]),
            vec![iv(0, 2), iv(3, 5), iv(7, 10)]
        );
    }

    #[test]
    fn overlap_counting() {
        assert_eq!(max_overlap(&[iv(0, 5), iv(3, 8), iv(7, 9)]), 2);
        assert_eq!(max_overlap(&[iv(0, 5), iv(5, 8)]), 1); // стык не считается наложением
        assert_eq!(max_overlap(&[]), 0);
    }

    #[test]
    fn empty_inverted_and_overflow_intervals() {
        assert_eq!(merge(vec![iv(5, 2), iv(3, 3), iv(1, 4)]), vec![iv(1, 4)]);
        assert_eq!(subtract(iv(0, 10), iv(7, 3)), vec![iv(0, 10)]);
        assert_eq!(subtract(iv(0, 10), iv(5, 5)), vec![iv(0, 10)]);
        assert_eq!(subtract(iv(5, 2), iv(0, 10)), vec![]);
        assert_eq!(max_overlap(&[iv(7, 3), iv(2, 2), iv(0, 5)]), 1);
        assert_eq!(iv(i64::MAX, i64::MIN).len(), 0);
        assert!(std::panic::catch_unwind(|| iv(i64::MIN, i64::MAX).len()).is_err());
        assert!(std::panic::catch_unwind(|| covered_len(&[iv(i64::MIN, i64::MAX)])).is_err());
        assert!(std::panic::catch_unwind(|| covered_len(&[iv(0, i64::MAX), iv(-10, 0)])).is_err());
    }
}
