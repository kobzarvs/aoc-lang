//! Сетка: прямоугольник символов с координатами «столбец, строка» и обходами.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

use crate::rt::fail;
use crate::show::Show;

/// Направление на север (вверх, `y - 1`).
pub fn north() -> (i64, i64) {
    (0, -1)
}

/// Направление на восток (вправо, `x + 1`).
pub fn east() -> (i64, i64) {
    (1, 0)
}

/// Направление на юг (вниз, `y + 1`).
pub fn south() -> (i64, i64) {
    (0, 1)
}

/// Направление на запад (влево, `x - 1`).
pub fn west() -> (i64, i64) {
    (-1, 0)
}

/// Поворот на 90° против часовой стрелки (ось `y` направлена вниз).
pub fn turn_left(d: (i64, i64)) -> (i64, i64) {
    (d.1, d.0.wrapping_neg())
}

/// Поворот на 90° по часовой стрелке (ось `y` направлена вниз).
pub fn turn_right(d: (i64, i64)) -> (i64, i64) {
    (d.1.wrapping_neg(), d.0)
}

/// Разворот на 180°.
pub fn turn_back(d: (i64, i64)) -> (i64, i64) {
    (d.0.wrapping_neg(), d.1.wrapping_neg())
}

fn try_manhattan2(a: (i64, i64), b: (i64, i64)) -> Result<i64, &'static str> {
    let total = u128::from(a.0.abs_diff(b.0)) + u128::from(a.1.abs_diff(b.1));
    i64::try_from(total).map_err(|_| "manhattan: расстояние не помещается в i64")
}

/// Манхэттенское расстояние на плоскости с контролем переполнения `i64`.
pub fn manhattan2_at(a: (i64, i64), b: (i64, i64), line: u32) -> i64 {
    try_manhattan2(a, b).unwrap_or_else(|message| fail(line, message))
}

/// Манхэттенское расстояние на плоскости.
pub fn manhattan2(a: (i64, i64), b: (i64, i64)) -> i64 {
    manhattan2_at(a, b, 0)
}

fn try_manhattan3(a: (i64, i64, i64), b: (i64, i64, i64)) -> Result<i64, &'static str> {
    let total = u128::from(a.0.abs_diff(b.0))
        + u128::from(a.1.abs_diff(b.1))
        + u128::from(a.2.abs_diff(b.2));
    i64::try_from(total).map_err(|_| "manhattan: расстояние не помещается в i64")
}

/// Манхэттенское расстояние в трёхмерном пространстве с контролем переполнения `i64`.
pub fn manhattan3_at(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> i64 {
    try_manhattan3(a, b).unwrap_or_else(|message| fail(line, message))
}

/// Манхэттенское расстояние в трёхмерном пространстве.
pub fn manhattan3(a: (i64, i64, i64), b: (i64, i64, i64)) -> i64 {
    manhattan3_at(a, b, 0)
}

/// Смещения: четыре направления (`DIRS4`).
pub fn dirs4() -> Vec<(i64, i64)> {
    vec![(0, -1), (1, 0), (0, 1), (-1, 0)]
}

/// Смещения: восемь направлений (`DIRS8`).
pub fn dirs8() -> Vec<(i64, i64)> {
    vec![
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ]
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Grid {
    cells: Vec<char>,
    pub w: usize,
    pub h: usize,
}

impl Grid {
    pub fn from_lines(lines: &[String], line: u32) -> Grid {
        Self::try_from_lines(lines).unwrap_or_else(|message| fail(line, message))
    }

    fn checked_grid_total(w: usize, h: usize) -> Result<usize, String> {
        w.checked_mul(h)
            .ok_or_else(|| "размер сетки слишком велик".to_string())
    }

    fn try_from_lines(lines: &[String]) -> Result<Grid, String> {
        let w = lines.first().map(|line| line.chars().count()).unwrap_or(0);
        let h = lines.len();
        for text in lines {
            let row_len = text.chars().count();
            if row_len != w {
                return Err(format!(
                    "сетка не прямоугольна: строка из {row_len} символов там, где остальные по {w}"
                ));
            }
        }
        let total = Self::checked_grid_total(w, h)?;
        let mut cells = Vec::with_capacity(total);
        for text in lines {
            cells.extend(text.chars());
        }
        Ok(Grid { cells, w, h })
    }

    /// Сетка из целого текста: по строкам, без завершающего перевода.
    pub fn from_text(text: &str, line: u32) -> Grid {
        let lines: Vec<String> = text.lines().map(String::from).collect();
        Grid::from_lines(&lines, line)
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    fn coords(&self, x: i64, y: i64) -> Option<(usize, usize)> {
        let ux = usize::try_from(x).ok()?;
        let uy = usize::try_from(y).ok()?;
        if ux < self.w && uy < self.h {
            Some((ux, uy))
        } else {
            None
        }
    }

    fn try_index(&self, x: i64, y: i64) -> Result<usize, String> {
        let Some((ux, uy)) = self.coords(x, y) else {
            return Err(format!(
                "координаты ({x}, {y}) вне сетки {}×{}",
                self.w, self.h
            ));
        };
        Ok(uy * self.w + ux)
    }

    fn index(&self, x: i64, y: i64, line: u32) -> usize {
        self.try_index(x, y)
            .unwrap_or_else(|message| fail(line, message))
    }

    pub fn get(&self, x: i64, y: i64, line: u32) -> char {
        self.cells[self.index(x, y, line)]
    }

    pub fn set(&mut self, x: i64, y: i64, value: char, line: u32) {
        let at = self.index(x, y, line);
        self.cells[at] = value;
    }

    /// Есть ли клетка с такими координатами.
    pub fn has(&self, x: i64, y: i64) -> bool {
        self.coords(x, y).is_some()
    }

    /// Символ по координатам или пробел за пределами сетки.
    pub fn at(&self, x: i64, y: i64) -> char {
        if let Some((ux, uy)) = self.coords(x, y) {
            self.cells[uy * self.w + ux]
        } else {
            ' '
        }
    }

    /// Символ по координатам или `default` за пределами сетки.
    pub fn get_or(&self, x: i64, y: i64, default: char) -> char {
        if let Some((ux, uy)) = self.coords(x, y) {
            self.cells[uy * self.w + ux]
        } else {
            default
        }
    }

    /// Единственная позиция символа в сетке; отсутствие или больше одного вхождения останавливает программу.
    pub fn only(&self, value: char, line: u32) -> (i64, i64) {
        self.try_only(value)
            .unwrap_or_else(|message| fail(line, message))
    }

    fn try_only(&self, value: char) -> Result<(i64, i64), String> {
        let mut found: Option<(i64, i64)> = None;
        let mut count = 0usize;
        for (i, &c) in self.cells.iter().enumerate() {
            if c == value {
                count += 1;
                if found.is_none() {
                    found = Some(((i % self.w) as i64, (i / self.w) as i64));
                }
            }
        }
        match (found, count) {
            (Some(pos), 1) => Ok(pos),
            (_, 0) => Err(format!("в сетке нет символа «{value}»")),
            (_, n) => Err(format!(
                "в сетке {n} вхождений символа «{value}», ожидалось ровно одно"
            )),
        }
    }

    /// Первая позиция символа (построчно) или `None`.
    pub fn find(&self, value: char) -> Option<(i64, i64)> {
        self.cells
            .iter()
            .enumerate()
            .find(|&(_, &c)| c == value)
            .map(|(i, _)| ((i % self.w) as i64, (i / self.w) as i64))
    }

    pub fn find_all(&self, value: char) -> Vec<(i64, i64)> {
        self.cells
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c == value)
            .map(|(i, _)| ((i % self.w) as i64, (i / self.w) as i64))
            .collect()
    }

    pub fn count(&self, value: char) -> i64 {
        self.cells.iter().filter(|c| **c == value).count() as i64
    }

    /// Все позиции построчно.
    pub fn positions(&self) -> Vec<(i64, i64)> {
        (0..self.h as i64)
            .flat_map(|y| (0..self.w as i64).map(move |x| (x, y)))
            .collect()
    }

    /// Соседние позиции внутри сетки; `diag` учитывает диагонали.
    pub fn neighbors(&self, p: (i64, i64), diag: bool) -> Vec<(i64, i64)> {
        let (x, y) = p;
        let dirs = if diag { dirs8() } else { dirs4() };
        dirs.into_iter()
            .filter_map(|(dx, dy)| Some((x.checked_add(dx)?, y.checked_add(dy)?)))
            .filter(|&(nx, ny)| self.has(nx, ny))
            .collect()
    }

    pub fn rows(&self) -> Vec<String> {
        (0..self.h)
            .map(|y| self.cells[y * self.w..(y + 1) * self.w].iter().collect())
            .collect()
    }

    pub fn cols(&self) -> Vec<String> {
        self.transpose().rows()
    }

    pub fn show(&self) {
        for row in self.rows() {
            println!("{row}");
        }
    }

    /// Поворот по часовой стрелке.
    pub fn rotate(&self) -> Grid {
        let mut lines = Vec::with_capacity(self.w);
        for x in 0..self.w {
            let mut line = String::new();
            for y in (0..self.h).rev() {
                line.push(self.at(x as i64, y as i64));
            }
            lines.push(line);
        }
        Grid::from_lines(&lines, 0)
    }

    /// Отражение: строки в обратном порядке.
    pub fn flip(&self) -> Grid {
        let mut lines = self.rows();
        lines.reverse();
        Grid::from_lines(&lines, 0)
    }

    pub fn transpose(&self) -> Grid {
        let mut lines = Vec::with_capacity(self.w);
        for x in 0..self.w {
            let mut line = String::new();
            for y in 0..self.h {
                line.push(self.at(x as i64, y as i64));
            }
            lines.push(line);
        }
        Grid::from_lines(&lines, 0)
    }

    /// Расстояния от старта: шаг из `a` в `b` разрешает `passable` (по умолчанию любой шаг).
    pub fn bfs<F>(
        &self,
        start: (i64, i64),
        passable: Option<F>,
        diag: bool,
    ) -> BTreeMap<(i64, i64), i64>
    where
        F: FnMut(&char, &char) -> bool,
    {
        let mut passable = passable;
        let mut dist = BTreeMap::new();
        if !self.has(start.0, start.1) {
            return dist;
        }
        dist.insert(start, 0);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            let d = dist[&p];
            for q in self.neighbors(p, diag) {
                if dist.contains_key(&q) {
                    continue;
                }
                let (a, b) = (self.at(p.0, p.1), self.at(q.0, q.1));
                if passable.as_mut().is_none_or(|f| f(&a, &b)) {
                    dist.insert(q, d + 1);
                    queue.push_back(q);
                }
            }
        }
        dist
    }

    /// Кратчайший путь списком позиций (включая начало и конец) или `None`.
    pub fn path<F>(
        &self,
        start: (i64, i64),
        goal: (i64, i64),
        passable: Option<F>,
        diag: bool,
    ) -> Option<Vec<(i64, i64)>>
    where
        F: FnMut(&char, &char) -> bool,
    {
        let mut passable = passable;
        if !self.has(start.0, start.1) || !self.has(goal.0, goal.1) {
            return None;
        }
        let mut prev: BTreeMap<(i64, i64), (i64, i64)> = BTreeMap::new();
        let mut seen: BTreeSet<(i64, i64)> = BTreeSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            if p == goal {
                let mut route = vec![p];
                while let Some(&before) = prev.get(route.last().expect("есть последний"))
                {
                    route.push(before);
                }
                route.reverse();
                return Some(route);
            }
            for q in self.neighbors(p, diag) {
                if seen.contains(&q) {
                    continue;
                }
                let (a, b) = (self.at(p.0, p.1), self.at(q.0, q.1));
                if passable.as_mut().is_none_or(|f| f(&a, &b)) {
                    seen.insert(q);
                    prev.insert(q, p);
                    queue.push_back(q);
                }
            }
        }
        None
    }

    /// Связные области одинакового символа.
    pub fn regions(&self, diag: bool) -> Vec<Vec<(i64, i64)>> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for p in self.positions() {
            if seen.contains(&p) {
                continue;
            }
            let value = self.at(p.0, p.1);
            let mut region = Vec::new();
            let mut queue = VecDeque::from([p]);
            seen.insert(p);
            while let Some(q) = queue.pop_front() {
                region.push(q);
                for r in self.neighbors(q, diag) {
                    if !seen.contains(&r) && self.at(r.0, r.1) == value {
                        seen.insert(r);
                        queue.push_back(r);
                    }
                }
            }
            out.push(region);
        }
        out
    }

    /// Расстояния от ближайшего из нескольких стартов; шаг из `a` в `b` разрешает `passable`.
    pub fn bfs_multi<F>(
        &self,
        starts: &[(i64, i64)],
        passable: Option<F>,
        diag: bool,
    ) -> BTreeMap<(i64, i64), i64>
    where
        F: FnMut(&char, &char) -> bool,
    {
        let mut passable = passable;
        let mut dist = BTreeMap::new();
        let mut queue = VecDeque::new();
        for &p in starts {
            if self.has(p.0, p.1) && !dist.contains_key(&p) {
                dist.insert(p, 0);
                queue.push_back(p);
            }
        }
        while let Some(p) = queue.pop_front() {
            let d = dist[&p];
            for q in self.neighbors(p, diag) {
                if dist.contains_key(&q) {
                    continue;
                }
                let (a, b) = (self.at(p.0, p.1), self.at(q.0, q.1));
                if passable.as_mut().is_none_or(|f| f(&a, &b)) {
                    dist.insert(q, d + 1);
                    queue.push_back(q);
                }
            }
        }
        dist
    }

    /// Дейкстра по сетке: `cost(a, b)` возвращает вес перехода или `None`, если шаг запрещён.
    pub fn dijkstra<F>(
        &self,
        start: (i64, i64),
        mut cost: F,
        diag: bool,
        line: u32,
    ) -> BTreeMap<(i64, i64), i64>
    where
        F: FnMut(&char, &char) -> Option<i64>,
    {
        self.try_dijkstra(start, &mut cost, diag)
            .unwrap_or_else(|message| fail(line, message))
    }

    fn try_dijkstra<F>(
        &self,
        start: (i64, i64),
        mut cost: F,
        diag: bool,
    ) -> Result<BTreeMap<(i64, i64), i64>, String>
    where
        F: FnMut(&char, &char) -> Option<i64>,
    {
        if !self.has(start.0, start.1) {
            return Ok(BTreeMap::new());
        }
        let mut dist = BTreeMap::from([(start, 0i128)]);
        let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
        while let Some(Reverse((d, p))) = queue.pop() {
            if dist.get(&p).is_some_and(|&cur| d > cur) {
                continue;
            }
            let a = self.at(p.0, p.1);
            for q in self.neighbors(p, diag) {
                let b = self.at(q.0, q.1);
                let Some(weight) = cost(&a, &b) else {
                    continue;
                };
                if weight < 0 {
                    return Err(format!(
                        "grid.dijkstra: отрицательный вес перехода {weight}"
                    ));
                }
                let candidate = d + i128::from(weight);
                if dist.get(&q).is_none_or(|&cur| candidate < cur) {
                    dist.insert(q, candidate);
                    queue.push(Reverse((candidate, q)));
                }
            }
        }
        crate::algo::result_distances(dist, "grid.dijkstra")
    }
}

impl Show for Grid {
    fn show(&self, out: &mut String) {
        out.push_str(&self.rows().join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Grid {
        Grid::from_text("Sabqponm\nabcryxxl\naccszExk\nacctuvwj\nabdefghi", 1)
    }

    /// Высота клетки: старт — уровень «a», вершина — уровень «z».
    fn elevation(c: char) -> i64 {
        match c {
            'S' => 'a' as i64,
            'E' => 'z' as i64,
            other => other as i64,
        }
    }

    #[test]
    fn reading_and_writing() {
        let mut g = Grid::from_lines(&["abc".to_string(), "def".to_string()], 1);
        assert_eq!((g.w, g.h), (3, 2));
        assert_eq!(g.get(1, 1, 1), 'e');
        g.set(0, 0, 'X', 1);
        assert_eq!(g.rows(), vec!["Xbc", "def"]);
        assert_eq!(g.cols(), vec!["Xd", "be", "cf"]);
        assert_eq!(g.find('f'), Some((2, 1)));
        assert_eq!(g.find('z'), None);
        assert_eq!(g.find_all('e'), vec![(1, 1)]);
        assert_eq!(g.count('X'), 1);
        assert_eq!(g.neighbors((1, 1), false), vec![(1, 0), (2, 1), (0, 1)]);
        assert_eq!(g.neighbors((0, 0), true), vec![(1, 0), (0, 1), (1, 1)]);
    }

    #[test]
    fn transforms_and_regions() {
        let g = Grid::from_text("abc\ndef", 1);
        assert_eq!(g.rotate().rows(), vec!["da", "eb", "fc"]);
        assert_eq!(g.flip().rows(), vec!["def", "abc"]);
        assert_eq!(g.transpose().rows(), vec!["ad", "be", "cf"]);
        assert_eq!(Grid::from_text("aab\nccb", 1).regions(false).len(), 3);
        assert_eq!(Grid::from_text("aab\nccb", 1).regions(true).len(), 3);
        assert_eq!(Grid::from_text("aa\nbb", 1).regions(false).len(), 2);
    }

    #[test]
    fn the_maze_from_the_condition() {
        // Advent of Code 2022, день 12: от S до E — 31 шаг, от любого «a» — 29
        let g = sample();
        let (start, goal) = (g.find('S').expect("S"), g.find('E').expect("E"));
        let climb = |a: &char, b: &char| elevation(*b) - elevation(*a) <= 1;
        let route = g
            .path(start, goal, Some(|a: &char, b: &char| climb(a, b)), false)
            .expect("путь есть");
        assert_eq!(route.len() as i64 - 1, 31);
        let dist = g.bfs(goal, Some(|a: &char, b: &char| climb(b, a)), false);
        assert_eq!(dist[&start], 31);
        let best = g
            .find_all('a')
            .into_iter()
            .filter_map(|p| g.path(p, goal, Some(|a: &char, b: &char| climb(a, b)), false))
            .map(|route| route.len() as i64 - 1)
            .min();
        assert_eq!(best, Some(29));
    }

    #[test]
    fn grid_derives_ord_hash_debug_and_find_without_positions() {
        use std::collections::HashSet;

        let empty = Grid::default();
        assert_eq!(empty.find('a'), None);
        assert!(empty.find_all('a').is_empty());

        let g1 = Grid::from_text("aba\nbab", 1);
        let g2 = Grid::from_text("bab\naba", 1);
        assert_eq!(g1.find('b'), Some((1, 0)));
        assert_eq!(g1.find_all('b'), vec![(1, 0), (0, 1), (2, 1)]);
        assert!(g1 < g2);
        assert!(!format!("{g1:?}").is_empty());

        let ordered: BTreeSet<Grid> = BTreeSet::from([g2.clone(), g1.clone()]);
        assert_eq!(ordered.len(), 2);
        let hashed: HashSet<Grid> = HashSet::from([g1, g2]);
        assert_eq!(hashed.len(), 2);
    }

    #[test]
    fn directions_turns_and_manhattan() {
        assert_eq!(north(), (0, -1));
        assert_eq!(east(), (1, 0));
        assert_eq!(south(), (0, 1));
        assert_eq!(west(), (-1, 0));

        assert_eq!(turn_left(north()), west());
        assert_eq!(turn_left(west()), south());
        assert_eq!(turn_left(south()), east());
        assert_eq!(turn_left(east()), north());

        assert_eq!(turn_right(north()), east());
        assert_eq!(turn_right(east()), south());
        assert_eq!(turn_right(south()), west());
        assert_eq!(turn_right(west()), north());

        for d in [north(), east(), south(), west()] {
            assert_eq!(turn_left(turn_right(d)), d);
            assert_eq!(turn_right(turn_right(d)), turn_back(d));
            assert_eq!(turn_back(turn_back(d)), d);
        }

        assert_eq!(manhattan2((1, -2), (-3, 4)), 10);
        assert_eq!(manhattan2((5, 5), (5, 5)), 0);
        assert_eq!(manhattan3((1, -2, 3), (-3, 4, -1)), 14);
        assert_eq!(manhattan3((0, 0, 0), (0, 0, 0)), 0);
    }

    #[test]
    fn only_get_or_bfs_multi_and_dijkstra() {
        let g = sample();
        assert_eq!(g.only('S', 1), (0, 0));
        assert_eq!(g.only('E', 1), (5, 2));
        assert!(g.try_only('Z').is_err());
        assert!(g.try_only('a').is_err());
        assert!(Grid::default().try_only('S').is_err());

        assert_eq!(g.get_or(0, 0, '?'), 'S');
        assert_eq!(g.get_or(-1, 0, '?'), '?');
        assert_eq!(g.get_or(99, 0, '#'), '#');
        assert_eq!(g.get_or(0, 99, '#'), '#');

        // AoC 2022 день 12, часть 2: одновременный старт из всех 'a' и 'S'
        let mut starts = g.find_all('a');
        starts.push(g.only('S', 1));
        starts.push((-1, -1)); // вне сетки — игнорируется
        let dist = g.bfs_multi(
            &starts,
            Some(|a: &char, b: &char| elevation(*b) - elevation(*a) <= 1),
            false,
        );
        assert_eq!(dist[&g.only('E', 1)], 29);

        let open = Grid::from_text("...\n...\n...", 1);
        let d4 = open.bfs_multi::<fn(&char, &char) -> bool>(&[(0, 0), (2, 2)], None, false);
        assert_eq!(d4[&(1, 1)], 2);
        let d8 = open.bfs_multi::<fn(&char, &char) -> bool>(&[(0, 0)], None, true);
        assert_eq!(d8[&(2, 2)], 2);

        // Взвешенная сетка: обход через дешёвые клетки выгоднее короткого пути через '9'
        let weighted = Grid::from_text("191\n1#1\n111", 1);
        let wd = weighted.dijkstra(
            (0, 0),
            |_, b| (*b != '#').then(|| (*b as i64) - ('0' as i64)),
            false,
            1,
        );
        assert_eq!(wd[&(0, 0)], 0);
        assert_eq!(wd[&(2, 0)], 6); // (0,0)->(0,1)->(0,2)->(1,2)->(2,2)->(2,1)->(2,0) = 6 < 9+1=10
        assert!(!wd.contains_key(&(1, 1)));
        assert!(
            weighted
                .dijkstra((-1, 0), |_, _| Some(1), false, 1)
                .is_empty()
        );
        assert!(
            weighted
                .try_dijkstra((0, 0), |_, _| Some(-1), false)
                .is_err()
        );

        let corridor = Grid::from_text("abc", 1);
        assert!(
            corridor
                .try_dijkstra((0, 0), |_, _| Some(i64::MAX), false)
                .is_err()
        );

        // Диагональная Дейкстра
        let wd8 = weighted.dijkstra(
            (0, 0),
            |_, b| (*b != '#').then(|| (*b as i64) - ('0' as i64)),
            true,
            1,
        );
        assert_eq!(wd8[&(2, 2)], 3); // (0,0)->(0,1)->(1,2)->(2,2) = 3 (через стену # нельзя)
    }

    #[test]
    fn ragged_overflow_and_large_coordinates() {
        let ragged = vec!["a".repeat(100_000), "b".to_string()];
        let err = Grid::try_from_lines(&ragged).expect_err("рваная сетка должна отклоняться");
        assert!(err.contains("сетка не прямоугольна"), "{err}");

        assert_eq!(
            Grid::checked_grid_total(usize::MAX, 2).unwrap_err(),
            "размер сетки слишком велик"
        );

        let g = Grid::from_text("ab\ncd", 1);
        let huge = 1i64 << 32;
        for (x, y) in [
            (huge, 0),
            (0, huge),
            (huge + 1, 1),
            (i64::MAX, 0),
            (i64::MIN, 0),
            (-1, 0),
        ] {
            assert!(!g.has(x, y), "({x}, {y}) не должно попадать в сетку");
            assert_eq!(g.at(x, y), ' ');
            assert_eq!(g.get_or(x, y, '?'), '?');
            assert!(g.try_index(x, y).is_err());
        }
        assert_eq!(g.try_index(1, 1), Ok(3));
        // NEW-B8: neighbors and turns must not overflow/panic on i64::MIN / i64::MAX in debug mode
        assert!(g.neighbors((i64::MAX, 0), false).is_empty());
        assert!(g.neighbors((i64::MIN, i64::MIN), true).is_empty());
        assert_eq!(turn_left((i64::MIN, i64::MIN)), (i64::MIN, i64::MIN));
        assert_eq!(turn_right((i64::MIN, i64::MIN)), (i64::MIN, i64::MIN));
        assert_eq!(turn_back((i64::MIN, i64::MIN)), (i64::MIN, i64::MIN));

        // NEW-B3: manhattan overflow detection
        assert_eq!(manhattan2_at((0, 0), (3, -4), 1), 7);
        assert_eq!(manhattan3_at((1, 2, 3), (-1, -2, -3), 1), 12);
        assert!(
            try_manhattan2(
                (-6_000_000_000_000_000_000, 0),
                (6_000_000_000_000_000_000, 0)
            )
            .is_err()
        );
        assert!(try_manhattan2((0, 0), (i64::MIN, 0)).is_err());
        assert!(
            try_manhattan3(
                (
                    4_000_000_000_000_000_000,
                    4_000_000_000_000_000_000,
                    4_000_000_000_000_000_000
                ),
                (0, 0, 0),
            )
            .is_err()
        );
    }
}
