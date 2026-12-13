//! Помощники сгенерированного кода: арифметика с проверками, остановка с номером строки, таймер.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub use crate::rect::{
    LoopRectCache, count_in_rect_point, count_in_rect_point_box, count_in_rect_set,
    count_in_rect_set_box, count_in_rect_slice, count_in_rect_slice_box, in_rect_point,
    in_rect_point_box, in_rect_set, in_rect_set_box, in_rect_slice, in_rect_slice_box,
};

static PROGRAM: OnceLock<&'static str> = OnceLock::new();

/// Имя программы для сообщений во время выполнения.
pub fn set_program(name: &'static str) {
    let _ = PROGRAM.set(name);
    aoclang_rt_std::vis::set_section("common");
}

fn program() -> &'static str {
    PROGRAM.get().copied().unwrap_or("aoc")
}

pub use aoclang_rt_alloc::rt::{
    StepRange, blocks, dict_entry_mut, dict_from, dict_get_lazy, dict_insert, find_str, in_dict,
    in_list, in_range, in_set, in_str, max_val, min_val, set_from, sign_float, slice_list,
    slice_str, str_add, try_check_alloc, try_repeat_count_for, try_resolve_index,
    try_vec_with_capacity,
};
#[cfg(test)]
use aoclang_rt_alloc::rt::{range, stepped_bounds};
pub(crate) use aoclang_rt_alloc::rt::{
    try_dict_at, try_dict_at_mut, try_ishl, try_ishr, try_nums, try_range_vec, try_repeat_str,
    try_step_range, try_step_range_vec,
};
pub use aoclang_rt_alloc::{
    LocalFunc0, LocalFunc1, LocalFunc2, LocalFunc3, LocalFunc4, LocalFunc5, LocalFunc6, LocalFunc7,
    LocalFunc8, LocalFunc9, LocalFunc10, LocalFunc11, LocalFunc12, MAX_NATIVE_ALLOC_BYTES,
    SyncFunc0, SyncFunc1, SyncFunc2, SyncFunc3, SyncFunc4, SyncFunc5, SyncFunc6, SyncFunc7,
    SyncFunc8, SyncFunc9, SyncFunc10, SyncFunc11, SyncFunc12, max_single_alloc_bytes,
    set_max_single_alloc_bytes,
};
pub use aoclang_rt_core::{
    RuntimeErrorKind, RuntimePolicy, checked_add_i8, checked_add_i16, checked_add_i32,
    checked_add_i64, checked_add_i128, checked_add_isize, checked_add_u8, checked_add_u16,
    checked_add_u32, checked_add_u64, checked_add_u128, checked_add_usize, checked_mul_i8,
    checked_mul_i16, checked_mul_i32, checked_mul_i64, checked_mul_i128, checked_mul_isize,
    checked_mul_u8, checked_mul_u16, checked_mul_u32, checked_mul_u64, checked_mul_u128,
    checked_mul_usize, checked_neg_i8, checked_neg_i16, checked_neg_i32, checked_neg_i64,
    checked_neg_i128, checked_neg_isize, checked_neg_u8, checked_neg_u16, checked_neg_u32,
    checked_neg_u64, checked_neg_u128, checked_neg_usize, checked_sub_i8, checked_sub_i16,
    checked_sub_i32, checked_sub_i64, checked_sub_i128, checked_sub_isize, checked_sub_u8,
    checked_sub_u16, checked_sub_u32, checked_sub_u64, checked_sub_u128, checked_sub_usize,
    div_trunc_i8, div_trunc_i16, div_trunc_i32, div_trunc_i64, div_trunc_i128, div_trunc_isize,
    idiv_i8, idiv_i16, idiv_i32, idiv_i128, idiv_isize, imod_i8, imod_i16, imod_i32, imod_i128,
    imod_isize, rem_trunc_i8, rem_trunc_i16, rem_trunc_i32, rem_trunc_i64, rem_trunc_i128,
    rem_trunc_isize, udiv_u8, udiv_u16, udiv_u32, udiv_u64, udiv_u128, udiv_usize, urem_u8,
    urem_u16, urem_u32, urem_u64, urem_u128, urem_usize,
};
pub use aoclang_rt_std::{
    SyncMutFunc0, SyncMutFunc1, SyncMutFunc2, SyncMutFunc3, SyncMutFunc4, SyncMutFunc5,
    SyncMutFunc6, SyncMutFunc7, SyncMutFunc8, SyncMutFunc9, SyncMutFunc10, SyncMutFunc11,
    SyncMutFunc12, fpow,
};
use aoclang_rt_std::{try_fdiv, try_fmod};

/// Останавливает программу с сообщением и номером строки в блоке `aoc!`.
pub fn fail(line: u32, message: impl std::fmt::Display) -> ! {
    fail_kind(RuntimeErrorKind::UserFail, line, message)
}

/// Останавливает программу с классификатором ошибки и номером строки.
pub fn fail_kind(kind: RuntimeErrorKind, line: u32, message: impl core::fmt::Display) -> ! {
    aoclang_rt_std::fail_with_policy(RuntimePolicy::Exit101, kind, line, program(), message)
}

/// Ошибка при реентерабельном вызове замыкания, изменяющего захваченное состояние.
pub fn reentrant_borrow_fail(line: u32) -> ! {
    fail_kind(
        RuntimeErrorKind::ReentrantBorrow,
        line,
        "реентерабельный вызов замыкания, изменяющего общие переменные",
    )
}

pub fn check_unpack_len(actual: usize, expected: usize, line: u32) {
    if actual != expected {
        fail(
            line,
            format!("список нельзя разобрать на {expected} части: в нём {actual}"),
        );
    }
}

/// Деление нацело вниз, как в Python: `-7 / 2` — это `-4`.
pub fn idiv(a: i64, b: i64, line: u32) -> i64 {
    aoclang_rt_core::try_idiv_i64(a, b).unwrap_or_else(|(msg, _)| fail(line, msg))
}

/// Остаток со знаком делителя, как в Python: `-7 % 3` — это `2`.
pub fn imod(a: i64, b: i64, line: u32) -> i64 {
    aoclang_rt_core::try_imod_i64(a, b).unwrap_or_else(|(msg, _)| fail(line, msg))
}

pub fn int_abs(value: i64, line: u32) -> i64 {
    value
        .checked_abs()
        .unwrap_or_else(|| fail(line, "abs: результат не помещается в целое число"))
}

/// Верхняя граница исключается: i64::MAX при переходе к f64 округляется до 2^63.
pub fn rounded_int(value: f64, line: u32) -> i64 {
    if !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&value) {
        fail(line, "результат округления не помещается в целое число");
    }
    value as i64
}

/// Деление дробных чисел: деление на ноль останавливает программу.
pub fn fdiv(a: f64, b: f64, line: u32) -> f64 {
    try_fdiv(a, b).unwrap_or_else(|message| fail(line, message))
}

/// Остаток со знаком делителя для дробных: `-7.5 % 2` — это `0.5`.
pub fn fmod(a: f64, b: f64, line: u32) -> f64 {
    try_fmod(a, b).unwrap_or_else(|message| fail(line, message))
}

fn try_ipow(a: i64, b: i64) -> Result<i64, &'static str> {
    aoclang_rt_core::try_ipow(a, b).map_err(|(msg, _)| msg)
}

/// `a ** b` для целых: отрицательная степень допустима только у `1` и `-1`.
pub fn ipow(a: i64, b: i64, line: u32) -> i64 {
    try_ipow(a, b).unwrap_or_else(|message| fail(line, message))
}

use std::collections::BTreeMap;

/// Элемент списка по индексу языка: отрицательные считаются с конца, выход за границы останавливает.
pub fn at<T>(xs: &[T], index: impl TryInto<i64>, line: u32) -> &T {
    let idx = try_resolve_index(xs.len(), index)
        .unwrap_or_else(|message| fail_kind(RuntimeErrorKind::IndexOutOfBounds, line, message));
    &xs[idx]
}

/// То же для записи: `xs[i] = v`.
pub fn at_mut<T>(xs: &mut [T], index: impl TryInto<i64>, line: u32) -> &mut T {
    let idx = try_resolve_index(xs.len(), index)
        .unwrap_or_else(|message| fail_kind(RuntimeErrorKind::IndexOutOfBounds, line, message));
    &mut xs[idx]
}

/// Символ строки по индексу языка.
pub fn char_at(text: &str, index: impl TryInto<i64>, line: u32) -> char {
    aoclang_rt_alloc::rt::try_char_at(text, index).unwrap_or_else(|message| fail(line, message))
}

/// Значение словаря по ключу; отсутствие ключа останавливает программу.
pub fn dict_at<'a, K: Ord + std::fmt::Debug, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a V {
    try_dict_at(map, key).unwrap_or_else(|message| fail(line, message))
}

/// Изменяемая ссылка на значение словаря по ключу; отсутствие ключа останавливает программу.
pub fn dict_at_mut<'a, K: Ord + std::fmt::Debug, V>(
    map: &'a mut BTreeMap<K, V>,
    key: &K,
    line: u32,
) -> &'a mut V {
    try_dict_at_mut(map, key).unwrap_or_else(|message| fail(line, message))
}

/// Разыменование необязательного значения оператором `!`.
pub fn unwrap_opt<T>(opt: Option<T>, line: u32) -> T {
    opt.unwrap_or_else(|| fail(line, "разыменование null через «!»"))
}

/// Побитовый сдвиг влево `a << b`; допустим сдвиг в диапазоне `0..64`.
pub fn ishl(a: i64, b: i64, line: u32) -> i64 {
    try_ishl(a, b).unwrap_or_else(|message| fail(line, message))
}

/// Побитовый сдвиг вправо `a >> b` (арифметический); допустим сдвиг в диапазоне `0..64`.
pub fn ishr(a: i64, b: i64, line: u32) -> i64 {
    try_ishr(a, b).unwrap_or_else(|message| fail(line, message))
}

/// Проверяет, что выделение `count` элементов типа `T` (+ `extra_bytes`) укладывается в лимит
/// памяти нативного рантайма и `usize`, иначе останавливает программу с номером строки.
pub fn check_alloc_at<T>(count: u128, extra_bytes: u128, op: &str, line: u32) -> usize {
    try_check_alloc::<T>(count, extra_bytes, op).unwrap_or_else(|message| fail(line, message))
}

pub fn char_range_vec_at(start: char, stop: char, inclusive: bool, line: u32) -> Vec<char> {
    aoclang_rt_alloc::rt::try_char_range_vec(start, stop, inclusive)
        .unwrap_or_else(|msg| fail(line, msg))
}

/// Список целых диапазона `start..stop` или `start..=stop` с контролем памяти и строкой.
pub fn range_vec_at(start: i64, stop: i64, inclusive: bool, line: u32) -> Vec<i64> {
    try_range_vec(start, stop, inclusive).unwrap_or_else(|message| fail(line, message))
}

/// Список целых диапазона `start..stop` или `start..=stop`.
pub fn range_vec(start: i64, stop: i64, inclusive: bool) -> Vec<i64> {
    range_vec_at(start, stop, inclusive, 0)
}

/// Ни одна ветка `match` не совпала.
pub fn match_failed(line: u32) -> ! {
    fail(line, "ни один вариант match не подошёл")
}

pub fn step_range(start: i64, stop: i64, step: i64, line: u32) -> StepRange {
    try_step_range(start, stop, step).unwrap_or_else(|message| fail(line, message))
}

/// Список целых `range(start, stop, step)` с проверкой шага и лимита памяти.
pub fn step_range_vec(start: i64, stop: i64, step: i64, line: u32) -> Vec<i64> {
    try_step_range_vec(start, stop, step).unwrap_or_else(|message| fail(line, message))
}

pub fn slice_list_step<T: Clone>(
    xs: &[T],
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> Vec<T> {
    if step == 0 {
        fail(line, "срез: шаг не может быть равен нулю");
    }
    aoclang_rt_alloc::rt::slice_list_step(xs, start, stop, step, line)
}

pub fn slice_str_step(
    text: &str,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
    line: u32,
) -> String {
    if step == 0 {
        fail(line, "срез: шаг не может быть равен нулю");
    }
    aoclang_rt_alloc::rt::slice_str_step(text, start, stop, step, line)
}

/// Все целые числа текста со знаком, в порядке появления.
pub fn nums(text: &str, line: u32) -> Vec<i64> {
    try_nums(text).unwrap_or_else(|message| fail(line, message))
}

/// Повторение строки `count` раз с проверкой итогового размера в байтах и номером строки.
pub fn repeat_str_at(text: &str, count: i64, line: u32) -> String {
    try_repeat_str(text, count).unwrap_or_else(|message| fail(line, message))
}

/// Число повторов строки или списка с проверкой лимита памяти и номером строки.
pub fn repeat_count_at(n: i64, line: u32) -> usize {
    try_repeat_count_for::<u8>(n).unwrap_or_else(|message| fail(line, message))
}

/// Число повторов строки или списка: отрицательное считается нулём.
pub fn repeat_count(n: i64) -> usize {
    repeat_count_at(n, 0)
}

/// Код первого символа строки; пустая строка останавливает программу.
pub fn code_str(text: &str, line: u32) -> i64 {
    aoclang_rt_alloc::rt::try_code_str(text).unwrap_or_else(|message| fail(line, message))
}

/// Символ по коду; вне диапазона Unicode останавливает программу.
pub fn chr(code: i64, line: u32) -> char {
    aoclang_rt_alloc::rt::try_chr(code).unwrap_or_else(|message| fail(line, message))
}

pub fn parse_int(text: &str, line: u32) -> i64 {
    aoclang_rt_alloc::rt::try_parse_int(text).unwrap_or_else(|message| fail(line, message))
}

pub fn parse_float(text: &str, line: u32) -> f64 {
    aoclang_rt_alloc::rt::try_parse_float(text).unwrap_or_else(|message| fail(line, message))
}

/// Тело функции закончилось, а значения нет.
pub fn no_return(function: &str, line: u32) -> ! {
    fail(
        line,
        format!("функция «{function}» закончилась, не вернув значение"),
    )
}

/// Не выполненный `assert`; текст сообщения собирается только при неудаче.
pub fn assert_failed(line: u32, detail: impl FnOnce() -> String) -> ! {
    let detail = detail();
    if detail.is_empty() {
        fail(line, "assert не выполнено")
    } else {
        fail(line, format!("assert не выполнено: {detail}"))
    }
}

/// Продолжительность в текст: `0.4 ms`, `12.50 s`.
pub fn fmt_elapsed(elapsed: Duration) -> String {
    let ms = elapsed.as_secs_f64() * 1000.0;
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{ms:.1} ms")
    }
}

/// Запускает одну часть, если выбрана `AOC_PART` (пусто — все), и печатает время в поток ошибок.
/// Часть получает собственную копию общих значений.
pub fn run_part<C>(common: &C, label: &str, number: u8, part: impl FnOnce(&mut C))
where
    C: Clone,
{
    run_selected(
        std::env::var("AOC_PART").ok().as_deref(),
        common,
        label,
        number,
        part,
    );
}

/// Выбор части по значению `AOC_PART`: пусто — все; «1» или «2» — только она; иначе — ошибка запуска
/// (молча ничего не делать было бы хуже: решающий не узнал бы, что часть не считалась).
fn part_selected(wanted: Option<&str>, number: u8) -> Result<bool, String> {
    match wanted {
        None | Some("") => Ok(true),
        Some(wanted @ ("1" | "2")) => Ok(wanted == number.to_string()),
        Some(wanted) => Err(format!(
            "AOC_PART={wanted}: части с таким номером нет; укажите 1 или 2"
        )),
    }
}

/// `wanted` — значение `AOC_PART`; возвращает `false`, если часть не выбрана.
pub(crate) fn run_selected<C>(
    wanted: Option<&str>,
    common: &C,
    label: &str,
    number: u8,
    part: impl FnOnce(&mut C),
) -> bool
where
    C: Clone,
{
    match part_selected(wanted, number) {
        Ok(true) => {}
        Ok(false) => return false,
        Err(message) => {
            eprintln!("aoc! {}: {message}", program());
            aoclang_rt_std::vis::flush();
            std::process::exit(101)
        }
    }
    aoclang_rt_std::vis::set_section(match number {
        1 => "part1",
        2 => "part2",
        _ => "main",
    });
    let start = Instant::now();
    let mut own = common.clone();
    part(&mut own);
    eprintln!("{label}: {}", fmt_elapsed(start.elapsed()));
    true
}

macro_rules! define_func_types {
    ($(($Trait:ident, $Struct:ident $(, ($arg:ident, $T:ident))*)),* $(,)?) => {
        $(
            pub trait $Trait<$($T,)* R> {
                #[allow(clippy::too_many_arguments)]
                fn call(&mut self $(, $arg: &$T)*) -> R;
                fn clone_box(&self) -> Box<dyn $Trait<$($T,)* R>>;
            }

            impl<$($T,)* R, F> $Trait<$($T,)* R> for F
            where
                F: FnMut($(&$T),*) -> R + Clone + 'static,
            {
                #[allow(clippy::too_many_arguments)]
                fn call(&mut self $(, $arg: &$T)*) -> R {
                    (self)($($arg),*)
                }

                fn clone_box(&self) -> Box<dyn $Trait<$($T,)* R>> {
                    Box::new(self.clone())
                }
            }

            pub struct $Struct<$($T: 'static,)* R: 'static>(
                std::cell::RefCell<Box<dyn $Trait<$($T,)* R>>>,
            );

            impl<$($T: 'static,)* R: 'static> $Struct<$($T,)* R> {
                pub fn new<F>(f: F) -> Self
                where
                    F: FnMut($(&$T),*) -> R + Clone + 'static,
                {
                    Self(std::cell::RefCell::new(Box::new(f)))
                }

                pub fn empty() -> Self {
                    Self::new(|$(_: &$T),*| -> R {
                        unreachable!("вызов неинициализированной стрелочной функции")
                    })
                }

                #[allow(clippy::too_many_arguments)]
                pub fn call(&self $(, $arg: &$T)*) -> R {
                    match self.0.try_borrow_mut() {
                        Ok(mut f) => f.call($($arg),*),
                        Err(_) => fail_kind(
                            RuntimeErrorKind::ReentrantBorrow,
                            0,
                            "реентерабельный вызов замыкания, изменяющего общие переменные",
                        ),
                    }
                }
            }

            impl<$($T: 'static,)* R: 'static> Clone for $Struct<$($T,)* R> {
                fn clone(&self) -> Self {
                    match self.0.try_borrow() {
                        Ok(guard) => Self(std::cell::RefCell::new(guard.clone_box())),
                        Err(_) => reentrant_borrow_fail(0),
                    }
                }
            }

            impl<$($T: 'static,)* R: 'static> core::fmt::Debug for $Struct<$($T,)* R> {
                fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                    f.write_str("<fn>")
                }
            }

            impl<$($T: 'static,)* R: 'static> aoclang_rt_core::ShowCore for $Struct<$($T,)* R> {
                fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
                    out.write_str("<fn>")
                }
            }

            impl<$($T: 'static,)* R: 'static> aoclang_rt_alloc::Show for $Struct<$($T,)* R> {
                fn show(&self, out: &mut String) {
                    out.push_str("<fn>");
                }
            }
        )*
    };
}

define_func_types! {
    (CloneFn0, Func0),
    (CloneFn1, Func1, (a0, T0)),
    (CloneFn2, Func2, (a0, T0), (a1, T1)),
    (CloneFn3, Func3, (a0, T0), (a1, T1), (a2, T2)),
    (CloneFn4, Func4, (a0, T0), (a1, T1), (a2, T2), (a3, T3)),
    (CloneFn5, Func5, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4)),
    (CloneFn6, Func6, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5)),
    (CloneFn7, Func7, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6)),
    (CloneFn8, Func8, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7)),
    (CloneFn9, Func9, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8)),
    (CloneFn10, Func10, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9)),
    (CloneFn11, Func11, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10)),
    (CloneFn12, Func12, (a0, T0), (a1, T1), (a2, T2), (a3, T3), (a4, T4), (a5, T5), (a6, T6), (a7, T7), (a8, T8), (a9, T9), (a10, T10), (a11, T11)),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_rounds_down_and_remainder_follows_the_divisor() {
        // таблица из Python: (a, b, a // b, a % b)
        for (a, b, quotient, remainder) in [
            (7, 2, 3, 1),
            (-7, 2, -4, 1),
            (7, -2, -4, -1),
            (-7, -2, 3, -1),
            (7, 3, 2, 1),
            (-7, 3, -3, 2),
            (7, -3, -3, -2),
            (-7, -3, 2, -1),
            (6, 3, 2, 0),
            (-6, 3, -2, 0),
        ] {
            assert_eq!(idiv(a, b, 1), quotient, "{a} / {b}");
            assert_eq!(imod(a, b, 1), remainder, "{a} % {b}");
            assert_eq!(
                a,
                b * quotient + remainder,
                "{a} = {b} * {quotient} + {remainder}"
            );
        }
        assert_eq!(fmod(-7.5, 2.0, 1), 0.5);
        assert_eq!(fmod(7.5, -2.0, 1), -0.5);
    }

    #[test]
    fn powers() {
        assert_eq!(ipow(2, 10, 1), 1024);
        assert_eq!(ipow(-2, 3, 1), -8);
        assert_eq!(ipow(1, -5, 1), 1);
        assert_eq!(ipow(-1, -4, 1), 1);
        assert_eq!(ipow(-1, -3, 1), -1);
        assert_eq!(ipow(1, i64::MAX, 1), 1);
        assert_eq!(ipow(0, 0, 1), 1);
        assert_eq!(ipow(0, i64::MAX, 1), 0);
        assert_eq!(ipow(-1, 1i64 << 40, 1), 1);
        assert_eq!(ipow(-1, (1i64 << 40) + 1, 1), -1);
        assert_eq!(ipow(-2, 63, 1), i64::MIN);
        assert_eq!(
            try_ipow(2, 1i64 << 32),
            Err("переполнение при возведении в степень")
        );
        assert_eq!(
            try_ipow(2, 63),
            Err("переполнение при возведении в степень")
        );
        assert_eq!(
            try_ipow(2, -1),
            Err("целое число нельзя возвести в отрицательную степень")
        );
        assert_eq!(fpow(2.0, 0.5), 2f64.sqrt());
    }

    #[test]
    fn float_div_and_mod_precision_and_zero() {
        assert_eq!(fdiv(7.5, 2.0, 1), 3.75);
        assert_eq!(try_fdiv(1.0, 0.0), Err("деление на ноль"));
        assert_eq!(try_fdiv(1.0, -0.0), Err("деление на ноль"));
        assert_eq!(try_fmod(1.0, 0.0), Err("деление на ноль"));
        assert_eq!(fmod(1e20, 3.0, 1), 1.0);
        assert_eq!(fmod(1e17, 3.0, 1), 1.0);
        assert_eq!(fmod(-1e-17, 1.0, 1), 0.0);
    }

    #[test]
    fn dict_mut_and_nums_bounds() {
        let mut map = BTreeMap::from([(String::from("a"), vec![1i64])]);
        dict_at_mut(&mut map, &String::from("a"), 1).push(2);
        assert_eq!(map["a"], vec![1, 2]);
        assert_eq!(
            try_dict_at_mut(&mut map, &String::from("b")),
            Err("в словаре нет ключа \"b\"".to_string())
        );

        assert_eq!(
            nums("-9223372036854775808 9223372036854775807", 1),
            vec![i64::MIN, i64::MAX]
        );
        assert_eq!(nums("x=-9223372036854775808, 2-4", 1), vec![i64::MIN, 2, 4]);
        assert!(try_nums("9223372036854775808").is_err());
        assert!(try_nums("-9223372036854775809").is_err());
        assert!(try_nums("1-9223372036854775808").is_err());
    }

    #[test]
    fn elapsed_text() {
        assert_eq!(fmt_elapsed(Duration::from_micros(400)), "0.4 ms");
        assert_eq!(fmt_elapsed(Duration::from_nanos(100)), "0.0 ms");
        assert_eq!(fmt_elapsed(Duration::from_millis(12_500)), "12.50 s");
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_int("42", 1), 42);
        assert_eq!(parse_int(" -7\n", 1), -7);
        assert_eq!(parse_float("2.5", 1), 2.5);
        assert_eq!(repeat_count(-3), 0);
        assert_eq!(repeat_count(5), 5);
    }

    #[test]
    fn a_part_gets_its_own_copy_and_runs_only_when_selected() {
        let common = vec![1i64];
        let mut seen = Vec::new();
        let mut run = |wanted: Option<&str>, number: u8| {
            run_selected(
                wanted,
                &common,
                "test-part",
                number,
                |own: &mut Vec<i64>| {
                    own.push(2);
                    seen.push(own.clone());
                },
            )
        };
        assert!(run(None, 1));
        assert!(run(Some(""), 2));
        assert!(run(Some("2"), 2));
        assert!(!run(Some("1"), 2));
        assert_eq!(seen, vec![vec![1, 2], vec![1, 2], vec![1, 2]]);
        assert_eq!(common, vec![1]);
    }

    #[test]
    fn an_unknown_part_number_is_an_error() {
        assert_eq!(part_selected(None, 1), Ok(true));
        assert_eq!(part_selected(Some(""), 2), Ok(true));
        assert_eq!(part_selected(Some("2"), 1), Ok(false));
        assert_eq!(part_selected(Some("2"), 2), Ok(true));
        let error = part_selected(Some("3"), 1).expect_err("части 3 нет");
        assert!(
            error.starts_with("AOC_PART=3: части с таким номером нет"),
            "{error}"
        );
    }

    #[test]
    fn unwrap_lazy_dict_shifts_and_ranges() {
        assert_eq!(unwrap_opt(Some(42), 1), 42);

        let mut calls = 0;
        let map = BTreeMap::from([(String::from("a"), vec![1i64, 2])]);
        let hit = dict_get_lazy(&map, &String::from("a"), || {
            calls += 1;
            vec![99]
        });
        assert_eq!(hit, vec![1, 2]);
        assert_eq!(calls, 0);
        let miss = dict_get_lazy(&map, &String::from("b"), || {
            calls += 1;
            vec![99]
        });
        assert_eq!(miss, vec![99]);
        assert_eq!(calls, 1);

        let mut m2 = BTreeMap::from([(String::from("k"), 10i64)]);
        let mut entry_calls = 0;
        *dict_entry_mut(&mut m2, String::from("k"), || {
            entry_calls += 1;
            0
        }) += 5;
        assert_eq!(m2["k"], 15);
        assert_eq!(entry_calls, 0);
        *dict_entry_mut(&mut m2, String::from("new"), || {
            entry_calls += 1;
            7
        }) += 3;
        assert_eq!(m2["new"], 10);
        assert_eq!(entry_calls, 1);

        assert_eq!(ishl(1, 0, 1), 1);
        assert_eq!(ishl(1, 10, 1), 1024);
        assert_eq!(ishl(1, 63, 1), i64::MIN);
        assert!(try_ishl(1, -1).is_err());
        assert!(try_ishl(1, 64).is_err());

        assert_eq!(ishr(1024, 10, 1), 1);
        assert_eq!(ishr(-8, 1, 1), -4);
        assert_eq!(ishr(-1, 63, 1), -1);
        assert_eq!(ishr(1, 0, 1), 1);
        assert!(try_ishr(1, -1).is_err());
        assert!(try_ishr(1, 64).is_err());

        assert_eq!(range_vec(0, 4, false), vec![0, 1, 2, 3]);
        assert_eq!(range_vec(0, 4, true), vec![0, 1, 2, 3, 4]);
        assert_eq!(range_vec(4, 4, false), Vec::<i64>::new());
        assert_eq!(range_vec(4, 4, true), vec![4]);
        assert_eq!(range_vec(5, 2, false), Vec::<i64>::new());
        assert_eq!(range_vec(5, 2, true), Vec::<i64>::new());
        assert_eq!(range_vec(i64::MAX, i64::MAX, true), vec![i64::MAX]);

        assert!(in_range(0, 0, 5, false));
        assert!(in_range(4, 0, 5, false));
        assert!(!in_range(5, 0, 5, false));
        assert!(!in_range(-1, 0, 5, false));
        assert!(in_range(5, 0, 5, true));
        assert!(!in_range(6, 0, 5, true));
        assert!(!in_range(3, 5, 2, true));
        assert!(!in_range(5, 5, 5, false));
        assert!(in_range(5, 5, 5, true));
    }

    #[test]
    fn repeat_count_handles_nonpositive_and_valid_counts() {
        assert_eq!(repeat_count(0), 0);
        assert_eq!(repeat_count(-1), 0);
        assert_eq!(repeat_count(i64::MIN), 0);
        assert_eq!(repeat_count(7), 7);
    }

    #[test]
    fn stepped_slices_and_step_ranges() {
        let xs = vec![10, 20, 30, 40, 50];
        assert_eq!(slice_list_step(&xs, None, None, 2, 1), vec![10, 30, 50]);
        assert_eq!(slice_list_step(&xs, Some(1), None, 2, 1), vec![20, 40]);
        assert_eq!(
            slice_list_step(&xs, None, None, -1, 1),
            vec![50, 40, 30, 20, 10]
        );
        assert_eq!(slice_list_step(&xs, Some(3), Some(0), -2, 1), vec![40, 20]);
        assert_eq!(slice_str_step("rgbrgbrgbr", Some(0), None, 3, 1), "rrrr");
        assert_eq!(slice_str_step("привет", None, None, -1, 1), "тевирп");
        assert_eq!(step_range(1, 10, 3, 1).collect::<Vec<_>>(), vec![1, 4, 7]);
        assert_eq!(step_range(5, 0, -2, 1).collect::<Vec<_>>(), vec![5, 3, 1]);
        assert_eq!(
            step_range(5, 5, -1, 1).collect::<Vec<_>>(),
            Vec::<i64>::new()
        );
    }

    #[test]
    fn alloc_guards_reject_huge_ranges_and_repeats() {
        assert!(try_repeat_count_for::<u8>(1i64 << 32).is_err());
        assert!(try_repeat_count_for::<i64>(1i64 << 30).is_err());
        assert_eq!(try_repeat_str("", 5_000_000_000).unwrap(), "");
        assert_eq!(try_repeat_str("ab", 3).unwrap(), "ababab");
        assert_eq!(
            try_repeat_str("abcd", 500_000_000).unwrap_err(),
            "repeat: превышен лимит памяти (1 ГиБ)"
        );
        assert!(try_range_vec(i64::MIN, i64::MAX, true).is_err());
        assert!(try_step_range_vec(0, 10, 0).is_err());
        assert!(try_step_range_vec(i64::MIN, i64::MAX, 1).is_err());
        assert_eq!(
            try_step_range_vec(i64::MIN, i64::MAX, i64::MAX).unwrap(),
            vec![i64::MIN, -1, i64::MAX - 1]
        );
    }

    #[test]
    fn u32_boundary_and_runtime_error_kind_checks() {
        // Симуляция 32-битных границ (>= 1i64 << 32) для индексации, срезов и выделений памяти.
        assert_eq!(try_resolve_index(5, 0), Ok(0));
        assert_eq!(try_resolve_index(5, -1), Ok(4));
        assert!(try_resolve_index(5, 1i64 << 32).is_err());
        assert!(try_resolve_index(5, -(1i64 << 32)).is_err());
        assert_eq!(range(5, Some(1i64 << 32), None), 5..5);
        assert_eq!(range(5, Some(-(1i64 << 32)), Some(1i64 << 32)), 0..5);
        assert_eq!(
            stepped_bounds(5, Some(-(1i64 << 32)), Some(1i64 << 32), 1i64 << 32),
            (0, 5, 1i128 << 32, 1)
        );
        assert!(try_check_alloc::<u8>(1u128 << 32, 0, "repeat").is_err());
        assert!(try_repeat_str("x", 1i64 << 32).is_err());

        // Все варианты RuntimeErrorKind доступны и Copy + Eq.
        let kinds = [
            RuntimeErrorKind::DivByZero,
            RuntimeErrorKind::Overflow,
            RuntimeErrorKind::IndexOutOfBounds,
            RuntimeErrorKind::MissingKey,
            RuntimeErrorKind::UnwrapNull,
            RuntimeErrorKind::MatchFailed,
            RuntimeErrorKind::UnpackLen,
            RuntimeErrorKind::AssertFailed,
            RuntimeErrorKind::NoReturn,
            RuntimeErrorKind::AllocLimit,
            RuntimeErrorKind::InputError,
            RuntimeErrorKind::UserFail,
            RuntimeErrorKind::ReentrantBorrow,
        ];
        assert_eq!(kinds.len(), 13);
        assert_eq!(kinds[0], RuntimeErrorKind::DivByZero);
    }

    #[test]
    fn reentrant_func_clone_routes_through_reentrant_borrow_fail() {
        const CHILD_ENV: &str = "AOC_TEST_REENTRANT_FUNC_CLONE";
        if std::env::var_os(CHILD_ENV).is_some() {
            use std::cell::RefCell;
            use std::rc::Rc;
            type FuncSlot = Rc<RefCell<Option<Rc<Func1<i64, i64>>>>>;
            let slot: FuncSlot = Rc::new(RefCell::new(None));
            let slot_cb = Rc::clone(&slot);
            let f = Rc::new(Func1::new(move |x: &i64| {
                let same = slot_cb.borrow().as_ref().unwrap().clone();
                let _c = (*same).clone();
                *x
            }));
            *slot.borrow_mut() = Some(Rc::clone(&f));
            let _ = f.call(&1);
            std::process::exit(0);
        }
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "--exact",
                "rt::tests::reentrant_func_clone_routes_through_reentrant_borrow_fail",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .expect("spawn child test");
        assert_eq!(output.status.code(), Some(101));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("реентерабельный вызов замыкания"),
            "{stderr}"
        );
    }
}
