//! Сквозная проверка языка: программы собираются и запускаются настоящим cargo.
//!
//! Все рабочие программы собираются одним инкрементальным `cargo build --bins` (через `OnceLock`,
//! без удаления `src/`) и запускаются параллельно. Все программы, которые обязаны не собраться,
//! проверяются одним пакетным `cargo check --bins --keep-going --message-format=json`.

mod cases;
mod support;

const ALL_PROGRAMS: &[&[support::Program]] = &[
    cases::PROGRAMS,
    cases::RAVEL_PROGRAMS,
    cases::REVIEW_PROGRAMS,
    cases::revision_flow::PROGRAMS,
    cases::revision_patterns::PROGRAMS,
    cases::dec03::PROGRAMS,
    cases::pipelines::PROGRAMS,
    cases::review_2026::PROGRAMS,
    cases::aoc_patterns_2026::PROGRAMS,
];

const ALL_BROKEN: &[&[support::Broken]] = &[
    cases::BROKEN,
    cases::RAVEL_BROKEN,
    cases::REVIEW_BROKEN,
    cases::revision_flow::BROKEN,
    cases::revision_patterns::BROKEN,
    cases::dec03::BROKEN,
    cases::pipelines::BROKEN,
    cases::review_2026::BROKEN,
    cases::aoc_patterns_2026::BROKEN,
];

fn built_programs() -> &'static support::BuiltPrograms {
    support::build_all_programs_once(ALL_PROGRAMS)
}

fn broken_batch() -> &'static support::BrokenBatch {
    support::check_all_broken_once(ALL_BROKEN)
}

#[test]
fn programs_print_expected_output() {
    support::run_built(built_programs(), cases::PROGRAMS);
}

#[test]
fn broken_programs_do_not_compile() {
    let batch = broken_batch();
    support::verify_broken(batch, cases::BROKEN);
    support::verify_broken(batch, cases::RAVEL_BROKEN);
}

/// Новые возможности языка (синтаксис, шаблоны и стандартная библиотека в духе Ravel).
#[test]
fn ravel_features() {
    support::run_built(built_programs(), cases::RAVEL_PROGRAMS);
}

/// Регрессии по независимой рецензии — тем же стендом.
#[test]
fn review_regressions() {
    support::run_built(built_programs(), cases::REVIEW_PROGRAMS);
    support::verify_broken(broken_batch(), cases::REVIEW_BROKEN);
}

#[test]
fn revision_flow_and_patterns() {
    let built = built_programs();
    let batch = broken_batch();
    support::run_built(built, cases::revision_flow::PROGRAMS);
    support::verify_broken(batch, cases::revision_flow::BROKEN);
    support::run_built(built, cases::revision_patterns::PROGRAMS);
    support::verify_broken(batch, cases::revision_patterns::BROKEN);
}

#[test]
fn december_review_regressions() {
    support::run_built(built_programs(), cases::dec03::PROGRAMS);
    support::verify_broken(broken_batch(), cases::dec03::BROKEN);
}

#[test]
fn pipelines_and_ufcs() {
    support::run_built(built_programs(), cases::pipelines::PROGRAMS);
    support::verify_broken(broken_batch(), cases::pipelines::BROKEN);
}

#[test]
fn review_2026_compiler_and_audit_regressions() {
    support::run_built(built_programs(), cases::review_2026::PROGRAMS);
    support::verify_broken(broken_batch(), cases::review_2026::BROKEN);
}

#[test]
fn aoc_patterns_2026_and_h07_regressions() {
    support::run_built(built_programs(), cases::aoc_patterns_2026::PROGRAMS);
    support::verify_broken(broken_batch(), cases::aoc_patterns_2026::BROKEN);
}
