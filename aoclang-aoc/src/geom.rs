//! Продвинутая 2D/3D геометрия с заделом размерности `<const D: usize>`.
//!
//! * Векторная алгебра (`dot`, `cross`, `ccw`, `perp`, `is_parallel`, `is_perp`, `unit_step`,
//!   `dist2`, `dist`) для 2D и 3D кортежей (`Int` и `Float`) с точными 128/256-битными предикатами.
//! * Осевые параллелепипеды [`AABox<D>`] (`Rectangle` / `Rect` при `D = 2`, `Box` при `D = 2 | 3`):
//!   `resize` (скаляр, вектор или пара угловых смещений `[delta_lo, delta_hi]`), `in`, `&`, `+`, `-`,
//!   `overlaps`, `intersect`, `corners`, перебор целых точек.
//! * Линейные примитивы [`Segment<D>`], [`Ray<D>`], [`Line<D>`]: точные предикаты пересечения
//!   (`intersects`), точки пересечения (`intersect`), перпендикуляры (`perp_at`), проекции
//!   (`project`), расстояния (`dist`) и узлы целочисленной решётки (`lattice_points`).
//! * Окружности и сферы [`Ball<D>`] (`Circle` при `D = 2`, `Sphere` при `D = 3`): принадлежность,
//!   пересечения с прямыми/лучами/отрезками/окружностями и касательные из внешней точки
//!   (`tangents_from`, `tangent_lines`).

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::rt::fail;
use crate::show::Show;

const EPS: f64 = 1e-9;

// =========================================================================
// Точная 256-битная арифметика знаков произведений i128
// =========================================================================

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

/// Точное сравнение `a * b` и `c * d` для любых `i128` без переполнения.
#[inline]
fn cmp_prod_i128(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    I256::mul_i128(a, b).cmp(&I256::mul_i128(c, d))
}

/// Знак `a * b - c * d` (`-1`, `0`, `1`).
#[inline]
fn sign_det2_i128(a: i128, b: i128, c: i128, d: i128) -> i8 {
    match cmp_prod_i128(a, b, c, d) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// Знак `a1 * b1 + a2 * b2` (`-1`, `0`, `1`) без переполнения для любых `i128`.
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
// Векторное ядро 2D / 3D (Int и Float)
// =========================================================================

pub fn dot2_int(a: (i64, i64), b: (i64, i64), line: u32) -> i64 {
    let p0 = i128::from(a.0) * i128::from(b.0);
    let p1 = i128::from(a.1) * i128::from(b.1);
    p0.checked_add(p1)
        .and_then(|s| i64::try_from(s).ok())
        .unwrap_or_else(|| fail(line, "dot: результат не помещается в i64"))
}

pub fn dot3_int(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> i64 {
    let p0 = i128::from(a.0) * i128::from(b.0);
    let p1 = i128::from(a.1) * i128::from(b.1);
    let p2 = i128::from(a.2) * i128::from(b.2);
    p0.checked_add(p1)
        .and_then(|s| s.checked_add(p2))
        .and_then(|s| i64::try_from(s).ok())
        .unwrap_or_else(|| fail(line, "dot: результат не помещается в i64"))
}

#[inline]
pub fn dot2_float(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

#[inline]
pub fn dot3_float(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1 + a.2 * b.2
}

pub fn cross2_int(a: (i64, i64), b: (i64, i64), line: u32) -> i64 {
    let c = i128::from(a.0) * i128::from(b.1) - i128::from(a.1) * i128::from(b.0);
    i64::try_from(c).unwrap_or_else(|_| fail(line, "cross: результат не помещается в i64"))
}

#[inline]
pub fn cross2_float(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

pub fn cross3_int(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> (i64, i64, i64) {
    let cx = i128::from(a.1) * i128::from(b.2) - i128::from(a.2) * i128::from(b.1);
    let cy = i128::from(a.2) * i128::from(b.0) - i128::from(a.0) * i128::from(b.2);
    let cz = i128::from(a.0) * i128::from(b.1) - i128::from(a.1) * i128::from(b.0);
    let conv = |v: i128| {
        i64::try_from(v).unwrap_or_else(|_| fail(line, "cross: результат не помещается в i64"))
    };
    (conv(cx), conv(cy), conv(cz))
}

#[inline]
pub fn cross3_float(a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        a.1 * b.2 - a.2 * b.1,
        a.2 * b.0 - a.0 * b.2,
        a.0 * b.1 - a.1 * b.0,
    )
}

/// Ориентация тройки 2D-точек: `1` (против часовой / налево), `-1` (по часовой), `0` (коллинеарны).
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

pub fn perp_int(v: (i64, i64), line: u32) -> (i64, i64) {
    let nx =
        v.1.checked_neg()
            .unwrap_or_else(|| fail(line, "perp: результат не помещается в i64"));
    (nx, v.0)
}

#[inline]
pub fn perp_float(v: (f64, f64)) -> (f64, f64) {
    (-v.1, v.0)
}

pub fn unit_step2(v: (i64, i64), line: u32) -> (i64, i64) {
    if v == (0, 0) {
        return (0, 0);
    }
    let g = gcd_u64(v.0.unsigned_abs(), v.1.unsigned_abs());
    let conv = |coord: i64| -> i64 {
        let q = i128::from(coord) / i128::from(g);
        i64::try_from(q).unwrap_or_else(|_| fail(line, "unit_step: результат не помещается в i64"))
    };
    (conv(v.0), conv(v.1))
}

pub fn unit_step3(v: (i64, i64, i64), line: u32) -> (i64, i64, i64) {
    if v == (0, 0, 0) {
        return (0, 0, 0);
    }
    let g = gcd_u64(
        gcd_u64(v.0.unsigned_abs(), v.1.unsigned_abs()),
        v.2.unsigned_abs(),
    );
    let conv = |coord: i64| -> i64 {
        let q = i128::from(coord) / i128::from(g);
        i64::try_from(q).unwrap_or_else(|_| fail(line, "unit_step: результат не помещается в i64"))
    };
    (conv(v.0), conv(v.1), conv(v.2))
}

pub fn dist2_2d_int(a: (i64, i64), b: (i64, i64), line: u32) -> i64 {
    let dx = i128::from(a.0) - i128::from(b.0);
    let dy = i128::from(a.1) - i128::from(b.1);
    dx.checked_mul(dx)
        .and_then(|x2| dy.checked_mul(dy).and_then(|y2| x2.checked_add(y2)))
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or_else(|| fail(line, "dist2: квадрат расстояния не помещается в i64"))
}

pub fn dist2_3d_int(a: (i64, i64, i64), b: (i64, i64, i64), line: u32) -> i64 {
    let dx = i128::from(a.0) - i128::from(b.0);
    let dy = i128::from(a.1) - i128::from(b.1);
    let dz = i128::from(a.2) - i128::from(b.2);
    dx.checked_mul(dx)
        .and_then(|x2| dy.checked_mul(dy).and_then(|y2| x2.checked_add(y2)))
        .and_then(|xy| dz.checked_mul(dz).and_then(|z2| xy.checked_add(z2)))
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or_else(|| fail(line, "dist2: квадрат расстояния не помещается в i64"))
}

#[inline]
pub fn dist2_2d_float(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    dx * dx + dy * dy
}

#[inline]
pub fn dist2_3d_float(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dz = a.2 - b.2;
    dx * dx + dy * dy + dz * dz
}

#[inline]
pub fn dist_2d(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[inline]
pub fn dist_3d(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dz = a.2 - b.2;
    let m = dx.abs().max(dy.abs()).max(dz.abs());
    if m == 0.0 {
        0.0
    } else {
        let (nx, ny, nz) = (dx / m, dy / m, dz / m);
        m * (nx * nx + ny * ny + nz * nz).sqrt()
    }
}

#[inline]
pub fn is_parallel2_int(a: (i64, i64), b: (i64, i64)) -> bool {
    sign_det2_i128(
        i128::from(a.0),
        i128::from(b.1),
        i128::from(a.1),
        i128::from(b.0),
    ) == 0
}

#[inline]
pub fn is_parallel2_float(a: (f64, f64), b: (f64, f64)) -> bool {
    let c = cross2_float(a, b).abs();
    let scale = a.0.hypot(a.1) * b.0.hypot(b.1);
    c <= EPS * scale.max(1.0)
}

#[inline]
pub fn is_parallel3_float(a: (f64, f64, f64), b: (f64, f64, f64)) -> bool {
    let c = cross3_float(a, b);
    let c_norm = dist_3d(c, (0.0, 0.0, 0.0));
    let scale = dist_3d(a, (0.0, 0.0, 0.0)) * dist_3d(b, (0.0, 0.0, 0.0));
    c_norm <= EPS * scale.max(1.0)
}

#[inline]
pub fn is_perp2_int(a: (i64, i64), b: (i64, i64)) -> bool {
    sign_dot2_i128(
        i128::from(a.0),
        i128::from(b.0),
        i128::from(a.1),
        i128::from(b.1),
    ) == 0
}

#[inline]
pub fn is_perp3_int(a: (i64, i64, i64), b: (i64, i64, i64)) -> bool {
    // 3 слагаемых i64*i64: каждое по модулю <= 2^126, сумма <= 3*2^126 — считаем точно в 256 бит
    let term = |x: i64, y: i64| -> (i8, (u128, u128)) {
        if x == 0 || y == 0 {
            return (0, (0, 0));
        }
        let s = if (x < 0) ^ (y < 0) { -1 } else { 1 };
        (
            s,
            mul_u128_wide(u128::from(x.unsigned_abs()), u128::from(y.unsigned_abs())),
        )
    };
    let add_u256 = |a: (u128, u128), b: (u128, u128)| -> (u128, u128) {
        let (lo, c) = a.1.overflowing_add(b.1);
        (a.0 + b.0 + u128::from(c), lo)
    };
    let mut pos = (0u128, 0u128);
    let mut neg = (0u128, 0u128);
    for (s, m) in [term(a.0, b.0), term(a.1, b.1), term(a.2, b.2)] {
        if s > 0 {
            pos = add_u256(pos, m);
        } else if s < 0 {
            neg = add_u256(neg, m);
        }
    }
    pos == neg
}

#[inline]
pub fn is_perp2_float(a: (f64, f64), b: (f64, f64)) -> bool {
    let d = dot2_float(a, b).abs();
    let scale = a.0.hypot(a.1) * b.0.hypot(b.1);
    d <= EPS * scale.max(1.0)
}

#[inline]
pub fn is_perp3_float(a: (f64, f64, f64), b: (f64, f64, f64)) -> bool {
    let d = dot3_float(a, b).abs();
    let scale = dist_3d(a, (0.0, 0.0, 0.0)) * dist_3d(b, (0.0, 0.0, 0.0));
    d <= EPS * scale.max(1.0)
}

/// Трейт линейного направления для полиморфных `is_parallel` / `is_perp`.
pub trait HasDir<const D: usize> {
    fn dir_f64(&self) -> [f64; D];
    fn dir_i128(&self) -> Option<[i128; D]>;
}

impl HasDir<2> for (i64, i64) {
    fn dir_f64(&self) -> [f64; 2] {
        [self.0 as f64, self.1 as f64]
    }
    fn dir_i128(&self) -> Option<[i128; 2]> {
        Some([i128::from(self.0), i128::from(self.1)])
    }
}

impl HasDir<2> for (f64, f64) {
    fn dir_f64(&self) -> [f64; 2] {
        [self.0, self.1]
    }
    fn dir_i128(&self) -> Option<[i128; 2]> {
        None
    }
}

impl HasDir<3> for (i64, i64, i64) {
    fn dir_f64(&self) -> [f64; 3] {
        [self.0 as f64, self.1 as f64, self.2 as f64]
    }
    fn dir_i128(&self) -> Option<[i128; 3]> {
        Some([i128::from(self.0), i128::from(self.1), i128::from(self.2)])
    }
}

impl HasDir<3> for (f64, f64, f64) {
    fn dir_f64(&self) -> [f64; 3] {
        [self.0, self.1, self.2]
    }
    fn dir_i128(&self) -> Option<[i128; 3]> {
        None
    }
}

pub fn parallel_2d(a: &impl HasDir<2>, b: &impl HasDir<2>) -> bool {
    if let (Some(u), Some(v)) = (a.dir_i128(), b.dir_i128()) {
        return sign_det2_i128(u[0], v[1], u[1], v[0]) == 0;
    }
    let u = a.dir_f64();
    let v = b.dir_f64();
    is_parallel2_float((u[0], u[1]), (v[0], v[1]))
}

pub fn parallel_3d(a: &impl HasDir<3>, b: &impl HasDir<3>) -> bool {
    if let (Some(u), Some(v)) = (a.dir_i128(), b.dir_i128()) {
        return sign_det2_i128(u[1], v[2], u[2], v[1]) == 0
            && sign_det2_i128(u[2], v[0], u[0], v[2]) == 0
            && sign_det2_i128(u[0], v[1], u[1], v[0]) == 0;
    }
    let u = a.dir_f64();
    let v = b.dir_f64();
    is_parallel3_float((u[0], u[1], u[2]), (v[0], v[1], v[2]))
}

pub fn perp_2d(a: &impl HasDir<2>, b: &impl HasDir<2>) -> bool {
    if let (Some(u), Some(v)) = (a.dir_i128(), b.dir_i128()) {
        return sign_dot2_i128(u[0], v[0], u[1], v[1]) == 0;
    }
    let u = a.dir_f64();
    let v = b.dir_f64();
    is_perp2_float((u[0], u[1]), (v[0], v[1]))
}

pub fn perp_3d(a: &impl HasDir<3>, b: &impl HasDir<3>) -> bool {
    if let (Some(u), Some(v)) = (a.dir_i128(), b.dir_i128()) {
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
        return pos == neg;
    }
    let u = a.dir_f64();
    let v = b.dir_f64();
    is_perp3_float((u[0], u[1], u[2]), (v[0], v[1], v[2]))
}

// =========================================================================
// AABox<D>: осевой прямоугольник (D = 2) и параллелепипед (D = 3)
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AABox<const D: usize> {
    pub empty: bool,
    pub lo: [i64; D],
    pub hi: [i64; D],
}

impl<const D: usize> Default for AABox<D> {
    fn default() -> Self {
        Self::empty_box()
    }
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

    #[inline]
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

    #[inline]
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

    pub fn resize_scalar(&self, d: i64, line: u32) -> Self {
        self.resize_symmetric([d; D], line)
    }

    pub fn resize_symmetric(&self, delta: [i64; D], line: u32) -> Self {
        if self.empty {
            return *self;
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            lo[i] = self.lo[i]
                .checked_sub(delta[i])
                .unwrap_or_else(|| fail(line, "resize: переполнение координат прямоугольника"));
            hi[i] = self.hi[i]
                .checked_add(delta[i])
                .unwrap_or_else(|| fail(line, "resize: переполнение координат прямоугольника"));
        }
        Self::from_raw_bounds(lo, hi)
    }

    pub fn resize_corners(&self, d_lo: [i64; D], d_hi: [i64; D], line: u32) -> Self {
        if self.empty {
            return *self;
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            lo[i] = self.lo[i]
                .checked_add(d_lo[i])
                .unwrap_or_else(|| fail(line, "resize: переполнение координат прямоугольника"));
            hi[i] = self.hi[i]
                .checked_add(d_hi[i])
                .unwrap_or_else(|| fail(line, "resize: переполнение координат прямоугольника"));
        }
        Self::from_raw_bounds(lo, hi)
    }

    pub fn shift(&self, delta: [i64; D], sign: i64, line: u32) -> Self {
        if self.empty {
            return *self;
        }
        let mut lo = [0i64; D];
        let mut hi = [0i64; D];
        for i in 0..D {
            let step = i128::from(delta[i]) * i128::from(sign);
            lo[i] = i64::try_from(i128::from(self.lo[i]) + step)
                .unwrap_or_else(|_| fail(line, "переполнение координат при сдвиге прямоугольника"));
            hi[i] = i64::try_from(i128::from(self.hi[i]) + step)
                .unwrap_or_else(|_| fail(line, "переполнение координат при сдвиге прямоугольника"));
        }
        Self {
            empty: false,
            lo,
            hi,
        }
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

    pub fn cells(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        let mut prod = 1i128;
        for i in 0..D {
            let side = i128::from(self.hi[i]) - i128::from(self.lo[i]) + 1;
            prod = prod
                .checked_mul(side)
                .unwrap_or_else(|| fail(line, "cells: число точек не помещается в i64"));
        }
        i64::try_from(prod).unwrap_or_else(|_| fail(line, "cells: число точек не помещается в i64"))
    }
}

impl AABox<2> {
    pub fn new2(a: (i64, i64), b: (i64, i64)) -> Self {
        Self::from_corners([a.0, a.1], [b.0, b.1])
    }

    pub fn bbox_slice(pts: &[(i64, i64)]) -> Self {
        let Some(&first) = pts.first() else {
            return Self::empty_box();
        };
        let (mut min_x, mut max_x) = (first.0, first.0);
        let (mut min_y, mut max_y) = (first.1, first.1);
        for &(x, y) in &pts[1..] {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        Self {
            empty: false,
            lo: [min_x, min_y],
            hi: [max_x, max_y],
        }
    }

    pub fn bbox_set(pts: &BTreeSet<(i64, i64)>) -> Self {
        let mut it = pts.iter().copied();
        let Some(first) = it.next() else {
            return Self::empty_box();
        };
        let (mut min_x, mut max_x) = (first.0, first.0);
        let (mut min_y, mut max_y) = (first.1, first.1);
        for (x, y) in it {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        Self {
            empty: false,
            lo: [min_x, min_y],
            hi: [max_x, max_y],
        }
    }

    pub fn resize_list(&self, offsets: &[(i64, i64)], line: u32) -> Self {
        if offsets.len() != 2 {
            fail(
                line,
                format!(
                    "resize ожидает список из 2 угловых смещений [(dx1, dy1), (dx2, dy2)], а получено {}",
                    offsets.len()
                ),
            );
        }
        self.resize_corners(
            [offsets[0].0, offsets[0].1],
            [offsets[1].0, offsets[1].1],
            line,
        )
    }

    #[inline]
    pub fn lo_tuple(&self) -> (i64, i64) {
        (self.lo[0], self.lo[1])
    }

    #[inline]
    pub fn hi_tuple(&self) -> (i64, i64) {
        (self.hi[0], self.hi[1])
    }

    pub fn width(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        i64::try_from(i128::from(self.hi[0]) - i128::from(self.lo[0]))
            .unwrap_or_else(|_| fail(line, "ширина прямоугольника не помещается в i64"))
    }

    pub fn height(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        i64::try_from(i128::from(self.hi[1]) - i128::from(self.lo[1]))
            .unwrap_or_else(|_| fail(line, "высота прямоугольника не помещается в i64"))
    }

    pub fn size_tuple(&self, line: u32) -> (i64, i64) {
        (self.width(line), self.height(line))
    }

    pub fn area(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        dx.checked_mul(dy)
            .and_then(|v| i64::try_from(v).ok())
            .unwrap_or_else(|| fail(line, "area: площадь прямоугольника не помещается в i64"))
    }

    pub fn perimeter(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        (dx + dy)
            .checked_mul(2)
            .and_then(|v| i64::try_from(v).ok())
            .unwrap_or_else(|| fail(line, "perimeter: периметр не помещается в i64"))
    }

    pub fn center(&self) -> (f64, f64) {
        (
            0.5 * (self.lo[0] as f64 + self.hi[0] as f64),
            0.5 * (self.lo[1] as f64 + self.hi[1] as f64),
        )
    }

    pub fn corners(&self) -> Vec<(i64, i64)> {
        if self.empty {
            return Vec::new();
        }
        vec![
            (self.lo[0], self.lo[1]),
            (self.hi[0], self.lo[1]),
            (self.hi[0], self.hi[1]),
            (self.lo[0], self.hi[1]),
        ]
    }

    pub fn positions(&self, line: u32) -> Vec<(i64, i64)> {
        const MAX_MATERIALIZED_POINTS_BYTES: u128 = 64 * 1024 * 1024;
        if self.empty {
            return Vec::new();
        }
        let cells = self.cells(line);
        let bytes = (cells as u128).saturating_mul(16);
        if bytes > MAX_MATERIALIZED_POINTS_BYTES {
            fail(
                line,
                "слишком большой прямоугольник для материализации всех точек (> 64 МиБ)",
            );
        }
        let total = usize::try_from(cells).unwrap_or_else(|_| {
            fail(
                line,
                "слишком большой прямоугольник для материализации всех точек (> 64 МиБ)",
            )
        });
        let mut out = Vec::with_capacity(total);
        for y in self.lo[1]..=self.hi[1] {
            for x in self.lo[0]..=self.hi[0] {
                out.push((x, y));
            }
        }
        out
    }
}

impl AABox<3> {
    pub fn new3(a: (i64, i64, i64), b: (i64, i64, i64)) -> Self {
        Self::from_corners([a.0, a.1, a.2], [b.0, b.1, b.2])
    }

    pub fn bbox_slice(pts: &[(i64, i64, i64)]) -> Self {
        let Some(&first) = pts.first() else {
            return Self::empty_box();
        };
        let (mut min_x, mut max_x) = (first.0, first.0);
        let (mut min_y, mut max_y) = (first.1, first.1);
        let (mut min_z, mut max_z) = (first.2, first.2);
        for &(x, y, z) in &pts[1..] {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        Self {
            empty: false,
            lo: [min_x, min_y, min_z],
            hi: [max_x, max_y, max_z],
        }
    }

    pub fn bbox_set(pts: &BTreeSet<(i64, i64, i64)>) -> Self {
        let mut it = pts.iter().copied();
        let Some(first) = it.next() else {
            return Self::empty_box();
        };
        let (mut min_x, mut max_x) = (first.0, first.0);
        let (mut min_y, mut max_y) = (first.1, first.1);
        let (mut min_z, mut max_z) = (first.2, first.2);
        for (x, y, z) in it {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        Self {
            empty: false,
            lo: [min_x, min_y, min_z],
            hi: [max_x, max_y, max_z],
        }
    }

    pub fn resize_list(&self, offsets: &[(i64, i64, i64)], line: u32) -> Self {
        if offsets.len() != 2 {
            fail(
                line,
                format!(
                    "resize ожидает список из 2 угловых смещений, а получено {}",
                    offsets.len()
                ),
            );
        }
        self.resize_corners(
            [offsets[0].0, offsets[0].1, offsets[0].2],
            [offsets[1].0, offsets[1].1, offsets[1].2],
            line,
        )
    }

    #[inline]
    pub fn lo_tuple(&self) -> (i64, i64, i64) {
        (self.lo[0], self.lo[1], self.lo[2])
    }

    #[inline]
    pub fn hi_tuple(&self) -> (i64, i64, i64) {
        (self.hi[0], self.hi[1], self.hi[2])
    }

    pub fn size_tuple(&self, line: u32) -> (i64, i64, i64) {
        if self.empty {
            return (0, 0, 0);
        }
        let side = |i: usize| {
            i64::try_from(i128::from(self.hi[i]) - i128::from(self.lo[i]))
                .unwrap_or_else(|_| fail(line, "размер параллелепипеда не помещается в i64"))
        };
        (side(0), side(1), side(2))
    }

    pub fn volume(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        let dz = i128::from(self.hi[2]) - i128::from(self.lo[2]);
        dx.checked_mul(dy)
            .and_then(|xy| xy.checked_mul(dz))
            .and_then(|v| i64::try_from(v).ok())
            .unwrap_or_else(|| fail(line, "volume: объём не помещается в i64"))
    }

    pub fn surface(&self, line: u32) -> i64 {
        if self.empty {
            return 0;
        }
        let dx = i128::from(self.hi[0]) - i128::from(self.lo[0]);
        let dy = i128::from(self.hi[1]) - i128::from(self.lo[1]);
        let dz = i128::from(self.hi[2]) - i128::from(self.lo[2]);
        dx.checked_mul(dy)
            .and_then(|xy| dy.checked_mul(dz).and_then(|yz| xy.checked_add(yz)))
            .and_then(|s| dz.checked_mul(dx).and_then(|zx| s.checked_add(zx)))
            .and_then(|s| s.checked_mul(2))
            .and_then(|v| i64::try_from(v).ok())
            .unwrap_or_else(|| fail(line, "surface: площадь поверхности не помещается в i64"))
    }

    pub fn center(&self) -> (f64, f64, f64) {
        (
            0.5 * (self.lo[0] as f64 + self.hi[0] as f64),
            0.5 * (self.lo[1] as f64 + self.hi[1] as f64),
            0.5 * (self.lo[2] as f64 + self.hi[2] as f64),
        )
    }

    pub fn corners(&self) -> Vec<(i64, i64, i64)> {
        if self.empty {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(8);
        for &z in &[self.lo[2], self.hi[2]] {
            for &y in &[self.lo[1], self.hi[1]] {
                for &x in &[self.lo[0], self.hi[0]] {
                    out.push((x, y, z));
                }
            }
        }
        out
    }
}

impl Show for AABox<2> {
    fn show(&self, out: &mut String) {
        if self.empty {
            out.push_str("Rectangle()");
        } else {
            let _ = write!(
                out,
                "Rectangle(({}, {}), ({}, {}))",
                self.lo[0], self.lo[1], self.hi[0], self.hi[1]
            );
        }
    }
}

impl Show for AABox<3> {
    fn show(&self, out: &mut String) {
        if self.empty {
            out.push_str("Box()");
        } else {
            let _ = write!(
                out,
                "Box(({}, {}, {}), ({}, {}, {}))",
                self.lo[0], self.lo[1], self.lo[2], self.hi[0], self.hi[1], self.hi[2]
            );
        }
    }
}

// =========================================================================
// Линейные примитивы: Segment<D>, Ray<D>, Line<D>
// =========================================================================

#[derive(Clone, Copy, Debug)]
pub struct Segment<const D: usize> {
    pub a: [f64; D],
    pub b: [f64; D],
    pub exact: Option<([i64; D], [i64; D])>,
}

impl<const D: usize> Default for Segment<D> {
    fn default() -> Self {
        Self {
            a: [0.0; D],
            b: [0.0; D],
            exact: Some(([0; D], [0; D])),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray<const D: usize> {
    pub origin: [f64; D],
    pub dir: [f64; D],
    pub exact: Option<([i64; D], [i128; D])>, // (origin, dir)
}

impl<const D: usize> Default for Ray<D> {
    fn default() -> Self {
        Self {
            origin: [0.0; D],
            dir: [0.0; D],
            exact: Some(([0; D], [0; D])),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Line<const D: usize> {
    pub a: [f64; D],
    pub dir: [f64; D],
    pub exact: Option<([i64; D], [i128; D])>, // (a, dir)
}

impl<const D: usize> Default for Line<D> {
    fn default() -> Self {
        Self {
            a: [0.0; D],
            dir: [0.0; D],
            exact: Some(([0; D], [0; D])),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    Segment, // t in [0, 1]
    Ray,     // t >= 0
    Line,    // t in (-inf, +inf)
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

/// Проверка `num / den` (`den != 0`) попадания в диапазон параметра линейного примитива точно в i128.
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

/// Проверка `num / den` (`den != 0`) попадания в диапазон параметра линейного примитива точно в `I256`.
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

fn project_linear<const D: usize>(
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

fn dist_arr<const D: usize>(a: [f64; D], b: [f64; D]) -> f64 {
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

    #[inline]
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

impl<const D: usize> HasDir<D> for Segment<D> {
    fn dir_f64(&self) -> [f64; D] {
        self.dir_arr()
    }
    fn dir_i128(&self) -> Option<[i128; D]> {
        let (a, b) = self.exact?;
        let mut out = [0i128; D];
        for i in 0..D {
            out[i] = i128::from(b[i]) - i128::from(a[i]);
        }
        Some(out)
    }
}

impl<const D: usize> HasDir<D> for Ray<D> {
    fn dir_f64(&self) -> [f64; D] {
        self.dir
    }
    fn dir_i128(&self) -> Option<[i128; D]> {
        let (_, dir) = self.exact?;
        Some(dir)
    }
}

impl<const D: usize> HasDir<D> for Line<D> {
    fn dir_f64(&self) -> [f64; D] {
        self.dir
    }
    fn dir_i128(&self) -> Option<[i128; D]> {
        let (_, dir) = self.exact?;
        Some(dir)
    }
}

impl Segment<2> {
    #[inline]
    pub fn a_tuple(&self) -> (f64, f64) {
        (self.a[0], self.a[1])
    }
    #[inline]
    pub fn b_tuple(&self) -> (f64, f64) {
        (self.b[0], self.b[1])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64) {
        let d = self.dir_arr();
        (d[0], d[1])
    }
    #[inline]
    pub fn mid_tuple(&self) -> (f64, f64) {
        let m = self.midpoint();
        (m[0], m[1])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64)) -> (f64, f64) {
        let q = self.project_arr([p.0, p.1]);
        (q[0], q[1])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64), border: bool) -> bool {
        self.contains_arr([p.0, p.1], border)
    }

    pub fn perp_at(&self, p: (f64, f64)) -> Line<2> {
        let d = self.dir_arr();
        Line::from_point_dir_float([p.0, p.1], [-d[1], d[0]])
    }

    /// Все целочисленные узлы решётки `(Int, Int)` на отрезке в порядке от `a` к `b`.
    pub fn lattice_points(&self, line: u32) -> Vec<(i64, i64)> {
        let (a, b) = if let Some(ex) = self.exact {
            ex
        } else {
            let check_int = |v: f64| -> i64 {
                let r = v.round();
                if !v.is_finite()
                    || (v - r).abs() > EPS
                    || r < (i64::MIN as f64)
                    || r >= -(i64::MIN as f64)
                {
                    fail(
                        line,
                        "lattice_points: концы отрезка должны иметь целочисленные координаты",
                    );
                }
                r as i64
            };
            (
                [check_int(self.a[0]), check_int(self.a[1])],
                [check_int(self.b[0]), check_int(self.b[1])],
            )
        };
        let dx = i128::from(b[0]) - i128::from(a[0]);
        let dy = i128::from(b[1]) - i128::from(a[1]);
        if dx == 0 && dy == 0 {
            return vec![(a[0], a[1])];
        }
        let g = gcd_u64(
            u64::try_from(dx.unsigned_abs())
                .unwrap_or_else(|_| fail(line, "lattice_points: слишком длинный отрезок")),
            u64::try_from(dy.unsigned_abs())
                .unwrap_or_else(|_| fail(line, "lattice_points: слишком длинный отрезок")),
        );
        const MAX_MATERIALIZED_POINTS_BYTES: u128 = 64 * 1024 * 1024;
        let count_u128 = u128::from(g) + 1;
        let bytes = count_u128.saturating_mul(16);
        if bytes > MAX_MATERIALIZED_POINTS_BYTES {
            fail(line, "lattice_points: превышен лимит памяти (64 МиБ)");
        }
        let count = usize::try_from(count_u128)
            .unwrap_or_else(|_| fail(line, "lattice_points: превышен лимит памяти (64 МиБ)"));
        let step_x = dx / i128::from(g);
        let step_y = dy / i128::from(g);
        let mut out = Vec::with_capacity(count);
        for k in 0..=i128::from(g) {
            let x = (i128::from(a[0]) + step_x * k) as i64;
            let y = (i128::from(a[1]) + step_y * k) as i64;
            out.push((x, y));
        }
        out
    }
}

impl Segment<3> {
    #[inline]
    pub fn a_tuple(&self) -> (f64, f64, f64) {
        (self.a[0], self.a[1], self.a[2])
    }
    #[inline]
    pub fn b_tuple(&self) -> (f64, f64, f64) {
        (self.b[0], self.b[1], self.b[2])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64, f64) {
        let d = self.dir_arr();
        (d[0], d[1], d[2])
    }
    #[inline]
    pub fn mid_tuple(&self) -> (f64, f64, f64) {
        let m = self.midpoint();
        (m[0], m[1], m[2])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1], p[2])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64, f64)) -> (f64, f64, f64) {
        let q = self.project_arr([p.0, p.1, p.2]);
        (q[0], q[1], q[2])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1, p.2])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64, f64), border: bool) -> bool {
        self.contains_arr([p.0, p.1, p.2], border)
    }
}

impl Ray<2> {
    #[inline]
    pub fn origin_tuple(&self) -> (f64, f64) {
        (self.origin[0], self.origin[1])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64) {
        (self.dir[0], self.dir[1])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64)) -> (f64, f64) {
        let q = self.project_arr([p.0, p.1]);
        (q[0], q[1])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64), border: bool) -> bool {
        self.contains_arr([p.0, p.1], border)
    }

    pub fn perp_at(&self, p: (f64, f64)) -> Line<2> {
        Line::from_point_dir_float([p.0, p.1], [-self.dir[1], self.dir[0]])
    }
}

impl Ray<3> {
    #[inline]
    pub fn origin_tuple(&self) -> (f64, f64, f64) {
        (self.origin[0], self.origin[1], self.origin[2])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64, f64) {
        (self.dir[0], self.dir[1], self.dir[2])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1], p[2])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64, f64)) -> (f64, f64, f64) {
        let q = self.project_arr([p.0, p.1, p.2]);
        (q[0], q[1], q[2])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1, p.2])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64, f64), border: bool) -> bool {
        self.contains_arr([p.0, p.1, p.2], border)
    }
}

impl Line<2> {
    #[inline]
    pub fn a_tuple(&self) -> (f64, f64) {
        (self.a[0], self.a[1])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64) {
        (self.dir[0], self.dir[1])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64)) -> (f64, f64) {
        let q = self.project_arr([p.0, p.1]);
        (q[0], q[1])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64)) -> bool {
        self.contains_arr([p.0, p.1])
    }

    pub fn perp_at(&self, p: (f64, f64)) -> Line<2> {
        Line::from_point_dir_float([p.0, p.1], [-self.dir[1], self.dir[0]])
    }
}

impl Line<3> {
    #[inline]
    pub fn a_tuple(&self) -> (f64, f64, f64) {
        (self.a[0], self.a[1], self.a[2])
    }
    #[inline]
    pub fn dir_tuple(&self) -> (f64, f64, f64) {
        (self.dir[0], self.dir[1], self.dir[2])
    }
    #[inline]
    pub fn at_tuple(&self, t: f64) -> (f64, f64, f64) {
        let p = self.at_arr(t);
        (p[0], p[1], p[2])
    }
    #[inline]
    pub fn project_tuple(&self, p: (f64, f64, f64)) -> (f64, f64, f64) {
        let q = self.project_arr([p.0, p.1, p.2]);
        (q[0], q[1], q[2])
    }
    #[inline]
    pub fn dist_tuple(&self, p: (f64, f64, f64)) -> f64 {
        self.dist_arr([p.0, p.1, p.2])
    }
    #[inline]
    pub fn contains_tuple(&self, p: (f64, f64, f64)) -> bool {
        self.contains_arr([p.0, p.1, p.2])
    }
}

// =========================================================================
// Ball<D>: окружность Circle (D = 2) и сфера Sphere (D = 3)
// =========================================================================

#[derive(Clone, Copy, Debug)]
pub struct Ball<const D: usize> {
    pub center: [f64; D],
    pub r: f64,
    pub exact: Option<([i64; D], i64)>,
}

impl<const D: usize> Default for Ball<D> {
    fn default() -> Self {
        Self {
            center: [0.0; D],
            r: 0.0,
            exact: Some(([0; D], 0)),
        }
    }
}

impl<const D: usize> Ball<D> {
    pub fn from_int(center: [i64; D], r: i64, name: &str, line: u32) -> Self {
        if r < 0 {
            fail(
                line,
                format!("{name}: радиус не может быть отрицательным ({r})"),
            );
        }
        let mut cf = [0.0; D];
        for i in 0..D {
            cf[i] = center[i] as f64;
        }
        Self {
            center: cf,
            r: r as f64,
            exact: Some((center, r)),
        }
    }

    pub fn from_float(center: [f64; D], r: f64, name: &str, line: u32) -> Self {
        if !r.is_finite() || r < 0.0 {
            fail(
                line,
                format!("{name}: радиус должен быть конечным неотрицательным числом"),
            );
        }
        Self {
            center: norm_f64_arr(center),
            r: norm_f64(r),
            exact: None,
        }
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
    #[inline]
    pub fn center_tuple(&self) -> (f64, f64) {
        (self.center[0], self.center[1])
    }

    pub fn area(&self) -> f64 {
        std::f64::consts::PI * self.r * self.r
    }

    pub fn perimeter(&self) -> f64 {
        2.0 * std::f64::consts::PI * self.r
    }

    /// Точки касания к окружности из точки `p`: `0` (внутри), `1` (на окружности) или `2` (снаружи).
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

    /// Прямые-касательные к окружности, проходящие через точку `p` (в т.ч. когда `p` лежит на окружности).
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
            // Касательная в точке на самой окружности перпендикулярна радиус-вектору
            return vec![Line::from_point_dir_float([p.0, p.1], [-vy, vx])];
        }
        self.tangents_from(p)
            .into_iter()
            .map(|t| Line::from_points_float([p.0, p.1], [t.0, t.1]))
            .collect()
    }
}

impl Ball<3> {
    #[inline]
    pub fn center_tuple(&self) -> (f64, f64, f64) {
        (self.center[0], self.center[1], self.center[2])
    }

    pub fn volume(&self) -> f64 {
        (4.0 / 3.0) * std::f64::consts::PI * self.r * self.r * self.r
    }

    pub fn surface(&self) -> f64 {
        4.0 * std::f64::consts::PI * self.r * self.r
    }
}

// =========================================================================
// Унифицированные 2D-пересечения (Segment / Ray / Line / AABox / Ball)
// =========================================================================

#[derive(Clone, Copy)]
pub struct Linear2 {
    origin: [f64; 2],
    dir: [f64; 2],
    kind: ParamKind,
    exact: Option<([i128; 2], [i128; 2])>, // (origin, dir)
}

pub trait IntoLinear2 {
    fn to_linear2(&self) -> Linear2;
}

impl IntoLinear2 for Segment<2> {
    fn to_linear2(&self) -> Linear2 {
        Linear2 {
            origin: self.a,
            dir: self.dir_arr(),
            kind: ParamKind::Segment,
            exact: self.exact.map(|(a, b)| {
                (
                    [i128::from(a[0]), i128::from(a[1])],
                    [
                        i128::from(b[0]) - i128::from(a[0]),
                        i128::from(b[1]) - i128::from(a[1]),
                    ],
                )
            }),
        }
    }
}

impl IntoLinear2 for Ray<2> {
    fn to_linear2(&self) -> Linear2 {
        Linear2 {
            origin: self.origin,
            dir: self.dir,
            kind: ParamKind::Ray,
            exact: self
                .exact
                .map(|(o, d)| ([i128::from(o[0]), i128::from(o[1])], d)),
        }
    }
}

impl IntoLinear2 for Line<2> {
    fn to_linear2(&self) -> Linear2 {
        Linear2 {
            origin: self.a,
            dir: self.dir,
            kind: ParamKind::Line,
            exact: self
                .exact
                .map(|(a, d)| ([i128::from(a[0]), i128::from(a[1])], d)),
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

/// Интервал параметра линейного примитива вдоль одномерной проекции.
fn linear_1d_interval(o: f64, d: f64, kind: ParamKind) -> (f64, f64, bool, bool) {
    // Возвращает (lo, hi, lo_closed_when_border, hi_closed_when_border)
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

/// Пересекаются ли два 2D линейных примитива (`Segment` / `Ray` / `Line`).
pub fn linear_intersects(a: &impl IntoLinear2, b: &impl IntoLinear2, border: bool) -> bool {
    let l1 = a.to_linear2();
    let l2 = b.to_linear2();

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

    // Параллельны или один из векторов вырожден
    if r_norm <= EPS && s_norm <= EPS {
        let tol = linear_float_tol(p, p, q);
        return border && (p[0] - q[0]).hypot(p[1] - q[1]) <= tol;
    }
    if r_norm <= EPS {
        return point_on_linear2(p, &l2, border);
    }
    if s_norm <= EPS {
        return point_on_linear2(q, &l1, border);
    }
    // Проверяем коллинеарность
    let qpx = q[0] - p[0];
    let qpy = q[1] - p[1];
    let cross_qp = (qpx * r[1] - qpy * r[0]).abs();
    let p_end = [p[0] + r[0], p[1] + r[1]];
    let q_end = [q[0] + s[0], q[1] + s[1]];
    let tol = linear_float_tol(p, p_end, q).max(linear_float_tol(q, q_end, p));
    if cross_qp > tol * r_norm {
        return false;
    }
    // Проектируем оба на доминирующую ось (0 или 1)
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

/// Единственная точка пересечения двух 2D линейных примитивов (или `None`, если не пересекаются,
/// параллельны или перекрываются бесконечным множеством точек).
pub fn linear_intersect_point(
    a: &impl IntoLinear2,
    b: &impl IntoLinear2,
    border: bool,
) -> Option<(f64, f64)> {
    let l1 = a.to_linear2();
    let l2 = b.to_linear2();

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

    // Коллинеарное касание ровно в одной граничной точке (при border = true)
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
        return point_on_linear2(p, &l2, true).then_some((p[0], p[1]));
    }
    if s_norm <= EPS {
        return point_on_linear2(q, &l1, true).then_some((q[0], q[1]));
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

/// Точки пересечения линейного примитива с границей прямоугольника `AABox<2>` (алгоритм Лианга — Барски).
pub fn linear_box_intersect_points(
    l: &impl IntoLinear2,
    rect: &AABox<2>,
    border: bool,
) -> Vec<(f64, f64)> {
    if rect.empty {
        return Vec::new();
    }
    let lin = l.to_linear2();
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
        // При border = false касание границы углом или внешней касательной без входа внутрь не считается
        return Vec::new();
    }
    let param_tol = t_tol.max(64.0 * f64::EPSILON);
    // Оставляем точки, реально лежащие на границе прямоугольника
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

/// Пересекает ли линейный примитив прямоугольник `AABox<2>` (включая нахождение целиком внутри).
pub fn linear_box_intersects(l: &impl IntoLinear2, rect: &AABox<2>, border: bool) -> bool {
    if rect.empty {
        return false;
    }
    let lin = l.to_linear2();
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

/// Точки пересечения линейного примитива с окружностью `Ball<2>` (`0`, `1` или `2` точки).
pub fn linear_circle_intersect(l: &impl IntoLinear2, c: &Ball<2>, border: bool) -> Vec<(f64, f64)> {
    let lin = l.to_linear2();
    if lin.exact.is_some() && c.exact.is_some() && !linear_circle_intersects(l, c, true) {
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

/// Пересекает ли линейный примитив круг `Ball<2>` (границу или внутренность).
pub fn linear_circle_intersects(l: &impl IntoLinear2, c: &Ball<2>, border: bool) -> bool {
    let lin = l.to_linear2();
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

/// Пересечение границ двух окружностей (`0`, `1` или `2` точки; концентрические совпадающие — `[]`).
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

/// Точки пересечения окружности `Ball<2>` с границей прямоугольника `AABox<2>`.
pub fn circle_box_intersect(c: &Ball<2>, rect: &AABox<2>) -> Vec<(f64, f64)> {
    if rect.empty {
        return Vec::new();
    }
    let (lx, rx) = (rect.lo[0], rect.hi[0]);
    let (ty, by) = (rect.lo[1], rect.hi[1]);
    let edges = [
        Segment::from_int([lx, ty], [rx, ty]),
        Segment::from_int([rx, ty], [rx, by]),
        Segment::from_int([rx, by], [lx, by]),
        Segment::from_int([lx, by], [lx, ty]),
    ];
    let mut out: Vec<(f64, f64)> = Vec::new();
    for edge in &edges {
        for pt in linear_circle_intersect(edge, c, true) {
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

// =========================================================================
// Сравнение и печать Show для Segment / Ray / Line / Ball
// =========================================================================

fn cmp_f64_arr<const D: usize>(a: &[f64; D], b: &[f64; D]) -> Ordering {
    for i in 0..D {
        match norm_f64(a[i]).total_cmp(&norm_f64(b[i])) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

impl<const D: usize> PartialEq for Segment<D> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl<const D: usize> Eq for Segment<D> {}
impl<const D: usize> PartialOrd for Segment<D> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<const D: usize> Ord for Segment<D> {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_f64_arr(&self.a, &other.a).then_with(|| cmp_f64_arr(&self.b, &other.b))
    }
}

impl<const D: usize> PartialEq for Ray<D> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl<const D: usize> Eq for Ray<D> {}
impl<const D: usize> PartialOrd for Ray<D> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<const D: usize> Ord for Ray<D> {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_f64_arr(&self.origin, &other.origin).then_with(|| cmp_f64_arr(&self.dir, &other.dir))
    }
}

impl<const D: usize> PartialEq for Line<D> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl<const D: usize> Eq for Line<D> {}
impl<const D: usize> PartialOrd for Line<D> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<const D: usize> Ord for Line<D> {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_f64_arr(&self.a, &other.a).then_with(|| cmp_f64_arr(&self.dir, &other.dir))
    }
}

impl<const D: usize> PartialEq for Ball<D> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl<const D: usize> Eq for Ball<D> {}
impl<const D: usize> PartialOrd for Ball<D> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<const D: usize> Ord for Ball<D> {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_f64_arr(&self.center, &other.center)
            .then_with(|| norm_f64(self.r).total_cmp(&norm_f64(other.r)))
    }
}

fn show_f64_tuple<const D: usize>(arr: &[f64; D], out: &mut String) {
    out.push('(');
    for (i, v) in arr.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        v.show(out);
    }
    out.push(')');
}

impl<const D: usize> Show for Segment<D> {
    fn show(&self, out: &mut String) {
        out.push_str("Segment(");
        show_f64_tuple(&self.a, out);
        out.push_str(", ");
        show_f64_tuple(&self.b, out);
        out.push(')');
    }
}

impl<const D: usize> Show for Ray<D> {
    fn show(&self, out: &mut String) {
        out.push_str("Ray(");
        show_f64_tuple(&self.origin, out);
        out.push_str(", ");
        show_f64_tuple(&self.dir, out);
        out.push(')');
    }
}

impl<const D: usize> Show for Line<D> {
    fn show(&self, out: &mut String) {
        out.push_str("Line(");
        show_f64_tuple(&self.a, out);
        out.push_str(", dir=");
        show_f64_tuple(&self.dir, out);
        out.push(')');
    }
}

impl Show for Ball<2> {
    fn show(&self, out: &mut String) {
        out.push_str("Circle(");
        show_f64_tuple(&self.center, out);
        out.push_str(", ");
        self.r.show(out);
        out.push(')');
    }
}

impl Show for Ball<3> {
    fn show(&self, out: &mut String) {
        out.push_str("Sphere(");
        show_f64_tuple(&self.center, out);
        out.push_str(", ");
        self.r.show(out);
        out.push(')');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_2d_and_3d_exact_predicates() {
        assert_eq!(dot2_int((3, 4), (2, -1), 1), 2);
        assert_eq!(dot3_int((1, 2, 3), (4, -5, 6), 1), 12);
        assert_eq!(cross2_int((2, 0), (0, 3), 1), 6);
        assert_eq!(cross3_int((1, 0, 0), (0, 1, 0), 1), (0, 0, 1));
        assert_eq!(ccw_int((0, 0), (2, 0), (2, 2)), 1);
        assert_eq!(ccw_int((0, 0), (2, 2), (2, 0)), -1);
        assert_eq!(ccw_int((0, 0), (5, 5), (10, 10)), 0);
        // Экстремальные координаты 10^18 без переполнения
        let big = 1_000_000_000_000_000_000i64;
        assert!(is_parallel2_int((big, big / 2), (-big, -(big / 2))));
        assert!(is_perp2_int((big, big / 2), (-(big / 2), big)));
        assert!(is_perp3_int((big, big, 0), (-big, big, 0)));
        assert_eq!(unit_step2((6, -9), 1), (2, -3));
        assert_eq!(unit_step3((-12, 18, 6), 1), (-2, 3, 1));
        assert_eq!(dist2_3d_int((1, 2, 3), (4, 6, 3), 1), 25);
        assert!((dist_3d((1.0, 2.0, 3.0), (4.0, 6.0, 15.0)) - 13.0).abs() < 1e-12);
    }

    #[test]
    fn aabox_2d_and_3d_resize_overlaps_and_intersect() {
        let r = AABox::new2((10, 20), (0, 5));
        assert_eq!(r.lo_tuple(), (0, 5));
        assert_eq!(r.hi_tuple(), (10, 20));
        let r_grown = r.resize_list(&[(-1, -1), (1, 1)], 1);
        assert_eq!(r_grown.lo_tuple(), (-1, 4));
        assert_eq!(r_grown.hi_tuple(), (11, 21));
        assert!(r_grown.contains_int([-1, 21], true));
        assert!(!r_grown.contains_int([-1, 21], false));
        // Сжатие до пустого прямоугольника
        let empty = r.resize_scalar(-10, 1);
        assert!(empty.is_empty());
        assert_eq!(empty.cells(1), 0);

        // 3D кубоид
        let b1 = AABox::new3((0, 0, 0), (10, 10, 10));
        let b2 = AABox::new3((5, 5, 5), (15, 15, 15));
        let sub = b1.intersect_box(&b2, true).unwrap();
        assert_eq!(sub.lo_tuple(), (5, 5, 5));
        assert_eq!(sub.hi_tuple(), (10, 10, 10));
        assert_eq!(sub.cells(1), 216);
        assert_eq!(sub.volume(1), 125);
    }

    #[test]
    fn rays_segments_lines_and_hailstones() {
        // AoC 2023 Day 24 пример лучей
        let r1 = Ray::from_int([19, 13], [-2, 1]);
        let r2 = Ray::from_int([18, 19], [-1, -1]);
        assert!(linear_intersects(&r1, &r2, true));
        let hit = linear_intersect_point(&r1, &r2, true).unwrap();
        assert!((hit.0 - 14.333333333333334).abs() < 1e-9);
        assert!((hit.1 - 15.333333333333334).abs() < 1e-9);

        // Пересечение в прошлом для луча r3
        let r3 = Ray::from_int([19, 13], [-2, 1]);
        let r4 = Ray::from_int([20, 19], [1, -5]);
        assert!(!linear_intersects(&r3, &r4, true));
        assert!(linear_intersect_point(&r3, &r4, true).is_none());

        // Перпендикуляр, проекция и решётка
        let seg = Segment::from_int([0, 0], [6, 9]);
        assert_eq!(seg.lattice_points(1), vec![(0, 0), (2, 3), (4, 6), (6, 9)]);
        let line = Line::from_points_int([0, 0], [10, 0]);
        let n_line = line.perp_at((3.0, 4.0));
        assert!(perp_2d(&line, &n_line));
        let hit_n = linear_intersect_point(&line, &n_line, true).unwrap();
        assert!((hit_n.0 - 3.0).abs() < 1e-9 && hit_n.1.abs() < 1e-9);
    }

    #[test]
    fn circle_tangents_and_intersections() {
        let c = Ball::from_int([0, 0], 3, "Circle", 1);
        let ts = c.tangents_from((5.0, 0.0));
        assert_eq!(ts.len(), 2);
        for t in &ts {
            assert!((t.0 - 1.8).abs() < 1e-9);
            assert!((t.1.abs() - 2.4).abs() < 1e-9);
            // Радиус к точке касания перпендикулярен лучу из (5, 0)
            let rad = (t.0, t.1);
            let tan = (t.0 - 5.0, t.1);
            assert!(dot2_float(rad, tan).abs() < 1e-9);
        }
        // Точка строго внутри — касательных нет
        assert!(c.tangents_from((1.0, 1.0)).is_empty());
        // Точка на окружности — 1 точка и 1 касательная прямая
        assert_eq!(c.tangents_from((3.0, 0.0)), vec![(3.0, 0.0)]);
        assert_eq!(c.tangent_lines((3.0, 0.0)).len(), 1);

        // Пересечение луча с окружностью
        let ray = Ray::from_int([-10, 0], [1, 0]);
        let hits = linear_circle_intersect(&ray, &c, true);
        assert_eq!(hits.len(), 2);
        assert!((hits[0].0 + 3.0).abs() < 1e-9 && (hits[1].0 - 3.0).abs() < 1e-9);
    }

    #[test]
    fn exact_large_integer_geometry_predicates_and_neg_zero() {
        let big = 10_000_000_000_000_000i64; // 10^16

        // А3: Segment/Ray/Line exact contains_int at 10^16 (off by 1 must be false!)
        let seg = Segment::from_int([0, 0], [big, big]);
        assert!(seg.contains_int([big / 2, big / 2], true));
        assert!(!seg.contains_int([big / 2, big / 2 + 1], true));
        assert!(seg.contains_int([0, 0], true));
        assert!(!seg.contains_int([0, 0], false));

        let seg3 = Segment::from_int([0, 0, 0], [big, big, big]);
        assert!(seg3.contains_int([big / 2, big / 2, big / 2], true));
        assert!(!seg3.contains_int([big / 2, big / 2, big / 2 + 1], true));

        let ray = Ray::from_int([0, 0], [big, big]);
        assert!(ray.contains_int([big, big], true));
        assert!(!ray.contains_int([big, big + 1], true));
        assert!(!ray.contains_int([-1, -1], true));
        assert!(!ray.contains_int([0, 0], false));

        // Large endpoints causing i64 subtraction overflow ([-5e18, 5e18])
        let huge = 5_000_000_000_000_000_000i64;
        let l_tilted = Line::from_points_int([-huge, 0], [huge, 1]);
        let l_horiz = Line::from_points_int([0, 0], [1, 0]);
        assert!(!parallel_2d(&l_tilted, &l_horiz));
        assert!(l_tilted.contains_int([-huge, 0], true));
        assert!(l_tilted.contains_int([huge, 1], true));
        assert!(!l_tilted.contains_int([0, 0], true));

        // Б9: parallel lines shifted by 1 at 10^16 must NOT intersect
        let p1 = Line::from_points_int([0, 0], [big, big]);
        let p2 = Line::from_points_int([0, 1], [big, big + 1]);
        assert!(!linear_intersects(&p1, &p2, true));
        assert!(linear_intersect_point(&p1, &p2, true).is_none());

        // Collinear overlapping vs single-endpoint touch
        let s1 = Segment::from_int([0, 0], [10, 0]);
        let s2 = Segment::from_int([5, 0], [15, 0]);
        assert!(linear_intersects(&s1, &s2, true));
        assert!(linear_intersects(&s1, &s2, false));
        assert!(linear_intersect_point(&s1, &s2, true).is_none());

        let s3 = Segment::from_int([10, 0], [20, 0]);
        assert!(linear_intersects(&s1, &s3, true));
        assert!(!linear_intersects(&s1, &s3, false));
        assert_eq!(linear_intersect_point(&s1, &s3, true), Some((10.0, 0.0)));
        assert_eq!(linear_intersect_point(&s1, &s3, false), None);

        // NEW-B4: Circle/Sphere/Box exact predicates at 10^9
        let g = 1_000_000_000i64;
        let c = Ball::from_int([0, 0], g, "Circle", 1);
        assert!(c.contains_int([g, 0], true));
        assert!(!c.contains_int([g, 0], false));
        assert!(!c.contains_int([g + 1, 0], true));

        let c_far = Ball::from_int([2 * g + 1, 0], g, "Circle", 1);
        assert!(!ball_intersects(&c, &c_far, true));
        assert!(linear_circle_intersect(&Ray::from_int([0, g + 1], [1, 0]), &c, true).is_empty());

        let bx = AABox::new2((g + 1, 0), (g + 10, 0));
        assert!(!ball_box_intersects(&c, &bx, true));
        let bx_touch = AABox::new2((g, 0), (g + 10, 0));
        assert!(ball_box_intersects(&c, &bx_touch, true));
        assert!(!ball_box_intersects(&c, &bx_touch, false));

        // NEW-B8: -0.0 normalization keeps PartialEq consistent with Ord
        let a = Ball::from_float([-0.0, 0.0], 1.0, "Circle", 1);
        let b = Ball::from_float([0.0, -0.0], 1.0, "Circle", 1);
        assert_eq!(a, b);
        assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);

        // Н-06: float perpendicular tolerance must not grow with EPS * length
        let long_seg = Segment::from_float([0.0, 0.0], [2_000_000_000.0, 0.0]);
        assert!(long_seg.contains_arr([1_000_000_000.0, 0.0], true));
        assert!(!long_seg.contains_arr([1_000_000_000.0, 1.0], true));
        let long_ray = Ray::from_float([0.0, 0.0], [2_000_000_000.0, 0.0]);
        assert!(long_ray.contains_arr([1_000_000_000.0, 0.0], true));
        assert!(!long_ray.contains_arr([1_000_000_000.0, 1.0], true));
        let long_line = Line::from_point_dir_float([0.0, 0.0], [2_000_000_000.0, 0.0]);
        assert!(long_line.contains_arr([1_000_000_000.0, 0.0]));
        assert!(!long_line.contains_arr([1_000_000_000.0, 1.0]));

        // #42: linear_box_intersect_points на длинных отрезках, на параллельных рёбрах и с внеперпендикулярной проверкой
        let unit_box = AABox::new2((0, 0), (1, 1));
        let long_cross = Segment::from_float([-1e10, 0.5], [1e10, 0.5]);
        assert!(linear_box_intersects(&long_cross, &unit_box, false));
        assert_eq!(
            linear_box_intersect_points(&long_cross, &unit_box, false),
            vec![(0.0, 0.5), (1.0, 0.5)]
        );
        let box10 = AABox::new2((0, 0), (10, 10));
        let edge_seg = Segment::from_float([-5.0, 0.0], [15.0, 0.0]);
        assert!(!linear_box_intersects(&edge_seg, &box10, false));
        assert!(linear_box_intersect_points(&edge_seg, &box10, false).is_empty());
        assert_eq!(
            linear_box_intersect_points(&edge_seg, &box10, true),
            vec![(0.0, 0.0), (10.0, 0.0)]
        );
        let near_miss = Segment::from_float([0.0, -5e-10], [1e6, -1.0 - 5e-10]);
        assert!(linear_box_intersect_points(&near_miss, &unit_box, true).is_empty());
        // Exact RatBound path
        let exact_cross = Segment::from_int([-5, 5], [15, 5]);
        assert_eq!(
            linear_box_intersect_points(&exact_cross, &box10, false),
            vec![(0.0, 5.0), (10.0, 5.0)]
        );
        let exact_edge = Segment::from_int([-5, 0], [15, 0]);
        assert!(linear_box_intersect_points(&exact_edge, &box10, false).is_empty());

        // #43: линейные допуски для окружностей радиуса 10^9
        let big_c = Ball::from_float([0.0, 0.0], 1e9, "Circle", 1);
        let out_line = Line::from_point_dir_float([0.0, 1e9 + 0.4], [1.0, 0.0]);
        assert!(linear_circle_intersect(&out_line, &big_c, true).is_empty());
        let sec_line = Line::from_point_dir_float([0.0, 1e9 - 0.4], [1.0, 0.0]);
        assert_eq!(linear_circle_intersect(&sec_line, &big_c, true).len(), 2);
        let big_c2 = Ball::from_float([100.0, 0.0], 1e9, "Circle", 1);
        assert_eq!(circle_circle_intersect(&big_c, &big_c2).len(), 2);
        assert!(big_c.tangents_from((1e9 - 0.4, 0.0)).is_empty());
        assert_eq!(big_c.tangent_lines((1e9 + 0.4, 0.0)).len(), 2);

        // #115: linear_intersects и linear_intersect_point на больших координатах не масштабируют перпендикуляр на длину
        let par1 = Line::from_point_dir_float([0.0, 0.0], [1.0, 0.0]);
        let par2 = Line::from_point_dir_float([1e10, 5.0], [1.0, 0.0]);
        assert!(!linear_intersects(&par1, &par2, true));
        assert!(linear_intersect_point(&par1, &par2, true).is_none());
        let long_s = Segment::from_float([0.0, 0.0], [2e9, 0.0]);
        let off_pt = Segment::from_float([1e9, 1.5], [1e9, 1.5]);
        assert!(!linear_intersects(&long_s, &off_pt, true));
        assert!(linear_intersect_point(&long_s, &off_pt, true).is_none());
    }

    #[test]
    fn dot_int_i128_overflow_routes_through_fail_policy() {
        const CHILD_ENV: &str = "AOC_TEST_DOT_OVERFLOW_CHILD";
        if let Ok(mode) = std::env::var(CHILD_ENV) {
            if mode == "2d" {
                let _ = dot2_int((i64::MIN, i64::MIN), (i64::MIN, i64::MIN), 12);
            } else {
                let _ = dot3_int((i64::MIN, i64::MIN, 0), (i64::MIN, i64::MIN, 0), 13);
            }
            std::process::exit(0);
        }
        for (mode, line) in [("2d", "12"), ("3d", "13")] {
            let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
                .args([
                    "--exact",
                    "geom::tests::dot_int_i128_overflow_routes_through_fail_policy",
                ])
                .env(CHILD_ENV, mode)
                .output()
                .expect("spawn child test");
            assert_eq!(output.status.code(), Some(101));
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains(&format!(
                    "строка {line}: dot: результат не помещается в i64"
                )),
                "{stderr}"
            );
        }
    }
}
