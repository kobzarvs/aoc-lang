//! Библиотека выполнения aoclang: печать, помощники сгенерированного кода, чтение ввода.
//! Сгенерированный код ссылается только на стандартную библиотеку и на эту библиотеку.

pub mod algo;
pub mod comb;
pub mod geom;
pub mod grid;
pub mod input;
pub mod rect;
pub mod rt;
pub mod seq;
pub mod show;
pub mod sim;
pub mod text;

pub use geom::{AABox, Ball, Line, Ray, Segment};
pub use grid::Grid;
pub use rect::RectIndex;

#[cfg(feature = "macros")]
pub use aoclang_macros::aoc;
pub use show::{Show, dbg_concat, dbg_write, print, to_str};
