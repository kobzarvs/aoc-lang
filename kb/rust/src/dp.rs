//! Динамическое программирование: мемоизация, счёт путей в DAG, таблицы.

use std::collections::HashMap;

/// Мемоизация рекурсии: кэш живёт снаружи, ключ — состояние.
/// Здесь — число путей из вершины `v` в `goal` по рёбрам `edges` (граф без циклов).
/// Глубина стека пропорциональна длине пути. Для длинного пути используйте count_paths_dag.
/// Для любой задачи «значение от состояния» копируйте схему: проверил кэш → вычислил → записал.
pub fn count_paths_memo(edges: &[Vec<usize>], start: usize, goal: usize) -> i64 {
    fn go(v: usize, goal: usize, edges: &[Vec<usize>], memo: &mut HashMap<usize, i64>) -> i64 {
        if let Some(&r) = memo.get(&v) {
            return r;
        }
        let r = if v == goal {
            1
        } else {
            edges
                .get(v)
                .map_or(0, |ns| ns.iter().map(|&n| go(n, goal, edges, memo)).sum())
        };
        memo.insert(v, r);
        r
    }
    go(start, goal, edges, &mut HashMap::new())
}

/// Та же задача без рекурсии: вершины обрабатываются в обратном топологическом порядке.
/// Возвращает число путей в `goal` из каждой вершины `0..edges.len()`.
pub fn count_paths_dag(edges: &[Vec<usize>], goal: usize) -> Vec<i64> {
    let nodes: Vec<usize> = (0..edges.len()).collect();
    let order = crate::graph::toposort(&nodes, |&v| edges.get(v).cloned().unwrap_or_default())
        .expect("граф должен быть без циклов");
    let mut ways = vec![0i64; edges.len()];
    if let Some(slot) = ways.get_mut(goal) {
        *slot = 1;
    }
    for &v in order.iter().rev() {
        if v == goal {
            continue;
        }
        ways[v] = edges.get(v).map_or(0, |ns| {
            ns.iter()
                .map(|&n| ways.get(n).copied().unwrap_or_else(|| i64::from(n == goal)))
                .sum()
        });
    }
    ways
}

/// Минимальная сумма пути из левого верхнего угла в правый нижний (ходы вправо и вниз).
/// Образец табличного ДП: строка `d[x]` — ответ для текущей строки сетки.
pub fn min_path_sum(grid: &[Vec<i64>]) -> i64 {
    let w = grid[0].len();
    let mut d = vec![i64::MAX; w];
    for (y, row) in grid.iter().enumerate() {
        for (x, &c) in row.iter().enumerate() {
            d[x] = c + match (x, y) {
                (0, 0) => 0,
                (0, _) => d[x],          // прийти можно только сверху
                (_, 0) => d[x - 1],      // прийти можно только слева
                _ => d[x - 1].min(d[x]), // до обновления d[x] — это клетка сверху
            };
        }
    }
    d[w - 1]
}

/// Длина наибольшей строго возрастающей подпоследовательности за O(n log n).
pub fn lis_len(xs: &[i64]) -> usize {
    let mut tails: Vec<i64> = Vec::new(); // tails[k] — минимальный хвост подпоследовательности длины k+1
    for &x in xs {
        let i = tails.partition_point(|&t| t < x);
        if i == tails.len() {
            tails.push(x);
        } else {
            tails[i] = x;
        }
    }
    tails.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_paths_in_dag() {
        // 0 -> 1 -> 3, 0 -> 2 -> 3: два пути
        let edges = vec![vec![1, 2], vec![3], vec![3], vec![]];
        assert_eq!(count_paths_memo(&edges, 0, 3), 2);
        assert_eq!(count_paths_dag(&edges, 3), vec![2, 1, 1, 1]);
        assert_eq!(count_paths_dag(&edges, 0), vec![1, 0, 0, 0]);
        assert_eq!(count_paths_dag(&[vec![]], 5), vec![0]);
        assert_eq!(count_paths_dag(&[vec![5, 9], vec![]], 5), vec![1, 0]);
    }

    #[test]
    fn min_path_sum_on_grid() {
        let grid = vec![vec![1, 3, 1], vec![1, 5, 1], vec![4, 2, 1]];
        assert_eq!(min_path_sum(&grid), 7);
        assert_eq!(min_path_sum(&[vec![5]]), 5);
    }

    #[test]
    fn lis_length() {
        assert_eq!(lis_len(&[10, 9, 2, 5, 3, 7, 101, 18]), 4);
        assert_eq!(lis_len(&[]), 0);
        assert_eq!(lis_len(&[1, 1, 1]), 1);
    }
}
