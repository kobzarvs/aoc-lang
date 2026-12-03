//! Симуляция: поиск цикла и итерация до неподвижной точки.
//!
//! Классический поворот второй части: «повторите шаг 265016538374465 раз».
//! Состояние детерминированно повторяется, поэтому достаточно найти момент, когда
//! состояние уже встречалось, и перескочить к нужному индексу внутри цикла.

use std::collections::HashMap;
use std::hash::Hash;

/// Поиск цикла в последовательности состояний `s[i+1] = step(s[i])`.
/// Возвращает `(prefix, period)`: состояния с индексами `prefix..` повторяются с периодом `period`.
/// Память O(prefix + period) — для олимпиадных размеров этого достаточно.
pub fn find_cycle<T, F>(start: T, mut step: F) -> (i64, i64)
where
    T: Eq + Hash + Clone,
    F: FnMut(T) -> T,
{
    let mut seen: HashMap<T, i64> = HashMap::from([(start.clone(), 0)]);
    let mut cur = start;
    let mut i = 0;
    loop {
        cur = step(cur);
        i += 1;
        if let Some(&first) = seen.get(&cur) {
            return (first, i - first);
        }
        seen.insert(cur.clone(), i);
    }
}

/// Индекс состояния внутри цикла, соответствующий «огромному» шагу `n`:
/// состояние `n` равно состоянию `cycle_index(n)`, которое можно получить прямыми шагами от старта.
pub fn cycle_index(prefix: i64, period: i64, n: i64) -> i64 {
    if n < prefix {
        n
    } else {
        (n - prefix) % period + prefix
    }
}

/// Итерации `step`, пока состояние не перестанет меняться. Возвращает `(состояние, число шагов)`.
pub fn fixpoint<T, F>(start: T, mut step: F) -> (T, i64)
where
    T: Eq + Clone,
    F: FnMut(T) -> T,
{
    let mut cur = start;
    let mut n = 0;
    loop {
        let next = step(cur.clone());
        if next == cur {
            return (cur, n);
        }
        cur = next;
        n += 1;
    }
}

/// Один шаг «химической» эволюции в счётчиках пар: каждая пара `AB` с правилом `AB -> C`
/// превращается в пары `AC` и `CB`, остальные пары переходят как есть.
/// Сама строка никогда не строится, поэтому 40 шагов по строке длиной в триллионы символов
/// считаются мгновенно. Чтобы получить количество букв, сложите счётчики по одной букве пары.
pub fn step_pairs(pairs: &mut HashMap<(char, char), i64>, rules: &HashMap<(char, char), char>) {
    let mut next: HashMap<(char, char), i64> = HashMap::new();
    for (&(a, b), &n) in pairs.iter() {
        match rules.get(&(a, b)) {
            Some(&c) => {
                *next.entry((a, c)).or_default() += n;
                *next.entry((c, b)).or_default() += n;
            }
            None => *next.entry((a, b)).or_default() += n,
        }
    }
    *pairs = next;
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn pair_expansion() {
        let rules = HashMap::from([(('A', 'B'), 'C'), (('C', 'B'), 'D')]);
        let mut pairs = HashMap::from([(('A', 'B'), 1)]);
        step_pairs(&mut pairs, &rules); // ACCB
        assert_eq!(pairs[&('A', 'C')], 1);
        assert_eq!(pairs[&('C', 'B')], 1);
        assert_eq!(pairs.len(), 2);
        step_pairs(&mut pairs, &rules); // ACCDB: AC 1, CD 1, DB 1
        assert_eq!(pairs[&('A', 'C')], 1);
        assert_eq!(pairs[&('C', 'D')], 1);
        assert_eq!(pairs[&('D', 'B')], 1);
        assert_eq!(pairs.len(), 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_prefix_and_period() {
        // 0 -> 1 -> 2 -> 3 -> 4 -> 5 -> 3 -> 4 -> 5 -> ...
        let step = |x: i64| if x == 5 { 3 } else { x + 1 };
        let (prefix, period) = find_cycle(0, step);
        assert_eq!((prefix, period), (3, 3));
        assert_eq!(cycle_index(prefix, period, 10), 4); // s(10) = s(4)
        assert_eq!(cycle_index(prefix, period, 2), 2); // до входа в цикл
        assert_eq!(find_cycle(7, |x: i64| x), (0, 1)); // состояние не меняется
    }

    #[test]
    fn iterates_until_stable() {
        assert_eq!(fixpoint(100, |x: i64| x / 2), (0, 7));
        assert_eq!(fixpoint(5, |x: i64| x / 2), (0, 3));
        assert_eq!(fixpoint(0, |x: i64| x / 2), (0, 0)); // уже неподвижно
    }
}
