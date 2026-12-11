//! Библиотека выполнения `aoclang`: фасад поверх `aoclang-rt-core`, `aoclang-rt-alloc`,
//! `aoclang-rt-std` и `aoclang-aoc`. Сгенерированный код AoC ссылается только на эту библиотеку.

pub use aoclang_aoc::{algo, bits, comb, geom, grid, input, rect, rt, seq, sim, text};
pub use aoclang_rt_alloc as rt_alloc;
pub use aoclang_rt_core as rt_core;
pub use aoclang_rt_std as rt_std;
pub use aoclang_rt_std as show;

pub use aoclang_aoc::{AABox, Ball, Bits, Grid, Line, Ray, RectIndex, Segment, VisScene, vis};
pub use aoclang_rt_std::{Show, dbg_concat, dbg_write, print, to_str};

#[cfg(feature = "macros")]
pub use aoclang_macros::{aoc, module, program, tests};
