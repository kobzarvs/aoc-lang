//! Обходы произвольных графов: вершины — любой тип-ключ, соседей возвращает стрелочная функция.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

use crate::rt::fail;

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
pub fn path<T: Ord + Clone>(
    start: T,
    goal: T,
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Option<Vec<T>> {
    if start == goal {
        return Some(vec![start]);
    }
    let mut prev: BTreeMap<T, T> = BTreeMap::new();
    let mut seen = BTreeSet::from([start.clone()]);
    let mut queue = VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        for w in neighbors(&v) {
            if !seen.insert(w.clone()) {
                continue;
            }
            prev.insert(w.clone(), v.clone());
            if w == goal {
                let mut route = vec![w];
                while let Some(before) = prev.get(route.last().expect("есть последний"))
                {
                    route.push(before.clone());
                }
                route.reverse();
                return Some(route);
            }
            queue.push_back(w);
        }
    }
    None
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
pub fn path_by<T: Ord + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<T>,
) -> Option<Vec<T>> {
    if is_goal(&start) {
        return Some(vec![start]);
    }
    let mut prev: BTreeMap<T, T> = BTreeMap::new();
    let mut seen = BTreeSet::from([start.clone()]);
    let mut queue = VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        for w in neighbors(&v) {
            if !seen.insert(w.clone()) {
                continue;
            }
            prev.insert(w.clone(), v.clone());
            if is_goal(&w) {
                let mut route = vec![w];
                while let Some(before) = prev.get(route.last().expect("есть последний"))
                {
                    route.push(before.clone());
                }
                route.reverse();
                return Some(route);
            }
            queue.push_back(w);
        }
    }
    None
}

/// Кратчайший взвешенный путь до первой достигнутой цели: `(стоимость, путь)` или `None`.
pub fn dijkstra_path<T: Ord + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_dijkstra_path(start, is_goal, neighbors).unwrap_or_else(|message| fail(line, message))
}

fn try_dijkstra_path<T: Ord + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
) -> Result<Option<(i64, Vec<T>)>, String> {
    let mut dist: BTreeMap<T, i128> = BTreeMap::from([(start.clone(), 0)]);
    let mut prev: BTreeMap<T, T> = BTreeMap::new();
    let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
    while let Some(Reverse((d, v))) = queue.pop() {
        if dist.get(&v).is_some_and(|&cur| d > cur) {
            continue;
        }
        if is_goal(&v) {
            let mut route = vec![v];
            while let Some(before) = prev.get(route.last().expect("есть последний")) {
                route.push(before.clone());
            }
            route.reverse();
            return Ok(Some((result_cost(d, "dijkstra_path")?, route)));
        }
        for (w, weight) in neighbors(&v) {
            if weight < 0 {
                return Err(format!("dijkstra_path: отрицательный вес ребра {weight}"));
            }
            let candidate = d + i128::from(weight);
            if dist.get(&w).is_none_or(|&cur| candidate < cur) {
                dist.insert(w.clone(), candidate);
                prev.insert(w.clone(), v.clone());
                queue.push(Reverse((candidate, w)));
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

/// Поиск A* с допустимой эвристикой `heuristic`: `(стоимость, путь)` или `None`.
pub fn astar<T: Ord + Clone>(
    start: T,
    is_goal: impl FnMut(&T) -> bool,
    neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    heuristic: impl FnMut(&T) -> i64,
    line: u32,
) -> Option<(i64, Vec<T>)> {
    try_astar(start, is_goal, neighbors, heuristic).unwrap_or_else(|message| fail(line, message))
}

fn try_astar<T: Ord + Clone>(
    start: T,
    mut is_goal: impl FnMut(&T) -> bool,
    mut neighbors: impl FnMut(&T) -> Vec<(T, i64)>,
    mut heuristic: impl FnMut(&T) -> i64,
) -> Result<Option<(i64, Vec<T>)>, String> {
    let mut g_score: BTreeMap<T, i128> = BTreeMap::from([(start.clone(), 0)]);
    let mut prev: BTreeMap<T, T> = BTreeMap::new();
    let f0 = i128::from(heuristic(&start).max(0));
    let mut open = BinaryHeap::from([Reverse((f0, 0i128, start))]);
    while let Some(Reverse((_, g, v))) = open.pop() {
        if g_score.get(&v).is_some_and(|&best| g > best) {
            continue;
        }
        if is_goal(&v) {
            let mut route = vec![v];
            while let Some(before) = prev.get(route.last().expect("есть последний")) {
                route.push(before.clone());
            }
            route.reverse();
            return Ok(Some((result_cost(g, "astar")?, route)));
        }
        for (w, weight) in neighbors(&v) {
            if weight < 0 {
                return Err(format!("astar: отрицательный вес ребра {weight}"));
            }
            let tentative_g = g + i128::from(weight);
            if g_score.get(&w).is_none_or(|&best| tentative_g < best) {
                let f = tentative_g + i128::from(heuristic(&w).max(0));
                g_score.insert(w.clone(), tentative_g);
                prev.insert(w.clone(), v.clone());
                open.push(Reverse((f, tentative_g, w)));
            }
        }
    }
    Ok(None)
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

/// Первый индекс в `[lo, hi)`, где монотонный предикат `pred` истинен, или `hi` (если `lo >= hi`, то `lo`).
pub fn bsearch(mut lo: i64, mut hi: i64, mut pred: impl FnMut(i64) -> bool) -> i64 {
    while lo < hi {
        let mid = (lo as i128 + (hi as i128 - lo as i128) / 2) as i64;
        if pred(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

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
}
