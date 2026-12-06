//! Automated golden parity suite verifying that `aoclang-wasm` matches the native `aoclang`
//! compiler/runtime across all `Program` cases, all `Broken` compile-error cases, and all
//! `examples/src/bin/y*.rs` Advent of Code solutions.

use std::path::PathBuf;

mod support {
    #![allow(dead_code)]

    pub struct Program {
        pub name: &'static str,
        pub source: &'static str,
        pub input: &'static str,
        pub stdout: &'static str,
        pub part: &'static str,
        pub error: &'static str,
        pub no_input: bool,
    }

    impl Program {
        pub const fn new(name: &'static str, source: &'static str, stdout: &'static str) -> Self {
            Self {
                name,
                source,
                input: "",
                stdout,
                part: "",
                error: "",
                no_input: false,
            }
        }

        pub const fn with_input(
            name: &'static str,
            source: &'static str,
            input: &'static str,
            stdout: &'static str,
        ) -> Self {
            Self {
                name,
                source,
                input,
                stdout,
                part: "",
                error: "",
                no_input: false,
            }
        }

        pub const fn stops_with(mut self, error: &'static str) -> Self {
            self.error = error;
            self
        }

        pub const fn part(mut self, part: &'static str) -> Self {
            self.part = part;
            self
        }

        pub const fn missing_input(mut self) -> Self {
            self.no_input = true;
            self
        }
    }

    pub struct Broken {
        pub name: &'static str,
        pub source: &'static str,
        pub messages: &'static [&'static str],
    }
}

#[path = "../../aoclang-core/tests/cases/mod.rs"]
mod cases;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-wasm sits inside workspace root")
        .to_path_buf()
}

#[test]
fn golden_programs_match_wasm() {
    let groups: &[(&str, &[support::Program])] = &[
        ("core", cases::PROGRAMS),
        ("ravel", cases::RAVEL_PROGRAMS),
        ("review", cases::REVIEW_PROGRAMS),
        ("revision_flow", cases::revision_flow::PROGRAMS),
        ("revision_patterns", cases::revision_patterns::PROGRAMS),
        ("dec03", cases::dec03::PROGRAMS),
        ("pipelines", cases::pipelines::PROGRAMS),
        ("review_2026", cases::review_2026::PROGRAMS),
    ];

    let mut total = 0usize;
    let mut executed = 0usize;
    let mut skipped_no_input = 0usize;
    let mut failures = Vec::new();

    for (group_name, programs) in groups {
        for p in *programs {
            total += 1;
            if p.no_input {
                // Filesystem missing-file errors (`AOC_INPUT`) do not apply to the in-memory WASM API.
                skipped_no_input += 1;
                continue;
            }
            executed += 1;

            let part_filter = match p.part {
                "" => None,
                "1" => Some(1),
                "2" => Some(2),
                other => panic!("{group_name}::{}: unexpected part filter {other:?}", p.name),
            };

            let res = aoclang_wasm::run_program_part_result(
                p.name,
                p.source,
                p.input,
                part_filter,
                20_000_000,
            );

            if !res.diagnostics.is_empty() {
                failures.push(format!(
                    "{group_name}::{}: unexpected compile diagnostics: {:?}",
                    p.name, res.diagnostics
                ));
                continue;
            }

            let mut total_stdout = String::new();
            if let Some(setup_out) = &res.setup_output {
                total_stdout.push_str(setup_out);
            }
            if part_filter != Some(2)
                && let Some(p1) = &res.part1
            {
                total_stdout.push_str(&p1.output);
            }
            if part_filter != Some(1)
                && let Some(p2) = &res.part2
            {
                total_stdout.push_str(&p2.output);
            }

            if p.error.is_empty() {
                if !res.ok || res.runtime_error.is_some() {
                    failures.push(format!(
                        "{group_name}::{}: expected success, got runtime error: {:?}",
                        p.name, res.runtime_error
                    ));
                } else if total_stdout != p.stdout {
                    failures.push(format!(
                        "{group_name}::{}: stdout mismatch\n  expected: {:?}\n  actual:   {:?}",
                        p.name, p.stdout, total_stdout
                    ));
                }
            } else {
                if res.ok {
                    failures.push(format!(
                        "{group_name}::{}: expected runtime error {:?}, but succeeded with stdout {:?}",
                        p.name, p.error, total_stdout
                    ));
                } else {
                    let err_text = res.runtime_error.as_deref().unwrap_or("");
                    if !err_text.contains(p.error) {
                        failures.push(format!(
                            "{group_name}::{}: runtime error mismatch\n  expected substring: {:?}\n  actual:             {:?}",
                            p.name, p.error, err_text
                        ));
                    }
                    if !p.stdout.is_empty() && total_stdout != p.stdout {
                        failures.push(format!(
                            "{group_name}::{}: partial stdout mismatch\n  expected: {:?}\n  actual:   {:?}",
                            p.name, p.stdout, total_stdout
                        ));
                    }
                    if p.name == "zero_divisor" {
                        if total_stdout != "5\n" {
                            failures.push(format!(
                                "{group_name}::zero_divisor: expected partial stdout \"5\\n\", got {total_stdout:?}"
                            ));
                        }
                        if !res.part1.as_ref().is_some_and(|r| r.interrupted) {
                            failures.push(format!(
                                "{group_name}::zero_divisor: expected part1.interrupted == true"
                            ));
                        }
                    }
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} golden Program failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
    assert_eq!(skipped_no_input, 1, "only missing_input should be skipped");
    assert!(
        total >= 142 && executed >= 141,
        "expected >= 142 total (141 executed), got total={total}, executed={executed}"
    );
}

#[test]
fn golden_broken_rejected_by_check_program() {
    let groups: &[(&str, &[support::Broken])] = &[
        ("core", cases::BROKEN),
        ("ravel", cases::RAVEL_BROKEN),
        ("review", cases::REVIEW_BROKEN),
        ("revision_flow", cases::revision_flow::BROKEN),
        ("revision_patterns", cases::revision_patterns::BROKEN),
        ("dec03", cases::dec03::BROKEN),
        ("pipelines", cases::pipelines::BROKEN),
        ("review_2026", cases::review_2026::BROKEN),
    ];

    let mut total = 0usize;
    let mut failures = Vec::new();

    for (group_name, broken_cases) in groups {
        for b in *broken_cases {
            total += 1;
            let chk = aoclang_wasm::check_program_result("p", b.source);
            if chk.ok || chk.diagnostics.is_empty() {
                failures.push(format!(
                    "{group_name}::{}: expected compile failure {:?}, but check_program_result succeeded",
                    b.name, b.messages
                ));
                continue;
            }

            let rendered = chk
                .diagnostics
                .iter()
                .map(|d| {
                    if d.line > 0 {
                        format!("aoc! p, строка {}: {}", d.line, d.message)
                    } else {
                        format!("aoc! p: {}", d.message)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");

            for &expected_msg in b.messages {
                if !rendered.contains(expected_msg) {
                    failures.push(format!(
                        "{group_name}::{}: missing expected diagnostic substring\n  expected: {:?}\n  rendered: {:?}",
                        b.name, expected_msg, rendered
                    ));
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} golden Broken failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
    assert!(total >= 95, "expected >= 95 Broken cases, got {total}");
}

#[test]
fn examples_match_wasm() {
    const EXPECTED: &[(&str, &str)] = &[
        ("y2021d01", "7\n5\n"),
        ("y2022d01", "24000\n45000\n"),
        ("y2022d12", "31\n29\n"),
        ("y2020d03", "7\n336\n"),
        ("y2015d01", "0\n5\n"),
        ("y2021d06", "5934\n26984457539\n"),
        ("y2020d10", "35\n8\n"),
        ("y2021d02", "150\n900\n"),
        ("y2015d02", "717\n722\n"),
    ];

    let examples_dir = workspace_root().join("examples");
    for &(name, expected_stdout) in EXPECTED {
        let src_path = examples_dir.join("src/bin").join(format!("{name}.rs"));
        let input_path = examples_dir.join(format!("{name}.txt"));
        let source = std::fs::read_to_string(&src_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", src_path.display()));
        let input = std::fs::read_to_string(&input_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", input_path.display()));

        let res = aoclang_wasm::run_program_result(name, &source, &input, 50_000_000);
        assert!(
            res.ok,
            "{name} failed: diags={:?}, err={:?}",
            res.diagnostics, res.runtime_error
        );
        assert!(
            res.runtime_error.is_none(),
            "{name}: {:?}",
            res.runtime_error
        );

        let mut actual_stdout = String::new();
        if let Some(s) = &res.setup_output {
            actual_stdout.push_str(s);
        }
        if let Some(p1) = &res.part1 {
            actual_stdout.push_str(&p1.output);
        }
        if let Some(p2) = &res.part2 {
            actual_stdout.push_str(&p2.output);
        }
        assert_eq!(actual_stdout, expected_stdout, "{name}: stdout mismatch");
    }
}

#[test]
fn runtime_and_wasm_regression_parity_suite() {
    // End-to-end parity tests for Б1, Б8, NEW-B1, NEW-B2, NEW-B3, NEW-B5, А3/Б9/NEW-B4, А6/Б6, BOM
    type ParityCase = (
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
    );
    let cases: &[ParityCase] = &[
        (
            "new_b1_push_back_pop",
            "part1:\n    fn push_back(xs, v):\n        xs.append(v)\n    a = [1, 2, 3]\n    push_back(a, a.pop())\n    print(a)\n",
            "",
            Some("[1, 2, 3]\n"),
            None,
        ),
        (
            "new_b2_rect_cache_lambda_param",
            "part1:\n    groups = [[(0, 0)], [(5, 5)]]\n    for q in [((0, 0), (1, 1)), ((5, 5), (6, 6))]:\n        print(groups.map(pts => count_in_rect(pts, q[0], q[1])))\n",
            "",
            Some("[1, 0]\n[0, 1]\n"),
            None,
        ),
        (
            "new_b5_stateful_closure_comp",
            "common:\n    seen = set()\n    fn mark(x):\n        seen.add(x)\n        return len(seen)\npart1:\n    f = x => mark(x)\n    fs = [f for _ in 0..2]\n    print(fs[0](10), fs[1](10))\n",
            "",
            Some("1 1\n"),
            None,
        ),
        (
            "b1_bare_return_error",
            "part1:\n    fn f(x):\n        if x > 0:\n            return x\n        return\n    print(f(0))\n",
            "",
            None,
            Some("закончилась, не вернув значение"),
        ),
        (
            "b8_covered_len_overflow",
            "part1:\n    print(covered_len([(-9223372036854775807, 9223372036854775807)]))\n",
            "",
            None,
            Some("covered_len: суммарная длина не помещается в i64"),
        ),
        (
            "new_b3_manhattan_overflow",
            "part1:\n    print(manhattan((-6000000000000000000, 0), (6000000000000000000, 0)))\n",
            "",
            None,
            Some("manhattan: расстояние не помещается в i64"),
        ),
        (
            "bom_input_parity",
            "part1:\n    g = Grid(input())\n    print(g.w, g.h)\n",
            "\u{feff}ab\ncd\n",
            Some("2 2\n"),
            None,
        ),
        (
            "a6_sort_key_single_and_multi_element",
            "common:\n    hits = []\n    fn k(x):\n        hits.append(x)\n        return x\npart1:\n    xs = [3, 1, 2]\n    ys = sorted(xs, key=x => k(x))\n    xs.sort(key=x => k(x))\n    one = [42]\n    one.sort(key=x => k(x))\n    print(ys, xs, one, hits)\n",
            "",
            Some("[1, 2, 3] [1, 2, 3] [42] [3, 1, 2, 3, 1, 2, 42]\n"),
            None,
        ),
        (
            "h02_all_pairs_memory_guard",
            "part1:\n    print(all_pairs(repeat(0, 300000)))\n",
            "",
            None,
            Some("строка 2: all_pairs: превышен лимит памяти (1 ГиБ)"),
        ),
        (
            "h03_h04_choices_memory_limit_text",
            "part1:\n    print(choices([1, 2], 100000000000))\n",
            "",
            None,
            Some("строка 2: choices: превышен лимит памяти (1 ГиБ)"),
        ),
        (
            "h04_repeat_memory_limit_text",
            "part1:\n    print(repeat(1, 5000000000))\n",
            "",
            None,
            Some("строка 2: repeat: превышен лимит памяти (1 ГиБ)"),
        ),
        (
            "h05_rect_positions_64mib",
            "part1:\n    for p in Rectangle((0, 0), (3000, 3000)):\n        print(p)\n",
            "",
            None,
            Some(
                "строка 2: слишком большой прямоугольник для материализации всех точек (> 64 МиБ)",
            ),
        ),
        (
            "h06_float_geom_long_segment",
            "part1:\n    print(Segment((0.0, 0.0), (2000000000.0, 0.0)).contains((1000000000.0, 1.0)))\n",
            "",
            Some("false\n"),
            None,
        ),
    ];

    for &(name, src, input, expected_out, expected_err) in cases {
        let res = aoclang_wasm::run_program_result(name, src, input, 5_000_000);
        assert!(
            res.diagnostics.is_empty(),
            "{name}: unexpected diagnostics: {:?}",
            res.diagnostics
        );
        if let Some(out) = expected_out {
            assert!(
                res.ok,
                "{name}: unexpected runtime error: {:?}",
                res.runtime_error
            );
            assert_eq!(
                res.part1.as_ref().map(|p| p.output.as_str()),
                Some(out),
                "{name}"
            );
        }
        if let Some(err_sub) = expected_err {
            assert!(!res.ok, "{name}: expected runtime error {err_sub:?}");
            let msg = res.runtime_error.as_deref().unwrap_or("");
            assert!(
                msg.contains(err_sub),
                "{name}: got {msg:?}, want {err_sub:?}"
            );
        }
    }
}
