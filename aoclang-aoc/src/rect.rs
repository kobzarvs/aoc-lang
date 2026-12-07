//! Быстрая проверка принадлежности точек прямоугольнику и 2D-индекс префиксных сумм.
//!
//! * Для одной точки `(x, y)` — прямые сравнения за `O(1)`.
//! * Для множества/списка точек — [`RectIndex`], автоматически выбирающий оптимальное
//!   хранилище:
//!   1. **Плотные 2D префиксные суммы** (`O(1)` на запрос), если ограничивающий прямоугольник мал.
//!   2. **2D префиксные суммы со сжатием координат** (`O(log U_x + log U_y)` на запрос),
//!      если матрица уникальных координат `(U_x + 1) * (U_y + 1)` умещается в бюджет памяти.
//!   3. **Merge Sort Tree** (`O(log² N)` на запрос, `O(N log N)` памяти) как защитный fallback
//!      для очень больших разреженных наборов точек.

use std::cell::{Cell, OnceCell};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::geom::AABox;
use crate::show::Show;

/// Предел числа ячеек матрицы 2D префиксных сумм (`4_000_000 * 4 Б ≈ 16 МиБ`).
const PREFIX_MAX_CELLS: usize = 4_000_000;
/// Порог, до которого плотная 2D-таблица (`O(1)` без бинпоиска) всегда предпочтительнее сжатой.
const DENSE_ALWAYS_CELLS: usize = 65_536;

/// Нормализованные включительные границы прямоугольника `[x_lo..=x_hi] × [y_lo..=y_hi]`.
/// При `border = true` границы включены, при `border = false` — строго внутри.
/// Возвращает `None`, если строгая внутренность пуста (или границы переполняются при сдвиге).
#[inline]
fn inclusive_bounds(a: (i64, i64), b: (i64, i64), border: bool) -> Option<(i64, i64, i64, i64)> {
    let (left, right) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
    let (top, bottom) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
    if border {
        Some((left, right, top, bottom))
    } else {
        let x_lo = left.checked_add(1)?;
        let x_hi = right.checked_sub(1)?;
        let y_lo = top.checked_add(1)?;
        let y_hi = bottom.checked_sub(1)?;
        if x_lo > x_hi || y_lo > y_hi {
            return None;
        }
        Some((x_lo, x_hi, y_lo, y_hi))
    }
}

/// Лежит ли одиночная точка `p` в прямоугольнике с противоположными углами `a` и `b`.
/// При `border = true` границы включены, при `border = false` — строго внутри.
#[inline]
pub fn in_rect_point(p: (i64, i64), a: (i64, i64), b: (i64, i64), border: bool) -> bool {
    let (left, right) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
    let (top, bottom) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
    if border {
        left <= p.0 && p.0 <= right && top <= p.1 && p.1 <= bottom
    } else {
        left < p.0 && p.0 < right && top < p.1 && p.1 < bottom
    }
}

/// Число совпадений для одиночной точки (`1` или `0`).
#[inline]
pub fn count_in_rect_point(p: (i64, i64), a: (i64, i64), b: (i64, i64), border: bool) -> i64 {
    i64::from(in_rect_point(p, a, b, border))
}

/// Есть ли хотя бы одна точка из среза внутри прямоугольника `(a, b)`.
pub fn in_rect_slice(pts: &[(i64, i64)], a: (i64, i64), b: (i64, i64), border: bool) -> bool {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return false;
    };
    pts.iter()
        .any(|&(x, y)| x_lo <= x && x <= x_hi && y_lo <= y && y <= y_hi)
}

/// Сколько точек из среза лежит внутри прямоугольника `(a, b)` (с учётом кратности).
pub fn count_in_rect_slice(pts: &[(i64, i64)], a: (i64, i64), b: (i64, i64), border: bool) -> i64 {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return 0;
    };
    let mut total = 0i64;
    for &(x, y) in pts {
        if x_lo <= x && x <= x_hi && y_lo <= y && y <= y_hi {
            total += 1;
        }
    }
    total
}

/// Есть ли хотя бы одна точка из множества внутри прямоугольника `(a, b)`.
pub fn in_rect_set(pts: &BTreeSet<(i64, i64)>, a: (i64, i64), b: (i64, i64), border: bool) -> bool {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return false;
    };
    pts.range((x_lo, y_lo)..=(x_hi, y_hi))
        .any(|&(_, y)| y_lo <= y && y <= y_hi)
}

/// Сколько точек из множества лежит внутри прямоугольника `(a, b)`.
pub fn count_in_rect_set(
    pts: &BTreeSet<(i64, i64)>,
    a: (i64, i64),
    b: (i64, i64),
    border: bool,
) -> i64 {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return 0;
    };
    pts.range((x_lo, y_lo)..=(x_hi, y_hi))
        .filter(|&&(_, y)| y_lo <= y && y <= y_hi)
        .count() as i64
}

#[inline]
pub fn in_rect_point_box(p: (i64, i64), r: &AABox<2>, border: bool) -> bool {
    r.contains_int([p.0, p.1], border)
}

#[inline]
pub fn count_in_rect_point_box(p: (i64, i64), r: &AABox<2>, border: bool) -> i64 {
    i64::from(r.contains_int([p.0, p.1], border))
}

#[inline]
pub fn in_rect_slice_box(pts: &[(i64, i64)], r: &AABox<2>, border: bool) -> bool {
    !r.is_empty() && in_rect_slice(pts, r.lo_tuple(), r.hi_tuple(), border)
}

#[inline]
pub fn count_in_rect_slice_box(pts: &[(i64, i64)], r: &AABox<2>, border: bool) -> i64 {
    if r.is_empty() {
        0
    } else {
        count_in_rect_slice(pts, r.lo_tuple(), r.hi_tuple(), border)
    }
}

#[inline]
pub fn in_rect_set_box(pts: &BTreeSet<(i64, i64)>, r: &AABox<2>, border: bool) -> bool {
    !r.is_empty() && in_rect_set(pts, r.lo_tuple(), r.hi_tuple(), border)
}

#[inline]
pub fn count_in_rect_set_box(pts: &BTreeSet<(i64, i64)>, r: &AABox<2>, border: bool) -> i64 {
    if r.is_empty() {
        0
    } else {
        count_in_rect_set(pts, r.lo_tuple(), r.hi_tuple(), border)
    }
}

/// Предвычисленный 2D-индекс точек для быстрых прямоугольных запросов.
#[derive(Clone, Debug, Default)]
pub struct RectIndex {
    len: usize,
    storage: Storage,
}

#[derive(Clone, Debug, Default)]
enum Storage {
    #[default]
    Empty,
    Dense {
        min_x: i64,
        max_x: i64,
        min_y: i64,
        max_y: i64,
        stride: usize,
        pref: Vec<u32>,
    },
    Compressed {
        xs: Vec<i64>,
        ys: Vec<i64>,
        stride: usize,
        pref: Vec<u32>,
    },
    MergeTree {
        xs: Vec<i64>,
        size: usize,
        tree: Vec<Vec<i64>>,
    },
}

impl RectIndex {
    /// Строит индекс из среза 2D-точек (кратность повторов сохраняется в `count`).
    pub fn from_slice(pts: &[(i64, i64)]) -> Self {
        Self::build(pts, PREFIX_MAX_CELLS)
    }

    /// Строит индекс из множества 2D-точек.
    pub fn from_set(pts: &BTreeSet<(i64, i64)>) -> Self {
        let buf: Vec<(i64, i64)> = pts.iter().copied().collect();
        Self::build(&buf, PREFIX_MAX_CELLS)
    }

    /// Внутренний конструктор с настраиваемым лимитом ячеек (удобно для тестирования fallback).
    fn build(pts: &[(i64, i64)], max_cells: usize) -> Self {
        if pts.is_empty() {
            return Self::default();
        }
        let len = pts.len();
        let mut xs = Vec::with_capacity(len);
        let mut ys = Vec::with_capacity(len);
        let mut min_x = pts[0].0;
        let mut max_x = pts[0].0;
        let mut min_y = pts[0].1;
        let mut max_y = pts[0].1;
        for &(x, y) in pts {
            xs.push(x);
            ys.push(y);
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
        }
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();

        let fits_u32 = u32::try_from(len).is_ok();
        let compressed_cells = (xs.len() + 1).checked_mul(ys.len() + 1);
        let dense_dims = (|| -> Option<(usize, usize, usize)> {
            let span_x = usize::try_from(i128::from(max_x) - i128::from(min_x) + 1).ok()?;
            let span_y = usize::try_from(i128::from(max_y) - i128::from(min_y) + 1).ok()?;
            let stride = span_x.checked_add(1)?;
            let rows = span_y.checked_add(1)?;
            let cells = stride.checked_mul(rows)?;
            Some((span_x, span_y, cells))
        })();

        if fits_u32
            && let Some((w, h, dense_cells)) = dense_dims
            && dense_cells <= max_cells
            && (dense_cells <= DENSE_ALWAYS_CELLS.min(max_cells)
                || compressed_cells.is_none_or(|c| dense_cells <= c.saturating_mul(2)))
        {
            let stride = w + 1;
            let mut pref = vec![0u32; dense_cells];
            for &(x, y) in pts {
                let ix = usize::try_from(i128::from(x) - i128::from(min_x))
                    .expect("dense rect x offset fits usize")
                    + 1;
                let iy = usize::try_from(i128::from(y) - i128::from(min_y))
                    .expect("dense rect y offset fits usize")
                    + 1;
                pref[iy * stride + ix] += 1;
            }
            finish_prefix_2d(&mut pref, w, h, stride);
            return Self {
                len,
                storage: Storage::Dense {
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    stride,
                    pref,
                },
            };
        }

        if fits_u32
            && let Some(cells) = compressed_cells
            && cells <= max_cells
        {
            let w = xs.len();
            let h = ys.len();
            let stride = w + 1;
            let mut pref = vec![0u32; cells];
            for &(x, y) in pts {
                let ix = xs.binary_search(&x).expect("x присутствует в xs") + 1;
                let iy = ys.binary_search(&y).expect("y присутствует в ys") + 1;
                pref[iy * stride + ix] += 1;
            }
            finish_prefix_2d(&mut pref, w, h, stride);
            return Self {
                len,
                storage: Storage::Compressed {
                    xs,
                    ys,
                    stride,
                    pref,
                },
            };
        }

        // Merge Sort Tree fallback: O(N log N) памяти и O(log² N) на запрос.
        let u_x = xs.len();
        let size = u_x.next_power_of_two();
        let mut tree: Vec<Vec<i64>> = vec![Vec::new(); size * 2];
        for &(x, y) in pts {
            let ix = xs.binary_search(&x).expect("x присутствует в xs");
            tree[size + ix].push(y);
        }
        for leaf in &mut tree[size..(size + u_x)] {
            leaf.sort_unstable();
        }
        for node in (1..size).rev() {
            let merged = merge_sorted(&tree[node * 2], &tree[node * 2 + 1]);
            tree[node] = merged;
        }
        Self {
            len,
            storage: Storage::MergeTree { xs, size, tree },
        }
    }

    /// Число проиндексированных точек.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Пуст ли индекс.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Присутствует ли точка `p` в индексе.
    #[inline]
    pub fn contains(&self, p: (i64, i64)) -> bool {
        self.count(p, p, true) > 0
    }

    /// Есть ли хотя бы одна точка внутри прямоугольника с углами `a` и `b`.
    #[inline]
    pub fn any(&self, a: (i64, i64), b: (i64, i64), border: bool) -> bool {
        match &self.storage {
            Storage::MergeTree { xs, size, tree } => {
                let (left, right) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
                let (top, bottom) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
                let (ix0, ix1) = axis_range(xs, left, right, border);
                if ix0 >= ix1 {
                    return false;
                }
                let mut l = ix0 + *size;
                let mut r = ix1 + *size;
                while l < r {
                    if l & 1 == 1 {
                        if count_axis(&tree[l], top, bottom, border) > 0 {
                            return true;
                        }
                        l += 1;
                    }
                    if r & 1 == 1 {
                        r -= 1;
                        if count_axis(&tree[r], top, bottom, border) > 0 {
                            return true;
                        }
                    }
                    l >>= 1;
                    r >>= 1;
                }
                false
            }
            _ => self.count(a, b, border) > 0,
        }
    }

    /// Сколько точек лежит внутри прямоугольника с углами `a` и `b`.
    #[inline]
    pub fn count(&self, a: (i64, i64), b: (i64, i64), border: bool) -> i64 {
        match &self.storage {
            Storage::Empty => 0,
            Storage::Dense {
                min_x,
                max_x,
                min_y,
                max_y,
                stride,
                pref,
            } => {
                let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
                    return 0;
                };
                if x_hi < *min_x || x_lo > *max_x || y_hi < *min_y || y_lo > *max_y {
                    return 0;
                }
                let cx0 = x_lo.max(*min_x);
                let cx1 = x_hi.min(*max_x);
                let cy0 = y_lo.max(*min_y);
                let cy1 = y_hi.min(*max_y);
                let ix0 = usize::try_from(i128::from(cx0) - i128::from(*min_x))
                    .expect("dense rect x0 offset fits usize");
                let ix1 = usize::try_from(i128::from(cx1) - i128::from(*min_x))
                    .expect("dense rect x1 offset fits usize")
                    + 1;
                let iy0 = usize::try_from(i128::from(cy0) - i128::from(*min_y))
                    .expect("dense rect y0 offset fits usize");
                let iy1 = usize::try_from(i128::from(cy1) - i128::from(*min_y))
                    .expect("dense rect y1 offset fits usize")
                    + 1;
                rect_sum_2d(pref, *stride, ix0, ix1, iy0, iy1)
            }
            Storage::Compressed {
                xs,
                ys,
                stride,
                pref,
            } => {
                let (left, right) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
                let (top, bottom) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
                let (ix0, ix1) = axis_range(xs, left, right, border);
                if ix0 >= ix1 {
                    return 0;
                }
                let (iy0, iy1) = axis_range(ys, top, bottom, border);
                if iy0 >= iy1 {
                    return 0;
                }
                rect_sum_2d(pref, *stride, ix0, ix1, iy0, iy1)
            }
            Storage::MergeTree { xs, size, tree } => {
                let (left, right) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
                let (top, bottom) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
                let (ix0, ix1) = axis_range(xs, left, right, border);
                if ix0 >= ix1 {
                    return 0;
                }
                let mut l = ix0 + *size;
                let mut r = ix1 + *size;
                let mut total = 0i64;
                while l < r {
                    if l & 1 == 1 {
                        total += count_axis(&tree[l], top, bottom, border);
                        l += 1;
                    }
                    if r & 1 == 1 {
                        r -= 1;
                        total += count_axis(&tree[r], top, bottom, border);
                    }
                    l >>= 1;
                    r >>= 1;
                }
                total
            }
        }
    }

    #[inline]
    pub fn any_box(&self, r: &AABox<2>, border: bool) -> bool {
        !r.is_empty() && self.any(r.lo_tuple(), r.hi_tuple(), border)
    }

    #[inline]
    pub fn count_box(&self, r: &AABox<2>, border: bool) -> i64 {
        if r.is_empty() {
            0
        } else {
            self.count(r.lo_tuple(), r.hi_tuple(), border)
        }
    }

    /// Канонический отсортированный список точек (для сравнения `==`/`Ord` независимо от хранилища).
    fn to_sorted_points(&self) -> Vec<(i64, i64)> {
        let mut out = Vec::with_capacity(self.len);
        match &self.storage {
            Storage::Empty => {}
            Storage::Dense {
                min_x,
                min_y,
                stride,
                pref,
                ..
            } => {
                let w = stride - 1;
                let h = pref.len() / stride - 1;
                for ix in 1..=w {
                    let x = (i128::from(*min_x) + (ix - 1) as i128) as i64;
                    for iy in 1..=h {
                        let c = rect_sum_2d(pref, *stride, ix - 1, ix, iy - 1, iy);
                        if c > 0 {
                            let y = (i128::from(*min_y) + (iy - 1) as i128) as i64;
                            for _ in 0..c {
                                out.push((x, y));
                            }
                        }
                    }
                }
            }
            Storage::Compressed {
                xs,
                ys,
                stride,
                pref,
            } => {
                for (ix0, &x) in xs.iter().enumerate() {
                    for (iy0, &y) in ys.iter().enumerate() {
                        let c = rect_sum_2d(pref, *stride, ix0, ix0 + 1, iy0, iy0 + 1);
                        for _ in 0..c {
                            out.push((x, y));
                        }
                    }
                }
            }
            Storage::MergeTree { xs, size, tree } => {
                for (ix, &x) in xs.iter().enumerate() {
                    for &y in &tree[*size + ix] {
                        out.push((x, y));
                    }
                }
            }
        }
        out
    }
}

impl PartialEq for RectIndex {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if self.len == 0 {
            return true;
        }
        self.to_sorted_points() == other.to_sorted_points()
    }
}

impl Eq for RectIndex {}

impl PartialOrd for RectIndex {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RectIndex {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_sorted_points().cmp(&other.to_sorted_points())
    }
}

impl Show for RectIndex {
    fn show(&self, out: &mut String) {
        let _ = write!(out, "RectIndex({})", self.len);
    }
}

/// Ленивый кэш `RectIndex`, автоматически выносимый компилятором за пределы цикла.
///
/// * 0 вызовов: нулевые затраты.
/// * 1 вызов: линейный проход за `O(N)` без построения матрицы префиксных сумм.
/// * 2+ вызовов: однократное построение `RectIndex` и быстрые запросы по префиксным суммам.
#[derive(Default)]
pub struct LoopRectCache {
    seen: Cell<bool>,
    index: OnceCell<RectIndex>,
}

impl LoopRectCache {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn any_slice(
        &self,
        pts: &[(i64, i64)],
        a: (i64, i64),
        b: (i64, i64),
        border: bool,
    ) -> bool {
        if let Some(idx) = self.index.get() {
            return idx.any(a, b, border);
        }
        if !self.seen.get() {
            self.seen.set(true);
            return in_rect_slice(pts, a, b, border);
        }
        self.index
            .get_or_init(|| RectIndex::from_slice(pts))
            .any(a, b, border)
    }

    #[inline]
    pub fn count_slice(
        &self,
        pts: &[(i64, i64)],
        a: (i64, i64),
        b: (i64, i64),
        border: bool,
    ) -> i64 {
        if let Some(idx) = self.index.get() {
            return idx.count(a, b, border);
        }
        if !self.seen.get() {
            self.seen.set(true);
            return count_in_rect_slice(pts, a, b, border);
        }
        self.index
            .get_or_init(|| RectIndex::from_slice(pts))
            .count(a, b, border)
    }

    #[inline]
    pub fn any_set(
        &self,
        pts: &BTreeSet<(i64, i64)>,
        a: (i64, i64),
        b: (i64, i64),
        border: bool,
    ) -> bool {
        if let Some(idx) = self.index.get() {
            return idx.any(a, b, border);
        }
        if !self.seen.get() {
            self.seen.set(true);
            return in_rect_set(pts, a, b, border);
        }
        self.index
            .get_or_init(|| RectIndex::from_set(pts))
            .any(a, b, border)
    }

    #[inline]
    pub fn count_set(
        &self,
        pts: &BTreeSet<(i64, i64)>,
        a: (i64, i64),
        b: (i64, i64),
        border: bool,
    ) -> i64 {
        if let Some(idx) = self.index.get() {
            return idx.count(a, b, border);
        }
        if !self.seen.get() {
            self.seen.set(true);
            return count_in_rect_set(pts, a, b, border);
        }
        self.index
            .get_or_init(|| RectIndex::from_set(pts))
            .count(a, b, border)
    }

    #[inline]
    pub fn any_slice_box(&self, pts: &[(i64, i64)], r: &AABox<2>, border: bool) -> bool {
        !r.is_empty() && self.any_slice(pts, r.lo_tuple(), r.hi_tuple(), border)
    }

    #[inline]
    pub fn count_slice_box(&self, pts: &[(i64, i64)], r: &AABox<2>, border: bool) -> i64 {
        if r.is_empty() {
            0
        } else {
            self.count_slice(pts, r.lo_tuple(), r.hi_tuple(), border)
        }
    }

    #[inline]
    pub fn any_set_box(&self, pts: &BTreeSet<(i64, i64)>, r: &AABox<2>, border: bool) -> bool {
        !r.is_empty() && self.any_set(pts, r.lo_tuple(), r.hi_tuple(), border)
    }

    #[inline]
    pub fn count_set_box(&self, pts: &BTreeSet<(i64, i64)>, r: &AABox<2>, border: bool) -> i64 {
        if r.is_empty() {
            0
        } else {
            self.count_set(pts, r.lo_tuple(), r.hi_tuple(), border)
        }
    }
}

#[inline]
fn finish_prefix_2d(pref: &mut [u32], w: usize, h: usize, stride: usize) {
    for iy in 1..=h {
        let row = iy * stride;
        let prev = (iy - 1) * stride;
        let mut row_sum = 0u32;
        for ix in 1..=w {
            row_sum += pref[row + ix];
            pref[row + ix] = pref[prev + ix] + row_sum;
        }
    }
}

#[inline]
fn rect_sum_2d(pref: &[u32], stride: usize, ix0: usize, ix1: usize, iy0: usize, iy1: usize) -> i64 {
    i64::from(pref[iy1 * stride + ix1])
        - i64::from(pref[iy0 * stride + ix1])
        - i64::from(pref[iy1 * stride + ix0])
        + i64::from(pref[iy0 * stride + ix0])
}

#[inline]
fn axis_range(sorted: &[i64], lo: i64, hi: i64, border: bool) -> (usize, usize) {
    if border {
        (
            sorted.partition_point(|&v| v < lo),
            sorted.partition_point(|&v| v <= hi),
        )
    } else {
        (
            sorted.partition_point(|&v| v <= lo),
            sorted.partition_point(|&v| v < hi),
        )
    }
}

#[inline]
fn count_axis(sorted: &[i64], lo: i64, hi: i64, border: bool) -> i64 {
    let (a, b) = axis_range(sorted, lo, hi, border);
    b.saturating_sub(a) as i64
}

fn merge_sorted(a: &[i64], b: &[i64]) -> Vec<i64> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_point_all_corner_orders_and_border() {
        let corners = [
            ((0, 0), (10, 10)),
            ((10, 10), (0, 0)),
            ((0, 10), (10, 0)),
            ((10, 0), (0, 10)),
        ];
        for (a, b) in corners {
            assert!(in_rect_point((5, 5), a, b, true));
            assert!(in_rect_point((5, 5), a, b, false));
            assert!(in_rect_point((0, 0), a, b, true));
            assert!(!in_rect_point((0, 0), a, b, false));
            assert!(in_rect_point((0, 5), a, b, true));
            assert!(!in_rect_point((0, 5), a, b, false));
            assert!(!in_rect_point((-1, 5), a, b, true));
            assert!(!in_rect_point((11, 5), a, b, true));
            assert_eq!(count_in_rect_point((5, 5), a, b, false), 1);
            assert_eq!(count_in_rect_point((0, 5), a, b, false), 0);
            assert_eq!(count_in_rect_point((0, 5), a, b, true), 1);
        }
    }

    #[test]
    fn extreme_i64_coordinates_do_not_overflow() {
        let pts = vec![
            (i64::MIN, i64::MIN),
            (i64::MIN, i64::MAX),
            (0, 0),
            (i64::MAX, i64::MIN),
            (i64::MAX, i64::MAX),
        ];
        let set: BTreeSet<_> = pts.iter().copied().collect();
        let idx = RectIndex::from_slice(&pts);
        let idx_mt = RectIndex::build(&pts, 0);

        let queries = [
            ((i64::MIN, i64::MIN), (i64::MAX, i64::MAX)),
            ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN)),
            ((i64::MIN, i64::MIN), (i64::MIN, i64::MIN)),
            ((i64::MAX, i64::MAX), (i64::MAX, i64::MAX)),
            ((-1, -1), (1, 1)),
            ((0, 0), (0, 0)),
        ];
        for (a, b) in queries {
            for border in [true, false] {
                let expected = pts
                    .iter()
                    .filter(|&&p| in_rect_point(p, a, b, border))
                    .count() as i64;
                assert_eq!(count_in_rect_slice(&pts, a, b, border), expected);
                assert_eq!(in_rect_slice(&pts, a, b, border), expected > 0);
                assert_eq!(count_in_rect_set(&set, a, b, border), expected);
                assert_eq!(in_rect_set(&set, a, b, border), expected > 0);
                assert_eq!(idx.count(a, b, border), expected);
                assert_eq!(idx.any(a, b, border), expected > 0);
                assert_eq!(idx_mt.count(a, b, border), expected);
                assert_eq!(idx_mt.any(a, b, border), expected > 0);
            }
        }
        assert_eq!(idx, idx_mt);
    }

    #[test]
    fn dense_compressed_and_mergetree_match_oracle() {
        let pts = vec![
            (0, 0),
            (0, 0), // дубликат
            (2, 5),
            (5, 2),
            (10, 10),
            (-3, 7),
            (4, -2),
            (7, 7),
        ];
        let dense = RectIndex::build(&pts, PREFIX_MAX_CELLS);
        assert!(matches!(dense.storage, Storage::Dense { .. }));

        // Смещаем координаты далеко друг от друга для проверки Compressed
        let sparse_pts: Vec<(i64, i64)> = pts
            .iter()
            .map(|&(x, y)| (x * 100_000, y * 100_000))
            .collect();
        let compressed = RectIndex::build(&sparse_pts, PREFIX_MAX_CELLS);
        assert!(matches!(compressed.storage, Storage::Compressed { .. }));

        // Принудительный MergeTree (max_cells = 0)
        let mergetree = RectIndex::build(&pts, 0);
        assert!(matches!(mergetree.storage, Storage::MergeTree { .. }));
        assert_eq!(dense, mergetree);

        let coords = [-5, -3, -2, 0, 2, 4, 5, 7, 10, 12];
        for &x1 in &coords {
            for &y1 in &coords {
                for &x2 in &coords {
                    for &y2 in &coords {
                        for border in [true, false] {
                            let expected = count_in_rect_slice(&pts, (x1, y1), (x2, y2), border);
                            assert_eq!(dense.count((x1, y1), (x2, y2), border), expected);
                            assert_eq!(dense.any((x1, y1), (x2, y2), border), expected > 0);
                            assert_eq!(mergetree.count((x1, y1), (x2, y2), border), expected);
                            assert_eq!(mergetree.any((x1, y1), (x2, y2), border), expected > 0);
                            assert_eq!(
                                compressed.count(
                                    (x1 * 100_000, y1 * 100_000),
                                    (x2 * 100_000, y2 * 100_000),
                                    border,
                                ),
                                expected
                            );
                        }
                    }
                }
            }
        }
        assert!(dense.contains((0, 0)));
        assert!(dense.contains((-3, 7)));
        assert!(!dense.contains((1, 1)));
        assert_eq!(dense.len(), pts.len());
    }

    #[test]
    fn loop_rect_cache_transitions_from_scan_to_prefix_sums() {
        let pts = vec![(0, 0), (5, 5), (10, 10), (3, 7)];
        let set: BTreeSet<_> = pts.iter().copied().collect();
        let cache = LoopRectCache::new();
        // 1-й вызов: линейный скан, индекс ещё не строился
        assert_eq!(cache.count_slice(&pts, (0, 0), (10, 10), false), 2);
        assert!(cache.index.get().is_none());
        // 2-й вызов: строится индекс
        assert!(cache.any_slice(&pts, (0, 0), (10, 10), false));
        assert!(cache.index.get().is_some());
        // 3-й вызов: готовый индекс
        assert_eq!(cache.count_slice(&pts, (0, 0), (10, 10), true), 4);

        let set_cache = LoopRectCache::new();
        assert!(set_cache.any_set(&set, (0, 0), (10, 10), false));
        assert!(set_cache.index.get().is_none());
        assert_eq!(set_cache.count_set(&set, (0, 0), (10, 10), false), 2);
        assert!(set_cache.index.get().is_some());
    }

    #[test]
    fn large_u32_overflow_coordinate_spans_stay_safe() {
        let big = 1i64 << 33;
        let pts = vec![(0, 0), (big, big), (-big, 5)];
        for max_cells in [64, 1] {
            let idx = RectIndex::build(&pts, max_cells);
            assert_eq!(idx.count((-big, 0), (big, big), true), 3);
            assert_eq!(idx.count((1, 0), (big - 1, big), true), 0);
            assert!(idx.contains((big, big)));
        }
    }
}
