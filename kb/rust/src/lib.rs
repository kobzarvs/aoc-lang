//! Проверенные шаблоны алгоритмов для олимпиадных задач (Advent of Code и подобных).
//!
//! Каждый шаблон покрыт тестами: `cargo test` в каталоге `kb/rust`.
//! Код в `../algorithms.md` вставляется из этих файлов скриптом `../tools/build.py`,
//! поэтому править нужно здесь, а не в документации.
//!
//! Как пользоваться: скопируйте нужную функцию в свой проект (зависимостей нет, только std).

pub mod dp;
pub mod graph;
pub mod grid;
pub mod interval;
pub mod math;
pub mod parse;
pub mod search;
pub mod seq;
pub mod sim;
