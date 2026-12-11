//! Обходы произвольных графов: вершины — любой тип-ключ, соседей возвращает стрелочная функция.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};
use std::hash::{Hash, Hasher};

use crate::rt::fail;

// =========================================================================
// Быстрый хэшер, SIMD-арена состояний и адаптивная bucket-очередь для поиска
// =========================================================================

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

struct FxHasher(u64);

impl FxHasher {
    #[inline(always)]
    fn new() -> Self {
        Self(0)
    }

    #[inline(always)]
    fn add_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(FX_K);
    }
}

impl Hasher for FxHasher {
    #[inline(always)]
    fn finish(&self) -> u64 {
        // Финализатор MurmurHash3 fmix64: обеспечивает лавинный эффект и в младших битах (индекс бакета),
        // и в старших 7 битах (SIMD-тег контрольного байта).
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let (head, rest) = bytes.split_at(8);
            self.add_u64(u64::from_ne_bytes(head.try_into().expect("8 байт")));
            bytes = rest;
        }
        if bytes.len() >= 4 {
            let (head, rest) = bytes.split_at(4);
            self.add_u64(u64::from(u32::from_ne_bytes(
                head.try_into().expect("4 байта"),
            )));
            bytes = rest;
        }
        if !bytes.is_empty() {
            let mut tail = 0u64;
            for &b in bytes {
                tail = (tail << 8) | u64::from(b);
            }
            self.add_u64(tail);
        }
    }

    #[inline(always)]
    fn write_u8(&mut self, i: u8) {
        self.add_u64(u64::from(i));
    }

    #[inline(always)]
    fn write_u16(&mut self, i: u16) {
        self.add_u64(u64::from(i));
    }

    #[inline(always)]
    fn write_u32(&mut self, i: u32) {
        self.add_u64(u64::from(i));
    }

    #[inline(always)]
    fn write_u64(&mut self, i: u64) {
        self.add_u64(i);
    }

    #[inline(always)]
    fn write_u128(&mut self, i: u128) {
        self.add_u64(i as u64);
        self.add_u64((i >> 64) as u64);
    }

    #[inline(always)]
    fn write_usize(&mut self, i: usize) {
        self.add_u64(i as u64);
    }

    #[inline(always)]
    fn write_i64(&mut self, i: i64) {
        self.add_u64(i as u64);
    }

    #[inline(always)]
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i as u128);
    }
}

#[inline(always)]
fn fx_hash<T: Hash>(value: &T) -> u64 {
    let mut h = FxHasher::new();
    value.hash(&mut h);
    h.finish()
}

const CTRL_EMPTY: u8 = 0x80;
const GROUP_WIDTH: usize = 16;

/// Сравнивает 16 контрольных байт с `needle` за одну SIMD-операцию (NEON на Apple Silicon/ARM64,
/// SSE2 на x86_64) и возвращает 16-битную маску совпадений.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn match_group_16(group: &[u8], needle: u8) -> u16 {
    debug_assert!(group.len() >= GROUP_WIDTH);
    use std::arch::aarch64::{
        vaddv_u8, vandq_u8, vceqq_u8, vdupq_n_u8, vget_high_u8, vget_low_u8, vld1q_u8,
    };
    const WEIGHTS: [u8; 16] = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];
    // SAFETY: `group` имеет длину не менее 16 (проверяется debug_assert и инвариантом ctrl.len() == cap + 16);
    // `WEIGHTS` — статический массив из 16 байт. NEON обязателен на aarch64.
    unsafe {
        let ctrl = vld1q_u8(group.as_ptr());
        let cmp = vceqq_u8(ctrl, vdupq_n_u8(needle));
        let masked = vandq_u8(cmp, vld1q_u8(WEIGHTS.as_ptr()));
        let lo = u16::from(vaddv_u8(vget_low_u8(masked)));
        let hi = u16::from(vaddv_u8(vget_high_u8(masked)));
        lo | (hi << 8)
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn match_group_16(group: &[u8], needle: u8) -> u16 {
    debug_assert!(group.len() >= GROUP_WIDTH);
    use std::arch::x86_64::{_mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8};
    // SAFETY: `group` имеет длину не менее 16; SSE2 обязателен на x86_64.
    unsafe {
        let ctrl = _mm_loadu_si128(group.as_ptr().cast());
        let cmp = _mm_cmpeq_epi8(ctrl, _mm_set1_epi8(needle as i8));
        _mm_movemask_epi8(cmp) as u16
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
#[inline(always)]
fn match_group_16(group: &[u8], needle: u8) -> u16 {
    let mut mask = 0u16;
    for (i, &b) in group[..GROUP_WIDTH].iter().enumerate() {
        if b == needle {
            mask |= 1u16 << i;
        }
    }
    mask
}

/// Арена уникальных вершин с SwissTable-подобным SIMD-пробированием (без дублирования `T`).
/// Каждая вершина хранится ровно один раз в `states` и адресуется компактным `id: u32`.
struct StateArena<T> {
    states: Vec<T>,
    ctrl: Vec<u8>,
    slots: Vec<u32>,
    cap: usize,
}

impl<T: Eq + Hash> StateArena<T> {
    fn new() -> Self {
        let cap = GROUP_WIDTH;
        Self {
            states: Vec::with_capacity(cap),
            ctrl: vec![CTRL_EMPTY; cap + GROUP_WIDTH],
            slots: vec![0; cap],
            cap,
        }
    }

    #[inline(always)]
    fn set_ctrl(&mut self, slot: usize, tag: u8) {
        self.ctrl[slot] = tag;
        if slot < GROUP_WIDTH {
            self.ctrl[self.cap + slot] = tag;
        }
    }

    #[cold]
    fn grow(&mut self) {
        let new_cap = self.cap * 2;
        let new_mask = new_cap - 1;
        let mut new_ctrl = vec![CTRL_EMPTY; new_cap + GROUP_WIDTH];
        let mut new_slots = vec![0u32; new_cap];

        for (id, state) in self.states.iter().enumerate() {
            let hash = fx_hash(state);
            let tag = (hash >> 57) as u8;
            let mut pos = (hash as usize) & new_mask;
            let mut step = GROUP_WIDTH;
            loop {
                let empty_mask = match_group_16(&new_ctrl[pos..pos + GROUP_WIDTH], CTRL_EMPTY);
                if empty_mask != 0 {
                    let slot = (pos + empty_mask.trailing_zeros() as usize) & new_mask;
                    new_ctrl[slot] = tag;
                    if slot < GROUP_WIDTH {
                        new_ctrl[new_cap + slot] = tag;
                    }
                    new_slots[slot] = id as u32;
                    break;
                }
                pos = (pos + step) & new_mask;
                step += GROUP_WIDTH;
            }
        }

        self.ctrl = new_ctrl;
        self.slots = new_slots;
        self.cap = new_cap;
    }

    /// Возвращает `(id, inserted)`: если `state` уже есть в арене, `inserted == false`.
    #[inline]
    fn get_or_insert(&mut self, state: T) -> (u32, bool) {
        if self.states.len() * 8 >= self.cap * 7 {
            self.grow();
        }
        let hash = fx_hash(&state);
        let tag = (hash >> 57) as u8;
        let mask = self.cap - 1;
        let mut pos = (hash as usize) & mask;
        let mut step = GROUP_WIDTH;
        loop {
            let group = &self.ctrl[pos..pos + GROUP_WIDTH];
            let mut eq_mask = match_group_16(group, tag);
            while eq_mask != 0 {
                let off = eq_mask.trailing_zeros() as usize;
                let slot = (pos + off) & mask;
                let id = self.slots[slot];
                if self.states[id as usize] == state {
                    return (id, false);
                }
                eq_mask &= eq_mask - 1;
            }
            let empty_mask = match_group_16(group, CTRL_EMPTY);
            if empty_mask != 0 {
                let slot = (pos + empty_mask.trailing_zeros() as usize) & mask;
                let id = u32::try_from(self.states.len())
                    .ok()
                    .filter(|&id| id < u32::MAX)
                    .expect("превышено максимальное число состояний (2^32 - 1)");
                self.states.push(state);
                self.set_ctrl(slot, tag);
                self.slots[slot] = id;
                return (id, true);
            }
            pos = (pos + step) & mask;
            step += GROUP_WIDTH;
        }
    }

    #[inline(always)]
    fn get(&self, id: u32) -> &T {
        &self.states[id as usize]
    }

    fn reconstruct_path(&self, parent: &[u32], mut cur: u32) -> Vec<T>
    where
        T: Clone,
    {
        let mut route = Vec::new();
        while cur != u32::MAX {
            route.push(self.states[cur as usize].clone());
            cur = parent[cur as usize];
        }
        route.reverse();
        route
    }
}

const BUCKET_LIMIT: usize = 65_536;

/// Быстрая адаптивная приоритетная очередь для cost-only поиска (`*_cost_each`, `astar_unit_each`),
/// где порядок раскрытия вершин с равным `f` не влияет на итоговую минимальную стоимость:
/// - При небольших целых оценках `0 <= f < 65_536` и `0 <= g <= u32::MAX` работает как
///   bucket-очередь (O(1) push/pop с 64-битной битовой маской непустых корзин и LIFO-выборкой).
/// - При больших оценках (`f >= 65_536` и т. п.) автоматически переключается на `BinaryHeap`
///   с порядком `(min f, max g, min id)`.
enum AdaptiveOpenQueue {
    Buckets {
        buckets: Vec<Vec<(u32, u32)>>,
        non_empty: Vec<u64>,
        min_f: usize,
    },
    Heap(BinaryHeap<(Reverse<i128>, i128, Reverse<u32>)>),
}

impl AdaptiveOpenQueue {
    fn new() -> Self {
        Self::Buckets {
            buckets: Vec::new(),
            non_empty: Vec::new(),
            min_f: usize::MAX,
        }
    }

    #[cold]
    fn switch_to_heap(&mut self, extra: (i128, i128, u32)) {
        let mut heap = BinaryHeap::new();
        if let Self::Buckets {
            buckets, non_empty, ..
        } = self
        {
            for (w, &bits_init) in non_empty.iter().enumerate() {
                let mut bits = bits_init;
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    let fi = (w << 6) + b;
                    let f = fi as i128;
                    for (g, id) in buckets[fi].drain(..) {
                        heap.push((Reverse(f), i128::from(g), Reverse(id)));
                    }
                    bits &= bits - 1;
                }
            }
        }
        heap.push((Reverse(extra.0), extra.1, Reverse(extra.2)));
        *self = Self::Heap(heap);
    }

    #[inline]
    fn push(&mut self, f: i128, g: i128, id: u32) {
        match self {
            Self::Buckets {
                buckets,
                non_empty,
                min_f,
            } => {
                if f >= 0
                    && g >= 0
                    && (f as u128) < BUCKET_LIMIT as u128
                    && (g as u128) <= u128::from(u32::MAX)
                {
                    let fi = f as usize;
                    if fi >= buckets.len() {
                        let new_len = (fi + 1).next_power_of_two().min(BUCKET_LIMIT);
                        buckets.resize_with(new_len, Vec::new);
                        let words = new_len.div_ceil(64);
                        if non_empty.len() < words {
                            non_empty.resize(words, 0);
                        }
                    }
                    buckets[fi].push((g as u32, id));
                    non_empty[fi >> 6] |= 1u64 << (fi & 63);
                    if fi < *min_f {
                        *min_f = fi;
                    }
                } else {
                    self.switch_to_heap((f, g, id));
                }
            }
            Self::Heap(heap) => {
                heap.push((Reverse(f), g, Reverse(id)));
            }
        }
    }

    #[inline]
    fn pop(&mut self) -> Option<(i128, u32)> {
        match self {
            Self::Buckets {
                buckets,
                non_empty,
                min_f,
            } => {
                if *min_f == usize::MAX {
                    return None;
                }
                let mut w = *min_f >> 6;
                let mut bit_off = *min_f & 63;
                while w < non_empty.len() {
                    let word = non_empty[w] >> bit_off;
                    if word != 0 {
                        let fi = (w << 6) + bit_off + word.trailing_zeros() as usize;
                        *min_f = fi;
                        let (g, id) = buckets[fi].pop().expect("корзина непуста");
                        if buckets[fi].is_empty() {
                            non_empty[w] &= !(1u64 << (fi & 63));
                        }
                        return Some((i128::from(g), id));
                    }
                    w += 1;
                    bit_off = 0;
                }
                *min_f = usize::MAX;
                None
            }
            Self::Heap(heap) => heap.pop().map(|(_, g, Reverse(id))| (g, id)),
        }
    }
}

/// Детерминированная адаптивная приоритетная очередь для path-returning поиска
/// (`dijkstra_path`, `dijkstra_path_each`, `astar`, `astar_each`):
/// - При `0 <= f < 65_536` и `0 <= g <= u32::MAX` использует корзины с `BinaryHeap<(u32, Reverse<u32>)>`,
///   извлекая элементы строго в порядке `(min f, max g, min id)`.
/// - При выходе за диапазон корзин переключается на общий `BinaryHeap<(Reverse<i128>, i128, Reverse<u32>)>`
///   с абсолютно тем же порядком `(min f, max g, min id)` до, во время и после перехода.
enum OrderedOpenQueue {
    Buckets {
        buckets: Vec<BinaryHeap<(u32, Reverse<u32>)>>,
        non_empty: Vec<u64>,
        min_f: usize,
    },
    Heap(BinaryHeap<(Reverse<i128>, i128, Reverse<u32>)>),
}

impl OrderedOpenQueue {
    fn new() -> Self {
        Self::Buckets {
            buckets: Vec::new(),
            non_empty: Vec::new(),
            min_f: usize::MAX,
        }
    }

    #[cold]
    fn switch_to_heap(&mut self, extra: (i128, i128, u32)) {
        let mut heap = BinaryHeap::new();
        if let Self::Buckets {
            buckets, non_empty, ..
        } = self
        {
            for (w, &bits_init) in non_empty.iter().enumerate() {
                let mut bits = bits_init;
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    let fi = (w << 6) + b;
                    let f = fi as i128;
                    for (g, Reverse(id)) in buckets[fi].drain() {
                        heap.push((Reverse(f), i128::from(g), Reverse(id)));
                    }
                    bits &= bits - 1;
                }
            }
        }
        heap.push((Reverse(extra.0), extra.1, Reverse(extra.2)));
        *self = Self::Heap(heap);
    }

    #[inline]
    fn push(&mut self, f: i128, g: i128, id: u32) {
        match self {
            Self::Buckets {
                buckets,
                non_empty,
                min_f,
            } => {
                if f >= 0
                    && g >= 0
                    && (f as u128) < BUCKET_LIMIT as u128
                    && (g as u128) <= u128::from(u32::MAX)
                {
                    let fi = f as usize;
                    if fi >= buckets.len() {
                        let new_len = (fi + 1).next_power_of_two().min(BUCKET_LIMIT);
                        buckets.resize_with(new_len, BinaryHeap::new);
                        let words = new_len.div_ceil(64);
                        if non_empty.len() < words {
                            non_empty.resize(words, 0);
                        }
                    }
                    buckets[fi].push((g as u32, Reverse(id)));
                    non_empty[fi >> 6] |= 1u64 << (fi & 63);
                    if fi < *min_f {
                        *min_f = fi;
                    }
                } else {
                    self.switch_to_heap((f, g, id));
                }
            }
            Self::Heap(heap) => {
                heap.push((Reverse(f), g, Reverse(id)));
            }
        }
    }

    #[inline]
    fn pop(&mut self) -> Option<(i128, u32)> {
        match self {
            Self::Buckets {
                buckets,
                non_empty,
                min_f,
            } => {
                if *min_f == usize::MAX {
                    return None;
                }
                let mut w = *min_f >> 6;
                let mut bit_off = *min_f & 63;
                while w < non_empty.len() {
                    let word = non_empty[w] >> bit_off;
                    if word != 0 {
                        let fi = (w << 6) + bit_off + word.trailing_zeros() as usize;
                        *min_f = fi;
                        let (g, Reverse(id)) = buckets[fi].pop().expect("корзина непуста");
                        if buckets[fi].is_empty() {
                            non_empty[w] &= !(1u64 << (fi & 63));
                        }
                        return Some((i128::from(g), id));
                    }
                    w += 1;
                    bit_off = 0;
                }
                *min_f = usize::MAX;
                None
            }
            Self::Heap(heap) => heap.pop().map(|(_, g, Reverse(id))| (g, id)),
        }
    }
}

/// Расстояния от старта (в шагах) до каждой достижимой вершины.
pub fn bfs<T: Ord + Clone>(start: T, mut neighbors: impl FnMut(&T) -> Vec<T>) -> BTreeMap<T, i64> {
    let mut dist = BTreeMap::from([(start.clone(), 0)]);
    let mut queue = VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        let d = dist[&v];
        for w in neighbors(&v) {
            if !dist.contains_key(&w) {
                dist.insert(w.clone(), d + 1);
                queue.push_back(w);
            }
        }
    }
    dist
}

/// Вершины в порядке обхода в глубину.
pub fn dfs<T: Ord + Clone>(start: T, mut neighbors: impl FnMut(&T) -> Vec<T>) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![start];
    let mut out = Vec::new();
    while let Some(v) = stack.pop() {
        if !seen.insert(v.clone()) {
            continue;
        }
        out.push(v.clone());
        for w in neighbors(&v).into_iter().rev() {
            if !seen.contains(&w) {
                stack.push(w);
            }
        }
    }
    out
}

/// Кратчайший путь (в шагах) или `None`, если цель недостижима.
pub fn path<T: Eq + Hash + Clone>(
    start: T,
    goal: T,
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Option<Vec<T>> {
    path_by(start, |v| *v == goal, |v| neighbors(v))
}

fn result_cost(distance: i128, algorithm: &str) -> Result<i64, String> {
    i64::try_from(distance).map_err(|_| format!("{algorithm}: стоимость пути не помещается в i64"))
}

pub(crate) fn result_distances<T: Ord>(
    distances: BTreeMap<T, i128>,
    algorithm: &str,
) -> Result<BTreeMap<T, i64>, String> {
    distances
        .into_iter()
        .map(|(v, d)| Ok((v, result_cost(d, algorithm)?)))
        .collect()
}

/// Расстояния с весами: `neighbors(v)` возвращает пары «вершина, вес».
pub fn dijkstra<T: Ord + Clone>(
    start: T,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
) -> BTreeMap<T, i64> {
    dijkstra_at(start, neighbors, 0)
}

/// Вариант для сгенерированного кода с номером строки вызова.
pub fn dijkstra_at<T: Ord + Clone>(
    start: T,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    line: u32,
) -> BTreeMap<T, i64> {
    try_dijkstra(start, neighbors).unwrap_or_else(|message| fail(line, message))
}

fn try_dijkstra<T: Ord + Clone>(
    start: T,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
) -> Result<BTreeMap<T, i64>, String> {
    let mut dist = BTreeMap::from([(start.clone(), 0i128)]);
    let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
    while let Some(Reverse((d, v))) = queue.pop() {
        if dist.get(&v).is_some_and(|&cur| d > cur) {
            continue;
        }
        for (w, weight) in neighbors(&v) {
            if weight < 0 {
                return Err(format!("dijkstra: отрицательный вес ребра {weight}"));
            }
            let candidate = d + i128::from(weight);
            if dist.get(&w).is_none_or(|&cur| candidate < cur) {
                dist.insert(w.clone(), candidate);
                queue.push(Reverse((candidate, w)));
            }
        }
    }
    result_distances(dist, "dijkstra")
}

/// Связные области в порядке первых вхождений вершин из `nodes`.
pub fn components<T: Ord + Clone>(
    nodes: &[T],
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Vec<Vec<T>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for v in nodes {
        if seen.contains(v) {
            continue;
        }
        let mut group = Vec::new();
        let mut queue = VecDeque::from([v.clone()]);
        seen.insert(v.clone());
        while let Some(x) = queue.pop_front() {
            group.push(x.clone());
            for w in neighbors(&x) {
                if seen.insert(w.clone()) {
                    queue.push_back(w);
                }
            }
        }
        out.push(group);
    }
    out
}

/// Порядок, в котором всякое ребро идёт из более ранней вершины в более позднюю; `None` при цикле.
pub fn toposort<T: Ord + Clone>(nodes: &[T], edges: &BTreeMap<T, Vec<T>>) -> Option<Vec<T>> {
    let node_set: BTreeSet<T> = nodes.iter().cloned().collect();
    let mut degree: BTreeMap<T, usize> = node_set.iter().map(|v| (v.clone(), 0)).collect();
    for (u, targets) in edges {
        if !node_set.contains(u) {
            continue;
        }
        for w in targets {
            if let Some(d) = degree.get_mut(w) {
                *d += 1;
            }
        }
    }
    let mut ready: BinaryHeap<Reverse<T>> = degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(v, _)| Reverse(v.clone()))
        .collect();
    let mut order = Vec::with_capacity(node_set.len());
    while let Some(Reverse(v)) = ready.pop() {
        order.push(v.clone());
        if let Some(targets) = edges.get(&v) {
            for w in targets {
                if let Some(d) = degree.get_mut(w) {
                    *d -= 1;
                    if *d == 0 {
                        ready.push(Reverse(w.clone()));
                    }
                }
            }
        }
    }
    (order.len() == node_set.len()).then_some(order)
}

/// Расстояния от ближайшего из нескольких стартов (в шагах).
pub fn bfs_multi<T: Ord + Clone>(
    starts: &[T],
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> BTreeMap<T, i64> {
    let mut dist = BTreeMap::new();
    let mut queue = VecDeque::new();
    for s in starts {
        if !dist.contains_key(s) {
            dist.insert(s.clone(), 0);
            queue.push_back(s.clone());
        }
    }
    while let Some(v) = queue.pop_front() {
        let d = dist[&v];
        for w in neighbors(&v) {
            if !dist.contains_key(&w) {
                dist.insert(w.clone(), d + 1);
                queue.push_back(w);
            }
        }
    }
    dist
}

/// Кратчайший путь (в шагах) до первой вершины, удовлетворяющей `is_goal`, или `None`.
pub fn path_by<T: Eq + Hash + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Option<Vec<T>> {
    if is_goal(&start) {
        return Some(vec![start]);
    }
    let mut arena = StateArena::new();
    let (start_id, _) = arena.get_or_insert(start);
    let mut parent = vec![u32::MAX];
    let mut queue = VecDeque::from([start_id]);
    while let Some(vid) = queue.pop_front() {
        let nexts = neighbors(arena.get(vid));
        for w in nexts {
            let (wid, inserted) = arena.get_or_insert(w);
            if !inserted {
                continue;
            }
            parent.push(vid);
            if is_goal(arena.get(wid)) {
                return Some(arena.reconstruct_path(&parent, wid));
            }
            queue.push_back(wid);
        }
    }
    None
}

/// Кратчайший взвешенный путь до первой достигнутой цели: `(стоимость, путь)` или `None`.
pub fn dijkstra_path<T: Eq + Hash + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_dijkstra_path(start, is_goal, neighbors).unwrap_or_else(|message| fail(line, message))
}

fn try_dijkstra_path<T: Eq + Hash + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
) -> Result<Option<(i64, Vec<T>)>, String> {
    let mut arena = StateArena::new();
    let (start_id, _) = arena.get_or_insert(start);
    let mut dist = vec![0i128];
    let mut parent = vec![u32::MAX];
    let mut queue = OrderedOpenQueue::new();
    queue.push(0, 0, start_id);
    while let Some((d, vid)) = queue.pop() {
        if d > dist[vid as usize] {
            continue;
        }
        if is_goal(arena.get(vid)) {
            return Ok(Some((
                result_cost(d, "dijkstra_path")?,
                arena.reconstruct_path(&parent, vid),
            )));
        }
        let nexts = neighbors(arena.get(vid));
        for (w, weight) in nexts {
            if weight < 0 {
                return Err(format!("dijkstra_path: отрицательный вес ребра {weight}"));
            }
            let candidate = d + i128::from(weight);
            let (wid, inserted) = arena.get_or_insert(w);
            if inserted {
                dist.push(candidate);
                parent.push(vid);
                queue.push(candidate, candidate, wid);
            } else if candidate < dist[wid as usize] {
                dist[wid as usize] = candidate;
                parent[wid as usize] = vid;
                queue.push(candidate, candidate, wid);
            }
        }
    }
    Ok(None)
}

/// Все вершины, лежащие хотя бы на одном пути минимальной стоимости до любой цели: `(стоимость, множество)`.
pub fn dijkstra_best<T: Ord + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    line: u32,
) -> Option<(i64, BTreeSet<T>)> {
    try_dijkstra_best(start, is_goal, neighbors).unwrap_or_else(|message| fail(line, message))
}

fn try_dijkstra_best<T: Ord + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
) -> Result<Option<(i64, BTreeSet<T>)>, String> {
    let mut dist: BTreeMap<T, i128> = BTreeMap::from([(start.clone(), 0)]);
    let mut preds: BTreeMap<T, BTreeSet<T>> = BTreeMap::new();
    let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
    let mut best_cost: Option<i128> = None;
    let mut goals: BTreeSet<T> = BTreeSet::new();

    while let Some(Reverse((d, v))) = queue.pop() {
        if best_cost.is_some_and(|best| d > best) {
            break;
        }
        if dist.get(&v).is_some_and(|&cur| d > cur) {
            continue;
        }
        if is_goal(&v) {
            best_cost = Some(d);
            goals.insert(v.clone());
        }
        for (w, weight) in neighbors(&v) {
            if weight < 0 {
                return Err(format!("dijkstra_best: отрицательный вес ребра {weight}"));
            }
            let candidate = d + i128::from(weight);
            if best_cost.is_some_and(|best| candidate > best) {
                continue;
            }
            match dist.get(&w).copied() {
                None => {
                    dist.insert(w.clone(), candidate);
                    preds.entry(w.clone()).or_default().insert(v.clone());
                    queue.push(Reverse((candidate, w)));
                }
                Some(cur) if candidate < cur => {
                    dist.insert(w.clone(), candidate);
                    let set = preds.entry(w.clone()).or_default();
                    set.clear();
                    set.insert(v.clone());
                    queue.push(Reverse((candidate, w)));
                }
                Some(cur) if candidate == cur => {
                    preds.entry(w.clone()).or_default().insert(v.clone());
                }
                Some(_) => {}
            }
        }
    }

    let Some(cost) = best_cost else {
        return Ok(None);
    };
    let mut on_best = goals.clone();
    let mut back: VecDeque<T> = goals.into_iter().collect();
    while let Some(cur) = back.pop_front() {
        if let Some(ps) = preds.get(&cur) {
            for p in ps {
                if on_best.insert(p.clone()) {
                    back.push_back(p.clone());
                }
            }
        }
    }
    Ok(Some((result_cost(cost, "dijkstra_best")?, on_best)))
}

/// Кратчайший взвешенный путь до первой достигнутой цели с заполнением переиспользуемого буфера `out`
/// без аллокации `Vec` на каждую раскрытую вершину.
pub fn dijkstra_path_each<T: Eq + Hash + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_astar_each(start, is_goal, neighbors, |_| 0, "dijkstra_path")
        .unwrap_or_else(|message| fail(line, message))
}

/// Минимальная взвешенная стоимость до первой цели (без хранения `parent` и аллокаций `Vec` на шаг).
pub fn dijkstra_cost_each<T: Eq + Hash>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    line: u32,
) -> Option<i64> {
    try_astar_cost_each(start, is_goal, neighbors, |_| 0, "dijkstra_path")
        .unwrap_or_else(|message| fail(line, message))
}

/// Поиск A* с допустимой эвристикой `heuristic`: `(стоимость, путь)` или `None`.
/// Использует SIMD-арену состояний (`StateArena`) и детерминированную адаптивную bucket-очередь.
pub fn astar<T: Eq + Hash + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    heuristic: impl FnMut(&T) -> i64,
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_astar_each(
        start,
        is_goal,
        |v, out| out.extend(neighbors(v)),
        heuristic,
        "astar",
    )
    .unwrap_or_else(|message| fail(line, message))
}

/// Поиск A* с переиспользуемым буфером `out` (нулевые аллокации `Vec` в горячем цикле, возвращает `(стоимость, путь)`).
pub fn astar_each<T: Eq + Hash + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    heuristic: impl FnMut(&T) -> i64,
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_astar_each(start, is_goal, neighbors, heuristic, "astar")
        .unwrap_or_else(|message| fail(line, message))
}

#[cfg(test)]
fn try_astar<T: Eq + Hash + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    heuristic: impl FnMut(&T) -> i64,
) -> Result<Option<(i64, Vec<T>)>, String> {
    try_astar_each(
        start,
        is_goal,
        |v, out| out.extend(neighbors(v)),
        heuristic,
        "astar",
    )
}

fn try_astar_each<T: Eq + Hash + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    mut heuristic: impl FnMut(&T) -> i64,
    algorithm: &str,
) -> Result<Option<(i64, Vec<T>)>, String> {
    let mut arena = StateArena::new();
    let f0 = i128::from(heuristic(&start).max(0));
    let (start_id, _) = arena.get_or_insert(start);
    let mut g_score = vec![0i128];
    let mut parent = vec![u32::MAX];
    let mut open = OrderedOpenQueue::new();
    open.push(f0, 0, start_id);
    let mut buf: Vec<(T, i64)> = Vec::with_capacity(8);

    while let Some((g, vid)) = open.pop() {
        if g > g_score[vid as usize] {
            continue;
        }
        if is_goal(arena.get(vid)) {
            return Ok(Some((
                result_cost(g, algorithm)?,
                arena.reconstruct_path(&parent, vid),
            )));
        }
        buf.clear();
        neighbors(arena.get(vid), &mut buf);
        for (w, weight) in buf.drain(..) {
            if weight < 0 {
                return Err(format!("{algorithm}: отрицательный вес ребра {weight}"));
            }
            let tentative_g = g + i128::from(weight);
            let (wid, inserted) = arena.get_or_insert(w);
            if inserted {
                let f = tentative_g + i128::from(heuristic(arena.get(wid)).max(0));
                g_score.push(tentative_g);
                parent.push(vid);
                open.push(f, tentative_g, wid);
            } else if tentative_g < g_score[wid as usize] {
                let f = tentative_g + i128::from(heuristic(arena.get(wid)).max(0));
                g_score[wid as usize] = tentative_g;
                parent[wid as usize] = vid;
                open.push(f, tentative_g, wid);
            }
        }
    }
    Ok(None)
}

/// Ускоренный A*, возвращающий только минимальную стоимость (без хранения `parent` и восстановления пути).
pub fn astar_cost<T: Eq + Hash + Clone, I: IntoIterator<Item = (T, i64)>>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> I,
    heuristic: impl FnMut(&T) -> i64,
    line: u32,
) -> Option<i64> {
    try_astar_cost_each(
        start,
        is_goal,
        |v, out| out.extend(neighbors(v)),
        heuristic,
        "astar",
    )
    .unwrap_or_else(|message| fail(line, message))
}

/// Максимально быстрый A* с заполнением переиспользуемого буфера `out` (без аллокаций `Vec` в горячем цикле,
/// без `dyn`-диспетчеризации и без сохранения дерева предков).
pub fn astar_cost_each<T: Eq + Hash>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    heuristic: impl FnMut(&T) -> i64,
    line: u32,
) -> Option<i64> {
    try_astar_cost_each(start, is_goal, neighbors, heuristic, "astar")
        .unwrap_or_else(|message| fail(line, message))
}

fn try_astar_cost_each<T: Eq + Hash>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T, &mut Vec<(T, i64)>),
    mut heuristic: impl FnMut(&T) -> i64,
    algorithm: &str,
) -> Result<Option<i64>, String> {
    let mut arena = StateArena::new();
    let f0 = i128::from(heuristic(&start).max(0));
    let (start_id, _) = arena.get_or_insert(start);
    let mut g_score = vec![0i128];
    let mut open = AdaptiveOpenQueue::new();
    open.push(f0, 0, start_id);
    let mut buf: Vec<(T, i64)> = Vec::with_capacity(8);

    while let Some((g, vid)) = open.pop() {
        if g > g_score[vid as usize] {
            continue;
        }
        if is_goal(arena.get(vid)) {
            return Ok(Some(result_cost(g, algorithm)?));
        }
        buf.clear();
        neighbors(arena.get(vid), &mut buf);
        for (w, weight) in buf.drain(..) {
            if weight < 0 {
                return Err(format!("{algorithm}: отрицательный вес ребра {weight}"));
            }
            let tentative_g = g + i128::from(weight);
            let (wid, inserted) = arena.get_or_insert(w);
            if inserted {
                let f = tentative_g + i128::from(heuristic(arena.get(wid)).max(0));
                g_score.push(tentative_g);
                open.push(f, tentative_g, wid);
            } else if tentative_g < g_score[wid as usize] {
                let f = tentative_g + i128::from(heuristic(arena.get(wid)).max(0));
                g_score[wid as usize] = tentative_g;
                open.push(f, tentative_g, wid);
            }
        }
    }
    Ok(None)
}

/// Специализированный A* для произвольных `Eq + Hash`-состояний (`i64`, `u128`, `Bits`, `String`, кортежи)
/// с единичными весами рёбер (`cost = 1`):
/// - прямой переиспользуемый буфер `&mut Vec<T>` без `dyn`-диспетчеризации и без аллокаций в горячем цикле,
/// - без клонирования текущего состояния `v` и соседей `w` (соседи перемещаются прямо в арену),
/// - мгновенный пропуск петель `w == v` до хэширования,
/// - компактный 4-байтный `g_score: Vec<u32>` без таблицы предков.
pub fn astar_unit_each<T: Eq + Hash>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T, &mut Vec<T>),
    mut heuristic: impl FnMut(&T) -> i64,
) -> Option<i64> {
    let mut arena = StateArena::new();
    let f0 = i128::from(heuristic(&start).max(0));
    let (start_id, _) = arena.get_or_insert(start);
    let mut g_score = vec![0u32];
    let mut open = AdaptiveOpenQueue::new();
    open.push(f0, 0, start_id);
    let mut buf: Vec<T> = Vec::with_capacity(8);

    while let Some((g_i128, vid)) = open.pop() {
        // Инвариант: старт имеет g = 0, каждый шаг увеличивает g через `checked_add(1)` в `u32`,
        // поэтому любое значение g в очереди лежит в `0..=u32::MAX`.
        debug_assert!(g_i128 >= 0 && g_i128 <= u32::MAX as i128);
        let g = g_i128 as u32;
        if g > g_score[vid as usize] {
            continue;
        }
        {
            let v = arena.get(vid);
            if is_goal(v) {
                return Some(i64::from(g));
            }
            buf.clear();
            neighbors(v, &mut buf);
        }
        let Some(next_g) = g.checked_add(1) else {
            continue;
        };
        let next_g_i128 = i128::from(next_g);
        for w in buf.drain(..) {
            if w == *arena.get(vid) {
                continue;
            }
            let (wid, inserted) = arena.get_or_insert(w);
            if inserted {
                let f = next_g_i128 + i128::from(heuristic(arena.get(wid)).max(0));
                g_score.push(next_g);
                open.push(f, next_g_i128, wid);
            } else if next_g < g_score[wid as usize] {
                let f = next_g_i128 + i128::from(heuristic(arena.get(wid)).max(0));
                g_score[wid as usize] = next_g;
                open.push(f, next_g_i128, wid);
            }
        }
    }
    None
}

/// Неориентированный список смежности по рёбрам; соседи без повторов в порядке появления.
pub fn graph<T: Ord + Clone>(edges: &[(T, T)]) -> BTreeMap<T, Vec<T>> {
    let mut adj: BTreeMap<T, Vec<T>> = BTreeMap::new();
    let mut seen: BTreeMap<T, BTreeSet<T>> = BTreeMap::new();
    for (u, v) in edges {
        let u_list = adj.entry(u.clone()).or_default();
        if seen.entry(u.clone()).or_default().insert(v.clone()) {
            u_list.push(v.clone());
        }
        let v_list = adj.entry(v.clone()).or_default();
        if seen.entry(v.clone()).or_default().insert(u.clone()) {
            v_list.push(u.clone());
        }
    }
    adj
}

/// Ориентированный список смежности; стоки присутствуют с пустым списком, соседи без повторов.
pub fn digraph<T: Ord + Clone>(edges: &[(T, T)]) -> BTreeMap<T, Vec<T>> {
    let mut adj: BTreeMap<T, Vec<T>> = BTreeMap::new();
    let mut seen: BTreeMap<T, BTreeSet<T>> = BTreeMap::new();
    for (u, v) in edges {
        let u_list = adj.entry(u.clone()).or_default();
        if seen.entry(u.clone()).or_default().insert(v.clone()) {
            u_list.push(v.clone());
        }
        adj.entry(v.clone()).or_default();
    }
    adj
}

/// Неориентированный взвешенный список смежности.
pub fn wgraph<T: Ord + Clone>(edges: &[(T, T, i64)]) -> BTreeMap<T, Vec<(T, i64)>> {
    let mut adj: BTreeMap<T, Vec<(T, i64)>> = BTreeMap::new();
    for (u, v, w) in edges {
        adj.entry(u.clone()).or_default().push((v.clone(), *w));
        if u != v {
            adj.entry(v.clone()).or_default().push((u.clone(), *w));
        }
    }
    adj
}

/// Ориентированный взвешенный список смежности; стоки присутствуют с пустым списком.
pub fn wdigraph<T: Ord + Clone>(edges: &[(T, T, i64)]) -> BTreeMap<T, Vec<(T, i64)>> {
    let mut adj: BTreeMap<T, Vec<(T, i64)>> = BTreeMap::new();
    for (u, v, w) in edges {
        adj.entry(u.clone()).or_default().push((v.clone(), *w));
        adj.entry(v.clone()).or_default();
    }
    adj
}

/// Число путей из `start` в `goal` в ациклическом графе (DFS с мемоизацией); цикл останавливает программу.
pub fn count_paths<T: Ord + Clone>(
    start: T,
    goal: T,
    neighbors: impl FnMut(&T) -> Vec<T>,
    line: u32,
) -> i64 {
    try_count_paths(start, goal, neighbors).unwrap_or_else(|message| fail(line, message))
}

fn try_count_paths<T: Ord + Clone>(
    start: T,
    goal: T,
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Result<i64, String> {
    struct Frame<T> {
        vertex: T,
        children: std::vec::IntoIter<T>,
        paths: i64,
    }

    let frame = |vertex: T, children: Vec<T>| Frame {
        paths: i64::from(vertex == goal),
        vertex,
        children: children.into_iter(),
    };
    let mut active = BTreeSet::from([start.clone()]);
    let mut memo: BTreeMap<T, i64> = BTreeMap::new();
    let children = neighbors(&start);
    let mut stack = vec![frame(start, children)];
    loop {
        let current = stack.last_mut().expect("в стеке есть вершина");
        let paths = match current.children.next() {
            Some(child) => {
                if let Some(&paths) = memo.get(&child) {
                    paths
                } else {
                    if !active.insert(child.clone()) {
                        return Err("count_paths: обнаружен цикл в графе".to_string());
                    }
                    let children = neighbors(&child);
                    stack.push(frame(child, children));
                    continue;
                }
            }
            None => {
                let finished = stack.pop().expect("завершённая вершина");
                active.remove(&finished.vertex);
                if stack.is_empty() {
                    return Ok(finished.paths);
                }
                memo.insert(finished.vertex, finished.paths);
                finished.paths
            }
        };
        let parent = stack.last_mut().expect("есть родительская вершина");
        parent.paths = parent
            .paths
            .checked_add(paths)
            .ok_or_else(|| "count_paths: переполнение i64".to_string())?;
    }
}

fn intersect_sorted(a: &[usize], b: &[usize]) -> Vec<usize> {
    if a.len() > b.len() {
        return intersect_sorted(b, a);
    }
    let mut out = Vec::new();
    if b.len() > a.len().saturating_mul(8) {
        for &x in a {
            if b.binary_search(&x).is_ok() {
                out.push(x);
            }
        }
    } else {
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].cmp(&b[j]) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    out.push(a[i]);
                    i += 1;
                    j += 1;
                }
            }
        }
    }
    out
}

fn count_intersect_sorted(a: &[usize], b: &[usize]) -> usize {
    if a.len() > b.len() {
        return count_intersect_sorted(b, a);
    }
    let mut count = 0;
    if b.len() > a.len().saturating_mul(8) {
        for &x in a {
            if b.binary_search(&x).is_ok() {
                count += 1;
            }
        }
    } else {
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            match a[i].cmp(&b[j]) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    count += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
    }
    count
}

/// Наибольшая клика неориентированного графа (Брон — Кербош с опорной вершиной), вершины отсортированы.
pub fn max_clique<T: Ord + Clone>(adj: &BTreeMap<T, Vec<T>>) -> Vec<T> {
    let mut node_set: BTreeSet<T> = BTreeSet::new();
    for (u, neighbors) in adj {
        node_set.insert(u.clone());
        for v in neighbors {
            node_set.insert(v.clone());
        }
    }
    let nodes: Vec<T> = node_set.into_iter().collect();
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut adj_idx: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (u, neighbors) in adj {
        let ui = nodes.binary_search(u).expect("вершина есть");
        for v in neighbors {
            let vi = nodes.binary_search(v).expect("вершина есть");
            if ui != vi {
                adj_idx[ui].push(vi);
                adj_idx[vi].push(ui);
            }
        }
    }
    for list in &mut adj_idx {
        list.sort_unstable();
        list.dedup();
    }

    fn bk(
        r: &mut Vec<usize>,
        mut p: Vec<usize>,
        mut x: Vec<usize>,
        adj: &[Vec<usize>],
        best: &mut Vec<usize>,
    ) {
        if r.len() + p.len() <= best.len() {
            return;
        }
        if p.is_empty() {
            if x.is_empty() && r.len() > best.len() {
                *best = r.clone();
            }
            return;
        }
        let mut pivot = p[0];
        let mut max_common = count_intersect_sorted(&p, &adj[pivot]);
        for &u in p.iter().skip(1).chain(x.iter()) {
            let common = count_intersect_sorted(&p, &adj[u]);
            if common > max_common {
                max_common = common;
                pivot = u;
            }
        }
        let pivot_neighbors = &adj[pivot];
        let candidates: Vec<usize> = p
            .iter()
            .copied()
            .filter(|v| pivot_neighbors.binary_search(v).is_err())
            .collect();
        for v in candidates {
            r.push(v);
            let next_p = intersect_sorted(&p, &adj[v]);
            let next_x = intersect_sorted(&x, &adj[v]);
            bk(r, next_p, next_x, adj, best);
            r.pop();
            if let Ok(idx) = p.binary_search(&v) {
                p.remove(idx);
            }
            if let Err(idx) = x.binary_search(&v) {
                x.insert(idx, v);
            }
            if r.len() + p.len() <= best.len() {
                return;
            }
        }
    }

    let mut r = Vec::new();
    let p: Vec<usize> = (0..n).collect();
    let x = Vec::new();
    let mut best = Vec::new();
    bk(&mut r, p, x, &adj_idx, &mut best);
    best.sort_unstable();
    best.into_iter().map(|i| nodes[i].clone()).collect()
}

pub use aoclang_rt_alloc::seq::bsearch;

/// Слияние полуоткрытых интервалов `[lo, hi)`: пустые (`lo >= hi`) пропускаются, результат отсортирован.
pub fn merge_intervals(ivs: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut sorted: Vec<(i64, i64)> = ivs.iter().copied().filter(|&(lo, hi)| lo < hi).collect();
    sorted.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (lo, hi) in sorted {
        match out.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// Вычитание набора полуоткрытых интервалов `what` из `from`; результат отсортирован и не пересекается.
pub fn subtract_intervals(from: &[(i64, i64)], what: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let base = merge_intervals(from);
    let sub = merge_intervals(what);
    let mut out = Vec::new();
    let mut j = 0;
    for (mut lo, hi) in base {
        while j < sub.len() && sub[j].1 <= lo {
            j += 1;
        }
        while j < sub.len() && sub[j].0 < hi {
            let (slo, shi) = sub[j];
            if lo < slo {
                out.push((lo, slo));
            }
            if shi >= hi {
                lo = hi;
                break;
            }
            lo = shi;
            j += 1;
        }
        if lo < hi {
            out.push((lo, hi));
        }
    }
    out
}

/// Суммарная длина покрытия полуоткрытыми интервалами `[lo, hi)`.
pub fn covered_len(ivs: &[(i64, i64)]) -> i64 {
    covered_len_at(ivs, 0)
}

/// Суммарная длина покрытия полуоткрытыми интервалами `[lo, hi)` с контролем переполнения `i64`.
pub fn covered_len_at(ivs: &[(i64, i64)], line: u32) -> i64 {
    try_covered_len(ivs).unwrap_or_else(|message| fail(line, message))
}

fn try_covered_len(ivs: &[(i64, i64)]) -> Result<i64, &'static str> {
    let total: i128 = merge_intervals(ivs)
        .into_iter()
        .map(|(lo, hi)| i128::from(hi) - i128::from(lo))
        .sum();
    i64::try_from(total).map_err(|_| "covered_len: суммарная длина не помещается в i64")
}

#[cfg(test)]
mod tests {
    use super::*;

    // a → b → c, a → c, c → d
    fn edges(v: &char) -> Vec<char> {
        match v {
            'a' => vec!['b', 'c'],
            'b' => vec!['c'],
            'c' => vec!['d'],
            _ => vec![],
        }
    }

    #[test]
    fn traversals() {
        let dist = bfs('a', edges);
        assert_eq!(dist[&'c'], 1);
        assert_eq!(dist[&'d'], 2);
        assert!(!dist.contains_key(&'a') || dist[&'a'] == 0);
        assert_eq!(dfs('a', edges), vec!['a', 'b', 'c', 'd']);
        assert_eq!(path('a', 'd', edges), Some(vec!['a', 'c', 'd']));
        assert_eq!(path('d', 'a', edges), None);
        assert_eq!(path('a', 'a', edges), Some(vec!['a']));
    }

    #[test]
    fn weighted_components_and_order() {
        let dist = dijkstra('a', |v| edges(v).into_iter().map(|w| (w, 2)).collect());
        assert_eq!(dist[&'d'], 4);
        let groups = components(&['a', 'b', 'x', 'y'], |v| match v {
            'x' => vec!['y'],
            'y' => vec!['x'],
            other => edges(other),
        });
        assert_eq!(groups.len(), 2);
        let map = |pairs: &[(char, Vec<char>)]| pairs.iter().cloned().collect::<BTreeMap<_, _>>();
        let dag = map(&[('a', vec!['b', 'c']), ('b', vec!['d']), ('c', vec!['d'])]);
        let order = toposort(&['d', 'c', 'b', 'a'], &dag).expect("без цикла");
        assert_eq!(order.first(), Some(&'a'));
        assert_eq!(order.last(), Some(&'d'));
        let cycle = map(&[('a', vec!['b']), ('b', vec!['a'])]);
        assert_eq!(toposort(&['a', 'b'], &cycle), None);
    }

    #[test]
    fn dfs_preorder_dijkstra_max_weight_and_toposort_edge_cases() {
        let order = dfs(0i64, |v| match v {
            0 => vec![1, 2, 3],
            1 => vec![3],
            _ => vec![],
        });
        assert_eq!(order, vec![0, 1, 3, 2]);

        let dist = dijkstra('a', |v| match v {
            'a' => vec![('b', i64::MAX)],
            _ => vec![],
        });
        assert_eq!(dist.get(&'a'), Some(&0));
        assert_eq!(dist.get(&'b'), Some(&i64::MAX));

        let edges = BTreeMap::from([("a", vec!["b", "y"]), ("x", vec!["b"])]);
        assert_eq!(toposort(&["a", "a", "b"], &edges), Some(vec!["a", "b"]));
        assert_eq!(toposort::<&str>(&[], &edges), Some(vec![]));
    }

    #[test]
    fn bfs_multi_and_path_by() {
        let g = |v: &i64| match v {
            0 => vec![1],
            1 => vec![0, 2],
            2 => vec![1, 3],
            3 => vec![2, 4],
            4 => vec![3],
            _ => vec![],
        };
        let dist = bfs_multi(&[0, 4, 0], g);
        assert_eq!(dist[&0], 0);
        assert_eq!(dist[&1], 1);
        assert_eq!(dist[&2], 2);
        assert_eq!(dist[&3], 1);
        assert_eq!(dist[&4], 0);
        assert!(bfs_multi::<i64>(&[], g).is_empty());

        assert_eq!(path_by(0, |&v| v == 0, g), Some(vec![0]));
        assert_eq!(path_by(0, |&v| v >= 2, g), Some(vec![0, 1, 2]));
        assert_eq!(path_by(0, |&v| v == 99, g), None);
    }

    #[test]
    fn dijkstra_path_best_and_astar() {
        // a -> b (1), b -> d (2), a -> c (2), c -> d (1), a -> d (5), b -> x (10)
        // Два оптимальных пути до d стоимости 3: a-b-d и a-c-d.
        let weighted = |v: &char| match v {
            'a' => vec![('b', 1), ('c', 2), ('d', 5)],
            'b' => vec![('d', 2), ('x', 10)],
            'c' => vec![('d', 1)],
            _ => vec![],
        };
        let (cost, route) = dijkstra_path('a', |&v| v == 'd', weighted, 1).expect("путь есть");
        assert_eq!(cost, 3);
        assert!(route == vec!['a', 'b', 'd'] || route == vec!['a', 'c', 'd']);
        assert_eq!(
            dijkstra_path('a', |&v| v == 'a', weighted, 1),
            Some((0, vec!['a']))
        );
        assert_eq!(dijkstra_path('a', |&v| v == 'z', weighted, 1), None);
        assert!(try_dijkstra_path('a', |&v| v == 'b', |_| vec![('b', -1)]).is_err());

        let (best_cost, nodes) = dijkstra_best('a', |&v| v == 'd', weighted, 1).expect("путь есть");
        assert_eq!(best_cost, 3);
        assert_eq!(nodes, BTreeSet::from(['a', 'b', 'c', 'd']));

        // Несколько равноценных целей, включая переход нулевого веса между целями
        let multi_goal = |v: &char| match v {
            's' => vec![('a', 2), ('b', 2), ('c', 3)],
            'a' => vec![('g', 1)],
            'b' => vec![('h', 1)],
            'h' => vec![('k', 0)],
            'c' => vec![('g', 1)],
            _ => vec![],
        };
        let (best_cost, nodes) =
            dijkstra_best('s', |&v| matches!(v, 'g' | 'h' | 'k'), multi_goal, 1).expect("цель");
        assert_eq!(best_cost, 3);
        assert_eq!(nodes, BTreeSet::from(['s', 'a', 'b', 'g', 'h', 'k']));
        assert_eq!(
            dijkstra_best('s', |&v| v == 's', |_| vec![], 1),
            Some((0, BTreeSet::from(['s'])))
        );
        assert_eq!(dijkstra_best('s', |&v| v == 'z', multi_goal, 1), None);
        assert!(try_dijkstra_best('s', |&v| v == 'a', |_| vec![('a', -2)]).is_err());

        // A* на решётке 5x5 с препятствием
        let blocked = BTreeSet::from([(1, 0), (1, 1), (1, 2)]);
        let mut expanded = 0usize;
        let goal = (4i64, 0i64);
        let res = astar(
            (0i64, 0i64),
            |&p| p == goal,
            |&(x, y)| {
                expanded += 1;
                [(0, -1), (1, 0), (0, 1), (-1, 0)]
                    .into_iter()
                    .map(|(dx, dy)| (x + dx, y + dy))
                    .filter(|&(nx, ny)| {
                        (0..5).contains(&nx) && (0..5).contains(&ny) && !blocked.contains(&(nx, ny))
                    })
                    .map(|p| (p, 1))
                    .collect()
            },
            |&(x, y)| (x - goal.0).abs() + (y - goal.1).abs(),
            1,
        );
        let (acost, aroute) = res.expect("путь есть");
        assert_eq!(acost, 10);
        assert_eq!(aroute.first(), Some(&(0, 0)));
        assert_eq!(aroute.last(), Some(&goal));
        assert_eq!(aroute.len() as i64 - 1, acost);
        assert!(expanded < 22);
        assert_eq!(
            astar(0, |&v| v == 0, |_| vec![], |_| 0, 1),
            Some((0, vec![0]))
        );
        assert_eq!(astar(0, |&v| v == 9, |_| vec![], |_| 0, 1), None);
        assert!(try_astar(0, |&v| v == 1, |_| vec![(1, -1)], |_| 0).is_err());

        // Допустимая, но немонотонная эвристика: A* всё равно находит оптимальный путь.
        // h(b)=4 допустима (истинная стоимость до g равна 5); вершина a сначала откроется через s (g=4),
        // а затем переоткроется через b с меньшим g=2.
        let nc = astar(
            's',
            |&v| v == 'g',
            |&v| match v {
                's' => vec![('a', 4), ('b', 1)],
                'b' => vec![('a', 1)],
                'a' => vec![('g', 4)],
                _ => vec![],
            },
            |&v| match v {
                'b' => 4,
                _ => 0,
            },
            1,
        );
        assert_eq!(nc, Some((6, vec!['s', 'b', 'a', 'g'])));
    }

    #[test]
    fn weighted_search_preserves_the_order_of_costs_beyond_i64() {
        let edges = |v: &i64| match v {
            0 => vec![(1, 1), (2, 2)],
            1 => vec![(3, i64::MAX)],
            2 => vec![(3, i64::MAX - 2)],
            _ => vec![],
        };
        let goal = |&v: &i64| v == 3;
        let route = Some((i64::MAX, vec![0, 2, 3]));
        assert_eq!(dijkstra(0, edges)[&3], i64::MAX);
        assert_eq!(dijkstra_path(0, goal, edges, 1), route);
        assert_eq!(astar(0, goal, edges, |_| 0, 1), route);
        assert_eq!(
            dijkstra_best(0, goal, edges, 1),
            Some((i64::MAX, BTreeSet::from([0, 2, 3])))
        );

        let too_far = |v: &i64| match v {
            0 => vec![(1, i64::MAX)],
            1 => vec![(3, 1)],
            _ => vec![],
        };
        assert!(try_dijkstra(0, too_far).is_err());
        assert!(try_dijkstra_path(0, goal, too_far).is_err());
        assert!(try_dijkstra_best(0, goal, too_far).is_err());
        assert!(try_astar(0, goal, too_far, |_| 0).is_err());
        assert!(try_dijkstra(0, |_| vec![(0, -1)]).is_err());
    }

    #[test]
    fn graph_builders() {
        let g = graph(&[('a', 'c'), ('a', 'b'), ('c', 'a'), ('a', 'a')]);
        assert_eq!(g[&'a'], vec!['c', 'b', 'a']);
        assert_eq!(g[&'b'], vec!['a']);
        assert_eq!(g[&'c'], vec!['a']);

        let dg = digraph(&[('a', 'c'), ('a', 'b'), ('a', 'c')]);
        assert_eq!(dg[&'a'], vec!['c', 'b']);
        assert_eq!(dg[&'b'], vec![]);
        assert_eq!(dg[&'c'], vec![]);

        let wg = wgraph(&[('a', 'b', 5), ('a', 'a', 1)]);
        assert_eq!(wg[&'a'], vec![('b', 5), ('a', 1)]);
        assert_eq!(wg[&'b'], vec![('a', 5)]);

        let wdg = wdigraph(&[('a', 'b', 5), ('a', 'c', 2)]);
        assert_eq!(wdg[&'a'], vec![('b', 5), ('c', 2)]);
        assert_eq!(wdg[&'b'], vec![]);
        assert_eq!(wdg[&'c'], vec![]);
    }

    #[test]
    fn count_paths_dag_and_cycles() {
        // Фибоначчи-DAG из 40 вершин: без мемоизации было бы экспоненциально
        let ways = count_paths(
            0i64,
            40,
            |&v| {
                let mut next = Vec::new();
                if v < 40 {
                    next.push(v + 1);
                }
                if v + 2 <= 40 {
                    next.push(v + 2);
                }
                next
            },
            1,
        );
        assert_eq!(ways, 165_580_141);
        assert_eq!(count_paths(5, 5, |_| vec![], 1), 1);
        assert_eq!(count_paths(0, 5, |_| vec![], 1), 0);

        let cyclic = |v: &char| match v {
            'a' => vec!['b'],
            'b' => vec!['a'],
            _ => vec![],
        };
        let last = 20_000;
        assert_eq!(
            count_paths(0, last, |&v| if v < last { vec![v + 1] } else { vec![] }, 1),
            1
        );
        assert!(try_count_paths('a', 'b', cyclic).is_err());
        assert!(try_count_paths('a', 'a', cyclic).is_err());
        assert!(try_count_paths('a', 'z', cyclic).is_err());
        assert!(try_count_paths('a', 'z', |&v| vec![v]).is_err());
    }

    #[test]
    fn max_clique_bron_kerbosch() {
        assert_eq!(max_clique::<&str>(&BTreeMap::new()), Vec::<&str>::new());
        let isolated = BTreeMap::from([("b", vec![]), ("a", vec![])]);
        assert_eq!(max_clique(&isolated), vec!["a"]);

        // Пример AoC 2024 день 23: наибольшая клика — co, de, ka, ta
        let lan = graph(&[
            ("kh", "tc"),
            ("qp", "kh"),
            ("de", "cg"),
            ("ka", "co"),
            ("yn", "aq"),
            ("qp", "ub"),
            ("cg", "tb"),
            ("vc", "aq"),
            ("tb", "ka"),
            ("wh", "tc"),
            ("yn", "cg"),
            ("kh", "ub"),
            ("ta", "co"),
            ("de", "co"),
            ("tc", "td"),
            ("tb", "wq"),
            ("wh", "td"),
            ("ta", "ka"),
            ("td", "qp"),
            ("aq", "cg"),
            ("wq", "ub"),
            ("ub", "vc"),
            ("de", "ta"),
            ("wq", "aq"),
            ("wq", "vc"),
            ("wh", "yn"),
            ("ka", "de"),
            ("kh", "ta"),
            ("co", "tc"),
            ("wh", "qp"),
            ("tb", "vc"),
            ("td", "yn"),
        ]);
        assert_eq!(max_clique(&lan), vec!["co", "de", "ka", "ta"]);

        // Несимметричная матрица смежности и петли обрабатываются корректно
        let asym = BTreeMap::from([(1, vec![1, 2, 3]), (2, vec![3])]);
        assert_eq!(max_clique(&asym), vec![1, 2, 3]);

        // Сверка с полным перебором на плотном графе с несколькими кликами
        let dense_edges: Vec<(i64, i64)> = vec![
            (0, 1),
            (0, 2),
            (1, 2), // треугольник 0-1-2
            (2, 3),
            (2, 4),
            (2, 5),
            (3, 4),
            (3, 5),
            (4, 5), // K4: 2-3-4-5
            (4, 6),
            (5, 6),
            (6, 7),
            (5, 7),
            (4, 7), // K4: 4-5-6-7
            (0, 3),
            (1, 4),
            (3, 6),
            (3, 7), // расширяет 3-4-5-6-7 в K5!
        ];
        let dense = graph(&dense_edges);
        let clique = max_clique(&dense);
        assert_eq!(clique, vec![3, 4, 5, 6, 7]);
        // Проверяем, что все пары действительно соединены
        for i in 0..clique.len() {
            for j in (i + 1)..clique.len() {
                assert!(dense[&clique[i]].contains(&clique[j]));
            }
        }
    }

    #[test]
    fn bsearch_and_intervals() {
        assert_eq!(bsearch(0, 100, |i| i * i >= 50), 8);
        assert_eq!(bsearch(0, 10, |_| false), 10);
        assert_eq!(bsearch(0, 10, |_| true), 0);
        assert_eq!(bsearch(10, 5, |_| true), 10);
        assert_eq!(bsearch(5, 5, |_| true), 5);
        assert_eq!(bsearch(i64::MIN, i64::MAX, |i| i >= 0), 0);
        assert_eq!(
            bsearch(i64::MAX - 5, i64::MAX, |i| i >= i64::MAX - 1),
            i64::MAX - 1
        );
        assert_eq!(
            bsearch(i64::MIN, i64::MIN + 5, |i| i >= i64::MIN + 2),
            i64::MIN + 2
        );

        assert_eq!(
            merge_intervals(&[(5, 10), (0, 3), (3, 5), (7, 7), (9, 2)]),
            vec![(0, 10)]
        );
        assert_eq!(
            merge_intervals(&[(0, 4), (4, 6), (8, 9), (1, 2)]),
            vec![(0, 6), (8, 9)]
        );
        assert_eq!(merge_intervals(&[(5, 5), (4, 2)]), vec![]);

        assert_eq!(
            subtract_intervals(&[(0, 10)], &[(3, 7)]),
            vec![(0, 3), (7, 10)]
        );
        assert_eq!(
            subtract_intervals(&[(0, 10)], &[(2, 3), (5, 7)]),
            vec![(0, 2), (3, 5), (7, 10)]
        );
        assert_eq!(
            subtract_intervals(&[(0, 5), (10, 15), (20, 25)], &[(3, 22)]),
            vec![(0, 3), (22, 25)]
        );
        assert_eq!(subtract_intervals(&[(0, 10)], &[(-5, 20)]), vec![]);
        assert_eq!(
            subtract_intervals(&[(0, 10)], &[(10, 15), (-5, 0)]),
            vec![(0, 10)]
        );

        assert_eq!(covered_len(&[(0, 10), (2, 4), (10, 12), (5, 5)]), 12);
        assert_eq!(covered_len(&[]), 0);
        assert_eq!(
            covered_len_at(&[(i64::MIN, i64::MIN + 5), (i64::MAX - 5, i64::MAX)], 1),
            10
        );
        assert!(try_covered_len(&[(i64::MIN, i64::MAX)]).is_err());
        assert!(try_covered_len(&[(0, i64::MAX), (-10, 0)]).is_err());
    }

    #[test]
    fn state_arena_simd_probe_and_growth() {
        let mut arena: StateArena<(u128, u128, u128, u128)> = StateArena::new();
        for i in 0u128..2000 {
            let key = (i, i.wrapping_mul(37), i << 64, !i);
            let (id, inserted) = arena.get_or_insert(key);
            assert!(inserted);
            assert_eq!(id as u128, i);
        }
        // Повторные вставки возвращают те же id без дублей.
        for i in 0u128..2000 {
            let key = (i, i.wrapping_mul(37), i << 64, !i);
            let (id, inserted) = arena.get_or_insert(key);
            assert!(!inserted);
            assert_eq!(id as u128, i);
            assert_eq!(*arena.get(id), key);
        }
        assert_eq!(arena.states.len(), 2000);
    }

    #[test]
    fn adaptive_open_queue_buckets_non_monotone_and_heap_switch() {
        let mut q = AdaptiveOpenQueue::new();
        q.push(128, 100, 1);
        q.push(64, 50, 2);
        q.push(63, 40, 3);
        q.push(0, 0, 4);
        // Немонотонная вставка меньшего f после частичного извлечения
        assert_eq!(q.pop(), Some((0, 4)));
        q.push(1, 1, 5);
        assert_eq!(q.pop(), Some((1, 5)));
        assert_eq!(q.pop(), Some((40, 3)));
        // Переключение в режим кучи при f >= BUCKET_LIMIT сохраняет оставшиеся элементы в корзинах
        q.push(BUCKET_LIMIT as i128 + 10, 1000, 6);
        assert_eq!(q.pop(), Some((50, 2)));
        assert_eq!(q.pop(), Some((100, 1)));
        assert_eq!(q.pop(), Some((1000, 6)));
        assert_eq!(q.pop(), None);
    }

    #[test]
    fn astar_fast_variants_match_astar() {
        // Немонотонная допустимая эвристика
        let edges = |v: &char| match v {
            's' => vec![('a', 4), ('b', 1)],
            'b' => vec![('a', 1)],
            'a' => vec![('g', 4)],
            _ => vec![],
        };
        let h = |v: &char| if *v == 'b' { 4 } else { 0 };
        assert_eq!(astar_cost('s', |&v| v == 'g', edges, h, 1), Some(6));
        assert_eq!(
            astar_cost_each('s', |&v| v == 'g', |&v, out| out.extend(edges(&v)), h, 1,),
            Some(6)
        );
        assert!(
            try_astar_cost_each(
                0i64,
                |&v| v == 1,
                |_, out| out.push((1, -2)),
                |_| 0,
                "astar",
            )
            .is_err()
        );

        // astar_unit_each с гибридным ключом Bits (и Inline, и Sparse > 512) без лишних клонов
        let start = crate::Bits::from_slice(&[0, 600], 1);
        let goal = crate::Bits::from_slice(&[5, 605], 1);
        let steps = astar_unit_each(
            start,
            |b| b == &goal,
            |b, out| {
                out.push(b.shl(1, 1));
                out.push(b.shr(1, 1));
            },
            |b| (5 - b.first().unwrap_or(0)).abs(),
        );
        assert_eq!(steps, Some(5));
    }

    #[test]
    fn ordered_open_queue_matches_heap_order_before_and_after_switch() {
        let mut q = OrderedOpenQueue::new();
        // В одной корзине f=10: разный g и одинаковый g с разными id.
        q.push(10, 4, 3);
        q.push(10, 6, 2);
        q.push(10, 6, 1);
        q.push(10, 4, 0);
        // В корзине f=20: будут перенесены в Heap при переключении.
        q.push(20, 5, 8);
        q.push(20, 9, 7);
        q.push(20, 9, 4);
        q.push(20, 5, 5);

        // В режиме Buckets: (min f, max g, min id)
        assert_eq!(q.pop(), Some((6, 1)));
        assert_eq!(q.pop(), Some((6, 2)));
        assert_eq!(q.pop(), Some((4, 0)));
        // Переключаемся в Heap посередине извлечения корзины f=10
        q.push(BUCKET_LIMIT as i128 + 5, 100, 9);
        assert_eq!(q.pop(), Some((4, 3)));
        assert_eq!(q.pop(), Some((9, 4)));
        assert_eq!(q.pop(), Some((9, 7)));
        assert_eq!(q.pop(), Some((5, 5)));
        assert_eq!(q.pop(), Some((5, 8)));
        assert_eq!(q.pop(), Some((100, 9)));
        assert_eq!(q.pop(), None);
    }

    #[test]
    fn dijkstra_path_and_astar_tie_breaking_is_weight_scale_invariant() {
        for w in [1i64, 65_535, 65_536, 70_000] {
            let diamond = |v: &i64| match *v {
                0 => vec![(1, w), (2, w)],
                1 => vec![(3, w)],
                2 => vec![(3, w)],
                _ => vec![],
            };
            let expected = Some((2 * w, vec![0, 1, 3]));
            assert_eq!(
                dijkstra_path(0, |&v| v == 3, diamond, 1),
                expected,
                "dijkstra_path w={w}"
            );
            assert_eq!(
                dijkstra_path_each(0, |&v| v == 3, |v, out| out.extend(diamond(v)), 1),
                expected,
                "dijkstra_path_each w={w}"
            );
            assert_eq!(
                astar(0, |&v| v == 3, diamond, |_| 0, 1),
                expected,
                "astar h=0 w={w}"
            );
            assert_eq!(
                astar_each(0, |&v| v == 3, |v, out| out.extend(diamond(v)), |_| 0, 1),
                expected,
                "astar_each h=0 w={w}"
            );

            // Обратный порядок соседей даёт первый обнаруженный путь [0, 2, 3] для всех масштабов.
            let rev_diamond = |v: &i64| match *v {
                0 => vec![(2, w), (1, w)],
                1 => vec![(3, w)],
                2 => vec![(3, w)],
                _ => vec![],
            };
            let rev_expected = Some((2 * w, vec![0, 2, 3]));
            assert_eq!(
                dijkstra_path(0, |&v| v == 3, rev_diamond, 1),
                rev_expected,
                "rev dijkstra_path w={w}"
            );
            assert_eq!(
                astar(0, |&v| v == 3, rev_diamond, |_| 0, 1),
                rev_expected,
                "rev astar w={w}"
            );
        }

        // A* с равным f и разным g: узел 1 (больший g = 2*w) вставляется раньше узла 2 (g = 1*w),
        // поэтому max-g tie-breaking должен выбирать [0, 1, 3] независимо от масштаба веса и перехода
        // из Buckets в Heap в середине поиска.
        for (w, decoy_edge) in [(1i64, false), (1, true), (16_384, false), (70_000, false)] {
            let edges = |v: &i64| match *v {
                0 => {
                    let mut next = vec![(1, 2 * w), (2, w)];
                    if decoy_edge {
                        // Принудительный переход Buckets -> Heap, пока узлы 1 и 2 лежат в корзине f=4*w.
                        next.push((9, 70_000));
                    }
                    next
                }
                1 => vec![(3, 2 * w)],
                2 => vec![(3, 3 * w)],
                _ => vec![],
            };
            let h = |v: &i64| match *v {
                1 => 2 * w,
                2 => 3 * w,
                _ => 0,
            };
            let expected = Some((4 * w, vec![0, 1, 3]));
            assert_eq!(
                astar(0, |&v| v == 3, edges, h, 1),
                expected,
                "astar max-g w={w} decoy={decoy_edge}"
            );
            assert_eq!(
                astar_each(0, |&v| v == 3, |v, out| out.extend(edges(v)), h, 1),
                expected,
                "astar_each max-g w={w} decoy={decoy_edge}"
            );
        }

        // Двухэтапный переход Buckets -> Heap: первый узел 1 раскрывается ещё в Buckets
        // (выигрывая у 2 по max g), и уже при его раскрытии добавляется ребро с f >= 65_536,
        // переводя очередь в Heap до разрешения второй пары с равным f (4 и 5).
        for w in [1i64, 10_000, 70_000] {
            let edges = |v: &i64| match *v {
                0 => vec![(1, 2 * w), (2, w)],
                1 => vec![(4, 2 * w), (5, w), (99, 70_000)],
                2 => vec![(4, 3 * w)],
                4 => vec![(6, 2 * w)],
                5 => vec![(6, 3 * w)],
                _ => vec![],
            };
            let h = |v: &i64| match *v {
                1 => 4 * w,
                2 => 5 * w,
                4 => 2 * w,
                5 => 3 * w,
                _ => 0,
            };
            assert_eq!(
                astar(0, |&v| v == 6, edges, h, 1),
                Some((6 * w, vec![0, 1, 4, 6])),
                "two-stage mid-search transition w={w}"
            );
        }
    }
}
