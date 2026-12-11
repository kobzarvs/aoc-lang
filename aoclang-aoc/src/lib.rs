//! Доменная библиотека выполнения для профиля Advent of Code (`Profile::Aoc`):
//! чтение ввода, сетки, 2D/3D-геометрия, графы/поиск, комбинаторика и раннер `run_part`.

pub mod algo;
pub mod bits;
pub mod comb;
pub mod geom;
pub mod grid;
pub mod input;
pub mod rect;
pub mod rt;
pub mod seq;
pub mod sim;
pub mod text;

pub use aoclang_rt_std as show;
pub use aoclang_rt_std::vis;
pub use aoclang_rt_std::vis::VisScene;
pub use aoclang_rt_std::{Show, dbg_concat, dbg_write, print, to_str};
pub use bits::Bits;
pub use geom::{AABox, Ball, Line, Ray, Segment};
pub use grid::Grid;
pub use rect::RectIndex;
