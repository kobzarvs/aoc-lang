//! Обходы и кратчайшие пути на абстрактных графах.
//!
//! Граф задаётся функцией соседей `Fn(&T) -> Vec<T>` — список смежности строить не нужно.
//! Вершина — любой копируемый хэшируемый тип: число, `(i64, i64)`, кортеж-состояние.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::hash::Hash;

/// BFS из одной вершины: расстояния (число рёбер) до всех достижимых вершин.
pub fn bfs<T, F>(start: T, neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    bfs_multi(&[start], neighbors)
}

/// BFS из нескольких стартовых вершин сразу: расстояние до ближайшего старта.
pub fn bfs_multi<T, F>(starts: &[T], mut neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut dist: HashMap<T, i64> = HashMap::new();
    let mut queue: VecDeque<T> = VecDeque::new();
    for &s in starts {
        if dist.insert(s, 0).is_none() {
            queue.push_back(s);
        }
    }
    while let Some(v) = queue.pop_front() {
        let d = dist[&v];
        for n in neighbors(&v) {
            if let std::collections::hash_map::Entry::Vacant(entry) = dist.entry(n) {
                entry.insert(d + 1);
                queue.push_back(n);
            }
        }
    }
    dist
}

/// Кратчайший путь от `start` до `goal` (обе вершины включены) или `None`, если цель недостижима.
pub fn bfs_path<T, F>(start: T, goal: T, mut neighbors: F) -> Option<Vec<T>>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut parent: HashMap<T, T> = HashMap::new();
    let mut seen: HashSet<T> = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        if v == goal {
            let mut path = vec![v];
            while let Some(&p) = parent.get(path.last().unwrap()) {
                path.push(p);
            }
            path.reverse();
            return Some(path);
        }
        for n in neighbors(&v) {
            if seen.insert(n) {
                parent.insert(n, v);
                queue.push_back(n);
            }
        }
    }
    None
}

/// Вершины в порядке обхода в глубину (preorder), каждая один раз.
pub fn dfs_preorder<T, F>(start: T, mut neighbors: F) -> Vec<T>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut seen: HashSet<T> = HashSet::new();
    let mut order = Vec::new();
    let mut stack = vec![start];
    while let Some(v) = stack.pop() {
        if !seen.insert(v) {
            continue;
        }
        order.push(v);
        for n in neighbors(&v).into_iter().rev() {
            if !seen.contains(&n) {
                stack.push(n);
            }
        }
    }
    order
}

/// Дейкстра: расстояния от `start`; веса рёбер неотрицательные.
/// `neighbors` возвращает `(сосед, вес ребра)`.
pub fn dijkstra<T, F>(start: T, mut neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash + Ord,
    F: FnMut(&T) -> Vec<(T, i64)>,
{
    let mut dist: HashMap<T, i64> = HashMap::from([(start, 0)]);
    let mut heap: BinaryHeap<Reverse<(i64, T)>> = BinaryHeap::from([Reverse((0, start))]);
    while let Some(Reverse((d, v))) = heap.pop() {
        if d > dist[&v] {
            continue; // устаревшая запись в куче
        }
        for (n, w) in neighbors(&v) {
            assert!(w >= 0, "dijkstra: отрицательный вес ребра ({w})");
            let nd = d
                .checked_add(w)
                .expect("dijkstra: переполнение расстояния i64");
            if dist.get(&n).is_none_or(|&cur| nd < cur) {
                dist.insert(n, nd);
                heap.push(Reverse((nd, n)));
            }
        }
    }
    dist
}

/// Топологическая сортировка (алгоритм Кана): `edges(v)` — куда идут рёбра из `v`,
/// то есть `v` должно быть обработано раньше своих соседей. `None`, если есть цикл.
pub fn toposort<T, F>(nodes: &[T], edges: F) -> Option<Vec<T>>
where
    T: Copy + Eq + Hash,
    F: Fn(&T) -> Vec<T>,
{
    let mut indeg: HashMap<T, usize> = HashMap::new();
    let nodes = nodes
        .iter()
        .copied()
        .filter(|&v| indeg.insert(v, 0).is_none())
        .collect::<Vec<_>>();
    for &v in &nodes {
        for u in edges(&v) {
            if let Some(d) = indeg.get_mut(&u) {
                *d += 1;
            }
        }
    }
    let mut queue: VecDeque<T> = nodes.iter().filter(|&&n| indeg[&n] == 0).copied().collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(v) = queue.pop_front() {
        order.push(v);
        for u in edges(&v) {
            if let Some(d) = indeg.get_mut(&u) {
                *d -= 1;
                if *d == 0 {
                    queue.push_back(u);
                }
            }
        }
    }
    (order.len() == nodes.len()).then_some(order)
}

/// DSU (система непересекающихся множеств): «объединить» и «в одном ли множестве» почти за O(1).
#[derive(Clone, Debug)]
pub struct Dsu {
    parent: Vec<usize>,
    rank: Vec<u8>,
    count: usize,
}

impl Dsu {
    pub fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
            count: n,
        }
    }

    /// Представитель множества, в котором лежит `x`.
    pub fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]]; // сжатие пути вдвое
            x = self.parent[x];
        }
        x
    }

    /// Возвращает `true`, если множества действительно объединились (были разными).
    pub fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return false;
        }
        self.count -= 1;
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else {
            self.parent[rb] = ra;
            if self.rank[ra] == self.rank[rb] {
                self.rank[ra] += 1;
            }
        }
        true
    }

    /// Текущее число множеств.
    pub fn count(&self) -> usize {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // граф: 0 - 1 - 2, 0 - 3, 3 - 2
    fn edges(v: &usize) -> Vec<usize> {
        match v {
            0 => vec![1, 3],
            1 => vec![0, 2],
            2 => vec![1],
            3 => vec![0, 2],
            _ => vec![],
        }
    }

    #[test]
    fn bfs_counts_edges() {
        let d = bfs(0usize, edges);
        assert_eq!((d[&0], d[&1], d[&2], d[&3]), (0, 1, 2, 1));
        let d = bfs_multi(&[0usize, 2], edges);
        assert_eq!((d[&1], d[&3]), (1, 1));

        // #203: дубликаты стартов дедуплицируются
        let mut calls = 0usize;
        let d_dup = bfs_multi(&[1usize, 1, 1], |v| {
            calls += 1;
            if *v == 1 { vec![2] } else { vec![] }
        });
        assert_eq!(calls, 2);
        assert_eq!(d_dup[&1], 0);
        assert_eq!(d_dup[&2], 1);
    }

    #[test]
    fn bfs_path_is_shortest() {
        assert_eq!(bfs_path(0usize, 2, edges), Some(vec![0, 1, 2]));
        assert_eq!(bfs_path(0usize, 9, edges), None);
    }

    #[test]
    fn dfs_visits_everything_once() {
        let order = dfs_preorder(0usize, edges);
        assert_eq!(order.len(), 4);
        assert_eq!(order[0], 0);
    }

    #[test]
    fn dfs_preorder_follows_depth_first_order() {
        let dag = |v: &usize| match v {
            0 => vec![1, 2, 3],
            1 => vec![3],
            _ => vec![],
        };
        assert_eq!(dfs_preorder(0usize, dag), vec![0, 1, 3, 2]);
    }

    #[test]
    fn dijkstra_respects_weights() {
        // 0 -> 1 (вес 1), 1 -> 2 (вес 1), 0 -> 2 (вес 5): кратчайший путь идёт через 1
        let w = |v: &usize| match v {
            0 => vec![(1, 1), (2, 5)],
            1 => vec![(2, 1)],
            _ => vec![],
        };
        assert_eq!(dijkstra(0usize, w)[&2], 2);
    }

    #[test]
    fn toposort_orders_and_detects_cycles() {
        // DAG: 0 -> 1, 0 -> 2, 1 -> 3, 2 -> 3
        let dag = |v: &usize| match v {
            0 => vec![1, 2],
            1 | 2 => vec![3],
            _ => vec![],
        };
        let order = toposort(&[3usize, 2, 1, 0], dag).unwrap();
        assert_eq!(order.len(), 4);
        assert_eq!(order[0], 0);
        assert_eq!(order[3], 3);
        let cycle = |v: &usize| if *v == 0 { vec![1] } else { vec![0] };
        assert!(toposort(&[0usize, 1], cycle).is_none());
    }

    #[test]
    fn dijkstra_handles_i64_max_and_validates_weights() {
        let max_edge = |v: &usize| if *v == 0 { vec![(1, i64::MAX)] } else { vec![] };
        let dist = dijkstra(0usize, max_edge);
        assert_eq!(dist.get(&1), Some(&i64::MAX));

        assert!(
            std::panic::catch_unwind(|| {
                let neg = |v: &usize| if *v == 0 { vec![(1, -1)] } else { vec![] };
                let _ = dijkstra(0usize, neg);
            })
            .is_err()
        );

        assert!(
            std::panic::catch_unwind(|| {
                let ovf = |v: &usize| match v {
                    0 => vec![(1, i64::MAX)],
                    1 => vec![(2, 1)],
                    _ => vec![],
                };
                let _ = dijkstra(0usize, ovf);
            })
            .is_err()
        );
    }

    #[test]
    fn toposort_ignores_external_neighbors() {
        let dag = |v: &usize| match v {
            0 => vec![1, 99],
            1 => vec![99, 100],
            _ => vec![],
        };
        assert_eq!(toposort(&[1usize, 0], dag), Some(vec![0, 1]));
    }

    #[test]
    fn dsu_unions() {
        let mut d = Dsu::new(4);
        assert!(d.union(0, 1));
        assert!(d.union(2, 3));
        assert!(!d.union(1, 0));
        assert_eq!(d.count(), 2);
        assert_eq!(d.find(0), d.find(1));
        assert_ne!(d.find(0), d.find(2));
        d.union(0, 3);
        assert_eq!(d.count(), 1);
    }
}

#[test]
fn repeated_nodes_are_not_cycles() {
    assert_eq!(
        toposort(&[1, 2, 2, 1], |n| if *n == 1 { vec![2] } else { vec![] }),
        Some(vec![1, 2])
    );
    assert_eq!(toposort(&[1, 1], |_| vec![1]), None);
}
