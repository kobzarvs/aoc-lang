use std::collections::BTreeMap;
use std::path::PathBuf;

use aoclang_core::infer::{self, Analysis, ParamMode, Scope};
use aoclang_core::lexer::lex_with_profile;
use aoclang_core::module_graph::{load_module_graph_with_options, load_module_graph_with_overlay};
use aoclang_core::parser::parse_with_profile;
use aoclang_core::{CompileOptions, CompileProfile, compile_with_options};

fn analyze_profile(source: &str, profile: CompileProfile) -> Result<Analysis, Vec<String>> {
    let opts = CompileOptions::for_profile(profile);
    let tokens = lex_with_profile(source, opts.profile).map_err(|e| vec![e.message])?;
    let mut program = parse_with_profile(&tokens, opts.profile).map_err(|e| vec![e.message])?;
    let graph = load_module_graph_with_options(&mut program, &opts, None)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    infer::analyze_with_options(&program, &opts, &graph)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())
}

fn analyze_aoc(source: &str) -> Result<Analysis, Vec<String>> {
    analyze_profile(source, CompileProfile::Aoc)
}

fn analyze_core(source: &str) -> Result<Analysis, Vec<String>> {
    analyze_profile(source, CompileProfile::Core)
}

fn compile_aoc(source: &str) -> Result<String, Vec<String>> {
    compile_with_options(
        "day01",
        source,
        &CompileOptions::for_profile(CompileProfile::Aoc),
    )
    .map(|a| a.rust_code)
    .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())
}

fn analyze_overlay(
    entry_src: &str,
    deps: &[(&str, &str)],
    profile: CompileProfile,
) -> Result<Analysis, Vec<String>> {
    let opts = CompileOptions::for_profile(profile);
    let base = PathBuf::from("/virtual/m1a2");
    let entry_path = base.join("main.aoc");
    let mut overlay = BTreeMap::new();
    overlay.insert(entry_path.clone(), entry_src.to_string());
    for (rel, content) in deps {
        overlay.insert(base.join(rel), (*content).to_string());
    }
    let tokens = lex_with_profile(entry_src, opts.profile).map_err(|e| vec![e.message])?;
    let mut program = parse_with_profile(&tokens, opts.profile).map_err(|e| vec![e.message])?;
    let graph = load_module_graph_with_overlay(&mut program, &opts, Some(&entry_path), &mut |p| {
        overlay.get(p).cloned()
    })
    .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    infer::analyze_with_options(&program, &opts, &graph)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())
}

#[test]
fn m1a2_p0_01_let_shadow_flowstate_restores_across_if_loop_match_and_do() {
    // 1) `if false: let x = 1 else: let x = 2; print(x)` must NOT leak `defined("x")`
    let leak_src = "\
fn main():
    if false:
        let x = 1
    else:
        let x = 2
    print(x)
";
    let errs =
        analyze_core(leak_src).expect_err("outer print(x) must fail when x only in let arms");
    assert!(
        errs.iter()
            .any(|m| m.contains("неизвестное имя «x»") || m.contains("снаружи оно не видно")),
        "expected unknown/out-of-scope x, got {errs:?}"
    );

    // 2) Outer `x: int? = null` shadowed by `let x: int = 1` in `if`/`else` and `match`
    //    must stay nullable after branches (including `break`/`continue` in loops).
    let loop_break_src = "\
fn maybe(flag: bool) -> int?:
    if flag:
        return 1
    return null

fn main():
    x: int? = maybe(false)
    for i in 0..2:
        if i == 0:
            let x: int = 10
            print(x + 1)
            break
    print(x + 1)
";
    let errs2 = analyze_core(loop_break_src)
        .expect_err("outer nullable x must NOT become nonnull after let + break");
    assert!(
        errs2.iter().any(|m| m.contains("может оказаться null")),
        "expected nullable error after loop let+break, got {errs2:?}"
    );

    let match_src = "\
fn maybe(flag: bool) -> int?:
    if flag:
        return 1
    return null

fn main():
    x: int? = maybe(false)
    match 1:
        1 =>
            let x: int = 5
            print(x + 1)
        _ =>
            let x: int = 6
            print(x + 1)
    print(x + 1)
";
    let errs3 = analyze_core(match_src)
        .expect_err("outer nullable x must NOT become nonnull after match let arms");
    assert!(
        errs3.iter().any(|m| m.contains("может оказаться null")),
        "expected nullable error after match let arms, got {errs3:?}"
    );

    // 3) `do { let x: int? = null; 0 }` when outer `x` is proven non-null must succeed.
    let do_src = "\
fn maybe(flag: bool) -> int?:
    if flag:
        return 1
    return null

fn main():
    x = maybe(true)
    if x != null:
        y = do {
            let x: int? = null
            0
        }
        print(x + y)
";
    analyze_core(do_src)
        .expect("shadowed let x = null inside do block must not taint outer nonnull x");
}

#[test]
fn m1a2_p0_02_for_slice_or_array_shadows_and_preserves_opt_elements() {
    // 1) Opt<T> element in array must still require null check
    let opt_elem_src = "\
pub fn f(xs: [int?; 2]):
    for x in xs:
        print(x + 1)
";
    let errs = analyze_core(opt_elem_src)
        .expect_err("for x in [int?; 2] must require null check before x + 1");
    assert!(
        errs.iter().any(|m| m.contains("может оказаться null")),
        "expected null check error, got {errs:?}"
    );

    // 2) Loop variable over array/slice shadows outer binding without mutating outer type
    let shadow_src = "\
pub fn f(xs: [int; 2]) -> str:
    x = \"hello\"
    for x in xs:
        y = x + 1
    return x + \"!\"
";
    analyze_core(shadow_src).expect("for x in [int; 2] must shadow outer string x cleanly");

    // 3) Outer nullable x proven nonnull before `for x in nullable_slice` stays nonnull after loop
    let outer_nonnull_src = "\
pub fn f(xs: &[int?], opt: int?) -> int:
    x = opt
    if x != null:
        for x in xs:
            if x != null:
                print(x)
        return x + 1
    return 0
";
    analyze_core(outer_nonnull_src)
        .expect("outer nonnull x must be restored after for_slice_or_array");
}

#[test]
fn m1a2_p0_25_bytes_cstr_and_result_methods_and_indexing() {
    let bytes_src = "\
use rust::core::ffi::CStr
use rust::core::str::Utf8Error

pub fn use_bytes(mut b: Bytes, i: usize, c: CStr) -> Result<&str, Utf8Error>:
    n: usize = b.len()
    empty: bool = b.is_empty()
    b.push(65)
    b.append(66)
    first_byte: u8 = b[0]
    b[0] = first_byte
    sum: u8 = 0
    for ch in b:
        sum += ch
    sl: &[u8] = b.as_slice()
    ab: &[u8] = b.as_bytes()
    g: u8? = b.get(i)
    parts = b.split_at_checked(i)
    lst: List<u8> = b.to_list()
    s1: str = b.to_str()
    s2: str = b.decode()
    b.clear()
    r1: Result<&str, Utf8Error> = c.to_str()
    ok_flag: bool = r1.is_ok()
    err_flag: bool = r1.is_err()
    msg = r1.expect(\"valid utf8\")
    alt = r1.unwrap_or(msg)
    opt_ok: &str? = r1.ok()
    opt_err: Utf8Error? = r1.err()
    if ok_flag and not empty and n > 0 and sl.len() == ab.len() and not err_flag and g != null and parts != null and opt_ok != null and opt_err == null and len(lst) >= 0:
        print(s1, s2, msg, alt, sum)
    return c.to_str()
";
    analyze_core(bytes_src).expect("all Bytes, CStr.to_str, and Result methods should type-check");

    // Wrong write element type on Bytes (str into Bytes[0]) must fail
    let bad_write = "\
part1:
    b = Bytes::new()
    b[0] = \"x\"
";
    assert!(
        analyze_aoc(bad_write).is_err(),
        "writing str into Bytes[0] must fail"
    );
}

#[test]
fn m1a2_p0_26_reject_mutating_immutable_slice() {
    let index_write = "\
pub fn f(s: &[int]):
    s[0] = 1
";
    let errs = analyze_core(index_write).expect_err("writing into &[int] must fail");
    assert!(
        errs.iter().any(|m| m.contains("неизменяемый")
            || m.contains("нельзя изменять")
            || m.contains("срез")),
        "expected immutable slice error, got {errs:?}"
    );

    let index_elem_mut = "\
pub fn f(s: &[List<int>]):
    s[0].append(1)
";
    assert!(
        analyze_core(index_elem_mut).is_err(),
        "mutating inner container through &[List<int>] element must fail"
    );
}

#[test]
fn m1a2_p1_09_aoc_profile_analyzes_root_impl_param_modes() {
    let src = "\
struct Box:
    v: int

impl Box:
    fn bump(self):
        self.v += 1

part1:
    b = Box { v: 1 }
    b.bump()
    print(b.v)
";
    let analysis = analyze_aoc(src).expect("AoC impl self.v += 1 should analyze");
    let modes = analysis
        .param_modes
        .iter()
        .find(|((_, name), _)| name.ends_with("_bump"))
        .map(|(_, m)| m)
        .expect("impl bump param_modes should exist in AoC profile");
    assert_eq!(modes.first().copied(), Some(ParamMode::Mutate));
}

#[test]
fn m1a2_p1_10_generic_impl_associated_fn_and_nested_wrapper_params() {
    let src = "\
struct Pair<A, B>:
    first: A
    second: B

struct Wrap<U>:
    inner: U

impl <T> Wrap<Pair<T, int>>:
    fn new(a: T, b: T) -> Wrap<Pair<T, int>>:
        return Wrap { inner: Pair { first: a, second: 1 } }

    fn first_or(self, fallback: T) -> T:
        return fallback

fn main():
    w = Wrap::new(10, 20)
    print(w.first_or(30))
";
    analyze_core(src)
        .expect("generic impl associated new() and nested wrapper method should infer");
}

#[test]
fn m1a2_p1_11_opt_coercion_preserves_non_optional_source_variable() {
    let src = "\
struct Holder:
    opt_val: int?

enum Choice:
    SomeVal { v: int? }

fn ret_opt(v: int) -> int?:
    return v

fn main():
    y = 1
    x: int? = y
    z: int? = ret_opt(y)
    h = Holder { opt_val: y }
    c = Choice::SomeVal { v: y }
    arr: [int?; 1] = [0]
    arr[0] = y
    h.opt_val = y
    res: Result<int, str> = Ok(1)
    u: int = res.unwrap_or(y)
    print(y + 1, x, z, h, c, arr, u)
";
    analyze_core(src)
        .expect("assigning/returning/storing non-optional y into int? must NOT make y optional");
}

#[test]
fn m1a2_p1_12_shadowed_assignments_do_not_force_param_mode_value() {
    let aoc_src = "\
common:
    fn push_it(xs):
        f = (xs) => do {
            xs = [9]
            xs[0]
        }
        for xs in [[4]]:
            print(xs)
        xs.append(f([1]))

part1:
    a = [1]
    push_it(a)
    print(a)
";
    let analysis = analyze_aoc(aoc_src).expect("shadowed parameter reassignments should compile");
    let modes = &analysis.param_modes[&(Scope::Common, "push_it".to_string())];
    assert_eq!(
        modes[0],
        ParamMode::Mutate,
        "xs must remain ParamMode::Mutate when only shadowed lambda/for bind xs, got {modes:?}"
    );

    let core_src = "\
fn push_it(xs: List<int>):
    f = (xs) => do {
        xs = [9]
        xs[0]
    }
    if true:
        let xs = [2, 3]
        print(xs)
    for xs in [[4]]:
        print(xs)
    xs.append(f([1]))

fn main():
    a = [1]
    push_it(a)
    print(a)
";
    let analysis_core =
        analyze_core(core_src).expect("core shadowed let/lambda/for should compile");
    let modes_core = analysis_core
        .param_modes
        .iter()
        .find(|((_, n), _)| n == "push_it")
        .map(|(_, m)| m)
        .expect("push_it param_modes in Core");
    assert_eq!(
        modes_core[0],
        ParamMode::Mutate,
        "xs must remain ParamMode::Mutate when shadowed by `let xs`, got {modes_core:?}"
    );

    // Nested `let xs` inside `do { ... }` followed by `if true: xs: List<int> = [2]`
    // must inherit `let_bound` into nested blocks and NOT force ParamMode::Value,
    // and outer `let xs` before `do { xs: List<int> = [2]; ... }` must check `#`-names via typed_assign_vars.
    let nested_let_do_src = "\
fn keep_read(xs: List<int>):
    _ = do {
        let xs = [1]
        if true:
            xs: List<int> = [2]
        0
    }
    print(len(xs))

fn keep_mutate(xs: List<int>):
    if true:
        let xs = [1]
        _ = do {
            xs: List<int> = [2]
            0
        }
        print(xs)
    xs.append(3)

fn main():
    a = [10]
    keep_read(a)
    keep_mutate(a)
    print(a)
";
    let nested_analysis =
        analyze_core(nested_let_do_src).expect("nested let + TypedAssign in do should analyze");
    let read_modes = nested_analysis
        .param_modes
        .iter()
        .find(|((_, n), _)| n == "keep_read")
        .map(|(_, m)| m)
        .expect("keep_read param_modes");
    assert_eq!(
        read_modes[0],
        ParamMode::Read,
        "inherited let_bound inside do+if must keep xs as ParamMode::Read, got {read_modes:?}"
    );
    let mut_modes = nested_analysis
        .param_modes
        .iter()
        .find(|((_, n), _)| n == "keep_mutate")
        .map(|(_, m)| m)
        .expect("keep_mutate param_modes");
    assert_eq!(
        mut_modes[0],
        ParamMode::Mutate,
        "#-mangled TypedAssign inside do under outer let must keep xs as ParamMode::Mutate, got {mut_modes:?}"
    );
}

#[test]
fn m1a2_p1_13_generic_value_mode_and_impl_mut_propagation() {
    // 1) Generic param reassigned inside function must stay ParamMode::Value (not reset to Read)
    let gen_src = "\
fn reassign<T>(x: T, y: T) -> T:
    x = y
    return x

fn main():
    print(reassign(1, 2))
";
    let analysis = analyze_core(gen_src).expect("generic reassignment should analyze");
    let gen_modes = analysis
        .param_modes
        .iter()
        .find(|((_, n), _)| n == "reassign")
        .map(|(_, m)| m)
        .expect("reassign param_modes");
    assert_eq!(gen_modes[0], ParamMode::Value);

    // 2) Non-self `mut` parameter in impl method marks argument mutated and propagates ParamMode::Mutate
    let impl_mut_src = "\
struct Acc:
    bias: int

impl Acc:
    fn push_bias(self, mut xs: List<int>):
        pass

fn forward(a: Acc, ys: List<int>):
    a.push_bias(ys)

fn main():
    a = Acc { bias: 1 }
    ys = [1]
    forward(a, ys)
    print(ys)
";
    let analysis2 = analyze_core(impl_mut_src).expect("mut param in impl method should analyze");
    let fwd_modes = analysis2
        .param_modes
        .iter()
        .find(|((_, n), _)| n == "forward")
        .map(|(_, m)| m)
        .expect("forward param_modes");
    assert_eq!(
        fwd_modes[1],
        ParamMode::Mutate,
        "forward must propagate ParamMode::Mutate from impl mut parameter"
    );
}

#[test]
fn m1a2_p1_14_loop_modified_vars_tracks_mutating_impl_methods_and_typed_assign() {
    // A loop that mutates a state/point via an impl method must NOT hoist `in_rect` cache as invariant
    let src = "\
struct State:
    pts: List<(int, int)>

impl State:
    fn move_right(self):
        self.pts.append((len(self.pts), 0))

part1:
    st = State { pts: [(0, 0)] }
    total = 0
    for i in 0..2:
        if in_rect(st.pts, (0, 0), (5, 5)):
            total += 1
        st.move_right()
    print(total)
";
    let code = compile_aoc(src).expect("loop with mutating impl method should compile");
    assert!(
        !code.contains("rect_cache"),
        "mutating impl method on `st` must prevent hoisting `in_rect(st.pts, ...)` out of loop:\n{code}"
    );
    let typed_assign_src = "\
import std::aoc::in_rect

fn main():
    pts = [(0, 0)]
    for i in 0..2:
        let pts: List<(int, int)> = [(i, 0)]
        if in_rect(pts, (0, 0), (5, 5)):
            print(i)
";
    analyze_core(typed_assign_src).expect("typed assign in loop should analyze");
}

#[test]
fn m1a2_p1_15_common_methods_module_constants_and_shadowing_partial() {
    // 15a: ExprKind::Method mutating a `common` variable indirectly propagates `mutated_where`
    let m15a_entry = "\
import ./helper as h

common:
    arr = [1, 2]
    fn touch():
        b = h::Box { v: 3 }
        b.bump(arr)

part1:
    touch()
    print(arr)
";
    let m15a_mod = "\
pub struct Box:
    pub v: int

impl Box:
    pub fn bump(self, mut xs: List<int>):
        xs.append(self.v)
";
    let a15 = analyze_overlay(m15a_entry, &[("helper.aoc", m15a_mod)], CompileProfile::Aoc)
        .expect("15a indirect method mutation on common should analyze");
    let any_mut_arr = a15.mutated_where.values().any(|s| s.contains("arr"));
    assert!(
        any_mut_arr,
        "expected mutated_where to record arr via impl method"
    );

    // 15b: Core/AoC module constants passed to `mut` param or mutated via AugAssign / m::N rejected
    let m15b_core = "\
const XS: List<int> = [1, 2]

fn mutate_it(mut xs: List<int>):
    xs.append(3)

fn main():
    mutate_it(XS)
";
    let err_15b1 =
        analyze_core(m15b_core).expect_err("passing Core module const XS to mut param must fail");
    assert!(
        err_15b1.iter().any(|m| m.contains("констант")),
        "expected constant mutation error, got {err_15b1:?}"
    );

    let m15b_mod = "\
pub const N: int = 1
pub const XS: List<int> = [1, 2]
";
    let m15b_aug = "\
import ./c.{N}

part1:
    y = do {
        N += 1
        N
    }
    print(y)
";
    let err_15b3 = analyze_overlay(m15b_aug, &[("c.aoc", m15b_mod)], CompileProfile::Aoc)
        .expect_err("N += 1 on imported constant in do block must fail");
    assert!(
        err_15b3.iter().any(|m| m.contains("констант")),
        "expected constant error for N += 1, got {err_15b3:?}"
    );

    let m15b_qual_call = "\
import ./c as c

common:
    fn mutate_it(xs):
        xs.append(3)

part1:
    mutate_it(c::XS)
";
    let err_qual = analyze_overlay(m15b_qual_call, &[("c.aoc", m15b_mod)], CompileProfile::Aoc)
        .expect_err("mutate_it(c::XS) must fail");
    assert!(
        err_qual.iter().any(|m| m.contains("констант")),
        "expected constant error for mutate_it(c::XS), got {err_qual:?}"
    );

    let m15b_qual_append = "\
import ./c as c

part1:
    c::XS.append(3)
";
    let err_qual_app = analyze_overlay(
        m15b_qual_append,
        &[("c.aoc", m15b_mod)],
        CompileProfile::Aoc,
    )
    .expect_err("c::XS.append(3) must fail");
    assert!(
        err_qual_app.iter().any(|m| m.contains("констант")),
        "expected constant error for c::XS.append(3), got {err_qual_app:?}"
    );

    // 15b partial rejection: `XS = [9]` on imported constant still creates a shadowing local variable!
    let m15b_shadow = "\
import ./c.{XS}

part1:
    XS = [9]
    y = do {
        XS = [10]
        XS[0]
    }
    print(XS, y)
";
    analyze_overlay(m15b_shadow, &[("c.aoc", m15b_mod)], CompileProfile::Aoc)
        .expect("partial #15: XS = ... local shadowing on imported const must still succeed");

    // 15b partial rejection: direct `XS.append(...)` still rejected
    let m15b_direct_append = "\
import ./c.{XS}

part1:
    XS.append(3)
";
    assert!(
        analyze_overlay(
            m15b_direct_append,
            &[("c.aoc", m15b_mod)],
            CompileProfile::Aoc
        )
        .is_err(),
        "partial #15: direct XS.append must stay rejected"
    );

    // 15c: parameter shadowing `helper` must not cause false common aliasing error
    let m15c = "\
common:
    xs = [1, 2]
    fn helper():
        xs.append(3)
    fn caller(helper, ys):
        helper(ys)

part1:
    caller(a => print(a), xs)
";
    analyze_aoc(m15c)
        .expect("shadowed parameter `helper` must not trigger false common aliasing error");
}

#[test]
fn m1a2_p1_23_pipe_it_shadowing_and_for_scope() {
    // 1) `StmtKind::For` inside a `do` block on RHS of pipe must NOT suppress outer `it`
    let for_in_pipe = "\
part1:
    r = [1, 2, 3] |> do {
        total = 0
        for x in it:
            total += x
        total + it[0]
    }
    print(r)
";
    analyze_aoc(for_in_pipe).expect("StmtKind::For inside pipe do block must not shadow `it`");

    // 2) `S9-1`: `it: int = 1` in TypedAssign stays rejected
    let s9_1 = "\
part1:
    it: int = 1
";
    assert!(
        analyze_aoc(s9_1).is_err(),
        "S9-1: TypedAssign named `it` must stay rejected"
    );
}

#[test]
fn m1a2_p1_24_flat_map_infers_lambda_without_unresolved_false_positive() {
    let src = "\
part1:
    xs = [1, 2, 3]
    ys = xs.flat_map(x => [x, x * 2])
    print(ys)
";
    let code = compile_aoc(src).expect("flat_map with inferred lambda should compile");
    assert!(!code.is_empty());
}

#[test]
fn m1a2_p1_s9_2_set_equality_returns_bool_while_ordering_rejected() {
    let ok_src = "\
part1:
    a = {1, 2}
    b = {2, 1}
    eq: bool = a == b
    ne: bool = a != b
    print(eq, ne)
";
    let code = compile_aoc(ok_src).expect("Set == Set and Set != Set should return bool");
    assert!(!code.is_empty());

    let bad_ord = "\
part1:
    a = {1, 2}
    b = {2, 3}
    print(a < b)
";
    assert!(
        analyze_aoc(bad_ord).is_err(),
        "ordering comparison `<` between sets must be rejected"
    );
}

#[test]
fn m1a2_p2_83_int_lit_exprs_checks_each_literal_mag_not_root() {
    let src = "\
part1:
    a = 1
    b = 999999999999999999999999
    a = b
    print(a)
";
    let errs = analyze_aoc(src).expect_err("overflowing int literal assigned to `a = 1` must fail");
    assert!(
        errs.iter()
            .any(|m| m.contains("целый литерал выходит за пределы")),
        "expected int literal overflow error, got {errs:?}"
    );
}

#[test]
fn m1a2_p2_84_scope_generics_in_typed_assign_and_cast() {
    let src = "\
fn id<T>(x: T) -> T:
    y: T = x
    return y as T

struct Box<T>:
    v: T

impl <T> Box<T>:
    fn dup(self) -> T:
        z: T = self.v
        return z as T

fn main():
    b = Box { v: 42 }
    print(id(7), b.dup())
";
    analyze_core(src)
        .expect("T in TypedAssign and Cast inside generic fn and generic impl must resolve");
}

#[test]
fn m1a2_p2_85_try_expr_on_nonnull_narrowed_opt_variable() {
    let src = "\
common:
    fn f(x: int?) -> int?:
        if x != null:
            return x?
        return null

part1:
    print(f(3))
";
    analyze_aoc(src).expect("x? inside `if x != null` must still treat x as Opt<int> for `?`");
}

#[test]
fn m1a2_p2_86_has_explicit_sig_rejects_unannotated_unused_impl_method() {
    let src = "\
struct S:
    v: int

impl S:
    fn unannotated(self, x):
        return 1

part1:
    s = S { v: 1 }
    print(s.v)
";
    let errs = analyze_aoc(src)
        .expect_err("unused unannotated private impl method with free TVar param must error");
    assert!(
        errs.iter()
            .any(|m| m.contains("не удалось вывести типы аргументов")),
        "expected unresolved argument types error, got {errs:?}"
    );
}

#[test]
fn m1a2_p2_87_shift_defers_free_tvars_for_sized_ints_and_bits() {
    let src = "\
common:
    fn sh(x, n):
        return x << n

    fn sh_bits(b: Bits, n):
        return b >> n

part1:
    a: u32 = 1
    b: u8 = 2
    bt = Bits()
    print(sh(a, b), sh_bits(bt, 1))
";
    analyze_aoc(src).expect("polymorphic shift functions must work with sized ints and Bits");
}

#[test]
fn m1a2_p2_88_typed_assign_non_let_in_inline_callback() {
    // 1) Non-let `xs: List<int> = [v]` inside an inline callback over `xs` mutates the outer container
    //    while `xs` is borrowed by `.map(...)`, so `check_inline_callback_mutations` must reject it.
    let bad_src = "\
fn main():
    xs = [1, 2]
    ys = xs.map(v => do {
        xs: List<int> = [v]
        v
    })
    print(ys)
";
    let errs = analyze_core(bad_src).expect_err(
        "non-let TypedAssign targeting outer container xs inside inline callback must fail",
    );
    assert!(
        errs.iter()
            .any(|m| m.contains("нельзя менять") || m.contains("нельзя")),
        "expected inline callback mutation error, got {errs:?}"
    );

    // 2) With `let xs: List<int> = [v]` (`is_let: true`), it shadows locally and must succeed.
    let ok_src = "\
fn main():
    xs = [1, 2]
    ys = xs.map(v => do {
        let xs: List<int> = [v]
        xs[0]
    })
    print(ys)
";
    analyze_core(ok_src).expect("let-shadowed TypedAssign inside inline callback must succeed");
}

#[test]
fn m1a2_p2_92_partial_bounds_set_dict_fixpoint_cycle_ptr() {
    // 1) Set filter/partition/copy/clone require Clone even when element is Ord
    let ok_src = "\
common:
    fn filter_set<T>(s: Set<T>, pred: fn(T) -> bool) -> Set<T>:
        return s.filter(pred)

part1:
    s = {1, 2, 3}
    s2 = filter_set(s, x => x > 1)
    a, b = s.partition(x => x % 2 == 0)
    d = {1: [10]}
    d2 = {2: [20]}
    d.update(d2)
    fp = fixpoint(0, x => (x + 1 if x < 3 else x))
    cy = cycle(0, x => (x + 1) % 3)
    print(s2, a, b, d, fp, cy)
";
    analyze_aoc(ok_src)
        .expect("Set filter/partition/copy, Dict.update, fixpoint, cycle should pass");

    // 2) Generic Ptr::as_ref / NonNull::as_ref / NonNull::as_mut require Clone bound on inner;
    //    must reject non-Clone (@pinned) instantiations and accept Clone instantiations.
    for (label, call_stmt) in [
        ("Ptr::as_ref", "p = nn.as_ptr()\n        _ = ptr_ref(p)"),
        ("NonNull::as_ref", "_ = nn_ref(nn)"),
        ("NonNull::as_mut", "_ = nn_mut(nn)"),
    ] {
        let one_bad = format!(
            "\
@pinned
struct NoClone:
    v: int

unsafe fn ptr_ref<T>(p: *mut T) -> T?:
    return p.as_ref()

unsafe fn nn_ref<T>(p: NonNull<T>) -> T:
    return p.as_ref()

unsafe fn nn_mut<T>(p: NonNull<T>) -> T:
    return p.as_mut()

fn main():
    unsafe:
        nn: NonNull<NoClone> = NonNull::dangling()
        {call_stmt}
"
        );
        let errs = match analyze_core(&one_bad) {
            Ok(_) => panic!("{label} on @pinned NoClone must fail Clone bound"),
            Err(e) => e,
        };
        assert!(
            errs.iter().any(|m| m.contains("Clone")),
            "expected Clone bound error for {label} on NoClone, got {errs:?}"
        );
    }

    let ptr_ok_src = "\
unsafe fn ptr_ref<T>(p: *mut T) -> T?:
    return p.as_ref()

unsafe fn nn_ref<T>(p: NonNull<T>) -> T:
    return p.as_ref()

unsafe fn nn_mut<T>(p: NonNull<T>) -> T:
    return p.as_mut()

fn main():
    unsafe:
        nn: NonNull<int> = NonNull::dangling()
        p = nn.as_ptr()
        a = ptr_ref(p)
        b = nn_ref(nn)
        c = nn_mut(nn)
        print(a, b, c)
";
    analyze_core(ptr_ok_src)
        .expect("Ptr::as_ref and NonNull::as_ref/as_mut on Clone type int must succeed");

    let dict_update_ok = "\
fn merge_dict<K, V>(mut a: Dict<K, V>, b: Dict<K, V>):
    a.update(b)

fn main():
    d1 = {\"a\": 1}
    d2 = {\"b\": 2}
    merge_dict(d1, d2)
";
    analyze_core(dict_update_ok)
        .expect("generic Dict.update should infer K: Clone, V: Clone cleanly");

    // 3) Partial rejection #92: `Set += ...` (AugAssign on Set) remains rejected
    let bad_set_aug = "\
part1:
    s = {1, 2}
    s += {3}
";
    assert!(
        analyze_aoc(bad_set_aug).is_err(),
        "partial #92: AugAssign on Set must remain rejected"
    );
}

#[test]
fn m1a2_p2_93_solve_and_extrapolate_numeric_only() {
    let ok_src = "\
part1:
    s1 = solve([[2, 1], [1, -3]], [3, -2])
    s2 = extrapolate([1.0, 2.0, 3.0], 4)
    print(s1, s2)
";
    analyze_aoc(ok_src).expect("solve and extrapolate on int/float sequences should work");

    let bad_solve = "\
part1:
    print(solve([[\"a\"]], [\"b\"]))
";
    assert!(
        analyze_aoc(bad_solve).is_err(),
        "solve on List<str> must be rejected"
    );

    let bad_extrap = "\
part1:
    print(extrapolate([true, false], 3))
";
    assert!(
        analyze_aoc(bad_extrap).is_err(),
        "extrapolate on List<bool> must be rejected"
    );
}

#[test]
fn m1a2_p2_94_partial_eq_sites_for_rle_fixpoint_period_rotate() {
    // Struct WITHOUT Ord (or explicit PartialEq-only field like float-free or custom, wait: float lacks Ord & AocCmp!)
    // Using `float` tests `PartialEq` (`eq_sites`) without `Ord` (`cmp_sites`)!
    let eq_only_src = "\
part1:
    fs = [1.0, 1.0, 2.0, 1.0, 1.0, 2.0]
    r = rle(fs)
    p = period_len(fs)
    pm = fs.period_len()
    per = period(fs)
    rot = rotate_to(fs, 1)
    fp = fixpoint(1.0, x => (x * 2.0 if x < 4.0 else x))
    print(r, p, pm, per, rot, fp)
";
    analyze_aoc(eq_only_src)
        .expect("rle, period_len, period, rotate_to, fixpoint should work on float (eq_sites)");

    // Partial rejection #94: plain structs still auto-derive AocCmp and can be sorted
    let plain_struct_sort = "\
struct Item:
    v: int

part1:
    xs = [Item { v: 2 }, Item { v: 1 }]
    xs.sort()
    print(xs)
";
    analyze_aoc(plain_struct_sort).expect("partial #94: plain structs still auto-derive AocCmp");
}

#[test]
fn m1a2_p2_95_96_geom_numeric_only_and_no_greedy_2d_aabox() {
    // 95: non-numeric tuple/scalar in geom must be rejected
    let bad_geom = "\
part1:
    p = (\"a\", \"b\")
    print(p.manhattan((0, 0)))
";
    assert!(
        analyze_aoc(bad_geom).is_err(),
        "geom manhattan on string pair must fail"
    );

    // 96: 2D AABox vs unknown lambda param must NOT greedily force 3D or fail
    let aabox_2d = "\
part1:
    b1 = Rect((0, 0), (5, 5))
    check = (other) => b1 & other
    b2 = Rect((2, 2), (7, 7))
    print(check(b2))
";
    analyze_aoc(aabox_2d).expect("2D AABox intersection with inferred lambda param should infer");
}

#[test]
fn m1a2_p2_97_dataset_compare_preserves_flex_literals() {
    let src = "\
part1:
    xs = [1, 2, 3]
    m1 = xs < 2.5
    f = 2.0
    m2 = xs < f
    print(m1, m2)
";
    analyze_aoc(src).expect("dataset comparisons with flex literals should preserve polymorphism");
}

#[test]
fn m1a2_p3_182_grid_index_handles_var_and_error() {
    let src = "\
common:
    fn set_grid(gr, p):
        gr[p] = 'X'
        return gr[p]

part1:
    g = Grid([\"..\", \"..\"])
    idx = (0, 0)
    c: char = g[idx]
    g[idx] = '#'
    print(c, set_grid(g, idx))
";
    analyze_aoc(src).expect("grid index read/write through inferred lambda param must succeed");
}
