//! Последовательности: частоты, группировка, префиксные суммы, окна, оптимумы.

use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Частоты элементов: «сколько раз встречается каждый».
pub fn count_by<T: Eq + Hash>(xs: &[T]) -> HashMap<&T, i64> {
    let mut m: HashMap<&T, i64> = HashMap::new();
    for x in xs {
        *m.entry(x).or_default() += 1;
    }
    m
}

/// Группировка элементов по ключу.
pub fn group_by<T, K, F>(xs: &[T], key: F) -> HashMap<K, Vec<&T>>
where
    K: Eq + Hash,
    F: Fn(&T) -> K,
{
    let mut m: HashMap<K, Vec<&T>> = HashMap::new();
    for x in xs {
        m.entry(key(x)).or_default().push(x);
    }
    m
}

/// Префиксные суммы: `p[k] = сумма xs[0..k]`. Сумма отрезка `[l, r)` равна `p[r] - p[l]`.
pub fn prefix_sums(xs: &[i64]) -> Vec<i64> {
    std::iter::once(0)
        .chain(xs.iter().scan(0, |acc, &x| {
            *acc += x;
            Some(*acc)
        }))
        .collect()
}

/// Элемент с наибольшим ключом; при равных ключах — первый встреченный
/// (в отличие от `Iterator::max_by_key`, который возвращает последний).
pub fn max_by_key<T: Clone, K: Ord, F: Fn(&T) -> K>(xs: &[T], key: F) -> Option<T> {
    let mut best: Option<(&T, K)> = None;
    for x in xs {
        let k = key(x);
        if best.as_ref().is_none_or(|(_, bk)| k > *bk) {
            best = Some((x, k));
        }
    }
    best.map(|(x, _)| x.clone())
}

/// Максимум в каждом окне длины `k` за O(n) (дек с убывающими значениями).
pub fn sliding_max(xs: &[i64], k: usize) -> Vec<i64> {
    if k == 0 {
        return Vec::new();
    }
    let mut dq: VecDeque<usize> = VecDeque::new();
    let mut out = Vec::new();
    for (i, &x) in xs.iter().enumerate() {
        while dq.back().is_some_and(|&j| xs[j] <= x) {
            dq.pop_back();
        }
        dq.push_back(i);
        if dq.front() == Some(&(i.wrapping_sub(k))) {
            dq.pop_front(); // индекс выпал из окна
        }
        if i + 1 >= k {
            out.push(xs[*dq.front().unwrap()]);
        }
    }
    out
}

/// Длина самого длинного отрезка без повторяющихся символов (два указателя + окно).
pub fn longest_unique_len(s: &[u8]) -> usize {
    let (mut left, mut best) = (0, 0);
    let mut in_window = [false; 256];
    for (right, &c) in s.iter().enumerate() {
        while in_window[c as usize] {
            in_window[s[left] as usize] = false;
            left += 1;
        }
        in_window[c as usize] = true;
        best = best.max(right - left + 1);
    }
    best
}

/// Пара элементов отсортированного массива с суммой `target` (индексы).
pub fn pair_with_sum(sorted: &[i64], target: i64) -> Option<(usize, usize)> {
    if sorted.is_empty() {
        return None;
    }
    let (mut l, mut r) = (0, sorted.len() - 1);
    while l < r {
        match (i128::from(sorted[l]) + i128::from(sorted[r])).cmp(&i128::from(target)) {
            Ordering::Less => l += 1,
            Ordering::Greater => r -= 1,
            Ordering::Equal => return Some((l, r)),
        }
    }
    None
}

/// Убирает подряд идущие дубликаты (для этого список должен быть отсортирован).
pub fn dedup_sorted<T: PartialEq + Clone>(xs: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in xs {
        if out.last() != Some(x) {
            out.push(x.clone());
        }
    }
    out
}

/// Сигнатура слова — его буквы в алфавитном порядке: у анаграмм сигнатуры совпадают.
pub fn signature(word: &str) -> String {
    let mut letters: Vec<char> = word.chars().collect();
    letters.sort_unstable();
    letters.into_iter().collect()
}

/// Взаимное уничтожение соседних пар «строчная — заглавная буква» одним проходом по стеку.
/// Каскадные отмены обрабатывать отдельно не нужно: стек «раскручивается» сам.
pub fn cancel_pairs(s: &str) -> String {
    let mut stack: Vec<char> = Vec::new();
    for c in s.chars() {
        match stack.last() {
            Some(&top) if top != c && top.eq_ignore_ascii_case(&c) => {
                stack.pop();
            }
            _ => stack.push(c),
        }
    }
    stack.into_iter().collect()
}

/// Двусвязный список на индексах: вставка, удаление и переход к соседу за O(1) —
/// без `Rc<RefCell<…>>`. Классика для «перемешать список по ключам» и игр по кругу.
/// Элементы списка — числа `0..n`; фиктивный узел замыкает список.
#[derive(Clone, Debug)]
pub struct IndexList {
    next: Vec<usize>,
    prev: Vec<usize>,
    linked: Vec<bool>,
    len: usize,
    circular: bool,
    head: Option<usize>,
}

impl IndexList {
    /// Линейный список из элементов `0..n` по порядку.
    pub fn from_len(n: usize) -> Self {
        let d = n; // индекс фиктивного узла
        let mut next = Vec::with_capacity(n + 1);
        let mut prev = Vec::with_capacity(n + 1);
        for i in 0..n {
            next.push(i + 1);
            prev.push(if i == 0 { d } else { i - 1 });
        }
        next.push(if n == 0 { d } else { 0 });
        prev.push(if n == 0 { d } else { n - 1 });
        Self {
            next,
            prev,
            linked: vec![true; n],
            len: n,
            circular: false,
            head: (n > 0).then_some(0),
        }
    }

    /// Кольцо из элементов `0..n`: после последнего идёт первый.
    pub fn ring(n: usize) -> Self {
        let mut list = Self::from_len(n);
        list.circular = true;
        if n > 0 {
            list.next[n - 1] = 0;
            list.prev[0] = n - 1;
        }
        list
    }

    fn dummy(&self) -> usize {
        self.next.len() - 1
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_linked(&self, item: usize) -> bool {
        self.linked[item]
    }

    /// Первый элемент или `None`.
    pub fn first(&self) -> Option<usize> {
        if self.circular {
            self.head
        } else {
            let d = self.dummy();
            (self.next[d] != d).then_some(self.next[d])
        }
    }

    /// Элемент после `item` (в кольце после последнего — первый).
    pub fn next_of(&self, item: usize) -> usize {
        self.next[item]
    }

    fn unlink(&mut self, item: usize) {
        let (p, n) = (self.prev[item], self.next[item]);
        self.next[p] = n;
        self.prev[n] = p;
        self.linked[item] = false;
        self.len -= 1;
        if self.circular && self.head == Some(item) {
            self.head = if self.len == 0 { None } else { Some(n) };
        }
    }

    fn link_after(&mut self, pos: usize, item: usize) {
        let n = self.next[pos];
        self.next[pos] = item;
        self.prev[item] = pos;
        self.next[item] = n;
        self.prev[n] = item;
        self.linked[item] = true;
        self.len += 1;
    }

    /// Исключить `item` из списка (сам элемент остаётся доступным для вставки).
    pub fn remove(&mut self, item: usize) {
        assert!(self.is_linked(item));
        self.unlink(item);
    }

    /// Вставить исключённый `item` сразу после `pos` (в кольце `pos == item` до удаления
    /// означает «не двигать»).
    pub fn insert_after(&mut self, pos: usize, item: usize) {
        assert!(!self.is_linked(item) && self.is_linked(pos));
        self.link_after(pos, item);
    }

    /// Переставить `item` сразу после `pos`; оба уже в списке.
    pub fn move_after(&mut self, item: usize, pos: usize) {
        assert!(self.is_linked(item) && self.is_linked(pos));
        if item == pos {
            return;
        }
        self.unlink(item);
        self.link_after(pos, item);
    }

    /// Обход от первого до последнего элемента.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        let d = self.dummy();
        let mut cur = if self.circular {
            self.head.unwrap_or(d)
        } else {
            self.next[d]
        };
        let mut left = self.len;
        std::iter::from_fn(move || {
            if left == 0 || cur == d {
                None
            } else {
                left -= 1;
                let item = cur;
                cur = self.next[cur];
                Some(item)
            }
        })
    }

    /// `count` шагов по кольцу, начиная с `start` (он включён).
    pub fn around(&self, start: usize, count: usize) -> impl Iterator<Item = usize> + '_ {
        assert!(
            self.circular,
            "around: поддерживается только для кольца IndexList::ring"
        );
        assert!(
            count == 0 || self.is_linked(start),
            "around: стартовый элемент не в списке"
        );
        let mut cur = Some(start);
        let mut left = count;
        std::iter::from_fn(move || {
            if left == 0 {
                return None;
            }
            left -= 1;
            let item = cur?;
            cur = Some(self.next[item]);
            Some(item)
        })
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn signatures_group_anagrams() {
        assert_eq!(signature("listen"), signature("silent"));
        assert_ne!(signature("abc"), signature("abd"));
        let groups = group_by(&["listen", "silent", "enlist", "abc"], |w| signature(w));
        assert_eq!(groups[&"eilnst".to_string()].len(), 3);
    }

    #[test]
    fn stack_cancels_cascades() {
        assert_eq!(cancel_pairs("dabAcCaCBAcCcaDA"), "dabCBAcaDA");
        assert_eq!(cancel_pairs("aA"), "");
        assert_eq!(cancel_pairs("abBA"), "");
        assert_eq!(cancel_pairs("abAb"), "abAb");
    }

    #[test]
    fn index_list_moves_and_removes() {
        let mut list = IndexList::from_len(4);
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        list.move_after(3, 0); // 0 3 1 2
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![0, 3, 1, 2]);
        list.remove(3); // 0 1 2
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![0, 1, 2]);
        assert!(!list.is_linked(3));
        list.insert_after(2, 3); // 0 1 2 3
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        assert_eq!(list.len(), 4);
        for i in 0..4 {
            list.remove(i);
        }
        assert!(list.is_empty());
        assert_eq!(list.first(), None);
        assert_eq!(IndexList::from_len(0).first(), None);
    }

    #[test]
    fn ring_wraps_around() {
        let mut cups = IndexList::ring(5);
        assert_eq!(cups.iter().collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
        assert_eq!(cups.first(), Some(0));
        assert_eq!(cups.around(2, 4).collect::<Vec<_>>(), vec![2, 3, 4, 0]);
        assert_eq!(cups.next_of(4), 0);
        cups.remove(4); // кольцо 0 1 2 3
        assert_eq!(cups.around(3, 3).collect::<Vec<_>>(), vec![3, 0, 1]);

        // #67: move_after(item, item) не разрушает список
        let mut l = IndexList::from_len(4);
        l.move_after(2, 2);
        assert_eq!(l.len(), 4);
        assert!(l.is_linked(2));
        assert_eq!(l.iter().collect::<Vec<_>>(), vec![0, 1, 2, 3]);

        // #68: ring remove(0), first(), iter(), пустое кольцо и запрет around() на линейном списке
        let mut r = IndexList::ring(3);
        r.remove(0);
        assert_eq!(r.first(), Some(1));
        assert_eq!(r.iter().collect::<Vec<_>>(), vec![1, 2]);
        r.remove(1);
        r.remove(2);
        assert_eq!(r.first(), None);
        assert_eq!(r.iter().collect::<Vec<_>>(), Vec::<usize>::new());
        assert_eq!(IndexList::ring(0).first(), None);
        assert_eq!(
            IndexList::ring(0).iter().collect::<Vec<_>>(),
            Vec::<usize>::new()
        );
        assert!(std::panic::catch_unwind(|| IndexList::from_len(2).around(0, 4).count()).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_groups() {
        assert_eq!(count_by(&[1, 1, 2])[&1], 2);
        assert_eq!(count_by(&[1, 1, 2])[&2], 1);
        let words = ["a", "bb", "c", "dd"];
        let g = group_by(&words, |w| w.len());
        assert_eq!(g[&1], vec![&"a", &"c"]);
        assert_eq!(g[&2], vec![&"bb", &"dd"]);
    }

    #[test]
    fn prefix_sums_range_query() {
        let p = prefix_sums(&[1, 2, 3, 4]);
        assert_eq!(p, vec![0, 1, 3, 6, 10]);
        assert_eq!(p[4] - p[1], 9); // сумма xs[1..4]
    }

    #[test]
    fn max_by_key_keeps_first() {
        assert_eq!(max_by_key(&["bb", "a", "cc"], |s| s.len()), Some("bb"));
        assert_eq!(max_by_key::<&str, usize, _>(&[], |s| s.len()), None);
    }

    #[test]
    fn sliding_window() {
        assert_eq!(
            sliding_max(&[1, 3, -1, -3, 5, 3, 6, 7], 3),
            vec![3, 3, 5, 5, 6, 7]
        );
        assert_eq!(sliding_max(&[4], 1), vec![4]);
        assert_eq!(sliding_max(&[1, 2, 3], 0), Vec::<i64>::new());
        assert_eq!(longest_unique_len(b"abcabcbb"), 3);
        assert_eq!(longest_unique_len(b"bbbbb"), 1);
        assert_eq!(longest_unique_len(b""), 0);
    }

    #[test]
    fn two_pointers_and_dedup() {
        assert_eq!(pair_with_sum(&[1, 2, 4, 7], 6), Some((1, 2)));
        assert_eq!(pair_with_sum(&[1, 2, 4], 10), None);
        assert_eq!(pair_with_sum(&[], 0), None);
        assert_eq!(pair_with_sum(&[i64::MAX, i64::MAX], 0), None);
        assert_eq!(pair_with_sum(&[i64::MIN, i64::MAX], -1), Some((0, 1)));
        assert_eq!(dedup_sorted(&[1, 1, 2, 2, 2, 3]), vec![1, 2, 3]);
    }

    #[test]
    fn set_dedup_is_a_oneliner() {
        // способ без кода: множество убирает дубликаты (порядок не сохраняется)
        let uniq: std::collections::HashSet<i64> = [3, 1, 3, 2].into_iter().collect();
        assert_eq!(uniq.len(), 3);
    }
}
