//! Regression and parity tests for Milestone M5 (`aoclang-wasm`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use aoclang_wasm::{
    HostModule, HostValue, lint_program_result, lint_project_result, run_program_result,
    run_project_part_result, run_project_result, run_project_with_host,
};

fn run_core(code: &str, policy: Option<&str>) -> aoclang_wasm::RunResult {
    let files = match policy {
        Some(p) => {
            serde_json::json!({ "aoclang.toml": format!("[codegen]\noverflow = \"{p}\"\n") })
                .to_string()
        }
        None => "{}".to_string(),
    };
    run_project_result("main.aoc", code, &files, "", 500_000, Some("core"))
}

fn run_nostd(code: &str) -> aoclang_wasm::RunResult {
    run_project_result("main.aoc", code, "{}", "", 500_000, Some("nostd"))
}

#[test]
fn m5_61_vfs_empty_and_type_only_modules_do_not_collide_ast_ids() {
    let main_src = r#"import ./empty
import ./types
import ./logic as lg

fn main():
    print(lg::classify(1), lg::classify(4), lg::apply_added(10, 5))
"#;
    let empty_src = "// empty module\n";
    let types_src = r#"pub struct Boxed:
    v: int
"#;
    let logic_src = r#"pub fn classify(x: int) -> str:
    return match x:
        1 => "one"
        _ => "many"

pub fn apply_added(base: int, y: int) -> int:
    f = z => base + z
    return f(y)
"#;
    let files = serde_json::json!({
        "empty.aoc": empty_src,
        "types.aoc": types_src,
        "logic.aoc": logic_src,
    })
    .to_string();
    let res = run_project_result("main.aoc", main_src, &files, "", 100_000, Some("core"));
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "one many 15\n");
}

#[test]
fn m5_62_unit_enum_variant_in_match_and_closures() {
    let code = r#"enum Color:
    Red
    Green
    Blue

fn label_stmt(c: Color) -> int:
    match c:
        Red => return 10
        Green => return 20
        Blue => return 30

fn label_expr(c: Color) -> int:
    return match c:
        Red => 1
        Green => 2
        Blue => 3

fn main():
    base = 999
    f = c => match c:
        Red => 100 + base
        Green => 200 + base
        Blue => 300 + base
    print(label_stmt(Color::Red), label_stmt(Color::Green), label_stmt(Color::Blue))
    print(label_expr(Color::Red), label_expr(Color::Green), label_expr(Color::Blue))
    print(f(Color::Red), f(Color::Green), f(Color::Blue))
"#;
    let res = run_core(code, None);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "10 20 30\n1 2 3\n1099 1199 1299\n"
    );
}

#[test]
fn m5_63_unicode_string_slicing_and_memory_guards() {
    let code = r#"import std::aoc::*

fn main():
    s = "абвгд"
    print(s[1:4], s[::-1], s[3:0:-2], s[10:20])
    g = Grid(["ab", "cd"])
    print(g.rows, g.cols)
    print(g.rotate().rows)
    print(g.flip().rows)
    print(g.transpose().rows)
    print("10, -20, x-30, -40".nums())
"#;
    let res = run_core(code, None);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "бвг дгвба гб \n[\"ab\", \"cd\"] [\"ac\", \"bd\"]\n[\"ca\", \"db\"]\n[\"cd\", \"ab\"]\n[\"ac\", \"bd\"]\n[10, -20, 30, -40]\n"
    );
}

#[test]
fn m5_64_direct_float_to_int_and_int_to_f32_casts() {
    let code = r#"fn main():
    big: float = 1e20
    neg_big: float = -1e20
    print(big as i64, big as i8, big as u8, neg_big as i8, neg_big as u8)
    // 2^53 + 2^29 + 1 = 9007199791611905: direct i64->f32 rounds up, whereas via f64 rounds down!
    n: i64 = 9007199791611905
    direct_f32: f32 = n as f32
    f64_step: f32 = (n as float) as f32
    f64_bits: i64 = f64_step as i64
    f32_bits: i64 = direct_f32 as i64
    print(f32_bits > f64_bits)
"#;
    let res = run_core(code, None);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        format!("{} 127 255 -128 0\ntrue\n", i64::MAX)
    );
    let literal = run_core(
        "fn main():\n    n: f32 = 9007199791611905\n    print(n as i64)\n",
        None,
    );
    assert_eq!(
        literal.part1.unwrap().output,
        format!("{}\n", 9007199791611905f32 as i64)
    );
    let n: i64 = 9_007_199_791_611_905;
    assert_ne!((n as f32).to_bits(), ((n as f64) as f32).to_bits());
}

#[test]
fn m5_65_144_145_148_tuple_unary_float_pow_policies() {
    let sat_code = r#"fn main():
    min_i64: i64 = -9223372036854775807 - 1
    print(-min_i64)
    t_i64 = (min_i64, 5)
    print(-t_i64)
    min_i8: i8 = -128
    t_i8 = (min_i8, 10 as i8)
    print(-t_i8)
    u2: u8 = 2
    u8e: u8 = 8
    n2: i8 = -2
    i7: i8 = 7
    i8e: i8 = 8
    u200: u8 = 200
    u10: u8 = 10
    u100: u8 = 100
    u250: u8 = 250
    u20: u8 = 20
    u25: u8 = 25
    u5: u8 = 5
    u30: u8 = 30
    print((u200, u10) + (u100, u250))
    print((u10, u20) - (u25, u5))
    print((u20, u30) * u20)
    print(u2 ** u8e, n2 ** i7, n2 ** i8e)
"#;
    let sat_res = run_core(sat_code, Some("saturating"));
    assert!(
        sat_res.ok,
        "{:?} {:?}",
        sat_res.diagnostics, sat_res.runtime_error
    );
    assert_eq!(
        sat_res.part1.unwrap().output,
        "9223372036854775807\n(9223372036854775807, -5)\n(127, -10)\n(255, 255)\n(0, 15)\n(255, 255)\n255 -128 127\n"
    );

    let chk_neg = run_core(
        "fn main():\n    x: i8 = -128\n    y: i8 = 1\n    print(-(x, y))\n",
        Some("checked"),
    );
    assert!(!chk_neg.ok && chk_neg.runtime_error.is_some());

    let chk_pow = run_core(
        "fn main():\n    a: u8 = 2\n    b: u8 = 8\n    print(a ** b)\n",
        Some("checked"),
    );
    assert!(!chk_pow.ok && chk_pow.runtime_error.is_some());

    let wrap_code = r#"fn main():
    u2: u8 = 2
    u8e: u8 = 8
    u100: u8 = 100
    n3: i8 = -3
    i5: i8 = 5
    u200: u8 = 200
    u10: u8 = 10
    u250: u8 = 250
    print(u2 ** u8e, u2 ** u100, n3 ** i5)
    print((u200, u10) + (u100, u250))
"#;
    let wrap_res = run_core(wrap_code, Some("wrapping"));
    assert!(
        wrap_res.ok,
        "{:?} {:?}",
        wrap_res.diagnostics, wrap_res.runtime_error
    );
    assert_eq!(wrap_res.part1.unwrap().output, "0 0 13\n(44, 4)\n");

    let f32_code = r#"fn main():
    zero: f32 = 0.0 as f32
    one: f32 = 1.0 as f32
    five: f32 = 5.0 as f32
    three: f32 = 3.0 as f32
    a: f32 = one / zero
    b: f32 = five % zero
    c: f32 = -five % three
    t = (one, -five) / zero
    print(a, b != b, c, t[0])
"#;
    let f32_res = run_core(f32_code, None);
    assert!(
        f32_res.ok,
        "{:?} {:?}",
        f32_res.diagnostics, f32_res.runtime_error
    );
    assert_eq!(f32_res.part1.unwrap().output, "inf true -2.0 inf\n");

    let nostd_code = r#"fn main():
    a = 1.0 / 0.0
    b = 5.0 % 0.0
    c = -5.0 % 3.0
    t = (1.0, 2.0) / 0.0
    assert a > 1.0e300 and b != b and c == -2.0 and t[0] > 1.0e300
"#;
    let nostd_res = run_nostd(nostd_code);
    assert!(
        nostd_res.ok,
        "{:?} {:?}",
        nostd_res.diagnostics, nostd_res.runtime_error
    );
}

#[test]
fn m5_66_116_solve_extrapolate_max_clique_guards_and_nan_rejection() {
    let nan_code = r#"import std::aoc::*

fn main():
    zero: f32 = 0.0 as f32
    one: f32 = 1.0 as f32
    nan: float = (zero / zero) as float
    inf: float = (one / zero) as float
    print(solve([[nan, 1.0], [0.0, 1.0]], [1.0, 1.0]))
    print(solve([[1.0, 0.0], [0.0, 1.0]], [inf, 1.0]))
    print(solve([[2.0, 1.0], [1.0, 3.0]], [5.0, 10.0]))
"#;
    let nan_res = run_core(nan_code, None);
    assert!(
        nan_res.ok,
        "{:?} {:?}",
        nan_res.diagnostics, nan_res.runtime_error
    );
    assert_eq!(nan_res.part1.unwrap().output, "null\nnull\n[1.0, 3.0]\n");

    let big_extrap = r#"import std::aoc::*

fn main():
    ys = [(i * i) as float for i in 0..200]
    print(extrapolate(ys, 200.0))
"#;
    let lim = run_project_result("main.aoc", big_extrap, "{}", "", 500, Some("core"));
    assert!(!lim.ok);
    assert!(
        lim.runtime_error
            .as_deref()
            .is_some_and(|e| e.contains("превышен лимит шагов")),
        "expected step limit, got: {:?} {:?}",
        lim.diagnostics,
        lim.runtime_error
    );

    let big_solve = r#"import std::aoc::*

fn main():
    n = 30
    a = [[2.0 if i == j else 0.1 for j in 0..n] for i in 0..n]
    b = [1.0 for _ in 0..n]
    print(solve(a, b))
"#;
    let slim = run_project_result("main.aoc", big_solve, "{}", "", 2_500, Some("core"));
    assert!(!slim.ok);
    assert!(
        slim.runtime_error
            .as_deref()
            .is_some_and(|e| e.contains("превышен лимит шагов")),
        "expected step limit on solve, got: {:?} {:?}",
        slim.diagnostics,
        slim.runtime_error
    );

    let big_clique = r#"import std::aoc::*

fn main():
    adj = {i: [j for j in 0..25 if j != i] for i in 0..25}
    print(len(max_clique(adj)))
"#;
    let clim = run_project_result("main.aoc", big_clique, "{}", "", 500, Some("core"));
    assert!(!clim.ok);
    assert!(
        clim.runtime_error
            .as_deref()
            .is_some_and(|e| e.contains("превышен лимит шагов")),
        "expected step limit on max_clique, got: {:?}",
        clim.runtime_error
    );
}

#[test]
fn m5_140_recursive_closure_forking_all_paths() {
    let code = r#"enum BoxFn<F>:
    Wrap(F)

common:
    g = 0
    inc = x => do { g += x; g }
    get_inc = () => inc

part1:
    // 1. rotate with nested lists & closures
    xs = [[inc], [inc]]
    r1 = xs.rotate(1)
    r2 = xs.rotate(0)
    print(r1[0][0](1), r1[0][0](2), r2[0][0](10))

    // 2. for loop & comprehension bindings
    fns = [inc, inc]
    for f in fns:
        print(f(3))
    comp = [f for f in fns]
    print(comp[0](4), comp[1](5))

    // 3. capture_stored_lambda (captured_common)
    mk1 = get_inc()
    mk2 = get_inc()
    print(mk1(6), mk2(7))

    // 4. Ok / Err / Enum / match
    ok_res = Err(0) if false else Ok(inc)
    match ok_res:
        Ok(f1) => print(f1(8), inc(9))
        Err(_) => pass
    boxed = BoxFn::Wrap(inc)
    match boxed:
        BoxFn::Wrap(bf) => print(bf(11), inc(12))
"#;
    let res = run_program_result("m5_140", code, "", 500_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "1 3 10\n3\n3\n4 5\n6 7\n8 9\n20 21\n"
    );
}

#[derive(Default)]
struct MockSheetsAndCheckpointHost {
    checkpoints: AtomicUsize,
    cells: Mutex<HashMap<String, String>>,
}

impl HostModule for MockSheetsAndCheckpointHost {
    fn checkpoint(&self) {
        self.checkpoints.fetch_add(1, Ordering::Relaxed);
    }

    fn module_file(&self) -> &str {
        "sheets.aoc"
    }

    fn call(&self, _name: &str, _args: &[HostValue]) -> Result<HostValue, String> {
        Err("unexpected untyped host call".into())
    }

    fn call_in(&self, module: usize, name: &str, args: &[HostValue]) -> Result<HostValue, String> {
        let addr_of = |v: &HostValue| -> Result<String, String> {
            let HostValue::Struct(s) = v else {
                return Err("expected struct handle".into());
            };
            s.fields
                .iter()
                .find(|(k, _)| k == "token")
                .and_then(|(_, v)| match v {
                    HostValue::Str(st) => Some((**st).clone()),
                    _ => None,
                })
                .ok_or_else(|| "missing token".to_string())
        };
        let make_range = |tok: String| {
            HostValue::struct_val(
                module,
                "Range",
                vec![
                    ("token".into(), HostValue::str(tok)),
                    ("value".into(), HostValue::str("")),
                    ("formula".into(), HostValue::str("")),
                    (
                        "font".into(),
                        HostValue::struct_val(
                            module,
                            "Font",
                            vec![
                                ("token".into(), HostValue::str("")),
                                ("bold".into(), HostValue::Bool(false)),
                                ("italic".into(), HostValue::Bool(false)),
                                ("color".into(), HostValue::str("")),
                            ],
                        ),
                    ),
                    ("fill".into(), HostValue::str("")),
                    ("border".into(), HostValue::Bool(false)),
                    ("number_format".into(), HostValue::str("")),
                    ("align".into(), HostValue::str("")),
                    ("address".into(), HostValue::str("A1")),
                    ("row".into(), HostValue::Int(1)),
                    ("column".into(), HostValue::Int(1)),
                    ("rows".into(), HostValue::Int(1)),
                    ("columns".into(), HostValue::Int(1)),
                ],
            )
        };
        match name {
            "active_workbook" => Ok(HostValue::struct_val(
                module,
                "Workbook",
                vec![
                    ("token".into(), HostValue::str("wb")),
                    ("name".into(), HostValue::str("Book1")),
                    ("sheet_count".into(), HostValue::Int(1)),
                ],
            )),
            "active_sheet" => Ok(HostValue::struct_val(
                module,
                "Worksheet",
                vec![
                    ("token".into(), HostValue::str("ws1")),
                    ("name".into(), HostValue::str("Sheet1")),
                    ("table_count".into(), HostValue::Int(0)),
                ],
            )),
            "range" => {
                let HostValue::Str(addr) = &args[1] else {
                    return Err("expected range addr".into());
                };
                Ok(make_range((**addr).clone()))
            }
            "get:value" => {
                let tok = addr_of(&args[0])?;
                let val = self
                    .cells
                    .lock()
                    .unwrap()
                    .get(&tok)
                    .cloned()
                    .unwrap_or_default();
                Ok(HostValue::str(val))
            }
            "set:value" => {
                let tok = addr_of(&args[0])?;
                let HostValue::Str(val) = &args[1] else {
                    return Err("expected string value".into());
                };
                self.cells.lock().unwrap().insert(tok, (**val).clone());
                Ok(HostValue::Int(1))
            }
            other => Err(format!("unexpected host op: {other}")),
        }
    }
}

#[test]
fn m5_141_147_host_property_aug_assign_and_all_checkpoints() {
    let host = MockSheetsAndCheckpointHost::default();
    let code = r#"import ./sheets as sh
import std::aoc::*

fn main():
    wb = sh::active_workbook()
    ws = wb.active_sheet()
    r = ws.range("A1")
    r.value = "hi"
    r.value += "!"
    rs = [ws.range("B1")]
    rs[0].value = "one"
    rs[0].value += "-two"
    ws.range("C1").value = "c"
    ws.range("C1").value += "1"
    print(r.value, rs[0].value, ws.range("C1").value)

    _p = permutations([1, 2, 3], 2)
    _c = combinations([1, 2, 3], 2)
    _cr = comb_rep([1, 2, 3], 2)
    _ch = choices([1, 2], 2)
    _sub = subsets([1, 2])
    _div = divisors(12)
    _topo = toposort([1, 2], {1: [2]})
    _mc = max_clique({1: [2], 2: [1]})
    _plen = [1, 2, 1, 2].period_len()
    _per = [1, 2, 1, 2].period()
    _sol = solve([[2.0, 1.0], [1.0, 3.0]], [5.0, 10.0])
    _ex = extrapolate([1.0, 4.0, 9.0], 3.0)
"#;
    let res = run_project_with_host(
        "main.aoc",
        code,
        "{}",
        "",
        None,
        u32::MAX,
        Some("core"),
        Some(&host),
    );
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "hi! one-two c1\n");
    assert!(
        host.checkpoints.load(Ordering::Relaxed) >= 12,
        "expected >= 12 checkpoint calls across all inline callbacks"
    );

    for snippet in [
        "import std::aoc::*\nfn main():\n    _x = permutations([1, 2], 2)\n",
        "import std::aoc::*\nfn main():\n    _x = combinations([1, 2], 2)\n",
        "import std::aoc::*\nfn main():\n    _x = comb_rep([1, 2], 2)\n",
        "import std::aoc::*\nfn main():\n    _x = choices([1, 2], 2)\n",
        "import std::aoc::*\nfn main():\n    _x = subsets([1, 2])\n",
        "import std::aoc::*\nfn main():\n    _x = divisors(6)\n",
        "import std::aoc::*\nfn main():\n    _x = toposort([1], {1: []})\n",
        "import std::aoc::*\nfn main():\n    _x = max_clique({1: [2], 2: [1]})\n",
        "import std::aoc::*\nfn main():\n    _x = [1, 2, 1, 2].period_len()\n",
        "import std::aoc::*\nfn main():\n    _x = [1, 2, 1, 2].period()\n",
        "import std::aoc::*\nfn main():\n    _x = solve([[1.0]], [2.0])\n",
        "import std::aoc::*\nfn main():\n    _x = extrapolate([1.0, 2.0], 2.0)\n",
    ] {
        let h = MockSheetsAndCheckpointHost::default();
        let r = run_project_with_host(
            "main.aoc",
            snippet,
            "{}",
            "",
            None,
            u32::MAX,
            Some("core"),
            Some(&h),
        );
        assert!(r.ok, "{snippet}: {:?} {:?}", r.diagnostics, r.runtime_error);
        assert!(
            h.checkpoints.load(Ordering::Relaxed) > 0,
            "checkpoint() was not called for: {snippet}"
        );
    }
}

#[test]
fn m5_142_partial_cmp_nan_and_neg_zero_for_all_aggregates_shallow_and_deep() {
    let code = r#"struct BoxF:
    x: float

enum EBox:
    Val(float)

struct DeepNode:
    v: float
    next: List<DeepNode>

fn main():
    zero: f32 = 0.0 as f32
    nan: float = (zero / zero) as float
    nz = -0.0
    pz = 0.0

    // Shallow Struct / Enum / Result / Dict / Set
    s_nan = BoxF { x: nan }
    print(s_nan < s_nan, s_nan <= s_nan, BoxF { x: nz } <= BoxF { x: pz }, BoxF { x: nz } < BoxF { x: pz })

    e_nan = EBox::Val(nan)
    print(e_nan < e_nan, e_nan <= e_nan, EBox::Val(nz) <= EBox::Val(pz))

    r_nan: Result<float, int> = Ok(nan)
    r_ok: Result<float, int> = Ok(nz)
    r_ok2: Result<float, int> = Ok(pz)
    print(r_nan < r_nan, r_nan <= r_nan, r_ok <= r_ok2, r_ok < r_ok2)

    d_nan = {1: nan}
    d_nz = {1: nz}
    d_pz = {1: pz}
    print(d_nan < d_nan, d_nan <= d_nan, d_nz <= d_pz, d_nz < d_pz)

    s_a = {1, 2}
    s_b = {2, 1}
    print(s_a == s_b)

    // Deep (> CMP_FAST_DEPTH = 64) triggering aoc_partial_cmp_iter
    mut_a = DeepNode { v: nan, next: [] }
    for _ in 0..80:
        mut_a = DeepNode { v: 1.0, next: [mut_a] }
    print(mut_a < mut_a, mut_a <= mut_a)
"#;
    let res = run_core(code, None);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(
        res.part1.unwrap().output,
        "false false true false\nfalse false true\nfalse false true false\nfalse false true false\ntrue\nfalse false\n"
    );
}

#[test]
fn m5_143_watcher_root_captured_locals_and_common_isolation() {
    let code = r#"common:
    c_xs = [10, 20, 30]
    make_reader = () => () => do {
        out = []
        for v in c_xs:
            out.append(v)
        out
    }

part1:
    // 1. Captured local reassigned mid-loop inside stored lambda
    mut_xs = [1, 2, 3]
    run_local = () => do {
        acc = []
        for x in mut_xs:
            acc.append(x)
            mut_xs = [99]
        acc
    }
    print(run_local())

    // 2. Captured common stays isolated from common mutation during loop
    reader = make_reader()
    c_xs = [999]
    print(reader())
"#;
    let res = run_program_result("m5_143", code, "", 100_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "[1, 2, 3]\n[10, 20, 30]\n");
}

#[test]
fn m5_146_prune_when_before_ffi_check_in_all_wasm_pipelines() {
    let dead_os = if cfg!(target_os = "linux") {
        "windows"
    } else {
        "linux"
    };
    let core_src = format!(
        "when target(os = \"{dead_os}\"):\n    import rust::std::fs\nfn main():\n    print(42)\n"
    );
    // 1. Project pipeline (`lint_project_result` + `run_project_result`)
    let lp = lint_project_result("main.aoc", &core_src, "{}", Some("core"));
    assert!(lp.ok, "{:?}", lp.diagnostics);
    let rp = run_project_result("main.aoc", &core_src, "{}", "", 100_000, Some("core"));
    assert!(rp.ok, "{:?} {:?}", rp.diagnostics, rp.runtime_error);
    assert_eq!(rp.part1.unwrap().output, "42\n");

    // 2. Single-file pipeline Core fallback (`lint_program_result` clears E_WASM_NATIVE_FFI)
    let ls = lint_program_result("single_core", &core_src);
    assert!(
        !ls.diagnostics
            .iter()
            .any(|d| d.message.contains("E_WASM_NATIVE_FFI")),
        "dead `when` branch leaked FFI error in single-file Core fallback: {:?}",
        ls.diagnostics
    );

    // 3. Project with local module containing dead `when` + live `when`
    let mod_src = format!(
        "when target(os = \"{dead_os}\"):\n    import c::posix\nelse:\n    pub fn val() -> int:\n        return 7\n"
    );
    let main_src = "import ./m as m\nfn main():\n    print(m::val())\n";
    let files = serde_json::json!({ "m.aoc": mod_src }).to_string();
    let rmod = run_project_result("main.aoc", main_src, &files, "", 100_000, Some("core"));
    assert!(rmod.ok, "{:?} {:?}", rmod.diagnostics, rmod.runtime_error);
    assert_eq!(rmod.part1.unwrap().output, "7\n");
}

#[test]
fn m5_196_197_198_199_geom_parse_abs_forbid_panics() {
    let geom_code = r#"import std::aoc::*

fn main():
    l2 = Line((0, 0), (2, 2))
    l3 = Line((0, 0, 0), (2, 2, 2))
    print(l2.contains((1, 1), border=false), l3.contains((1, 1, 1), border=false))
    la = Line((-0.0, 0.0), (1.0, 1.0))
    lb = Line((0.0, 0.0), (1.0, 1.0))
    print(la == lb)
"#;
    let gres = run_core(geom_code, None);
    assert!(gres.ok, "{:?} {:?}", gres.diagnostics, gres.runtime_error);
    assert_eq!(gres.part1.unwrap().output, "true true\ntrue\n");

    for bad in [
        "fn main():\n    print(i64(\" 42\"))\n",
        "fn main():\n    print(u8(\"42 \"))\n",
        "fn main():\n    print(i32(\" 42 \"))\n",
        "fn main():\n    print(f64(\"\\t1.5\"))\n",
    ] {
        let pr = run_core(bad, None);
        assert!(
            !pr.ok && pr.runtime_error.is_some(),
            "expected whitespace parse error for: {bad}; got diag={:?} err={:?}",
            pr.diagnostics,
            pr.runtime_error
        );
    }

    let abs_code = r#"fn main():
    m64: i64 = -9223372036854775807 - 1
    m8: i8 = -128
    print(abs(m64), abs(m8))
"#;
    let files_forbid = serde_json::json!({
        "aoclang.toml": "[codegen]\nforbid_implicit_panics = true\n"
    })
    .to_string();
    let ok_abs = run_project_result(
        "main.aoc",
        abs_code,
        &files_forbid,
        "",
        100_000,
        Some("core"),
    );
    assert!(
        ok_abs.ok,
        "{:?} {:?}",
        ok_abs.diagnostics, ok_abs.runtime_error
    );
    assert_eq!(ok_abs.part1.unwrap().output, format!("{} -128\n", i64::MIN));

    let err_abs = run_core(abs_code, None);
    assert!(!err_abs.ok && err_abs.runtime_error.is_some());
}

#[test]
fn m5_25_42_43_110_115_186_s9_cross_milestone_parity() {
    let bytes_code = r#"fn main():
    raw = Bytes::new()
    raw.push(255 as u8)
    raw.push(65 as u8)
    raw.push(66 as u8)
    raw.push(67 as u8)
    big_u: usize = 4294967295
    print(raw.to_str(), raw.decode())
    print(raw.get(big_u), raw.get(-1), raw.get(1))
    print(raw.split_at_checked(big_u), raw.split_at_checked(-1))
    idxs: List<usize> = []
    for (i, b) in raw:
        idxs.append(i)
    print(idxs, raw[1])

    arr: [u8; 3] = [65 as u8, 66 as u8, 67 as u8]
    print(arr.len(), arr.is_empty(), arr.get(2 as usize), arr.get(9 as usize))
    arr_idxs: List<usize> = []
    for (i, v) in arr:
        arr_idxs.append(i)
    print(arr_idxs)
    sl: &[u8] = raw.as_slice()
    print(sl.len(), sl.is_empty(), sl.get(1 as usize), sl.split_at_checked(2 as usize) != null)
"#;
    let bres = run_core(bytes_code, None);
    assert!(bres.ok, "{:?} {:?}", bres.diagnostics, bres.runtime_error);
    assert_eq!(
        bres.part1.unwrap().output,
        "\u{FFFD}ABC \u{FFFD}ABC\nnull null 65\nnull null\n[0, 1, 2, 3] 65\n3 false 67 null\n[0, 1, 2]\n4 false 65 true\n"
    );

    let parity_misc = r#"fn main():
    m: i64 = -9223372036854775807 - 1
    print(m.rem_trunc(-1), (-128 as i8).rem_trunc(-1 as i8))
    print({1, 2} == {2, 1}, {1} == {2})
"#;
    let pm = run_core(parity_misc, None);
    assert!(pm.ok, "{:?} {:?}", pm.diagnostics, pm.runtime_error);
    assert_eq!(pm.part1.unwrap().output, "0 0\ntrue false\n");

    // S9-1: reserving `it` on LHS rejects cleanly in parser
    let s9_it = run_core("fn main():\n    it: i64 = 42\n    print(it)\n", None);
    assert!(!s9_it.ok && s9_it.diagnostics.iter().any(|d| d.message.contains("«it»")));

    let geom_parity = r#"import std::aoc::*

fn main():
    bx = Box((0, 0), (10, 10))
    s = Segment((0.0, 5.0), (10.0, 5.0))
    print(len(s.intersect(bx)), intersects(s, bx, border=true))
    print(dot((1, 2), (3, 4)))
"#;
    let gp = run_core(geom_parity, None);
    assert!(gp.ok, "{:?} {:?}", gp.diagnostics, gp.runtime_error);
    assert_eq!(gp.part1.unwrap().output, "2 true\n11\n");

    let dot_ovf = run_core(
        "import std::aoc::*\nfn main():\n    m = -9223372036854775807 - 1\n    print(dot((m, m), (m, m)))\n",
        None,
    );
    assert!(!dot_ovf.ok && dot_ovf.runtime_error.is_some());

    let geom_big = r#"import std::aoc::*

fn main():
    big = 1000000000.0
    l1 = Line((big, 0.0), (big + 10.0, 10.0))
    l2 = Line((big + 10.0, 0.0), (big, 10.0))
    pt = intersect(l1, l2)
    print(pt != null)
    c1 = Circle((big, 0.0), 5.0)
    c2 = Circle((big + 8.0, 0.0), 5.0)
    cc = c1.intersect(c2)
    print(len(cc))
    seg_tan = Segment((big - 5.0, 5.0), (big + 5.0, 5.0))
    lc = seg_tan.intersect(c1)
    print(len(lc))
    rect = Box((0, 0), (10, 10))
    diag = Line((0.0, 0.0), (10.0, 10.0))
    print(len(diag.intersect(rect, border=false)))
    print(len(c1.tangents_from((big + 5.0, 0.0))))
"#;
    let gb = run_core(geom_big, None);
    assert!(gb.ok, "{:?} {:?}", gb.diagnostics, gb.runtime_error);
    assert_eq!(gb.part1.unwrap().output, "true\n2\n1\n2\n1\n");
}

#[test]
fn m5_part_filter_run_project_works_with_options() {
    let code = r#"part1:
    print(1)
part2:
    print(2)
"#;
    let res = run_project_part_result("p", code, "{}", "", Some(2), 100_000, None);
    assert!(res.ok);
    assert!(res.part1.is_none());
    assert_eq!(res.part2.unwrap().output, "2\n");
}

#[test]
fn m5_01_let_shadowing_across_blocks_preserves_outer_bindings() {
    let repro_a = r#"fn maybe(b: bool) -> int?:
    if b:
        return 1
    return null

fn main():
    x = maybe(true)
    if x != null:
        if true:
            let x: int? = null
            _ = x
        print(x + 1)
"#;
    let res_a = run_core(repro_a, None);
    assert!(
        res_a.ok,
        "{:?} {:?}",
        res_a.diagnostics, res_a.runtime_error
    );
    assert_eq!(res_a.part1.unwrap().output, "2\n");

    let blocks_code = r#"fn main():
    x = 10
    if true:
        let x = 99
        x += 1
        print(x)
    else:
        let x = 88
    print(x)

    if false:
        pass
    else:
        let x = 77
        print(x)
    print(x)

    i = 0
    while i < 2:
        let x = 20 + i
        i += 1
        print(x)
    print(x)

    for k in 0..2:
        let x = 30 + k
        print(x)
    print(x)

    match x:
        10 =>
            let x = 40
            x = 41
            print(x)
        _ => pass
    print(x)

    d = do {
        let x = 50
        x
    }
    print(d, x)

    if true:
        y = 123
    else:
        y = 456
    print(y)
"#;
    let res_b = run_core(blocks_code, None);
    assert!(
        res_b.ok,
        "{:?} {:?}",
        res_b.diagnostics, res_b.runtime_error
    );
    assert_eq!(
        res_b.part1.unwrap().output,
        "100\n10\n77\n10\n20\n21\n10\n30\n31\n10\n41\n10\n50 10\n123\n"
    );
}

#[test]
fn m5_27_stored_lambda_common_fn_and_var_parity() {
    let direct_code = r#"common:
    x = 10
    fn inc():
        x += 1

part1:
    f = () => do { inc(); x += 5; x }
    print(f(), x)
"#;
    let res_direct = run_program_result("p", direct_code, "", 500_000);
    assert!(
        res_direct.ok,
        "{:?} {:?}",
        res_direct.diagnostics, res_direct.runtime_error
    );
    assert_eq!(res_direct.part1.unwrap().output, "16 10\n");

    let nested_code = r#"common:
    x = 10
    fn inc():
        x += 1

part1:
    y = 100
    mk = () => do {
        () => do { inc(); x += 5; x + y }
    }
    y = 999
    g = mk()
    print(g(), g(), x)
"#;
    let res_nested = run_program_result("p", nested_code, "", 500_000);
    assert!(
        res_nested.ok,
        "{:?} {:?}",
        res_nested.diagnostics, res_nested.runtime_error
    );
    assert_eq!(res_nested.part1.unwrap().output, "116 122 10\n");

    let part_reassign_code = r#"common:
    x = 10
    fn inc():
        x += 1

part1:
    x = 50
    f = () => do { inc(); x += 5; x }
    print(f(), x)
"#;
    let res_part_reassign = run_program_result("p", part_reassign_code, "", 500_000);
    assert!(
        res_part_reassign.ok,
        "{:?} {:?}",
        res_part_reassign.diagnostics, res_part_reassign.runtime_error
    );
    assert_eq!(res_part_reassign.part1.unwrap().output, "56 50\n");

    let shadow_local_code = r#"common:
    x = 10
    fn inc():
        x += 1

part1:
    fn make_shadow(x: int):
        return () => do { inc(); x += 5; x }
    f = make_shadow(50)
    print(f(), x)
"#;
    let res_shadow = run_program_result("p", shadow_local_code, "", 500_000);
    assert!(
        res_shadow.ok,
        "{:?} {:?}",
        res_shadow.diagnostics, res_shadow.runtime_error
    );
    assert_eq!(res_shadow.part1.unwrap().output, "55 10\n");
}

#[test]
fn m5_104_wrapping_sized_pow_rejects_exponent_above_u32_max() {
    for src in [
        "fn main():\n    a: u64 = 2\n    b: u64 = 4294967296\n    print(a ** b)\n",
        "fn main():\n    a: i128 = 2\n    b: i128 = 4294967296\n    print(a ** b)\n",
    ] {
        for policy in ["wrapping", "saturating", "checked"] {
            let res = run_core(src, Some(policy));
            assert!(
                !res.ok
                    && res
                        .runtime_error
                        .as_deref()
                        .is_some_and(|e| e.contains("переполнение при возведении в степень")),
                "expected pow exponent overflow error for policy={policy}: diag={:?} err={:?}",
                res.diagnostics,
                res.runtime_error
            );
        }
    }

    let ok_wrap = run_core(
        "fn main():\n    a: u64 = 2\n    b: u64 = 64\n    c: i8 = 2\n    d: i8 = 7\n    print(a ** b, c ** d)\n",
        Some("wrapping"),
    );
    assert!(
        ok_wrap.ok,
        "{:?} {:?}",
        ok_wrap.diagnostics, ok_wrap.runtime_error
    );
    assert_eq!(ok_wrap.part1.unwrap().output, "0 -128\n");
}
