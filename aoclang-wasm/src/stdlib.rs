//! Standard library helpers & algorithms for the `aoclang-wasm` evaluator,
//! mirroring `aoclang/src/{rt,seq,comb,grid,algo,sim}.rs`.
// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::rc::Rc;

use aoclang_core::OverflowPolicy;
use aoclang_core::ast::BinOp;
use aoclang_core::types::Type;

use crate::value::{
    EvalError, EvalResult, MAX_CALL_DEPTH, MAX_SINGLE_ALLOC_BYTES, OrdValue, SizedIntKind,
    SizedIntVal, Value,
};

pub const DIR_LEFT: i64 = -1;
pub const DIR_RIGHT: i64 = 1;

// ---------------------------------------------------------------------------
// Arithmetic & runtime primitives
// ---------------------------------------------------------------------------

pub fn idiv(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    let quotient = a
        .checked_div(b)
        .ok_or_else(|| EvalError::runtime(line, "переполнение при делении"))?;
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        Ok(quotient - 1)
    } else {
        Ok(quotient)
    }
}

pub fn imod(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    if b == -1 {
        return Ok(0);
    }
    let remainder = a % b;
    if remainder != 0 && (remainder < 0) != (b < 0) {
        Ok(remainder + b)
    } else {
        Ok(remainder)
    }
}

pub fn div_trunc_i64(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    a.checked_div(b)
        .ok_or_else(|| EvalError::runtime(line, "переполнение при делении"))
}

pub fn rem_trunc_i64(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b == 0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    if b == -1 {
        return Ok(0);
    }
    Ok(a % b)
}

fn signed_bounds(kind: SizedIntKind) -> (i128, i128, u32) {
    match kind {
        SizedIntKind::I8 => (i128::from(i8::MIN), i128::from(i8::MAX), 8),
        SizedIntKind::I16 => (i128::from(i16::MIN), i128::from(i16::MAX), 16),
        SizedIntKind::I32 => (i128::from(i32::MIN), i128::from(i32::MAX), 32),
        SizedIntKind::I128 => (i128::MIN, i128::MAX, 128),
        SizedIntKind::Isize => (isize::MIN as i128, isize::MAX as i128, isize::BITS),
        _ => (i128::MIN, i128::MAX, 128),
    }
}

fn unsigned_bits(kind: SizedIntKind) -> u32 {
    match kind {
        SizedIntKind::U8 => 8,
        SizedIntKind::U16 => 16,
        SizedIntKind::U32 => 32,
        SizedIntKind::U64 => 64,
        SizedIntKind::U128 => 128,
        SizedIntKind::Usize => usize::BITS,
        _ => 128,
    }
}

fn unsigned_max(kind: SizedIntKind) -> u128 {
    match kind {
        SizedIntKind::U8 => u128::from(u8::MAX),
        SizedIntKind::U16 => u128::from(u16::MAX),
        SizedIntKind::U32 => u128::from(u32::MAX),
        SizedIntKind::U64 => u128::from(u64::MAX),
        SizedIntKind::U128 => u128::MAX,
        SizedIntKind::Usize => usize::MAX as u128,
        _ => u128::MAX,
    }
}

pub fn sized_int_neg(a: &SizedIntVal, overflow: OverflowPolicy, line: u32) -> EvalResult<Value> {
    match a {
        SizedIntVal::Signed(kind, v) => {
            let (min, max, _) = signed_bounds(*kind);
            if *v == min {
                return match overflow {
                    OverflowPolicy::Checked => {
                        Err(EvalError::runtime(line, "переполнение при отрицании"))
                    }
                    OverflowPolicy::Saturating => {
                        Ok(Value::sized_int(SizedIntVal::Signed(*kind, max)))
                    }
                    OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(
                        Value::sized_int(SizedIntVal::wrap_signed(*kind, v.wrapping_neg())),
                    ),
                };
            }
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, -*v)))
        }
        SizedIntVal::Unsigned(kind, v) => match overflow {
            OverflowPolicy::Checked if *v != 0 => {
                Err(EvalError::runtime(line, "переполнение при отрицании"))
            }
            OverflowPolicy::Saturating => Ok(Value::sized_int(SizedIntVal::Unsigned(*kind, 0))),
            _ => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                *kind,
                v.wrapping_neg(),
            ))),
        },
    }
}

pub fn sized_int_abs(
    a: &SizedIntVal,
    forbid_implicit_panics: bool,
    line: u32,
) -> EvalResult<Value> {
    match a {
        SizedIntVal::Signed(kind, v) => {
            let (min, _, _) = signed_bounds(*kind);
            if *v == min {
                if forbid_implicit_panics {
                    return Ok(Value::sized_int(SizedIntVal::wrap_signed(
                        *kind,
                        v.wrapping_neg(),
                    )));
                }
                return Err(EvalError::runtime(line, "переполнение при взятии модуля"));
            }
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, v.abs())))
        }
        SizedIntVal::Unsigned(kind, v) => Ok(Value::sized_int(SizedIntVal::Unsigned(*kind, *v))),
    }
}

pub fn sized_int_div_trunc(a: &SizedIntVal, b: &SizedIntVal, line: u32) -> EvalResult<Value> {
    match (a, b) {
        (SizedIntVal::Signed(kind, x), SizedIntVal::Signed(_, y)) => {
            if *y == 0 {
                return Err(EvalError::runtime(line, "деление на ноль"));
            }
            let (min, _, _) = signed_bounds(*kind);
            if *x == min && *y == -1 {
                return Err(EvalError::runtime(line, "переполнение при делении"));
            }
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, *x / *y)))
        }
        (SizedIntVal::Unsigned(kind, x), SizedIntVal::Unsigned(_, y)) => {
            if *y == 0 {
                return Err(EvalError::runtime(line, "деление на ноль"));
            }
            Ok(Value::sized_int(SizedIntVal::wrap_unsigned(*kind, *x / *y)))
        }
        _ => Err(EvalError::runtime(line, "несовместимые типы в делении")),
    }
}

pub fn sized_int_rem_trunc(a: &SizedIntVal, b: &SizedIntVal, line: u32) -> EvalResult<Value> {
    match (a, b) {
        (SizedIntVal::Signed(kind, x), SizedIntVal::Signed(_, y)) => {
            if *y == 0 {
                return Err(EvalError::runtime(line, "деление на ноль"));
            }
            if *y == -1 {
                return Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, 0)));
            }
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, *x % *y)))
        }
        (SizedIntVal::Unsigned(kind, x), SizedIntVal::Unsigned(_, y)) => {
            if *y == 0 {
                return Err(EvalError::runtime(line, "деление на ноль"));
            }
            Ok(Value::sized_int(SizedIntVal::wrap_unsigned(*kind, *x % *y)))
        }
        _ => Err(EvalError::runtime(line, "несовместимые типы в делении")),
    }
}

#[allow(dead_code)]
pub fn sized_int_binop(
    op: BinOp,
    a: &SizedIntVal,
    b: &SizedIntVal,
    line: u32,
) -> EvalResult<Value> {
    sized_int_binop_with_policy(op, a, b, OverflowPolicy::CargoDefault, line)
}

fn checked_signed_op(op: BinOp, kind: SizedIntKind, x: i128, y: i128) -> Option<i128> {
    let (min, max, _) = signed_bounds(kind);
    let res = match op {
        BinOp::Add => x.checked_add(y)?,
        BinOp::Sub => x.checked_sub(y)?,
        BinOp::Mul => x.checked_mul(y)?,
        _ => return None,
    };
    (res >= min && res <= max).then_some(res)
}

fn checked_unsigned_op(op: BinOp, kind: SizedIntKind, x: u128, y: u128) -> Option<u128> {
    let max = unsigned_max(kind);
    let res = match op {
        BinOp::Add => x.checked_add(y)?,
        BinOp::Sub => x.checked_sub(y)?,
        BinOp::Mul => x.checked_mul(y)?,
        _ => return None,
    };
    (res <= max).then_some(res)
}

pub fn sized_int_binop_with_policy(
    op: BinOp,
    a: &SizedIntVal,
    b: &SizedIntVal,
    overflow: OverflowPolicy,
    line: u32,
) -> EvalResult<Value> {
    if matches!(op, BinOp::Shl | BinOp::Shr) {
        let shift = match b {
            _ if overflow == OverflowPolicy::Wrapping => Some(b.to_i128_lossy() as i64),
            SizedIntVal::Signed(_, s) => i64::try_from(*s).ok(),
            SizedIntVal::Unsigned(_, s) => i64::try_from(*s).ok(),
        }
        .ok_or_else(|| EvalError::runtime(line, "сдвиг вне допустимого диапазона"))?;
        return sized_int_shift_by_i64(op, a, shift, overflow, line);
    }
    match (a, b) {
        (SizedIntVal::Signed(kind, x), SizedIntVal::Signed(_, y)) => {
            let (min, max, _) = signed_bounds(*kind);
            let res = match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => match overflow {
                    OverflowPolicy::Checked => checked_signed_op(op, *kind, *x, *y)
                        .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа"))?,
                    OverflowPolicy::Saturating => {
                        let raw = match op {
                            BinOp::Add => x.saturating_add(*y),
                            BinOp::Sub => x.saturating_sub(*y),
                            BinOp::Mul => x.saturating_mul(*y),
                            _ => unreachable!(),
                        };
                        raw.clamp(min, max)
                    }
                    OverflowPolicy::CargoDefault | OverflowPolicy::Wrapping => match op {
                        BinOp::Add => x.wrapping_add(*y),
                        BinOp::Sub => x.wrapping_sub(*y),
                        BinOp::Mul => x.wrapping_mul(*y),
                        _ => unreachable!(),
                    },
                },
                BinOp::Div => {
                    if *y == 0 {
                        return Err(EvalError::runtime(line, "деление на ноль"));
                    }
                    if *x == min && *y == -1 {
                        return Err(EvalError::runtime(line, "переполнение при делении"));
                    }
                    let q = *x / *y;
                    let r = *x % *y;
                    if r != 0 && (r < 0) != (*y < 0) {
                        q - 1
                    } else {
                        q
                    }
                }
                BinOp::Mod => {
                    if *y == 0 {
                        return Err(EvalError::runtime(line, "деление на ноль"));
                    }
                    if *y == -1 {
                        0
                    } else {
                        let r = *x % *y;
                        if r != 0 && (r < 0) != (*y < 0) {
                            r + *y
                        } else {
                            r
                        }
                    }
                }
                BinOp::Pow => {
                    if *y < 0 {
                        return Err(EvalError::runtime(line, "отрицательная степень"));
                    }
                    let exp = u32::try_from(*y).map_err(|_| {
                        EvalError::runtime(line, "переполнение при возведении в степень")
                    })?;
                    match overflow {
                        OverflowPolicy::Checked => {
                            let pow_val = x.checked_pow(exp).ok_or_else(|| {
                                EvalError::runtime(line, "переполнение при возведении в степень")
                            })?;
                            if pow_val < min || pow_val > max {
                                return Err(EvalError::runtime(
                                    line,
                                    "переполнение при возведении в степень",
                                ));
                            }
                            pow_val
                        }
                        OverflowPolicy::Saturating => {
                            if exp == 0 {
                                1
                            } else if *x == 0 {
                                0
                            } else if *x == 1 {
                                1
                            } else if *x == -1 {
                                if exp.is_multiple_of(2) { 1 } else { -1 }
                            } else {
                                match x.checked_pow(exp) {
                                    Some(pow_val) => pow_val.clamp(min, max),
                                    None => {
                                        if *x < 0 && !exp.is_multiple_of(2) {
                                            min
                                        } else {
                                            max
                                        }
                                    }
                                }
                            }
                        }
                        OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => {
                            (*x).wrapping_pow(exp)
                        }
                    }
                }
                BinOp::Intersect => *x & *y,
                BinOp::Union => *x | *y,
                BinOp::SymDiff => *x ^ *y,
                _ => {
                    return Err(EvalError::runtime(line, "недопустимая бинарная операция"));
                }
            };
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, res)))
        }
        (SizedIntVal::Unsigned(kind, x), SizedIntVal::Unsigned(_, y)) => {
            let max = unsigned_max(*kind);
            let res = match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => match overflow {
                    OverflowPolicy::Checked => checked_unsigned_op(op, *kind, *x, *y)
                        .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа"))?,
                    OverflowPolicy::Saturating => {
                        let raw = match op {
                            BinOp::Add => x.saturating_add(*y),
                            BinOp::Sub => x.saturating_sub(*y),
                            BinOp::Mul => x.saturating_mul(*y),
                            _ => unreachable!(),
                        };
                        raw.min(max)
                    }
                    OverflowPolicy::CargoDefault | OverflowPolicy::Wrapping => match op {
                        BinOp::Add => x.wrapping_add(*y),
                        BinOp::Sub => x.wrapping_sub(*y),
                        BinOp::Mul => x.wrapping_mul(*y),
                        _ => unreachable!(),
                    },
                },
                BinOp::Div => {
                    if *y == 0 {
                        return Err(EvalError::runtime(line, "деление на ноль"));
                    }
                    *x / *y
                }
                BinOp::Mod => {
                    if *y == 0 {
                        return Err(EvalError::runtime(line, "деление на ноль"));
                    }
                    *x % *y
                }
                BinOp::Pow => {
                    let exp = u32::try_from(*y).map_err(|_| {
                        EvalError::runtime(line, "переполнение при возведении в степень")
                    })?;
                    match overflow {
                        OverflowPolicy::Checked => {
                            let pow_val = x.checked_pow(exp).ok_or_else(|| {
                                EvalError::runtime(line, "переполнение при возведении в степень")
                            })?;
                            if pow_val > max {
                                return Err(EvalError::runtime(
                                    line,
                                    "переполнение при возведении в степень",
                                ));
                            }
                            pow_val
                        }
                        OverflowPolicy::Saturating => {
                            if exp == 0 {
                                1
                            } else if *x == 0 {
                                0
                            } else if *x == 1 {
                                1
                            } else {
                                x.checked_pow(exp).map_or(max, |pow_val| pow_val.min(max))
                            }
                        }
                        OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => {
                            x.wrapping_pow(exp)
                        }
                    }
                }
                BinOp::Intersect => *x & *y,
                BinOp::Union => *x | *y,
                BinOp::SymDiff => *x ^ *y,
                _ => {
                    return Err(EvalError::runtime(line, "недопустимая бинарная операция"));
                }
            };
            Ok(Value::sized_int(SizedIntVal::wrap_unsigned(*kind, res)))
        }
        _ => Err(EvalError::runtime(line, "несовместимые типы в операции")),
    }
}

pub fn sized_int_shift_by_i64(
    op: BinOp,
    a: &SizedIntVal,
    shift: i64,
    overflow: OverflowPolicy,
    line: u32,
) -> EvalResult<Value> {
    let count = |bits: u32| {
        if overflow == OverflowPolicy::Wrapping {
            Ok((shift as u32) % bits)
        } else {
            u32::try_from(shift)
                .ok()
                .filter(|n| *n < bits)
                .ok_or_else(|| EvalError::runtime(line, "сдвиг вне допустимого диапазона"))
        }
    };
    match a {
        SizedIntVal::Signed(kind, x) => {
            let (_, _, bits) = signed_bounds(*kind);
            let shift = count(bits)?;
            let res = match op {
                BinOp::Shl => x.wrapping_shl(shift),
                BinOp::Shr => x.wrapping_shr(shift),
                _ => return Err(EvalError::runtime(line, "недопустимая бинарная операция")),
            };
            Ok(Value::sized_int(SizedIntVal::wrap_signed(*kind, res)))
        }
        SizedIntVal::Unsigned(kind, x) => {
            let bits = unsigned_bits(*kind);
            let shift = count(bits)?;
            let res = match op {
                BinOp::Shl => x.wrapping_shl(shift),
                BinOp::Shr => x.wrapping_shr(shift),
                _ => return Err(EvalError::runtime(line, "недопустимая бинарная операция")),
            };
            Ok(Value::sized_int(SizedIntVal::wrap_unsigned(*kind, res)))
        }
    }
}

pub fn sized_int_method(
    name: &str,
    a: &SizedIntVal,
    b: &SizedIntVal,
    line: u32,
) -> EvalResult<Value> {
    match (a, b) {
        (SizedIntVal::Signed(kind, x), SizedIntVal::Signed(_, y)) => {
            let (min, max, _) = signed_bounds(*kind);
            match name {
                "wrapping_add" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.wrapping_add(*y),
                ))),
                "wrapping_sub" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.wrapping_sub(*y),
                ))),
                "wrapping_mul" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.wrapping_mul(*y),
                ))),
                "saturating_add" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.saturating_add(*y).clamp(min, max),
                ))),
                "saturating_sub" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.saturating_sub(*y).clamp(min, max),
                ))),
                "saturating_mul" => Ok(Value::sized_int(SizedIntVal::wrap_signed(
                    *kind,
                    x.saturating_mul(*y).clamp(min, max),
                ))),
                "checked_add" => Ok(checked_signed_op(BinOp::Add, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Signed(*kind, v))
                    })),
                "checked_sub" => Ok(checked_signed_op(BinOp::Sub, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Signed(*kind, v))
                    })),
                "checked_mul" => Ok(checked_signed_op(BinOp::Mul, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Signed(*kind, v))
                    })),
                "checked_div" => {
                    if *y == 0 || (*x == min && *y == -1) {
                        Ok(Value::Null)
                    } else {
                        Ok(Value::sized_int(SizedIntVal::Signed(*kind, *x / *y)))
                    }
                }
                "checked_rem" => {
                    if *y == 0 || (*x == min && *y == -1) {
                        Ok(Value::Null)
                    } else {
                        Ok(Value::sized_int(SizedIntVal::Signed(*kind, *x % *y)))
                    }
                }
                _ => Err(EvalError::runtime(
                    line,
                    format!("неизвестный метод «{name}»"),
                )),
            }
        }
        (SizedIntVal::Unsigned(kind, x), SizedIntVal::Unsigned(_, y)) => {
            let max = unsigned_max(*kind);
            match name {
                "wrapping_add" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.wrapping_add(*y),
                ))),
                "wrapping_sub" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.wrapping_sub(*y),
                ))),
                "wrapping_mul" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.wrapping_mul(*y),
                ))),
                "saturating_add" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.saturating_add(*y).min(max),
                ))),
                "saturating_sub" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.saturating_sub(*y).min(max),
                ))),
                "saturating_mul" => Ok(Value::sized_int(SizedIntVal::wrap_unsigned(
                    *kind,
                    x.saturating_mul(*y).min(max),
                ))),
                "checked_add" => Ok(checked_unsigned_op(BinOp::Add, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Unsigned(*kind, v))
                    })),
                "checked_sub" => Ok(checked_unsigned_op(BinOp::Sub, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Unsigned(*kind, v))
                    })),
                "checked_mul" => Ok(checked_unsigned_op(BinOp::Mul, *kind, *x, *y)
                    .map_or(Value::Null, |v| {
                        Value::sized_int(SizedIntVal::Unsigned(*kind, v))
                    })),
                "checked_div" => Ok(x.checked_div(*y).map_or(Value::Null, |v| {
                    Value::sized_int(SizedIntVal::Unsigned(*kind, v))
                })),
                "checked_rem" => Ok(x.checked_rem(*y).map_or(Value::Null, |v| {
                    Value::sized_int(SizedIntVal::Unsigned(*kind, v))
                })),
                _ => Err(EvalError::runtime(
                    line,
                    format!("неизвестный метод «{name}»"),
                )),
            }
        }
        _ => Err(EvalError::runtime(line, "несовместимые типы в операции")),
    }
}

pub fn int64_method(name: &str, a: i64, b: i64, line: u32) -> EvalResult<Value> {
    match name {
        "wrapping_add" => Ok(Value::Int(a.wrapping_add(b))),
        "wrapping_sub" => Ok(Value::Int(a.wrapping_sub(b))),
        "wrapping_mul" => Ok(Value::Int(a.wrapping_mul(b))),
        "saturating_add" => Ok(Value::Int(a.saturating_add(b))),
        "saturating_sub" => Ok(Value::Int(a.saturating_sub(b))),
        "saturating_mul" => Ok(Value::Int(a.saturating_mul(b))),
        "checked_add" => Ok(a.checked_add(b).map_or(Value::Null, Value::Int)),
        "checked_sub" => Ok(a.checked_sub(b).map_or(Value::Null, Value::Int)),
        "checked_mul" => Ok(a.checked_mul(b).map_or(Value::Null, Value::Int)),
        "checked_div" => Ok(a.checked_div(b).map_or(Value::Null, Value::Int)),
        "checked_rem" => Ok(a.checked_rem(b).map_or(Value::Null, Value::Int)),
        _ => Err(EvalError::runtime(
            line,
            format!("неизвестный метод «{name}»"),
        )),
    }
}

pub fn fdiv(a: f64, b: f64, line: u32) -> EvalResult<f64> {
    if b == 0.0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    Ok(a / b)
}

pub fn fmod(a: f64, b: f64, line: u32) -> EvalResult<f64> {
    if b == 0.0 {
        return Err(EvalError::runtime(line, "деление на ноль"));
    }
    let mut r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r += b;
        if r == b {
            r = 0.0;
        }
    }
    Ok(r)
}

pub fn ipow(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if b >= 0 {
        return match a {
            1 => Ok(1),
            0 => Ok(if b == 0 { 1 } else { 0 }),
            -1 => Ok(if b % 2 == 0 { 1 } else { -1 }),
            _ => {
                let exp = u32::try_from(b).map_err(|_| {
                    EvalError::runtime(line, "переполнение при возведении в степень")
                })?;
                a.checked_pow(exp).ok_or_else(|| {
                    EvalError::runtime(line, "переполнение при возведении в степень")
                })
            }
        };
    }
    match a {
        1 => Ok(1),
        -1 if b % 2 == 0 => Ok(1),
        -1 => Ok(-1),
        _ => Err(EvalError::runtime(
            line,
            "целое число нельзя возвести в отрицательную степень",
        )),
    }
}

pub fn ishl(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if !(0..64).contains(&b) {
        return Err(EvalError::runtime(
            line,
            format!("сдвиг влево на {b}: допустимо от 0 до 63"),
        ));
    }
    Ok(a.wrapping_shl(b as u32))
}

pub fn ishr(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    if !(0..64).contains(&b) {
        return Err(EvalError::runtime(
            line,
            format!("сдвиг вправо на {b}: допустимо от 0 до 63"),
        ));
    }
    Ok(a.wrapping_shr(b as u32))
}

pub fn int_abs(value: i64, forbid_implicit_panics: bool, line: u32) -> EvalResult<i64> {
    if forbid_implicit_panics {
        return Ok(value.wrapping_abs());
    }
    value
        .checked_abs()
        .ok_or_else(|| EvalError::runtime(line, "abs: результат не помещается в целое число"))
}

pub fn rounded_int(value: f64, line: u32) -> EvalResult<i64> {
    if !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&value) {
        return Err(EvalError::runtime(
            line,
            "результат округления не помещается в целое число",
        ));
    }
    Ok(value as i64)
}

pub fn sign_float(x: f64) -> i64 {
    i64::from(x > 0.0) - i64::from(x < 0.0)
}

pub fn bytes_at(len: usize, index: i64, line: u32) -> EvalResult<usize> {
    let pos = usize::try_from(index)
        .map_err(|_| EvalError::runtime(line, format!("индекс {index} вне буфера длины {len}")))?;
    if pos >= len {
        return Err(EvalError::runtime(
            line,
            format!("индекс {index} вне буфера длины {len}"),
        ));
    }
    Ok(pos)
}

pub fn usize_at(len: usize, index: i64, line: u32) -> EvalResult<usize> {
    let len128 = len as i128;
    let pos = if index < 0 {
        len128 + i128::from(index)
    } else {
        i128::from(index)
    };
    if pos < 0 || pos >= len128 {
        return Err(EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {len}"),
        ));
    }
    usize::try_from(pos)
        .map_err(|_| EvalError::runtime(line, format!("индекс {index} вне диапазона")))
}

pub fn insert_pos(len: usize, index: i64, line: u32) -> EvalResult<usize> {
    let len128 = len as i128;
    let pos = if index < 0 {
        len128 + i128::from(index)
    } else {
        i128::from(index)
    };
    if pos < 0 || pos > len128 {
        return Err(EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {len}"),
        ));
    }
    usize::try_from(pos)
        .map_err(|_| EvalError::runtime(line, format!("индекс {index} вне диапазона")))
}

pub fn slice_range(len: usize, start: Option<i64>, stop: Option<i64>) -> std::ops::Range<usize> {
    let len128 = len as i128;
    let clamp = |v: i64| {
        let v = i128::from(v);
        let v = if v < 0 { len128 + v } else { v };
        usize::try_from(v.clamp(0, len128)).expect("ограниченная граница среза помещается в usize")
    };
    let a = start.map_or(0, clamp);
    let b = stop.map_or(len, clamp);
    a.min(b)..b
}

pub fn stepped_slice_bounds(
    len: usize,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> EvalResult<(i128, i128, usize)> {
    if step == 0 {
        return Err(EvalError::runtime(
            line,
            "срез: шаг не может быть равен нулю",
        ));
    }
    let len128 = len as i128;
    let stride = i128::from(step);
    if stride > 0 {
        let s = match start {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(0, len128)
            }
            None => 0,
        };
        let e = match stop {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(0, len128)
            }
            None => len128,
        };
        let count = if s < e {
            usize::try_from(((e - s - 1) / stride) + 1)
                .expect("длина пошагового среза помещается в usize")
        } else {
            0
        };
        Ok((s, stride, count))
    } else {
        let s = match start {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(-1, len128 - 1)
            }
            None => len128 - 1,
        };
        let e = match stop {
            Some(v) => {
                let mut x = i128::from(v);
                if x < 0 {
                    x += len128;
                }
                x.clamp(-1, len128 - 1)
            }
            None => -1,
        };
        let count = if s > e {
            usize::try_from(((s - e - 1) / (-stride)) + 1)
                .expect("длина пошагового среза помещается в usize")
        } else {
            0
        };
        Ok((s, stride, count))
    }
}

pub fn char_at(text: &str, index: i64, line: u32) -> EvalResult<char> {
    let found = if index < 0 {
        usize::try_from(index.unsigned_abs() - 1)
            .ok()
            .and_then(|i| text.chars().rev().nth(i))
    } else {
        usize::try_from(index)
            .ok()
            .and_then(|i| text.chars().nth(i))
    };
    found.ok_or_else(|| {
        EvalError::runtime(
            line,
            format!("индекс {index} вне списка длины {}", text.chars().count()),
        )
    })
}

pub fn find_str(text: &str, part: &str) -> i64 {
    text.find(part)
        .map(|at| text[..at].chars().count() as i64)
        .unwrap_or(-1)
}

pub fn code_str(text: &str, line: u32) -> EvalResult<i64> {
    match text.chars().next() {
        Some(c) => Ok(c as u32 as i64),
        None => Err(EvalError::runtime(line, "у пустой строки нет символа")),
    }
}

pub fn chr(code: i64, line: u32) -> EvalResult<char> {
    u32::try_from(code)
        .ok()
        .and_then(char::from_u32)
        .ok_or_else(|| EvalError::runtime(line, format!("число {code} не код символа")))
}

pub fn parse_int(text: &str, line: u32) -> EvalResult<i64> {
    let trimmed = text.trim();
    trimmed.parse::<i64>().map_err(|err| {
        use std::num::IntErrorKind;
        match err.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => {
                EvalError::runtime(line, format!("число не помещается в 64 бита: {trimmed}"))
            }
            _ => EvalError::runtime(line, format!("«{text}» не целое число")),
        }
    })
}

pub fn parse_float(text: &str, line: u32) -> EvalResult<f64> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| EvalError::runtime(line, format!("«{text}» не число")))
}

pub fn nums(
    text: &str,
    line: u32,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<i64>> {
    const MIN_MAG: u64 = i64::MIN.unsigned_abs();
    const MAX_MAG: u64 = i64::MAX as u64;
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    let mut reserved_cap = 0usize;
    while index < bytes.len() {
        if bytes[index].is_ascii_digit() {
            let mut end = index + 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            let negative = index > 0
                && bytes[index - 1] == b'-'
                && text[..index - 1]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric());
            let digits = &text[index..end];
            let value = match digits.parse::<u64>() {
                Ok(mag) if negative && mag == MIN_MAG => i64::MIN,
                Ok(mag) if negative && mag <= MAX_MAG => -(mag as i64),
                Ok(mag) if !negative && mag <= MAX_MAG => mag as i64,
                _ => {
                    return Err(EvalError::runtime(
                        line,
                        format!("число не помещается в 64 бита: {digits}"),
                    ));
                }
            };
            if out.len() >= reserved_cap {
                let next_cap = reserved_cap.max(8).saturating_mul(2);
                let delta = next_cap - reserved_cap;
                reserve(
                    delta.saturating_mul(std::mem::size_of::<i64>()),
                    "nums",
                    line,
                )?;
                reserved_cap = next_cap;
            }
            out.push(value);
            index = end;
        } else {
            index += 1;
        }
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn blocks(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.to_string());
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

pub fn in_range(x: i64, start: i64, stop: i64, inclusive: bool) -> bool {
    if inclusive {
        x >= start && x <= stop
    } else {
        x >= start && x < stop
    }
}

// ---------------------------------------------------------------------------
// Deduplicated rotation helpers (shared across all 5 builtin/method forms)
// ---------------------------------------------------------------------------

fn check_rotate_dir(dir: i64, name: &str, line: u32) -> EvalResult<()> {
    if dir == DIR_LEFT || dir == DIR_RIGHT {
        Ok(())
    } else {
        Err(EvalError::runtime(
            line,
            format!(
                "{name}: направление dir должно быть LEFT/FORWARD (-1) или RIGHT/BACK (1), получено {dir}"
            ),
        ))
    }
}

pub fn rotate_left_amount(
    len: usize,
    k: i64,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<usize> {
    check_rotate_dir(dir, name, line)?;
    if len == 0 {
        return Ok(0);
    }
    let shift = if dir == DIR_LEFT {
        k as i128
    } else {
        -(k as i128)
    };
    usize::try_from(shift.rem_euclid(len as i128))
        .map_err(|_| EvalError::runtime(line, format!("{name}: индекс вне диапазона")))
}

pub fn find_rotate_to_val(
    xs: &[Value],
    target: &Value,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<Option<(usize, i64)>> {
    check_rotate_dir(dir, name, line)?;
    if xs.is_empty() {
        return Ok(None);
    }
    let n = xs.len();
    for steps in 1..=n {
        let idx = if dir == DIR_LEFT {
            steps % n
        } else {
            n - steps
        };
        if xs[idx].aoc_eq(target) {
            return Ok(Some((idx, steps as i64)));
        }
    }
    Ok(None)
}

pub fn find_rotate_to_char(
    chars: &[char],
    target: char,
    dir: i64,
    name: &str,
    line: u32,
) -> EvalResult<Option<(usize, i64)>> {
    check_rotate_dir(dir, name, line)?;
    if chars.is_empty() {
        return Ok(None);
    }
    let n = chars.len();
    for steps in 1..=n {
        let idx = if dir == DIR_LEFT {
            steps % n
        } else {
            n - steps
        };
        if chars[idx] == target {
            return Ok(Some((idx, steps as i64)));
        }
    }
    Ok(None)
}

pub fn rotate_val(val: Value, k: i64, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => {
            let shift = rotate_left_amount(rc.len(), k, dir, "rotate", line)?;
            let mut xs = Rc::unwrap_or_clone(rc);
            xs.rotate_left(shift);
            Ok(Value::list(xs).fork_if_shared())
        }
        Value::Str(s) => {
            let mut chars: Vec<char> = s.chars().collect();
            let shift = rotate_left_amount(chars.len(), k, dir, "rotate", line)?;
            chars.rotate_left(shift);
            Ok(Value::str(chars.into_iter().collect::<String>()))
        }
        _ => Err(EvalError::runtime(line, "rotate требует список или строку")),
    }
}

pub fn rotate_to_val(val: Value, target: &Value, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => match find_rotate_to_val(&rc, target, dir, "rotate_to", line)? {
            Some((idx, steps)) => {
                let mut xs = Rc::unwrap_or_clone(rc);
                xs.rotate_left(idx);
                Ok(Value::tuple(vec![
                    Value::list(xs).fork_if_shared(),
                    Value::Int(steps),
                ]))
            }
            None => Ok(Value::tuple(vec![Value::list(Vec::new()), Value::Int(0)])),
        },
        Value::Str(s) => {
            let ch = target.as_char(line)?;
            let mut chars: Vec<char> = s.chars().collect();
            match find_rotate_to_char(&chars, ch, dir, "rotate_to", line)? {
                Some((idx, steps)) => {
                    chars.rotate_left(idx);
                    Ok(Value::tuple(vec![
                        Value::str(chars.into_iter().collect::<String>()),
                        Value::Int(steps),
                    ]))
                }
                None => Ok(Value::tuple(vec![Value::str(String::new()), Value::Int(0)])),
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate_to требует список или строку",
        )),
    }
}

pub fn rotate_val_in_place(val: &mut Value, k: i64, dir: i64, line: u32) -> EvalResult<Value> {
    match val {
        Value::List(rc) => {
            let shift = rotate_left_amount(rc.len(), k, dir, "rotate!", line)?;
            let was_shared = Rc::strong_count(rc) > 1;
            if shift != 0 || was_shared {
                let list = Rc::make_mut(rc);
                if shift != 0 {
                    list.rotate_left(shift);
                }
                if was_shared {
                    for elem in list.iter_mut() {
                        *elem = std::mem::replace(elem, Value::Unit).fork_if_shared();
                    }
                }
            }
            Ok(Value::Unit)
        }
        Value::Str(rc) => {
            let mut chars: Vec<char> = rc.chars().collect();
            let shift = rotate_left_amount(chars.len(), k, dir, "rotate!", line)?;
            chars.rotate_left(shift);
            *Rc::make_mut(rc) = chars.into_iter().collect();
            Ok(Value::Unit)
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate! требует список или строку",
        )),
    }
}

pub fn rotate_to_val_in_place(
    val: &mut Value,
    target: &Value,
    dir: i64,
    line: u32,
) -> EvalResult<Value> {
    match val {
        Value::List(rc) => match find_rotate_to_val(rc, target, dir, "rotate_to!", line)? {
            Some((idx, steps)) => {
                let was_shared = Rc::strong_count(rc) > 1;
                if idx != 0 || was_shared {
                    let list = Rc::make_mut(rc);
                    if idx != 0 {
                        list.rotate_left(idx);
                    }
                    if was_shared {
                        for elem in list.iter_mut() {
                            *elem = std::mem::replace(elem, Value::Unit).fork_if_shared();
                        }
                    }
                }
                Ok(Value::Int(steps))
            }
            None => {
                if !rc.is_empty() {
                    Rc::make_mut(rc).clear();
                }
                Ok(Value::Int(0))
            }
        },
        Value::Str(rc) => {
            let ch = target.as_char(line)?;
            let mut chars: Vec<char> = rc.chars().collect();
            match find_rotate_to_char(&chars, ch, dir, "rotate_to!", line)? {
                Some((idx, steps)) => {
                    chars.rotate_left(idx);
                    *Rc::make_mut(rc) = chars.into_iter().collect();
                    Ok(Value::Int(steps))
                }
                None => {
                    if !rc.is_empty() {
                        Rc::make_mut(rc).clear();
                    }
                    Ok(Value::Int(0))
                }
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "rotate_to! требует список или строку",
        )),
    }
}

// ---------------------------------------------------------------------------
// Set / list algebra
// ---------------------------------------------------------------------------

pub fn list_exclude(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if !in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_intersect(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_unique(xs: &[Value]) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in xs {
        if seen.insert(OrdValue(x.clone())) {
            out.push(x.clone());
        }
    }
    out
}

pub fn list_symdiff(a: &[Value], b: &[Value]) -> Vec<Value> {
    let in_a: BTreeSet<OrdValue> = a.iter().cloned().map(OrdValue).collect();
    let in_b: BTreeSet<OrdValue> = b.iter().cloned().map(OrdValue).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for x in a {
        let k = OrdValue(x.clone());
        if !in_b.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    for x in b {
        let k = OrdValue(x.clone());
        if !in_a.contains(&k) && seen.insert(k) {
            out.push(x.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Sequence helpers
// ---------------------------------------------------------------------------

pub fn most_or_least_common_list(
    xs: &[Value],
    limit: Option<i64>,
    descending: bool,
    name: &str,
    line: u32,
) -> EvalResult<Vec<Value>> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: число элементов не может быть отрицательным: {n}"),
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut positions: BTreeMap<OrdValue, usize> = BTreeMap::new();
    let mut entries: Vec<(Value, i64)> = Vec::new();
    for x in xs {
        let key = OrdValue(x.clone());
        if let Some(&idx) = positions.get(&key) {
            entries[idx].1 += 1;
        } else {
            let idx = entries.len();
            positions.insert(key, idx);
            entries.push((x.clone(), 1));
        }
    }
    if descending {
        entries.sort_by_key(|e| Reverse(e.1));
    } else {
        entries.sort_by_key(|e| e.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries
        .into_iter()
        .map(|(v, c)| Value::tuple(vec![v, Value::Int(c)]))
        .collect())
}

pub fn most_or_least_common_dict(
    map: &BTreeMap<OrdValue, Value>,
    limit: Option<i64>,
    descending: bool,
    name: &str,
    line: u32,
) -> EvalResult<Vec<Value>> {
    if let Some(n) = limit {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("{name}: число элементов не может быть отрицательным: {n}"),
            ));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
    }
    let mut entries: Vec<(Value, i64)> = Vec::with_capacity(map.len());
    for (k, v) in map {
        entries.push((k.0.clone(), v.as_int(line)?));
    }
    if descending {
        entries.sort_by_key(|e| Reverse(e.1));
    } else {
        entries.sort_by_key(|e| e.1);
    }
    if let Some(n) = limit {
        let cap = usize::try_from(n).unwrap_or(usize::MAX);
        entries.truncate(cap);
    }
    Ok(entries
        .into_iter()
        .map(|(k, v)| Value::tuple(vec![k, Value::Int(v)]))
        .collect())
}

// ---------------------------------------------------------------------------
// Combinatorics (with step-limit, call-depth, and allocation charging)
// ---------------------------------------------------------------------------

fn binom_u128_bounded(n: u128, k: u128) -> Option<u128> {
    if k > n {
        return Some(0);
    }
    let k_eff = k.min(n - k);
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = n - i + 1;
        let g = gcd_u128(res, i);
        res = (res / g).checked_mul(num / (i / g))?;
        if res > usize::MAX as u128 {
            return None;
        }
    }
    Some(res)
}

fn comb_output_bytes_u128(count: Option<u128>, k: u128, extra_bytes: u128) -> usize {
    let total = count.and_then(|c| {
        let cells = c.checked_mul(k.checked_add(1)?)?;
        let elem_bytes = cells.checked_mul(size_of::<Value>() as u128)?;
        elem_bytes.checked_add(extra_bytes)
    });
    total
        .and_then(|b| usize::try_from(b).ok())
        .unwrap_or(usize::MAX)
}

fn binom_bounded(n: usize, k: usize) -> Option<usize> {
    if k > n {
        return Some(0);
    }
    let k_eff = k.min(n - k);
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = (n - i + 1) as u128;
        let den = i as u128;
        let g = gcd_u128(res, den);
        res = (res / g).checked_mul(num / (den / g))?;
        if res > usize::MAX as u128 {
            return None;
        }
    }
    usize::try_from(res).ok()
}

fn comb_output_bytes(count: Option<usize>, k: usize) -> usize {
    count
        .and_then(|c| c.checked_mul(k.saturating_add(1)))
        .and_then(|cells| cells.checked_mul(size_of::<Value>()))
        .unwrap_or(usize::MAX)
}

pub fn permutations(
    xs: &[Value],
    k: Option<i64>,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let k_usize = match k {
        None => xs.len(),
        Some(kv) => {
            if kv < 0 {
                return Err(EvalError::runtime(
                    line,
                    format!("permutations: отрицательная длина {kv}"),
                ));
            }
            let Ok(ku) = usize::try_from(kv) else {
                return Ok(Vec::new());
            };
            if ku > xs.len() {
                return Ok(Vec::new());
            }
            ku
        }
    };
    if k_usize == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if k_usize > MAX_CALL_DEPTH as usize {
        return Err(EvalError::runtime(
            line,
            format!("permutations: превышена максимальная глубина ({MAX_CALL_DEPTH})"),
        ));
    }
    let mut perm_count: Option<usize> = Some(1);
    for i in 0..k_usize {
        perm_count = perm_count.and_then(|c| c.checked_mul(xs.len() - i));
        if perm_count.is_none_or(|c| c > MAX_SINGLE_ALLOC_BYTES / size_of::<Value>()) {
            perm_count = None;
            break;
        }
    }
    reserve(comb_output_bytes(perm_count, k_usize), "permutations", line)?;

    let mut out = Vec::with_capacity(perm_count.unwrap_or(0));
    let mut used = vec![false; xs.len()];
    let mut current = Vec::with_capacity(k_usize);
    fn go(
        xs: &[Value],
        k: usize,
        used: &mut [bool],
        current: &mut Vec<Value>,
        out: &mut Vec<Value>,
        tick: &mut impl FnMut() -> EvalResult<()>,
    ) -> EvalResult<()> {
        if current.len() == k {
            tick()?;
            out.push(Value::list(current.clone()));
            return Ok(());
        }
        for i in 0..xs.len() {
            if !used[i] {
                used[i] = true;
                current.push(xs[i].clone());
                go(xs, k, used, current, out, tick)?;
                current.pop();
                used[i] = false;
            }
        }
        Ok(())
    }
    go(xs, k_usize, &mut used, &mut current, &mut out, tick)?;
    Ok(out)
}

fn push_combinations(
    xs: &[Value],
    k: usize,
    out: &mut Vec<Value>,
    tick: &mut impl FnMut() -> EvalResult<()>,
) -> EvalResult<()> {
    let n = xs.len();
    if k > n {
        return Ok(());
    }
    if k == 0 {
        tick()?;
        out.push(Value::list(Vec::new()));
        return Ok(());
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        tick()?;
        out.push(Value::list(idx.iter().map(|&i| xs[i].clone()).collect()));
        let mut pos = k;
        while pos > 0 && idx[pos - 1] == n - k + pos - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        idx[pos - 1] += 1;
        for j in pos..k {
            idx[j] = idx[j - 1] + 1;
        }
    }
    Ok(())
}

pub fn combinations(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("combinations: отрицательная длина {k}"),
        ));
    }
    let Ok(ku) = usize::try_from(k) else {
        return Ok(Vec::new());
    };
    if ku > xs.len() {
        return Ok(Vec::new());
    }
    let count = binom_bounded(xs.len(), ku);
    reserve(comb_output_bytes(count, ku), "combinations", line)?;
    let mut out = Vec::with_capacity(count.unwrap_or(0));
    push_combinations(xs, ku, &mut out, tick)?;
    Ok(out)
}

pub fn comb_rep(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("comb_rep: отрицательная длина {k}"),
        ));
    }
    if k == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k_u = k as u128;
    let n = xs.len();
    let count = if n == 1 {
        Some(1u128)
    } else {
        (n as u128)
            .checked_add(k_u)
            .and_then(|s| s.checked_sub(1))
            .and_then(|top| binom_u128_bounded(top, k_u))
    };
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let total_bytes = comb_output_bytes_u128(count, k_u, idx_bytes);
    reserve(total_bytes, "comb_rep", line)?;
    let ku = usize::try_from(k_u)
        .map_err(|_| EvalError::runtime(line, "comb_rep: превышен лимит памяти (1 ГиБ)"))?;
    let cap = count.and_then(|c| usize::try_from(c).ok()).unwrap_or(0);

    let mut out = Vec::with_capacity(cap);
    let mut idx = vec![0usize; ku];
    loop {
        tick()?;
        out.push(Value::list(
            idx.iter()
                .map(|&i| xs[i].clone().fork_if_shared())
                .collect(),
        ));
        let mut pos = ku;
        while pos > 0 && idx[pos - 1] == n - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        let next = idx[pos - 1] + 1;
        for slot in &mut idx[(pos - 1)..ku] {
            *slot = next;
        }
    }
    Ok(out)
}

pub fn choices(
    xs: &[Value],
    k: i64,
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    if k < 0 {
        return Err(EvalError::runtime(
            line,
            format!("choices: отрицательная длина {k}"),
        ));
    }
    if k == 0 {
        return Ok(vec![Value::list(Vec::new())]);
    }
    if xs.is_empty() {
        return Ok(Vec::new());
    }
    let k_u = k as u128;
    let n = xs.len();
    let count = if n == 1 {
        Some(1u128)
    } else {
        u32::try_from(k_u)
            .ok()
            .and_then(|exp| (n as u128).checked_pow(exp))
    };
    let idx_bytes = k_u.saturating_mul(size_of::<usize>() as u128);
    let total_bytes = comb_output_bytes_u128(count, k_u, idx_bytes);
    reserve(total_bytes, "choices", line)?;
    let ku = usize::try_from(k_u)
        .map_err(|_| EvalError::runtime(line, "choices: превышен лимит памяти (1 ГиБ)"))?;
    let cap = count.and_then(|c| usize::try_from(c).ok()).unwrap_or(0);

    let mut out = Vec::with_capacity(cap);
    let mut idx = vec![0usize; ku];
    loop {
        tick()?;
        out.push(Value::list(
            idx.iter()
                .map(|&i| xs[i].clone().fork_if_shared())
                .collect(),
        ));
        let mut pos = ku;
        while pos > 0 {
            idx[pos - 1] += 1;
            if idx[pos - 1] < n {
                break;
            }
            idx[pos - 1] = 0;
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
    }
    Ok(out)
}

pub fn subsets(
    xs: &[Value],
    line: u32,
    tick: &mut impl FnMut() -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let n = xs.len();
    let count = u32::try_from(n)
        .ok()
        .and_then(|bits| 1usize.checked_shl(bits));
    let bytes = count
        .and_then(|count| {
            let headers = count.checked_mul(size_of::<Value>() + size_of::<Vec<Value>>())?;
            let elements = (count / 2)
                .checked_mul(n)?
                .checked_mul(size_of::<Value>())?;
            headers.checked_add(elements)
        })
        .unwrap_or(usize::MAX);
    const MAX_SUBSETS_BYTES: usize = 64 * 1024 * 1024;
    if bytes > MAX_SUBSETS_BYTES {
        return Err(EvalError::runtime(
            line,
            format!("subsets: слишком длинный список ({n}), результат превышает 64 МиБ"),
        ));
    }
    reserve(bytes, "subsets", line)?;
    let mut out = Vec::with_capacity(count.unwrap_or(0));
    for k in 0..=xs.len() {
        push_combinations(xs, k, &mut out, tick)?;
    }
    Ok(out)
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub fn choose(n: i64, k: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("choose: отрицательное n ({n})"),
        ));
    }
    if k < 0 || k > n {
        return Ok(0);
    }
    let k_eff = k.min(n - k) as u128;
    let n_u = n as u128;
    let mut res: u128 = 1;
    for i in 1..=k_eff {
        let num = n_u - i + 1;
        let g = gcd_u128(res, i);
        let d = i / g;
        res = (res / g).checked_mul(num / d).ok_or_else(|| {
            EvalError::runtime(line, format!("choose({n}, {k}): переполнение i64"))
        })?;
        if res > i64::MAX as u128 {
            return Err(EvalError::runtime(
                line,
                format!("choose({n}, {k}): переполнение i64"),
            ));
        }
    }
    Ok(res as i64)
}

pub fn factorial(n: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("factorial: отрицательный аргумент {n}"),
        ));
    }
    let mut acc: i64 = 1;
    for i in 2..=n {
        acc = acc
            .checked_mul(i)
            .ok_or_else(|| EvalError::runtime(line, format!("factorial({n}): переполнение i64")))?;
    }
    Ok(acc)
}

// ---------------------------------------------------------------------------
// Number theory, linear systems, geometry
// ---------------------------------------------------------------------------

pub fn gcd(a: i64, b: i64, line: u32) -> EvalResult<i64> {
    let g = gcd_u128(a.unsigned_abs() as u128, b.unsigned_abs() as u128);
    i64::try_from(g)
        .map_err(|_| EvalError::runtime(line, "gcd: результат не помещается в целое число"))
}

pub fn lcm(xs: &[i64], line: u32) -> EvalResult<i64> {
    if xs.contains(&0) {
        return Ok(0);
    }
    let mut result = 1i64;
    for &value in xs {
        let value = value.checked_abs().ok_or_else(|| {
            EvalError::runtime(line, "lcm: результат не помещается в целое число")
        })?;
        let g = gcd(result, value, line)?;
        result = (result / g).checked_mul(value).ok_or_else(|| {
            EvalError::runtime(line, "lcm: результат не помещается в целое число")
        })?;
    }
    Ok(result)
}

pub fn mod_pow(a: i64, e: i64, m: i64, line: u32) -> EvalResult<i64> {
    if m <= 0 {
        return Err(EvalError::runtime(
            line,
            format!("mod_pow: модуль должен быть положительным, получено {m}"),
        ));
    }
    if e < 0 {
        return Err(EvalError::runtime(
            line,
            format!("mod_pow: степень не может быть отрицательной: {e}"),
        ));
    }
    let m128 = m as i128;
    let mut result: i128 = 1 % m128;
    let mut base: i128 = (a as i128).rem_euclid(m128);
    let mut exp = e as u64;
    while exp > 0 {
        if exp & 1 == 1 {
            result = result * base % m128;
        }
        base = base * base % m128;
        exp >>= 1;
    }
    Ok(result as i64)
}

pub fn mod_inv(a: i64, m: i64) -> Option<i64> {
    if m <= 0 {
        return None;
    }
    let m128 = m as i128;
    mod_inv128((a as i128).rem_euclid(m128), m128).map(|v| v as i64)
}

fn mod_inv128(a: i128, m: i128) -> Option<i128> {
    let (mut old_r, mut r) = (a.rem_euclid(m), m);
    let (mut old_s, mut s) = (1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    (old_r == 1).then(|| old_s.rem_euclid(m))
}

pub fn crt(r1: i64, m1: i64, r2: i64, m2: i64) -> Option<(i64, i64)> {
    let (m1, m2) = ((m1 as i128).abs(), (m2 as i128).abs());
    if m1 == 0 || m2 == 0 {
        return None;
    }
    let g = gcd_u128(m1.unsigned_abs(), m2.unsigned_abs()) as i128;
    let (a, b) = ((r1 as i128).rem_euclid(m1), (r2 as i128).rem_euclid(m2));
    if (b - a).rem_euclid(g) != 0 {
        return None;
    }
    let lcm = (m1 / g).checked_mul(m2)?;
    let lcm_i64 = i64::try_from(lcm).ok()?;
    let diff = (b - a).div_euclid(g);
    let (m1g, m2g) = (m1 / g, m2 / g);
    let inverse = mod_inv128(m1g, m2g)?;
    let t = diff.rem_euclid(m2g) * inverse % m2g;
    let x = (a + m1 * t).rem_euclid(lcm);
    Some((x as i64, lcm_i64))
}

pub fn digits(n: i64, base: i64, line: u32) -> EvalResult<Vec<i64>> {
    if base < 2 {
        return Err(EvalError::runtime(
            line,
            format!("digits: основание должно быть не меньше 2, получено {base}"),
        ));
    }
    let b = base as u64;
    let mut value = n.unsigned_abs();
    if value == 0 {
        return Ok(vec![0]);
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push((value % b) as i64);
        value /= b;
    }
    out.reverse();
    Ok(out)
}

pub fn from_digits(ds: &[i64], base: i64, line: u32) -> EvalResult<i64> {
    if base < 2 {
        return Err(EvalError::runtime(
            line,
            format!("from_digits: основание должно быть не меньше 2, получено {base}"),
        ));
    }
    let mut acc = 0i64;
    for &d in ds {
        acc = acc
            .checked_mul(base)
            .and_then(|v| v.checked_add(d))
            .ok_or_else(|| EvalError::runtime(line, "from_digits: переполнение целого числа"))?;
    }
    Ok(acc)
}

pub fn isqrt(n: i64, line: u32) -> EvalResult<i64> {
    if n < 0 {
        return Err(EvalError::runtime(
            line,
            format!("isqrt: корень из отрицательного числа {n}"),
        ));
    }
    Ok((n as u64).isqrt() as i64)
}

pub fn clamp_int(x: i64, lo: i64, hi: i64, line: u32) -> EvalResult<i64> {
    if lo > hi {
        return Err(EvalError::runtime(
            line,
            format!("clamp: нижняя граница {lo} больше верхней {hi}"),
        ));
    }
    Ok(x.clamp(lo, hi))
}

pub fn clamp_float(x: f64, lo: f64, hi: f64, line: u32) -> EvalResult<f64> {
    if lo > hi {
        return Err(EvalError::runtime(
            line,
            format!("clamp: нижняя граница {lo} больше верхней {hi}"),
        ));
    }
    if lo.is_nan() || hi.is_nan() {
        return Err(EvalError::runtime(line, "clamp: границы не могут быть NaN"));
    }
    Ok(if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    })
}

pub fn clamp_f32(x: f32, lo: f32, hi: f32, line: u32) -> EvalResult<f32> {
    if lo > hi {
        return Err(EvalError::runtime(
            line,
            format!("clamp: нижняя граница {lo} больше верхней {hi}"),
        ));
    }
    if lo.is_nan() || hi.is_nan() {
        return Err(EvalError::runtime(line, "clamp: границы не могут быть NaN"));
    }
    Ok(if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    })
}

pub fn clamp_sized_int(
    x: &SizedIntVal,
    lo: &SizedIntVal,
    hi: &SizedIntVal,
    line: u32,
) -> EvalResult<Value> {
    if x.kind() != lo.kind() || x.kind() != hi.kind() {
        return Err(EvalError::runtime(line, "несовместимые типы в clamp"));
    }
    if lo.cmp_num(hi) == Ordering::Greater {
        let fmt = |v: &SizedIntVal| match v {
            SizedIntVal::Signed(_, n) => n.to_string(),
            SizedIntVal::Unsigned(_, n) => n.to_string(),
        };
        return Err(EvalError::runtime(
            line,
            format!(
                "clamp: нижняя граница {} больше верхней {}",
                fmt(lo),
                fmt(hi)
            ),
        ));
    }
    let chosen = if x.cmp_num(lo) == Ordering::Less {
        lo
    } else if x.cmp_num(hi) == Ordering::Greater {
        hi
    } else {
        x
    };
    Ok(Value::sized_int(chosen.clone()))
}

pub fn solve(
    a: &[Vec<f64>],
    b: &[f64],
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Option<Vec<f64>>> {
    let n = b.len();
    if a.len() != n
        || a.iter()
            .any(|row| row.len() != n || row.iter().any(|x| !x.is_finite()))
        || b.iter().any(|x| !x.is_finite())
    {
        return Ok(None);
    }
    let matrix_bytes = n
        .saturating_mul(n.saturating_add(1))
        .saturating_mul(std::mem::size_of::<f64>())
        .saturating_add(
            n.saturating_mul(std::mem::size_of::<Vec<f64>>() + std::mem::size_of::<f64>()),
        )
        .saturating_add(
            n.saturating_add(1)
                .saturating_mul(std::mem::size_of::<f64>()),
        );
    reserve(matrix_bytes, "solve", line)?;

    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, value)| {
            let mut extended = row.clone();
            extended.push(*value);
            extended
        })
        .collect();
    let mut scales: Vec<f64> = a
        .iter()
        .map(|row| row.iter().fold(0.0_f64, |scale, x| scale.max(x.abs())))
        .collect();
    if scales.contains(&0.0) {
        return Ok(None);
    }
    for column in 0..n {
        tick_n(1)?;
        let relative = |row: usize| m[row][column].abs() / scales[row];
        let Some(pivot) = (column..n).max_by(|&x, &y| relative(x).total_cmp(&relative(y))) else {
            return Ok(None);
        };
        let rel = relative(pivot);
        if !rel.is_finite() || rel <= f64::EPSILON * n as f64 {
            return Ok(None);
        }
        m.swap(column, pivot);
        scales.swap(column, pivot);
        let divisor = m[column][column];
        for value in &mut m[column] {
            *value /= divisor;
        }
        let pivot_row = m[column].clone();
        let row_work = u32::try_from((n - column).max(1)).unwrap_or(u32::MAX);
        for (index, row) in m.iter_mut().enumerate() {
            if index == column {
                continue;
            }
            tick_n(row_work)?;
            let factor = row[column];
            for (k, value) in row.iter_mut().enumerate().skip(column) {
                *value -= factor * pivot_row[k];
            }
        }
    }
    let res: Vec<f64> = (0..n).map(|i| m[i][n]).collect();
    if !res.iter().all(|x| x.is_finite()) {
        return Ok(None);
    }
    Ok(Some(res))
}

pub fn extrapolate(
    ys: &[f64],
    x: f64,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<f64> {
    let mut total = 0.0;
    for (i, yi) in ys.iter().enumerate() {
        tick_n(1)?;
        let mut term = *yi;
        let mut inner = 0u32;
        for j in 0..ys.len() {
            if i != j {
                term *= (x - j as f64) / (i as f64 - j as f64);
            }
            inner += 1;
            if inner >= 256 {
                tick_n(inner)?;
                inner = 0;
            }
        }
        if inner > 0 {
            tick_n(inner)?;
        }
        total += term;
    }
    Ok(total)
}

fn shoelace_sum(points: &[(i64, i64)]) -> (i64, i128) {
    let (mut high, mut low) = (0i64, 0i128);
    if points.len() < 3 {
        return (0, 0);
    }
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let cross = i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1);
        let (next, overflow) = low.overflowing_add(cross);
        if overflow {
            high += if cross < 0 { -1 } else { 1 };
        }
        low = next;
    }
    (high, low)
}

pub fn shoelace2(points: &[(i64, i64)], line: u32) -> EvalResult<i64> {
    let (high, low) = shoelace_sum(points);
    if high == 0
        && let Ok(area) = i64::try_from(low.unsigned_abs())
    {
        return Ok(area);
    }
    Err(EvalError::runtime(
        line,
        "shoelace2: удвоенная площадь не помещается в i64",
    ))
}

pub fn shoelace(points: &[(i64, i64)]) -> f64 {
    let (high, low) = shoelace_sum(points);
    (high as f64 * 2f64.powi(128) + low as f64).abs() / 2.0
}

pub fn manhattan2(p: (i64, i64), q: (i64, i64), line: u32) -> EvalResult<i64> {
    let total = u128::from(p.0.abs_diff(q.0)) + u128::from(p.1.abs_diff(q.1));
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "manhattan: расстояние не помещается в i64"))
}

pub fn manhattan3(p: (i64, i64, i64), q: (i64, i64, i64), line: u32) -> EvalResult<i64> {
    let total = u128::from(p.0.abs_diff(q.0))
        + u128::from(p.1.abs_diff(q.1))
        + u128::from(p.2.abs_diff(q.2));
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "manhattan: расстояние не помещается в i64"))
}

// ---------------------------------------------------------------------------
// Graphs & intervals
// ---------------------------------------------------------------------------

pub fn build_graph(edges: &[(OrdValue, OrdValue)], directed: bool) -> BTreeMap<OrdValue, Value> {
    let mut adj: BTreeMap<OrdValue, Vec<Value>> = BTreeMap::new();
    let mut seen: BTreeMap<OrdValue, BTreeSet<OrdValue>> = BTreeMap::new();
    for (u, v) in edges {
        let u_list = adj.entry(u.clone()).or_default();
        if seen.entry(u.clone()).or_default().insert(v.clone()) {
            u_list.push(v.0.clone());
        }
        if directed {
            adj.entry(v.clone()).or_default();
        } else {
            let v_list = adj.entry(v.clone()).or_default();
            if seen.entry(v.clone()).or_default().insert(u.clone()) {
                v_list.push(u.0.clone());
            }
        }
    }
    adj.into_iter().map(|(k, v)| (k, Value::list(v))).collect()
}

pub fn build_wgraph(
    edges: &[(OrdValue, OrdValue, i64)],
    directed: bool,
) -> BTreeMap<OrdValue, Value> {
    let mut adj: BTreeMap<OrdValue, Vec<Value>> = BTreeMap::new();
    for (u, v, w) in edges {
        adj.entry(u.clone())
            .or_default()
            .push(Value::tuple(vec![v.0.clone(), Value::Int(*w)]));
        if directed {
            adj.entry(v.clone()).or_default();
        } else if u != v {
            adj.entry(v.clone())
                .or_default()
                .push(Value::tuple(vec![u.0.clone(), Value::Int(*w)]));
        }
    }
    adj.into_iter().map(|(k, v)| (k, Value::list(v))).collect()
}

pub fn toposort(
    nodes: &[OrdValue],
    edges: &BTreeMap<OrdValue, Vec<OrdValue>>,
    tick: &mut impl FnMut() -> EvalResult<()>,
) -> EvalResult<Option<Vec<Value>>> {
    let node_set: BTreeSet<OrdValue> = nodes.iter().cloned().collect();
    let mut degree: BTreeMap<OrdValue, usize> = node_set.iter().map(|v| (v.clone(), 0)).collect();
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
    let mut ready: BinaryHeap<Reverse<OrdValue>> = degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(v, _)| Reverse(v.clone()))
        .collect();
    let mut order = Vec::with_capacity(node_set.len());
    while let Some(Reverse(v)) = ready.pop() {
        tick()?;
        order.push(v.0.clone());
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
    Ok((order.len() == node_set.len()).then_some(order))
}

fn intersect_sorted(a: &[usize], b: &[usize]) -> Vec<usize> {
    if a.len() > b.len() {
        return intersect_sorted(b, a);
    }
    let mut out = Vec::new();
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
    out
}

fn count_intersect_sorted(a: &[usize], b: &[usize]) -> usize {
    if a.len() > b.len() {
        return count_intersect_sorted(b, a);
    }
    let mut count = 0;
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
    count
}

pub fn max_clique(
    adj: &BTreeMap<OrdValue, Vec<OrdValue>>,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
    reserve: &mut impl FnMut(usize, &str, u32) -> EvalResult<()>,
) -> EvalResult<Vec<Value>> {
    let edge_entries: usize = adj.values().map(|v| v.len()).sum();
    let est_bytes = adj
        .len()
        .saturating_mul(std::mem::size_of::<OrdValue>() + std::mem::size_of::<Vec<usize>>())
        .saturating_add(edge_entries.saturating_mul(2 * std::mem::size_of::<usize>()));
    reserve(est_bytes, "max_clique", line)?;

    let mut node_set: BTreeSet<OrdValue> = BTreeSet::new();
    for (u, neighbors) in adj {
        node_set.insert(u.clone());
        for v in neighbors {
            node_set.insert(v.clone());
        }
    }
    let nodes: Vec<OrdValue> = node_set.into_iter().collect();
    let n = nodes.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let graph_bytes = n
        .saturating_mul(std::mem::size_of::<OrdValue>() + std::mem::size_of::<Vec<usize>>())
        .saturating_add(n.saturating_mul(std::mem::size_of::<usize>()));
    reserve(graph_bytes, "max_clique", line)?;

    let mut adj_idx: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (u, neighbors) in adj {
        let ui = nodes.binary_search(u).expect("node exists");
        for v in neighbors {
            let vi = nodes.binary_search(v).expect("node exists");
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

    struct BkCtx<'a, F> {
        adj: &'a [Vec<usize>],
        best: Vec<usize>,
        line: u32,
        tick_n: &'a mut F,
    }

    impl<F: FnMut(u32) -> EvalResult<()>> BkCtx<'_, F> {
        fn run(
            &mut self,
            r: &mut Vec<usize>,
            mut p: Vec<usize>,
            mut x: Vec<usize>,
            depth: u32,
        ) -> EvalResult<()> {
            if depth > MAX_CALL_DEPTH {
                return Err(EvalError::runtime(
                    self.line,
                    format!(
                        "max_clique: превышена максимальная глубина вызовов ({MAX_CALL_DEPTH})"
                    ),
                ));
            }
            (self.tick_n)(1)?;
            if r.len() + p.len() <= self.best.len() {
                return Ok(());
            }
            if p.is_empty() {
                if x.is_empty() && r.len() > self.best.len() {
                    self.best = r.clone();
                }
                return Ok(());
            }
            let mut pivot = p[0];
            let mut max_common = count_intersect_sorted(&p, &self.adj[pivot]);
            for &u in p.iter().skip(1).chain(x.iter()) {
                let work =
                    u32::try_from(((p.len() + self.adj[u].len()) / 64).max(1)).unwrap_or(u32::MAX);
                (self.tick_n)(work)?;
                let common = count_intersect_sorted(&p, &self.adj[u]);
                if common > max_common {
                    max_common = common;
                    pivot = u;
                }
            }
            let pivot_neighbors = &self.adj[pivot];
            let candidates: Vec<usize> = p
                .iter()
                .copied()
                .filter(|v| pivot_neighbors.binary_search(v).is_err())
                .collect();
            for v in candidates {
                (self.tick_n)(1)?;
                r.push(v);
                let next_p = intersect_sorted(&p, &self.adj[v]);
                let next_x = intersect_sorted(&x, &self.adj[v]);
                self.run(r, next_p, next_x, depth + 1)?;
                r.pop();
                if let Ok(idx) = p.binary_search(&v) {
                    p.remove(idx);
                }
                if let Err(idx) = x.binary_search(&v) {
                    x.insert(idx, v);
                }
                if r.len() + p.len() <= self.best.len() {
                    return Ok(());
                }
            }
            Ok(())
        }
    }

    let mut r = Vec::new();
    let p: Vec<usize> = (0..n).collect();
    let x = Vec::new();
    let mut ctx = BkCtx {
        adj: &adj_idx,
        best: Vec::new(),
        line,
        tick_n,
    };
    ctx.run(&mut r, p, x, 1)?;
    ctx.best.sort_unstable();
    reserve(
        ctx.best.len().saturating_mul(std::mem::size_of::<Value>()),
        "max_clique",
        line,
    )?;
    Ok(ctx.best.into_iter().map(|i| nodes[i].0.clone()).collect())
}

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

pub fn covered_len(ivs: &[(i64, i64)], line: u32) -> EvalResult<i64> {
    let mut total = 0i128;
    for (lo, hi) in merge_intervals(ivs) {
        total += i128::from(hi) - i128::from(lo);
    }
    i64::try_from(total)
        .map_err(|_| EvalError::runtime(line, "covered_len: суммарная длина не помещается в i64"))
}

pub fn result_cost(distance: i128, algorithm: &str, line: u32) -> EvalResult<i64> {
    i64::try_from(distance).map_err(|_| {
        EvalError::runtime(
            line,
            format!("{algorithm}: стоимость пути не помещается в i64"),
        )
    })
}

pub fn result_distances(
    distances: BTreeMap<OrdValue, i128>,
    algorithm: &str,
    line: u32,
) -> EvalResult<BTreeMap<OrdValue, Value>> {
    distances
        .into_iter()
        .map(|(v, d)| Ok((v, Value::Int(result_cost(d, algorithm, line)?))))
        .collect()
}

pub fn divisors(
    n: i64,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<Vec<i64>> {
    if n <= 0 {
        return Err(EvalError::runtime(
            line,
            format!("divisors: число должно быть положительным, получено {n}"),
        ));
    }
    let val = n as u64;
    let root = val.isqrt();
    let mut small = Vec::new();
    let mut large = Vec::new();
    for d in 1..=root {
        if d & 0x3f == 0 {
            tick_n(64)?;
        }
        if val.is_multiple_of(d) {
            small.push(d as i64);
            let q = val / d;
            if q != d {
                large.push(q as i64);
            }
        }
    }
    small.extend(large.into_iter().rev());
    Ok(small)
}

fn kmp_period_len_val(xs: &[Value]) -> usize {
    let n = xs.len();
    if n == 0 {
        return 0;
    }
    let mut pi = vec![0usize; n];
    for i in 1..n {
        let mut j = pi[i - 1];
        while j > 0 && !xs[i].aoc_eq(&xs[j]) {
            j = pi[j - 1];
        }
        if xs[i].aoc_eq(&xs[j]) {
            j += 1;
        }
        pi[i] = j;
    }
    n - pi[n - 1]
}

fn kmp_period_len_char(xs: &[char]) -> usize {
    let n = xs.len();
    if n == 0 {
        return 0;
    }
    let mut pi = vec![0usize; n];
    for i in 1..n {
        let mut j = pi[i - 1];
        while j > 0 && xs[i] != xs[j] {
            j = pi[j - 1];
        }
        if xs[i] == xs[j] {
            j += 1;
        }
        pi[i] = j;
    }
    n - pi[n - 1]
}

pub fn period_len_val(
    seq: &Value,
    wild: Option<&Value>,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<i64> {
    match seq {
        Value::List(xs) => match wild {
            None => Ok(kmp_period_len_val(xs) as i64),
            Some(w) => {
                let n = xs.len();
                if n == 0 {
                    return Ok(0);
                }
                let known: Vec<usize> = xs
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| !x.aoc_eq(w))
                    .map(|(i, _)| i)
                    .collect();
                if known.is_empty() {
                    return Ok(1);
                }
                let mut stamp = vec![(0usize, 0usize); n];
                let mut batch: u32 = 0;
                for k in 1..=n {
                    batch = batch.wrapping_add(1);
                    if batch & 0x3f == 0 {
                        tick_n(64)?;
                    }
                    let mut ok = true;
                    for &idx in &known {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let r = idx % k;
                        if stamp[r].0 != k {
                            stamp[r] = (k, idx);
                        } else if !xs[stamp[r].1].aoc_eq(&xs[idx]) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        return Ok(k as i64);
                    }
                }
                Ok(n as i64)
            }
        },
        Value::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            match wild {
                None => Ok(kmp_period_len_char(&chars) as i64),
                Some(w_val) => {
                    let w = w_val.as_char(line)?;
                    let n = chars.len();
                    if n == 0 {
                        return Ok(0);
                    }
                    let known: Vec<usize> = chars
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c != w)
                        .map(|(i, _)| i)
                        .collect();
                    if known.is_empty() {
                        return Ok(1);
                    }
                    let mut stamp = vec![(0usize, 0usize); n];
                    let mut batch: u32 = 0;
                    for k in 1..=n {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let mut ok = true;
                        for &idx in &known {
                            batch = batch.wrapping_add(1);
                            if batch & 0x3f == 0 {
                                tick_n(64)?;
                            }
                            let r = idx % k;
                            if stamp[r].0 != k {
                                stamp[r] = (k, idx);
                            } else if chars[stamp[r].1] != chars[idx] {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            return Ok(k as i64);
                        }
                    }
                    Ok(n as i64)
                }
            }
        }
        _ => Err(EvalError::runtime(
            line,
            "period_len требует список или строку",
        )),
    }
}

pub fn period_val(
    seq: &Value,
    wild: Option<&Value>,
    fill: Option<&Value>,
    line: u32,
    tick_n: &mut impl FnMut(u32) -> EvalResult<()>,
) -> EvalResult<Value> {
    match seq {
        Value::List(xs) => match wild {
            None => {
                let k = kmp_period_len_val(xs);
                Ok(Value::list(xs[..k].to_vec()))
            }
            Some(w) => {
                let n = xs.len();
                if n == 0 {
                    return Ok(Value::list(Vec::new()));
                }
                let fallback = fill.unwrap_or(w);
                let known: Vec<usize> = xs
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| !x.aoc_eq(w))
                    .map(|(i, _)| i)
                    .collect();
                if known.is_empty() {
                    return Ok(Value::list(vec![fallback.clone()]));
                }
                let mut stamp = vec![(0usize, 0usize); n];
                let mut batch: u32 = 0;
                for k in 1..=n {
                    batch = batch.wrapping_add(1);
                    if batch & 0x3f == 0 {
                        tick_n(64)?;
                    }
                    let mut ok = true;
                    for &idx in &known {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let r = idx % k;
                        if stamp[r].0 != k {
                            stamp[r] = (k, idx);
                        } else if !xs[stamp[r].1].aoc_eq(&xs[idx]) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        let pat = (0..k)
                            .map(|r| {
                                if stamp[r].0 == k {
                                    xs[stamp[r].1].clone()
                                } else {
                                    fallback.clone()
                                }
                            })
                            .collect();
                        return Ok(Value::list(pat));
                    }
                }
                Ok(Value::list(xs.to_vec()))
            }
        },
        Value::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            match wild {
                None => {
                    let k = kmp_period_len_char(&chars);
                    Ok(Value::str(chars[..k].iter().collect::<String>()))
                }
                Some(w_val) => {
                    let w = w_val.as_char(line)?;
                    let fallback = match fill {
                        Some(f_val) => f_val.as_char(line)?,
                        None => w,
                    };
                    let n = chars.len();
                    if n == 0 {
                        return Ok(Value::str(String::new()));
                    }
                    let known: Vec<usize> = chars
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c != w)
                        .map(|(i, _)| i)
                        .collect();
                    if known.is_empty() {
                        return Ok(Value::str(fallback.to_string()));
                    }
                    let mut stamp = vec![(0usize, 0usize); n];
                    let mut batch: u32 = 0;
                    for k in 1..=n {
                        batch = batch.wrapping_add(1);
                        if batch & 0x3f == 0 {
                            tick_n(64)?;
                        }
                        let mut ok = true;
                        for &idx in &known {
                            batch = batch.wrapping_add(1);
                            if batch & 0x3f == 0 {
                                tick_n(64)?;
                            }
                            let r = idx % k;
                            if stamp[r].0 != k {
                                stamp[r] = (k, idx);
                            } else if chars[stamp[r].1] != chars[idx] {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            let pat: String = (0..k)
                                .map(|r| {
                                    if stamp[r].0 == k {
                                        chars[stamp[r].1]
                                    } else {
                                        fallback
                                    }
                                })
                                .collect();
                            return Ok(Value::str(pat));
                        }
                    }
                    Ok(Value::str((**s).clone()))
                }
            }
        }
        _ => Err(EvalError::runtime(line, "period требует список или строку")),
    }
}

pub fn parse_sized_num(name: &str, text: &str, line: u32) -> EvalResult<Value> {
    let t = text;
    let err = || {
        EvalError::runtime(
            line,
            format!("parse error: «{text}» не удаётся преобразовать в {name}"),
        )
    };
    match name {
        "i8" => Ok(Value::sized_int(SizedIntVal::Signed(
            SizedIntKind::I8,
            i128::from(t.parse::<i8>().map_err(|_| err())?),
        ))),
        "i16" => Ok(Value::sized_int(SizedIntVal::Signed(
            SizedIntKind::I16,
            i128::from(t.parse::<i16>().map_err(|_| err())?),
        ))),
        "i32" => Ok(Value::sized_int(SizedIntVal::Signed(
            SizedIntKind::I32,
            i128::from(t.parse::<i32>().map_err(|_| err())?),
        ))),
        "i64" => Ok(Value::Int(t.parse::<i64>().map_err(|_| err())?)),
        "i128" => Ok(Value::sized_int(SizedIntVal::Signed(
            SizedIntKind::I128,
            t.parse::<i128>().map_err(|_| err())?,
        ))),
        "isize" => Ok(Value::sized_int(SizedIntVal::Signed(
            SizedIntKind::Isize,
            t.parse::<isize>().map_err(|_| err())? as i128,
        ))),
        "u8" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::U8,
            u128::from(t.parse::<u8>().map_err(|_| err())?),
        ))),
        "u16" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::U16,
            u128::from(t.parse::<u16>().map_err(|_| err())?),
        ))),
        "u32" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::U32,
            u128::from(t.parse::<u32>().map_err(|_| err())?),
        ))),
        "u64" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::U64,
            u128::from(t.parse::<u64>().map_err(|_| err())?),
        ))),
        "u128" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::U128,
            t.parse::<u128>().map_err(|_| err())?,
        ))),
        "usize" => Ok(Value::sized_int(SizedIntVal::Unsigned(
            SizedIntKind::Usize,
            t.parse::<usize>().map_err(|_| err())? as u128,
        ))),
        "f32" => Ok(Value::F32(t.parse::<f32>().map_err(|_| err())?)),
        "f64" => Ok(Value::Float(t.parse::<f64>().map_err(|_| err())?)),
        _ => Err(err()),
    }
}

pub fn cast_value(val: Value, target: &Type, line: u32) -> EvalResult<Value> {
    let as_signed_i128 = |v: &Value| -> Option<i128> {
        match v {
            Value::Int(n) => Some(i128::from(*n)),
            Value::SizedInt(s) => Some(match s.as_ref() {
                SizedIntVal::Signed(_, x) => *x,
                SizedIntVal::Unsigned(_, x) => *x as i128,
            }),
            Value::Bool(b) => Some(i128::from(*b)),
            Value::Char(c) => Some(i128::from(*c as u32)),
            _ => None,
        }
    };
    let as_unsigned_u128 = |v: &Value| -> Option<u128> {
        match v {
            Value::Int(n) => Some(*n as i128 as u128),
            Value::SizedInt(s) => Some(match s.as_ref() {
                SizedIntVal::Signed(_, x) => *x as u128,
                SizedIntVal::Unsigned(_, x) => *x,
            }),
            Value::Bool(b) => Some(u128::from(*b)),
            Value::Char(c) => Some(u128::from(*c as u32)),
            _ => None,
        }
    };
    let as_f64 = |v: &Value| -> Option<f64> {
        match v {
            Value::Int(n) => Some(*n as f64),
            Value::SizedInt(s) => Some(s.to_f64()),
            Value::Float(f) => Some(*f),
            Value::F32(f) => Some(f64::from(*f)),
            _ => None,
        }
    };
    let as_f32 = |v: &Value| -> Option<f32> {
        match v {
            Value::Int(n) => Some(*n as f32),
            Value::SizedInt(s) => Some(match s.as_ref() {
                SizedIntVal::Signed(_, x) => *x as f32,
                SizedIntVal::Unsigned(_, x) => *x as f32,
            }),
            Value::Float(f) => Some(*f as f32),
            Value::F32(f) => Some(*f),
            _ => None,
        }
    };

    match target {
        Type::Int => match val {
            Value::Float(f) => Ok(Value::Int(f as i64)),
            Value::F32(f) => Ok(Value::Int(f as i64)),
            _ => {
                let n = as_signed_i128(&val)
                    .ok_or_else(|| EvalError::runtime(line, "недопустимое приведение к int"))?;
                Ok(Value::Int(n as i64))
            }
        },
        Type::I8 | Type::I16 | Type::I32 | Type::I128 | Type::Isize => {
            let n = match val {
                Value::Float(f) => match target {
                    Type::I8 => i128::from(f as i8),
                    Type::I16 => i128::from(f as i16),
                    Type::I32 => i128::from(f as i32),
                    Type::I128 => f as i128,
                    Type::Isize => (f as isize) as i128,
                    _ => unreachable!(),
                },
                Value::F32(f) => match target {
                    Type::I8 => i128::from(f as i8),
                    Type::I16 => i128::from(f as i16),
                    Type::I32 => i128::from(f as i32),
                    Type::I128 => f as i128,
                    Type::Isize => (f as isize) as i128,
                    _ => unreachable!(),
                },
                _ => as_signed_i128(&val)
                    .ok_or_else(|| EvalError::runtime(line, "недопустимое приведение к целому"))?,
            };
            let kind = match target {
                Type::I8 => SizedIntKind::I8,
                Type::I16 => SizedIntKind::I16,
                Type::I32 => SizedIntKind::I32,
                Type::I128 => SizedIntKind::I128,
                Type::Isize => SizedIntKind::Isize,
                _ => unreachable!(),
            };
            Ok(Value::sized_int(SizedIntVal::wrap_signed(kind, n)))
        }
        Type::U8 | Type::U16 | Type::U32 | Type::U64 | Type::U128 | Type::Usize => {
            let n = match val {
                Value::Float(f) => match target {
                    Type::U8 => u128::from(f as u8),
                    Type::U16 => u128::from(f as u16),
                    Type::U32 => u128::from(f as u32),
                    Type::U64 => u128::from(f as u64),
                    Type::U128 => f as u128,
                    Type::Usize => (f as usize) as u128,
                    _ => unreachable!(),
                },
                Value::F32(f) => match target {
                    Type::U8 => u128::from(f as u8),
                    Type::U16 => u128::from(f as u16),
                    Type::U32 => u128::from(f as u32),
                    Type::U64 => u128::from(f as u64),
                    Type::U128 => f as u128,
                    Type::Usize => (f as usize) as u128,
                    _ => unreachable!(),
                },
                _ => as_unsigned_u128(&val).ok_or_else(|| {
                    EvalError::runtime(line, "недопустимое приведение к беззнаковому целому")
                })?,
            };
            let kind = match target {
                Type::U8 => SizedIntKind::U8,
                Type::U16 => SizedIntKind::U16,
                Type::U32 => SizedIntKind::U32,
                Type::U64 => SizedIntKind::U64,
                Type::U128 => SizedIntKind::U128,
                Type::Usize => SizedIntKind::Usize,
                _ => unreachable!(),
            };
            Ok(Value::sized_int(SizedIntVal::wrap_unsigned(kind, n)))
        }
        Type::Float => {
            let f = as_f64(&val)
                .ok_or_else(|| EvalError::runtime(line, "недопустимое приведение к float"))?;
            Ok(Value::Float(f))
        }
        Type::F32 => {
            let f = as_f32(&val)
                .ok_or_else(|| EvalError::runtime(line, "недопустимое приведение к f32"))?;
            Ok(Value::F32(f))
        }
        Type::Char => match val {
            Value::Char(c) => Ok(Value::Char(c)),
            Value::Int(n) => Ok(Value::Char((n as u8) as char)),
            Value::SizedInt(ref s) => match s.as_ref() {
                SizedIntVal::Unsigned(SizedIntKind::U8, v) => Ok(Value::Char((*v as u8) as char)),
                _ => Err(EvalError::runtime(
                    line,
                    "к char можно привести только u8 или char",
                )),
            },
            _ => Err(EvalError::runtime(line, "недопустимое приведение к char")),
        },
        Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::CStr
        | Type::CString
        | Type::Opaque(_)
        | Type::ForeignRust { .. } => Err(EvalError::runtime(
            line,
            "E_WASM_NATIVE_FFI: приведение типов указателей/FFI доступно только при нативной компиляции (aoclangc)",
        )),
        _ => Err(EvalError::runtime(
            line,
            "неподдерживаемое приведение типа «as» в WASM",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u32_boundary_indices_and_counts_do_not_wrap() {
        assert!(usize_at(5, 1i64 << 32, 1).is_err());
        assert!(usize_at(5, -(1i64 << 32), 1).is_err());
        assert_eq!(usize_at(5, -1, 1).unwrap(), 4);
        assert!(insert_pos(5, 1i64 << 32, 1).is_err());
        assert!(insert_pos(5, -(1i64 << 32), 1).is_err());
        assert_eq!(insert_pos(5, 5, 1).unwrap(), 5);
        assert_eq!(slice_range(5, Some(1i64 << 32), None), 5..5);
        assert_eq!(slice_range(5, Some(-(1i64 << 32)), Some(1i64 << 32)), 0..5);
        assert_eq!(
            stepped_slice_bounds(5, Some(-(1i64 << 32)), Some(1i64 << 32), 1i64 << 32, 1).unwrap(),
            (0, 1i128 << 32, 1)
        );
        assert_eq!(
            rotate_left_amount(3, 1i64 << 32, DIR_LEFT, "rotate", 1).unwrap(),
            1
        );
        assert!(char_at("abc", 1i64 << 32, 1).is_err());
        assert!(char_at("abc", -(1i64 << 32), 1).is_err());
        let mut noop_tick = || Ok(());
        let mut check_reserve =
            |bytes: usize, op: &str, line: u32| crate::value::check_single_alloc(bytes, op, line);
        assert!(
            choices(
                &[Value::Int(1), Value::Int(2)],
                1i64 << 32,
                1,
                &mut noop_tick,
                &mut check_reserve
            )
            .is_err()
        );
        assert!(
            comb_rep(
                &[Value::Int(1), Value::Int(2)],
                1i64 << 32,
                1,
                &mut noop_tick,
                &mut check_reserve
            )
            .is_err()
        );
    }
}
