//! Сквозная проверка языка: программы собираются и запускаются настоящим cargo.
//!
//! Все программы с ожидаемым ответом лежат в одном временном проекте (по бинарнику на программу),
//! поэтому пересобираются только изменившиеся. Вход для `input()` подаётся через `AOC_INPUT`.
//! Программы, которые обязаны не собраться, проверяются по одной отдельным `cargo check`.

mod cases;
mod support;

#[test]
fn programs_print_expected_output() {
    support::run_all(cases::PROGRAMS);
}

#[test]
fn broken_programs_do_not_compile() {
    support::reject_all(cases::BROKEN);
    support::reject_all(cases::RAVEL_BROKEN);
}

/// Новые возможности языка (синтаксис, шаблоны и стандартная библиотека в духе Ravel).
#[test]
fn ravel_features() {
    support::run_all(cases::RAVEL_PROGRAMS);
}

/// Регрессии по независимой рецензии — тем же стендом.
#[test]
fn review_regressions() {
    support::run_all(cases::REVIEW_PROGRAMS);
    support::reject_all(cases::REVIEW_BROKEN);
}

#[test]
fn revision_flow_and_patterns() {
    support::run_all(cases::revision_flow::PROGRAMS);
    support::reject_all(cases::revision_flow::BROKEN);
    support::run_all(cases::revision_patterns::PROGRAMS);
    support::reject_all(cases::revision_patterns::BROKEN);
}

#[test]
fn december_review_regressions() {
    support::run_all(cases::dec03::PROGRAMS);
    support::reject_all(cases::dec03::BROKEN);
}

#[test]
fn pipelines_and_ufcs() {
    support::run_all(cases::pipelines::PROGRAMS);
    support::reject_all(cases::pipelines::BROKEN);
}
