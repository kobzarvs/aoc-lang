//! Чистое `#![no_std]` ядро времени выполнения `aoclang`:
//! политики ошибок, проверяемая/насыщающая/оборачивающая арифметика,
//! pythonic floor-деление, проверка границ индексов и форматирование `ShowCore`
//! без единой аллокации и зависимости от `std`.

#![no_std]

pub mod mmio;

pub struct StepRange {
    cur: i128,
    stop: i128,
    step: i128,
}

impl Iterator for StepRange {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let active = if self.step > 0 {
            self.cur < self.stop
        } else {
            self.cur > self.stop
        };
        if !active {
            return None;
        }
        let out = self.cur as i64;
        self.cur += self.step;
        Some(out)
    }
}

pub fn try_step_range(start: i64, stop: i64, step: i64) -> Result<StepRange, &'static str> {
    if step == 0 {
        return Err("range: шаг не может быть равен нулю");
    }
    Ok(StepRange {
        cur: i128::from(start),
        stop: i128::from(stop),
        step: i128::from(step),
    })
}

pub fn step_range_policy(
    start: i64,
    stop: i64,
    step: i64,
    line: u32,
    policy: RuntimePolicy,
) -> StepRange {
    try_step_range(start, stop, step)
        .unwrap_or_else(|message| fail_core(policy, RuntimeErrorKind::UserFail, line, message))
}

use core::fmt;
use core::sync::atomic::{AtomicPtr, Ordering};

static EXIT101_HOOK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Регистрирует обработчик остановки для `RuntimePolicy::Exit101` (например, из `aoclang-rt-std`).
pub fn register_exit101_hook(hook: fn(u32, &str) -> !) {
    EXIT101_HOOK.store(hook as *mut (), Ordering::Release);
}

/// Классификация ошибок времени выполнения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeErrorKind {
    DivByZero,
    Overflow,
    IndexOutOfBounds,
    MissingKey,
    UnwrapNull,
    MatchFailed,
    UnpackLen,
    AssertFailed,
    NoReturn,
    AllocLimit,
    InputError,
    UserFail,
    ReentrantBorrow,
}

/// Политика обработки критических ошибок времени выполнения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RuntimePolicy {
    /// Классическое поведение AoC: печать в stderr и `process::exit(101)`.
    #[default]
    Exit101,
    /// Стандартная паника Rust (перехватываемая через `catch_unwind`).
    Panic,
    /// Немедленный останов/ловушка без раскрутки (embedded / WASM size).
    TrapAbort,
    /// Запрет неявных паник в HIR: отказы выражаются через `Result<T, E>`.
    ReturnResult,
}

/// Немедленный аварийный останов для `#![no_std]` ядра (без `std::process::exit`).
#[inline(never)]
pub fn trap_abort() -> ! {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::unreachable()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        extern "C" fn __aoc_trap_abort() -> ! {
            panic!("aoclang runtime trap")
        }
        __aoc_trap_abort()
    }
}

/// Остановка в `#![no_std]` контексте без аллокации.
#[inline(never)]
pub fn fail_core(policy: RuntimePolicy, _kind: RuntimeErrorKind, line: u32, message: &str) -> ! {
    match policy {
        RuntimePolicy::TrapAbort => trap_abort(),
        RuntimePolicy::Exit101 => {
            let raw = EXIT101_HOOK.load(Ordering::Acquire);
            if !raw.is_null() {
                // SAFETY: `raw` сохраняется только через `register_exit101_hook(fn(u32, &str) -> !)`.
                let hook = unsafe { core::mem::transmute::<*mut (), fn(u32, &str) -> !>(raw) };
                hook(line, message);
            }
            panic!("aoclang, строка {line}: {message}")
        }
        RuntimePolicy::Panic | RuntimePolicy::ReturnResult => {
            panic!("aoclang, строка {line}: {message}")
        }
    }
}

/// Разрешение индекса с поддержкой отрицательных смещений и `usize::try_from`.
pub fn try_resolve_index(len: usize, index: i64) -> Result<usize, RuntimeErrorKind> {
    let len128 = len as i128;
    let position = if index < 0 {
        len128 + i128::from(index)
    } else {
        i128::from(index)
    };
    if position < 0 || position >= len128 {
        return Err(RuntimeErrorKind::IndexOutOfBounds);
    }
    usize::try_from(position).map_err(|_| RuntimeErrorKind::IndexOutOfBounds)
}

/// Срез/индекс без отрицательных индексов для `usize`.
pub fn try_index_usize(len: usize, index: usize) -> Result<usize, RuntimeErrorKind> {
    if index >= len {
        Err(RuntimeErrorKind::IndexOutOfBounds)
    } else {
        Ok(index)
    }
}

// ---------------------------------------------------------------- арифметика без std/alloc

macro_rules! impl_signed_div_mod {
    ($($ty:ident => (
        $try_idiv:ident, $try_imod:ident,
        $idiv_fn:ident, $imod_fn:ident,
        $idiv_policy_fn:ident, $imod_policy_fn:ident,
        $div_trunc:ident, $rem_trunc:ident,
        $div_trunc_policy:ident, $rem_trunc_policy:ident,
        $try_div_trunc:ident, $try_rem_trunc:ident
    )),* $(,)?) => {
        $(
            #[inline]
            pub fn $try_idiv(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
                }
                let quotient = a
                    .checked_div(b)
                    .ok_or(("переполнение при делении", RuntimeErrorKind::Overflow))?;
                let remainder = a % b;
                if remainder != 0 && (remainder < 0) != (b < 0) {
                    Ok(quotient - 1)
                } else {
                    Ok(quotient)
                }
            }

            #[inline]
            pub fn $try_imod(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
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

            #[inline]
            pub fn $try_div_trunc(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
                }
                a.checked_div(b)
                    .ok_or(("переполнение при делении", RuntimeErrorKind::Overflow))
            }

            #[inline]
            pub fn $try_rem_trunc(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
                }
                if b == -1 {
                    return Ok(0);
                }
                a.checked_rem(b)
                    .ok_or(("переполнение при делении", RuntimeErrorKind::Overflow))
            }

            #[inline]
            pub fn $idiv_policy_fn(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_idiv(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $imod_policy_fn(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_imod(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $div_trunc_policy(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_div_trunc(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $rem_trunc_policy(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_rem_trunc(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $idiv_fn(a: $ty, b: $ty, line: u32) -> $ty {
                $idiv_policy_fn(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $imod_fn(a: $ty, b: $ty, line: u32) -> $ty {
                $imod_policy_fn(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $div_trunc(a: $ty, b: $ty, line: u32) -> $ty {
                $div_trunc_policy(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $rem_trunc(a: $ty, b: $ty, line: u32) -> $ty {
                $rem_trunc_policy(a, b, line, RuntimePolicy::Panic)
            }
        )*
    };
}

impl_signed_div_mod! {
    i8 => (try_idiv_i8, try_imod_i8, idiv_i8, imod_i8, idiv_i8_policy, imod_i8_policy, div_trunc_i8, rem_trunc_i8, div_trunc_i8_policy, rem_trunc_i8_policy, try_div_trunc_i8, try_rem_trunc_i8),
    i16 => (try_idiv_i16, try_imod_i16, idiv_i16, imod_i16, idiv_i16_policy, imod_i16_policy, div_trunc_i16, rem_trunc_i16, div_trunc_i16_policy, rem_trunc_i16_policy, try_div_trunc_i16, try_rem_trunc_i16),
    i32 => (try_idiv_i32, try_imod_i32, idiv_i32, imod_i32, idiv_i32_policy, imod_i32_policy, div_trunc_i32, rem_trunc_i32, div_trunc_i32_policy, rem_trunc_i32_policy, try_div_trunc_i32, try_rem_trunc_i32),
    i64 => (try_idiv_i64, try_imod_i64, idiv, imod, idiv_policy, imod_policy, div_trunc_i64, rem_trunc_i64, div_trunc_i64_policy, rem_trunc_i64_policy, try_div_trunc_i64, try_rem_trunc_i64),
    i128 => (try_idiv_i128, try_imod_i128, idiv_i128, imod_i128, idiv_i128_policy, imod_i128_policy, div_trunc_i128, rem_trunc_i128, div_trunc_i128_policy, rem_trunc_i128_policy, try_div_trunc_i128, try_rem_trunc_i128),
    isize => (try_idiv_isize, try_imod_isize, idiv_isize, imod_isize, idiv_isize_policy, imod_isize_policy, div_trunc_isize, rem_trunc_isize, div_trunc_isize_policy, rem_trunc_isize_policy, try_div_trunc_isize, try_rem_trunc_isize),
}

#[inline]
pub fn idiv_i64_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    idiv_policy(a, b, line, policy)
}

#[inline]
pub fn imod_i64_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    imod_policy(a, b, line, policy)
}

macro_rules! impl_unsigned_div_mod {
    ($($ty:ident => ($try_udiv:ident, $try_urem:ident, $udiv_fn:ident, $urem_fn:ident, $udiv_policy_fn:ident, $urem_policy_fn:ident)),* $(,)?) => {
        $(
            #[inline]
            pub fn $try_udiv(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
                }
                Ok(a / b)
            }

            #[inline]
            pub fn $try_urem(a: $ty, b: $ty) -> Result<$ty, (&'static str, RuntimeErrorKind)> {
                if b == 0 {
                    return Err(("деление на ноль", RuntimeErrorKind::DivByZero));
                }
                Ok(a % b)
            }

            #[inline]
            pub fn $udiv_policy_fn(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_udiv(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $urem_policy_fn(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match $try_urem(a, b) {
                    Ok(v) => v,
                    Err((msg, kind)) => fail_core(policy, kind, line, msg),
                }
            }

            #[inline]
            pub fn $udiv_fn(a: $ty, b: $ty, line: u32) -> $ty {
                $udiv_policy_fn(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $urem_fn(a: $ty, b: $ty, line: u32) -> $ty {
                $urem_policy_fn(a, b, line, RuntimePolicy::Panic)
            }
        )*
    };
}

impl_unsigned_div_mod! {
    u8 => (try_udiv_u8, try_urem_u8, udiv_u8, urem_u8, udiv_u8_policy, urem_u8_policy),
    u16 => (try_udiv_u16, try_urem_u16, udiv_u16, urem_u16, udiv_u16_policy, urem_u16_policy),
    u32 => (try_udiv_u32, try_urem_u32, udiv_u32, urem_u32, udiv_u32_policy, urem_u32_policy),
    u64 => (try_udiv_u64, try_urem_u64, udiv_u64, urem_u64, udiv_u64_policy, urem_u64_policy),
    u128 => (try_udiv_u128, try_urem_u128, udiv_u128, urem_u128, udiv_u128_policy, urem_u128_policy),
    usize => (try_udiv_usize, try_urem_usize, udiv_usize, urem_usize, udiv_usize_policy, urem_usize_policy),
}

macro_rules! impl_checked_ops {
    ($($ty:ident => ($add:ident, $sub:ident, $mul:ident, $neg:ident, $add_policy:ident, $sub_policy:ident, $mul_policy:ident, $neg_policy:ident)),* $(,)?) => {
        $(
            #[inline]
            pub fn $add_policy(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match a.checked_add(b) {
                    Some(v) => v,
                    None => fail_core(policy, RuntimeErrorKind::Overflow, line, "переполнение при сложении"),
                }
            }

            #[inline]
            pub fn $sub_policy(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match a.checked_sub(b) {
                    Some(v) => v,
                    None => fail_core(policy, RuntimeErrorKind::Overflow, line, "переполнение при вычитании"),
                }
            }

            #[inline]
            pub fn $mul_policy(a: $ty, b: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match a.checked_mul(b) {
                    Some(v) => v,
                    None => fail_core(policy, RuntimeErrorKind::Overflow, line, "переполнение при умножении"),
                }
            }

            #[inline]
            pub fn $neg_policy(a: $ty, line: u32, policy: RuntimePolicy) -> $ty {
                match a.checked_neg() {
                    Some(v) => v,
                    None => fail_core(policy, RuntimeErrorKind::Overflow, line, "переполнение при смене знака"),
                }
            }

            #[inline]
            pub fn $add(a: $ty, b: $ty, line: u32) -> $ty {
                $add_policy(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $sub(a: $ty, b: $ty, line: u32) -> $ty {
                $sub_policy(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $mul(a: $ty, b: $ty, line: u32) -> $ty {
                $mul_policy(a, b, line, RuntimePolicy::Panic)
            }

            #[inline]
            pub fn $neg(a: $ty, line: u32) -> $ty {
                $neg_policy(a, line, RuntimePolicy::Panic)
            }
        )*
    };
}

impl_checked_ops! {
    i8 => (checked_add_i8, checked_sub_i8, checked_mul_i8, checked_neg_i8, checked_add_i8_policy, checked_sub_i8_policy, checked_mul_i8_policy, checked_neg_i8_policy),
    i16 => (checked_add_i16, checked_sub_i16, checked_mul_i16, checked_neg_i16, checked_add_i16_policy, checked_sub_i16_policy, checked_mul_i16_policy, checked_neg_i16_policy),
    i32 => (checked_add_i32, checked_sub_i32, checked_mul_i32, checked_neg_i32, checked_add_i32_policy, checked_sub_i32_policy, checked_mul_i32_policy, checked_neg_i32_policy),
    i64 => (checked_add_i64, checked_sub_i64, checked_mul_i64, checked_neg_i64, checked_add_i64_policy, checked_sub_i64_policy, checked_mul_i64_policy, checked_neg_i64_policy),
    i128 => (checked_add_i128, checked_sub_i128, checked_mul_i128, checked_neg_i128, checked_add_i128_policy, checked_sub_i128_policy, checked_mul_i128_policy, checked_neg_i128_policy),
    isize => (checked_add_isize, checked_sub_isize, checked_mul_isize, checked_neg_isize, checked_add_isize_policy, checked_sub_isize_policy, checked_mul_isize_policy, checked_neg_isize_policy),
    u8 => (checked_add_u8, checked_sub_u8, checked_mul_u8, checked_neg_u8, checked_add_u8_policy, checked_sub_u8_policy, checked_mul_u8_policy, checked_neg_u8_policy),
    u16 => (checked_add_u16, checked_sub_u16, checked_mul_u16, checked_neg_u16, checked_add_u16_policy, checked_sub_u16_policy, checked_mul_u16_policy, checked_neg_u16_policy),
    u32 => (checked_add_u32, checked_sub_u32, checked_mul_u32, checked_neg_u32, checked_add_u32_policy, checked_sub_u32_policy, checked_mul_u32_policy, checked_neg_u32_policy),
    u64 => (checked_add_u64, checked_sub_u64, checked_mul_u64, checked_neg_u64, checked_add_u64_policy, checked_sub_u64_policy, checked_mul_u64_policy, checked_neg_u64_policy),
    u128 => (checked_add_u128, checked_sub_u128, checked_mul_u128, checked_neg_u128, checked_add_u128_policy, checked_sub_u128_policy, checked_mul_u128_policy, checked_neg_u128_policy),
    usize => (checked_add_usize, checked_sub_usize, checked_mul_usize, checked_neg_usize, checked_add_usize_policy, checked_sub_usize_policy, checked_mul_usize_policy, checked_neg_usize_policy),
}

/// Принадлежность `x` диапазону `a..b` или `a..=b`.
#[inline]
pub fn in_range(x: i64, a: i64, b: i64, inclusive: bool) -> bool {
    if inclusive {
        x >= a && x <= b
    } else {
        x >= a && x < b
    }
}

#[inline]
pub fn try_ipow(a: i64, b: i64) -> Result<i64, (&'static str, RuntimeErrorKind)> {
    if b >= 0 {
        return match a {
            1 => Ok(1),
            0 => Ok(if b == 0 { 1 } else { 0 }),
            -1 => Ok(if b % 2 == 0 { 1 } else { -1 }),
            _ => {
                let exp = u32::try_from(b).map_err(|_| {
                    (
                        "переполнение при возведении в степень",
                        RuntimeErrorKind::Overflow,
                    )
                })?;
                a.checked_pow(exp).ok_or((
                    "переполнение при возведении в степень",
                    RuntimeErrorKind::Overflow,
                ))
            }
        };
    }
    match a {
        1 => Ok(1),
        -1 if b % 2 == 0 => Ok(1),
        -1 => Ok(-1),
        _ => Err((
            "целое число нельзя возвести в отрицательную степень",
            RuntimeErrorKind::Overflow,
        )),
    }
}

#[inline]
pub fn ipow_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    match try_ipow(a, b) {
        Ok(v) => v,
        Err((msg, kind)) => fail_core(policy, kind, line, msg),
    }
}

#[inline]
pub fn ipow(a: i64, b: i64, line: u32) -> i64 {
    ipow_policy(a, b, line, RuntimePolicy::Panic)
}

#[inline]
pub fn try_ishl(a: i64, b: i64) -> Result<i64, (&'static str, RuntimeErrorKind)> {
    if !(0..64).contains(&b) {
        return Err((
            "сдвиг влево: допустимо от 0 до 63",
            RuntimeErrorKind::Overflow,
        ));
    }
    Ok(a.wrapping_shl(b as u32))
}

#[inline]
pub fn ishl_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    match try_ishl(a, b) {
        Ok(v) => v,
        Err((msg, kind)) => fail_core(policy, kind, line, msg),
    }
}

#[inline]
pub fn ishl(a: i64, b: i64, line: u32) -> i64 {
    ishl_policy(a, b, line, RuntimePolicy::Panic)
}

#[inline]
pub fn try_ishr(a: i64, b: i64) -> Result<i64, (&'static str, RuntimeErrorKind)> {
    if !(0..64).contains(&b) {
        return Err((
            "сдвиг вправо: допустимо от 0 до 63",
            RuntimeErrorKind::Overflow,
        ));
    }
    Ok(a.wrapping_shr(b as u32))
}

#[inline]
pub fn ishr_policy(a: i64, b: i64, line: u32, policy: RuntimePolicy) -> i64 {
    match try_ishr(a, b) {
        Ok(v) => v,
        Err((msg, kind)) => fail_core(policy, kind, line, msg),
    }
}

#[inline]
pub fn ishr(a: i64, b: i64, line: u32) -> i64 {
    ishr_policy(a, b, line, RuntimePolicy::Panic)
}

#[inline]
pub fn int_abs_policy(a: i64, line: u32, policy: RuntimePolicy) -> i64 {
    match a.checked_abs() {
        Some(v) => v,
        None => fail_core(
            policy,
            RuntimeErrorKind::Overflow,
            line,
            "abs: результат не помещается в целое число",
        ),
    }
}

#[inline]
pub fn int_abs(a: i64, line: u32) -> i64 {
    int_abs_policy(a, line, RuntimePolicy::Panic)
}

#[inline]
pub fn check_unpack_len_policy(actual: usize, expected: usize, line: u32, policy: RuntimePolicy) {
    if actual != expected {
        fail_core(
            policy,
            RuntimeErrorKind::UnpackLen,
            line,
            "несовпадение длины при распаковке",
        );
    }
}

#[inline]
pub fn check_unpack_len(actual: usize, expected: usize, line: u32) {
    check_unpack_len_policy(actual, expected, line, RuntimePolicy::Panic);
}

// ---------------------------------------------------------------- ShowCore over core::fmt::Write

/// Форматирование значений в `#![no_std]` без кучи поверх `core::fmt::Write`.
pub trait ShowCore {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result;

    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        self.show_core(out)
    }
}

pub fn write_quoted_core(text: &str, quote: char, out: &mut dyn fmt::Write) -> fmt::Result {
    out.write_char(quote)?;
    for c in text.chars() {
        match c {
            '\\' => out.write_str("\\\\")?,
            '"' if quote == '"' => out.write_str("\\\"")?,
            '\'' if quote == '\'' => out.write_str("\\'")?,
            '\n' => out.write_str("\\n")?,
            '\t' => out.write_str("\\t")?,
            '\r' => out.write_str("\\r")?,
            _ => out.write_char(c)?,
        }
    }
    out.write_char(quote)
}

macro_rules! impl_show_core_int {
    ($($ty:ty),* $(,)?) => {
        $(
            impl ShowCore for $ty {
                fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
                    write!(out, "{self}")
                }
            }
        )*
    };
}

impl_show_core_int!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

impl ShowCore for f32 {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        if self.is_finite() {
            write!(out, "{self:?}")
        } else if self.is_nan() {
            out.write_str("nan")
        } else if *self > 0.0 {
            out.write_str("inf")
        } else {
            out.write_str("-inf")
        }
    }
}

impl ShowCore for f64 {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        if self.is_finite() {
            write!(out, "{self:?}")
        } else if self.is_nan() {
            out.write_str("nan")
        } else if *self > 0.0 {
            out.write_str("inf")
        } else {
            out.write_str("-inf")
        }
    }
}

impl ShowCore for bool {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_str(if *self { "true" } else { "false" })
    }
}

impl ShowCore for char {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        let mut buf = [0u8; 4];
        write_quoted_core(self.encode_utf8(&mut buf), '\'', out)
    }
    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_char(*self)
    }
}

impl ShowCore for str {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write_quoted_core(self, '"', out)
    }
    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_str(self)
    }
}

impl ShowCore for () {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_str("()")
    }
}

impl<T: ShowCore + ?Sized> ShowCore for &T {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).show_core(out)
    }
    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).show_core_top(out)
    }
}

impl<T: ShowCore + ?Sized> ShowCore for &mut T {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).show_core(out)
    }
    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).show_core_top(out)
    }
}

impl<T: ShowCore> ShowCore for Option<T> {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            None => out.write_str("null"),
            Some(v) => v.show_core(out),
        }
    }
    fn show_core_top(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            None => out.write_str("null"),
            Some(v) => v.show_core_top(out),
        }
    }
}

impl<T: ShowCore, E: ShowCore> ShowCore for Result<T, E> {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            Ok(v) => {
                out.write_str("Ok(")?;
                v.show_core(out)?;
                out.write_char(')')
            }
            Err(e) => {
                out.write_str("Err(")?;
                e.show_core(out)?;
                out.write_char(')')
            }
        }
    }
}

impl<T: ShowCore> ShowCore for [T] {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_char('[')?;
        for (i, item) in self.iter().enumerate() {
            if i > 0 {
                out.write_str(", ")?;
            }
            item.show_core(out)?;
        }
        out.write_char(']')
    }
}

impl<T: ShowCore, const N: usize> ShowCore for [T; N] {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        self.as_slice().show_core(out)
    }
}

impl<T: ?Sized> ShowCore for *const T {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "{self:p}")
    }
}

impl<T: ?Sized> ShowCore for *mut T {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "{self:p}")
    }
}

impl<T: ?Sized> ShowCore for core::ptr::NonNull<T> {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "{:p}", self.as_ptr())
    }
}

impl<A: ShowCore> ShowCore for (A,) {
    fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        out.write_char('(')?;
        self.0.show_core(out)?;
        out.write_str(",)")
    }
}

macro_rules! impl_show_core_for_tuple {
    ($($t:ident => $i:tt),*) => {
        impl<$($t: ShowCore),*> ShowCore for ($($t,)*) {
            fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
                out.write_char('(')?;
                let mut first = true;
                $(
                    if !first {
                        out.write_str(", ")?;
                    }
                    first = false;
                    self.$i.show_core(out)?;
                )*
                out.write_char(')')
            }
        }
    };
}

impl_show_core_for_tuple!(A => 0, B => 1);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10);
impl_show_core_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10, L => 11);

macro_rules! impl_show_core_for_fn {
    ($(($($t:ident),*)),* $(,)?) => {
        $(
            impl<R, $($t),*> ShowCore for fn($(&$t),*) -> R {
                fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
                    out.write_str("<fn>")
                }
            }
            impl<R, $($t),*> ShowCore for extern "C" fn($($t),*) -> R {
                fn show_core(&self, out: &mut dyn fmt::Write) -> fmt::Result {
                    out.write_str("<fn>")
                }
            }
        )*
    };
}

impl_show_core_for_fn!(
    (),
    (T0),
    (T0, T1),
    (T0, T1, T2),
    (T0, T1, T2, T3),
    (T0, T1, T2, T3, T4),
    (T0, T1, T2, T3, T4, T5),
    (T0, T1, T2, T3, T4, T5, T6),
    (T0, T1, T2, T3, T4, T5, T6, T7),
    (T0, T1, T2, T3, T4, T5, T6, T7, T8),
    (T0, T1, T2, T3, T4, T5, T6, T7, T8, T9),
    (T0, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10),
    (T0, T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11),
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_and_unsigned_division_semantics() {
        assert_eq!(idiv(-7, 2, 1), -4);
        assert_eq!(imod(-7, 3, 1), 2);
        assert_eq!(idiv_i8(-7, 2, 1), -4);
        assert_eq!(imod_i8(-7, 3, 1), 2);
        assert_eq!(div_trunc_i8(-7, 2, 1), -3);
        assert_eq!(rem_trunc_i8(-7, 2, 1), -1);
        assert_eq!(udiv_u8(7, 2, 1), 3);
        assert_eq!(urem_u8(7, 2, 1), 1);
        assert!(try_div_trunc_i8(i8::MIN, -1).is_err());
        assert_eq!(try_rem_trunc_i8(i8::MIN, -1), Ok(0));
        assert_eq!(try_rem_trunc_i16(i16::MIN, -1), Ok(0));
        assert_eq!(try_rem_trunc_i32(i32::MIN, -1), Ok(0));
        assert_eq!(try_rem_trunc_i64(i64::MIN, -1), Ok(0));
        assert_eq!(try_rem_trunc_i128(i128::MIN, -1), Ok(0));
        assert_eq!(try_rem_trunc_isize(isize::MIN, -1), Ok(0));
        assert_eq!(rem_trunc_i64(i64::MIN, -1, 1), 0);
        assert!(try_udiv_u8(1, 0).is_err());
        assert_eq!(idiv_policy(-7, 2, 1, RuntimePolicy::TrapAbort), -4);
        assert_eq!(imod_policy(-7, 3, 1, RuntimePolicy::TrapAbort), 2);
        assert_eq!(checked_add_i32_policy(10, 20, 1, RuntimePolicy::Panic), 30);
        assert!(in_range(3, 0, 5, false));
        assert!(!in_range(5, 0, 5, false));
        assert!(in_range(5, 0, 5, true));
        assert_eq!(ipow_policy(2, 10, 1, RuntimePolicy::TrapAbort), 1024);
        assert_eq!(ishl_policy(1, 10, 1, RuntimePolicy::TrapAbort), 1024);
        assert_eq!(ishr_policy(-8, 1, 1, RuntimePolicy::TrapAbort), -4);
        assert_eq!(int_abs_policy(-42, 1, RuntimePolicy::TrapAbort), 42);
        check_unpack_len_policy(2, 2, 1, RuntimePolicy::TrapAbort);
    }

    #[test]
    fn show_core_supports_mut_ref_and_mut_slice() {
        struct Buf {
            data: [u8; 64],
            len: usize,
        }
        impl fmt::Write for Buf {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                let bytes = s.as_bytes();
                if self.len + bytes.len() > self.data.len() {
                    return Err(fmt::Error);
                }
                self.data[self.len..self.len + bytes.len()].copy_from_slice(bytes);
                self.len += bytes.len();
                Ok(())
            }
        }
        let mut arr = [1i64, 2, 3];
        let mut_slice: &mut [i64] = &mut arr;
        let mut buf = Buf {
            data: [0; 64],
            len: 0,
        };
        mut_slice.show_core_top(&mut buf).unwrap();
        assert_eq!(core::str::from_utf8(&buf.data[..buf.len]), Ok("[1, 2, 3]"));
    }

    #[test]
    #[should_panic(expected = "hooked:42:boom")]
    fn exit101_hook_is_invoked_by_fail_core() {
        fn hook(line: u32, message: &str) -> ! {
            panic!("hooked:{line}:{message}");
        }
        register_exit101_hook(hook);
        fail_core(
            RuntimePolicy::Exit101,
            RuntimeErrorKind::UserFail,
            42,
            "boom",
        );
    }
}
