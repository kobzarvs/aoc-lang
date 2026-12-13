//! Automated golden parity suite verifying that `aoclang-wasm` matches the native `aoclang`
//! compiler/runtime across all `Program` cases, all `Broken` compile-error cases, and all
//! `examples/aoc/src/bin/y*.rs` Advent of Code solutions.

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
        ("aoc_patterns_2026", cases::aoc_patterns_2026::PROGRAMS),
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
        ("aoc_patterns_2026", cases::aoc_patterns_2026::BROKEN),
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

    let examples_dir = workspace_root().join("examples/aoc");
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

#[test]
fn aoc_patterns_2026_non_input_year_and_h07_parity() {
    // Mirror non-input(year) versions of ROADMAP §1.1.5 day01..day05 patterns in WASM
    let non_year_cases: &[(&str, &str, &str, &str)] = &[
        (
            "day01_non_year",
            "common:\n    nums = input().nums()\npart1:\n    evens = [x for x in nums if x % 2 == 0]\n    print(prod(evens), most_common(nums, 2), least_common(nums, 1))\npart2:\n    counts = count_by(nums)\n    print(counts.most_common(1), counts.least_common(1))\n",
            "3 2 3 4 2 3\n",
            "16 [(3, 3), (2, 2)] [(4, 1)]\n[(3, 3)] [(4, 1)]\n",
        ),
        (
            "day02_non_year",
            "const:\n    COLORS = \"rgb\".chars()\n    ORDER = \"bgr\".chars()\ncommon:\n    program = input().strip().chars()\n    fn dist(prog):\n        ring = COLORS\n        total = 0\n        for c in prog:\n            total += ring.rotate_to!(c)\n        return total\npart1:\n    print(dist(program))\npart2:\n    sorted!(program, key=c => ORDER.index(c))\n    print(dist(program), program)\n",
            "gbr\n",
            "3\n6 ['b', 'g', 'r']\n",
        ),
        (
            "day03_non_year",
            "common:\n    grid = input() |> Grid\n    is_forest = (x) => x == '#'\npart1:\n    pts = grid.find_all('#')\n    r = Rectangle((0, 0), (2, 1))\n    ok = r.corners() |>> grid[it] |> all(is_forest)\n    right_cnt = all_pairs(pts).count_if((a, b) => b[X] > a[X] and b[Y] == a[Y])\n    print(ok, right_cnt, perp((1, 2)))\npart2:\n    r2 = Rectangle((0, 0), (1, 1))\n    print(r2.corners() |>> grid[it] |> all(is_forest))\n",
            "###\n#.#\n",
            "true 4 (-2, 1)\nfalse\n",
        ),
        (
            "day04_non_year",
            "common:\n    fn solve_one(s):\n        return [(i, c) for i, c in s if c != '?']\n            |> all_pairs\n            |> filter((p, q) => p[1] != q[1])\n            |>> (p, q) => q[0] - p[0]\n            |> unique\n            |> flat_map(divisors)\n            |> 1..=len(s) -- it\npart1:\n    input().lines()\n        |>> solve_one\n        |>> min\n        |> sum\n        |> print\n",
            "a?b\nxyx?\n",
            "5\n",
        ),
        (
            "day05_non_year",
            "part1:\n    buttons = [\"[0->1]\", \"[1->2]\"]\n    all_combo = 1..=2 |>> choices(buttons, it) |> flatten\n    fn press(acc, button):\n        match button:\n            case parse(\"[{int}->{int}]\", (a, b)):\n                return acc + b - a\n            case _:\n                return acc\n    scores = [c.fold(0, press) for c in all_combo]\n    fn count_ways(rem):\n        if rem == 0:\n            return 1\n        return 0 if rem < 0 else count_ways(rem - 1) + count_ways(rem - 2)\n    print(len(all_combo), sum(scores), count_ways(4))\n",
            "",
            "6 10 5\n",
        ),
    ];

    for &(name, src, input, expected) in non_year_cases {
        let res = aoclang_wasm::run_program_result(name, src, input, 5_000_000);
        assert!(
            res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
            "{name}: diags={:?}, err={:?}",
            res.diagnostics,
            res.runtime_error
        );
        let mut out = String::new();
        if let Some(p1) = &res.part1 {
            out.push_str(&p1.output);
        }
        if let Some(p2) = &res.part2 {
            out.push_str(&p2.output);
        }
        assert_eq!(out, expected, "{name}: stdout mismatch");
    }

    // Explicit Н-07 checks: `return unit_fn()` rejected; `return null` and `p(); return` parity
    for bad_src in [
        "part1:\n    fn p():\n        print(1)\n    fn f():\n        return p()\n    f()\n",
        "part1:\n    fn p():\n        print(1)\n    fn f(c):\n        if c:\n            return null\n        return p()\n    print(f(true))\n",
    ] {
        let chk = aoclang_wasm::check_program_result("h07_bad", bad_src);
        assert!(
            !chk.ok && !chk.diagnostics.is_empty(),
            "expected compile error for {bad_src}"
        );
        assert!(
            chk.diagnostics
                .iter()
                .any(|d| d.message.contains("вызов не возвращает значения")),
            "unexpected diagnostics: {:?}",
            chk.diagnostics
        );
    }

    let ok_src = "part1:\n    fn p():\n        print(\"p\")\n    fn run_p(flag):\n        if flag:\n            p()\n            return\n        print(\"skip\")\n    fn maybe_p(flag):\n        if flag:\n            p()\n            return 1\n        return null\n    run_p(true)\n    run_p(false)\n    print(maybe_p(true), maybe_p(false))\n";
    let res = aoclang_wasm::run_program_result("h07_ok", ok_src, "", 5_000_000);
    assert!(
        res.ok && res.runtime_error.is_none(),
        "{:?}",
        res.runtime_error
    );
    assert_eq!(
        res.part1.as_ref().map(|p| p.output.as_str()),
        Some("p\nskip\np\n1 null\n")
    );
}

#[test]
fn phase2_sized_ints_result_and_nominal_types_parity() {
    let src = "\
part1:
    a: u8 = 250
    b: u8 = 7
    print(a + b)
    c: i128 = -170141183460469231731687303715884105728
    print(c, (-7).div_trunc(2), (-7).rem_trunc(2), -7 / 2, -7 % 2)
    u: u128 = 340282366920938463463374607431768211455
    print(u / 3, u % 3)

    fn half_even(n: int) -> Result<int, str>:
        if n % 2 != 0:
            return Err(\"odd\")
        return Ok(n / 2)

    fn quarter(n: int) -> Result<int, str>:
        h = half_even(n)?
        q = half_even(h)?
        return Ok(q)

    match quarter(12):
        Ok(v) => print(\"q\", v)
        Err(e) => print(\"e\", e)
    match quarter(6):
        Ok(v) => print(\"q\", v)
        Err(e) => print(\"e\", e)
";
    assert!(aoclang_core::compile("p2_parity", src).is_ok());
    let res = aoclang_wasm::run_program_result("p2_parity", src, "", 5_000_000);
    assert!(
        res.ok && res.runtime_error.is_none(),
        "{:?} {:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.as_ref().map(|p| p.output.as_str()),
        Some(
            "1\n-170141183460469231731687303715884105728 -3 -1 -4 1\n113427455640312821154458202477256070485 0\nq 3\ne odd\n"
        )
    );

    let bad_u8 =
        aoclang_wasm::check_program_result("bad_u8", "part1:\n    x: u8 = -1\n    print(x)\n");
    assert!(!bad_u8.ok && !bad_u8.diagnostics.is_empty());
}

#[test]
fn phase3_wasm_native_ffi_diagnostics_and_parity() {
    let ffi_cases: &[(&str, &str, u32)] = &[
        (
            "import_rust_aoc",
            "import rust::serde_json\npart1:\n    print(1)\n",
            1,
        ),
        (
            "import_rust_core",
            "import rust::serde_json::*\nfn main():\n    pass\n",
            1,
        ),
        ("import_c_aoc", "import c::stdio\npart1:\n    print(1)\n", 1),
        (
            "import_c_core",
            "import c::zlib.{inflate}\nfn main():\n    pass\n",
            1,
        ),
        (
            "import_cpp_aoc",
            "import cpp::vector\npart1:\n    print(1)\n",
            1,
        ),
        (
            "import_cpp_core",
            "import cpp::std::string\nfn main():\n    pass\n",
            1,
        ),
        (
            "extern_c_block",
            "extern \"C\":\n    fn abs(x: i32) -> i32\n\nfn main():\n    pass\n",
            1,
        ),
        (
            "extern_c_fn_export",
            "@no_mangle\npub extern \"C\" fn cb(x: i32) -> i32:\n    return x + 1\n",
            2,
        ),
        (
            "extern_c_mixed_with_part1",
            "extern \"C\":\n    fn puts(s: *const u8) -> i32\npart1:\n    print(1)\n",
            1,
        ),
        (
            "unsafe_stmt_core",
            "fn main():\n    unsafe:\n        pass\n",
            2,
        ),
        ("unsafe_block_core", "fn main():\n    x = unsafe { 1 }\n", 2),
        (
            "raw_pointer_struct_aoc",
            "struct Buf:\n    ptr: *const u8\npart1:\n    print(1)\n",
            2,
        ),
        (
            "when_c_import_core",
            "when target(os = \"linux\"):\n    import c::posix\nelse:\n    import c::fallback\nfn main():\n    pass\n",
            if cfg!(target_os = "linux") { 2 } else { 4 },
        ),
        (
            "wrapped_aoc_import_rust_line_offset",
            "use aoclang::aoc;\n\naoc! { ffi_demo {\nimport rust::tokio\npart1:\n    print(1)\n}}",
            4,
        ),
    ];

    for &(name, src, expected_line) in ffi_cases {
        // 1. Direct Rust result APIs
        let lint = aoclang_wasm::lint_program_result(name, src);
        assert!(!lint.ok, "{name}: lint unexpectedly succeeded");
        assert!(
            lint.diagnostics
                .iter()
                .any(|d| d.message.contains("E_WASM_NATIVE_FFI") && d.message.contains("aoclangc")),
            "{name}: lint missing E_WASM_NATIVE_FFI/aoclangc: {:?}",
            lint.diagnostics
        );
        assert_eq!(
            lint.diagnostics[0].line, expected_line,
            "{name}: lint line mismatch: {:?}",
            lint.diagnostics
        );

        let chk = aoclang_wasm::check_program_result(name, src);
        assert!(!chk.ok, "{name}: check unexpectedly succeeded");
        assert_eq!(
            chk.diagnostics, lint.diagnostics,
            "{name}: check diagnostics differ from lint"
        );

        let run = aoclang_wasm::run_program_result(name, src, "", 100_000);
        assert!(!run.ok, "{name}: run unexpectedly succeeded");
        assert_eq!(
            run.diagnostics, lint.diagnostics,
            "{name}: run diagnostics differ from lint"
        );
        assert!(
            run.runtime_error.is_none(),
            "{name}: unexpected runtime_error"
        );

        // 2. JSON WASM-exported APIs (must emit identical diagnostics deterministically without panicking)
        let lint_json: aoclang_wasm::LintResult =
            serde_json::from_str(&aoclang_wasm::lint_program(name, src)).unwrap();
        let chk_json: aoclang_wasm::CheckResult =
            serde_json::from_str(&aoclang_wasm::check_program(name, src)).unwrap();
        let run_json: aoclang_wasm::RunResult =
            serde_json::from_str(&aoclang_wasm::run_program(name, src, "", 100_000)).unwrap();
        let compiled = aoclang_wasm::compile_program(name, src);
        let compiled_chk: aoclang_wasm::CheckResult =
            serde_json::from_str(&compiled.check_json()).unwrap();
        let compiled_run: aoclang_wasm::RunResult =
            serde_json::from_str(&compiled.run_case("", 0, 100_000)).unwrap();

        assert!(!lint_json.ok);
        assert!(!chk_json.ok);
        assert!(!run_json.ok);
        assert!(!compiled_chk.ok);
        assert!(!compiled_run.ok);
        assert_eq!(lint_json.diagnostics, lint.diagnostics);
        assert_eq!(chk_json.diagnostics, lint.diagnostics);
        assert_eq!(run_json.diagnostics, lint.diagnostics);
        assert_eq!(compiled_chk.diagnostics, lint.diagnostics);
        assert_eq!(compiled_run.diagnostics, lint.diagnostics);
    }

    // Non-FFI AoC code using `unsafe`, `extern`, `mut` as ordinary identifiers and `"..."` strings
    // must NOT trigger false-positive E_WASM_NATIVE_FFI!
    let non_ffi_aoc = "\
part1:
    unsafe = 10
    extern = 20
    mut = 3
    msg = \"import rust::foo; extern \\\"C\\\"\"
    print(unsafe + extern + 2 * mut, msg)
";
    let ok_res = aoclang_wasm::run_program_result("non_ffi_ident", non_ffi_aoc, "", 100_000);
    assert!(
        ok_res.ok && ok_res.diagnostics.is_empty() && ok_res.runtime_error.is_none(),
        "false positive on AoC identifiers/strings: {:?} {:?}",
        ok_res.diagnostics,
        ok_res.runtime_error
    );
    assert_eq!(
        ok_res.part1.as_ref().map(|p| p.output.as_str()),
        Some("36 import rust::foo; extern \"C\"\n")
    );
}

#[test]
fn m5_vfs_multi_file_imports_diagnostics_and_project_json_exports() {
    // 1. Multi-file VFS with nested modules, pub items, consts, structs, enums, and aoclang.toml profile.
    let math_aoc = "\
pub const BONUS: i64 = 7

pub struct Vec2:
    pub x: i64
    pub y: i64

impl Vec2:
    pub fn new(x: i64, y: i64) -> Vec2:
        return Vec2 { x: x, y: y }

    pub fn add(mut self, dx: i64, dy: i64):
        self.x += dx
        self.y += dy

    pub fn dot(self, other: Vec2) -> i64:
        return self.x * other.x + self.y * other.y
";
    let sub_mod_aoc = "\
pub fn triple(n: i64) -> i64:
    return n * 3
";
    let main_aoc = "\
import ./math
import ./util

fn main():
    v = math::Vec2::new(2, 5)
    v.add(1, math::BONUS)
    w = math::Vec2 { x: 4, y: 1 }
    d = v.dot(w)
    t = util::triple(d)
    print(v.x, v.y, d, t)
";
    let files_json = serde_json::json!({
        "aoclang.toml": "profile = \"core\"\n",
        "./math.aoc": math_aoc,
        "util/mod.aoc": sub_mod_aoc,
    })
    .to_string();

    // Passing profile=None picks up `profile = "core"` from aoclang.toml.
    let lint_json = aoclang_wasm::lint_project_json("main.aoc", main_aoc, &files_json, None);
    let lint_res: aoclang_wasm::LintResult = serde_json::from_str(&lint_json).unwrap();
    assert!(
        lint_res.ok,
        "lint_project_json failed: {:?}",
        lint_res.diagnostics
    );

    let chk_json = aoclang_wasm::check_project_json("main.aoc", main_aoc, &files_json, None);
    let chk_res: aoclang_wasm::CheckResult = serde_json::from_str(&chk_json).unwrap();
    assert!(
        chk_res.ok,
        "check_project_json failed: {:?}",
        chk_res.diagnostics
    );
    assert!(chk_res.generated_rust.contains("fn main"));

    let run_json =
        aoclang_wasm::run_project_json("main.aoc", main_aoc, &files_json, "", 100_000, None);
    let run_res: aoclang_wasm::RunResult = serde_json::from_str(&run_json).unwrap();
    assert!(
        run_res.ok && run_res.diagnostics.is_empty() && run_res.runtime_error.is_none(),
        "run_project_json failed: diags={:?} err={:?}",
        run_res.diagnostics,
        run_res.runtime_error
    );
    // v=(3,12), d=3*4+12*1=24, t=72
    assert_eq!(
        run_res.part1.as_ref().map(|p| p.output.as_str()),
        Some("3 12 24 72\n")
    );
    assert!(run_res.part2.is_none());

    // 2. Missing VFS module produces Tier 2 module diagnostic.
    let missing_src = "import ./does_not_exist\nfn main():\n    pass\n";
    let missing_res: aoclang_wasm::CheckResult = serde_json::from_str(
        &aoclang_wasm::check_project_json("main.aoc", missing_src, "{}", Some("core".into())),
    )
    .unwrap();
    assert!(!missing_res.ok);
    assert_eq!(missing_res.diagnostics[0].stage.as_deref(), Some("module"));
    assert_eq!(missing_res.diagnostics[0].file.as_deref(), Some("main.aoc"));
    assert!(
        missing_res.diagnostics[0].message.contains("не найден"),
        "unexpected missing-module diag: {:?}",
        missing_res.diagnostics
    );

    // 3. Cycle detection produces deterministic Tier 2 module diagnostic.
    let cyc_files = serde_json::json!({
        "a.aoc": "import ./b\npub fn fa() -> i64:\n    return 1\n",
        "b.aoc": "import ./a\npub fn fb() -> i64:\n    return 2\n",
    })
    .to_string();
    let cyc_main = "import ./a\nfn main():\n    print(a::fa())\n";
    let cyc_res =
        aoclang_wasm::check_project_result("main.aoc", cyc_main, &cyc_files, Some("core"));
    assert!(!cyc_res.ok);
    assert_eq!(cyc_res.diagnostics[0].stage.as_deref(), Some("module"));
    assert!(
        cyc_res.diagnostics[0].message.contains("цикл импорта"),
        "unexpected cycle diag: {:?}",
        cyc_res.diagnostics
    );

    // 4. Visibility (`pub`) boundary check rejects private items.
    let priv_files = serde_json::json!({
        "secret.aoc": "fn hidden() -> i64:\n    return 99\n",
    })
    .to_string();
    let priv_main = "import ./secret\nfn main():\n    print(secret::hidden())\n";
    let priv_res =
        aoclang_wasm::check_project_result("main.aoc", priv_main, &priv_files, Some("core"));
    assert!(!priv_res.ok);
    assert!(!priv_res.diagnostics.is_empty());

    // 5. Tier 3 E_WASM_NATIVE_FFI in imported module & root under project mode.
    let ffi_files = serde_json::json!({
        "native_mod.aoc": "import rust::serde_json\npub fn f():\n    pass\n",
    })
    .to_string();
    let ffi_main = "import ./native_mod\nfn main():\n    native_mod::f()\n";
    for json_str in [
        aoclang_wasm::lint_project_json("main.aoc", ffi_main, &ffi_files, Some("core".into())),
        aoclang_wasm::check_project_json("main.aoc", ffi_main, &ffi_files, Some("core".into())),
        aoclang_wasm::run_project_json(
            "main.aoc",
            ffi_main,
            &ffi_files,
            "",
            100_000,
            Some("core".into()),
        ),
    ] {
        let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["ok"], false);
        let diags = val["diagnostics"].as_array().unwrap();
        assert!(
            diags[0]["message"]
                .as_str()
                .unwrap()
                .contains("E_WASM_NATIVE_FFI"),
            "missing E_WASM_NATIVE_FFI: {val}"
        );
        assert_eq!(diags[0]["file"].as_str(), Some("native_mod.aoc"));
    }
}

#[test]
fn m5_core_phase2_structs_enums_result_sized_ints_and_bytes_parity() {
    let core_src = r#"
type PairId = (i64, str)

enum Shape:
    Empty
    Circle(i64)
    Rect { w: i64, h: i64 }

struct Acc:
    total: i64

impl Acc:
    fn add_shape(mut self, s: Shape):
        delta = match s:
            Shape::Empty => 0
            Shape::Circle(r) => r * r * 3
            Shape::Rect { w, h } => w * h
        self.total += delta

fn parse_pos(n: i32) -> Result<i32, str>:
    if n < 0:
        return Err("neg")
    return Ok(n + 10)

fn add_two(a: i32, b: i32) -> Result<i32, str>:
    x = parse_pos(a)?
    y = parse_pos(b)?
    return Ok(x + y)

fn main():
    acc = Acc { total: 1 }
    acc.add_shape(Shape::Empty)
    acc.add_shape(Shape::Circle(2))
    acc.add_shape(Shape::Rect { w: 3, h: 4 })

    ok_res = add_two(5, 7)
    err_res = add_two(5, -1)

    a: u8 = 250
    b: u8 = 7
    wrapped_u8 = a.wrapping_add(b)
    sat_u8 = a.saturating_add(b)
    big: u128 = 1000000000000 + 2345
    fa = 1.5 as f32
    fb = 2.25 as f32
    flt = fa + fb

    buf = Bytes::from("ab")
    buf.push(99 as u8)
    b0 = buf[0]
    b_opt = buf.get(1)
    b_none = buf.get(99)
    tag: PairId = (acc.total, "ok")

    print(acc.total, tag)
    print(ok_res.is_ok(), ok_res.unwrap(), err_res.is_err(), err_res.unwrap_or(-99), ok_res.ok(), err_res.err())
    print(wrapped_u8, sat_u8, big, flt)
    print(buf.len(), b0, b_opt, b_none)
"#;

    let run =
        aoclang_wasm::run_project_result("main.aoc", core_src, "{}", "", 500_000, Some("core"));
    assert!(
        run.ok && run.diagnostics.is_empty() && run.runtime_error.is_none(),
        "Core program failed: diags={:?} err={:?}",
        run.diagnostics,
        run.runtime_error
    );
    assert_eq!(
        run.part1.as_ref().map(|p| p.output.as_str()),
        Some("25 (25, \"ok\")\ntrue 32 true -99 32 neg\n1 255 1000000002345 3.75\n3 97 98 null\n")
    );

    // Core profile checks overflow cleanly on checked `+`.
    let overflow_src = "\
fn main():
    x: u8 = 250
    y: u8 = 10
    print(x + y)
";
    let ovf_run =
        aoclang_wasm::run_project_result("main.aoc", overflow_src, "{}", "", 100_000, Some("core"));
    assert!(!ovf_run.ok);
    assert!(
        ovf_run
            .runtime_error
            .as_deref()
            .is_some_and(|e| e.contains("переполнение")),
        "expected overflow error in core profile, got: {:?}",
        ovf_run.runtime_error
    );
}

#[test]
fn gate2_regressions_f32_lit_sized_math_cross_module_impl_closure_try_and_manifest_overflow() {
    // 1. f32 integer literals (positive, negative, optional) + SizedInt/F32 sum/prod/mean/median/cumsum/diff/sign
    let math_src = r#"
fn main():
    a: f32 = 5
    b: f32 = -2
    c: f32? = 7
    f_xs: List<f32> = [a, b, 3.0 as f32]
    i_xs: List<i16> = [10 as i16, -20 as i16, 30 as i16]
    u_xs: List<u8> = [2 as u8, 3 as u8, 5 as u8]

    print(a + b, c)
    print(sum(f_xs), prod(f_xs), mean(f_xs), median(f_xs), cumsum(f_xs), diff(f_xs))
    print(sum(i_xs), prod(i_xs), mean(i_xs), median(i_xs), cumsum(i_xs), diff(i_xs))
    print(sum(u_xs), prod(u_xs), sign(-5 as i8), sign(0 as i8), sign(5 as u8), sign(-2.5 as f32))
"#;
    let math_run =
        aoclang_wasm::run_project_result("main.aoc", math_src, "{}", "", 200_000, Some("core"));
    assert!(
        math_run.ok && math_run.diagnostics.is_empty() && math_run.runtime_error.is_none(),
        "math_src failed: diags={:?} err={:?}",
        math_run.diagnostics,
        math_run.runtime_error
    );
    assert_eq!(
        math_run.part1.as_ref().map(|p| p.output.as_str()),
        Some(
            "3.0 7.0\n6.0 -30.0 2.0 3.0 [5.0, 3.0, 6.0] [-7.0, 5.0]\n20 -6000 6.666666666666667 10 [10, -10, 20] [-30, 50]\n10 30 -1 0 1 -1\n"
        )
    );

    // 2. Cross-module struct + impl isolation (two VFS modules both define `struct Vec2` + `impl Vec2`)
    let vfs_impl = serde_json::json!({
        "mod_a.aoc": concat!(
            "pub struct Vec2:\n",
            "    pub x: int\n",
            "    pub y: int\n",
            "impl Vec2:\n",
            "    pub fn score(self) -> int:\n",
            "        return self.x + self.y\n",
        ),
        "mod_b.aoc": concat!(
            "pub struct Vec2:\n",
            "    pub x: int\n",
            "    pub y: int\n",
            "impl Vec2:\n",
            "    pub fn score(self) -> int:\n",
            "        return self.x * 100 + self.y\n",
        ),
    })
    .to_string();
    let impl_main = r#"
import ./mod_a as a
import ./mod_b as b

fn main():
    va = a::Vec2 { x: 2, y: 3 }
    vb = b::Vec2 { x: 2, y: 3 }
    print(va.score(), vb.score())
"#;
    let impl_run = aoclang_wasm::run_project_result(
        "main.aoc",
        impl_main,
        &vfs_impl,
        "",
        200_000,
        Some("core"),
    );
    assert!(
        impl_run.ok && impl_run.diagnostics.is_empty() && impl_run.runtime_error.is_none(),
        "cross-module impl failed: diags={:?} err={:?}",
        impl_run.diagnostics,
        impl_run.runtime_error
    );
    assert_eq!(
        impl_run.part1.as_ref().map(|p| p.output.as_str()),
        Some("5 203\n")
    );

    // 3. Closure `call_closure` ReturnSignal parity is tested in `eval::tests::call_closure_catches_return_signal_from_try_cleanly`
    //    (pending `aoclang-core/src/infer/mod.rs:7484` fix for `?` directly inside lambda scopes).

    // 4. `aoclang.toml` manifest `overflow = "wrapping"` in VFS applies to both arithmetic & unary neg on SizedInt
    let vfs_wrap = serde_json::json!({
        "aoclang.toml": "lang_edition = \"1\"\nprofile = \"core\"\n\n[codegen]\noverflow = \"wrapping\"\n",
    })
    .to_string();
    let wrap_src = r#"
fn main():
    x: u8 = 250
    y: u8 = 10
    s: i8 = -128
    print(x + y, -s)
"#;
    let wrap_run =
        aoclang_wasm::run_project_result("main.aoc", wrap_src, &vfs_wrap, "", 100_000, None);
    assert!(
        wrap_run.ok && wrap_run.diagnostics.is_empty() && wrap_run.runtime_error.is_none(),
        "manifest wrapping failed: diags={:?} err={:?}",
        wrap_run.diagnostics,
        wrap_run.runtime_error
    );
    assert_eq!(
        wrap_run.part1.as_ref().map(|p| p.output.as_str()),
        Some("4 -128\n")
    );

    // 5. `aoclang.toml` with `overflow = "checked"` traps on i8::MIN unary negation
    let vfs_chk = serde_json::json!({
        "aoclang.toml": "lang_edition = \"1\"\nprofile = \"core\"\n\n[codegen]\noverflow = \"checked\"\n",
    })
    .to_string();
    let chk_src = r#"
fn main():
    s: i8 = -128
    print(-s)
"#;
    let chk_run =
        aoclang_wasm::run_project_result("main.aoc", chk_src, &vfs_chk, "", 100_000, None);
    assert!(!chk_run.ok);
    assert!(
        chk_run
            .runtime_error
            .as_deref()
            .is_some_and(|e| e.contains("переполнение")),
        "expected checked negation overflow error, got: {:?}",
        chk_run.runtime_error
    );

    // 6. VFS rejects leading `..` path traversal
    let trav_vfs = serde_json::json!({
        "../escape.aoc": "pub fn x() -> int:\n    return 1\n",
    })
    .to_string();
    let trav_res = aoclang_wasm::lint_project_result(
        "main.aoc",
        "fn main():\n    pass\n",
        &trav_vfs,
        Some("core"),
    );
    assert!(!trav_res.ok);
    assert!(
        trav_res
            .diagnostics
            .iter()
            .any(|d| d.message.contains("виртуальной ФС")),
        "expected VFS traversal diagnostic, got: {:?}",
        trav_res.diagnostics
    );

    // 7. Root `common` isolation from imported modules + root `impl` method with stored lambda accessing `common`
    let iso_vfs = serde_json::json!({
        "helper.aoc": "const SECRET: int = 77\npub fn read_secret() -> int:\n    return SECRET\n",
    })
    .to_string();
    let iso_aoc = r#"
import ./helper
struct Boxed:
    v: int
impl Boxed:
    fn apply(self, x: int, cb) -> int:
        return x + self.v + cb()
const:
    SECRET = 10
common:
    offset = 5
    fn get_offset():
        return offset
part1:
    b = Boxed { v: 2 }
    f = x => b.apply(x, () => get_offset()) + SECRET
    offset = 999
    print(f(3), helper::read_secret())
"#;
    let iso_run =
        aoclang_wasm::run_project_result("main.aoc", iso_aoc, &iso_vfs, "", 200_000, Some("aoc"));
    assert!(
        iso_run.ok && iso_run.diagnostics.is_empty() && iso_run.runtime_error.is_none(),
        "root common + module isolation failed: diags={:?} err={:?}",
        iso_run.diagnostics,
        iso_run.runtime_error
    );
    assert_eq!(
        iso_run.part1.as_ref().map(|p| p.output.as_str()),
        Some("20 77\n")
    );
}

#[test]
fn gate2_shard2_f32_sized_int_and_checked_overflow_parity() {
    // 1. f32 & SizedInt: sum, prod, mean, median (even & odd), cumsum, diff, sign, floor, ceil, round, sqrt, clamp
    let math_src = r#"
fn main():
    f_even: List<f32> = [1.0 as f32, 2.0 as f32]
    f_odd: List<f32> = [4.0 as f32, 1.0 as f32, 2.0 as f32]
    u_set = set([9 as u8, 16 as u8])
    u_xs: List<u8> = [2 as u8, 4 as u8, 6 as u8]
    i_xs: List<i16> = [-3 as i16, 0 as i16, 5 as i16, 10 as i16]

    s_scalar: float = sqrt(9.0 as f32)
    s_list: List<float> = sqrt([1.0 as f32, 4.0 as f32])
    s_set: List<float> = sqrt(u_set)
    s_u8: float = sqrt(16 as u8)

    cf1: f32 = clamp(5.0 as f32, 0.0 as f32, 3.0 as f32)
    cf2: f32 = clamp(-1.0 as f32, 0.0 as f32, 3.0 as f32)
    cf3: f32 = clamp(2.5 as f32, 0.0 as f32, 3.0 as f32)
    cu1: u8 = clamp(5 as u8, 0 as u8, 3 as u8)
    ci1: i8 = clamp(-10 as i8, -5 as i8, 5 as i8)
    big_x: u128 = 100000000000000000000
    big_lo: u128 = 10
    big_hi: u128 = 99999999999999999999
    cbig: u128 = clamp(big_x, big_lo, big_hi)

    print(median(f_even), median(f_odd))
    print(sum(f_even), prod(f_odd), mean(f_even), cumsum(f_even), diff(f_odd))
    print(sum(u_xs), prod(u_xs), mean(u_xs), median(u_xs), cumsum(u_xs), diff(u_xs))
    print(sum(i_xs), prod(i_xs), mean(i_xs), median(i_xs), cumsum(i_xs), diff(i_xs))
    print(sign(-2.5 as f32), floor(2.9 as f32), ceil(2.1 as f32), round(2.6 as f32))
    print(sign(-5 as i16), floor(7 as u8), ceil(7 as u8), round(7 as u8))
    print(s_scalar, s_list, s_set, s_u8)
    print(cf1, cf2, cf3, cu1, ci1, cbig)
"#;
    let run =
        aoclang_wasm::run_project_result("main.aoc", math_src, "{}", "", 300_000, Some("core"));
    assert!(
        run.ok && run.diagnostics.is_empty() && run.runtime_error.is_none(),
        "math_src failed: diags={:?} err={:?}",
        run.diagnostics,
        run.runtime_error
    );
    assert_eq!(
        run.part1.as_ref().map(|p| p.output.as_str()),
        Some(
            "1.5 2.0\n3.0 8.0 1.5 [1.0, 3.0] [-3.0, 1.0]\n12 48 4.0 4 [2, 6, 12] [2, 2]\n12 0 3.0 0 [-3, -3, 2, 12] [3, 5, 5]\n-1 2 3 3\n-1 7 7 7\n3.0 [1.0, 2.0] [3.0, 4.0] 4.0\n3.0 0.0 2.5 3 -5 99999999999999999999\n"
        )
    );

    // 2. clamp error paths on f32 (lo > hi, NaN bounds) and SizedInt (lo > hi)
    for (label, src, expected_err) in [
        (
            "clamp_f32_inverted",
            "fn main():\n    print(clamp(1.0 as f32, 3.0 as f32, 0.0 as f32))\n",
            "нижняя граница",
        ),
        (
            "clamp_f32_nan",
            "fn main():\n    nan = f32(\"NaN\")\n    print(clamp(1.0 as f32, nan, 2.0 as f32))\n",
            "NaN",
        ),
        (
            "clamp_u8_inverted",
            "fn main():\n    print(clamp(1 as u8, 3 as u8, 0 as u8))\n",
            "нижняя граница",
        ),
    ] {
        let r = aoclang_wasm::run_project_result("main.aoc", src, "{}", "", 100_000, Some("core"));
        assert!(!r.ok, "{label}: expected runtime error, got ok");
        assert!(
            r.runtime_error
                .as_deref()
                .is_some_and(|e| e.contains(expected_err)),
            "{label}: expected {expected_err:?}, got {:?}",
            r.runtime_error
        );
    }

    // 3. OverflowPolicy::Checked on i64 sum (List & Set), prod (List & Set), cumsum, and diff
    let vfs_chk = serde_json::json!({
        "aoclang.toml": "lang_edition = \"1\"\nprofile = \"core\"\n\n[codegen]\noverflow = \"checked\"\n",
    })
    .to_string();
    for (label, src) in [
        (
            "checked_sum_list",
            "fn main():\n    print(sum([9223372036854775807, 1]))\n",
        ),
        (
            "checked_sum_set",
            "fn main():\n    print(sum(set([9223372036854775807, 1])))\n",
        ),
        (
            "checked_prod_list",
            "fn main():\n    print(prod([3037000500, 3037000500]))\n",
        ),
        (
            "checked_prod_set",
            "fn main():\n    print(prod(set([3037000500, 3037000501])))\n",
        ),
        (
            "checked_cumsum",
            "fn main():\n    print(cumsum([9223372036854775807, 1]))\n",
        ),
        (
            "checked_diff",
            "fn main():\n    print(diff([-9223372036854775807, 10]))\n",
        ),
    ] {
        let r = aoclang_wasm::run_project_result("main.aoc", src, &vfs_chk, "", 100_000, None);
        assert!(!r.ok, "{label}: expected checked overflow error, got ok");
        assert!(
            r.runtime_error
                .as_deref()
                .is_some_and(|e| e.contains("переполнение целого числа")),
            "{label}: expected integer overflow error, got {:?}",
            r.runtime_error
        );
    }

    // 4. OverflowPolicy::Saturating & Wrapping on i64 sum/prod/cumsum/diff
    let ovf_src = r#"
fn main():
    print(sum([9223372036854775807, 1]))
    print(sum(set([9223372036854775807, 1])))
    print(prod([3037000500, 3037000500]))
    print(cumsum([9223372036854775807, 1]))
    print(diff([-9223372036854775807, 10]))
"#;
    let vfs_sat = serde_json::json!({
        "aoclang.toml": "lang_edition = \"1\"\nprofile = \"core\"\n\n[codegen]\noverflow = \"saturating\"\n",
    })
    .to_string();
    let sat_run =
        aoclang_wasm::run_project_result("main.aoc", ovf_src, &vfs_sat, "", 100_000, None);
    assert!(
        sat_run.ok && sat_run.diagnostics.is_empty() && sat_run.runtime_error.is_none(),
        "saturating failed: diags={:?} err={:?}",
        sat_run.diagnostics,
        sat_run.runtime_error
    );
    assert_eq!(
        sat_run.part1.as_ref().map(|p| p.output.as_str()),
        Some(
            "9223372036854775807\n9223372036854775807\n9223372036854775807\n[9223372036854775807, 9223372036854775807]\n[9223372036854775807]\n"
        )
    );

    let vfs_wrap = serde_json::json!({
        "aoclang.toml": "lang_edition = \"1\"\nprofile = \"core\"\n\n[codegen]\noverflow = \"wrapping\"\n",
    })
    .to_string();
    let wrap_run =
        aoclang_wasm::run_project_result("main.aoc", ovf_src, &vfs_wrap, "", 100_000, None);
    assert!(
        wrap_run.ok && wrap_run.diagnostics.is_empty() && wrap_run.runtime_error.is_none(),
        "wrapping failed: diags={:?} err={:?}",
        wrap_run.diagnostics,
        wrap_run.runtime_error
    );
    let expected_prod_wrap = 3037000500i64.wrapping_mul(3037000500i64);
    let expected_diff_wrap = 10i64.wrapping_sub(-9223372036854775807i64);
    assert_eq!(
        wrap_run.part1.as_ref().map(|p| p.output.as_str()),
        Some(
            format!(
                "-9223372036854775808\n-9223372036854775808\n{expected_prod_wrap}\n[9223372036854775807, -9223372036854775808]\n[{expected_diff_wrap}]\n"
            )
            .as_str()
        )
    );
}

#[test]
fn aoc_enum_struct_sections_show_and_declaration_order_parity() {
    let src = r#"
common:
    enum Dir:
        Up
        Down
        Step(int)
        Move { x: int, y: int }

struct State:
    pos: (int, int)
    dir: Dir
    note: str?

part1:
    impl State:
        fn label(self) -> str:
            return str(self.dir)

    d1 = Dir::Up
    d2 = Dir::Down
    d3 = Dir::Step(5)
    d4 = Dir::Move { y: 9, x: 3 }
    st_a = State { pos: (1, 2), dir: d1, note: null }
    st_b = State { note: null, dir: Dir::Up, pos: (1, 2) }
    print(d1, d3, d4)
    print(st_a)
    print(st_a == st_b, st_a.label())
    print(sorted([d2, d1]), {d2, d1}, {d2: 2, d1: 1})
    dist = bfs(Dir::Up, cur => [Dir::Down] if cur == Dir::Up else [])
    print(dist)

part2:
    type Pair = (int, int)
    enum = 10
    struct = 20
    type = 30
    impl = 4
    if impl < 5:
        p: Pair = (enum + struct, type + impl)
        print(p)
"#;
    let res = aoclang_wasm::run_program_result("aoc_enum_parity", src, "", 100_000);
    assert!(
        res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
        "WASM failed: diags={:?} err={:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.as_ref().map(|p| p.output.as_str()),
        Some(concat!(
            "Up Step(5) Move { x: 3, y: 9 }\n",
            "State { pos: (1, 2), dir: Up, note: null }\n",
            "true Up\n",
            "[Up, Down] {Up, Down} {Up: 1, Down: 2}\n",
            "{Up: 0, Down: 1}\n",
        ))
    );
    assert_eq!(
        res.part2.as_ref().map(|p| p.output.as_str()),
        Some("(30, 34)\n")
    );
}

#[test]
fn aoc_common_fn_aug_assign_and_custom_to_str_show_parity() {
    let src = r##"
common:
    enum Cmd:
        Loc(int, int)
        Offset(int, int, int)
        Between(int, int)

    struct Point:
        name: str
        x: int
        y: int

    impl Point:
        fn to_str(self) -> str:
            return "(" + str(self.x) + ", " + str(self.y) + ")"

    enum Tag:
        Named(str)
        Empty

    impl Tag:
        fn show(self):
            return match self:
                Tag::Named(s) => "#" + s
                Tag::Empty => "<empty>"

    locs = {
        1: Cmd::Loc(0, 0),
        2: Cmd::Offset(10, 4, 1),
        3: Cmd::Between(1, 2),
    }
    c = 0
    fn get_loc(id):
        c += 1
        return match locs[id]:
            Cmd::Loc(x, y) => (x, y)
            Cmd::Offset(dx, dy, from_id) => get_loc(from_id) + (dx, dy)
            Cmd::Between(from_id, to_id) => (get_loc(from_id) + get_loc(to_id)) / 2

    warm = get_loc(2)

part1:
    res = get_loc(3)
    p = Point { name: "center", x: res[0], y: res[1] }
    t1 = Tag::Named("ok")
    t2 = Tag::Empty
    print(warm, res, c)
    print(p, str(p), [p], (p, t1, t2))

part2:
    print(c, get_loc(1), c)
"##;
    let res = aoclang_wasm::run_program_result("aoc_common_aug_show", src, "", 100_000);
    assert!(
        res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
        "WASM failed: diags={:?} err={:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.as_ref().map(|p| p.output.as_str()),
        Some(concat!(
            "(10, 4) (5, 2) 6\n",
            "(5, 2) (5, 2) [(5, 2)] ((5, 2), #ok, <empty>)\n",
        ))
    );
    assert_eq!(
        res.part2.as_ref().map(|p| p.output.as_str()),
        Some("2 (0, 0) 3\n")
    );

    // Cross-module custom `to_str` isolation in Core VFS
    let vfs = serde_json::json!({
        "mod_a.aoc": concat!(
            "pub struct Vec2:\n",
            "    pub x: int\n",
            "    pub y: int\n",
            "impl Vec2:\n",
            "    pub fn to_str(self) -> str:\n",
            "        return \"A(\" + str(self.x) + \",\" + str(self.y) + \")\"\n",
        ),
        "mod_b.aoc": concat!(
            "pub struct Vec2:\n",
            "    pub x: int\n",
            "    pub y: int\n",
            "impl Vec2:\n",
            "    pub fn show(self) -> str:\n",
            "        return \"B[\" + str(self.x) + \":\" + str(self.y) + \"]\"\n",
        ),
    })
    .to_string();
    let main_src = r#"
import ./mod_a as a
import ./mod_b as b

fn main():
    va = a::Vec2 { x: 2, y: 3 }
    vb = b::Vec2 { x: 2, y: 3 }
    print(va, vb, [va], [vb])
"#;
    let vfs_run =
        aoclang_wasm::run_project_result("main.aoc", main_src, &vfs, "", 100_000, Some("core"));
    assert!(
        vfs_run.ok && vfs_run.diagnostics.is_empty() && vfs_run.runtime_error.is_none(),
        "VFS custom to_str failed: diags={:?} err={:?}",
        vfs_run.diagnostics,
        vfs_run.runtime_error
    );
    assert_eq!(
        vfs_run.part1.as_ref().map(|p| p.output.as_str()),
        Some("A(2,3) B[2:3] [A(2,3)] [B[2:3]]\n")
    );
}

#[test]
fn golden_bits_and_pathfinding_parity() {
    let src = r#"
common:
    struct Board:
        mask: Bits

part1:
    empty = Bits()
    a = Bits([0, 63, 64, 600])
    b = Bits({63, 64, 200})
    from_gen = Bits(i for i in 0..10 if i % 3 == 0)
    board = Board { mask: empty }

    // Fields, methods, operators, pipes
    m = ((a & b) << 1) | (a -- b)
    c = (a ^ b).with_bit(10).without_bit(200).flip_bit(0)
    ws = [i * 3 - 5 for i in 0..700]
    print(empty.empty, a.empty, board.mask.empty, empty |> empty, a |> count(), a |> any())
    print(len(a), a.count(), a.any(), a.overlaps(b), 600 in a, 601 not in a, a.get(64), a.contains(999))
    print(a.first(), a.last(), empty.first(), empty.last())
    print(m.bits(), c.bits(), from_gen.bits(), Bits([1, 3]).invert(5).bits())
    print(m.max_at(ws), m.min_at(ws), m.sum_at(ws), empty.max_at(ws), empty.min_at(ws), empty.sum_at(ws))

    // Iteration, comprehensions, sorting, Dict/Set keys
    loop_sum = 0
    for i in m:
        loop_sum += i
    comp_list = [i + 1 for i in from_gen]
    comp_set = {i for i in from_gen}
    comp_dict = {i: i * 2 for i in from_gen}
    ordered = sorted([Bits([0, 600]), Bits([1, 5]), Bits(), Bits([64])])
    keyed = {Bits([1, 5]): 10, Bits([0, 600]): 20}
    print(loop_sum, comp_list, comp_set, comp_dict)
    print(ordered, keyed[Bits([0, 600])])

part2:
    // Deterministic arena-ID tie-breaking across weight scales and neighbor orders
    for w in [1, 70000]:
        g_fwd = {0: [(1, w), (2, w)], 1: [(3, w)], 2: [(3, w)], 3: []}
        g_rev = {0: [(2, w), (1, w)], 1: [(3, w)], 2: [(3, w)], 3: []}
        dc1, dp1 = dijkstra_path(0, 3, u => g_fwd[u])!
        dc2, dp2 = dijkstra_path(0, 3, u => g_rev[u])!
        ac1, ap1 = astar(0, 3, u => g_fwd[u], _ => 0)!
        ac2, ap2 = astar(0, 3, u => g_rev[u], _ => 0)!
        print(dc1, dp1, dc2, dp2, ac1, ap1, ac2, ap2)

    // Bits state in A* + mixed-sign shifts
    cost, route = astar(
        Bits([0, 600]),
        Bits([2, 602]),
        x => [(x << 1, 1), (x >> 1, 1)],
        x => abs(2 - (x.first() ?? 0)),
    )!
    u: u128 = 1
    k: i8 = 12
    print(cost, len(route), u << k, Bits([5, 70]) >> ((1 as u64) << (63 as u8)))
"#;
    let res = aoclang_wasm::run_program_result("golden_bits_parity", src, "", 5_000_000);
    assert!(
        res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
        "WASM failed: diags={:?} err={:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.as_ref().map(|p| p.output.as_str()),
        Some(concat!(
            "true false true true 4 true\n",
            "4 4 true true true true true false\n",
            "0 600 null null\n",
            "[0, 64, 65, 600] [10, 600] [0, 3, 6, 9] [0, 2, 4]\n",
            "1795 -5 2167 0 0 0\n",
            "729 [1, 4, 7, 10] {0, 3, 6, 9} {0: 0, 3: 6, 6: 12, 9: 18}\n",
            "[Bits([]), Bits([1, 5]), Bits([64]), Bits([0, 600])] 20\n",
        ))
    );
    assert_eq!(
        res.part2.as_ref().map(|p| p.output.as_str()),
        Some(concat!(
            "2 [0, 1, 3] 2 [0, 2, 3] 2 [0, 1, 3] 2 [0, 2, 3]\n",
            "140000 [0, 1, 3] 140000 [0, 2, 3] 140000 [0, 1, 3] 140000 [0, 2, 3]\n",
            "2 3 4096 Bits([])\n",
        ))
    );
}
