use std::collections::HashSet;
use std::path::{Path, PathBuf};

use aoclang_wasm::{
    check_program_result, check_project_result, run_program_part_result, run_program_result,
    run_project_result,
};

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/aoc")
}

#[test]
fn bitfield_literals_and_writes_keep_only_declared_bits() {
    let code = "bitfield Reg(u16):\n    payload: u8 : 3\n    delta: i8 : 4\n\nfn main():\n    r = Reg { payload: 26, delta: -4 }\n    print(r.payload, r.delta)\n    r.payload += 7\n    r.delta = 15\n    print(r.payload, r.delta)\n";
    let run = run_project_result("reg", code, "{}", "", 500_000, Some("core"));
    assert!(run.ok, "{:?} {:?}", run.diagnostics, run.runtime_error);
    assert_eq!(run.part1.unwrap().output, "2 -4\n1 -1\n");
}

#[test]
fn runs_all_9_real_aoc_examples() {
    let cases = [
        ("y2015d01", "0\n", "5\n"),
        ("y2015d02", "717\n", "722\n"),
        ("y2020d03", "7\n", "336\n"),
        ("y2020d10", "35\n", "8\n"),
        ("y2021d01", "7\n", "5\n"),
        ("y2021d02", "150\n", "900\n"),
        ("y2021d06", "5934\n", "26984457539\n"),
        ("y2022d01", "24000\n", "45000\n"),
        ("y2022d12", "31\n", "29\n"),
    ];

    let dir = examples_dir();
    for (name, expected_p1, expected_p2) in cases {
        let src_path = dir.join("src/bin").join(format!("{name}.rs"));
        let input_path = dir.join(format!("{name}.txt"));
        let source = std::fs::read_to_string(&src_path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", src_path.display()));
        let input = std::fs::read_to_string(&input_path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", input_path.display()));

        let res = run_program_result(name, &source, &input, 500_000);
        assert!(
            res.ok,
            "{name} failed: diagnostics={:?} runtime_error={:?}",
            res.diagnostics, res.runtime_error
        );
        assert!(res.diagnostics.is_empty(), "{name} had diagnostics");
        assert!(res.runtime_error.is_none(), "{name} had runtime_error");
        assert!(
            res.generated_rust.contains("fn main()"),
            "{name} generated_rust missing fn main()"
        );
        let p1 = res.part1.unwrap_or_else(|| panic!("{name} missing part1"));
        let p2 = res.part2.unwrap_or_else(|| panic!("{name} missing part2"));
        assert_eq!(p1.output, expected_p1, "{name} part1 mismatch");
        assert_eq!(p2.output, expected_p2, "{name} part2 mismatch");
    }
}

#[test]
fn supports_raw_body_and_raw_string_wrapper() {
    let raw = r#"
part1:
    xs = input().nums()
    print(sum(xs))
"#;
    let res = run_program_result("demo", raw, "10 20 -5", 100_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "25\n");
    assert!(res.part2.is_none());

    let wrapped_raw_str = r##"
use aoclang::aoc;
aoc! { demo_raw r#"
part1:
    print(2 ** 3 ** 2) // right-assoc: 512
"# }
"##;
    let res2 = run_program_result("fallback", wrapped_raw_str, "", 100_000);
    assert!(res2.ok, "{:?} {:?}", res2.diagnostics, res2.runtime_error);
    assert_eq!(res2.part1.unwrap().output, "512\n");
}

#[test]
fn octave_vector_and_set_operations() {
    let code = r#"
part1:
    xs = [3, 1, 4, 1, 5]
    ys = xs * 2 + 1
    big = xs[xs > 2]
    ones = find(xs == 1)
    print(ys)
    print(big)
    print(ones)
    print(all(ys > 0), any(xs == 5), count(xs > 2), sum(xs > 2))

part2:
    a = [3, 1, 3, 2, 1]
    b = [2, 4, 4, 5]
    print(a ++ [9])
    print(a -- b)
    print(a & [1, 3, 3])
    print([1, 2] | [2, 3])
    print([3, 1, 3, 2] ^ [2, 4, 4, 5])
    sa = {1, 2, 3}
    sb = {2, 3, 4}
    print(sa -- sb, sa & sb, sa | sb, sa ^ sb)
"#;
    let res = run_program_result("octave", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "[7, 3, 9, 3, 11]\n[3, 4, 5]\n[1, 3]\ntrue true 3 3\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "[3, 1, 3, 2, 1, 9]\n[3, 1]\n[3, 1]\n[1, 2, 3]\n[3, 1, 4, 5]\n{1} {2, 3} {1, 2, 3, 4} {1, 4}\n"
    );
}

#[test]
fn parse_scan_matches_and_match_patterns() {
    let code = r#"
part1:
    total = 0
    for line in input().lines():
        match line:
            case parse("add {int},{int}", (x, y)) if x > 0:
                total += x + y
            case parse("sub {int}", v):
                total -= v
            case "noop" | "" => pass
            _ => fail("unexpected")
    print(total)
    muls = "xmul(2,4)%&mul[3,7]!mul(11,8)mul(-3,5)".scan("mul({int},{int})")
    print(sum(a * b for a, b in muls))
    print("PortalId".parse("{ident}Id")!)
    print("hello".matches("he{word}"))

part2:
    xs = [10, 20, 30, 40]
    res = match xs {
        [] => 0,
        [h, ..t] => h + sum(t),
    }
    print(res)
    classify = [0, 5, 12].map(match {
        0 => "zero",
        1..10 => "small",
        _ => "big",
    })
    print(classify)
    opt = [1, 3, 5].find(x => x % 2 == 0)
    print(match opt { null => -1, v => v })
    opt2 = [1, 4, 5].find(x => x % 2 == 0)
    print(match opt2 { null => -1, v => v * 10 })
"#;
    let input = "add 3,4\nadd -1,9\nsub 2\nnoop\n";
    let res = run_program_result("parsing", code, input, 500_000);
    // Note: "add -1,9" won't match first arm because guard x > 0 fails, so let's make sure
    // it would hit fail unless we handle it. Wait: let's check input!
    assert!(!res.ok);
    assert!(res.runtime_error.unwrap().contains("unexpected"));

    let input_ok = "add 3,4\nsub 2\nnoop\n\n";
    let res = run_program_result("parsing", code, input_ok, 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "5\n81\nPortal\ntrue\n");
    assert_eq!(
        res.part2.unwrap().output,
        "100\n[\"zero\", \"small\", \"big\"]\n-1\n40\n"
    );
}

#[test]
fn graph_algorithms_dijkstra_best_astar_toposort_count_paths_clique() {
    let code = r#"
part1:
    // Weighted graph with 2 tied shortest paths: a->b->d (cost 4) and a->c->d (cost 4)
    wg = wdigraph([("a", "b", 1), ("b", "d", 3), ("a", "c", 2), ("c", "d", 2), ("a", "d", 10)])
    best = dijkstra_best("a", "d", v => wg[v])
    cost, nodes = best!
    print(cost, nodes)

    dp = dijkstra_path("a", v => v == "d", v => wg[v])
    dcost, dpath = dp!
    print(dcost, dpath)

    // A* on 2D coordinates
    goal = (3, 2)
    ares = astar((0, 0), goal, p => [(p + d, 1) for d in DIRS4 if 0 <= (p + d)[0] <= 3 and 0 <= (p + d)[1] <= 2], p => manhattan(p, goal))
    acost, apath = ares!
    print(acost, len(apath))

part2:
    dag = digraph([("a", "b"), ("a", "c"), ("b", "d"), ("c", "d"), ("b", "c")])
    order = toposort(["d", "c", "b", "a"], dag)
    print(order!)
    print(count_paths("a", "d", v => dag[v]))

    cyc = digraph([("x", "y"), ("y", "x")])
    print(toposort(["x", "y"], cyc))

    ug = graph([("a", "b"), ("b", "c"), ("a", "c"), ("c", "d")])
    print(max_clique(ug))
    print(components(["a", "b", "c", "d", "z"], v => ug.get(v, [])))
"#;
    let res = run_program_result("graphs", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "4 {\"a\", \"b\", \"c\", \"d\"}\n4 [\"a\", \"b\", \"d\"]\n5 6\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "[\"a\", \"b\", \"c\", \"d\"]\n3\nnull\n[\"a\", \"b\", \"c\"]\n[[\"a\", \"b\", \"c\", \"d\"], [\"z\"]]\n"
    );
}

#[test]
fn intervals_and_bsearch() {
    let code = r#"
part1:
    ivs = [(10, 20), (1, 5), (5, 8), (15, 25), (30, 30)]
    merged = merge_intervals(ivs)
    print(merged)
    print(covered_len(ivs))
    rem = subtract_intervals([(0, 100)], [(10, 20), (50, 70)])
    print(rem)

part2:
    idx = bsearch(0, 1000, x => x * x >= 500)
    print(idx)
    print(bsearch(10, 5, x => true))
"#;
    let res = run_program_result("intervals", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "[(1, 8), (10, 25)]\n22\n[(0, 10), (20, 50), (70, 100)]\n"
    );
    assert_eq!(res.part2.unwrap().output, "23\n10\n");
}

#[test]
fn simulation_and_math_and_geometry() {
    let code = r#"
part1:
    val, steps = fixpoint(0, x => (x + 7) / 2)
    print(val, steps)
    start, period = cycle(10, x => 6 if x == 1 else x - 1)
    print(start, period)
    print(repeat(3, x => x * 2, 4))

    r, m = crt(2, 3, 3, 5)!
    print(r, m)
    print(crt(1, 4, 2, 6))
    print(mod_pow(2, 10, 1000), mod_inv(3, 11)!, mod_inv(2, 4))
    print(gcd(12, 18), lcm([4, 6, 15]))

part2:
    print(round(extrapolate([1, 4, 9], 4)))
    sol = solve([[2, 1], [1, -3]], [3, -2])!
    print(round(sol[0]), round(sol[1]))
    sq = [(0, 0), (4, 0), (4, 3), (0, 3)]
    print(shoelace2(sq), shoelace(sq))
    print(digits(255, 16), from_digits([1, 0, 1, 1], 2))
    print(isqrt(26), divmod(-7, 3), clamp(15, 0, 10))
"#;
    let res = run_program_result("sim_math", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "6 3\n4 6\n48\n8 15\nnull\n24 4 null\n6 60\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "25\n1 1\n24 12.0\n[15, 15] 11\n5 (-3, 2) 10\n"
    );
}

#[test]
fn combinatorics_collections_rotations_closures_and_mut_params() {
    let code = r#"
const:
    BASE = [10, 20, 30]

common:
    shared = [1, 2, 3]

    fn push_both(xs, v):
        xs.append(v)
        xs.append(v * 2)

    fn fact_rec(n):
        if n <= 1:
            return 1
        return n * fact_rec(n - 1)

part1:
    shared.append(99)
    print(shared, BASE)
    local = [5]
    push_both(local, 7)
    print(local, fact_rec(6))

    // Stored closure captures by value at creation time
    p = 10
    adder = x => p + x
    p = 999
    print(adder(5))

    // Lazy dict default compound assign
    m = {"a": 1}
    m["b", default=10] += 5
    m["a", default=100] += 2
    print(m["a"], m["b"], m["missing", default=42])
    print("missing" in m)

part2:
    // Part 2 gets fresh copy of common `shared`!
    print(shared)
    print(choose(10, 3), factorial(5), len(permutations([1, 2, 3])), len(combinations([1, 2, 3, 4], 2)))
    print(len(comb_rep([1, 2, 3], 2)), len(choices([0, 1], 3)), len(subsets([1, 2, 3])), len(all_pairs([1, 2, 3, 4])))
    print(product([1, 2], ["a", "b"]))

    ring = [1, 2, 3, 4]
    print(rotate(ring, 1), rotate(ring, 1, dir=RIGHT))
    ring.rotate!(2)
    print(ring)
    steps = ring.rotate_to!(2)
    print(ring, steps)

    print(rle([1, 1, 2, 3, 3, 3]))
    print(windows([1, 2, 3, 4], 3), chunks([1, 2, 3, 4, 5], 2))
    print(sorted([3, 1, 4, 1, 5], reverse=true, first=3))
    print(most_common(["b", "a", "b", "c", "b", "a"], 2))
"#;
    let res = run_program_result("combo", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "[1, 2, 3, 99] [10, 20, 30]\n[5, 7, 14] 720\n15\n3 15 42\nfalse\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "[1, 2, 3]\n120 120 6 6\n6 8 8 6\n[(1, \"a\"), (1, \"b\"), (2, \"a\"), (2, \"b\")]\n[2, 3, 4, 1] [4, 1, 2, 3]\n[3, 4, 1, 2]\n[2, 3, 4, 1] 3\n[(1, 2), (2, 1), (3, 3)]\n[[1, 2, 3], [2, 3, 4]] [[1, 2], [3, 4], [5]]\n[5, 4, 3]\n[(\"b\", 3), (\"a\", 2)]\n"
    );
}

#[test]
fn grid_dijkstra_bfs_multi_regions_and_directions() {
    let code = r##"
part1:
    g = Grid("191\n1#1\n111")
    d = g.dijkstra((0, 0), (a, b) => null if b == "#" else b.code() - "0".code())
    print(d[2, 0])
    print(g.only("#"), g.get(-1, 0, "?"), (0, 0) in g, (-1, 0) in g)
    print(turn_left(NORTH), turn_right(NORTH), turn_back(EAST))

part2:
    g = Grid("aab\nccb")
    print(len(g.regions()))
    print(g.rotate().rows)
    open = Grid("...\n...\n...")
    dm = open.bfs_multi([(0, 0), (2, 2)])
    print(dm[1, 1])
"##;
    let res = run_program_result("grid_ops", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "6\n(1, 1) ? true false\n(-1, 0) (1, 0) (-1, 0)\n"
    );
    assert_eq!(
        res.part2.unwrap().output,
        "3\n[\"ca\", \"ca\", \"bb\"]\n2\n"
    );
}

#[test]
fn compile_errors_report_russian_diagnostics_and_exact_lines() {
    // Type mismatch on line 3
    let bad_type = "part1:\n    x = 1\n    y = \"a\" + x\n    print(y)\n";
    let chk = check_program_result("bad", bad_type);
    assert!(!chk.ok);
    assert!(!chk.diagnostics.is_empty());
    assert_eq!(chk.diagnostics[0].line, 3);
    assert!(chk.generated_rust.is_empty());

    // Unchecked null-flow error
    let bad_null = r#"part1:
    g = Grid("ab\ncd")
    p = g.find("Z")
    print(g[p])
"#;
    let chk2 = check_program_result("null_err", bad_null);
    assert!(!chk2.ok);
    assert_eq!(chk2.diagnostics[0].line, 4);
    assert!(
        chk2.diagnostics[0].message.contains("null"),
        "msg={}",
        chk2.diagnostics[0].message
    );

    // Typo suggestion in Russian
    let typo = "part1:\n    print(sroted([3, 1, 2]))\n";
    let chk3 = check_program_result("typo", typo);
    assert!(!chk3.ok);
    assert_eq!(chk3.diagnostics[0].line, 2);
    assert!(
        chk3.diagnostics[0].message.contains("sorted"),
        "msg={}",
        chk3.diagnostics[0].message
    );

    // Wrapped in `aoc! { ... }` adjusts diagnostic line to match editor line!
    let wrapped_err = "use aoclang::aoc;\n\naoc! { bad {\npart1:\n    x = 1 + \"a\"\n}}\n";
    let chk4 = check_program_result("fallback", wrapped_err);
    assert!(!chk4.ok);
    assert_eq!(chk4.diagnostics[0].line, 5);
}

#[test]
fn step_limit_protects_against_infinite_loops() {
    let inf = r#"
part1:
    x = 0
    while true:
        x += 1
    print(x)
"#;
    let res = run_program_result("inf", inf, "", 5_000);
    assert!(!res.ok);
    assert!(res.diagnostics.is_empty());
    let err = res.runtime_error.expect("expected step limit error");
    assert!(err.contains("лимит шагов"), "err={err}");

    let inf_fp = r#"
part1:
    print(fixpoint(0, x => x + 1))
"#;
    let res2 = run_program_result("inf_fp", inf_fp, "", 5_000);
    assert!(!res2.ok);
    let err2 = res2.runtime_error.expect("expected step limit error");
    assert!(err2.contains("лимит шагов"), "err2={err2}");
}

#[test]
fn runs_all_docs_playground_presets() {
    let presets_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/src/data/presets.json");
    let text = std::fs::read_to_string(&presets_path)
        .unwrap_or_else(|e| panic!("failed reading {}: {e}", presets_path.display()));
    let presets: Vec<serde_json::Value> =
        serde_json::from_str(&text).expect("valid presets.json array");

    for preset in &presets {
        let id = preset["id"].as_str().expect("preset id");
        let block_name = preset["blockName"].as_str().expect("preset blockName");
        let code = preset["code"].as_str().expect("preset code");
        let input = preset["input"].as_str().expect("preset input");
        let profile = preset.get("profile").and_then(|v| v.as_str());
        let files_val = preset.get("files");
        let files_json = files_val.map(|v| v.to_string()).unwrap_or_default();

        let res = if profile.is_some() || files_val.is_some() {
            run_project_result(block_name, code, &files_json, input, 500_000, profile)
        } else {
            run_program_result(block_name, code, input, 500_000)
        };
        assert!(
            res.ok,
            "preset {id} failed: diagnostics={:?} runtime_error={:?}",
            res.diagnostics, res.runtime_error
        );
        assert!(res.diagnostics.is_empty(), "preset {id} had diagnostics");
        assert!(res.runtime_error.is_none(), "preset {id} had runtime_error");
        let p1 = res
            .part1
            .unwrap_or_else(|| panic!("preset {id} missing part1"));
        assert!(
            !p1.output.trim().is_empty(),
            "preset {id} empty part1 output"
        );

        let init1 = preset
            .get("initialPart1")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("preset {id} missing initialPart1"));
        assert_eq!(p1.output, init1, "preset {id} initialPart1 mismatch");

        if let Some(init2) = preset.get("initialPart2").and_then(|v| v.as_str()) {
            let p2 = res
                .part2
                .unwrap_or_else(|| panic!("preset {id} missing part2"));
            assert!(
                !p2.output.trim().is_empty(),
                "preset {id} empty part2 output"
            );
            assert_eq!(p2.output, init2, "preset {id} initialPart2 mismatch");
        }
    }
    assert!(
        presets.len() >= 16,
        "expected at least 16 presets in docs/src/data/presets.json, got {}",
        presets.len()
    );
}

#[test]
fn runs_all_docs_core_presets_from_presets_ts() {
    fn decode_ts_single_quoted(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('\'') => out.push('\''),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => break,
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    fn parse_ts_string_array_join(block: &str, key: &str) -> Option<String> {
        let pat = format!("{key}: [");
        let start = block.find(&pat)? + pat.len();
        let rest = &block[start..];
        let end = rest.find("].join('\\n')")?;
        let inner = &rest[..end];
        let mut lines = Vec::new();
        let mut chars = inner.char_indices().peekable();
        while let Some((_, ch)) = chars.next() {
            if ch == '\'' {
                let mut raw = String::new();
                while let Some((_, c)) = chars.next() {
                    if c == '\\' {
                        raw.push('\\');
                        if let Some((_, esc)) = chars.next() {
                            raw.push(esc);
                        }
                    } else if c == '\'' {
                        break;
                    } else {
                        raw.push(c);
                    }
                }
                lines.push(decode_ts_single_quoted(&raw));
            }
        }
        Some(lines.join("\n"))
    }

    fn parse_ts_single_prop(block: &str, key: &str) -> Option<String> {
        let pat = format!("{key}: '");
        let start = block.find(&pat)? + pat.len();
        let mut chars = block[start..].chars();
        let mut raw = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                raw.push('\\');
                if let Some(esc) = chars.next() {
                    raw.push(esc);
                }
            } else if c == '\'' {
                break;
            } else {
                raw.push(c);
            }
        }
        Some(decode_ts_single_quoted(&raw))
    }

    let ts_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/src/data/presets.ts");
    let ts_text = std::fs::read_to_string(&ts_path)
        .unwrap_or_else(|e| panic!("failed reading {}: {e}", ts_path.display()));
    let marker = "const CORE_PRESETS: PlaygroundPreset[] = [";
    let start = ts_text
        .find(marker)
        .expect("CORE_PRESETS declaration in presets.ts")
        + marker.len();
    let end = ts_text[start..]
        .find("\n];")
        .expect("end of CORE_PRESETS array")
        + start;
    let body = &ts_text[start..end];

    let mut checked = 0usize;
    for chunk in body.split("\n  {\n    id: '").skip(1) {
        let reconstructed = format!("    id: '{chunk}");
        let id = parse_ts_single_prop(&reconstructed, "id").expect("core preset id");
        let block_name =
            parse_ts_single_prop(&reconstructed, "blockName").expect("core preset blockName");
        let profile = parse_ts_single_prop(&reconstructed, "profile").expect("core preset profile");
        assert_eq!(profile, "core", "preset {id} must be core");
        let code = parse_ts_string_array_join(&reconstructed, "code").expect("core preset code");
        let input = parse_ts_single_prop(&reconstructed, "input").unwrap_or_default();
        let init1 =
            parse_ts_single_prop(&reconstructed, "initialPart1").expect("core preset initialPart1");

        let mut files_map = serde_json::Map::new();
        if let Some(files_idx) = reconstructed.find("files: {") {
            let files_tail = &reconstructed[files_idx + "files: {".len()..];
            if let Some(files_end) = files_tail.find("\n    },") {
                let files_body = &files_tail[..files_end];
                let mut pos = 0usize;
                while let Some(rel_q) = files_body[pos..].find('\'') {
                    let key_start = pos + rel_q + 1;
                    let key_end_rel = files_body[key_start..]
                        .find('\'')
                        .expect("closing quote for file key");
                    let file_key = &files_body[key_start..key_start + key_end_rel];
                    let after_key = &files_body[key_start + key_end_rel + 1..];
                    if let Some(arr_start) = after_key.find('[')
                        && let Some(arr_end) = after_key[arr_start..].find("].join('\\n')")
                    {
                        let snippet =
                            &after_key[arr_start..arr_start + arr_end + "].join('\\n')".len()];
                        let content = parse_ts_string_array_join(&format!("f: {snippet}"), "f")
                            .expect("file content array");
                        files_map.insert(file_key.to_string(), serde_json::Value::String(content));
                        pos = key_start
                            + key_end_rel
                            + 1
                            + arr_start
                            + arr_end
                            + "].join('\\n')".len();
                    } else {
                        break;
                    }
                }
            }
        }
        let files_json = serde_json::Value::Object(files_map).to_string();

        let chk = check_project_result(&block_name, &code, &files_json, Some("core"));
        assert!(
            chk.ok && chk.diagnostics.is_empty(),
            "CORE_PRESETS {id} check failed: {:?}",
            chk.diagnostics
        );
        let run = run_project_result(
            &block_name,
            &code,
            &files_json,
            &input,
            500_000,
            Some("core"),
        );
        assert!(
            run.ok && run.runtime_error.is_none(),
            "CORE_PRESETS {id} run failed: diags={:?} err={:?}",
            run.diagnostics,
            run.runtime_error
        );
        let p1 = run
            .part1
            .unwrap_or_else(|| panic!("preset {id} missing part1"));
        assert_eq!(p1.output, init1, "CORE_PRESETS {id} initialPart1 mismatch");
        checked += 1;
    }
    assert!(
        checked >= 2,
        "expected at least 2 CORE_PRESETS in docs/src/data/presets.ts, got {checked}"
    );
}

#[test]
fn edge_cases_null_coalesce_opt_truthiness_assert_cycle_and_loops() {
    let code = r#"
part1:
    // ?? is lazy and right-associative
    a = [1, 3].find(x => x % 2 == 0)
    b = [1, 4].find(x => x % 2 == 0)
    print(a ?? b ?? 99)
    print(a ?? 42)

    // Opt<T> truthiness checks both non-null AND inner value truthiness
    flags = [false, true]
    f_false = flags.find(x => not x)
    f_true = flags.find(x => x)
    f_null = flags.find(x => x and not x)
    print(1 if f_false else 0, 1 if f_true else 0, 1 if f_null else 0)
    print(1 if not f_false else 0, 1 if f_true and not f_false else 0)

    // Chained comparison & bitwise
    x = 5
    print(0 <= x < 10, 0 <= x < 5)
    print((6 & 3), (6 | 3), (6 ^ 3), (1 << 4), (-8 >> 1))

    // For-loop sees in-place mutation AND survives rebinding
    xs = [1, 2]
    seen = []
    for v in xs:
        seen.append(v)
        if v == 2:
            xs.append(3)
    print(seen)

    ys = [10, 20, 30]
    acc = []
    for v in ys:
        acc.append(v)
        ys = [99]
    print(acc, ys)

part2:
    // Assert passes
    assert 2 + 2 == 4
    assert 5 in 1..=5
    print("ok")
"#;
    let res = run_program_result("edges", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "4\n42\n0 1 0\n1 1\ntrue false\n2 7 5 16 -4\n[1, 2, 3]\n[10, 20, 30] [99]\n"
    );
    assert_eq!(res.part2.unwrap().output, "ok\n");

    // Failed assert reports values
    let fail_assert = "part1:\n    assert 2 + 2 == 5\n";
    let r = run_program_result("bad_assert", fail_assert, "", 100_000);
    assert!(!r.ok);
    assert!(r.runtime_error.unwrap().contains("4 == 5"));

    // count_paths on cyclic graph reports cycle error
    let cyc_paths = r#"
part1:
    g = digraph([("a", "b"), ("b", "a"), ("b", "c")])
    print(count_paths("a", "c", v => g[v]))
"#;
    let r2 = run_program_result("cyc_paths", cyc_paths, "", 100_000);
    assert!(!r2.ok);
    assert!(r2.runtime_error.unwrap().contains("цикл"));
}

fn collect_mdx_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_mdx_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("mdx") {
            out.push(path);
        }
    }
}

fn unescape_js_template(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('`') => out.push('`'),
                Some('$') => out.push('$'),
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_jsx_prop(tag: &str, prop: &str) -> Option<String> {
    let tpl_pat = format!("{prop}={{`");
    if let Some(start) = tag.find(&tpl_pat) {
        let rest = &tag[start + tpl_pat.len()..];
        let mut idx = 0usize;
        let bytes = rest.as_bytes();
        while idx < bytes.len() {
            if bytes[idx] == b'\\' {
                idx += 2;
                continue;
            }
            if bytes[idx] == b'`' && rest[idx + 1..].starts_with('}') {
                return Some(unescape_js_template(&rest[..idx]));
            }
            idx += 1;
        }
    }
    let str_pat = format!("{prop}=\"");
    if let Some(start) = tag.find(&str_pat) {
        let rest = &tag[start + str_pat.len()..];
        if let Some(end) = rest.find('"') {
            return Some(rest[..end].to_string());
        }
    }
    None
}

fn extract_fence_attr(info: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let pat = format!("{attr}={quote}");
        if let Some(start) = info.find(&pat) {
            let rest = &info[start + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn check_doc_fence_with_profile(
    name: &str,
    source: &str,
    profile_attr: Option<&str>,
    check_only: bool,
) -> Result<(), Vec<String>> {
    if let Some(raw_profile) = profile_attr {
        let profile = match raw_profile.trim() {
            "aoc" => aoclang_core::CompileProfile::Aoc,
            "core" => aoclang_core::CompileProfile::Core,
            "no_std" => aoclang_core::CompileProfile::NoStd,
            other => {
                return Err(vec![format!("unknown profile attribute {other:?}")]);
            }
        };
        let opts = aoclang_core::CompileOptions::for_profile(profile);
        return aoclang_core::compile_with_options(name, source, &opts)
            .map(|_| ())
            .map_err(|errs| errs.into_iter().map(|e| e.message).collect());
    }
    if check_only {
        return aoclang_core::compile_with_options(
            name,
            source,
            &aoclang_core::CompileOptions::default(),
        )
        .map(|_| ())
        .map_err(|errs| errs.into_iter().map(|e| e.message).collect());
    }
    let chk = check_program_result(name, source);
    if chk.ok {
        Ok(())
    } else {
        Err(chk.diagnostics.into_iter().map(|d| d.message).collect())
    }
}

fn indent_block(body: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    body.lines()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("{pad}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn docs_mdx_code_blocks_and_try_in_playground_compile() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let docs_dir = manifest_dir.join("../docs/src/content/docs");
    let presets_path = manifest_dir.join("../docs/src/data/presets.json");

    let presets_text = std::fs::read_to_string(&presets_path).expect("read presets.json");
    let presets_json: Vec<serde_json::Value> =
        serde_json::from_str(&presets_text).expect("parse presets.json");
    let valid_presets: HashSet<String> = presets_json
        .iter()
        .filter_map(|p| p["id"].as_str().map(str::to_string))
        .collect();

    let mut mdx_files = Vec::new();
    collect_mdx_files(&docs_dir, &mut mdx_files);
    assert!(!mdx_files.is_empty(), "expected .mdx files in docs/");

    let mut checked_aoc_blocks = 0usize;
    let mut skipped_snippets = 0usize;
    let mut checked_compile_errors = 0usize;
    let mut checked_rust_aoc = 0usize;
    let mut checked_try_tags = 0usize;
    let mut executed_try_inline = 0usize;
    let mut failures = Vec::new();

    for path in &mdx_files {
        let rel = path.strip_prefix(&docs_dir).unwrap_or(path).display();
        let content = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));

        // (indent_spaces, backtick_count, info_string, start_line_1based, body_lines)
        let mut open_fence: Option<(usize, usize, String, usize, Vec<String>)> = None;
        let mut outside_lines: Vec<(usize, &str)> = Vec::new();

        for (idx, raw_line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let indent = raw_line.bytes().take_while(|&b| b == b' ').count();
            let trimmed = &raw_line[indent..];

            if let Some((f_indent, f_ticks, f_info, f_start, mut f_body)) = open_fence.take() {
                let close_ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
                if close_ticks >= f_ticks && trimmed[close_ticks..].trim().is_empty() {
                    let dedented = f_body
                        .iter()
                        .map(|l| {
                            let strip = l.bytes().take(f_indent).take_while(|&b| b == b' ').count();
                            &l[strip..]
                        })
                        .collect::<Vec<_>>()
                        .join("\n");

                    let words: Vec<&str> = f_info.split_whitespace().collect();
                    let lang = words.first().copied().unwrap_or("");
                    if matches!(lang, "aoclang" | "aoc") {
                        let profile_attr = extract_fence_attr(&f_info, "profile");
                        let check_only = words.contains(&"check-only");
                        if words.contains(&"snippet") {
                            skipped_snippets += 1;
                        } else if words.contains(&"compile-error") {
                            checked_compile_errors += 1;
                            let expected = extract_fence_attr(&f_info, "expect");
                            let chk_res = check_doc_fence_with_profile(
                                "doc_err",
                                &dedented,
                                profile_attr.as_deref(),
                                check_only,
                            );
                            match chk_res {
                                Ok(()) => {
                                    failures.push(format!(
                                        "{rel}:{f_start}: `aoclang compile-error` block unexpectedly compiled!\n{dedented}"
                                    ));
                                }
                                Err(errs) if errs.is_empty() => {
                                    failures.push(format!(
                                        "{rel}:{f_start}: `aoclang compile-error` block unexpectedly compiled!\n{dedented}"
                                    ));
                                }
                                Err(errs) => {
                                    let joined = errs.join(" | ");
                                    if let Some(exp) = expected.as_deref()
                                        && !joined.contains(exp)
                                    {
                                        failures.push(format!(
                                            "{rel}:{f_start}: `aoclang compile-error` expected diagnostic containing {exp:?}, got: {joined:?}"
                                        ));
                                    }
                                    let allow_section = expected
                                        .as_deref()
                                        .is_some_and(|e| e.contains("ожидается секция"));
                                    let allow_unknown = expected
                                        .as_deref()
                                        .is_some_and(|e| e.contains("неизвестн"));
                                    if !allow_section && joined.contains("ожидается секция")
                                    {
                                        failures.push(format!(
                                            "{rel}:{f_start}: `aoclang compile-error` failed accidentally with missing section: {joined:?}"
                                        ));
                                    }
                                    if !allow_unknown && joined.contains("неизвестн") {
                                        failures.push(format!(
                                            "{rel}:{f_start}: `aoclang compile-error` failed accidentally with unknown identifier: {joined:?}"
                                        ));
                                    }
                                }
                            }
                        } else {
                            checked_aoc_blocks += 1;
                            if let Err(diags) = check_doc_fence_with_profile(
                                "doc_block",
                                &dedented,
                                profile_attr.as_deref(),
                                check_only,
                            ) {
                                failures.push(format!(
                                    "{rel}:{f_start}: `aoclang` block failed to compile: {:?}",
                                    diags
                                ));
                            }
                        }
                    } else if lang == "rust" && dedented.contains("aoc!") {
                        checked_rust_aoc += 1;
                        let chk = check_program_result("doc_rust", &dedented);
                        if !chk.ok {
                            failures.push(format!(
                                "{rel}:{f_start}: `rust` aoc! block failed to compile: {:?}",
                                chk.diagnostics
                            ));
                        }
                    }
                } else {
                    f_body.push(raw_line.to_string());
                    open_fence = Some((f_indent, f_ticks, f_info, f_start, f_body));
                }
                continue;
            }

            let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
            if ticks >= 3 && !trimmed[ticks..].contains('`') {
                let info = trimmed[ticks..].trim().to_string();
                open_fence = Some((indent, ticks, info, line_no, Vec::new()));
            } else {
                outside_lines.push((line_no, raw_line));
            }
        }

        if let Some((_, _, info, start_ln, _)) = open_fence {
            failures.push(format!("{rel}:{start_ln}: unclosed fence ({info:?})"));
        }

        // Scan `<TryInPlayground ... />` tags outside markdown code fences.
        let mut i = 0usize;
        while i < outside_lines.len() {
            let (start_ln, line_text) = outside_lines[i];
            if let Some(pos) = line_text.find("<TryInPlayground") {
                let mut tag_buf = String::from(&line_text[pos..]);
                let mut j = i;
                while !tag_buf.contains("/>") && j + 1 < outside_lines.len() {
                    j += 1;
                    tag_buf.push('\n');
                    tag_buf.push_str(outside_lines[j].1);
                }
                checked_try_tags += 1;

                if let Some(preset_id) = extract_jsx_prop(&tag_buf, "preset")
                    && !valid_presets.contains(&preset_id)
                {
                    failures.push(format!(
                        "{rel}:{start_ln}: <TryInPlayground> references unknown preset {preset_id:?}"
                    ));
                }

                if let Some(inline_code) = extract_jsx_prop(&tag_buf, "code") {
                    let block_name = extract_jsx_prop(&tag_buf, "name")
                        .unwrap_or_else(|| "try_inline".to_string());
                    let try_profile = extract_jsx_prop(&tag_buf, "profile");
                    let chk = if let Some(prof) = try_profile.as_deref() {
                        check_project_result(&block_name, &inline_code, "{}", Some(prof))
                    } else {
                        check_program_result(&block_name, &inline_code)
                    };
                    if !chk.ok {
                        failures.push(format!(
                            "{rel}:{start_ln}: <TryInPlayground name={block_name:?}> code failed check: {:?}",
                            chk.diagnostics
                        ));
                    } else if let Some(inline_input) = extract_jsx_prop(&tag_buf, "input") {
                        executed_try_inline += 1;
                        let run = if let Some(prof) = try_profile.as_deref() {
                            run_project_result(
                                &block_name,
                                &inline_code,
                                "{}",
                                &inline_input,
                                5_000_000,
                                Some(prof),
                            )
                        } else {
                            run_program_result(&block_name, &inline_code, &inline_input, 5_000_000)
                        };
                        if !run.ok {
                            failures.push(format!(
                                "{rel}:{start_ln}: <TryInPlayground name={block_name:?}> failed at runtime: {:?}",
                                run.runtime_error
                            ));
                        }
                    }
                }
                i = j + 1;
            } else {
                i += 1;
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} MDX documentation verification failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
    assert!(
        checked_aoc_blocks >= 30,
        "checked_aoc_blocks={checked_aoc_blocks}"
    );
    assert!(
        skipped_snippets >= 15,
        "skipped_snippets={skipped_snippets}"
    );
    assert!(
        checked_compile_errors >= 2,
        "checked_compile_errors={checked_compile_errors}"
    );
    assert!(checked_rust_aoc >= 2, "checked_rust_aoc={checked_rust_aoc}");
    assert!(
        checked_try_tags >= 20,
        "checked_try_tags={checked_try_tags}"
    );
    assert!(
        executed_try_inline >= 8,
        "executed_try_inline={executed_try_inline}"
    );
}

#[test]
fn regression_finding_1_common_init_nested_scopes_and_fn_isolation() {
    let code = r#"
const:
    DIRS = [10, 20]

common:
    seen = set()
    arr = [1, 2]

    fn current_total():
        return len(seen) + sum(arr) + sum(DIRS)

    fn record(v):
        // Local variable `arr` shadows `common` `arr` inside `fn` and must NOT overwrite `common.arr`!
        arr = [v]
        seen.add(arr[0])

    before = current_total()
    last = -1
    for i in 0..3:
        record(i * 5)
        last = i

    if last == 2:
        arr[0] = 100

part1:
    print(before, last, seen, arr)
    seen.add(999)
    arr.append(3)
    print(seen, arr)

part2:
    print(seen, arr)
"#;
    let res = run_program_result("reg_f1", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "33 2 {0, 5, 10} [100, 2]\n{0, 5, 10, 999} [100, 2, 3]\n"
    );
    assert_eq!(res.part2.unwrap().output, "{0, 5, 10} [100, 2]\n");
}

#[test]
fn regression_finding_2_compound_assign_and_place_eval_order_all_siblings() {
    let code = r#"
common:
    events = []
    fn ev(label, v):
        events.append(label)
        return v

part1:
    xs = [10, 20]
    xs[0] += xs.pop(0)
    print(xs)

    m = {"k": 1}
    m["k", default=0] += m.pop("k")
    print(m)

    d = {}
    d[ev("k1", 1), default=ev("def1", 10)] += ev("rhs1", 5)
    d[ev("k2", 1), default=ev("def2_unused", 99)] += ev("rhs2", 7)
    print(d, events)

    // Octave list += reads old list before RHS mutates it
    vec_xs = [10, 20]
    vec_xs += vec_xs.pop()
    print(vec_xs)

    // Active `for` loop watcher preserves original list when `+=` rebinds the loop variable
    iter_xs = [1, 2]
    log_iter = []
    for n in iter_xs:
        log_iter.append(n)
        if n == 1:
            iter_xs += 10
    print(log_iter, iter_xs)

    // Nested 2D list compound assign + rvalue compound assign + rotate! arg order
    events = []
    mat = [[1, 2], [3, 4]]
    mat[ev("i", 0)][ev("j", 1)] += ev("m_rhs", 20)
    [10, 20][ev("rv_idx", 0)] += ev("rv_rhs", 5)
    rows = [[1, 2, 3], [4, 5, 6]]
    rotate!(rows[ev("rot_recv", 0)], ev("rot_k", 1))
    print(mat, rows[0], events)
"#;
    let res = run_program_result("reg_f2", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        concat!(
            "[20]\n",
            "{\"k\": 2}\n",
            "{1: 22} [\"k1\", \"def1\", \"rhs1\", \"k2\", \"rhs2\"]\n",
            "[30, 40]\n",
            "[1, 2] [11, 12]\n",
            "[[1, 22], [3, 4]] [2, 3, 1] [\"i\", \"j\", \"m_rhs\", \"rv_idx\", \"rv_rhs\", \"rot_recv\", \"rot_k\"]\n",
        )
    );

    // Rvalue OOB index must error BEFORE evaluating RHS!
    let rval_oob = "part1:\n    [10][5] += fail(\"rhs_must_not_run\")\n";
    let err = run_program_result("reg_f2_oob", rval_oob, "", 100_000);
    assert!(!err.ok);
    let msg = err.runtime_error.unwrap();
    assert!(msg.contains("индекс 5 вне списка"), "msg={msg}");
    assert!(!msg.contains("rhs_must_not_run"), "msg={msg}");
}

#[test]
fn regression_finding_3_memory_and_output_amplification_guards() {
    let cases = [
        (
            "repeat_huge",
            "part1:\n    print(len(repeat(1, 100000000)))\n",
            "лимит памяти",
        ),
        (
            "str_mul_huge",
            "part1:\n    print(len(\"a\" * 2000000000))\n",
            "лимит памяти",
        ),
        (
            "list_concat_doubling",
            "part1:\n    xs = [1]\n    for _ in 0..30:\n        xs = xs ++ xs\n    print(len(xs))\n",
            "лимит памяти",
        ),
        (
            "rc_dag_print_bomb",
            concat!(
                "part1:\n",
                "    a0 = [1, 2, 3, 4]\n",
                "    a1 = [a0, a0, a0, a0]\n",
                "    a2 = [a1, a1, a1, a1]\n",
                "    a3 = [a2, a2, a2, a2]\n",
                "    a4 = [a3, a3, a3, a3]\n",
                "    a5 = [a4, a4, a4, a4]\n",
                "    a6 = [a5, a5, a5, a5]\n",
                "    a7 = [a6, a6, a6, a6]\n",
                "    a8 = [a7, a7, a7, a7]\n",
                "    a9 = [a8, a8, a8, a8]\n",
                "    a10 = [a9, a9, a9, a9]\n",
                "    a11 = [a10, a10, a10, a10]\n",
                "    print(a11)\n",
            ),
            "лимит объёма вывода",
        ),
    ];

    for (name, code, expected_err) in cases {
        let res = run_program_result(name, code, "", 5_000_000);
        assert!(!res.ok, "{name} unexpectedly succeeded");
        let err = res.runtime_error.unwrap_or_default();
        assert!(
            err.contains(expected_err),
            "{name}: expected {expected_err:?}, got {err:?}"
        );
    }
}

#[test]
fn regression_finding_4_stored_lambda_captures_shadowing_fnmut_and_nested_fork() {
    let code = r#"
common:
    p = 1
    seen = set()

    fn add_p(x):
        return x + p

    fn get_p():
        return p

    fn mark(x):
        seen.add(x)
        return len(seen)

    fn outer(p):
        // Parameter `p` shadows `common.p`, while `get_p()` still reads `common.p`!
        f = x => p + get_p() + x
        return f(3)

part1:
    // 1. Stored lambda snapshots `common.p` at creation time
    h = x => add_p(x)
    p = 2
    print(h(5))

    // 2. Stored lambda mutating `common.seen` via `fn mark` keeps mutations inside its own `FnMut`
    //    closure state across multiple HOF calls, without leaking to outer `seen`!
    f = x => mark(x)
    g = f
    // Sibling: outer stored lambda capturing `f` clones `f`'s closure state at capture time
    w = x => f(x)
    print([10, 20, 10].map(f))
    print([20, 30].map(f))
    print(g(99))
    print(w(77), w(77), w(88))
    print(f(77))
    print(seen)

    // 3. Stateful `FnMut` mutating a captured local container (`xs.pop()`)
    xs = [10, 20]
    pop_next = _ => xs.pop()
    print(pop_next(0), pop_next(0), xs)

    // 4. Local parameter shadowing `common` inside `fn`
    print(outer(10))
"#;
    let res = run_program_result("reg_f4", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        concat!(
            "6\n",
            "[1, 2, 2]\n",
            "[2, 3]\n",
            "1\n",
            "1 1 2\n",
            "4\n",
            "{}\n",
            "20 10 [10, 20]\n",
            "15\n",
        )
    );
}

#[test]
fn regression_finding_5_large_i64_coordinates_repeat_mul_and_ragged_grid() {
    let ok_code = r##"
part1:
    g = Grid("ab\ncd")
    big = 4294967296
    big1 = 4294967297
    print((big, 0) in g, (0, big1) in g, g.get(big, 0, "?"), g.get((0, big1), "!"))
    print("" * big1, "xy" * 0, "xy" * -4, repeat(7, 0), repeat(7, -2))
"##;
    let res = run_program_result("reg_f5_ok", ok_code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "false false ? !\n   [] []\n");

    let err_cases = [
        (
            "grid_write_2pow32",
            "part1:\n    g = Grid(\"a\")\n    g[4294967296, 0] = \"#\"\n",
            "вне сетки",
        ),
        (
            "repeat_2pow32_plus_1",
            "part1:\n    print(len(repeat(1, 4294967297)))\n",
            "лимит памяти",
        ),
        (
            "str_mul_2pow32_plus_1",
            "part1:\n    print(len(\"ab\" * 4294967297))\n",
            "лимит памяти",
        ),
        (
            "ragged_grid_precheck",
            "part1:\n    g = Grid([\"a\" * 100000, \"b\"])\n    print(g.w)\n",
            "сетка не прямоугольна",
        ),
    ];
    for (name, src, sub) in err_cases {
        let r = run_program_result(name, src, "", 500_000);
        assert!(!r.ok, "{name} should fail");
        let err = r.runtime_error.unwrap_or_default();
        // On 32-bit wasm32 `usize::try_from(4294967297)` fails with "слишком большое число повторений";
        // on 64-bit host `reserve_bytes` fails with "лимит памяти". Accept either clean message!
        let matches = err.contains(sub) || err.contains("слишком большое число повторений");
        assert!(matches, "{name}: unexpected error {err:?}");
    }
}

#[test]
fn regression_recursion_depth_450_succeeds_and_600_errors_cleanly() {
    let ok_rec = r#"
part1:
    fn down(n):
        if n == 0:
            return 0
        return 1 + down(n - 1)
    print(down(450))
"#;
    let r_ok = run_program_result("rec_450", ok_rec, "", 500_000);
    assert!(r_ok.ok, "{:?} {:?}", r_ok.diagnostics, r_ok.runtime_error);
    assert_eq!(r_ok.part1.unwrap().output, "450\n");

    let deep_rec = r#"
part1:
    fn down(n):
        if n == 0:
            return 0
        return 1 + down(n - 1)
    print(down(600))
"#;
    let r_err = run_program_result("rec_600", deep_rec, "", 500_000);
    assert!(!r_err.ok);
    let msg = r_err.runtime_error.unwrap_or_default();
    assert!(msg.contains("глубина вызовов"), "msg={msg}");
}

#[test]
fn regression_finding_7_partial_stdout_preserved_across_sections() {
    // 1. Crash in `common` preserves `setup_output`
    let c_crash = "common:\n    print(\"c_log\")\n    fail(\"c_boom\")\npart1:\n    print(1)\n";
    let rc = run_program_result("f7_c", c_crash, "", 100_000);
    assert!(!rc.ok);
    assert_eq!(rc.setup_output.as_deref(), Some("c_log\n"));
    assert!(rc.part1.is_none());
    assert_eq!(rc.runtime_error_line, Some(3));

    // 2. Crash in `part2` after `part1` succeeded and `part2` printed partial output
    let p2_crash = concat!(
        "common:\n    print(\"hdr\")\n",
        "part1:\n    print(\"ans1\")\n",
        "part2:\n    print(\"trace2\")\n    assert 10 == 20\n",
    );
    let rp2 = run_program_result("f7_p2", p2_crash, "", 100_000);
    assert!(!rp2.ok);
    let p1 = rp2.part1.expect("part1 completed");
    assert_eq!(p1.output, "hdr\nans1\n");
    assert!(!p1.interrupted);
    let p2 = rp2.part2.expect("part2 partial");
    assert_eq!(p2.output, "trace2\n");
    assert!(p2.interrupted);
    assert_eq!(rp2.runtime_error_line, Some(7));

    // 3. Single-part filter `Some(2)` prepends `common` stdout to `part2`
    let ok_two = "common:\n    print(\"hdr\")\npart1:\n    print(1)\npart2:\n    print(2)\n";
    let r_only2 = run_program_part_result("f7_only2", ok_two, "", Some(2), 100_000);
    assert!(r_only2.ok);
    assert!(r_only2.part1.is_none());
    let only2 = r_only2.part2.expect("part2");
    assert_eq!(only2.output, "hdr\n2\n");
    assert!(!only2.interrupted);
}

#[test]
fn curried_lambdas_redux_thunk_and_common_closure_isolation() {
    let src = r#"
common:
    seen = set()
    fn mark(x):
        seen.add(x)
        return len(seen)
    counter = x => mark(x)
    thunk = ctx => next => x => next(x + ctx)

part1:
    add = x => y => x + y
    step = thunk(10)(v => v * 3)
    print(add(7)(8), step(4))
    print(counter(100), counter(200), counter(100))

part2:
    // `part2` receives an isolated clone of `common.counter` (fresh `seen` set)
    print(counter(100), counter(300))
    adders = [1, 2, 3].map(k => x => x + k)
    print([f(10) for f in adders])
"#;
    let res = run_program_result("curried_thunk", src, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "15 42\n1 2 2\n");
    assert_eq!(res.part2.unwrap().output, "1 2\n[11, 12, 13]\n");
}

#[test]
fn large_all_pairs_pipeline_live_memory_recount_and_subsets_64mib_cap() {
    // 1) `all_pairs` on 2,000 items (~2M pairs, ~96 MiB > old 64 MiB limit) + tuple filter/map pipeline
    // 2) Loop dropping temporary 40 MiB lists 32 times (> 1.25 GiB cumulative, < 50 MiB live)
    let src = r#"
part1:
    pts = [(i, i % 5) for i in 0..2000]
    k = pts
        |> all_pairs
        |> filter((p, q) => p[1] != q[1])
        |> len
    print(k)

part2:
    acc = 0
    for _ in 0..32:
        tmp = repeat(1, 2_500_000)
        acc += len(tmp)
    print(acc)
"#;
    let res = run_program_result("large_pairs_gc", src, "", 50_000_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    // 2000 items split evenly into 5 buckets of 400: pairs with different bucket = C(2000,2) - 5*C(400,2) = 1999000 - 399000 = 1600000
    assert_eq!(res.part1.unwrap().output, "1600000\n");
    assert_eq!(res.part2.unwrap().output, "80000000\n");

    // 3) `subsets` still enforces its documented 64 MiB cap at n = 20
    let sub_err = run_program_result(
        "subsets_cap",
        "part1:\n    print(len(subsets(0..20)))\n",
        "",
        5_000_000,
    );
    assert!(!sub_err.ok);
    assert!(
        sub_err
            .runtime_error
            .as_deref()
            .unwrap_or_default()
            .contains("64 МиБ"),
        "unexpected error: {:?}",
        sub_err.runtime_error
    );
}

#[test]
fn spec_md_code_blocks_compile() {
    let spec_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../SPEC.md");
    let content = std::fs::read_to_string(&spec_path)
        .unwrap_or_else(|e| panic!("failed reading {}: {e}", spec_path.display()));

    let mut blocks: Vec<(String, usize, String)> = Vec::new();
    let mut open: Option<(usize, String, usize, Vec<String>)> = None;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim_start();
        if let Some((f_ticks, f_info, f_start, mut f_body)) = open.take() {
            let close_ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
            if close_ticks >= f_ticks && trimmed[close_ticks..].trim().is_empty() {
                blocks.push((f_info, f_start, f_body.join("\n")));
            } else {
                f_body.push(raw_line.to_string());
                open = Some((f_ticks, f_info, f_start, f_body));
            }
            continue;
        }
        let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
        if ticks >= 3 && !trimmed[ticks..].contains('`') {
            open = Some((
                ticks,
                trimmed[ticks..].trim().to_string(),
                line_no,
                Vec::new(),
            ));
        }
    }

    assert!(open.is_none(), "SPEC.md contains an unclosed code fence");
    let mut verified = HashSet::new();
    for (lang, line, src) in blocks {
        let snippet = src.trim();
        let wrap = |pre: &str| format!("part1:\n{pre}{}", indent_block(&src, 4));
        let (name, program, expected_error, expected_output) = if snippet.contains("Cargo.toml")
            && snippet.contains("src/main.rs")
        {
            verified.insert("tree");
            continue;
        } else if lang == "rust" && snippet.contains("aoc!") {
            ("day01", src.clone(), None, None)
        } else if snippet.starts_with("match line:") {
            (
                "match",
                wrap("    pts = set()\n    folds = []\n    line = \"\"\n"),
                None,
                None,
            )
        } else if snippet.starts_with("start = g.find(") {
            ("opt", wrap("    g = Grid(\"S\")\n"), None, None)
        } else if snippet.contains("while p > 0:") {
            (
                "while_opt",
                src.clone(),
                Some("значение может оказаться null"),
                None,
            )
        } else if snippet.contains("g = x => p + x") {
            (
                "lambda_opt",
                src.clone(),
                Some("стрелочная функция «g» использует «p», которое здесь может оказаться null"),
                None,
            )
        } else if snippet.contains("Bits([0, 3, 600])") {
            ("bits", src.clone(), None, Some("false 3 true 6020 6070\n"))
        } else if snippet.contains("Данные!{column}") {
            (
                "interpolation",
                wrap(""),
                None,
                Some("Данные!D2\nДанные!D3\n{row}\n{row}\n"),
            )
        } else if snippet.contains("xs[xs > 2]") {
            ("octave", wrap(""), None, None)
        } else if matches!(lang.as_str(), "aoc" | "aoclang" | "rust" | "") {
            ("example", src.clone(), None, None)
        } else {
            continue;
        };
        verified.insert(name);
        let chk = check_program_result(name, &program);
        let diag = chk
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        if let Some(expected) = expected_error {
            assert!(
                !chk.ok
                    && diag.contains(expected)
                    && !diag.contains("ожидается секция")
                    && !diag.contains("неизвестн"),
                "SPEC.md:{line} {name}: {diag}"
            );
            continue;
        }
        assert!(chk.ok, "SPEC.md:{line} {name}: {diag}");
        if let Some(out) = expected_output {
            let run = run_program_result(name, &program, "", 500000);
            assert!(
                run.ok && run.runtime_error.is_none(),
                "SPEC.md:{line}: {:?}",
                run.runtime_error
            );
            assert_eq!(run.part1.unwrap().output, out, "SPEC.md:{line}");
        }
    }
    for required in [
        "tree",
        "day01",
        "match",
        "opt",
        "while_opt",
        "lambda_opt",
        "octave",
        "bits",
        "interpolation",
    ] {
        assert!(
            verified.contains(required),
            "SPEC.md: missing {required} example"
        );
    }
}

#[test]
fn bits_and_u128_shifts_parity() {
    let code = r#"
part1:
    a = Bits([0, 63, 64, 600])
    b = Bits([63, 64, 200])
    m = ((a & b) << 1) | (a -- b)
    ws = [i * 2 for i in 0..700]
    cost, _ = astar(
        Bits([0, 600]),
        Bits([3, 603]),
        x => [(x << 1, 1), (x >> 1, 1)],
        x => abs(3 - (x.first() ?? 0)),
    )!
    inv = Bits([1, 3]).invert(5)
    u: u128 = 1
    u = u << 100
    print(len(a), a.overlaps(b), 600 in a, m.bits(), m.max_at(ws), m.sum_at(ws), inv.bits(), cost, u >> 100)
"#;
    let res = run_program_result("bits_parity", code, "", 5_000_000);
    assert!(
        res.ok,
        "unexpected error: {:?} {:?}",
        res.diagnostics, res.runtime_error
    );
    assert_eq!(
        res.part1.unwrap().output,
        "4 true true [0, 64, 65, 600] 1200 1458 [0, 2, 4] 3 1\n"
    );
}

#[test]
fn bits_empty_field_struct_and_pipe_parity() {
    let code = r#"
common:
    struct State:
        mask: Bits

part1:
    e = Bits()
    b = Bits([5, 600])
    s1 = State { mask: e }
    s2 = State { mask: b }
    print(e.empty, b.empty, s1.mask.empty, s2.mask.empty)
    print(e |> empty, b |> empty, e |> it.empty, b |> it.empty)
    print(b |> count(), b |> any(), b |> count, b |> any)
"#;
    let res = run_program_result("bits_empty_pipe", code, "", 500_000);
    assert!(
        res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
        "unexpected error: {:?} {:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.unwrap().output,
        concat!(
            "true false true false\n",
            "true false true false\n",
            "2 true 2 true\n",
        )
    );
}

#[test]
fn bits_32bit_boundary_and_verbatim_error_messages() {
    let ok_code = r#"
part1:
    b = Bits([5])
    big = 4294967296
    print((big + 5) in b, b.get(big + 5), b.contains(big + 5))
    print(b >> big, b >> (big + 1), Bits() << big)
"#;
    let ok_res = run_program_result("bits_32bit_ok", ok_code, "", 500_000);
    assert!(
        ok_res.ok && ok_res.runtime_error.is_none(),
        "unexpected error: {:?} {:?}",
        ok_res.diagnostics,
        ok_res.runtime_error
    );
    assert_eq!(
        ok_res.part1.unwrap().output,
        "false false false\nBits([]) Bits([]) Bits([])\n"
    );

    let err_cases = [
        (
            "ctor_neg",
            "part1:\n    b = Bits([-1])\n    print(b)\n",
            "строка 2: индекс бита Bits должен быть в 0..=16777216, получено -1",
        ),
        (
            "ctor_2pow32_plus_5",
            "part1:\n    b = Bits([4294967301])\n    print(b)\n",
            "строка 2: индекс бита Bits должен быть в 0..=16777216, получено 4294967301",
        ),
        (
            "with_bit_2pow32_plus_5",
            "part1:\n    b = Bits([5]).with_bit(4294967301)\n    print(b)\n",
            "строка 2: индекс бита Bits должен быть в 0..=16777216, получено 4294967301",
        ),
        (
            "without_bit_2pow32_plus_5",
            "part1:\n    b = Bits([5]).without_bit(4294967301)\n    print(b)\n",
            "строка 2: индекс бита Bits должен быть в 0..=16777216, получено 4294967301",
        ),
        (
            "flip_bit_2pow32_plus_5",
            "part1:\n    b = Bits([5]).flip_bit(4294967301)\n    print(b)\n",
            "строка 2: индекс бита Bits должен быть в 0..=16777216, получено 4294967301",
        ),
        (
            "invert_neg",
            "part1:\n    b = Bits([5]).invert(-1)\n    print(b)\n",
            "строка 2: ширина Bits.invert(n) должна быть в 0..=16777216, получено -1",
        ),
        (
            "invert_2pow32",
            "part1:\n    b = Bits([5]).invert(4294967296)\n    print(b)\n",
            "строка 2: ширина Bits.invert(n) должна быть в 0..=16777216, получено 4294967296",
        ),
        (
            "shl_neg",
            "part1:\n    b = Bits([5]) << -3\n    print(b)\n",
            "строка 2: сдвиг Bits влево не может быть отрицательным: -3",
        ),
        (
            "shl_2pow32",
            "part1:\n    b = Bits([5]) << 4294967296\n    print(b)\n",
            "строка 2: результат сдвига Bits влево выходит за предел 16777216 бит (4294967301)",
        ),
        (
            "shr_neg",
            "part1:\n    b = Bits([5]) >> -4\n    print(b)\n",
            "строка 2: сдвиг Bits вправо не может быть отрицательным: -4",
        ),
        (
            "max_at_oob",
            "part1:\n    print(Bits([5]).max_at([1, 2]))\n",
            "строка 2: Bits.max_at: индекс бита 5 вне списка длины 2",
        ),
        (
            "min_at_oob",
            "part1:\n    print(Bits([5]).min_at([1, 2]))\n",
            "строка 2: Bits.min_at: индекс бита 5 вне списка длины 2",
        ),
        (
            "sum_at_oob",
            "part1:\n    print(Bits([5]).sum_at([1, 2]))\n",
            "строка 2: Bits.sum_at: индекс бита 5 вне списка длины 2",
        ),
    ];

    for (name, src, expected) in err_cases {
        let res = run_program_result(name, src, "", 500_000);
        assert!(!res.ok, "{name} unexpectedly succeeded");
        let expected_full = format!("aoc! {name}, {expected}");
        assert_eq!(
            res.runtime_error.as_deref(),
            Some(expected_full.as_str()),
            "{name}: error message mismatch"
        );
    }
}

#[test]
fn bits_memory_and_output_guards() {
    let cases = [
        (
            "str_huge_bits_hits_output_limit",
            concat!(
                "part1:\n",
                "    b = Bits().invert(16777216)\n",
                "    print(str(b))\n",
            ),
            "превышен лимит объёма вывода (8 МиБ)",
        ),
        (
            "bits_invert_bulk_alloc_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 1000000000\n",
                "    s2 = \"a\" * 1000000000\n",
                "    s3 = \"a\" * 146000000\n",
                "    b = Bits().invert(16777216)\n",
                "    print(len(s1), len(s2), len(s3), b.count())\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_ctor_bulk_alloc_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 1000000000\n",
                "    s2 = \"a\" * 1000000000\n",
                "    s3 = \"a\" * 146000000\n",
                "    b = Bits([16777216])\n",
                "    print(len(s1), len(s2), len(s3), b.count())\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_shl_bulk_alloc_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 1000000000\n",
                "    s2 = \"a\" * 1000000000\n",
                "    s3 = \"a\" * 146000000\n",
                "    b = Bits([0]) << 16777216\n",
                "    print(len(s1), len(s2), len(s3), b.count())\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_method_bits_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 950000000\n",
                "    s2 = \"a\" * 950000000\n",
                "    b = Bits().invert(16777216)\n",
                "    print(len(s1), len(s2), len(b.bits()))\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_for_loop_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 900000000\n",
                "    s2 = \"a\" * 900000000\n",
                "    b = Bits().invert(16777216)\n",
                "    for i in b:\n",
                "        print(len(s1), len(s2), i)\n",
                "        break\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_comprehension_guard",
            concat!(
                "part1:\n",
                "    s1 = \"a\" * 900000000\n",
                "    s2 = \"a\" * 900000000\n",
                "    b = Bits().invert(16777216)\n",
                "    xs = [i for i in b]\n",
                "    print(len(s1), len(s2), len(xs))\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
        (
            "bits_list_comp_bulk_alloc_guard",
            concat!(
                "part1:\n",
                "    vals = [Bits([16777216]) for _ in 0..1200]\n",
                "    print(len(vals))\n",
            ),
            "превышен лимит памяти выполнения (2 ГиБ)",
        ),
    ];

    for (name, src, expected_sub) in cases {
        let res = run_program_result(name, src, "", 5_000_000);
        assert!(!res.ok, "{name} unexpectedly succeeded");
        let err = res.runtime_error.unwrap_or_default();
        assert!(
            err.contains(expected_sub),
            "{name}: expected {expected_sub:?}, got {err:?}"
        );
    }
}

#[test]
fn dijkstra_path_and_astar_tie_breaking_parity() {
    let code = r#"
part1:
    for w in [1, 65535, 65536, 70000]:
        g_fwd = {0: [(1, w), (2, w)], 1: [(3, w)], 2: [(3, w)], 3: []}
        g_rev = {0: [(2, w), (1, w)], 1: [(3, w)], 2: [(3, w)], 3: []}
        c1, p1 = dijkstra_path(0, 3, u => g_fwd[u])!
        c2, p2 = dijkstra_path(0, 3, u => g_rev[u])!
        ac1, ap1 = astar(0, 3, u => g_fwd[u], _ => 0)!
        ac2, ap2 = astar(0, 3, u => g_rev[u], _ => 0)!
        print(c1, p1, c2, p2, ac1, ap1, ac2, ap2)

    // A* tied-f with different g: larger g must be expanded before smaller g
    // Path A: 0 -> 1 (cost 2*w, h=w => f=3*w) -> 3 (cost w, h=0 => f=3*w, g=3*w)
    // Path B: 0 -> 2 (cost w, h=2*w => f=3*w) -> 3 (cost 2*w, h=0 => f=3*w, g=3*w)
    // Even if node 2 is listed first (smaller id), node 1 has higher g (2*w > w) at equal f=3*w.
    for w in [1, 70000]:
        g_tie = {
            0: [(2, w), (1, 2 * w)],
            1: [(3, w)],
            2: [(3, 2 * w)],
            3: [],
        }
        h = {0: 3 * w, 1: w, 2: 2 * w, 3: 0}
        c, p = astar(0, 3, u => g_tie[u], u => h[u])!
        print(c, p)
"#;
    let res = run_program_result("path_tie_breaking", code, "", 1_000_000);
    assert!(
        res.ok && res.diagnostics.is_empty() && res.runtime_error.is_none(),
        "unexpected error: {:?} {:?}",
        res.diagnostics,
        res.runtime_error
    );
    assert_eq!(
        res.part1.unwrap().output,
        concat!(
            "2 [0, 1, 3] 2 [0, 2, 3] 2 [0, 1, 3] 2 [0, 2, 3]\n",
            "131070 [0, 1, 3] 131070 [0, 2, 3] 131070 [0, 1, 3] 131070 [0, 2, 3]\n",
            "131072 [0, 1, 3] 131072 [0, 2, 3] 131072 [0, 1, 3] 131072 [0, 2, 3]\n",
            "140000 [0, 1, 3] 140000 [0, 2, 3] 140000 [0, 1, 3] 140000 [0, 2, 3]\n",
            "3 [0, 1, 3]\n",
            "210000 [0, 1, 3]\n",
        )
    );
}

#[test]
fn shift_parity_bits_and_sized_ints() {
    let ok_code = r#"
part1:
    b = Bits([5, 70])
    u64_msb: u64 = (1 as u64) << (63 as u8)
    u128_big: u128 = (1 as u128) << (64 as u8)
    print(b >> u64_msb, b >> u128_big, Bits() << u128_big)

    u: u128 = 1
    k_i8: i8 = 10
    s: i128 = -16
    k_u8: u8 = 2
    x = 3
    k_u32: u32 = 4
    print(u << k_i8, (u << k_i8) >> k_i8, s << k_u8, s >> k_u8, x << k_u32, (x << k_u32) >> k_u32)
"#;
    let ok_res = run_program_result("shifts_ok", ok_code, "", 500_000);
    assert!(
        ok_res.ok && ok_res.diagnostics.is_empty() && ok_res.runtime_error.is_none(),
        "unexpected error: {:?} {:?}",
        ok_res.diagnostics,
        ok_res.runtime_error
    );
    assert_eq!(
        ok_res.part1.unwrap().output,
        "Bits([]) Bits([]) Bits([])\n1024 1 -64 -4 48 3\n"
    );

    let err_cases = [
        (
            "bits_shr_neg_i128_under_i64_min",
            concat!(
                "part1:\n",
                "    s: i128 = -((1 as i128) << (64 as u8)) - 1\n",
                "    print(Bits([5]) >> s)\n",
            ),
            "сдвиг Bits вправо не может быть отрицательным: -9223372036854775808",
        ),
        (
            "bits_shl_neg_i128_under_i64_min",
            concat!(
                "part1:\n",
                "    s: i128 = -((1 as i128) << (64 as u8)) - 1\n",
                "    print(Bits([5]) << s)\n",
            ),
            "сдвиг Bits влево не может быть отрицательным: -9223372036854775808",
        ),
        (
            "empty_bits_shl_neg_i128_under_i64_min",
            concat!(
                "part1:\n",
                "    s: i128 = -((1 as i128) << (64 as u8)) - 1\n",
                "    print(Bits() << s)\n",
            ),
            "сдвиг Bits влево не может быть отрицательным: -9223372036854775808",
        ),
        (
            "bits_shl_u128_2pow64",
            concat!(
                "part1:\n",
                "    u: u128 = (1 as u128) << (64 as u8)\n",
                "    print(Bits([5]) << u)\n",
            ),
            "результат сдвига Bits влево выходит за предел 16777216 бит",
        ),
        (
            "u128_shl_neg_i8",
            concat!(
                "part1:\n",
                "    u: u128 = 1\n",
                "    k: i8 = -1\n",
                "    print(u << k)\n",
            ),
            "сдвиг вне допустимого диапазона",
        ),
        (
            "i128_shl_oob_u8",
            concat!(
                "part1:\n",
                "    s: i128 = 1\n",
                "    k: u8 = 128\n",
                "    print(s << k)\n",
            ),
            "сдвиг вне допустимого диапазона",
        ),
    ];

    for (name, src, expected_sub) in err_cases {
        let res = run_program_result(name, src, "", 500_000);
        assert!(!res.ok, "{name} unexpectedly succeeded");
        let err = res.runtime_error.unwrap_or_default();
        assert!(
            err.contains(expected_sub),
            "{name}: expected {expected_sub:?}, got {err:?}"
        );
    }
}

#[test]
fn interpolation_core_and_aoc() {
    let body = r#"
    column = "D"
    row = 2
    print("Данные!{column}{row}")
    print("Данные!{column}{row + 1}")
    print("{{row}}", '{row}', "{row}", "a{row}x")
    print("42".matches("{int}"), "{row * 2}", "{[1, 2][0]}", "{'тест'.upper()}")
    print("{}" + "{}", "{row}\n{row}", "{{{row}}}", "{'}'}")
    print("{dbg(row)}{dbg(row + 1)}")
"#;
    let expected =
        "Данные!D2\nДанные!D3\n{row} {row} 2 a2x\ntrue 4 1 ТЕСТ\n{}{} 2\n2 {2} }\n2323\n";
    for run in [
        run_project_result(
            "main.aoc",
            &format!("fn main():{body}"),
            "{}",
            "",
            500_000,
            Some("core"),
        ),
        run_program_result("interpolation", &format!("part1:{body}"), "", 500_000),
    ] {
        assert!(run.ok, "{:?} {:?}", run.diagnostics, run.runtime_error);
        assert_eq!(run.part1.unwrap().output, expected);
    }
}

#[test]
fn scientific_prelude_accepts_scalar_and_vector_inputs() {
    use aoclang_core::math;
    let mut source = String::from("fn main():\n");
    for name in math::NAMES {
        let f = math::lookup(name).unwrap();
        let args = match f.arity {
            0 => "",
            1 => "1",
            2 => "1,2",
            3 => "1,2,3",
            _ => unreachable!(),
        };
        source.push_str(&format!("    print({name}({args}))\n"));
        if f.arity == 1 {
            source.push_str(&format!("    print({name}([1,1]))\n"));
        }
    }
    let run = run_project_result("math.aoc", &source, "{}", "", 300_000, Some("core"));
    assert!(run.ok, "{:?} {:?}", run.diagnostics, run.runtime_error);
    assert_eq!(
        run.part1.unwrap().output.lines().count(),
        source.lines().count() - 1
    );
}

#[test]
fn directives_preserve_source_lines_and_module_scope() {
    let source = "#define VALUE false\n#ifdef VALUE\nimport ./helper as h\n#endif\nfn main():\n    #if VALUE\n    syntax !!!\n    #else\n    print(log2(h::size()), \"VALUE\")\n    #endif\n";
    let files = r##"{"helper.aoc":"#ifndef VALUE\n#define SIZE 1024\npub fn size() -> int:\n    return SIZE\n#endif\n"}"##;
    let run = run_project_result("main.aoc", source, files, "", 300_000, Some("core"));
    assert!(run.ok, "{:?} {:?}", run.diagnostics, run.runtime_error);
    assert_eq!(run.part1.unwrap().output.trim(), "10.0 VALUE");
    let bad = check_project_result(
        "main.aoc",
        &source.replace("log2(h::size())", "log2()"),
        files,
        Some("core"),
    );
    assert_eq!(bad.diagnostics[0].line, 9);
}

#[test]
fn interpreter_parity() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../tests/parity.json")).unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let policy = case["policy"].as_str().unwrap();
        let files = if policy.is_empty() {
            "{}".into()
        } else {
            serde_json::json!({"aoclang.toml":format!("[codegen]\noverflow=\"{policy}\"\n")})
                .to_string()
        };
        let run = run_project_result(
            "main.aoc",
            case["code"].as_str().unwrap(),
            &files,
            "",
            500000,
            case["profile"].as_str(),
        );
        let expected = case["output"].as_str().unwrap();
        let ok = if let Some(line) = case["line"].as_u64() {
            !run.ok
                && run
                    .runtime_error
                    .as_ref()
                    .is_some_and(|s| s.contains(expected))
                && run.runtime_error_line == Some(line as u32)
        } else {
            run.ok && run.part1.as_ref().is_some_and(|p| p.output == expected)
        };
        if !ok {
            failures.push(format!(
                "{}: {:?} {:?} {:?} {:?}",
                case["name"],
                run.diagnostics,
                run.runtime_error,
                run.runtime_error_line,
                run.part1.map(|p| p.output)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn interpolation_resolves_template_receivers_and_shadowing() {
    for (src, want) in [
        (
            r#"fn parse(s: str) -> str:
    return s
fn main():
    x = 20
    print(parse("{x}"))
"#,
            "20\n",
        ),
        (
            r#"struct Foo:
    n: int
impl Foo:
    fn scan(self,s: str) -> str:
        return s
fn main():
    f = Foo { n: 9 }
    print(f.scan("{f.n}"))
"#,
            "9\n",
        ),
        (
            r#"fn main():
    print("42".matches((("{int}"))))
    n = "42" |> parse(("{int}"))!
    print(n)
"#,
            "true\n42\n",
        ),
        (
            r#"fn main():
    str = 1
    print("{42}")
"#,
            "42\n",
        ),
    ] {
        let run = run_project_result("main", src, "{}", "", 100000, Some("core"));
        assert!(
            run.ok,
            "{src} {:?} {:?}",
            run.diagnostics, run.runtime_error
        );
        assert_eq!(run.part1.unwrap().output, want, "{src}");
    }
}

#[test]
fn bounded_stack() {
    const CHILD: &str = "AOCLANG_STACK_REGRESSION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args(["--exact", "bounded_stack", "--nocapture"])
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        return;
    }
    let worker = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
    worker.spawn(|| {
        for depth in [450, 500, 600] {
            let function = format!("part1:\n    fn down(n):\n        if n == 0:\n            return 0\n        return 1 + down(n - 1)\n    print(down({depth}))\n");
            let method = format!("struct Counter:\n    base: int\npart1:\n    impl Counter:\n        fn down(self,n: int) -> int:\n            if n == 0:\n                return self.base\n            return 1 + self.down(n - 1)\n    c = Counter {{ base: 0 }}\n    print(c.down({depth}))\n");
            let closure = function.replace("print(down(", "f = x => down(x)\n    print(f(");
            // Each map iteration enters a function and an immediate closure.
            let callback = format!("part1:\n    fn bounce(n):\n        if n == 0:\n            return 0\n        return [1].map(_ => bounce(n - 1))[0]\n    print(bounce({}))\n", depth / 2);
            for (name, src, want) in [
                ("function", function, "450\n"),
                ("method", method, "450\n"),
                ("closure", closure, "450\n"),
                ("callback", callback, "0\n"),
            ] {
                eprintln!("{name} {depth}");
                let r = run_program_result(name, &src, "", 500000);
                assert!(r.diagnostics.is_empty(), "{:?}",r.diagnostics);
                if depth == 450 {
                    assert!(r.ok, "{:?}", r.runtime_error);
                    assert_eq!(r.part1.unwrap().output, want);
                } else {
                    assert!(r.runtime_error.as_deref().is_some_and(|s|s.contains("глубина вызовов (500)")), "{:?}", r.runtime_error);
                }
            }
        }
    }).unwrap().join().unwrap();
}
