use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use aoclang_core::infer;
use aoclang_core::infer::web_taint::compute_server_only;
use aoclang_core::lexer::lex_with_profile;
use aoclang_core::map::AocMap;
use aoclang_core::module_graph::{LoadedModule, load_module_graph_with_options};
use aoclang_core::parser::parse_with_profile;
use aoclang_core::{
    CompileOptions, CompileProfile, EntryMode, OverflowPolicy, TargetSpec, compile_with_options,
    compile_with_options_and_entry,
};

fn core_opts(entry: EntryMode) -> CompileOptions {
    let mut opts = CompileOptions::for_profile(CompileProfile::Core);
    opts.entry_mode = entry;
    opts
}

fn nostd_driver_opts() -> CompileOptions {
    let mut opts = CompileOptions::nostd_default();
    opts.profile = CompileProfile::NoStd;
    opts.entry_mode = EntryMode::Lib;
    opts.alloc = false;
    opts.fpu_forbid = true;
    opts.forbid_implicit_panics = true;
    opts.forbid_recursion = true;
    opts
}

fn frontend_core_opts() -> CompileOptions {
    let mut opts = core_opts(EntryMode::Lib);
    opts.target = TargetSpec {
        arch: "wasm32".to_string(),
        os: "unknown".to_string(),
        pointer_width: 32,
        features: vec!["frontend".to_string()],
        ..Default::default()
    };
    opts
}

fn emit_aoc(src: &str) -> String {
    compile_with_options("m1b_aoc", src, &CompileOptions::default())
        .unwrap_or_else(|e| panic!("AoC compile failed: {e:?}"))
        .rust_code
}

fn emit_core_with(src: &str, opts: &CompileOptions) -> String {
    compile_with_options_and_entry("m1b_core", src, opts, None)
        .unwrap_or_else(|e| panic!("Core compile failed: {e:?}"))
        .rust_code
}

fn err_msgs(src: &str, opts: &CompileOptions) -> Vec<String> {
    match compile_with_options_and_entry("m1b_err", src, opts, None) {
        Ok(art) => panic!("expected compile error, got:\n{}", art.rust_code),
        Err(errs) => errs.into_iter().map(|e| e.message).collect(),
    }
}

fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core parent")
        .to_path_buf()
}

fn probe_dir(name: &str) -> PathBuf {
    for attempt in 0.. {
        let dir =
            std::env::temp_dir().join(format!("aoclang-{name}-{}-{attempt}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{}: {e}", dir.display()),
        }
    }
    unreachable!()
}

fn rustc_run_aoc_with_options(
    name: &str,
    aoc_src: &str,
    opts: &CompileOptions,
) -> std::process::Output {
    let art = compile_with_options(name, aoc_src, opts)
        .unwrap_or_else(|e| panic!("AoC compile failed for {name}: {e:?}"));
    let dir = probe_dir(name);
    std::fs::create_dir_all(dir.join("src")).expect("create tmp dir");
    let manifest = format!(
        "[package]\nname = \"probe-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("write manifest");
    std::fs::write(dir.join("src/main.rs"), &art.rust_code).expect("write main.rs");
    let out = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env(
            "CARGO_TARGET_DIR",
            std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| lang_dir().join("target"))
                .join("e2e"),
        )
        .env("CARGO_TERM_COLOR", "never")
        .args(["run", "--offline", "--color", "never"])
        .output()
        .expect("run cargo run");
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn rustc_check_aoc(name: &str, aoc_src: &str) {
    let art = compile_with_options(name, aoc_src, &CompileOptions::default())
        .unwrap_or_else(|e| panic!("AoC compile failed for {name}: {e:?}"));
    let dir = probe_dir(name);
    std::fs::create_dir_all(dir.join("src")).expect("create tmp dir");
    let manifest = format!(
        "[package]\nname = \"probe-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("write manifest");
    std::fs::write(dir.join("src/main.rs"), &art.rust_code).expect("write main.rs");
    let out = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env(
            "CARGO_TARGET_DIR",
            std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| lang_dir().join("target"))
                .join("e2e"),
        )
        .env("CARGO_TERM_COLOR", "never")
        .args(["check", "--offline", "--color", "never"])
        .output()
        .expect("run cargo check");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "rustc check failed for {name}:\nstdout:\n{}\nstderr:\n{}\ncode:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
        art.rust_code
    );
}

#[test]
fn m1b_p0_03_extern_c_safe_uninit_stub_no_zeroed() {
    let mut opts = core_opts(EntryMode::Lib);
    opts.forbid_unsafe_in_app = true;
    let src = "\
pub fn pick(flag: bool, f: extern \"C\" fn(i64) -> i64) -> (extern \"C\" fn(i64) -> i64, extern \"C\" fn(i64) -> i64):
    cb = f
    pair = (cb, f)
    if flag:
        return pair
    return (f, cb)
";
    let code = emit_core_with(src, &opts);
    assert!(
        !code.contains("mem::zeroed"),
        "must not emit mem::zeroed:\n{code}"
    );
    assert!(code.contains("#![forbid(unsafe_code)]"), "{code}");
}

#[test]
fn m1b_p0_04_dead_template_arg_lowers_safely() {
    let src = "\
fn main() -> int:
    s = \"42\"
    if false:
        n: int = s.parse(\"{int}\")!
        return n
    return 1
";
    let code = emit_core_with(src, &core_opts(EntryMode::Bin));
    assert!(code.contains("return 1i64"), "{code}");
}

#[test]
fn m1b_p0_25_bytes_cstr_result_parity_and_rustc_check() {
    let cstr_code = emit_core_with(
        "use rust::core::ffi::CStr\npub fn use_cstr(cs: CStr) -> bool:\n    return cs.to_str().is_ok()\n",
        &core_opts(EntryMode::Lib),
    );
    assert!(cstr_code.contains(".to_str()"), "{cstr_code}");
    assert!(
        !cstr_code.contains(".to_str().map(|s| s.to_string())"),
        "CStr.to_str() must return Result<&str, Utf8Error>:\n{cstr_code}"
    );

    let src = "\
part1:
    b = Bytes(\"abc\")
    b.push(100 as u8)
    s = b.as_slice()
    l = b.len()
    empty = b.is_empty()
    g = b.get(1)
    sp = b.split_at_checked(2)
    t = b.to_str()
    d = b.decode()
    lst = b.to_list()
    print(len(s), l, empty, g, sp, t, d, lst)
    b[0] = 65 as u8
    b[0] += 1 as u8
    for (idx, byte) in b:
        if idx == 0 and byte == 66 as u8:
            b.append(33 as u8)
    b.clear()
    res_ok: Result<int, str> = Ok(10)
    print(res_ok.is_ok(), res_ok.unwrap_or(0), res_ok.ok())
";
    let code = emit_aoc(src);
    assert!(code.contains(".as_slice()"), "{code}");
    rustc_check_aoc("m1b_p0_25_bytes_cstr", src);
}

#[test]
fn m1b_p1_16_17_18_89_90_web_taint_coverage_and_compute_server_only() {
    let fe = frontend_core_opts();

    // #16: impl method @server_only + caller leaks
    let msgs_impl = err_msgs(
        "use rust::std::fs\nstruct S:\n    v: int\nimpl S:\n    @server_only\n    fn load(self) -> str:\n        return fs::read_to_string(\"a\").unwrap()\npub fn ui(s: S) -> str:\n    return s.load()\n",
        &fe,
    );
    assert!(
        msgs_impl
            .iter()
            .any(|m| m.contains("E_CROSS_BOUNDARY_LEAK")),
        "#16 expected E_CROSS_BOUNDARY_LEAK: {msgs_impl:?}"
    );

    // #18: MacroCall, Enum variant with server type, TypedAssign, rust alias
    let msgs_macro = err_msgs(
        "use rust::sqlx\npub fn bad() -> str:\n    q = sqlx::query!(\"SELECT 1\")\n    return \"ok\"\n",
        &fe,
    );
    assert!(
        msgs_macro
            .iter()
            .any(|m| m.contains("E_CROSS_BOUNDARY_LEAK")),
        "#18 MacroCall: {msgs_macro:?}"
    );

    let msgs_enum = err_msgs(
        "use rust::std::fs::File\nenum E:\n    F(File)\n    None\npub fn f():\n    x = E::None\n",
        &fe,
    );
    assert!(
        msgs_enum
            .iter()
            .any(|m| m.contains("E_CROSS_BOUNDARY_LEAK")),
        "#18 Enum server field: {msgs_enum:?}"
    );

    // #89: TypedAssign inside do block & direct function
    let msgs_ta = err_msgs(
        "pub fn ui() -> int:\n    x = do { db_password: str = \"secret\"; 1 }\n    return x\n",
        &fe,
    );
    assert!(
        msgs_ta.iter().any(|m| m.contains("E_CROSS_BOUNDARY_LEAK")),
        "#89 do block TypedAssign: {msgs_ta:?}"
    );

    // #90: compute_server_only with grouped rust::std::{fs} & c::stdio & root_local_imports
    for src in [
        "use rust::std::{fs}\npub fn f() -> int:\n    return 1\n",
        "use c::stdio\npub fn f() -> int:\n    return 1\n",
    ] {
        let opts = core_opts(EntryMode::Lib);
        let tokens = lex_with_profile(src, opts.profile).unwrap();
        let mut program = parse_with_profile(&tokens, opts.profile).unwrap();
        let graph = load_module_graph_with_options(&mut program, &opts, None).unwrap();
        let analysis = infer::analyze_with_options(&program, &opts, &graph).unwrap();
        let root_map: HashMap<usize, usize> = graph.root_imports.clone();
        let modules: Vec<LoadedModule> = graph.modules.clone();
        assert!(
            compute_server_only(
                &program,
                &modules,
                &opts,
                &root_map,
                &analysis.resolved_refs,
                &analysis.resolved_call_targets,
                &analysis.lowered,
                &analysis.struct_defs,
                &analysis.enum_defs,
            ),
            "#90 expected compute_server_only == true for:\n{src}"
        );
    }
}

#[test]
fn m1b_p1_19_20_21_22_29_91_driver_verifier() {
    let mut opts = nostd_driver_opts();
    opts.alloc = true;

    // #20: balanced in both if branches -> ok
    let balanced = "\
extern \"C\":
    fn kernel_fpu_begin()
    fn kernel_fpu_end()
pub fn ok(flag: bool) -> i32:
    unsafe:
        if flag:
            kernel_fpu_begin()
            kernel_fpu_end()
        else:
            kernel_fpu_begin()
            kernel_fpu_end()
    return 0
";
    compile_with_options_and_entry("m1b_drv_ok", balanced, &opts, None)
        .expect("balanced kernel_fpu_begin/end across both if branches should succeed");

    // #20: leaked in one branch / return / lambda
    for bad in [
        "extern \"C\":\n    fn kernel_fpu_begin()\n    fn kernel_fpu_end()\npub fn bad(flag: bool) -> i32:\n    unsafe:\n        if flag:\n            kernel_fpu_begin()\n    return 0\n",
        "extern \"C\":\n    fn kernel_fpu_begin()\n    fn kernel_fpu_end()\npub fn bad_ret() -> i32:\n    unsafe:\n        kernel_fpu_begin()\n        return 1\n",
        "extern \"C\":\n    fn kernel_fpu_begin()\n    fn kernel_fpu_end()\npub fn bad_lam():\n    f = () => do { unsafe { kernel_fpu_begin() }; 1 }\n",
    ] {
        let msgs = err_msgs(bad, &opts);
        assert!(
            msgs.iter().any(|m| m.contains("E_KERNEL_FPU_FORBIDDEN")),
            "#20 expected E_KERNEL_FPU_FORBIDDEN for:\n{bad}\ngot: {msgs:?}"
        );
    }

    // #21: Struct/Enum fields with generic substitution & Bits/RectIndex/Segment
    let mut noalloc_opts = nostd_driver_opts();
    let msgs_struct_alloc = err_msgs(
        "struct Wrap<T>:\n    val: T\n@isr\npub fn irq(w: Wrap<str>):\n    pass\n",
        &noalloc_opts,
    );
    assert!(
        msgs_struct_alloc
            .iter()
            .any(|m| m.contains("E_NO_ALLOC_TYPE")),
        "#21 generic struct alloc: {msgs_struct_alloc:?}"
    );

    let mut core_drv = core_opts(EntryMode::Lib);
    core_drv.alloc = true;
    let msgs_bits = err_msgs("@isr\npub fn irq_bits(b: Bits):\n    pass\n", &core_drv);
    assert!(
        msgs_bits.iter().any(|m| m.contains("E_NO_ALLOC_TYPE")),
        "#21 Bits in @isr: {msgs_bits:?}"
    );

    noalloc_opts.fpu_isolated = true;
    let msgs_fpu_struct = err_msgs(
        "struct Vec2:\n    x: f64\n    y: f64\npub extern \"C\" fn take_v(v: Vec2) -> i32:\n    return 0\n",
        &noalloc_opts,
    );
    assert!(
        msgs_fpu_struct
            .iter()
            .any(|m| m.contains("E_KERNEL_FPU_FORBIDDEN")),
        "#21 struct float by value in extern C: {msgs_fpu_struct:?}"
    );

    // #22: non-exhaustive match, **, <<, >>, AugAssign, sized-int Checked **
    let mut chk_opts = opts.clone();
    chk_opts.overflow = OverflowPolicy::Checked;
    for panic_src in [
        "pub fn m(x: i32) -> i32:\n    match x:\n        case 1:\n            return 10\n    return 0\n",
        "pub fn sh(x: i64) -> i64:\n    return x << 3\n",
        "pub fn pw(x: i32) -> i32:\n    return x ** (2 as i32)\n",
        "pub fn aug(mut x: i64) -> i64:\n    x /= 2\n    return x\n",
    ] {
        let msgs = err_msgs(panic_src, &chk_opts);
        assert!(
            msgs.iter().any(|m| m.contains("E_PANIC_FREE_UNWRAP")),
            "#22 expected E_PANIC_FREE_UNWRAP for:\n{panic_src}\ngot: {msgs:?}"
        );
    }

    // #29: NonZeroI64 rejected in forbid_implicit_panics; NonZeroU64 allowed; codegen uses idiv for NonZeroI64
    let msgs_nzi = err_msgs(
        "use rust::core::num::NonZeroI64\npub fn d(a: i64, b: NonZeroI64) -> i64:\n    return a / b\n",
        &opts,
    );
    assert!(
        msgs_nzi.iter().any(|m| m.contains("E_PANIC_FREE_UNWRAP")),
        "#29 NonZeroI64 must be rejected under forbid_implicit_panics: {msgs_nzi:?}"
    );

    let ok_nzu = "\
use rust::core::num::NonZeroU64
pub fn d(a: u64, b: NonZeroU64) -> u64:
    return a / b
";
    assert!(
        compile_with_options_and_entry("m1b_nzu_ok", ok_nzu, &opts, None).is_ok(),
        "#29 NonZeroU64 should be allowed under forbid_implicit_panics"
    );

    let mut relaxed_core = core_opts(EntryMode::Lib);
    relaxed_core.forbid_implicit_panics = false;
    let nzi_code = emit_core_with(
        "use rust::core::num::NonZeroI64\npub fn d(a: i64, b: NonZeroI64) -> i64:\n    return a / b\n",
        &relaxed_core,
    );
    assert!(
        nzi_code.contains("idiv_policy") || nzi_code.contains("::idiv("),
        "#29 NonZeroI64 must lower through checked idiv:\n{nzi_code}"
    );

    // #91: Method in @isr & Impl @irql(BOGUS) & IRQL>=2 calling blocking method
    let msgs_isr_method = err_msgs(
        "struct Dev:\n    x: int\nimpl Dev:\n    fn alloc_m(self) -> str:\n        return \"hi\"\n@isr\npub fn irq(d: Dev):\n    _ = d.alloc_m()\n",
        &opts,
    );
    assert!(
        msgs_isr_method
            .iter()
            .any(|m| m.contains("E_NO_ALLOC_TYPE")),
        "#91 @isr calling allocating method: {msgs_isr_method:?}"
    );

    let msgs_bad_irql = err_msgs(
        "struct Dev:\n    x: int\nimpl Dev:\n    @irql(BOGUS)\n    fn bad(self):\n        pass\n",
        &opts,
    );
    assert!(
        msgs_bad_irql.iter().any(|m| m.contains("E_ISR_FORBIDDEN")),
        "#91 impl @irql(BOGUS): {msgs_bad_irql:?}"
    );
}

#[test]
fn m1b_p1_27_28_30_31_32_35_37_38_39_40_41_codegen() {
    // #27: stored lambda capturing common var + common fn uses __ctx without cloning c_x
    let src27 = "\
common:
    x = 10
    fn inc():
        x += 1
part1:
    f = () => do { inc(); x += 5; x }
    print(f(), x)
";
    let code27 = emit_aoc(src27);
    assert!(
        !code27.contains("let mut c_x = (__ctx.c_x).clone()"),
        "#27 must not clone c_x separately when __ctx is captured:\n{code27}"
    );

    // #28: generic enum ctor + generic struct/enum match
    let src28 = "\
enum Boxed<T>:
    Val(T)
    Empty
struct Pair<A, B>:
    fst: A
    snd: B
part1:
    b: Boxed<int?> = Boxed::Val(42)
    p = Pair { fst: 1, snd: \"hi\" }
    match b:
        case Boxed::Val(v):
            print(v)
        case Boxed::Empty:
            print(\"empty\")
    match p:
        case Pair { fst: a, snd: s }:
            print(a, s)
";
    rustc_check_aoc("m1b_p1_28_generic_match", src28);

    // #30: match always returns fallback still has trailing no_return under forbid_implicit_panics
    let mut opts30 = core_opts(EntryMode::Lib);
    opts30.forbid_implicit_panics = true;
    let code30 = emit_core_with(
        "pub fn f(x: bool) -> i64:\n    match x:\n        case true:\n            return 1\n        case false:\n            return 2\n",
        &opts30,
    );
    assert!(
        code30.contains("no_return_policy") || code30.contains("no_return("),
        "#30 match stmt needs trailing no_return for rustc:\n{code30}"
    );

    // #31: mixed AugAssign chain evaluates index once
    let src31 = "\
struct Item:
    xs: List<int>
common:
    calls = 0
    fn idx() -> int:
        calls += 1
        return 0
part1:
    arr = [Item { xs: [10, 20] }]
    arr[idx()].xs[1] += 5
    print(arr[0].xs[1], calls)
";
    rustc_check_aoc("m1b_p1_31_aug_chain", src31);

    // #32: zero-copy slice & .get & .split_at_checked use usize::try_from
    let src32 = "\
part1:
    arr: [int; 4] = [10, 20, 30, 40]
    i = 1
    j = 3
    s = arr[i:j]
    print(len(s), arr.get(-1), arr.split_at_checked(-1))
";
    let code32 = emit_aoc(src32);
    assert!(code32.contains("usize::try_from"), "#32:\n{code32}");

    // #35: for over array with mutated loop var and continue
    let src35 = "\
part1:
    arr: [int; 3] = [1, 2, 3]
    for (i, x) in arr:
        if i == 0:
            continue
        x += 10
        print(i, x)
";
    rustc_check_aoc("m1b_p1_35_for_array", src35);

    // #37: do/async with Type::Never IfExp preserves tail never
    let src37 = "\
part1:
    do { fail(\"left\") if true else fail(\"right\") }
";
    let code37 = emit_aoc(src37);
    assert!(code37.contains("aoclang::rt::fail("), "#37:\n{code37}");
    assert!(code37.contains("let _ ="), "#37:\n{code37}");

    // #38: tuple arithmetic on sized integers with Wrapping
    let mut wrap_opts = core_opts(EntryMode::Lib);
    wrap_opts.overflow = OverflowPolicy::Wrapping;
    let code38 = emit_core_with(
        "pub fn add_t(a: (u8, u8), b: (u8, u8)) -> (u8, u8):\n    return -(a + b)\n",
        &wrap_opts,
    );
    assert!(code38.contains("wrapping_add"), "#38:\n{code38}");
    assert!(code38.contains("wrapping_neg"), "#38:\n{code38}");

    // #39: non-Name LocalFunc place not cloned across side-effecting args
    let src39 = "\
part1:
    c = 0
    inc = a => do { c += a; c }
    fs = [inc]
    fn bump(x: int) -> int:
        return x + 1
    print(fs[0](bump(1)))
";
    let code39 = emit_aoc(src39);
    assert!(
        code39.contains(".call("),
        "#39 expected .call on place:\n{code39}"
    );
    rustc_check_aoc("m1b_p1_39_call_value", src39);

    // #40: uninit guard in emit_test / part / fn / lambda
    let src40 = "\
use rust::core::num::NonZeroU32
part1:
    nz: NonZeroU32 = NonZeroU32::new(5 as u32)!
    r: Result<int, NonZeroU32> = Ok(1)
    print(nz.get(), r.unwrap())
";
    rustc_check_aoc("m1b_p1_40_uninit", src40);

    // #41: ForeignRust attr delegates to self.attr cleanly
    let code41 = emit_core_with(
        "use rust::core::ops::Range\npub fn s(r: Range<i64>) -> i64:\n    return r.start\n",
        &core_opts(EntryMode::Lib),
    );
    assert!(code41.contains(".start"), "#41:\n{code41}");
}

#[test]
fn m1b_p1_p2_p3_33_34_36_88_98_108_112_114_117_183_188_s9_2() {
    // #34 & #36 & #106: NoStd + alloc prelude in submodules, core::/alloc:: paths, from_fn
    let mut nostd_alloc = CompileOptions::nostd_default();
    nostd_alloc.profile = CompileProfile::NoStd;
    nostd_alloc.entry_mode = EntryMode::Lib;
    nostd_alloc.alloc = true;
    let code34 = emit_core_with(
        "pub fn f(flag: bool) -> [str; 2]:\n    d: Dict<int, str> = {}\n    d[1] = \"a\"\n    arr: [str; 2] = [\"x\", \"y\"]\n    u_arr: [str; 2] = [\"u\", \"v\"]\n    if flag:\n        arr = u_arr\n    return arr\n",
        &nostd_alloc,
    );
    assert!(
        !code34.contains("std::collections"),
        "#34 must not emit std::collections in NoStd:\n{code34}"
    );
    assert!(code34.contains("alloc::collections::BTreeMap"), "{code34}");
    assert!(code34.contains("core::array::from_fn"), "#36:\n{code34}");

    // #98, #100, #101, #103, #114, #117, #183, S9-2
    let code100 = emit_core_with(
        "pub fn set_opt(arr: &mut [int?]):\n    arr[0] = 5\n",
        &core_opts(EntryMode::Lib),
    );
    assert!(
        code100.contains("Some(5i64)"),
        "#100 slice store_index:\n{code100}"
    );

    let src_mix = "\
common:
    fn str_ops(s: &str) -> (int, &str):
        return (len(s), s.as_str())
part1:
    n, ss = str_ops(\"héllo\".as_str())
    r: Result<int?, str> = Ok(null)
    u = r.unwrap_or(42)
    b = Bits([1, 3])
    for bit in b:
        print(bit)
    joined = [1, 2, 3].join(\",\")
    eq_sets = {1, 2} == {2, 1}
    print(ss, n, u, b.bits(), joined, eq_sets)
";
    let code_mix = emit_aoc(src_mix);
    assert!(code_mix.contains(".chars().count()"), "#101:\n{code_mix}");
    assert!(
        code_mix.contains(".unwrap_or(Some(42i64))"),
        "#100:\n{code_mix}"
    );
    assert!(code_mix.contains(".bits_at("), "#117:\n{code_mix}");
    assert!(code_mix.contains("join_any_policy("), "#114:\n{code_mix}");
    assert!(!code_mix.contains("mask_text"), "S9-2:\n{code_mix}");
    rustc_check_aoc("m1b_mix_check", src_mix);

    // #102: json_i64 = "string" on Option<int> & Enum
    let mut web_opts = core_opts(EntryMode::Lib);
    web_opts.json_i64_string = true;
    let code102 = emit_core_with(
        "@derive(Serialize, Deserialize)\npub struct Msg:\n    id: Option<int>\n@derive(Serialize, Deserialize)\npub enum Ev:\n    Num(int)\n    Named { val: int? }\n",
        &web_opts,
    );
    assert!(
        code102.contains("#[serde(default, with = \"__aoc_serde_opt_i64_str\")]"),
        "#102 Option<int>:\n{code102}"
    );
    assert!(
        code102.contains("#[serde(with = \"__aoc_serde_i64_str\")]"),
        "#102 enum tuple variant:\n{code102}"
    );

    // #104: sized-int Pow u32::try_from under Checked and Wrapping
    let mut chk_opts = core_opts(EntryMode::Lib);
    chk_opts.overflow = OverflowPolicy::Checked;
    let code104 = emit_core_with(
        "pub fn p(a: i32, b: i32) -> i32:\n    return a ** b\n",
        &chk_opts,
    );
    assert!(code104.contains("u32::try_from"), "#104:\n{code104}");

    let wrap_pow_opts = CompileOptions {
        overflow: OverflowPolicy::Wrapping,
        ..Default::default()
    };
    let code104_wrap = compile_with_options(
        "m1b_104_wrap",
        "part1:\n    print((2 as i32) ** (-1 as i32))\n",
        &wrap_pow_opts,
    )
    .unwrap()
    .rust_code;
    assert!(
        code104_wrap.contains("u32::try_from") && code104_wrap.contains("wrapping_pow"),
        "#104 wrapping Pow must guard exponent with u32::try_from:\n{code104_wrap}"
    );
    let out_neg = rustc_run_aoc_with_options(
        "m1b_104_wrap_neg",
        "part1:\n    print((2 as i32) ** (-1 as i32))\n",
        &wrap_pow_opts,
    );
    assert!(
        !out_neg.status.success(),
        "#104 wrapping negative exponent must fail at runtime, got status {:?}",
        out_neg.status
    );
    let out_trunc = rustc_run_aoc_with_options(
        "m1b_104_wrap_trunc",
        "part1:\n    print((2 as u64) ** (4294967296 as u64))\n",
        &wrap_pow_opts,
    );
    assert!(
        !out_trunc.status.success(),
        "#104 wrapping >u32::MAX exponent must fail at runtime, got status {:?}",
        out_trunc.status
    );

    let mut driver_wrap = nostd_driver_opts();
    driver_wrap.overflow = OverflowPolicy::Wrapping;
    let errs_neg = err_msgs(
        "pub fn p() -> i32:\n    return (2 as i32) ** (-1 as i32)\n",
        &driver_wrap,
    );
    assert!(
        errs_neg
            .iter()
            .any(|m| m.contains("E_PANIC_FREE_UNWRAP") && m.contains("**")),
        "#104 driver Wrapping i32**i32 should be rejected: {errs_neg:?}"
    );
    let errs_u64 = err_msgs(
        "pub fn p() -> u64:\n    return (2 as u64) ** (4294967296 as u64)\n",
        &driver_wrap,
    );
    assert!(
        errs_u64
            .iter()
            .any(|m| m.contains("E_PANIC_FREE_UNWRAP") && m.contains("**")),
        "#104 driver Wrapping u64**u64 should be rejected: {errs_u64:?}"
    );
    let ok_u32_exp = emit_core_with(
        "pub fn p(a: u32, b: u32) -> u32:\n    return a ** b\n",
        &driver_wrap,
    );
    assert!(
        ok_u32_exp.contains("wrapping_pow"),
        "#104 driver Wrapping with u32 exponent should succeed:\n{ok_u32_exp}"
    );
    let ok_u16_exp = emit_core_with(
        "pub fn p(a: u16, b: u16) -> u16:\n    return a ** b\n",
        &driver_wrap,
    );
    assert!(
        ok_u16_exp.contains("wrapping_pow(u32::from("),
        "#104 driver Wrapping with u16 exponent should succeed:\n{ok_u16_exp}"
    );

    // #105: union with generic non-Copy Box<T> wraps field in ManuallyDrop
    let code105 = emit_core_with(
        "pub struct Wrap<T>:\n    v: T\nunion U<T>:\n    a: i64\n    b: Wrap<T>\n",
        &core_opts(EntryMode::Lib),
    );
    assert!(code105.contains("ManuallyDrop"), "#105:\n{code105}");

    // #108: with_loop_strings updates rs_line and aocmap offsets
    let src108 = "\
part1:
    s = \"abc\"
    for i in 0..3:
        print(s[i])
    x = 42
    print(x)
";
    let art108 = compile_with_options("m1b_108", src108, &CompileOptions::default()).unwrap();
    let map_json = art108.aocmap.as_deref().expect("aocmap json");
    let map108 = AocMap::from_json(map_json).expect("valid aocmap json");
    let lines: Vec<&str> = art108.rust_code.lines().collect();
    let mut saw_loop_body = false;
    let mut saw_after_loop = false;
    for sp in &map108.spans {
        if sp.rs_line > 0 && (sp.rs_line as usize) <= lines.len() {
            assert!(
                sp.rs_start < sp.rs_end
                    && sp.rs_end <= art108.rust_code.len()
                    && art108.rust_code.is_char_boundary(sp.rs_start)
                    && art108.rust_code.is_char_boundary(sp.rs_end),
                "bad span after loop string hoist: {sp:?}"
            );
            let slice = &art108.rust_code[sp.rs_start..sp.rs_end];
            if sp.aoc_line == 4 && (slice.contains("aoclang::print") || slice.contains("__s")) {
                saw_loop_body = true;
            }
            if sp.aoc_line == 5 && slice.contains("42") {
                saw_after_loop = true;
            }
        }
    }
    assert!(
        saw_loop_body && saw_after_loop,
        "#108 expected sliced spans for loop body & post-loop stmt:\nspans={:?}\ncode=\n{}",
        map108.spans,
        art108.rust_code
    );

    // #112: init_core_runtime ONLY in Profile::Core main & emit_test
    let core_bin = emit_core_with(
        "fn main():\n    pass\ntest \"t\":\n    pass\n",
        &core_opts(EntryMode::Bin),
    );
    assert!(
        core_bin.contains("aoclang_rt_std::init_core_runtime();")
            || core_bin.contains("aoclang::rt_std::init_core_runtime();"),
        "#112 Core must emit init_core_runtime:\n{core_bin}"
    );
    assert!(
        !emit_aoc("part1:\n    pass\n").contains("init_core_runtime"),
        "#112 AoC must NOT emit init_core_runtime"
    );
    assert!(
        !emit_core_with("test \"t\":\n    pass\n", &nostd_alloc).contains("init_core_runtime"),
        "#112 NoStd must NOT emit init_core_runtime"
    );

    // #183: Never guard in Bytes / Bytes_from / Bytes_from_static
    let code183 = emit_aoc("part1:\n    _ = Bytes(fail(\"stop\"))\n");
    assert!(
        code183.contains("aoclang::rt::fail(") && code183.contains("unreachable!()"),
        "#183:\n{code183}"
    );

    // #188: set_max_single_alloc_bytes in AoC main when explicitly configured
    let alloc_aoc = CompileOptions {
        max_single_alloc_bytes: Some(4096),
        ..Default::default()
    };
    let code188 = compile_with_options("m1b_188", "part1:\n    pass\n", &alloc_aoc)
        .unwrap()
        .rust_code;
    assert!(
        code188.contains("set_max_single_alloc_bytes(4096u64)"),
        "#188:\n{code188}"
    );
}

#[test]
fn nested_collection_inference_reaches_inner_loop() {
    rustc_check_aoc(
        "nested_loop",
        r#"common:
    fn first(xs):
        for x in xs:
            print(x)
        return xs[0]
    fn second(xs):
        return first(xs[0])
    fn third(xs):
        return second(xs[0])
    fn fourth(xs):
        return third(xs[0])
part1:
    print(fourth([[[[1]]]]))
"#,
    );
}
