//! Сетка символов: координаты, соседи, лучи, повороты, клеточные автоматы.
//!
//! Соглашение: `(x, y)` — столбец и строка, `y` растёт вниз (как в тексте ввода).
//! Координаты знаковые (`i64`), чтобы сосед «за краем» не переполнялся, а граница
//! проверялась одним вызовом `in_bounds`.

/// 4-связные смещения: вверх, вниз, влево, вправо.
pub const DIRS4: [(i64, i64); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

/// 8-связные смещения: стороны и диагонали.
pub const DIRS8: [(i64, i64); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

/// Прямоугольная сетка символов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    cells: Vec<char>,
}

impl Grid {
    /// Строит сетку из строк; короткие строки дополняются пробелами.
    pub fn new(lines: &[&str]) -> Self {
        let h = lines.len();
        let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let mut cells = vec![' '; w * h];
        for (y, line) in lines.iter().enumerate() {
            for (x, c) in line.chars().enumerate() {
                cells[y * w + x] = c;
            }
        }
        Self { w, h, cells }
    }

    pub fn in_bounds(&self, x: i64, y: i64) -> bool {
        usize::try_from(x).is_ok_and(|ux| ux < self.w)
            && usize::try_from(y).is_ok_and(|uy| uy < self.h)
    }

    fn index(&self, x: i64, y: i64) -> usize {
        y as usize * self.w + x as usize
    }

    /// Клетка; за пределами сетки — `default` (освобождает от проверок границ).
    pub fn get(&self, x: i64, y: i64, default: char) -> char {
        if self.in_bounds(x, y) {
            self.cells[self.index(x, y)]
        } else {
            default
        }
    }

    pub fn set(&mut self, x: i64, y: i64, c: char) {
        assert!(self.in_bounds(x, y), "set за пределами сетки: ({x}, {y})");
        let i = self.index(x, y);
        self.cells[i] = c;
    }

    /// Все позиции символа `c`, построчно сверху вниз.
    pub fn find_all(&self, c: char) -> Vec<(i64, i64)> {
        (0..self.h as i64)
            .flat_map(|y| (0..self.w as i64).map(move |x| (x, y)))
            .filter(|&(x, y)| self.get(x, y, ' ') == c)
            .collect()
    }

    /// Первая позиция символа `c` или `None`, если его нет.
    pub fn find(&self, c: char) -> Option<(i64, i64)> {
        self.find_all(c).into_iter().next()
    }

    /// Число клеток с символом `c`.
    pub fn count(&self, c: char) -> i64 {
        self.cells.iter().filter(|&&x| x == c).count() as i64
    }

    /// Текстовое представление для отладки.
    pub fn show(&self) -> String {
        (0..self.h)
            .map(|y| {
                self.cells[y * self.w..(y + 1) * self.w]
                    .iter()
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Соседи `(x, y)` внутри сетки: 4-связные.
pub fn neighbors4(g: &Grid, p: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    DIRS4
        .iter()
        .filter_map(move |&(dx, dy)| Some((p.0.checked_add(dx)?, p.1.checked_add(dy)?)))
        .filter(|&(x, y)| g.in_bounds(x, y))
}

/// Соседи `(x, y)` внутри сетки: 8-связные.
pub fn neighbors8(g: &Grid, p: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    DIRS8
        .iter()
        .filter_map(move |&(dx, dy)| Some((p.0.checked_add(dx)?, p.1.checked_add(dy)?)))
        .filter(|&(x, y)| g.in_bounds(x, y))
}

/// Поворот направления на 90°. `right = true` — по часовой стрелке на экране (y растёт вниз).
pub fn turn(d: (i64, i64), right: bool) -> (i64, i64) {
    if right { (-d.1, d.0) } else { (d.1, -d.0) }
}

/// Клетки по лучу из `(x, y)` в направлении `d` до края сетки.
pub fn ray(g: &Grid, p: (i64, i64), d: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    let mut cur = if d == (0, 0) {
        None
    } else {
        p.0.checked_add(d.0).zip(p.1.checked_add(d.1))
    };
    std::iter::from_fn(move || {
        let pos = cur?;
        if g.in_bounds(pos.0, pos.1) {
            cur = pos.0.checked_add(d.0).zip(pos.1.checked_add(d.1));
            Some(pos)
        } else {
            None
        }
    })
}

/// Число клеток `c` в округе `(x, y)` в пределах сетки; `diag` — учитывать диагонали.
pub fn count_around(g: &Grid, p: (i64, i64), c: char, diag: bool) -> i64 {
    let dirs: &[(i64, i64)] = if diag { &DIRS8 } else { &DIRS4 };
    dirs.iter()
        .filter(|&&(dx, dy)| {
            let Some(x) = p.0.checked_add(dx) else {
                return false;
            };
            let Some(y) = p.1.checked_add(dy) else {
                return false;
            };
            g.in_bounds(x, y) && g.get(x, y, ' ') == c
        })
        .count() as i64
}

/// Один шаг клеточного автомата: каждая новая клетка вычисляется по СТАРОЙ сетке,
/// все клетки меняются одновременно.
pub fn step_grid(g: &Grid, f: impl Fn(&Grid, (i64, i64), char) -> char) -> Grid {
    let mut out = g.clone();
    for y in 0..g.h as i64 {
        for x in 0..g.w as i64 {
            let c = g.get(x, y, ' ');
            out.set(x, y, f(g, (x, y), c));
        }
    }
    out
}

/// Связные области одинакового символа (4-связность): список множеств клеток.
pub fn regions4(g: &Grid) -> Vec<Vec<(i64, i64)>> {
    let mut seen = vec![false; g.w * g.h];
    let mut out = Vec::new();
    for y in 0..g.h as i64 {
        for x in 0..g.w as i64 {
            if seen[g.index(x, y)] {
                continue;
            }
            let c = g.get(x, y, ' ');
            let mut region = Vec::new();
            let mut stack = vec![(x, y)];
            seen[g.index(x, y)] = true;
            while let Some(p) = stack.pop() {
                region.push(p);
                for n in neighbors4(g, p) {
                    if !seen[g.index(n.0, n.1)] && g.get(n.0, n.1, ' ') == c {
                        seen[g.index(n.0, n.1)] = true;
                        stack.push(n);
                    }
                }
            }
            out.push(region);
        }
    }
    out
}

/// Поворот матрицы на 90° по часовой стрелке.
pub fn rotate_cw<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    let h = m.len();
    let w = m.first().map_or(0, Vec::len);
    (0..w)
        .map(|x| (0..h).rev().map(|y| m[y][x].clone()).collect())
        .collect()
}

/// Транспонирование матрицы (строки становятся столбцами).
pub fn transpose<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    let h = m.len();
    let w = m.first().map_or(0, Vec::len);
    (0..w)
        .map(|x| (0..h).map(|y| m[y][x].clone()).collect())
        .collect()
}

/// Транспонирование текстовых строк: удобно обрабатывать ввод по столбцам.
pub fn transpose_lines(lines: &[&str]) -> Vec<String> {
    let rows: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    transpose(&rows)
        .into_iter()
        .map(|col| col.into_iter().collect())
        .collect()
}

/// Отражение матрицы по горизонтали (каждая строка наоборот).
pub fn flip_h<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    m.iter()
        .map(|row| row.iter().rev().cloned().collect())
        .collect()
}

/// Расстояние городских кварталов: `|dx| + |dy|`.
pub fn manhattan(a: (i64, i64), b: (i64, i64)) -> i64 {
    let dist = u128::from(a.0.abs_diff(b.0)) + u128::from(a.1.abs_diff(b.1));
    i64::try_from(dist).expect("manhattan: расстояние не помещается в i64")
}

/// Клетки прямой от `a` до `b` включительно (горизонталь, вертикаль или диагональ 45°).
pub fn line_cells(a: (i64, i64), b: (i64, i64)) -> Vec<(i64, i64)> {
    let adx = a.0.abs_diff(b.0);
    let ady = a.1.abs_diff(b.1);
    assert!(
        adx == 0 || ady == 0 || adx == ady,
        "line_cells поддерживает только горизонтали, вертикали и диагонали 45°: {a:?} -> {b:?}"
    );
    let dx = (i128::from(b.0) - i128::from(a.0)).signum() as i64;
    let dy = (i128::from(b.1) - i128::from(a.1)).signum() as i64;
    let steps = i64::try_from(adx.max(ady)).expect("line_cells: отрезок слишком длинный");
    (0..=steps).map(|i| (a.0 + dx * i, a.1 + dy * i)).collect()
}

/// Точка пересечения отрезков `ab` и `cd` или `None` (параллельны или не пересекаются).
pub fn intersect(a: (i64, i64), b: (i64, i64), c: (i64, i64), d: (i64, i64)) -> Option<(f64, f64)> {
    let r = (
        i128::from(b.0) - i128::from(a.0),
        i128::from(b.1) - i128::from(a.1),
    );
    let s = (
        i128::from(d.0) - i128::from(c.0),
        i128::from(d.1) - i128::from(c.1),
    );
    let cross = |p: (i128, i128), q: (i128, i128)| -> i128 {
        p.0.checked_mul(q.1)
            .and_then(|lhs| p.1.checked_mul(q.0).and_then(|rhs| lhs.checked_sub(rhs)))
            .expect("intersect: переполнение координат")
    };
    let denom = cross(r, s);
    if denom == 0 {
        return None;
    }
    let ac = (
        i128::from(c.0) - i128::from(a.0),
        i128::from(c.1) - i128::from(a.1),
    );
    let t_num = cross(ac, s);
    let u_num = cross(ac, r);
    let in_unit = |num: i128| {
        if denom > 0 {
            (0..=denom).contains(&num)
        } else {
            (denom..=0).contains(&num)
        }
    };
    if in_unit(t_num) && in_unit(u_num) {
        let t = t_num as f64 / denom as f64;
        Some((a.0 as f64 + t * r.0 as f64, a.1 as f64 + t * r.1 as f64))
    } else {
        None
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn distances_and_lines() {
        assert_eq!(manhattan((0, 0), (3, 4)), 7);
        assert_eq!(
            line_cells((1, 1), (4, 1)),
            vec![(1, 1), (2, 1), (3, 1), (4, 1)]
        );
        assert_eq!(line_cells((0, 0), (2, 2)), vec![(0, 0), (1, 1), (2, 2)]);
        assert_eq!(line_cells((3, 1), (1, 3)), vec![(3, 1), (2, 2), (1, 3)]);
        assert_eq!(line_cells((2, 2), (2, 2)), vec![(2, 2)]);
        assert!(std::panic::catch_unwind(|| line_cells((0, 0), (4, 1))).is_err());
        assert!(
            std::panic::catch_unwind(|| manhattan(
                (-6_000_000_000_000_000_000, 0),
                (6_000_000_000_000_000_000, 0)
            ))
            .is_err()
        );
    }

    #[test]
    fn segments_cross() {
        let hit = intersect((0, 0), (2, 2), (0, 2), (2, 0)).unwrap();
        assert!((hit.0 - 1.0).abs() < 1e-9 && (hit.1 - 1.0).abs() < 1e-9);
        assert_eq!(intersect((0, 0), (1, 1), (2, 2), (3, 3)), None); // параллельны
        assert_eq!(intersect((0, 0), (1, 0), (3, 0), (4, 0)), None); // на одной прямой, не пересекаются
        assert_eq!(intersect((0, 0), (1, 0), (5, -1), (5, 1)), None); // вне отрезков
        // #150: масштаб 10^8 не даёт ложного пересечения и i64::MIN..i64::MAX не паникует
        assert_eq!(
            intersect(
                (0, 0),
                (100_000_000, 0),
                (100_000_000, -1),
                (100_000_001, 999_999_999),
            ),
            None
        );
        assert!(intersect((i64::MIN, 0), (i64::MAX, 0), (0, -1), (0, 1)).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Grid {
        Grid::new(&["S.#", "...", "#.E"])
    }

    #[test]
    fn grid_basics() {
        let mut g = sample();
        assert_eq!((g.w, g.h), (3, 3));
        assert_eq!(g.get(0, 0, '?'), 'S');
        assert_eq!(g.get(-1, 0, '?'), '?');
        assert_eq!(g.get(5, 5, '?'), '?');
        assert!(!g.in_bounds(1i64 << 32, 0));
        assert!(!g.in_bounds(0, 1i64 << 32));
        assert_eq!(neighbors4(&g, (i64::MAX, 0)).count(), 0);
        assert_eq!(neighbors8(&g, (i64::MIN, i64::MAX)).count(), 0);
        assert_eq!(g.find('E'), Some((2, 2)));
        assert_eq!(g.find_all('#'), vec![(2, 0), (0, 2)]);
        assert_eq!(g.count('.'), 5);
        g.set(1, 1, 'X');
        assert_eq!(g.show(), "S.#\n.X.\n#.E");
    }

    #[test]
    fn neighbors_respect_bounds() {
        let g = sample();
        let n: Vec<_> = neighbors4(&g, (0, 0)).collect();
        assert_eq!(n, vec![(0, 1), (1, 0)]);
        assert_eq!(neighbors4(&g, (1, 1)).count(), 4);
        assert_eq!(neighbors8(&g, (1, 1)).count(), 8);
        assert_eq!(neighbors8(&g, (0, 0)).count(), 3);
    }

    #[test]
    fn turn_rotates_90_degrees() {
        assert_eq!(turn((1, 0), true), (0, 1)); // вправо -> вниз
        assert_eq!(turn((0, 1), true), (-1, 0)); // вниз -> влево
        assert_eq!(turn((1, 0), false), (0, -1)); // вправо -> вверх
    }

    #[test]
    fn ray_walks_to_the_edge() {
        let g = sample();
        let seen: Vec<_> = ray(&g, (0, 0), (1, 0)).collect();
        assert_eq!(seen, vec![(1, 0), (2, 0)]);
        assert_eq!(ray(&g, (0, 0), (1, 1)).count(), 2);
        assert_eq!(ray(&g, (2, 2), (1, 1)).count(), 0);
        assert_eq!(ray(&g, (0, 0), (0, 0)).take(5).count(), 0);
        assert_eq!(ray(&g, (i64::MAX, 0), (1, 0)).count(), 0);
        assert_eq!(count_around(&g, (i64::MAX, 0), '.', true), 0);
    }

    #[test]
    fn count_around_and_step() {
        let g = sample(); // '#' стоят на диагоналях от центра
        assert_eq!(count_around(&g, (1, 1), '#', false), 0);
        assert_eq!(count_around(&g, (1, 1), '#', true), 2);
        assert_eq!(count_around(&g, (0, 0), '.', true), 3); // правый, нижний и диагональный
        // правило «пустая клетка с двумя занятыми соседями по диагонали заполняется»
        let next = step_grid(&g, |g, p, c| {
            if c == '.' && count_around(g, p, '#', true) >= 2 {
                '#'
            } else {
                c
            }
        });
        assert_eq!(next.get(1, 1, '?'), '#');
        assert_eq!(next.get(0, 0, '?'), 'S'); // старая сетка не меняется во время шага
    }

    #[test]
    fn regions_split_by_symbol() {
        let g = Grid::new(&["aab", "aab", "ccb"]);
        let mut sizes: Vec<usize> = regions4(&g).iter().map(Vec::len).collect();
        sizes.sort();
        assert_eq!(sizes, vec![2, 3, 4]);
    }

    #[test]
    fn matrix_ops() {
        let m = vec![vec![1, 2, 3], vec![4, 5, 6]];
        assert_eq!(rotate_cw(&m), vec![vec![4, 1], vec![5, 2], vec![6, 3]]);
        assert_eq!(transpose(&m), vec![vec![1, 4], vec![2, 5], vec![3, 6]]);
        assert_eq!(flip_h(&m), vec![vec![3, 2, 1], vec![6, 5, 4]]);
        assert_eq!(transpose_lines(&["abc", "def"]), vec!["ad", "be", "cf"]);
    }
}
