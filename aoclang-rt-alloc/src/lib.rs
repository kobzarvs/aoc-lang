//! Подсистема кучи (`#![no_std]` + `alloc`) для `aoclang`:
//! - `Show` и форматирование в `alloc::string::String` для всех примитивов, `Result<T, E>` и коллекций;
//! - контроль единичных аллокаций (`max_single_alloc_bytes`, `try_check_alloc`);
//! - замыкания уровней 2 и 3: `LocalFuncN` (`Rc<dyn Fn>`, без `RefCell`, реентерабельные)
//!   и `SyncFuncN` (`Arc<dyn Fn + Send + Sync>`).

#![no_std]

extern crate alloc;

pub mod rt;
pub mod seq;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write as _;
use core::sync::atomic::{AtomicU64, Ordering};

pub use aoclang_rt_core::{RuntimeErrorKind, RuntimePolicy, ShowCore};

/// Потолок памяти одной массовой аллокации по умолчанию (1 ГиБ).
pub const MAX_NATIVE_ALLOC_BYTES: u128 = 1u128 << 30;

static MAX_SINGLE_ALLOC_BYTES: AtomicU64 = AtomicU64::new(1u64 << 30);

/// Устанавливает глобальный лимит одной массовой аллокации (`u64::MAX` — без искусственного порога до `usize::MAX`).
pub fn set_max_single_alloc_bytes(bytes: u64) {
    MAX_SINGLE_ALLOC_BYTES.store(bytes, Ordering::Relaxed);
}

pub fn max_single_alloc_bytes() -> u128 {
    u128::from(MAX_SINGLE_ALLOC_BYTES.load(Ordering::Relaxed))
}

pub fn try_check_alloc<T>(count: u128, extra_bytes: u128, op: &str) -> Result<usize, String> {
    let elem_size = (core::mem::size_of::<T>().max(1)) as u128;
    let total = count
        .checked_mul(elem_size)
        .and_then(|bytes| bytes.checked_add(extra_bytes));
    let limit = max_single_alloc_bytes();
    if total.is_none_or(|bytes| bytes > limit) {
        return Err(format!("{op}: превышен лимит памяти (1 ГиБ)"));
    }
    usize::try_from(count).map_err(|_| format!("{op}: превышен лимит памяти (1 ГиБ)"))
}

pub fn try_vec_with_capacity<T>(cap: usize, op: &str) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    out.try_reserve_exact(cap)
        .map_err(|_| format!("{op}: не удалось выделить память"))?;
    Ok(out)
}

// ---------------------------------------------------------------- Show (alloc)

pub trait Show {
    /// Представление внутри контейнера.
    fn show(&self, out: &mut String);
    /// Печать самого значения.
    fn show_top(&self, out: &mut String) {
        self.show(out);
    }
}

/// Текст значения — так, как его напечатал бы `print`.
pub fn to_str(value: &dyn Show) -> String {
    let mut out = String::new();
    value.show_top(&mut out);
    out
}

pub fn quoted(text: &str, quote: char, out: &mut String) {
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' if quote == '"' => out.push_str("\\\""),
            '\'' if quote == '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out.push(quote);
}

macro_rules! impl_show_int {
    ($($ty:ty),* $(,)?) => {
        $(
            impl Show for $ty {
                fn show(&self, out: &mut String) {
                    let _ = write!(out, "{self}");
                }
            }
        )*
    };
}

impl_show_int!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

impl Show for f32 {
    fn show(&self, out: &mut String) {
        if self.is_finite() {
            let _ = write!(out, "{self:?}");
        } else if self.is_nan() {
            out.push_str("nan");
        } else if *self > 0.0 {
            out.push_str("inf");
        } else {
            out.push_str("-inf");
        }
    }
}

impl Show for f64 {
    fn show(&self, out: &mut String) {
        if self.is_finite() {
            let _ = write!(out, "{self:?}");
        } else if self.is_nan() {
            out.push_str("nan");
        } else if *self > 0.0 {
            out.push_str("inf");
        } else {
            out.push_str("-inf");
        }
    }
}

impl Show for bool {
    fn show(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" });
    }
}

impl Show for char {
    fn show(&self, out: &mut String) {
        quoted(&self.to_string(), '\'', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push(*self);
    }
}

impl Show for String {
    fn show(&self, out: &mut String) {
        quoted(self, '"', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl Show for str {
    fn show(&self, out: &mut String) {
        quoted(self, '"', out);
    }
    fn show_top(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl Show for () {
    fn show(&self, out: &mut String) {
        out.push_str("()");
    }
}

impl<T: Show + ?Sized> Show for &T {
    fn show(&self, out: &mut String) {
        (**self).show(out);
    }
    fn show_top(&self, out: &mut String) {
        (**self).show_top(out);
    }
}

impl<T: Show> Show for Option<T> {
    fn show(&self, out: &mut String) {
        match self {
            None => out.push_str("null"),
            Some(value) => value.show(out),
        }
    }
    fn show_top(&self, out: &mut String) {
        match self {
            None => out.push_str("null"),
            Some(value) => value.show_top(out),
        }
    }
}

impl<T: Show, E: Show> Show for Result<T, E> {
    fn show(&self, out: &mut String) {
        match self {
            Ok(v) => {
                out.push_str("Ok(");
                v.show(out);
                out.push(')');
            }
            Err(e) => {
                out.push_str("Err(");
                e.show(out);
                out.push(')');
            }
        }
    }
}

impl<T: Show> Show for [T] {
    fn show(&self, out: &mut String) {
        out.push('[');
        for (index, item) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            item.show(out);
        }
        out.push(']');
    }
}

impl<T: Show> Show for Vec<T> {
    fn show(&self, out: &mut String) {
        self.as_slice().show(out);
    }
}

impl<K: Show, V: Show> Show for BTreeMap<K, V> {
    fn show(&self, out: &mut String) {
        out.push('{');
        for (index, (key, value)) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            key.show(out);
            out.push_str(": ");
            value.show(out);
        }
        out.push('}');
    }
}

impl<T: Show> Show for BTreeSet<T> {
    fn show(&self, out: &mut String) {
        out.push('{');
        for (index, item) in self.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            item.show(out);
        }
        out.push('}');
    }
}

impl<A: Show> Show for (A,) {
    fn show(&self, out: &mut String) {
        out.push('(');
        self.0.show(out);
        out.push_str(",)");
    }
}

macro_rules! impl_show_for_tuple {
    ($($t:ident => $i:tt),*) => {
        impl<$($t: Show),*> Show for ($($t,)*) {
            fn show(&self, out: &mut String) {
                out.push('(');
                let mut first = true;
                $(
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    self.$i.show(out);
                )*
                out.push(')');
            }
        }
    };
}

impl_show_for_tuple!(A => 0, B => 1);
impl_show_for_tuple!(A => 0, B => 1, C => 2);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10);
impl_show_for_tuple!(A => 0, B => 1, C => 2, D => 3, E => 4, F => 5, G => 6, H => 7, I => 8, J => 9, K => 10, L => 11);

// ---------------------------------------------------------------- Замыкания Уровня 2 и Уровня 3

macro_rules! define_tiered_funcs {
    ($(($Local:ident, $Sync:ident $(, ($arg:ident, $T:ident))*)),* $(,)?) => {
        $(
            /// Замыкание Уровня 2 (однопоточное): `Rc<dyn Fn(...) -> R + 'a>` без `RefCell`.
            /// Реентерабельно и клонируется за O(1).
            pub struct $Local<'a $(, $T: 'a)*, R: 'a>(
                Rc<dyn Fn($(&$T),*) -> R + 'a>,
            );

            impl<'a $(, $T: 'a)*, R: 'a> Clone for $Local<'a $(, $T)*, R> {
                #[inline]
                fn clone(&self) -> Self {
                    Self(Rc::clone(&self.0))
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> $Local<'a $(, $T)*, R> {
                #[inline]
                pub fn new<F>(f: F) -> Self
                where
                    F: Fn($(&$T),*) -> R + 'a,
                {
                    Self(Rc::new(f))
                }

                /// Однопоточное замыкание из `FnMut` (только при мутации захваченных переменных).
                /// Использует `try_borrow_mut()` с передачей номера строки в обработчик.
                #[inline]
                pub fn new_mut_with<F>(on_reentrant: fn(u32) -> !, line: u32, f: F) -> Self
                where
                    F: FnMut($(&$T),*) -> R + 'a,
                {
                    let cell = core::cell::RefCell::new(f);
                    Self(Rc::new(move |$($arg: &$T),*| {
                        match cell.try_borrow_mut() {
                            Ok(mut guard) => (&mut *guard)($($arg),*),
                            Err(_) => on_reentrant(line),
                        }
                    }))
                }

                /// Однопоточное `FnMut`-замыкание со стандартной политикой паники `no_std`.
                #[inline]
                pub fn new_mut<F>(line: u32, f: F) -> Self
                where
                    F: FnMut($(&$T),*) -> R + 'a,
                {
                    fn panic_reentrant(line: u32) -> ! {
                        aoclang_rt_core::fail_core(
                            aoclang_rt_core::RuntimePolicy::Panic,
                            aoclang_rt_core::RuntimeErrorKind::ReentrantBorrow,
                            line,
                            "реентерабельный вызов замыкания, изменяющего захваченное состояние",
                        )
                    }
                    Self::new_mut_with(panic_reentrant, line, f)
                }

                pub fn empty() -> Self {
                    Self(Rc::new(|$(_: &$T),*| -> R {
                        unreachable!("вызов неинициализированной стрелочной функции")
                    }))
                }

                #[inline]
                #[allow(clippy::too_many_arguments)]
                pub fn call(&self $(, $arg: &$T)*) -> R {
                    (self.0)($($arg),*)
                }
            }

            /// Замыкание Уровня 3 (многопоточное/async): `Arc<dyn Fn(...) -> R + Send + Sync + 'a>`.
            pub struct $Sync<'a $(, $T: 'a)*, R: 'a>(
                Arc<dyn Fn($(&$T),*) -> R + Send + Sync + 'a>,
            );

            impl<'a $(, $T: 'a)*, R: 'a> Clone for $Sync<'a $(, $T)*, R> {
                #[inline]
                fn clone(&self) -> Self {
                    Self(Arc::clone(&self.0))
                }
            }

            impl<'a $(, $T: 'a)*, R: 'a> $Sync<'a $(, $T)*, R> {
                #[inline]
                pub fn new<F>(f: F) -> Self
                where
                    F: Fn($(&$T),*) -> R + Send + Sync + 'a,
                {
                    Self(Arc::new(f))
                }

                pub fn empty() -> Self {
                    Self(Arc::new(|$(_: &$T),*| -> R {
                        unreachable!("вызов неинициализированной потокобезопасной функции")
                    }))
                }

                #[inline]
                #[allow(clippy::too_many_arguments)]
                pub fn call(&self $(, $arg: &$T)*) -> R {
                    (self.0)($($arg),*)
                }
            }
        )*
    };
}

define_tiered_funcs! {
    (LocalFunc0, SyncFunc0),
    (LocalFunc1, SyncFunc1, (a0, T0)),
    (LocalFunc2, SyncFunc2, (a0, T0), (a1, T1)),
    (LocalFunc3, SyncFunc3, (a0, T0), (a1, T1), (a2, T2)),
    (LocalFunc4, SyncFunc4, (a0, T0), (a1, T1), (a2, T2), (a3, T3)),
    (LocalFunc5, SyncFunc5, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4)),
    (LocalFunc6, SyncFunc6, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5)),
    (LocalFunc7, SyncFunc7, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6)),
    (LocalFunc8, SyncFunc8, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7)),
    (LocalFunc9, SyncFunc9, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8)),
    (LocalFunc10, SyncFunc10, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9)),
    (LocalFunc11, SyncFunc11, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10)),
    (LocalFunc12, SyncFunc12, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10), (a11, T11)),
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn reentrant_local_func_works_without_refcell_panic() {
        let count = Rc::new(Cell::new(0i64));
        let f: LocalFunc1<'_, i64, i64> = LocalFunc1::new({
            let count = Rc::clone(&count);
            move |x: &i64| {
                count.set(count.get() + 1);
                if *x <= 0 { 0 } else { *x }
            }
        });
        // Реентерабельный / параллельный заём не паникует (нет RefCell)
        let f2 = f.clone();
        assert_eq!(f.call(&5), 5);
        assert_eq!(f2.call(&7), 7);
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn show_result_and_sized_ints() {
        let r: Result<u8, &str> = Ok(42u8);
        assert_eq!(to_str(&r), "Ok(42)");
        let e: Result<u8, &str> = Err("bad");
        assert_eq!(to_str(&e), "Err(\"bad\")");
        assert_eq!(
            to_str(&u128::MAX),
            "340282366920938463463374607431768211455"
        );
    }

    #[test]
    fn alloc_rt_and_seq_smoke() {
        let xs = rt::range_vec_at(1, 5, false, 1);
        assert_eq!(xs, alloc::vec![1, 2, 3, 4]);
        assert_eq!(*rt::at(&xs, -1, 1), 4);
        assert_eq!(rt::parse_int(" 42 ", 1), 42);
        assert_eq!(seq::sum_int(&xs), 10);
        assert_eq!(seq::sorted(&[3i64, 1, 2], false), alloc::vec![1, 2, 3]);
        assert_eq!(seq::bsearch(0, 100, |x| x * x >= 50), 8);
        assert_eq!(seq::join_any(&[1i64, 2, 3], ","), "1,2,3");
        let mut m = BTreeMap::new();
        rt::dict_insert(&mut m, String::from("a"), 7i64);
        assert_eq!(*rt::dict_at(&m, &String::from("a"), 1), 7);
    }
}
