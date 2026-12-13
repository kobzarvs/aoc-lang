//! 2D/3D векторы и геометрические примитивы для WASM-интерпретатора (`aoclang-wasm`).
//!
//! Полный семантический паритет с `aoclang::geom` и проверками памяти/ошибок `EvalResult`.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::mem::size_of;

use aoclang_core::types::Type;
use aoclang_core::{CompileProfile, OverflowPolicy};

use crate::stdlib;
use crate::value::{EvalError, EvalResult, Value, check_single_alloc, pair_val};

const EPS: f64 = 1e-9;

#[inline]
fn mul_u128_wide(a: u128, b: u128) -> (u128, u128) {
    let mask = 0xFFFF_FFFF_FFFF_FFFFu128;
    let a_lo = a & mask;
    let a_hi = a >> 64;
    let b_lo = b & mask;
    let b_hi = b >> 64;
    let p0 = a_lo * b_lo;
    let p1 = a_lo * b_hi;
    let p2 = a_hi * b_lo;
    let p3 = a_hi * b_hi;
    let (mid, c1) = p1.overflowing_add(p2);
    let (mid2, c2) = mid.overflowing_add(p0 >> 64);
    let hi = p3 + (u128::from(c1) << 64) + u128::from(c2) + (mid2 >> 64);
    let lo = (p0 & mask) | (mid2 << 64);
    (hi, lo)
}

#[inline]
fn norm_f64(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

#[inline]
fn norm_f64_arr<const D: usize>(mut a: [f64; D]) -> [f64; D] {
    for x in &mut a {
        if *x == 0.0 {
            *x = 0.0;
        }
    }
    a
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct U256 {
    hi: u128,
    lo: u128,
}

impl U256 {
    const ZERO: Self = Self { hi: 0, lo: 0 };

    #[inline]
    fn is_zero(self) -> bool {
        self.hi == 0 && self.lo == 0
    }

    #[inline]
    fn mul_u128(a: u128, b: u128) -> Self {
        let (hi, lo) = mul_u128_wide(a, b);
        Self { hi, lo }
    }

    #[inline]
    fn square_u128(a: u128) -> Self {
        Self::mul_u128(a, a)
    }

    #[inline]
    fn add(self, rhs: Self) -> Self {
        let (lo, carry) = self.lo.overflowing_add(rhs.lo);
        Self {
            hi: self.hi + rhs.hi + u128::from(carry),
            lo,
        }
    }

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        let (lo, borrow) = self.lo.overflowing_sub(rhs.lo);
        Self {
            hi: self.hi - rhs.hi - u128::from(borrow),
            lo,
        }
    }

    #[inline]
    fn mul_wide(self, rhs: Self) -> [u128; 4] {
        let p0 = mul_u128_wide(self.lo, rhs.lo);
        let p1 = mul_u128_wide(self.lo, rhs.hi);
        let p2 = mul_u128_wide(self.hi, rhs.lo);
        let p3 = mul_u128_wide(self.hi, rhs.hi);

        let w0 = p0.1;
        let (s1, c1a) = p0.0.overflowing_add(p1.1);
        let (w1, c1b) = s1.overflowing_add(p2.1);
        let carry1 = u128::from(c1a) + u128::from(c1b);

        let (s2a, c2a) = p1.0.overflowing_add(p2.0);
        let (s2b, c2b) = s2a.overflowing_add(p3.1);
        let (w2, c2c) = s2b.overflowing_add(carry1);
        let carry2 = u128::from(c2a) + u128::from(c2b) + u128::from(c2c);

        let w3 = p3.0 + carry2;
        [w3, w2, w1, w0]
    }

    #[inline]
    fn to_f64(self) -> f64 {
        const TWO_128: f64 = 340282366920938463463374607431768211456.0;
        (self.hi as f64) * TWO_128 + (self.lo as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct I256 {
    neg: bool,
    mag: U256,
}

impl I256 {
    const ZERO: Self = Self {
        neg: false,
        mag: U256::ZERO,
    };

    #[inline]
    fn from_u256(mag: U256, neg: bool) -> Self {
        Self {
            neg: neg && !mag.is_zero(),
            mag,
        }
    }

    #[inline]
    fn is_zero(self) -> bool {
        self.mag.is_zero()
    }

    #[inline]
    fn neg(self) -> Self {
        Self::from_u256(self.mag, !self.neg)
    }

    #[inline]
    fn mul_i128(a: i128, b: i128) -> Self {
        Self::from_u256(
            U256::mul_u128(a.unsigned_abs(), b.unsigned_abs()),
            (a < 0) ^ (b < 0),
        )
    }

    #[inline]
    fn add(self, rhs: Self) -> Self {
        if self.neg == rhs.neg {
            Self::from_u256(self.mag.add(rhs.mag), self.neg)
        } else {
            match self.mag.cmp(&rhs.mag) {
                Ordering::Greater => Self::from_u256(self.mag.sub(rhs.mag), self.neg),
                Ordering::Less => Self::from_u256(rhs.mag.sub(self.mag), rhs.neg),
                Ordering::Equal => Self::ZERO,
            }
        }
    }

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        self.add(rhs.neg())
    }

    #[inline]
    fn det2(a: i128, b: i128, c: i128, d: i128) -> Self {
        Self::mul_i128(a, b).sub(Self::mul_i128(c, d))
    }

    #[inline]
    fn dot2(a1: i128, b1: i128, a2: i128, b2: i128) -> Self {
        Self::mul_i128(a1, b1).add(Self::mul_i128(a2, b2))
    }

    #[inline]
    fn scale_i128(self, rhs: i128) -> Self {
        let b = rhs.unsigned_abs();
        let (p0_hi, lo) = mul_u128_wide(self.mag.lo, b);
        let (_, p1_lo) = mul_u128_wide(self.mag.hi, b);
        Self::from_u256(
            U256 {
                hi: p0_hi + p1_lo,
                lo,
            },
            self.neg ^ (rhs < 0),
        )
    }

    #[inline]
    fn to_f64(self) -> f64 {
        let v = self.mag.to_f64();
        if self.neg { -v } else { v }
    }
}

impl Ord for I256 {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.neg, other.neg) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => self.mag.cmp(&other.mag),
            (true, true) => other.mag.cmp(&self.mag),
        }
    }
}

impl PartialOrd for I256 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn cmp_prod_i128(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    I256::mul_i128(a, b).cmp(&I256::mul_i128(c, d))
}

#[inline]
fn sign_det2_i128(a: i128, b: i128, c: i128, d: i128) -> i8 {
    match cmp_prod_i128(a, b, c, d) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

#[inline]
fn sign_dot2_i128(a1: i128, b1: i128, a2: i128, b2: i128) -> i8 {
    let prod = |x: i128, y: i128| -> (i8, (u128, u128)) {
        if x == 0 || y == 0 {
            return (0, (0, 0));
        }
        let sign = if (x < 0) ^ (y < 0) { -1 } else { 1 };
        (sign, mul_u128_wide(x.unsigned_abs(), y.unsigned_abs()))
    };
    let (s1, m1) = prod(a1, b1);
    let (s2, m2) = prod(a2, b2);
    let neg_s2 = -s2;
    let ord = match s1.cmp(&neg_s2) {
        Ordering::Equal => {
            if s1 >= 0 {
                m1.cmp(&m2)
            } else {
                m2.cmp(&m1)
            }
        }
        other => other,
    };
    match ord {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

#[inline]
fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

// =========================================================================
// Векторные операции
// =========================================================================

pub fn dot2_int(a: (i64, i64), b: (i64, i64), line: u32) -> EvalResult<i64> {
    let p0 = i128::from(a.0) * i128::from(b.0);
    let p1 = i128::from(a.1) * i128::from(b.1);
    p0.checked_add(p1)
        .and_then(|s| i64::try_from(s).ok())
        .ok_or_else(|| EvalError::runtime(line, "dot: результат не помещается в i64"))
}

pub fn dot3_int(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> EvalResult<i64> {
    let p0 = i128::from(a.0) * i128::from(b.0);
    let p1 = i128::from(a.1) * i128::from(b.1);
    let p2 = i128::from(a.2) * i128::from(b.2);
    p0.checked_add(p1)
        .and_then(|s| s.checked_add(p2))
        .and_then(|s| i64::try_from(s).ok())
        .ok_or_else(|| EvalError::runtime(line, "dot: результат не помещается в i64"))
}

pub fn cross2_int(a: (i64, i64), b: (i64, i64), line: u32) -> EvalResult<i64> {
    let c = i128::from(a.0) * i128::from(b.1) - i128::from(a.1) * i128::from(b.0);
    i64::try_from(c).map_err(|_| EvalError::runtime(line, "cross: результат не помещается в i64"))
}

pub fn cross3_int(
    a: (i64, i64, i64),
    b: (i64, i64, i64),
    line: u32,
) -> EvalResult<(i64, i64, i64)> {
    let cx = i128::from(a.1) * i128::from(b.2) - i128::from(a.2) * i128::from(b.1);
    let cy = i128::from(a.2) * i128::from(b.0) - i128::from(a.0) * i128::from(b.2);
    let cz = i128::from(a.0) * i128::from(b.1) - i128::from(a.1) * i128::from(b.0);
    let conv = |v: i128| {
        i64::try_from(v)
            .map_err(|_| EvalError::runtime(line, "cross: результат не помещается в i64"))
    };
    Ok((conv(cx)?, conv(cy)?, conv(cz)?))
}

#[inline]
pub fn ccw_int(a: (i64, i64), b: (i64, i64), c: (i64, i64)) -> i64 {
    let ux = i128::from(b.0) - i128::from(a.0);
    let uy = i128::from(b.1) - i128::from(a.1);
    let vx = i128::from(c.0) - i128::from(a.0);
    let vy = i128::from(c.1) - i128::from(a.1);
    i64::from(sign_det2_i128(ux, vy, uy, vx))
}

#[inline]
pub fn ccw_float(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> i64 {
    let ux = b.0 - a.0;
    let uy = b.1 - a.1;
    let vx = c.0 - a.0;
    let vy = c.1 - a.1;
    let det = ux * vy - uy * vx;
    let scale = ux.hypot(uy) * vx.hypot(vy);
    if det.abs() <= EPS * scale.max(1.0) {
        0
    } else if det > 0.0 {
        1
    } else {
        -1
    }
}

pub fn perp_int(v: (i64, i64), line: u32) -> EvalResult<(i64, i64)> {
    let nx =
        v.1.checked_neg()
            .ok_or_else(|| EvalError::runtime(line, "perp: результат не помещается в i64"))?;
    Ok((nx, v.0))
}

pub fn unit_step2(v: (i64, i64), line: u32) -> EvalResult<(i64, i64)> {
    if v == (0, 0) {
        return Ok((0, 0));
    }
    let g = gcd_u64(v.0.unsigned_abs(), v.1.unsigned_abs());
    let conv = |coord: i64| -> EvalResult<i64> {
        let q = i128::from(coord) / i128::from(g);
        i64::try_from(q)
            .map_err(|_| EvalError::runtime(line, "unit_step: результат не помещается в i64"))
    };
    Ok((conv(v.0)?, conv(v.1)?))
}

pub fn unit_step3(v: (i64, i64, i64), line: u32) -> EvalResult<(i64, i64, i64)> {
    if v == (0, 0, 0) {
        return Ok((0, 0, 0));
    }
    let g = gcd_u64(
        gcd_u64(v.0.unsigned_abs(), v.1.unsigned_abs()),
        v.2.unsigned_abs(),
    );
    let conv = |coord: i64| -> EvalResult<i64> {
        let q = i128::from(coord) / i128::from(g);
        i64::try_from(q)
            .map_err(|_| EvalError::runtime(line, "unit_step: результат не помещается в i64"))
    };
    Ok((conv(v.0)?, conv(v.1)?, conv(v.2)?))
}

pub fn dist2_2d_int(a: (i64, i64), b: (i64, i64), line: u32) -> EvalResult<i64> {
    let dx = i128::from(a.0) - i128::from(b.0);
    let dy = i128::from(a.1) - i128::from(b.1);
    dx.checked_mul(dx)
        .and_then(|x2| dy.checked_mul(dy).and_then(|y2| x2.checked_add(y2)))
        .and_then(|v| i64::try_from(v).ok())
        .ok_or_else(|| EvalError::runtime(line, "dist2: квадрат расстояния не помещается в i64"))
}

pub fn dist2_3d_int(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> EvalResult<i64> {
    let dx = i128::from(a.0) - i128::from(b.0);
    let dy = i128::from(a.1) - i128::from(b.1);
    let dz = i128::from(a.2) - i128::from(b.2);
    dx.checked_mul(dx)
        .and_then(|x2| dy.checked_mul(dy).and_then(|y2| x2.checked_add(y2)))
        .and_then(|xy| dz.checked_mul(dz).and_then(|z2| xy.checked_add(z2)))
        .and_then(|v| i64::try_from(v).ok())
        .ok_or_else(|| EvalError::runtime(line, "dist2: квадрат расстояния не помещается в i64"))
}

#[inline]
pub fn dist_3d(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    let m = dx.abs().max(dy.abs()).max(dz.abs());
    if m == 0.0 {
        0.0
    } else {
        let (nx, ny, nz) = (dx / m, dy / m, dz / m);
        m * (nx * nx + ny * ny + nz * nz).sqrt()
    }
}

pub fn dir_info_2d(v: &Value, line: u32) -> EvalResult<([f64; 2], Option<[i128; 2]>)> {
    match v {
        Value::Tuple(items) if items.len() == 2 => {
            if let (Value::Int(x), Value::Int(y)) = (&items[0], &items[1]) {
                Ok((
                    [*x as f64, *y as f64],
                    Some([i128::from(*x), i128::from(*y)]),
                ))
            } else {
                Ok(([items[0].as_float(line)?, items[1].as_float(line)?], None))
            }
        }
        Value::Geom(g) => match g.as_ref() {
            GeomValue::Seg2(s) => Ok((
                s.dir_arr(),
                s.exact.map(|(a, b)| {
                    [
                        i128::from(b[0]) - i128::from(a[0]),
                        i128::from(b[1]) - i128::from(a[1]),
                    ]
                }),
            )),
            GeomValue::Ray2(r) => Ok((r.dir, r.exact.map(|(_, d)| d))),
            GeomValue::Line2(l) => Ok((l.dir, l.exact.map(|(_, d)| d))),
            _ => Err(EvalError::runtime(line, "ожидалось 2D-направление")),
        },
        _ => Err(EvalError::runtime(line, "ожидалось 2D-направление")),
    }
}

pub fn dir_info_3d(v: &Value, line: u32) -> EvalResult<([f64; 3], Option<[i128; 3]>)> {
    match v {
        Value::Tuple(items) if items.len() == 3 => {
            if let (Value::Int(x), Value::Int(y), Value::Int(z)) = (&items[0], &items[1], &items[2])
            {
                Ok((
                    [*x as f64, *y as f64, *z as f64],
                    Some([i128::from(*x), i128::from(*y), i128::from(*z)]),
                ))
            } else {
                Ok((
                    [
                        items[0].as_float(line)?,
                        items[1].as_float(line)?,
                        items[2].as_float(line)?,
                    ],
                    None,
                ))
            }
        }
        Value::Geom(g) => match g.as_ref() {
            GeomValue::Seg3(s) => Ok((
                s.dir_arr(),
                s.exact.map(|(a, b)| {
                    [
                        i128::from(b[0]) - i128::from(a[0]),
                        i128::from(b[1]) - i128::from(a[1]),
                        i128::from(b[2]) - i128::from(a[2]),
                    ]
                }),
            )),
            GeomValue::Ray3(r) => Ok((r.dir, r.exact.map(|(_, d)| d))),
            GeomValue::Line3(l) => Ok((l.dir, l.exact.map(|(_, d)| d))),
            _ => Err(EvalError::runtime(line, "ожидалось 3D-направление")),
        },
        _ => Err(EvalError::runtime(line, "ожидалось 3D-направление")),
    }
}

pub fn is_dir_3d(v: &Value) -> bool {
    match v {
        Value::Tuple(items) => items.len() == 3,
        Value::Geom(g) => matches!(
            g.as_ref(),
            GeomValue::Seg3(_) | GeomValue::Ray3(_) | GeomValue::Line3(_)
        ),
        _ => false,
    }
}

pub fn parallel_2d(a: &Value, b: &Value, line: u32) -> EvalResult<bool> {
    let (af, ai) = dir_info_2d(a, line)?;
    let (bf, bi) = dir_info_2d(b, line)?;
    if let (Some(u), Some(v)) = (ai, bi) {
        return Ok(sign_det2_i128(u[0], v[1], u[1], v[0]) == 0);
    }
    let c = (af[0] * bf[1] - af[1] * bf[0]).abs();
    let scale = af[0].hypot(af[1]) * bf[0].hypot(bf[1]);
    Ok(c <= EPS * scale.max(1.0))
}

pub fn parallel_3d(a: &Value, b: &Value, line: u32) -> EvalResult<bool> {
    let (af, ai) = dir_info_3d(a, line)?;
    let (bf, bi) = dir_info_3d(b, line)?;
    if let (Some(u), Some(v)) = (ai, bi) {
        return Ok(sign_det2_i128(u[1], v[2], u[2], v[1]) == 0
            && sign_det2_i128(u[2], v[0], u[0], v[2]) == 0
            && sign_det2_i128(u[0], v[1], u[1], v[0]) == 0);
    }
    let cx = af[1] * bf[2] - af[2] * bf[1];
    let cy = af[2] * bf[0] - af[0] * bf[2];
    let cz = af[0] * bf[1] - af[1] * bf[0];
    let c_norm = dist_3d([cx, cy, cz], [0.0; 3]);
    let scale = dist_3d(af, [0.0; 3]) * dist_3d(bf, [0.0; 3]);
    Ok(c_norm <= EPS * scale.max(1.0))
}

pub fn perp_2d(a: &Value, b: &Value, line: u32) -> EvalResult<bool> {
    let (af, ai) = dir_info_2d(a, line)?;
    let (bf, bi) = dir_info_2d(b, line)?;
    if let (Some(u), Some(v)) = (ai, bi) {
        return Ok(sign_dot2_i128(u[0], v[0], u[1], v[1]) == 0);
    }
    let d = (af[0] * bf[0] + af[1] * bf[1]).abs();
    let scale = af[0].hypot(af[1]) * bf[0].hypot(bf[1]);
    Ok(d <= EPS * scale.max(1.0))
}

pub fn perp_3d(a: &Value, b: &Value, line: u32) -> EvalResult<bool> {
    let (af, ai) = dir_info_3d(a, line)?;
    let (bf, bi) = dir_info_3d(b, line)?;
    if let (Some(u), Some(v)) = (ai, bi) {
        let term = |x: i128, y: i128| -> (i8, (u128, u128)) {
            if x == 0 || y == 0 {
                return (0, (0, 0));
            }
            let s = if (x < 0) ^ (y < 0) { -1 } else { 1 };
            (s, mul_u128_wide(x.unsigned_abs(), y.unsigned_abs()))
        };
        let add_u256 = |p: (u128, u128), q: (u128, u128)| -> (u128, u128) {
            let (lo, c) = p.1.overflowing_add(q.1);
            (p.0 + q.0 + u128::from(c), lo)
        };
        let mut pos = (0u128, 0u128);
        let mut neg = (0u128, 0u128);
        for (s, m) in [term(u[0], v[0]), term(u[1], v[1]), term(u[2], v[2])] {
            if s > 0 {
                pos = add_u256(pos, m);
            } else if s < 0 {
                neg = add_u256(neg, m);
            }
        }
        return Ok(pos == neg);
    }
    let d = (af[0] * bf[0] + af[1] * bf[1] + af[2] * bf[2]).abs();
    let scale = dist_3d(af, [0.0; 3]) * dist_3d(bf, [0.0; 3]);
    Ok(d <= EPS * scale.max(1.0))
}

// =========================================================================
// Геометрические типы
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AABox<const D: usize> {
    pub empty: bool,
    pub lo: [i64; D],
    pub hi: [i64; D],
}

impl<const D: usize> AABox<D> {
    pub fn empty_box() -> Self {
        Self {
            empty: true,
            lo: [0; D],
            hi: [0; D],
        }
    }

    pub fn from_corners(a: [i64; D], b: [i64; D]) -> Self {
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            if a[i] <= b[i] {
                lo[i] = a[i];
                hi[i] = b[i];
            } else {
                lo[i] = b[i];
                hi[i] = a[i];
            }
        }
        Self {
            empty: false,
            lo,
            hi,
        }
    }

    pub fn from_raw_bounds(lo: [i64; D], hi: [i64; D]) -> Self {
        for i in 0..D {
            if lo[i] > hi[i] {
                return Self::empty_box();
            }
        }
        Self {
            empty: false,
            lo,
            hi,
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.empty
    }

    pub fn contains_int(&self, p: [i64; D], border: bool) -> bool {
        if self.empty {
            return false;
        }
        if border {
            (0..D).all(|i| self.lo[i] <= p[i] && p[i] <= self.hi[i])
        } else {
            (0..D).all(|i| self.lo[i] < p[i] && p[i] < self.hi[i])
        }
    }

    pub fn contains_float(&self, p: [f64; D], border: bool) -> bool {
        if self.empty {
            return false;
        }
        if border {
            (0..D).all(|i| (self.lo[i] as f64) - EPS <= p[i] && p[i] <= (self.hi[i] as f64) + EPS)
        } else {
            (0..D).all(|i| (self.lo[i] as f64) + EPS < p[i] && p[i] < (self.hi[i] as f64) - EPS)
        }
    }

    pub fn resize_scalar(&self, d: i64, line: u32) -> EvalResult<Self> {
        self.resize_symmetric([d; D], line)
    }

    pub fn resize_symmetric(&self, delta: [i64; D], line: u32) -> EvalResult<Self> {
        if self.empty {
            return Ok(*self);
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            lo[i] = self.lo[i].checked_sub(delta[i]).ok_or_else(|| {
                EvalError::runtime(line, "resize: переполнение координат прямоугольника")
            })?;
            hi[i] = self.hi[i].checked_add(delta[i]).ok_or_else(|| {
                EvalError::runtime(line, "resize: переполнение координат прямоугольника")
            })?;
        }
        Ok(Self::from_raw_bounds(lo, hi))
    }

    pub fn resize_corners(&self, d_lo: [i64; D], d_hi: [i64; D], line: u32) -> EvalResult<Self> {
        if self.empty {
            return Ok(*self);
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            lo[i] = self.lo[i].checked_add(d_lo[i]).ok_or_else(|| {
                EvalError::runtime(line, "resize: переполнение координат прямоугольника")
            })?;
            hi[i] = self.hi[i].checked_add(d_hi[i]).ok_or_else(|| {
                EvalError::runtime(line, "resize: переполнение координат прямоугольника")
            })?;
        }
        Ok(Self::from_raw_bounds(lo, hi))
    }

    pub fn shift(&self, delta: [i64; D], sign: i64, line: u32) -> EvalResult<Self> {
        if self.empty {
            return Ok(*self);
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            let step = i128::from(delta[i]) * i128::from(sign);
            lo[i] = i64::try_from(i128::from(self.lo[i]) + step).map_err(|_| {
                EvalError::runtime(line, "переполнение координат при сдвиге прямоугольника")
            })?;
            hi[i] = i64::try_from(i128::from(self.hi[i]) + step).map_err(|_| {
                EvalError::runtime(line, "переполнение координат при сдвиге прямоугольника")
            })?;
        }
        Ok(Self {
            empty: false,
            lo,
            hi,
        })
    }

    pub fn overlaps(&self, other: &Self, border: bool) -> bool {
        if self.empty || other.empty {
            return false;
        }
        if border {
            (0..D).all(|i| self.lo[i].max(other.lo[i]) <= self.hi[i].min(other.hi[i]))
        } else {
            (0..D).all(|i| self.lo[i].max(other.lo[i]) < self.hi[i].min(other.hi[i]))
        }
    }

    pub fn intersect_box(&self, other: &Self, border: bool) -> Option<Self> {
        if !self.overlaps(other, border) {
            return None;
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            lo[i] = self.lo[i].max(other.lo[i]);
            hi[i] = self.hi[i].min(other.hi[i]);
        }
        Some(Self {
            empty: false,
            lo,
            hi,
        })
    }

    pub fn cells(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        let mut prod = 1i128;
        for i in 0..D {
            let side = i128::from(self.hi[i]) - i128::from(self.lo[i]) + 1;
            prod = prod.checked_mul(side).ok_or_else(|| {
                EvalError::runtime(line, "cells: число точек не помещается в i64")
            })?;
        }
        i64::try_from(prod)
            .map_err(|_| EvalError::runtime(line, "cells: число точек не помещается в i64"))
    }
}

impl AABox<2> {
    pub fn width(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        i64::try_from(i128::from(self.hi[0]) - i128::from(self.lo[0]))
            .map_err(|_| EvalError::runtime(line, "ширина прямоугольника не помещается в i64"))
    }

    pub fn height(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        i64::try_from(i128::from(self.hi[1]) - i128::from(self.lo[1]))
            .map_err(|_| EvalError::runtime(line, "высота прямоугольника не помещается в i64"))
    }

    pub fn area(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        dx.checked_mul(dy)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| {
                EvalError::runtime(line, "area: площадь прямоугольника не помещается в i64")
            })
    }

    pub fn perimeter(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        (dx + dy)
            .checked_mul(2)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| EvalError::runtime(line, "perimeter: периметр не помещается в i64"))
    }

    pub fn corners(&self) -> Vec<Value> {
        if self.empty {
            return Vec::new();
        }
        vec![
            pair_val(self.lo[0], self.lo[1]),
            pair_val(self.hi[0], self.lo[1]),
            pair_val(self.hi[0], self.hi[1]),
            pair_val(self.lo[0], self.hi[1]),
        ]
    }

    pub fn positions_checked(&self, line: u32) -> EvalResult<Vec<(i64, i64)>> {
        const MAX_MATERIALIZED_POINTS_BYTES: u128 = 64 * 1024 * 1024;
        if self.empty {
            return Ok(Vec::new());
        }
        let cells = self.cells(line)?;
        let geom_bytes = (cells as u128).saturating_mul(16);
        if geom_bytes > MAX_MATERIALIZED_POINTS_BYTES {
            return Err(EvalError::runtime(
                line,
                "слишком большой прямоугольник для материализации всех точек (> 64 МиБ)",
            ));
        }
        let total = usize::try_from(cells).map_err(|_| {
            EvalError::runtime(
                line,
                "слишком большой прямоугольник для материализации всех точек (> 64 МиБ)",
            )
        })?;
        let bytes = total.saturating_mul(3 * size_of::<Value>());
        check_single_alloc(bytes, "Rectangle", line)?;
        let mut out = Vec::with_capacity(total);
        for y in self.lo[1]..=self.hi[1] {
            for x in self.lo[0]..=self.hi[0] {
                out.push((x, y));
            }
        }
        Ok(out)
    }
}

impl AABox<3> {
    pub fn size_arr(&self, line: u32) -> EvalResult<[i64; 3]> {
        if self.empty {
            return Ok([0, 0, 0]);
        }
        let mut s = [0i64; 3];
        for (i, slot) in s.iter_mut().enumerate() {
            *slot =
                i64::try_from(i128::from(self.hi[i]) - i128::from(self.lo[i])).map_err(|_| {
                    EvalError::runtime(line, "размер параллелепипеда не помещается в i64")
                })?;
        }
        Ok(s)
    }

    pub fn volume(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        let dz = i128::from(self.hi[2]) - i128::from(self.lo[2]);
        dx.checked_mul(dy)
            .and_then(|xy| xy.checked_mul(dz))
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| EvalError::runtime(line, "volume: объём не помещается в i64"))
    }

    pub fn surface(&self, line: u32) -> EvalResult<i64> {
        if self.empty {
            return Ok(0);
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        let dz = i128::from(self.hi[2]) - i128::from(self.lo[2]);
        dx.checked_mul(dy)
            .and_then(|xy| dy.checked_mul(dz).and_then(|yz| xy.checked_add(yz)))
            .and_then(|s| dz.checked_mul(dx).and_then(|zx| s.checked_add(zx)))
            .and_then(|s| s.checked_mul(2))
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| {
                EvalError::runtime(line, "surface: площадь поверхности не помещается в i64")
            })
    }

    pub fn corners(&self) -> Vec<Value> {
        if self.empty {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(8);
        for &z in &[self.lo[2], self.hi[2]] {
            for &y in &[self.lo[1], self.hi[1]] {
                for &x in &[self.lo[0], self.hi[0]] {
                    out.push(Value::tuple(vec![
                        Value::Int(x),
                        Value::Int(y),
                        Value::Int(z),
                    ]));
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Segment<const D: usize> {
    pub a: [f64; D],
    pub b: [f64; D],
    pub exact: Option<([i64; D], [i64; D])>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ray<const D: usize> {
    pub origin: [f64; D],
    pub dir: [f64; D],
    pub exact: Option<([i64; D], [i128; D])>,
}

#[derive(Clone, Copy, Debug)]
pub struct Line<const D: usize> {
    pub a: [f64; D],
    pub dir: [f64; D],
    pub exact: Option<([i64; D], [i128; D])>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ball<const D: usize> {
    pub center: [f64; D],
    pub r: f64,
    pub exact: Option<([i64; D], i64)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    Segment,
    Ray,
    Line,
}

#[inline]
fn param_ok_f64_tol(kind: ParamKind, t: f64, border: bool, t_tol: f64) -> bool {
    match kind {
        ParamKind::Line => true,
        ParamKind::Ray => {
            if border {
                t >= -t_tol
            } else {
                t > t_tol
            }
        }
        ParamKind::Segment => {
            if border {
                (-t_tol..=1.0 + t_tol).contains(&t)
            } else {
                t > t_tol && t < 1.0 - t_tol
            }
        }
    }
}

#[inline]
fn param_ok_f64(kind: ParamKind, t: f64, border: bool) -> bool {
    param_ok_f64_tol(kind, t, border, EPS)
}

#[inline]
fn param_ok_rat(kind: ParamKind, num: i128, den: i128, border: bool) -> bool {
    let (n, d) = if den < 0 { (-num, -den) } else { (num, den) };
    match kind {
        ParamKind::Line => true,
        ParamKind::Ray => {
            if border {
                n >= 0
            } else {
                n > 0
            }
        }
        ParamKind::Segment => {
            if border {
                n >= 0 && n <= d
            } else {
                n > 0 && n < d
            }
        }
    }
}

#[inline]
fn param_ok_i256(kind: ParamKind, num: I256, den: I256, border: bool) -> bool {
    let (n, d) = if den.neg {
        (num.neg(), den.neg())
    } else {
        (num, den)
    };
    match kind {
        ParamKind::Line => true,
        ParamKind::Ray => {
            if border {
                n >= I256::ZERO
            } else {
                n > I256::ZERO
            }
        }
        ParamKind::Segment => {
            if border {
                n >= I256::ZERO && n <= d
            } else {
                n > I256::ZERO && n < d
            }
        }
    }
}

fn exact_linear_contains_int<const D: usize>(
    o: [i64; D],
    d: [i128; D],
    kind: ParamKind,
    p: [i64; D],
    border: bool,
) -> bool {
    let mut v = [0i128; D];
    let mut nonzero_axis = None;
    for i in 0..D {
        v[i] = i128::from(p[i]) - i128::from(o[i]);
        if nonzero_axis.is_none() && d[i] != 0 {
            nonzero_axis = Some(i);
        }
    }
    let Some(axis) = nonzero_axis else {
        return border && p == o;
    };
    for i in 0..D {
        for j in (i + 1)..D {
            if sign_det2_i128(v[i], d[j], v[j], d[i]) != 0 {
                return false;
            }
        }
    }
    param_ok_rat(kind, v[axis], d[axis], border)
}

#[inline]
fn clamp_param(kind: ParamKind, t: f64) -> f64 {
    match kind {
        ParamKind::Line => t,
        ParamKind::Ray => t.max(0.0),
        ParamKind::Segment => t.clamp(0.0, 1.0),
    }
}

pub fn dist_arr<const D: usize>(a: [f64; D], b: [f64; D]) -> f64 {
    match D {
        2 => (a[0] - b[0]).hypot(a[1] - b[1]),
        _ => {
            let mut m = 0.0f64;
            for i in 0..D {
                m = m.max((a[i] - b[i]).abs());
            }
            if m == 0.0 {
                return 0.0;
            }
            let mut s = 0.0;
            for i in 0..D {
                let v = (a[i] - b[i]) / m;
                s += v * v;
            }
            m * s.sqrt()
        }
    }
}

pub fn project_linear<const D: usize>(
    origin: [f64; D],
    dir: [f64; D],
    kind: ParamKind,
    p: [f64; D],
) -> [f64; D] {
    let mut dd = 0.0;
    let mut dp = 0.0;
    for i in 0..D {
        dd += dir[i] * dir[i];
        dp += (p[i] - origin[i]) * dir[i];
    }
    if dd <= EPS * EPS {
        return origin;
    }
    let t = clamp_param(kind, dp / dd);
    let mut out = [0.0; D];
    for i in 0..D {
        out[i] = origin[i] + t * dir[i];
    }
    out
}

impl<const D: usize> Segment<D> {
    pub fn from_int(a: [i64; D], b: [i64; D]) -> Self {
        let mut af = [0.0; D];
        let mut bf = [0.0; D];
        for i in 0..D {
            af[i] = a[i] as f64;
            bf[i] = b[i] as f64;
        }
        Self {
            a: af,
            b: bf,
            exact: Some((a, b)),
        }
    }

    pub fn from_float(a: [f64; D], b: [f64; D]) -> Self {
        Self {
            a: norm_f64_arr(a),
            b: norm_f64_arr(b),
            exact: None,
        }
    }

    pub fn dir_arr(&self) -> [f64; D] {
        let mut d = [0.0; D];
        for i in 0..D {
            d[i] = self.b[i] - self.a[i];
        }
        d
    }

    pub fn length(&self) -> f64 {
        dist_arr(self.a, self.b)
    }

    pub fn length2(&self) -> f64 {
        let mut s = 0.0;
        for i in 0..D {
            let d = self.b[i] - self.a[i];
            s += d * d;
        }
        s
    }

    pub fn midpoint(&self) -> [f64; D] {
        let mut m = [0.0; D];
        for i in 0..D {
            m[i] = 0.5 * (self.a[i] + self.b[i]);
        }
        m
    }

    pub fn at_arr(&self, t: f64) -> [f64; D] {
        let mut out = [0.0; D];
        for i in 0..D {
            out[i] = self.a[i] + t * (self.b[i] - self.a[i]);
        }
        out
    }

    pub fn project_arr(&self, p: [f64; D]) -> [f64; D] {
        project_linear(self.a, self.dir_arr(), ParamKind::Segment, p)
    }

    pub fn dist_arr(&self, p: [f64; D]) -> f64 {
        dist_arr(self.project_arr(p), p)
    }

    pub fn contains_int(&self, p: [i64; D], border: bool) -> bool {
        if let Some((a, b)) = self.exact {
            let mut d = [0i128; D];
            for i in 0..D {
                d[i] = i128::from(b[i]) - i128::from(a[i]);
            }
            return exact_linear_contains_int(a, d, ParamKind::Segment, p, border);
        }
        let mut pf = [0.0; D];
        for i in 0..D {
            pf[i] = p[i] as f64;
        }
        self.contains_arr(pf, border)
    }

    pub fn contains_arr(&self, p: [f64; D], border: bool) -> bool {
        let tol = linear_float_tol(self.a, self.b, p);
        if self.dist_arr(p) > tol {
            return false;
        }
        if border {
            true
        } else {
            dist_arr(p, self.a) > tol && dist_arr(p, self.b) > tol
        }
    }
}

fn linear_float_tol<const D: usize>(a: [f64; D], b: [f64; D], p: [f64; D]) -> f64 {
    let mut scale = 1.0f64;
    for i in 0..D {
        scale = scale.max(a[i].abs()).max(b[i].abs()).max(p[i].abs());
    }
    EPS.max(64.0 * f64::EPSILON * scale)
}

impl Segment<2> {
    pub fn lattice_points(&self, line: u32) -> EvalResult<Vec<(i64, i64)>> {
        let (a, b) = if let Some(ex) = self.exact {
            ex
        } else {
            let check_int = |v: f64| -> EvalResult<i64> {
                let r = v.round();
                if !v.is_finite()
                    || (v - r).abs() > EPS
                    || r < (i64::MIN as f64)
                    || r >= -(i64::MIN as f64)
                {
                    return Err(EvalError::runtime(
                        line,
                        "lattice_points: концы отрезка должны иметь целочисленные координаты",
                    ));
                }
                Ok(r as i64)
            };
            (
                [check_int(self.a[0])?, check_int(self.a[1])?],
                [check_int(self.b[0])?, check_int(self.b[1])?],
            )
        };
        let dx = i128::from(b[0]) - i128::from(a[0]);
        let dy = i128::from(b[1]) - i128::from(a[1]);
        if dx == 0 && dy == 0 {
            return Ok(vec![(a[0], a[1])]);
        }
        let g = gcd_u64(
            u64::try_from(dx.unsigned_abs())
                .map_err(|_| EvalError::runtime(line, "lattice_points: слишком длинный отрезок"))?,
            u64::try_from(dy.unsigned_abs())
                .map_err(|_| EvalError::runtime(line, "lattice_points: слишком длинный отрезок"))?,
        );
        const MAX_MATERIALIZED_POINTS_BYTES: u128 = 64 * 1024 * 1024;
        let count_u128 = u128::from(g) + 1;
        let geom_bytes = count_u128.saturating_mul(16);
        if geom_bytes > MAX_MATERIALIZED_POINTS_BYTES {
            return Err(EvalError::runtime(
                line,
                "lattice_points: превышен лимит памяти (64 МиБ)",
            ));
        }
        let count = usize::try_from(count_u128).map_err(|_| {
            EvalError::runtime(line, "lattice_points: превышен лимит памяти (64 МиБ)")
        })?;
        let bytes = count.saturating_mul(3 * size_of::<Value>());
        check_single_alloc(bytes, "lattice_points", line)?;
        let step_x = dx / i128::from(g);
        let step_y = dy / i128::from(g);
        let mut out = Vec::with_capacity(count);
        for k in 0..=i128::from(g) {
            let x = (i128::from(a[0]) + step_x * k) as i64;
            let y = (i128::from(a[1]) + step_y * k) as i64;
            out.push((x, y));
        }
        Ok(out)
    }
}

impl<const D: usize> Ray<D> {
    pub fn from_int(origin: [i64; D], dir: [i64; D]) -> Self {
        let mut of = [0.0; D];
        let mut df = [0.0; D];
        let mut exact_dir = [0i128; D];
        for i in 0..D {
            of[i] = origin[i] as f64;
            df[i] = dir[i] as f64;
            exact_dir[i] = i128::from(dir[i]);
        }
        Self {
            origin: of,
            dir: df,
            exact: Some((origin, exact_dir)),
        }
    }

    pub fn through_int(a: [i64; D], b: [i64; D]) -> Self {
        let mut of = [0.0; D];
        let mut df = [0.0; D];
        let mut exact_dir = [0i128; D];
        for i in 0..D {
            of[i] = a[i] as f64;
            let d = i128::from(b[i]) - i128::from(a[i]);
            df[i] = d as f64;
            exact_dir[i] = d;
        }
        Self {
            origin: of,
            dir: df,
            exact: Some((a, exact_dir)),
        }
    }

    pub fn from_float(origin: [f64; D], dir: [f64; D]) -> Self {
        Self {
            origin: norm_f64_arr(origin),
            dir: norm_f64_arr(dir),
            exact: None,
        }
    }

    pub fn through_float(a: [f64; D], b: [f64; D]) -> Self {
        let mut dir = [0.0; D];
        for i in 0..D {
            dir[i] = norm_f64(b[i] - a[i]);
        }
        Self {
            origin: norm_f64_arr(a),
            dir,
            exact: None,
        }
    }

    pub fn at_arr(&self, t: f64) -> [f64; D] {
        let mut out = [0.0; D];
        for i in 0..D {
            out[i] = self.origin[i] + t * self.dir[i];
        }
        out
    }

    pub fn project_arr(&self, p: [f64; D]) -> [f64; D] {
        project_linear(self.origin, self.dir, ParamKind::Ray, p)
    }

    pub fn dist_arr(&self, p: [f64; D]) -> f64 {
        dist_arr(self.project_arr(p), p)
    }

    pub fn contains_int(&self, p: [i64; D], border: bool) -> bool {
        if let Some((o, d)) = self.exact {
            return exact_linear_contains_int(o, d, ParamKind::Ray, p, border);
        }
        let mut pf = [0.0; D];
        for i in 0..D {
            pf[i] = p[i] as f64;
        }
        self.contains_arr(pf, border)
    }

    pub fn contains_arr(&self, p: [f64; D], border: bool) -> bool {
        let mut second = [0.0; D];
        for i in 0..D {
            second[i] = self.origin[i] + self.dir[i];
        }
        let tol = linear_float_tol(self.origin, second, p);
        if self.dist_arr(p) > tol {
            return false;
        }
        if border {
            true
        } else {
            dist_arr(p, self.origin) > tol
        }
    }
}

impl<const D: usize> Line<D> {
    pub fn from_points_int(a: [i64; D], b: [i64; D]) -> Self {
        let mut af = [0.0; D];
        let mut df = [0.0; D];
        let mut exact_dir = [0i128; D];
        for i in 0..D {
            af[i] = a[i] as f64;
            let d = i128::from(b[i]) - i128::from(a[i]);
            df[i] = d as f64;
            exact_dir[i] = d;
        }
        Self {
            a: af,
            dir: df,
            exact: Some((a, exact_dir)),
        }
    }

    pub fn from_point_dir_int(a: [i64; D], dir: [i64; D]) -> Self {
        let mut af = [0.0; D];
        let mut df = [0.0; D];
        let mut exact_dir = [0i128; D];
        for i in 0..D {
            af[i] = a[i] as f64;
            df[i] = dir[i] as f64;
            exact_dir[i] = i128::from(dir[i]);
        }
        Self {
            a: af,
            dir: df,
            exact: Some((a, exact_dir)),
        }
    }

    pub fn from_points_float(a: [f64; D], b: [f64; D]) -> Self {
        let mut dir = [0.0; D];
        for i in 0..D {
            dir[i] = norm_f64(b[i] - a[i]);
        }
        Self {
            a: norm_f64_arr(a),
            dir,
            exact: None,
        }
    }

    pub fn from_point_dir_float(a: [f64; D], dir: [f64; D]) -> Self {
        Self {
            a: norm_f64_arr(a),
            dir: norm_f64_arr(dir),
            exact: None,
        }
    }

    pub fn at_arr(&self, t: f64) -> [f64; D] {
        let mut out = [0.0; D];
        for i in 0..D {
            out[i] = self.a[i] + t * self.dir[i];
        }
        out
    }

    pub fn project_arr(&self, p: [f64; D]) -> [f64; D] {
        project_linear(self.a, self.dir, ParamKind::Line, p)
    }

    pub fn dist_arr(&self, p: [f64; D]) -> f64 {
        dist_arr(self.project_arr(p), p)
    }

    pub fn contains_int(&self, p: [i64; D], border: bool) -> bool {
        if let Some((a, d)) = self.exact {
            return exact_linear_contains_int(a, d, ParamKind::Line, p, border);
        }
        let mut pf = [0.0; D];
        for i in 0..D {
            pf[i] = p[i] as f64;
        }
        self.contains_arr(pf)
    }

    pub fn contains_arr(&self, p: [f64; D]) -> bool {
        let mut second = [0.0; D];
        for i in 0..D {
            second[i] = self.a[i] + self.dir[i];
        }
        self.dist_arr(p) <= linear_float_tol(self.a, second, p)
    }
}

impl<const D: usize> Ball<D> {
    pub fn from_int(center: [i64; D], r: i64, name: &str, line: u32) -> EvalResult<Self> {
        if r < 0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: радиус не может быть отрицательным ({r})"),
            ));
        }
        let mut cf = [0.0; D];
        for i in 0..D {
            cf[i] = center[i] as f64;
        }
        Ok(Self {
            center: cf,
            r: r as f64,
            exact: Some((center, r)),
        })
    }

    pub fn from_float(center: [f64; D], r: f64, name: &str, line: u32) -> EvalResult<Self> {
        if !r.is_finite() || r < 0.0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: радиус должен быть конечным неотрицательным числом"),
            ));
        }
        Ok(Self {
            center: norm_f64_arr(center),
            r: norm_f64(r),
            exact: None,
        })
    }

    pub fn contains_int(&self, p: [i64; D], border: bool) -> bool {
        if let Some((c, r)) = self.exact {
            let mut d2 = U256::ZERO;
            for i in 0..D {
                let diff = (i128::from(p[i]) - i128::from(c[i])).unsigned_abs();
                d2 = d2.add(U256::square_u128(diff));
            }
            let r2 = U256::square_u128(u128::from(r.unsigned_abs()));
            return if border { d2 <= r2 } else { d2 < r2 };
        }
        let mut pf = [0.0; D];
        for i in 0..D {
            pf[i] = p[i] as f64;
        }
        self.contains_float(pf, border)
    }

    pub fn contains_float(&self, p: [f64; D], border: bool) -> bool {
        let d = dist_arr(self.center, p);
        let tol = EPS * self.r.max(1.0);
        if border {
            d <= self.r + tol
        } else {
            d < self.r - tol
        }
    }
}

impl Ball<2> {
    pub fn tangents_from(&self, p: (f64, f64)) -> Vec<(f64, f64)> {
        let vx = p.0 - self.center[0];
        let vy = p.1 - self.center[1];
        let d = vx.hypot(vy);
        let r_scale = self
            .r
            .max(d)
            .max(self.center[0].abs())
            .max(self.center[1].abs())
            .max(p.0.abs())
            .max(p.1.abs())
            .max(1.0);
        let tol = EPS.max(64.0 * f64::EPSILON * r_scale);
        if d < self.r - tol {
            return Vec::new();
        }
        if self.r <= tol {
            return vec![(self.center[0], self.center[1])];
        }
        if (d - self.r).abs() <= tol {
            return vec![p];
        }
        let h = ((d - self.r) * (d + self.r)).max(0.0).sqrt();
        let ux = vx / d;
        let uy = vy / d;
        let k1 = self.r / d;
        let b_dist = self.r * k1;
        let h_dist = h * k1;
        let bx = self.center[0] + b_dist * ux;
        let by = self.center[1] + b_dist * uy;
        let px = -uy * h_dist;
        let py = ux * h_dist;
        vec![
            (norm_f64(bx + px), norm_f64(by + py)),
            (norm_f64(bx - px), norm_f64(by - py)),
        ]
    }

    pub fn tangent_lines(&self, p: (f64, f64)) -> Vec<Line<2>> {
        let vx = p.0 - self.center[0];
        let vy = p.1 - self.center[1];
        let d = vx.hypot(vy);
        let r_scale = self
            .r
            .max(d)
            .max(self.center[0].abs())
            .max(self.center[1].abs())
            .max(p.0.abs())
            .max(p.1.abs())
            .max(1.0);
        let tol = EPS.max(64.0 * f64::EPSILON * r_scale);
        if d < self.r - tol || self.r <= tol {
            return Vec::new();
        }
        if (d - self.r).abs() <= tol {
            return vec![Line::from_point_dir_float([p.0, p.1], [-vy, vx])];
        }
        self.tangents_from(p)
            .into_iter()
            .map(|t| Line::from_points_float([p.0, p.1], [t.0, t.1]))
            .collect()
    }
}

// =========================================================================
// 2D/3D пересечения
// =========================================================================

#[derive(Clone, Copy)]
pub struct Linear2 {
    pub origin: [f64; 2],
    pub dir: [f64; 2],
    pub kind: ParamKind,
    pub exact: Option<([i128; 2], [i128; 2])>,
}

impl GeomValue {
    pub fn as_linear2(&self) -> Option<Linear2> {
        match self {
            GeomValue::Seg2(s) => Some(Linear2 {
                origin: s.a,
                dir: s.dir_arr(),
                kind: ParamKind::Segment,
                exact: s.exact.map(|(a, b)| {
                    (
                        [i128::from(a[0]), i128::from(a[1])],
                        [
                            i128::from(b[0]) - i128::from(a[0]),
                            i128::from(b[1]) - i128::from(a[1]),
                        ],
                    )
                }),
            }),
            GeomValue::Ray2(r) => Some(Linear2 {
                origin: r.origin,
                dir: r.dir,
                kind: ParamKind::Ray,
                exact: r
                    .exact
                    .map(|(o, d)| ([i128::from(o[0]), i128::from(o[1])], d)),
            }),
            GeomValue::Line2(l) => Some(Linear2 {
                origin: l.a,
                dir: l.dir,
                kind: ParamKind::Line,
                exact: l
                    .exact
                    .map(|(a, d)| ([i128::from(a[0]), i128::from(a[1])], d)),
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Bound1D {
    NegInf,
    Finite(i128),
    PosInf,
}

fn exact_1d_interval(o: i128, d: i128, kind: ParamKind) -> (Bound1D, Bound1D) {
    match kind {
        ParamKind::Line => (Bound1D::NegInf, Bound1D::PosInf),
        ParamKind::Ray => {
            if d > 0 {
                (Bound1D::Finite(o), Bound1D::PosInf)
            } else {
                (Bound1D::NegInf, Bound1D::Finite(o))
            }
        }
        ParamKind::Segment => {
            let end = o + d;
            (Bound1D::Finite(o.min(end)), Bound1D::Finite(o.max(end)))
        }
    }
}

fn exact_point_on_linear2(
    pt: [i128; 2],
    o: [i128; 2],
    d: [i128; 2],
    kind: ParamKind,
    border: bool,
) -> bool {
    let v = [pt[0] - o[0], pt[1] - o[1]];
    if d[0] == 0 && d[1] == 0 {
        return border && v[0] == 0 && v[1] == 0;
    }
    if sign_det2_i128(v[0], d[1], v[1], d[0]) != 0 {
        return false;
    }
    let axis = usize::from(d[0] == 0);
    param_ok_rat(kind, v[axis], d[axis], border)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RatBound {
    NegInf,
    Val(i128, i128), // invariant: den > 0
    PosInf,
}

impl Ord for RatBound {
    fn cmp(&self, other: &Self) -> Ordering {
        match (*self, *other) {
            (Self::NegInf, Self::NegInf) | (Self::PosInf, Self::PosInf) => Ordering::Equal,
            (Self::NegInf, _) | (_, Self::PosInf) => Ordering::Less,
            (Self::PosInf, _) | (_, Self::NegInf) => Ordering::Greater,
            (Self::Val(n1, d1), Self::Val(n2, d2)) => cmp_prod_i128(n1, d2, n2, d1),
        }
    }
}

impl PartialOrd for RatBound {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn linear_1d_interval(o: f64, d: f64, kind: ParamKind) -> (f64, f64, bool, bool) {
    match kind {
        ParamKind::Line => {
            if d.abs() <= EPS {
                (o, o, true, true)
            } else {
                (f64::NEG_INFINITY, f64::INFINITY, false, false)
            }
        }
        ParamKind::Ray => {
            if d > EPS {
                (o, f64::INFINITY, true, false)
            } else if d < -EPS {
                (f64::NEG_INFINITY, o, false, true)
            } else {
                (o, o, true, true)
            }
        }
        ParamKind::Segment => {
            let end = o + d;
            if o <= end {
                (o, end, true, true)
            } else {
                (end, o, true, true)
            }
        }
    }
}

fn point_on_linear2(pt: [f64; 2], l: &Linear2, border: bool) -> bool {
    let proj = project_linear(l.origin, l.dir, l.kind, pt);
    let second = [l.origin[0] + l.dir[0], l.origin[1] + l.dir[1]];
    let tol = linear_float_tol(l.origin, second, pt);
    if dist_arr(proj, pt) > tol {
        return false;
    }
    if border {
        return true;
    }
    match l.kind {
        ParamKind::Line => true,
        ParamKind::Ray => dist_arr(pt, l.origin) > tol,
        ParamKind::Segment => dist_arr(pt, l.origin) > tol && dist_arr(pt, second) > tol,
    }
}

pub fn linear_intersects(l1: &Linear2, l2: &Linear2, border: bool) -> bool {
    if let (Some((p, r)), Some((q, s))) = (l1.exact, l2.exact) {
        let den = I256::det2(r[0], s[1], r[1], s[0]);
        let qp = [q[0] - p[0], q[1] - p[1]];
        if !den.is_zero() {
            let t_num = I256::det2(qp[0], s[1], qp[1], s[0]);
            let u_num = I256::det2(qp[0], r[1], qp[1], r[0]);
            return param_ok_i256(l1.kind, t_num, den, border)
                && param_ok_i256(l2.kind, u_num, den, border);
        }
        if r == [0, 0] && s == [0, 0] {
            return border && p == q;
        }
        if r == [0, 0] {
            return exact_point_on_linear2(p, q, s, l2.kind, border);
        }
        if s == [0, 0] {
            return exact_point_on_linear2(q, p, r, l1.kind, border);
        }
        if sign_det2_i128(qp[0], r[1], qp[1], r[0]) != 0 {
            return false;
        }
        let axis = usize::from(r[0] == 0);
        let (a_lo, a_hi) = exact_1d_interval(p[axis], r[axis], l1.kind);
        let (b_lo, b_hi) = exact_1d_interval(q[axis], s[axis], l2.kind);
        let lo = a_lo.max(b_lo);
        let hi = a_hi.min(b_hi);
        return if border { lo <= hi } else { lo < hi };
    }
    let (p, r) = (l1.origin, l1.dir);
    let (q, s) = (l2.origin, l2.dir);
    let r_norm = r[0].hypot(r[1]);
    let s_norm = s[0].hypot(s[1]);
    let den = r[0] * s[1] - r[1] * s[0];
    let scale = (r_norm * s_norm).max(1.0);
    if den.abs() > EPS * scale {
        let qpx = q[0] - p[0];
        let qpy = q[1] - p[1];
        let t = (qpx * s[1] - qpy * s[0]) / den;
        let u = (qpx * r[1] - qpy * r[0]) / den;
        return param_ok_f64(l1.kind, t, border) && param_ok_f64(l2.kind, u, border);
    }
    if r_norm <= EPS && s_norm <= EPS {
        let tol = linear_float_tol(p, p, q);
        return border && (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    }
    if r_norm <= EPS {
        return point_on_linear2(p, l2, border);
    }
    if s_norm <= EPS {
        return point_on_linear2(q, l1, border);
    }
    let qpx = q[0] - p[0];
    let qpy = q[1] - p[1];
    let cross_qp = (qpx * r[1] - qpy * r[0]).abs();
    let p_end = [p[0] + r[0], p[1] + r[1]];
    let q_end = [q[0] + s[0], q[1] + s[1]];
    let tol = linear_float_tol(p, p_end, q).max(linear_float_tol(q, q_end, p));
    if cross_qp > tol * r_norm {
        return false;
    }
    let axis = usize::from(r[1].abs() > r[0].abs());
    let (a_lo, a_hi, _, _) = linear_1d_interval(p[axis], r[axis], l1.kind);
    let (b_lo, b_hi, _, _) = linear_1d_interval(q[axis], s[axis], l2.kind);
    let lo = a_lo.max(b_lo);
    let hi = a_hi.min(b_hi);
    if border {
        lo <= hi + tol
    } else {
        lo < hi - tol
    }
}

pub fn linear_intersect_point(l1: &Linear2, l2: &Linear2, border: bool) -> Option<(f64, f64)> {
    if let (Some((p, r)), Some((q, s))) = (l1.exact, l2.exact) {
        let den = I256::det2(r[0], s[1], r[1], s[0]);
        let qp = [q[0] - p[0], q[1] - p[1]];
        if !den.is_zero() {
            let t_num = I256::det2(qp[0], s[1], qp[1], s[0]);
            let u_num = I256::det2(qp[0], r[1], qp[1], r[0]);
            if !param_ok_i256(l1.kind, t_num, den, border)
                || !param_ok_i256(l2.kind, u_num, den, border)
            {
                return None;
            }
            let x_num = den.scale_i128(p[0]).add(t_num.scale_i128(r[0]));
            let y_num = den.scale_i128(p[1]).add(t_num.scale_i128(r[1]));
            let den_f = den.to_f64();
            return Some((
                norm_f64(x_num.to_f64() / den_f),
                norm_f64(y_num.to_f64() / den_f),
            ));
        }
        if !border {
            return None;
        }
        if r == [0, 0] && s == [0, 0] {
            return (p == q).then_some((norm_f64(p[0] as f64), norm_f64(p[1] as f64)));
        }
        if r == [0, 0] {
            return exact_point_on_linear2(p, q, s, l2.kind, true)
                .then_some((norm_f64(p[0] as f64), norm_f64(p[1] as f64)));
        }
        if s == [0, 0] {
            return exact_point_on_linear2(q, p, r, l1.kind, true)
                .then_some((norm_f64(q[0] as f64), norm_f64(q[1] as f64)));
        }
        if sign_det2_i128(qp[0], r[1], qp[1], r[0]) != 0 {
            return None;
        }
        let axis = usize::from(r[0] == 0);
        let (a_lo, a_hi) = exact_1d_interval(p[axis], r[axis], l1.kind);
        let (b_lo, b_hi) = exact_1d_interval(q[axis], s[axis], l2.kind);
        let lo = a_lo.max(b_lo);
        let hi = a_hi.min(b_hi);
        if lo == hi
            && let Bound1D::Finite(coord) = lo
        {
            if l1.kind != ParamKind::Line && p[axis] == coord {
                return Some((norm_f64(p[0] as f64), norm_f64(p[1] as f64)));
            }
            if l1.kind == ParamKind::Segment && p[axis] + r[axis] == coord {
                return Some((
                    norm_f64((p[0] + r[0]) as f64),
                    norm_f64((p[1] + r[1]) as f64),
                ));
            }
            if l2.kind != ParamKind::Line && q[axis] == coord {
                return Some((norm_f64(q[0] as f64), norm_f64(q[1] as f64)));
            }
            if l2.kind == ParamKind::Segment && q[axis] + s[axis] == coord {
                return Some((
                    norm_f64((q[0] + s[0]) as f64),
                    norm_f64((q[1] + s[1]) as f64),
                ));
            }
        }
        return None;
    }
    let (p, r) = (l1.origin, l1.dir);
    let (q, s) = (l2.origin, l2.dir);
    let r_norm = r[0].hypot(r[1]);
    let s_norm = s[0].hypot(s[1]);
    let den = r[0] * s[1] - r[1] * s[0];
    let scale = (r_norm * s_norm).max(1.0);
    if den.abs() > EPS * scale {
        let qpx = q[0] - p[0];
        let qpy = q[1] - p[1];
        let t = (qpx * s[1] - qpy * s[0]) / den;
        let u = (qpx * r[1] - qpy * r[0]) / den;
        if param_ok_f64(l1.kind, t, border) && param_ok_f64(l2.kind, u, border) {
            return Some((norm_f64(p[0] + t * r[0]), norm_f64(p[1] + t * r[1])));
        }
        return None;
    }
    if !border {
        return None;
    }
    let p_end = [p[0] + r[0], p[1] + r[1]];
    let q_end = [q[0] + s[0], q[1] + s[1]];
    let tol = linear_float_tol(p, p_end, q).max(linear_float_tol(q, q_end, p));
    if r_norm <= EPS && s_norm <= EPS {
        return ((p[0] - q[0]).hypot(p[1] - q[1]) <= tol).then_some((p[0], p[1]));
    }
    if r_norm <= EPS {
        return point_on_linear2(p, l2, true).then_some((p[0], p[1]));
    }
    if s_norm <= EPS {
        return point_on_linear2(q, l1, true).then_some((q[0], q[1]));
    }
    let qpx = q[0] - p[0];
    let qpy = q[1] - p[1];
    if (qpx * r[1] - qpy * r[0]).abs() > tol * r_norm {
        return None;
    }
    let axis = usize::from(r[1].abs() > r[0].abs());
    let (a_lo, a_hi, _, _) = linear_1d_interval(p[axis], r[axis], l1.kind);
    let (b_lo, b_hi, _, _) = linear_1d_interval(q[axis], s[axis], l2.kind);
    let lo = a_lo.max(b_lo);
    let hi = a_hi.min(b_hi);
    if lo.is_finite() && hi.is_finite() && (lo - hi).abs() <= tol {
        let t = (lo - p[axis]) / r[axis];
        return Some((norm_f64(p[0] + t * r[0]), norm_f64(p[1] + t * r[1])));
    }
    None
}

pub fn linear_box_intersect_points(
    lin: &Linear2,
    rect: &AABox<2>,
    border: bool,
) -> Vec<(f64, f64)> {
    if rect.empty {
        return Vec::new();
    }
    if let Some((p, r)) = lin.exact {
        if !border && (rect.lo[0] >= rect.hi[0] || rect.lo[1] >= rect.hi[1]) {
            return Vec::new();
        }
        let (mut t_min, mut t_max) = match lin.kind {
            ParamKind::Line => (RatBound::NegInf, RatBound::PosInf),
            ParamKind::Ray => (RatBound::Val(0, 1), RatBound::PosInf),
            ParamKind::Segment => (RatBound::Val(0, 1), RatBound::Val(1, 1)),
        };
        for i in 0..2 {
            let lo = i128::from(rect.lo[i]);
            let hi = i128::from(rect.hi[i]);
            let o = p[i];
            let d = r[i];
            if d == 0 {
                if border {
                    if o < lo || o > hi {
                        return Vec::new();
                    }
                } else if o <= lo || o >= hi {
                    return Vec::new();
                }
            } else if d > 0 {
                t_min = t_min.max(RatBound::Val(lo - o, d));
                t_max = t_max.min(RatBound::Val(hi - o, d));
            } else {
                t_min = t_min.max(RatBound::Val(o - hi, -d));
                t_max = t_max.min(RatBound::Val(o - lo, -d));
            }
            if border {
                if t_min > t_max {
                    return Vec::new();
                }
            } else if t_min >= t_max {
                return Vec::new();
            }
        }
        if r == [0, 0] {
            let on_b = p[0] == i128::from(rect.lo[0])
                || p[0] == i128::from(rect.hi[0])
                || p[1] == i128::from(rect.lo[1])
                || p[1] == i128::from(rect.hi[1]);
            return if border && on_b {
                vec![(norm_f64(p[0] as f64), norm_f64(p[1] as f64))]
            } else {
                Vec::new()
            };
        }
        let mut out = Vec::new();
        let lo0 = i128::from(rect.lo[0]);
        let hi0 = i128::from(rect.hi[0]);
        let lo1 = i128::from(rect.lo[1]);
        let hi1 = i128::from(rect.hi[1]);
        for bound in [t_min, t_max] {
            let RatBound::Val(num, den) = bound else {
                continue;
            };
            if !param_ok_rat(lin.kind, num, den, border) {
                continue;
            }
            let x_num = I256::mul_i128(p[0], den).add(I256::mul_i128(r[0], num));
            let y_num = I256::mul_i128(p[1], den).add(I256::mul_i128(r[1], num));
            let on_border = x_num == I256::mul_i128(lo0, den)
                || x_num == I256::mul_i128(hi0, den)
                || y_num == I256::mul_i128(lo1, den)
                || y_num == I256::mul_i128(hi1, den);
            if on_border {
                let den_f = den as f64;
                let pt = (
                    norm_f64(x_num.to_f64() / den_f),
                    norm_f64(y_num.to_f64() / den_f),
                );
                if !out.contains(&pt) {
                    out.push(pt);
                }
            }
        }
        return out;
    }

    let (mut t_min, mut t_max) = match lin.kind {
        ParamKind::Line => (f64::NEG_INFINITY, f64::INFINITY),
        ParamKind::Ray => (0.0, f64::INFINITY),
        ParamKind::Segment => (0.0, 1.0),
    };
    let (x0, y0) = (lin.origin[0], lin.origin[1]);
    let (dx, dy) = (lin.dir[0], lin.dir[1]);
    let (lx, rx) = (rect.lo[0] as f64, rect.hi[0] as f64);
    let (ty, by) = (rect.lo[1] as f64, rect.hi[1] as f64);
    if !border && (lx >= rx || ty >= by) {
        return Vec::new();
    }
    let dir_len = dx.hypot(dy);
    let p_tol = EPS * dir_len.max(1.0);
    let t_tol = EPS / dir_len.max(1.0);
    let end = [x0 + dx, y0 + dy];
    let tol = linear_float_tol([lx, ty], [rx, by], lin.origin).max(linear_float_tol(
        [lx, ty],
        [rx, by],
        end,
    ));

    for (p, q) in [(-dx, x0 - lx), (dx, rx - x0), (-dy, y0 - ty), (dy, by - y0)] {
        if p.abs() <= p_tol {
            if if border { q < -tol } else { q <= tol } {
                return Vec::new();
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t_min = t_min.max(r);
            } else {
                t_max = t_max.min(r);
            }
            if if border {
                t_min > t_max + t_tol
            } else {
                t_min >= t_max - t_tol
            } {
                return Vec::new();
            }
        }
    }
    if !border && (t_max - t_min) <= t_tol {
        return Vec::new();
    }
    let param_tol = t_tol.max(64.0 * f64::EPSILON);
    let mut out = Vec::new();
    for t in [t_min, t_max] {
        if !t.is_finite() || !param_ok_f64_tol(lin.kind, t, border, param_tol) {
            continue;
        }
        let mut pt = (x0 + t * dx, y0 + t * dy);
        let in_x_slab = pt.0 >= lx - tol && pt.0 <= rx + tol;
        let in_y_slab = pt.1 >= ty - tol && pt.1 <= by + tol;
        let on_border = (pt.0 - lx).abs() <= tol
            || (pt.0 - rx).abs() <= tol
            || (pt.1 - ty).abs() <= tol
            || (pt.1 - by).abs() <= tol;
        if on_border && in_x_slab && in_y_slab {
            if (pt.0 - lx).abs() <= tol {
                pt.0 = lx;
            } else if (pt.0 - rx).abs() <= tol {
                pt.0 = rx;
            }
            if (pt.1 - ty).abs() <= tol {
                pt.1 = ty;
            } else if (pt.1 - by).abs() <= tol {
                pt.1 = by;
            }
            pt = (norm_f64(pt.0), norm_f64(pt.1));
            if !out
                .iter()
                .any(|&(ox, oy): &(f64, f64)| (ox - pt.0).hypot(oy - pt.1) <= tol)
            {
                out.push(pt);
            }
        }
    }
    out
}

pub fn linear_box_intersects(lin: &Linear2, rect: &AABox<2>, border: bool) -> bool {
    if rect.empty {
        return false;
    }
    if let Some((p, r)) = lin.exact {
        if !border && (rect.lo[0] >= rect.hi[0] || rect.lo[1] >= rect.hi[1]) {
            return false;
        }
        let (mut t_min, mut t_max) = match lin.kind {
            ParamKind::Line => (RatBound::NegInf, RatBound::PosInf),
            ParamKind::Ray => (RatBound::Val(0, 1), RatBound::PosInf),
            ParamKind::Segment => (RatBound::Val(0, 1), RatBound::Val(1, 1)),
        };
        for i in 0..2 {
            let lo = i128::from(rect.lo[i]);
            let hi = i128::from(rect.hi[i]);
            let o = p[i];
            let d = r[i];
            if d == 0 {
                if border {
                    if o < lo || o > hi {
                        return false;
                    }
                } else if o <= lo || o >= hi {
                    return false;
                }
            } else if d > 0 {
                t_min = t_min.max(RatBound::Val(lo - o, d));
                t_max = t_max.min(RatBound::Val(hi - o, d));
            } else {
                t_min = t_min.max(RatBound::Val(o - hi, -d));
                t_max = t_max.min(RatBound::Val(o - lo, -d));
            }
            if border {
                if t_min > t_max {
                    return false;
                }
            } else if t_min >= t_max {
                return false;
            }
        }
        return true;
    }
    let (mut t_min, mut t_max) = match lin.kind {
        ParamKind::Line => (f64::NEG_INFINITY, f64::INFINITY),
        ParamKind::Ray => (0.0, f64::INFINITY),
        ParamKind::Segment => (0.0, 1.0),
    };
    let (x0, y0) = (lin.origin[0], lin.origin[1]);
    let (dx, dy) = (lin.dir[0], lin.dir[1]);
    let p_tol = EPS * dx.hypot(dy).max(1.0);
    let pad = if border { EPS } else { -EPS };
    let (lx, rx) = (rect.lo[0] as f64 - pad, rect.hi[0] as f64 + pad);
    let (ty, by) = (rect.lo[1] as f64 - pad, rect.hi[1] as f64 + pad);
    if lx > rx || ty > by {
        return false;
    }
    for (p, q) in [(-dx, x0 - lx), (dx, rx - x0), (-dy, y0 - ty), (dy, by - y0)] {
        if p.abs() <= p_tol {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t_min = t_min.max(r);
            } else {
                t_max = t_max.min(r);
            }
            if border {
                if t_min > t_max {
                    return false;
                }
            } else if t_min >= t_max {
                return false;
            }
        }
    }
    true
}

pub fn linear_circle_intersect(lin: &Linear2, c: &Ball<2>, border: bool) -> Vec<(f64, f64)> {
    if lin.exact.is_some() && c.exact.is_some() && !linear_circle_intersects(lin, c, true) {
        return Vec::new();
    }
    let (ox, oy) = (lin.origin[0] - c.center[0], lin.origin[1] - c.center[1]);
    let (dx, dy) = (lin.dir[0], lin.dir[1]);
    let dir_len = dx.hypot(dy);
    let r_scale = c.r.max(c.center[0].abs()).max(c.center[1].abs()).max(1.0);
    let tol = EPS.max(64.0 * f64::EPSILON * r_scale);
    if dir_len <= EPS {
        let on = (ox.hypot(oy) - c.r).abs() <= tol;
        return if border && on {
            vec![(lin.origin[0], lin.origin[1])]
        } else {
            Vec::new()
        };
    }
    let ux = dx / dir_len;
    let uy = dy / dir_len;
    let s_mid = -(ox * ux + oy * uy);
    let t_mid = s_mid / dir_len;
    let px = ox + s_mid * ux;
    let py = oy + s_mid * uy;
    let d_perp = px.hypot(py);
    let tol = EPS.max(64.0 * f64::EPSILON * r_scale.max(d_perp));
    if d_perp > c.r + tol {
        return Vec::new();
    }
    let t_tol = (tol / dir_len).max(64.0 * f64::EPSILON);
    if (c.r - d_perp).abs() <= tol {
        return if param_ok_f64_tol(lin.kind, t_mid, border, t_tol) {
            vec![(norm_f64(c.center[0] + px), norm_f64(c.center[1] + py))]
        } else {
            Vec::new()
        };
    }
    let ds = ((c.r - d_perp) * (c.r + d_perp)).max(0.0).sqrt();
    let dt = ds / dir_len;
    let t1 = t_mid - dt;
    let t2 = t_mid + dt;
    let mut out = Vec::new();
    for t in [t1, t2] {
        if param_ok_f64_tol(lin.kind, t, border, t_tol) {
            let pt = (
                norm_f64(lin.origin[0] + t * dx),
                norm_f64(lin.origin[1] + t * dy),
            );
            if !out
                .iter()
                .any(|&(qx, qy): &(f64, f64)| (qx - pt.0).hypot(qy - pt.1) <= tol)
            {
                out.push(pt);
            }
        }
    }
    out
}

pub fn linear_circle_intersects(lin: &Linear2, c: &Ball<2>, border: bool) -> bool {
    if let (Some((p, r)), Some((center, rad))) = (lin.exact, c.exact) {
        if !border && rad == 0 {
            return false;
        }
        let rad2 = U256::square_u128(u128::from(rad.unsigned_abs()));
        let w = [i128::from(center[0]) - p[0], i128::from(center[1]) - p[1]];
        let r2 = U256::square_u128(r[0].unsigned_abs()).add(U256::square_u128(r[1].unsigned_abs()));
        if r2.is_zero() {
            let d2 =
                U256::square_u128(w[0].unsigned_abs()).add(U256::square_u128(w[1].unsigned_abs()));
            return if border { d2 <= rad2 } else { d2 < rad2 };
        }
        let dot = I256::dot2(w[0], r[0], w[1], r[1]);
        if lin.kind != ParamKind::Line && dot <= I256::ZERO {
            let d2 =
                U256::square_u128(w[0].unsigned_abs()).add(U256::square_u128(w[1].unsigned_abs()));
            return if border { d2 <= rad2 } else { d2 < rad2 };
        }
        if lin.kind == ParamKind::Segment && dot >= I256::from_u256(r2, false) {
            let wb = [w[0] - r[0], w[1] - r[1]];
            let d2 = U256::square_u128(wb[0].unsigned_abs())
                .add(U256::square_u128(wb[1].unsigned_abs()));
            return if border { d2 <= rad2 } else { d2 < rad2 };
        }
        let cross = I256::det2(w[0], r[1], w[1], r[0]).mag;
        let lhs = cross.mul_wide(cross);
        let rhs = rad2.mul_wide(r2);
        return if border { lhs <= rhs } else { lhs < rhs };
    }
    if !border && c.r <= EPS {
        return false;
    }
    let closest = project_linear(lin.origin, lin.dir, lin.kind, c.center);
    let d = dist_arr(closest, c.center);
    let tol = EPS * c.r.max(1.0);
    if border {
        d <= c.r + tol
    } else {
        d < c.r - tol
    }
}

pub fn circle_circle_intersect(c1: &Ball<2>, c2: &Ball<2>) -> Vec<(f64, f64)> {
    if let (Some((p1, r1)), Some((p2, r2))) = (c1.exact, c2.exact) {
        let d2 = U256::square_u128((i128::from(p2[0]) - i128::from(p1[0])).unsigned_abs()).add(
            U256::square_u128((i128::from(p2[1]) - i128::from(p1[1])).unsigned_abs()),
        );
        if d2.is_zero() {
            return if r1 == 0 && r2 == 0 {
                vec![(c1.center[0], c1.center[1])]
            } else {
                Vec::new()
            };
        }
        let sum_r = u128::from(r1.unsigned_abs()) + u128::from(r2.unsigned_abs());
        let diff_r = u128::from(r1.unsigned_abs()).abs_diff(u128::from(r2.unsigned_abs()));
        if d2 > U256::square_u128(sum_r) || d2 < U256::square_u128(diff_r) {
            return Vec::new();
        }
    }
    let dx = c2.center[0] - c1.center[0];
    let dy = c2.center[1] - c1.center[1];
    let d = dx.hypot(dy);
    let r_scale = (c1.r + c2.r)
        .max(c1.center[0].abs())
        .max(c1.center[1].abs())
        .max(c2.center[0].abs())
        .max(c2.center[1].abs())
        .max(1.0);
    let tol = EPS.max(64.0 * f64::EPSILON * r_scale);
    if d <= tol {
        if c1.r <= tol && c2.r <= tol {
            return vec![(c1.center[0], c1.center[1])];
        }
        return Vec::new();
    }
    if d > c1.r + c2.r + tol || d < (c1.r - c2.r).abs() - tol {
        return Vec::new();
    }
    let a = ((c1.r - c2.r) * (c1.r + c2.r) / d + d) * 0.5;
    let xm = norm_f64(c1.center[0] + a * (dx / d));
    let ym = norm_f64(c1.center[1] + a * (dy / d));
    if (c1.r - a.abs()).abs() <= tol {
        return vec![(xm, ym)];
    }
    if a.abs() > c1.r + tol {
        return Vec::new();
    }
    let h = ((c1.r - a) * (c1.r + a)).max(0.0).sqrt();
    let rx = -dy * (h / d);
    let ry = dx * (h / d);
    vec![
        (norm_f64(xm + rx), norm_f64(ym + ry)),
        (norm_f64(xm - rx), norm_f64(ym - ry)),
    ]
}

pub fn circle_box_intersect(c: &Ball<2>, rect: &AABox<2>) -> Vec<(f64, f64)> {
    if rect.empty {
        return Vec::new();
    }
    let (lx, rx) = (rect.lo[0], rect.hi[0]);
    let (ty, by) = (rect.lo[1], rect.hi[1]);
    let edges = [
        GeomValue::Seg2(Segment::from_int([lx, ty], [rx, ty])),
        GeomValue::Seg2(Segment::from_int([rx, ty], [rx, by])),
        GeomValue::Seg2(Segment::from_int([rx, by], [lx, by])),
        GeomValue::Seg2(Segment::from_int([lx, by], [lx, ty])),
    ];
    let mut out: Vec<(f64, f64)> = Vec::new();
    for edge in &edges {
        let lin = edge.as_linear2().unwrap();
        for pt in linear_circle_intersect(&lin, c, true) {
            if !out
                .iter()
                .any(|&(ox, oy)| (ox - pt.0).hypot(oy - pt.1) <= 1e-7)
            {
                out.push(pt);
            }
        }
    }
    out
}

pub fn ball_intersects<const D: usize>(c1: &Ball<D>, c2: &Ball<D>, border: bool) -> bool {
    if let (Some((p1, r1)), Some((p2, r2))) = (c1.exact, c2.exact) {
        if !border && (r1 == 0 || r2 == 0) {
            return false;
        }
        let mut d2 = U256::ZERO;
        for i in 0..D {
            let diff = (i128::from(p1[i]) - i128::from(p2[i])).unsigned_abs();
            d2 = d2.add(U256::square_u128(diff));
        }
        let sum_r = u128::from(r1.unsigned_abs()) + u128::from(r2.unsigned_abs());
        let sum_r2 = U256::square_u128(sum_r);
        return if border { d2 <= sum_r2 } else { d2 < sum_r2 };
    }
    if !border && (c1.r <= EPS || c2.r <= EPS) {
        return false;
    }
    let d = dist_arr(c1.center, c2.center);
    let sum = c1.r + c2.r;
    let tol = EPS * sum.max(1.0);
    if border {
        d <= sum + tol
    } else {
        d < sum - tol
    }
}

pub fn ball_box_intersects<const D: usize>(c: &Ball<D>, rect: &AABox<D>, border: bool) -> bool {
    if rect.empty {
        return false;
    }
    if let Some((center, r)) = c.exact {
        if !border && (r == 0 || (0..D).any(|i| rect.lo[i] >= rect.hi[i])) {
            return false;
        }
        let mut d2 = U256::ZERO;
        for i in 0..D {
            let clamped = center[i].clamp(rect.lo[i], rect.hi[i]);
            let diff = (i128::from(center[i]) - i128::from(clamped)).unsigned_abs();
            d2 = d2.add(U256::square_u128(diff));
        }
        let r2 = U256::square_u128(u128::from(r.unsigned_abs()));
        return if border { d2 <= r2 } else { d2 < r2 };
    }
    if !border && (c.r <= EPS || (0..D).any(|i| rect.lo[i] >= rect.hi[i])) {
        return false;
    }
    let mut closest = [0.0; D];
    for i in 0..D {
        closest[i] = c.center[i].clamp(rect.lo[i] as f64, rect.hi[i] as f64);
    }
    let d = dist_arr(c.center, closest);
    let tol = EPS * c.r.max(1.0);
    if border {
        d <= c.r + tol
    } else {
        d < c.r - tol
    }
}

// =========================================================================
// Обёртка GeomValue для компактного представления в Value (<= 16 байт)
// =========================================================================

#[derive(Clone, Debug)]
pub enum GeomValue {
    Box2(AABox<2>),
    Box3(AABox<3>),
    Seg2(Segment<2>),
    Seg3(Segment<3>),
    Ray2(Ray<2>),
    Ray3(Ray<3>),
    Line2(Line<2>),
    Line3(Line<3>),
    Ball2(Ball<2>),
    Ball3(Ball<3>),
}

fn cmp_f64_arr<const D: usize>(a: &[f64; D], b: &[f64; D]) -> Ordering {
    for i in 0..D {
        match norm_f64(a[i]).total_cmp(&norm_f64(b[i])) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

impl GeomValue {
    fn tag(&self) -> u8 {
        match self {
            GeomValue::Box2(_) => 0,
            GeomValue::Box3(_) => 1,
            GeomValue::Seg2(_) => 2,
            GeomValue::Seg3(_) => 3,
            GeomValue::Ray2(_) => 4,
            GeomValue::Ray3(_) => 5,
            GeomValue::Line2(_) => 6,
            GeomValue::Line3(_) => 7,
            GeomValue::Ball2(_) => 8,
            GeomValue::Ball3(_) => 9,
        }
    }

    pub fn geom_eq(&self, other: &Self) -> bool {
        self == other
    }

    pub fn show_string(&self) -> String {
        let mut out = String::new();
        match self {
            GeomValue::Box2(r) => {
                if r.empty {
                    out.push_str("Rectangle()");
                } else {
                    let _ = write!(
                        out,
                        "Rectangle(({}, {}), ({}, {}))",
                        r.lo[0], r.lo[1], r.hi[0], r.hi[1]
                    );
                }
            }
            GeomValue::Box3(b) => {
                if b.empty {
                    out.push_str("Box()");
                } else {
                    let _ = write!(
                        out,
                        "Box(({}, {}, {}), ({}, {}, {}))",
                        b.lo[0], b.lo[1], b.lo[2], b.hi[0], b.hi[1], b.hi[2]
                    );
                }
            }
            GeomValue::Seg2(s) => {
                out.push_str("Segment(");
                fmt_f64_arr(&s.a, &mut out);
                out.push_str(", ");
                fmt_f64_arr(&s.b, &mut out);
                out.push(')');
            }
            GeomValue::Seg3(s) => {
                out.push_str("Segment(");
                fmt_f64_arr(&s.a, &mut out);
                out.push_str(", ");
                fmt_f64_arr(&s.b, &mut out);
                out.push(')');
            }
            GeomValue::Ray2(r) => {
                out.push_str("Ray(");
                fmt_f64_arr(&r.origin, &mut out);
                out.push_str(", ");
                fmt_f64_arr(&r.dir, &mut out);
                out.push(')');
            }
            GeomValue::Ray3(r) => {
                out.push_str("Ray(");
                fmt_f64_arr(&r.origin, &mut out);
                out.push_str(", ");
                fmt_f64_arr(&r.dir, &mut out);
                out.push(')');
            }
            GeomValue::Line2(l) => {
                out.push_str("Line(");
                fmt_f64_arr(&l.a, &mut out);
                out.push_str(", dir=");
                fmt_f64_arr(&l.dir, &mut out);
                out.push(')');
            }
            GeomValue::Line3(l) => {
                out.push_str("Line(");
                fmt_f64_arr(&l.a, &mut out);
                out.push_str(", dir=");
                fmt_f64_arr(&l.dir, &mut out);
                out.push(')');
            }
            GeomValue::Ball2(c) => {
                out.push_str("Circle(");
                fmt_f64_arr(&c.center, &mut out);
                out.push_str(", ");
                fmt_f64(c.r, &mut out);
                out.push(')');
            }
            GeomValue::Ball3(c) => {
                out.push_str("Sphere(");
                fmt_f64_arr(&c.center, &mut out);
                out.push_str(", ");
                fmt_f64(c.r, &mut out);
                out.push(')');
            }
        }
        out
    }

    pub fn intersects_with(&self, other: &Self, border: bool, line: u32) -> EvalResult<bool> {
        if let (Some(l1), Some(l2)) = (self.as_linear2(), other.as_linear2()) {
            return Ok(linear_intersects(&l1, &l2, border));
        }
        if let (Some(lin), GeomValue::Box2(r)) = (self.as_linear2(), other) {
            return Ok(linear_box_intersects(&lin, r, border));
        }
        if let (GeomValue::Box2(r), Some(lin)) = (self, other.as_linear2()) {
            return Ok(linear_box_intersects(&lin, r, border));
        }
        if let (Some(lin), GeomValue::Ball2(c)) = (self.as_linear2(), other) {
            return Ok(linear_circle_intersects(&lin, c, border));
        }
        if let (GeomValue::Ball2(c), Some(lin)) = (self, other.as_linear2()) {
            return Ok(linear_circle_intersects(&lin, c, border));
        }
        match (self, other) {
            (GeomValue::Box2(a), GeomValue::Box2(b)) => Ok(a.overlaps(b, border)),
            (GeomValue::Box3(a), GeomValue::Box3(b)) => Ok(a.overlaps(b, border)),
            (GeomValue::Ball2(a), GeomValue::Ball2(b)) => Ok(ball_intersects(a, b, border)),
            (GeomValue::Ball3(a), GeomValue::Ball3(b)) => Ok(ball_intersects(a, b, border)),
            (GeomValue::Ball2(c), GeomValue::Box2(r))
            | (GeomValue::Box2(r), GeomValue::Ball2(c)) => Ok(ball_box_intersects(c, r, border)),
            (GeomValue::Ball3(c), GeomValue::Box3(r))
            | (GeomValue::Box3(r), GeomValue::Ball3(c)) => Ok(ball_box_intersects(c, r, border)),
            _ => Err(EvalError::runtime(
                line,
                "intersects не определён для данной пары примитивов",
            )),
        }
    }

    pub fn intersect_with(&self, other: &Self, border: bool, line: u32) -> EvalResult<Value> {
        if let (Some(l1), Some(l2)) = (self.as_linear2(), other.as_linear2()) {
            return Ok(match linear_intersect_point(&l1, &l2, border) {
                Some((x, y)) => fpair_val(x, y),
                None => Value::Null,
            });
        }
        if let (Some(lin), GeomValue::Box2(r)) = (self.as_linear2(), other) {
            let pts = linear_box_intersect_points(&lin, r, border);
            return Ok(fpair_list(pts));
        }
        if let (GeomValue::Box2(r), Some(lin)) = (self, other.as_linear2()) {
            let pts = linear_box_intersect_points(&lin, r, border);
            return Ok(fpair_list(pts));
        }
        if let (Some(lin), GeomValue::Ball2(c)) = (self.as_linear2(), other) {
            let pts = linear_circle_intersect(&lin, c, border);
            return Ok(fpair_list(pts));
        }
        if let (GeomValue::Ball2(c), Some(lin)) = (self, other.as_linear2()) {
            let pts = linear_circle_intersect(&lin, c, border);
            return Ok(fpair_list(pts));
        }
        match (self, other) {
            (GeomValue::Box2(a), GeomValue::Box2(b)) => Ok(match a.intersect_box(b, border) {
                Some(sub) => Value::geom(GeomValue::Box2(sub)),
                None => Value::Null,
            }),
            (GeomValue::Box3(a), GeomValue::Box3(b)) => Ok(match a.intersect_box(b, border) {
                Some(sub) => Value::geom(GeomValue::Box3(sub)),
                None => Value::Null,
            }),
            (GeomValue::Ball2(a), GeomValue::Ball2(b)) => {
                Ok(fpair_list(circle_circle_intersect(a, b)))
            }
            (GeomValue::Ball2(c), GeomValue::Box2(r))
            | (GeomValue::Box2(r), GeomValue::Ball2(c)) => {
                Ok(fpair_list(circle_box_intersect(c, r)))
            }
            _ => Err(EvalError::runtime(
                line,
                "intersect не определён для данной пары примитивов",
            )),
        }
    }
}

impl PartialEq for GeomValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for GeomValue {}
impl PartialOrd for GeomValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for GeomValue {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (GeomValue::Box2(a), GeomValue::Box2(b)) => a.cmp(b),
            (GeomValue::Box3(a), GeomValue::Box3(b)) => a.cmp(b),
            (GeomValue::Seg2(a), GeomValue::Seg2(b)) => {
                cmp_f64_arr(&a.a, &b.a).then_with(|| cmp_f64_arr(&a.b, &b.b))
            }
            (GeomValue::Seg3(a), GeomValue::Seg3(b)) => {
                cmp_f64_arr(&a.a, &b.a).then_with(|| cmp_f64_arr(&a.b, &b.b))
            }
            (GeomValue::Ray2(a), GeomValue::Ray2(b)) => {
                cmp_f64_arr(&a.origin, &b.origin).then_with(|| cmp_f64_arr(&a.dir, &b.dir))
            }
            (GeomValue::Ray3(a), GeomValue::Ray3(b)) => {
                cmp_f64_arr(&a.origin, &b.origin).then_with(|| cmp_f64_arr(&a.dir, &b.dir))
            }
            (GeomValue::Line2(a), GeomValue::Line2(b)) => {
                cmp_f64_arr(&a.a, &b.a).then_with(|| cmp_f64_arr(&a.dir, &b.dir))
            }
            (GeomValue::Line3(a), GeomValue::Line3(b)) => {
                cmp_f64_arr(&a.a, &b.a).then_with(|| cmp_f64_arr(&a.dir, &b.dir))
            }
            (GeomValue::Ball2(a), GeomValue::Ball2(b)) => cmp_f64_arr(&a.center, &b.center)
                .then_with(|| norm_f64(a.r).total_cmp(&norm_f64(b.r))),
            (GeomValue::Ball3(a), GeomValue::Ball3(b)) => cmp_f64_arr(&a.center, &b.center)
                .then_with(|| norm_f64(a.r).total_cmp(&norm_f64(b.r))),
            _ => self.tag().cmp(&other.tag()),
        }
    }
}

fn fmt_f64(v: f64, out: &mut String) {
    if v.is_finite() {
        let _ = write!(out, "{v:?}");
    } else if v.is_nan() {
        out.push_str("nan");
    } else if v > 0.0 {
        out.push_str("inf");
    } else {
        out.push_str("-inf");
    }
}

fn fmt_f64_arr<const D: usize>(arr: &[f64; D], out: &mut String) {
    out.push('(');
    for (i, &v) in arr.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        fmt_f64(v, out);
    }
    out.push(')');
}

#[inline]
pub fn fpair_val(x: f64, y: f64) -> Value {
    Value::tuple(vec![Value::Float(x), Value::Float(y)])
}

#[inline]
pub fn ftriple_val(x: f64, y: f64, z: f64) -> Value {
    Value::tuple(vec![Value::Float(x), Value::Float(y), Value::Float(z)])
}

#[inline]
pub fn itriple_val(x: i64, y: i64, z: i64) -> Value {
    Value::tuple(vec![Value::Int(x), Value::Int(y), Value::Int(z)])
}

#[inline]
pub fn fpair_list(pts: Vec<(f64, f64)>) -> Value {
    Value::list(pts.into_iter().map(|(x, y)| fpair_val(x, y)).collect())
}

pub fn bbox_from_values(src: &Value, res_ty: &Type, line: u32) -> EvalResult<Value> {
    let mut iter_box2: Option<([i64; 2], [i64; 2])> = None;
    let mut iter_box3: Option<([i64; 3], [i64; 3])> = None;
    let mut dim: Option<usize> = None;

    let mut feed = |item: &Value| -> EvalResult<()> {
        let Value::Tuple(coords) = item else {
            return Err(EvalError::runtime(line, "bbox ожидает кортежи координат"));
        };
        let d = *dim.get_or_insert(coords.len());
        if coords.len() != d || (d != 2 && d != 3) {
            return Err(EvalError::runtime(
                line,
                "bbox ожидает 2D- или 3D-точки одинаковой размерности",
            ));
        }
        if d == 2 {
            let x = coords[0].as_int(line)?;
            let y = coords[1].as_int(line)?;
            match &mut iter_box2 {
                None => iter_box2 = Some(([x, y], [x, y])),
                Some((lo, hi)) => {
                    lo[0] = lo[0].min(x);
                    hi[0] = hi[0].max(x);
                    lo[1] = lo[1].min(y);
                    hi[1] = hi[1].max(y);
                }
            }
        } else {
            let x = coords[0].as_int(line)?;
            let y = coords[1].as_int(line)?;
            let z = coords[2].as_int(line)?;
            match &mut iter_box3 {
                None => iter_box3 = Some(([x, y, z], [x, y, z])),
                Some((lo, hi)) => {
                    lo[0] = lo[0].min(x);
                    hi[0] = hi[0].max(x);
                    lo[1] = lo[1].min(y);
                    hi[1] = hi[1].max(y);
                    lo[2] = lo[2].min(z);
                    hi[2] = hi[2].max(z);
                }
            }
        }
        Ok(())
    };

    match src {
        Value::List(xs) => {
            for item in xs.iter() {
                feed(item)?;
            }
        }
        Value::Set(set) => {
            for item in set.iter() {
                feed(&item.0)?;
            }
        }
        _ => {
            return Err(EvalError::runtime(
                line,
                "bbox ожидает список или множество точек",
            ));
        }
    }

    Ok(match (dim, iter_box2, iter_box3) {
        (Some(2), Some((lo, hi)), _) => Value::geom(GeomValue::Box2(AABox {
            empty: false,
            lo,
            hi,
        })),
        (Some(3), _, Some((lo, hi))) => Value::geom(GeomValue::Box3(AABox {
            empty: false,
            lo,
            hi,
        })),
        _ if matches!(res_ty, Type::AABox(3)) => Value::geom(GeomValue::Box3(AABox::empty_box())),
        _ => Value::geom(GeomValue::Box2(AABox::empty_box())),
    })
}

// =========================================================================
// Входы для AST-интерпретатора (`#[inline(never)]` для малого стекового кадра)
// =========================================================================

fn is_all_int_tuple(v: &Value) -> bool {
    matches!(v, Value::Tuple(items) if items.iter().all(|x| matches!(x, Value::Int(_))))
}

fn tuple_len(v: &Value, line: u32) -> EvalResult<usize> {
    match v {
        Value::Tuple(items) => Ok(items.len()),
        _ => Err(EvalError::runtime(line, "ожидался кортеж координат")),
    }
}

fn as_i64_2(v: &Value, line: u32) -> EvalResult<[i64; 2]> {
    let (x, y) = v.as_pair_i64(line)?;
    Ok([x, y])
}

fn as_i64_3(v: &Value, line: u32) -> EvalResult<[i64; 3]> {
    let (x, y, z) = v.as_triple_i64(line)?;
    Ok([x, y, z])
}

fn as_f64_2(v: &Value, line: u32) -> EvalResult<[f64; 2]> {
    match v {
        Value::Tuple(items) if items.len() == 2 => {
            Ok([items[0].as_float(line)?, items[1].as_float(line)?])
        }
        _ => Err(EvalError::runtime(line, "ожидалась 2D-точка")),
    }
}

fn as_f64_3(v: &Value, line: u32) -> EvalResult<[f64; 3]> {
    match v {
        Value::Tuple(items) if items.len() == 3 => Ok([
            items[0].as_float(line)?,
            items[1].as_float(line)?,
            items[2].as_float(line)?,
        ]),
        _ => Err(EvalError::runtime(line, "ожидалась 3D-точка")),
    }
}

fn arr2_to_val(a: [f64; 2]) -> Value {
    fpair_val(a[0], a[1])
}

fn arr3_to_val(a: [f64; 3]) -> Value {
    ftriple_val(a[0], a[1], a[2])
}

#[inline(never)]
pub fn eval_geom_binop(
    op: aoclang_core::ast::BinOp,
    left: &Value,
    right: &Value,
    line: u32,
) -> EvalResult<Value> {
    use aoclang_core::ast::BinOp;
    match op {
        BinOp::Add => match (left, right) {
            (Value::Geom(g), rhs) => match g.as_ref() {
                GeomValue::Box2(r) => Ok(Value::geom(GeomValue::Box2(r.shift(
                    as_i64_2(rhs, line)?,
                    1,
                    line,
                )?))),
                GeomValue::Box3(b) => Ok(Value::geom(GeomValue::Box3(b.shift(
                    as_i64_3(rhs, line)?,
                    1,
                    line,
                )?))),
                _ => Err(EvalError::runtime(
                    line,
                    "сдвиг определён только для прямоугольника/параллелепипеда",
                )),
            },
            (lhs, Value::Geom(g)) => match g.as_ref() {
                GeomValue::Box2(r) => Ok(Value::geom(GeomValue::Box2(r.shift(
                    as_i64_2(lhs, line)?,
                    1,
                    line,
                )?))),
                GeomValue::Box3(b) => Ok(Value::geom(GeomValue::Box3(b.shift(
                    as_i64_3(lhs, line)?,
                    1,
                    line,
                )?))),
                _ => Err(EvalError::runtime(
                    line,
                    "сдвиг определён только для прямоугольника/параллелепипеда",
                )),
            },
            _ => unreachable!(),
        },
        BinOp::Sub => match (left, right) {
            (Value::Geom(g), rhs) => match g.as_ref() {
                GeomValue::Box2(r) => Ok(Value::geom(GeomValue::Box2(r.shift(
                    as_i64_2(rhs, line)?,
                    -1,
                    line,
                )?))),
                GeomValue::Box3(b) => Ok(Value::geom(GeomValue::Box3(b.shift(
                    as_i64_3(rhs, line)?,
                    -1,
                    line,
                )?))),
                _ => Err(EvalError::runtime(
                    line,
                    "сдвиг определён только для прямоугольника/параллелепипеда",
                )),
            },
            _ => Err(EvalError::runtime(
                line,
                "недопустимое вычитание примитива геометрии",
            )),
        },
        BinOp::Intersect => match (left, right) {
            (Value::Geom(a), Value::Geom(b)) => a.intersect_with(b, true, line),
            _ => Err(EvalError::runtime(
                line,
                "операция & ожидает два прямоугольника/параллелепипеда",
            )),
        },
        _ => Err(EvalError::runtime(
            line,
            "недопустимая операция над примитивом геометрии",
        )),
    }
}

fn i64_binop_policy(
    op: aoclang_core::ast::BinOp,
    a: i64,
    b: i64,
    overflow: OverflowPolicy,
    line: u32,
) -> EvalResult<i64> {
    use aoclang_core::ast::BinOp;
    match op {
        BinOp::Add => match overflow {
            OverflowPolicy::Checked => a
                .checked_add(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_add(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_add(b)),
        },
        BinOp::Sub => match overflow {
            OverflowPolicy::Checked => a
                .checked_sub(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_sub(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_sub(b)),
        },
        BinOp::Mul => match overflow {
            OverflowPolicy::Checked => a
                .checked_mul(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_mul(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_mul(b)),
        },
        BinOp::Div => stdlib::idiv(a, b, line),
        _ => Err(EvalError::runtime(
            line,
            "недопустимая операция над кортежем",
        )),
    }
}

fn val_as_f32(v: &Value, line: u32) -> EvalResult<f32> {
    match v {
        Value::F32(f) => Ok(*f),
        Value::Int(n) => Ok(*n as f32),
        Value::Float(f) => Ok(*f as f32),
        Value::SizedInt(s) => Ok(s.to_f64() as f32),
        _ => Err(EvalError::runtime(
            line,
            "ожидалось число с плавающей точкой f32",
        )),
    }
}

#[inline(never)]
pub fn eval_tuple_binop(
    op: aoclang_core::ast::BinOp,
    left: &Value,
    right: &Value,
    overflow: OverflowPolicy,
    profile: CompileProfile,
    line: u32,
) -> EvalResult<Value> {
    use aoclang_core::ast::BinOp;
    match (op, left, right) {
        (BinOp::Add | BinOp::Sub, Value::Tuple(a), Value::Tuple(b))
            if a.len() == b.len() && (a.len() == 2 || a.len() == 3) =>
        {
            let all_sized_int = a.iter().all(|x| matches!(x, Value::SizedInt(_)))
                && b.iter().all(|y| matches!(y, Value::SizedInt(_)));
            let all_int = a.iter().all(|x| matches!(x, Value::Int(_)))
                && b.iter().all(|y| matches!(y, Value::Int(_)));
            let all_f32 = a
                .iter()
                .chain(b.iter())
                .all(|x| matches!(x, Value::F32(_) | Value::Int(_)))
                && a.iter().chain(b.iter()).any(|x| matches!(x, Value::F32(_)));
            let mut out = Vec::with_capacity(a.len());
            if all_sized_int {
                for (x, y) in a.iter().zip(b.iter()) {
                    let (Value::SizedInt(sx), Value::SizedInt(sy)) = (x, y) else {
                        unreachable!();
                    };
                    out.push(stdlib::sized_int_binop_with_policy(
                        op, sx, sy, overflow, line,
                    )?);
                }
            } else if all_int {
                for (x, y) in a.iter().zip(b.iter()) {
                    let r = i64_binop_policy(op, x.as_int(line)?, y.as_int(line)?, overflow, line)?;
                    out.push(Value::Int(r));
                }
            } else if all_f32 {
                for (x, y) in a.iter().zip(b.iter()) {
                    let xf = val_as_f32(x, line)?;
                    let yf = val_as_f32(y, line)?;
                    out.push(Value::F32(if op == BinOp::Add { xf + yf } else { xf - yf }));
                }
            } else {
                for (x, y) in a.iter().zip(b.iter()) {
                    let xf = x.as_float(line)?;
                    let yf = y.as_float(line)?;
                    out.push(Value::Float(if op == BinOp::Add {
                        xf + yf
                    } else {
                        xf - yf
                    }));
                }
            }
            Ok(Value::tuple(out))
        }
        (BinOp::Mul, Value::Tuple(p), scalar) | (BinOp::Mul, scalar, Value::Tuple(p))
            if (p.len() == 2 || p.len() == 3) && !matches!(scalar, Value::Tuple(_)) =>
        {
            let mut out = Vec::with_capacity(p.len());
            if let Value::SizedInt(k) = scalar
                && p.iter().all(|x| matches!(x, Value::SizedInt(_)))
            {
                for x in p.iter() {
                    let Value::SizedInt(sx) = x else {
                        unreachable!();
                    };
                    out.push(stdlib::sized_int_binop_with_policy(
                        BinOp::Mul,
                        sx,
                        k,
                        overflow,
                        line,
                    )?);
                }
            } else if let Value::Int(k) = scalar
                && p.iter().all(|x| matches!(x, Value::Int(_)))
            {
                for x in p.iter() {
                    out.push(Value::Int(i64_binop_policy(
                        BinOp::Mul,
                        x.as_int(line)?,
                        *k,
                        overflow,
                        line,
                    )?));
                }
            } else if matches!(scalar, Value::F32(_) | Value::Int(_))
                && p.iter().all(|x| matches!(x, Value::F32(_) | Value::Int(_)))
                && (matches!(scalar, Value::F32(_)) || p.iter().any(|x| matches!(x, Value::F32(_))))
            {
                let kf = val_as_f32(scalar, line)?;
                for x in p.iter() {
                    out.push(Value::F32(val_as_f32(x, line)? * kf));
                }
            } else {
                let kf = scalar.as_float(line)?;
                for x in p.iter() {
                    out.push(Value::Float(x.as_float(line)? * kf));
                }
            }
            Ok(Value::tuple(out))
        }
        (BinOp::Div, Value::Tuple(p), scalar)
            if (p.len() == 2 || p.len() == 3) && !matches!(scalar, Value::Tuple(_)) =>
        {
            let mut out = Vec::with_capacity(p.len());
            if let Value::SizedInt(k) = scalar
                && p.iter().all(|x| matches!(x, Value::SizedInt(_)))
            {
                for x in p.iter() {
                    let Value::SizedInt(sx) = x else {
                        unreachable!();
                    };
                    out.push(stdlib::sized_int_binop_with_policy(
                        BinOp::Div,
                        sx,
                        k,
                        overflow,
                        line,
                    )?);
                }
            } else if let Value::Int(k) = scalar
                && p.iter().all(|x| matches!(x, Value::Int(_)))
            {
                for x in p.iter() {
                    out.push(Value::Int(stdlib::idiv(x.as_int(line)?, *k, line)?));
                }
            } else if matches!(scalar, Value::F32(_) | Value::Int(_))
                && p.iter().all(|x| matches!(x, Value::F32(_) | Value::Int(_)))
                && (matches!(scalar, Value::F32(_)) || p.iter().any(|x| matches!(x, Value::F32(_))))
            {
                let kf = val_as_f32(scalar, line)?;
                for x in p.iter() {
                    out.push(Value::F32(val_as_f32(x, line)? / kf));
                }
            } else {
                let kf = scalar.as_float(line)?;
                for x in p.iter() {
                    let q = if profile == CompileProfile::NoStd {
                        x.as_float(line)? / kf
                    } else {
                        stdlib::fdiv(x.as_float(line)?, kf, line)?
                    };
                    out.push(Value::Float(q));
                }
            }
            Ok(Value::tuple(out))
        }
        _ => Err(EvalError::runtime(
            line,
            "недопустимая операция над кортежем",
        )),
    }
}

#[inline(never)]
pub fn eval_geom_contains(item: &Value, g: &GeomValue, line: u32) -> EvalResult<bool> {
    match g {
        GeomValue::Box2(r) => {
            if is_all_int_tuple(item) {
                Ok(r.contains_int(as_i64_2(item, line)?, true))
            } else {
                Ok(r.contains_float(as_f64_2(item, line)?, true))
            }
        }
        GeomValue::Box3(b) => {
            if is_all_int_tuple(item) {
                Ok(b.contains_int(as_i64_3(item, line)?, true))
            } else {
                Ok(b.contains_float(as_f64_3(item, line)?, true))
            }
        }
        GeomValue::Ball2(c) => {
            if is_all_int_tuple(item) {
                Ok(c.contains_int(as_i64_2(item, line)?, true))
            } else {
                Ok(c.contains_float(as_f64_2(item, line)?, true))
            }
        }
        GeomValue::Ball3(s) => {
            if is_all_int_tuple(item) {
                Ok(s.contains_int(as_i64_3(item, line)?, true))
            } else {
                Ok(s.contains_float(as_f64_3(item, line)?, true))
            }
        }
        GeomValue::Seg2(s) => {
            if is_all_int_tuple(item) {
                Ok(s.contains_int(as_i64_2(item, line)?, true))
            } else {
                Ok(s.contains_arr(as_f64_2(item, line)?, true))
            }
        }
        GeomValue::Seg3(s) => {
            if is_all_int_tuple(item) {
                Ok(s.contains_int(as_i64_3(item, line)?, true))
            } else {
                Ok(s.contains_arr(as_f64_3(item, line)?, true))
            }
        }
        GeomValue::Ray2(r) => {
            if is_all_int_tuple(item) {
                Ok(r.contains_int(as_i64_2(item, line)?, true))
            } else {
                Ok(r.contains_arr(as_f64_2(item, line)?, true))
            }
        }
        GeomValue::Ray3(r) => {
            if is_all_int_tuple(item) {
                Ok(r.contains_int(as_i64_3(item, line)?, true))
            } else {
                Ok(r.contains_arr(as_f64_3(item, line)?, true))
            }
        }
        GeomValue::Line2(l) => {
            if is_all_int_tuple(item) {
                Ok(l.contains_int(as_i64_2(item, line)?, true))
            } else {
                Ok(l.contains_arr(as_f64_2(item, line)?))
            }
        }
        GeomValue::Line3(l) => {
            if is_all_int_tuple(item) {
                Ok(l.contains_int(as_i64_3(item, line)?, true))
            } else {
                Ok(l.contains_arr(as_f64_3(item, line)?))
            }
        }
    }
}

#[inline(never)]
pub fn eval_geom_attr(g: &GeomValue, name: &str, line: u32) -> EvalResult<Value> {
    match (g, name) {
        (GeomValue::Box2(r), "lo") => Ok(pair_val(r.lo[0], r.lo[1])),
        (GeomValue::Box2(r), "hi") => Ok(pair_val(r.hi[0], r.hi[1])),
        (GeomValue::Box2(r), "left") => Ok(Value::Int(r.lo[0])),
        (GeomValue::Box2(r), "top") => Ok(Value::Int(r.lo[1])),
        (GeomValue::Box2(r), "right") => Ok(Value::Int(r.hi[0])),
        (GeomValue::Box2(r), "bottom") => Ok(Value::Int(r.hi[1])),
        (GeomValue::Box2(r), "w") => Ok(Value::Int(r.width(line)?)),
        (GeomValue::Box2(r), "h") => Ok(Value::Int(r.height(line)?)),
        (GeomValue::Box2(r), "size") => Ok(pair_val(r.width(line)?, r.height(line)?)),
        (GeomValue::Box2(r), "area") => Ok(Value::Int(r.area(line)?)),
        (GeomValue::Box2(r), "perimeter") => Ok(Value::Int(r.perimeter(line)?)),
        (GeomValue::Box2(r), "cells") => Ok(Value::Int(r.cells(line)?)),
        (GeomValue::Box2(r), "center") => Ok(fpair_val(
            0.5 * (r.lo[0] as f64 + r.hi[0] as f64),
            0.5 * (r.lo[1] as f64 + r.hi[1] as f64),
        )),
        (GeomValue::Box2(r), "empty") => Ok(Value::Bool(r.is_empty())),

        (GeomValue::Box3(b), "lo") => Ok(itriple_val(b.lo[0], b.lo[1], b.lo[2])),
        (GeomValue::Box3(b), "hi") => Ok(itriple_val(b.hi[0], b.hi[1], b.hi[2])),
        (GeomValue::Box3(b), "size") => {
            let s = b.size_arr(line)?;
            Ok(itriple_val(s[0], s[1], s[2]))
        }
        (GeomValue::Box3(b), "volume") => Ok(Value::Int(b.volume(line)?)),
        (GeomValue::Box3(b), "surface") => Ok(Value::Int(b.surface(line)?)),
        (GeomValue::Box3(b), "cells") => Ok(Value::Int(b.cells(line)?)),
        (GeomValue::Box3(b), "center") => Ok(ftriple_val(
            0.5 * (b.lo[0] as f64 + b.hi[0] as f64),
            0.5 * (b.lo[1] as f64 + b.hi[1] as f64),
            0.5 * (b.lo[2] as f64 + b.hi[2] as f64),
        )),
        (GeomValue::Box3(b), "empty") => Ok(Value::Bool(b.is_empty())),

        (GeomValue::Seg2(s), "a") => Ok(arr2_to_val(s.a)),
        (GeomValue::Seg2(s), "b") => Ok(arr2_to_val(s.b)),
        (GeomValue::Seg2(s), "dir") => Ok(arr2_to_val(s.dir_arr())),
        (GeomValue::Seg2(s), "mid") => Ok(arr2_to_val(s.midpoint())),
        (GeomValue::Seg2(s), "len") => Ok(Value::Float(s.length())),
        (GeomValue::Seg2(s), "len2") => Ok(Value::Float(s.length2())),

        (GeomValue::Seg3(s), "a") => Ok(arr3_to_val(s.a)),
        (GeomValue::Seg3(s), "b") => Ok(arr3_to_val(s.b)),
        (GeomValue::Seg3(s), "dir") => Ok(arr3_to_val(s.dir_arr())),
        (GeomValue::Seg3(s), "mid") => Ok(arr3_to_val(s.midpoint())),
        (GeomValue::Seg3(s), "len") => Ok(Value::Float(s.length())),
        (GeomValue::Seg3(s), "len2") => Ok(Value::Float(s.length2())),

        (GeomValue::Ray2(r), "origin") => Ok(arr2_to_val(r.origin)),
        (GeomValue::Ray2(r), "dir") => Ok(arr2_to_val(r.dir)),
        (GeomValue::Ray3(r), "origin") => Ok(arr3_to_val(r.origin)),
        (GeomValue::Ray3(r), "dir") => Ok(arr3_to_val(r.dir)),

        (GeomValue::Line2(l), "a") => Ok(arr2_to_val(l.a)),
        (GeomValue::Line2(l), "dir") => Ok(arr2_to_val(l.dir)),
        (GeomValue::Line3(l), "a") => Ok(arr3_to_val(l.a)),
        (GeomValue::Line3(l), "dir") => Ok(arr3_to_val(l.dir)),

        (GeomValue::Ball2(c), "center") => Ok(arr2_to_val(c.center)),
        (GeomValue::Ball2(c), "r") => Ok(Value::Float(c.r)),
        (GeomValue::Ball2(c), "area") => Ok(Value::Float(std::f64::consts::PI * c.r * c.r)),
        (GeomValue::Ball2(c), "perimeter") => Ok(Value::Float(2.0 * std::f64::consts::PI * c.r)),

        (GeomValue::Ball3(c), "center") => Ok(arr3_to_val(c.center)),
        (GeomValue::Ball3(c), "r") => Ok(Value::Float(c.r)),
        (GeomValue::Ball3(c), "volume") => Ok(Value::Float(
            (4.0 / 3.0) * std::f64::consts::PI * c.r * c.r * c.r,
        )),
        (GeomValue::Ball3(c), "surface") => {
            Ok(Value::Float(4.0 * std::f64::consts::PI * c.r * c.r))
        }

        _ => Err(EvalError::runtime(
            line,
            format!("неизвестное поле «{name}»"),
        )),
    }
}

#[inline(never)]
pub fn eval_ray_through_values(a: &Value, b: &Value, line: u32) -> EvalResult<Value> {
    let d = tuple_len(a, line)?;
    let both_int = is_all_int_tuple(a) && is_all_int_tuple(b);
    match d {
        2 => {
            if both_int {
                Ok(Value::geom(GeomValue::Ray2(Ray::through_int(
                    as_i64_2(a, line)?,
                    as_i64_2(b, line)?,
                ))))
            } else {
                Ok(Value::geom(GeomValue::Ray2(Ray::through_float(
                    as_f64_2(a, line)?,
                    as_f64_2(b, line)?,
                ))))
            }
        }
        3 => {
            if both_int {
                Ok(Value::geom(GeomValue::Ray3(Ray::through_int(
                    as_i64_3(a, line)?,
                    as_i64_3(b, line)?,
                ))))
            } else {
                Ok(Value::geom(GeomValue::Ray3(Ray::through_float(
                    as_f64_3(a, line)?,
                    as_f64_3(b, line)?,
                ))))
            }
        }
        _ => Err(EvalError::runtime(line, "ожидались 2D- или 3D-точки")),
    }
}

#[inline(never)]
pub fn eval_geom_method(
    g: &GeomValue,
    name: &str,
    pos: &[Value],
    named: &HashMap<String, Value>,
    line: u32,
) -> EvalResult<(Value, usize)> {
    let border = named
        .get("border")
        .map(|v| v.as_bool(line))
        .transpose()?
        .unwrap_or(true);

    match (g, name) {
        (GeomValue::Box2(r), "resize") => {
            let resized = match &pos[0] {
                Value::Int(d) => r.resize_scalar(*d, line)?,
                Value::List(xs) => {
                    if xs.len() != 2 {
                        return Err(EvalError::runtime(
                            line,
                            format!(
                                "resize ожидает список из 2 угловых смещений [(dx1, dy1), (dx2, dy2)], а получено {}",
                                xs.len()
                            ),
                        ));
                    }
                    r.resize_corners(as_i64_2(&xs[0], line)?, as_i64_2(&xs[1], line)?, line)?
                }
                Value::Tuple(items)
                    if items.len() == 2 && matches!(items.first(), Some(Value::Tuple(_))) =>
                {
                    r.resize_corners(as_i64_2(&items[0], line)?, as_i64_2(&items[1], line)?, line)?
                }
                _ => r.resize_symmetric(as_i64_2(&pos[0], line)?, line)?,
            };
            Ok((Value::geom(GeomValue::Box2(resized)), 0))
        }
        (GeomValue::Box3(b), "resize") => {
            let resized = match &pos[0] {
                Value::Int(d) => b.resize_scalar(*d, line)?,
                Value::List(xs) => {
                    if xs.len() != 2 {
                        return Err(EvalError::runtime(
                            line,
                            format!(
                                "resize ожидает список из 2 угловых смещений, а получено {}",
                                xs.len()
                            ),
                        ));
                    }
                    b.resize_corners(as_i64_3(&xs[0], line)?, as_i64_3(&xs[1], line)?, line)?
                }
                Value::Tuple(items)
                    if items.len() == 2 && matches!(items.first(), Some(Value::Tuple(_))) =>
                {
                    b.resize_corners(as_i64_3(&items[0], line)?, as_i64_3(&items[1], line)?, line)?
                }
                _ => b.resize_symmetric(as_i64_3(&pos[0], line)?, line)?,
            };
            Ok((Value::geom(GeomValue::Box3(resized)), 0))
        }
        (GeomValue::Box2(r), "shift") => Ok((
            Value::geom(GeomValue::Box2(r.shift(
                as_i64_2(&pos[0], line)?,
                1,
                line,
            )?)),
            0,
        )),
        (GeomValue::Box3(b), "shift") => Ok((
            Value::geom(GeomValue::Box3(b.shift(
                as_i64_3(&pos[0], line)?,
                1,
                line,
            )?)),
            0,
        )),
        (GeomValue::Box2(r), "corners") => Ok((Value::list(r.corners()), 0)),
        (GeomValue::Box3(b), "corners") => Ok((Value::list(b.corners()), 0)),
        (GeomValue::Box2(r), "overlaps") => {
            let Value::Geom(other) = &pos[0] else {
                return Err(EvalError::runtime(line, "overlaps ожидает прямоугольник"));
            };
            let GeomValue::Box2(r2) = other.as_ref() else {
                return Err(EvalError::runtime(line, "overlaps ожидает прямоугольник"));
            };
            Ok((Value::Bool(r.overlaps(r2, border)), 0))
        }
        (GeomValue::Box3(b), "overlaps") => {
            let Value::Geom(other) = &pos[0] else {
                return Err(EvalError::runtime(line, "overlaps ожидает параллелепипед"));
            };
            let GeomValue::Box3(b2) = other.as_ref() else {
                return Err(EvalError::runtime(line, "overlaps ожидает параллелепипед"));
            };
            Ok((Value::Bool(b.overlaps(b2, border)), 0))
        }
        (GeomValue::Box2(r), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                r.contains_int(as_i64_2(&pos[0], line)?, border)
            } else {
                r.contains_float(as_f64_2(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Box3(b), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                b.contains_int(as_i64_3(&pos[0], line)?, border)
            } else {
                b.contains_float(as_f64_3(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Ball2(c), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                c.contains_int(as_i64_2(&pos[0], line)?, border)
            } else {
                c.contains_float(as_f64_2(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Ball3(c), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                c.contains_int(as_i64_3(&pos[0], line)?, border)
            } else {
                c.contains_float(as_f64_3(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Seg2(s), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                s.contains_int(as_i64_2(&pos[0], line)?, border)
            } else {
                s.contains_arr(as_f64_2(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Seg3(s), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                s.contains_int(as_i64_3(&pos[0], line)?, border)
            } else {
                s.contains_arr(as_f64_3(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Ray2(r), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                r.contains_int(as_i64_2(&pos[0], line)?, border)
            } else {
                r.contains_arr(as_f64_2(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Ray3(r), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                r.contains_int(as_i64_3(&pos[0], line)?, border)
            } else {
                r.contains_arr(as_f64_3(&pos[0], line)?, border)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Line2(l), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                l.contains_int(as_i64_2(&pos[0], line)?, true)
            } else {
                l.contains_arr(as_f64_2(&pos[0], line)?)
            };
            Ok((Value::Bool(ok), 0))
        }
        (GeomValue::Line3(l), "contains") => {
            let ok = if is_all_int_tuple(&pos[0]) {
                l.contains_int(as_i64_3(&pos[0], line)?, true)
            } else {
                l.contains_arr(as_f64_3(&pos[0], line)?)
            };
            Ok((Value::Bool(ok), 0))
        }

        (GeomValue::Seg2(s), "at") => Ok((arr2_to_val(s.at_arr(pos[0].as_float(line)?)), 0)),
        (GeomValue::Seg3(s), "at") => Ok((arr3_to_val(s.at_arr(pos[0].as_float(line)?)), 0)),
        (GeomValue::Ray2(r), "at") => Ok((arr2_to_val(r.at_arr(pos[0].as_float(line)?)), 0)),
        (GeomValue::Ray3(r), "at") => Ok((arr3_to_val(r.at_arr(pos[0].as_float(line)?)), 0)),
        (GeomValue::Line2(l), "at") => Ok((arr2_to_val(l.at_arr(pos[0].as_float(line)?)), 0)),
        (GeomValue::Line3(l), "at") => Ok((arr3_to_val(l.at_arr(pos[0].as_float(line)?)), 0)),

        (GeomValue::Seg2(s), "project") => {
            Ok((arr2_to_val(s.project_arr(as_f64_2(&pos[0], line)?)), 0))
        }
        (GeomValue::Seg3(s), "project") => {
            Ok((arr3_to_val(s.project_arr(as_f64_3(&pos[0], line)?)), 0))
        }
        (GeomValue::Ray2(r), "project") => {
            Ok((arr2_to_val(r.project_arr(as_f64_2(&pos[0], line)?)), 0))
        }
        (GeomValue::Ray3(r), "project") => {
            Ok((arr3_to_val(r.project_arr(as_f64_3(&pos[0], line)?)), 0))
        }
        (GeomValue::Line2(l), "project") => {
            Ok((arr2_to_val(l.project_arr(as_f64_2(&pos[0], line)?)), 0))
        }
        (GeomValue::Line3(l), "project") => {
            Ok((arr3_to_val(l.project_arr(as_f64_3(&pos[0], line)?)), 0))
        }

        (GeomValue::Seg2(s), "dist") => Ok((Value::Float(s.dist_arr(as_f64_2(&pos[0], line)?)), 0)),
        (GeomValue::Seg3(s), "dist") => Ok((Value::Float(s.dist_arr(as_f64_3(&pos[0], line)?)), 0)),
        (GeomValue::Ray2(r), "dist") => Ok((Value::Float(r.dist_arr(as_f64_2(&pos[0], line)?)), 0)),
        (GeomValue::Ray3(r), "dist") => Ok((Value::Float(r.dist_arr(as_f64_3(&pos[0], line)?)), 0)),
        (GeomValue::Line2(l), "dist") => {
            Ok((Value::Float(l.dist_arr(as_f64_2(&pos[0], line)?)), 0))
        }
        (GeomValue::Line3(l), "dist") => {
            Ok((Value::Float(l.dist_arr(as_f64_3(&pos[0], line)?)), 0))
        }

        (GeomValue::Seg2(s), "perp_at") => {
            let p = as_f64_2(&pos[0], line)?;
            let d = s.dir_arr();
            Ok((
                Value::geom(GeomValue::Line2(Line::from_point_dir_float(
                    p,
                    [-d[1], d[0]],
                ))),
                0,
            ))
        }
        (GeomValue::Ray2(r), "perp_at") => {
            let p = as_f64_2(&pos[0], line)?;
            Ok((
                Value::geom(GeomValue::Line2(Line::from_point_dir_float(
                    p,
                    [-r.dir[1], r.dir[0]],
                ))),
                0,
            ))
        }
        (GeomValue::Line2(l), "perp_at") => {
            let p = as_f64_2(&pos[0], line)?;
            Ok((
                Value::geom(GeomValue::Line2(Line::from_point_dir_float(
                    p,
                    [-l.dir[1], l.dir[0]],
                ))),
                0,
            ))
        }
        (GeomValue::Seg2(s), "lattice_points") => {
            let pts = s.lattice_points(line)?;
            let bytes = pts.len().saturating_mul(3 * size_of::<Value>());
            let list = Value::list(pts.into_iter().map(|(x, y)| pair_val(x, y)).collect());
            Ok((list, bytes))
        }
        (GeomValue::Ball2(c), "tangents_from") => {
            let p = as_f64_2(&pos[0], line)?;
            Ok((fpair_list(c.tangents_from((p[0], p[1]))), 0))
        }
        (GeomValue::Ball2(c), "tangent_lines") => {
            let p = as_f64_2(&pos[0], line)?;
            let lines = c
                .tangent_lines((p[0], p[1]))
                .into_iter()
                .map(|l| Value::geom(GeomValue::Line2(l)))
                .collect();
            Ok((Value::list(lines), 0))
        }
        (_, "intersects") => {
            let Value::Geom(other) = &pos[0] else {
                return Err(EvalError::runtime(
                    line,
                    "intersects ожидает примитив геометрии",
                ));
            };
            Ok((Value::Bool(g.intersects_with(other, border, line)?), 0))
        }
        (_, "intersect") => {
            let Value::Geom(other) = &pos[0] else {
                return Err(EvalError::runtime(
                    line,
                    "intersect ожидает примитив геометрии",
                ));
            };
            Ok((g.intersect_with(other, border, line)?, 0))
        }
        _ => Err(EvalError::runtime(
            line,
            format!("неизвестный метод «{name}»"),
        )),
    }
}

#[inline(never)]
pub fn eval_geom_builtin(
    name: &str,
    pos: &[Value],
    named: &HashMap<String, Value>,
    res_ty: &Type,
    line: u32,
) -> EvalResult<Value> {
    let border = named
        .get("border")
        .map(|v| v.as_bool(line))
        .transpose()?
        .unwrap_or(true);

    match name {
        "dot" => {
            let d = tuple_len(&pos[0], line)?;
            let both_int =
                is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]) && *res_ty == Type::Int;
            if d == 2 {
                if both_int {
                    Ok(Value::Int(dot2_int(
                        pos[0].as_pair_i64(line)?,
                        pos[1].as_pair_i64(line)?,
                        line,
                    )?))
                } else {
                    let a = as_f64_2(&pos[0], line)?;
                    let b = as_f64_2(&pos[1], line)?;
                    Ok(Value::Float(a[0] * b[0] + a[1] * b[1]))
                }
            } else if both_int {
                Ok(Value::Int(dot3_int(
                    pos[0].as_triple_i64(line)?,
                    pos[1].as_triple_i64(line)?,
                    line,
                )?))
            } else {
                let a = as_f64_3(&pos[0], line)?;
                let b = as_f64_3(&pos[1], line)?;
                Ok(Value::Float(a[0] * b[0] + a[1] * b[1] + a[2] * b[2]))
            }
        }
        "cross" => {
            let d = tuple_len(&pos[0], line)?;
            let is_int_res = *res_ty == Type::Int
                || matches!(res_ty, Type::Tuple(xs) if xs.first() == Some(&Type::Int));
            let both_int = is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]) && is_int_res;
            if d == 2 {
                if both_int {
                    Ok(Value::Int(cross2_int(
                        pos[0].as_pair_i64(line)?,
                        pos[1].as_pair_i64(line)?,
                        line,
                    )?))
                } else {
                    let a = as_f64_2(&pos[0], line)?;
                    let b = as_f64_2(&pos[1], line)?;
                    Ok(Value::Float(a[0] * b[1] - a[1] * b[0]))
                }
            } else if both_int {
                let (cx, cy, cz) = cross3_int(
                    pos[0].as_triple_i64(line)?,
                    pos[1].as_triple_i64(line)?,
                    line,
                )?;
                Ok(itriple_val(cx, cy, cz))
            } else {
                let a = as_f64_3(&pos[0], line)?;
                let b = as_f64_3(&pos[1], line)?;
                Ok(ftriple_val(
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ))
            }
        }
        "ccw" => {
            if is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]) && is_all_int_tuple(&pos[2]) {
                Ok(Value::Int(ccw_int(
                    pos[0].as_pair_i64(line)?,
                    pos[1].as_pair_i64(line)?,
                    pos[2].as_pair_i64(line)?,
                )))
            } else {
                let a = as_f64_2(&pos[0], line)?;
                let b = as_f64_2(&pos[1], line)?;
                let c = as_f64_2(&pos[2], line)?;
                Ok(Value::Int(ccw_float(
                    (a[0], a[1]),
                    (b[0], b[1]),
                    (c[0], c[1]),
                )))
            }
        }
        "perp" => {
            if is_all_int_tuple(&pos[0]) {
                let (nx, ny) = perp_int(pos[0].as_pair_i64(line)?, line)?;
                Ok(pair_val(nx, ny))
            } else {
                let v = as_f64_2(&pos[0], line)?;
                Ok(fpair_val(-v[1], v[0]))
            }
        }
        "unit_step" => {
            let d = tuple_len(&pos[0], line)?;
            if d == 2 {
                let (x, y) = unit_step2(pos[0].as_pair_i64(line)?, line)?;
                Ok(pair_val(x, y))
            } else {
                let (x, y, z) = unit_step3(pos[0].as_triple_i64(line)?, line)?;
                Ok(itriple_val(x, y, z))
            }
        }
        "dist" => {
            let d = tuple_len(&pos[0], line)?;
            if d == 2 {
                let a = as_f64_2(&pos[0], line)?;
                let b = as_f64_2(&pos[1], line)?;
                Ok(Value::Float((a[0] - b[0]).hypot(a[1] - b[1])))
            } else {
                let a = as_f64_3(&pos[0], line)?;
                let b = as_f64_3(&pos[1], line)?;
                Ok(Value::Float(dist_3d(a, b)))
            }
        }
        "dist2" => {
            let d = tuple_len(&pos[0], line)?;
            let both_int =
                is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]) && *res_ty == Type::Int;
            if d == 2 {
                if both_int {
                    Ok(Value::Int(dist2_2d_int(
                        pos[0].as_pair_i64(line)?,
                        pos[1].as_pair_i64(line)?,
                        line,
                    )?))
                } else {
                    let a = as_f64_2(&pos[0], line)?;
                    let b = as_f64_2(&pos[1], line)?;
                    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
                    Ok(Value::Float(dx * dx + dy * dy))
                }
            } else if both_int {
                Ok(Value::Int(dist2_3d_int(
                    pos[0].as_triple_i64(line)?,
                    pos[1].as_triple_i64(line)?,
                    line,
                )?))
            } else {
                let a = as_f64_3(&pos[0], line)?;
                let b = as_f64_3(&pos[1], line)?;
                let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
                Ok(Value::Float(dx * dx + dy * dy + dz * dz))
            }
        }
        "is_parallel" => {
            if is_dir_3d(&pos[0]) {
                Ok(Value::Bool(parallel_3d(&pos[0], &pos[1], line)?))
            } else {
                Ok(Value::Bool(parallel_2d(&pos[0], &pos[1], line)?))
            }
        }
        "is_perp" => {
            if is_dir_3d(&pos[0]) {
                Ok(Value::Bool(perp_3d(&pos[0], &pos[1], line)?))
            } else {
                Ok(Value::Bool(perp_2d(&pos[0], &pos[1], line)?))
            }
        }
        "Rectangle" | "Rect" => {
            if pos.is_empty() {
                Ok(Value::geom(GeomValue::Box2(AABox::empty_box())))
            } else {
                Ok(Value::geom(GeomValue::Box2(AABox::from_corners(
                    as_i64_2(&pos[0], line)?,
                    as_i64_2(&pos[1], line)?,
                ))))
            }
        }
        "Box" => {
            let d = tuple_len(&pos[0], line)?;
            if d == 2 {
                Ok(Value::geom(GeomValue::Box2(AABox::from_corners(
                    as_i64_2(&pos[0], line)?,
                    as_i64_2(&pos[1], line)?,
                ))))
            } else {
                Ok(Value::geom(GeomValue::Box3(AABox::from_corners(
                    as_i64_3(&pos[0], line)?,
                    as_i64_3(&pos[1], line)?,
                ))))
            }
        }
        "bbox" => bbox_from_values(&pos[0], res_ty, line),
        "Segment" => {
            let d = tuple_len(&pos[0], line)?;
            let both_int = is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]);
            if d == 2 {
                if both_int {
                    Ok(Value::geom(GeomValue::Seg2(Segment::from_int(
                        as_i64_2(&pos[0], line)?,
                        as_i64_2(&pos[1], line)?,
                    ))))
                } else {
                    Ok(Value::geom(GeomValue::Seg2(Segment::from_float(
                        as_f64_2(&pos[0], line)?,
                        as_f64_2(&pos[1], line)?,
                    ))))
                }
            } else if both_int {
                Ok(Value::geom(GeomValue::Seg3(Segment::from_int(
                    as_i64_3(&pos[0], line)?,
                    as_i64_3(&pos[1], line)?,
                ))))
            } else {
                Ok(Value::geom(GeomValue::Seg3(Segment::from_float(
                    as_f64_3(&pos[0], line)?,
                    as_f64_3(&pos[1], line)?,
                ))))
            }
        }
        "Ray" => {
            let through = named
                .get("through")
                .map(|v| v.as_bool(line))
                .transpose()?
                .unwrap_or(false);
            if through {
                return eval_ray_through_values(&pos[0], &pos[1], line);
            }
            let d = tuple_len(&pos[0], line)?;
            let both_int = is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]);
            if d == 2 {
                if both_int {
                    Ok(Value::geom(GeomValue::Ray2(Ray::from_int(
                        as_i64_2(&pos[0], line)?,
                        as_i64_2(&pos[1], line)?,
                    ))))
                } else {
                    Ok(Value::geom(GeomValue::Ray2(Ray::from_float(
                        as_f64_2(&pos[0], line)?,
                        as_f64_2(&pos[1], line)?,
                    ))))
                }
            } else if both_int {
                Ok(Value::geom(GeomValue::Ray3(Ray::from_int(
                    as_i64_3(&pos[0], line)?,
                    as_i64_3(&pos[1], line)?,
                ))))
            } else {
                Ok(Value::geom(GeomValue::Ray3(Ray::from_float(
                    as_f64_3(&pos[0], line)?,
                    as_f64_3(&pos[1], line)?,
                ))))
            }
        }
        "ray_through" => eval_ray_through_values(&pos[0], &pos[1], line),
        "Line" => {
            let d = tuple_len(&pos[0], line)?;
            if let Some(dir_val) = named.get("dir") {
                let both_int = is_all_int_tuple(&pos[0]) && is_all_int_tuple(dir_val);
                if d == 2 {
                    if both_int {
                        Ok(Value::geom(GeomValue::Line2(Line::from_point_dir_int(
                            as_i64_2(&pos[0], line)?,
                            as_i64_2(dir_val, line)?,
                        ))))
                    } else {
                        Ok(Value::geom(GeomValue::Line2(Line::from_point_dir_float(
                            as_f64_2(&pos[0], line)?,
                            as_f64_2(dir_val, line)?,
                        ))))
                    }
                } else if both_int {
                    Ok(Value::geom(GeomValue::Line3(Line::from_point_dir_int(
                        as_i64_3(&pos[0], line)?,
                        as_i64_3(dir_val, line)?,
                    ))))
                } else {
                    Ok(Value::geom(GeomValue::Line3(Line::from_point_dir_float(
                        as_f64_3(&pos[0], line)?,
                        as_f64_3(dir_val, line)?,
                    ))))
                }
            } else {
                let both_int = is_all_int_tuple(&pos[0]) && is_all_int_tuple(&pos[1]);
                if d == 2 {
                    if both_int {
                        Ok(Value::geom(GeomValue::Line2(Line::from_points_int(
                            as_i64_2(&pos[0], line)?,
                            as_i64_2(&pos[1], line)?,
                        ))))
                    } else {
                        Ok(Value::geom(GeomValue::Line2(Line::from_points_float(
                            as_f64_2(&pos[0], line)?,
                            as_f64_2(&pos[1], line)?,
                        ))))
                    }
                } else if both_int {
                    Ok(Value::geom(GeomValue::Line3(Line::from_points_int(
                        as_i64_3(&pos[0], line)?,
                        as_i64_3(&pos[1], line)?,
                    ))))
                } else {
                    Ok(Value::geom(GeomValue::Line3(Line::from_points_float(
                        as_f64_3(&pos[0], line)?,
                        as_f64_3(&pos[1], line)?,
                    ))))
                }
            }
        }
        "Circle" => {
            if is_all_int_tuple(&pos[0]) && matches!(pos[1], Value::Int(_)) {
                Ok(Value::geom(GeomValue::Ball2(Ball::from_int(
                    as_i64_2(&pos[0], line)?,
                    pos[1].as_int(line)?,
                    "Circle",
                    line,
                )?)))
            } else {
                Ok(Value::geom(GeomValue::Ball2(Ball::from_float(
                    as_f64_2(&pos[0], line)?,
                    pos[1].as_float(line)?,
                    "Circle",
                    line,
                )?)))
            }
        }
        "Sphere" => {
            if is_all_int_tuple(&pos[0]) && matches!(pos[1], Value::Int(_)) {
                Ok(Value::geom(GeomValue::Ball3(Ball::from_int(
                    as_i64_3(&pos[0], line)?,
                    pos[1].as_int(line)?,
                    "Sphere",
                    line,
                )?)))
            } else {
                Ok(Value::geom(GeomValue::Ball3(Ball::from_float(
                    as_f64_3(&pos[0], line)?,
                    pos[1].as_float(line)?,
                    "Sphere",
                    line,
                )?)))
            }
        }
        "intersects" => {
            let (Value::Geom(a), Value::Geom(b)) = (&pos[0], &pos[1]) else {
                return Err(EvalError::runtime(
                    line,
                    "intersects ожидает примитивы геометрии",
                ));
            };
            Ok(Value::Bool(a.intersects_with(b, border, line)?))
        }
        "intersect" => {
            let (Value::Geom(a), Value::Geom(b)) = (&pos[0], &pos[1]) else {
                return Err(EvalError::runtime(
                    line,
                    "intersect ожидает примитивы геометрии",
                ));
            };
            a.intersect_with(b, border, line)
        }
        _ => unreachable!("неизвестная функция геометрии: {name}"),
    }
}
