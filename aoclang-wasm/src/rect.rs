//! Быстрая проверка принадлежности точек прямоугольнику и 2D-индекс префиксных сумм для WASM.
//!
//! Точное семантическое соответствие `aoclang::rect` с проверкой лимитов памяти для `wasm32`.
// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::mem::size_of;

use crate::value::{EvalResult, OrdValue, Value, check_single_alloc};

/// Предел числа ячеек матрицы 2D префиксных сумм (`4_000_000 * 4 Б ≈ 16 МиБ`).
const PREFIX_MAX_CELLS: usize = 4_000_000;
/// Порог, до которого плотная 2D-таблица (`O(1)` без бинпоиска) всегда предпочтительнее сжатой.
const DENSE_ALWAYS_CELLS: usize = 65_536;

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

#[inline]
pub fn count_in_rect_point(p: (i64, i64), a: (i64, i64), b: (i64, i64), border: bool) -> i64 {
    i64::from(in_rect_point(p, a, b, border))
}

pub fn in_rect_values_list(
    xs: &[Value],
    a: (i64, i64),
    b: (i64, i64),
    border: bool,
    line: u32,
) -> EvalResult<bool> {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return Ok(false);
    };
    for v in xs {
        let (x, y) = v.as_pair_i64(line)?;
        if x_lo <= x && x <= x_hi && y_lo <= y && y <= y_hi {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn count_in_rect_values_list(
    xs: &[Value],
    a: (i64, i64),
    b: (i64, i64),
    border: bool,
    line: u32,
) -> EvalResult<i64> {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return Ok(0);
    };
    let mut total = 0i64;
    for v in xs {
        let (x, y) = v.as_pair_i64(line)?;
        if x_lo <= x && x <= x_hi && y_lo <= y && y <= y_hi {
            total += 1;
        }
    }
    Ok(total)
}

pub fn in_rect_values_set(
    set: &BTreeSet<OrdValue>,
    a: (i64, i64),
    b: (i64, i64),
    border: bool,
    line: u32,
) -> EvalResult<bool> {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return Ok(false);
    };
    let lo = OrdValue(crate::value::pair_val(x_lo, y_lo));
    let hi = OrdValue(crate::value::pair_val(x_hi, y_hi));
    for item in set.range(lo..=hi) {
        let (_, y) = item.0.as_pair_i64(line)?;
        if y_lo <= y && y <= y_hi {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn count_in_rect_values_set(
    set: &BTreeSet<OrdValue>,
    a: (i64, i64),
    b: (i64, i64),
    border: bool,
    line: u32,
) -> EvalResult<i64> {
    let Some((x_lo, x_hi, y_lo, y_hi)) = inclusive_bounds(a, b, border) else {
        return Ok(0);
    };
    let lo = OrdValue(crate::value::pair_val(x_lo, y_lo));
    let hi = OrdValue(crate::value::pair_val(x_hi, y_hi));
    let mut total = 0i64;
    for item in set.range(lo..=hi) {
        let (_, y) = item.0.as_pair_i64(line)?;
        if y_lo <= y && y <= y_hi {
            total += 1;
        }
    }
    Ok(total)
}

#[derive(Clone, Debug, Default)]
pub struct RectIndex {
    len: usize,
    bytes: usize,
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
    pub fn from_list_values(xs: &[Value], line: u32) -> EvalResult<Self> {
        let mut pts = Vec::with_capacity(xs.len());
        for v in xs {
            pts.push(v.as_pair_i64(line)?);
        }
        Self::build(&pts, PREFIX_MAX_CELLS, line)
    }

    pub fn from_set_values(set: &BTreeSet<OrdValue>, line: u32) -> EvalResult<Self> {
        let mut pts = Vec::with_capacity(set.len());
        for item in set {
            pts.push(item.0.as_pair_i64(line)?);
        }
        Self::build(&pts, PREFIX_MAX_CELLS, line)
    }

    pub fn estimated_bytes(&self) -> usize {
        self.bytes
    }

    fn build(pts: &[(i64, i64)], max_cells: usize, line: u32) -> EvalResult<Self> {
        if pts.is_empty() {
            return Ok(Self::default());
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
            let bytes = dense_cells.saturating_mul(size_of::<u32>());
            check_single_alloc(bytes, "RectIndex", line)?;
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
            return Ok(Self {
                len,
                bytes,
                storage: Storage::Dense {
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    stride,
                    pref,
                },
            });
        }

        if fits_u32
            && let Some(cells) = compressed_cells
            && cells <= max_cells
        {
            let bytes = cells
                .saturating_mul(size_of::<u32>())
                .saturating_add((xs.len() + ys.len()).saturating_mul(size_of::<i64>()));
            check_single_alloc(bytes, "RectIndex", line)?;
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
            return Ok(Self {
                len,
                bytes,
                storage: Storage::Compressed {
                    xs,
                    ys,
                    stride,
                    pref,
                },
            });
        }

        let u_x = xs.len();
        let size = u_x.checked_next_power_of_two().unwrap_or(usize::MAX / 2);
        let levels = usize::try_from(size.trailing_zeros())
            .expect("trailing_zeros fits usize")
            .saturating_add(1);
        let bytes = size
            .saturating_mul(2)
            .saturating_mul(size_of::<Vec<i64>>())
            .saturating_add(len.saturating_mul(levels).saturating_mul(size_of::<i64>()));
        check_single_alloc(bytes, "RectIndex", line)?;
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
        Ok(Self {
            len,
            bytes,
            storage: Storage::MergeTree { xs, size, tree },
        })
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn contains(&self, p: (i64, i64)) -> bool {
        self.count(p, p, true) > 0
    }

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
    fn large_u32_overflow_coordinate_spans_stay_safe() {
        let big = 1i64 << 33;
        let pts = vec![(0, 0), (big, big), (-big, 5)];
        for max_cells in [64, 1] {
            let idx = RectIndex::build(&pts, max_cells, 1).unwrap();
            assert_eq!(idx.count((-big, 0), (big, big), true), 3);
            assert_eq!(idx.count((1, 0), (big - 1, big), true), 0);
            assert!(idx.contains((big, big)));
        }
    }
}
