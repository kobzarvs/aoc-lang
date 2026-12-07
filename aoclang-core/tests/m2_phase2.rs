//! Интеграционные тесты Milestone M2 (Phase 2):
//! - размеры целых (i8..u128, isize/usize, f32), u128::MAX / i128::MIN, u8 = -1, портируемые 32-битные проверки;
//! - floor-деление и div_trunc/rem_trunc, политики переполнения (Core=Checked vs NoStd=Wrapping vs Aoc=CargoDefault);
//! - Result<T, E>, Ok/Err, оператор `?`, запрет неявного Null -> Result;
//! - номинальные struct/enum/impl, type-алиасы, @repr/@derive, pub-границы модулей, generic pub fn и .aocmeta;
//! - потокобезопасный SyncFunc1, реентерабельный LocalFunc1 и перехват RuntimePolicy::Panic + RuntimeSink.

use aoclang_core::meta::{AocMeta, ExternEnv};
use aoclang_core::{
    CompileOptions, CompileProfile, EntryMode, OverflowPolicy, TargetSpec, compile,
    compile_with_options_and_entry,
};

#[test]
fn sized_ints_negative_u8_u128_i128_and_portable_usize_checks() {
    // 1. x: u8 = -1 отвергается немедленно на этапе вывода типов
    let errs = compile("neg_u8", "part1:\n    x: u8 = -1\n    print(x)\n")
        .expect_err("отрицательный литерал для u8 должен отвергаться");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(
        joined.contains("u8") || joined.contains("диапазон"),
        "неожиданное сообщение: {joined}"
    );

    // 2. Портируемая проверка usize / isize (32-bit по умолчанию vs 64-bit)
    let mut core32 = CompileOptions::core_default();
    core32.target = TargetSpec {
        pointer_width: 32,
        os: "unknown".to_string(),
        arch: "wasm32".to_string(),
        env: String::new(),
        family: "wasm".to_string(),
        features: Vec::new(),
    };
    assert!(
        compile_with_options_and_entry(
            "u32_bound",
            "fn main():\n    x: usize = 4294967296\n    print(x)\n",
            &core32,
            None,
        )
        .is_err(),
        "4294967296 не помещается в 32-битный usize"
    );

    let mut core64 = CompileOptions::core_default();
    core64.target = TargetSpec {
        pointer_width: 64,
        os: "linux".to_string(),
        arch: "x86_64".to_string(),
        env: "gnu".to_string(),
        family: "unix".to_string(),
        features: Vec::new(),
    };
    // По спецификации портируемого кода вне `when target(pointer_width = "64")` действует 32-битный предел
    assert!(
        compile_with_options_and_entry(
            "u64_outside_when",
            "fn main():\n    x: usize = 4294967296\n    print(x)\n",
            &core64,
            None,
        )
        .is_err(),
        "4294967296 вне when target(pointer_width = \"64\") должен отвергаться даже на 64-битном таргете"
    );

    let when64_src = "\
fn main():
    when target(pointer_width = \"64\"):
        x: usize = 4294967296
        print(x)
";
    let art64 = compile_with_options_and_entry("u64_inside_when", when64_src, &core64, None)
        .expect("4294967296 внутри when target(pointer_width = \"64\") должен помещаться на 64-битном таргете");
    assert!(
        art64.rust_code.contains("4294967296"),
        "{}",
        art64.rust_code
    );

    let art32 = compile_with_options_and_entry("u32_pruned_when", when64_src, &core32, None)
        .expect("ветка when target(pointer_width = \"64\") должна вырезаться на 32-битном таргете");
    assert!(
        !art32.rust_code.contains("4294967296"),
        "ветка 64-bit должна быть вырезана на 32-битном таргете: {}",
        art32.rust_code
    );

    // 3. u128::MAX и i128::MIN в кодогенерации
    let code = compile(
        "extrema_128",
        "part1:\n    a: u128 = 340282366920938463463374607431768211455\n    b: i128 = -170141183460469231731687303715884105728\n    print(a, b)\n",
    )
    .expect("экстремальные 128-битные литералы компилируются");
    assert!(
        code.contains("340282366920938463463374607431768211455u128"),
        "{code}"
    );
    assert!(
        code.contains("-170141183460469231731687303715884105728i128"),
        "{code}"
    );
}

#[test]
fn division_policies_and_overflow_codegen_match_profiles() {
    // 1. Floor-деление, div_trunc/rem_trunc и беззнаковое udiv/urem
    let code = compile(
        "div_modes",
        "part1:\n    a = -7 / 2\n    b = (-7).div_trunc(2)\n    c = (-7).rem_trunc(2)\n    u: u8 = 7\n    d = u / 2\n    print(a, b, c, d)\n",
    )
    .expect("деления компилируются");
    assert!(code.contains("idiv(-7i64, 2i64"), "{code}");
    assert!(code.contains("div_trunc_i64"), "{code}");
    assert!(code.contains("rem_trunc_i64"), "{code}");
    assert!(code.contains("udiv_u8"), "{code}");

    // 2. Политики переполнения: Core=Checked, Aoc=CargoDefault, NoStd=Wrapping
    let core_src = "fn main():\n    x = 1\n    y = x + 2\n    print(y)\n";
    let mut core_opts = CompileOptions::core_default();
    core_opts.standalone_rt = true;
    assert_eq!(core_opts.overflow, OverflowPolicy::Checked);
    let core_art = compile_with_options_and_entry("core_ov", core_src, &core_opts, None)
        .expect("Core с checked overflow");
    assert!(
        core_art.rust_code.contains("checked_add_i64"),
        "{}",
        core_art.rust_code
    );

    let mut nostd_opts = CompileOptions::nostd_default();
    nostd_opts.alloc = false;
    assert_eq!(nostd_opts.overflow, OverflowPolicy::Wrapping);
    let nostd_art = compile_with_options_and_entry(
        "nostd_ov",
        "fn main():\n    x: u8 = 250\n    y: u8 = x + 10\n",
        &nostd_opts,
        None,
    )
    .expect("NoStd с wrapping overflow");
    assert!(
        nostd_art.rust_code.contains("#![no_std]"),
        "{}",
        nostd_art.rust_code
    );
    assert!(
        nostd_art.rust_code.contains(".wrapping_add("),
        "{}",
        nostd_art.rust_code
    );
}

#[test]
fn result_try_operator_and_no_implicit_null_wrapping() {
    // Result<T, E> + ? компилируются и в Core, и в AoC
    let ok_src = "\
fn parse_even(n: int) -> Result<int, str>:
    if n % 2 != 0:
        return Err(\"odd\")
    return Ok(n)

fn double_even(n: int) -> Result<int, str>:
    v = parse_even(n)?
    return Ok(v * 2)

fn main():
    match double_even(4):
        Ok(x) => print(x)
        Err(e) => print(e)
";
    let art =
        compile_with_options_and_entry("res_try", ok_src, &CompileOptions::core_default(), None)
            .expect("Result<T, E> и `?` компилируются");
    assert!(
        art.rust_code.contains("Result<i64, String>"),
        "{}",
        art.rust_code
    );

    // Неявный Null -> Result запрещён
    let bad_null = "\
fn bad() -> Result<int, str>:
    return null
fn main():
    _ = bad()
";
    assert!(
        compile_with_options_and_entry(
            "bad_null_res",
            bad_null,
            &CompileOptions::core_default(),
            None
        )
        .is_err(),
        "null не должен неявно превращаться в Result"
    );
}

#[test]
fn nominal_types_impl_generics_aocmeta_and_module_privacy() {
    let tmp = std::env::temp_dir().join("aoclang-m2-nominal-meta");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let lib_src = "\
@repr(C)
@derive(Clone, Debug)
pub struct Point:
    pub x: int
    pub y: int

pub enum Shape:
    Circle(int)
    Unit

struct Secret:
    v: int

impl Point:
    pub fn sum(self) -> int:
        return self.x + self.y

pub fn pick_max<T: Ord + Clone>(a: T, b: T) -> T:
    if a > b:
        return a
    return b
";
    let lib_path = tmp.join("geom_mod.aoc");
    std::fs::write(&lib_path, lib_src).unwrap();

    let mut lib_opts = CompileOptions::core_default();
    lib_opts.profile = CompileProfile::Core;
    lib_opts.entry_mode = EntryMode::Lib;
    let lib_art = compile_with_options_and_entry("geom_mod", lib_src, &lib_opts, Some(&lib_path))
        .expect("библиотечный модуль с @repr/@derive, impl, generic pub fn и enum компилируется");

    assert!(
        lib_art.rust_code.contains("#[repr(C)]"),
        "{}",
        lib_art.rust_code
    );
    assert!(
        lib_art.rust_code.contains("#[derive(Clone, Debug"),
        "{}",
        lib_art.rust_code
    );
    assert!(
        lib_art.rust_code.contains("pub fn pick_max<T:")
            && lib_art.rust_code.contains("Ord")
            && lib_art.rust_code.contains("Clone"),
        "generic pub fn должен порождать Rust generics: {}",
        lib_art.rust_code
    );

    let json = lib_art.aocmeta.as_ref().expect(".aocmeta сформирован");
    let parsed_meta = AocMeta::from_json(json).expect("валидный JSON .aocmeta");
    assert_eq!(parsed_meta.module_name, "geom_mod");
    assert!(parsed_meta.structs.iter().any(|s| s.name == "Point"));
    assert!(parsed_meta.enums.iter().any(|e| e.name == "Shape"));
    assert!(
        parsed_meta
            .fns
            .iter()
            .any(|f| f.name == "pick_max" && !f.generics.is_empty())
    );

    let mut env = ExternEnv::default();
    env.insert("geom_mod", parsed_meta);
    assert!(env.modules.contains_key("geom_mod"));

    // Проверка приватности между модулями: приватная структура `Secret` недоступна снаружи
    let app_bad = tmp.join("bad_app.aoc");
    let bad_src = "import ./geom_mod\nfn main():\n    s = geom_mod::Secret { v: 1 }\n";
    std::fs::write(&app_bad, bad_src).unwrap();
    let mut app_opts = CompileOptions::core_default();
    app_opts.import_roots.push(tmp.clone());
    assert!(
        compile_with_options_and_entry("bad_app", bad_src, &app_opts, Some(&app_bad)).is_err(),
        "приватная структура Secret не должна быть доступна через pub-границу"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn explicit_null_and_opt_boundaries_and_unannotated_opt_inference() {
    let core = CompileOptions::core_default();

    // 1. Err(null) и Err(maybe_str) для -> Result<int, str> отвергаются
    let err_null = "\
fn bad() -> Result<int, str>:
    return Err(null)
fn main():
    _ = bad()
";
    assert!(
        compile_with_options_and_entry("err_null", err_null, &core, None).is_err(),
        "Err(null) не должен приниматься для Result<int, str>"
    );

    let err_opt = "\
fn maybe_err(flag: bool) -> str?:
    if flag:
        return \"boom\"
    return null
fn bad(flag: bool) -> Result<int, str>:
    return Err(maybe_err(flag))
fn main():
    _ = bad(true)
";
    assert!(
        compile_with_options_and_entry("err_opt", err_opt, &core, None).is_err(),
        "Err(maybe_str) не должен приниматься для Result<int, str>"
    );

    // 2. Ok(null) и Ok(maybe_int) для -> Result<int, str> отвергаются
    let ok_null = "\
fn bad() -> Result<int, str>:
    return Ok(null)
fn main():
    _ = bad()
";
    assert!(
        compile_with_options_and_entry("ok_null", ok_null, &core, None).is_err(),
        "Ok(null) не должен приниматься для Result<int, str>"
    );

    let ok_opt = "\
fn maybe_int(flag: bool) -> int?:
    if flag:
        return 1
    return null
fn bad(flag: bool) -> Result<int, str>:
    return Ok(maybe_int(flag))
fn main():
    _ = bad(true)
";
    assert!(
        compile_with_options_and_entry("ok_opt", ok_opt, &core, None).is_err(),
        "Ok(maybe_int) не должен приниматься для Result<int, str>"
    );

    // 3. (1, null) и (1, maybe_str) для -> (int, str) отвергаются
    let tuple_null = "\
fn bad() -> (int, str):
    return (1, null)
fn main():
    _ = bad()
";
    assert!(
        compile_with_options_and_entry("tuple_null", tuple_null, &core, None).is_err(),
        "(1, null) не должен приниматься для (int, str)"
    );

    let tuple_opt = "\
fn maybe_str(flag: bool) -> str?:
    if flag:
        return \"ok\"
    return null
fn bad(flag: bool) -> (int, str):
    return (1, maybe_str(flag))
fn main():
    _ = bad(true)
";
    assert!(
        compile_with_options_and_entry("tuple_opt", tuple_opt, &core, None).is_err(),
        "(1, maybe_str) не должен приниматься для (int, str)"
    );

    // 4. fn g(x: str): g(null) и g(maybe_str) отвергаются
    let annotated_param_null = "\
fn g(x: str):
    print(x)
fn main():
    g(null)
";
    assert!(
        compile_with_options_and_entry("ann_param_null", annotated_param_null, &core, None)
            .is_err(),
        "g(null) не должен приниматься для fn g(x: str)"
    );

    // 5. Foo { x: null } для x: int отвергается
    let struct_field_null = "\
struct Foo:
    x: int
fn main():
    f = Foo { x: null }
    print(f.x)
";
    assert!(
        compile_with_options_and_entry("struct_field_null", struct_field_null, &core, None)
            .is_err(),
        "Foo {{ x: null }} не должен приниматься для x: int"
    );

    // 6. Неаннотированный HM-параметр fn show(x): сохраняет вывод Opt, и return \"hi\" в -> str? работает
    let hm_opt_and_ret = "\
fn show(x):
    if x != null:
        print(x)
    else:
        print(\"none\")

fn maybe_hi() -> str?:
    return \"hi\"

fn main():
    show(\"hi\")
    show(null)
    if s = maybe_hi():
        show(s)
";
    compile_with_options_and_entry("hm_opt_ok", hm_opt_and_ret, &core, None)
        .expect("неаннотированный fn show(x) и return \"hi\" в -> str? должны компилироваться");
}

#[test]
fn const_raw_pointer_rejects_write_methods_while_mut_pointer_allows() {
    let mut nostd = CompileOptions::nostd_default();
    nostd.alloc = false;

    for method in ["write(1)", "write_unaligned(1)", "write_volatile(1)"] {
        let bad_src =
            format!("unsafe fn bad(p: *const i32):\n    p.{method}\nfn main():\n    pass\n");
        assert!(
            compile_with_options_and_entry("const_ptr_write_bad", &bad_src, &nostd, None).is_err(),
            "*const i32 не должен допускать .{method}"
        );
    }

    let bad_core_ptr = "\
import core::ptr
unsafe fn bad(p: *const i32):
    ptr::write(p, 1)
fn main():
    pass
";
    assert!(
        compile_with_options_and_entry("core_ptr_const_write_bad", bad_core_ptr, &nostd, None)
            .is_err(),
        "ptr::write(*const i32, ...) должен отвергаться"
    );

    let ok_src = "\
unsafe fn ok(p: *mut i32):
    p.write(1)
    p.write_unaligned(2)
    p.write_volatile(3)
fn main():
    pass
";
    compile_with_options_and_entry("mut_ptr_write_ok", ok_src, &nostd, None)
        .expect("*mut i32 должен допускать .write/.write_unaligned/.write_volatile");
}

#[test]
fn standalone_rt_codegen_uses_alloc_and_policy_helpers() {
    let mut core_opts = CompileOptions::core_default();
    core_opts.standalone_rt = true;

    let src = "\
fn apply_fn(cb, x: int) -> int:
    return cb(x)

fn main():
    // 1. bsearch в standalone_rt использует aoclang_rt_alloc::seq::bsearch
    pos = bsearch(0, 10, x => x * x >= 25)
    print(pos)

    // 2. callback и mutated_lambda_params с LocalFunc1 используют aoclang_rt_alloc::LocalFunc1
    base = 10
    fn_val = x => x + base
    xs = [1, 2]
    print(xs.map(fn_val), apply_fn(fn_val, 5))

    acc = 0
    inc = x => do { acc += x; acc }
    print(inc(3))

    mut_lam = cb => do { cb = y => y + base; cb(1) }
    print(mut_lam(fn_val))

    // 3. \"str\" * n использует repeat_str_at_policy (в т.ч. для u64)
    n_u64: u64 = 3
    print(\"a\" * 3, \"b\" * n_u64)

    // 4. checked abs/pow на размерных целых используют fail_core с Overflow вместо .unwrap()
    s32: i32 = -5
    a32 = abs(s32)
    p32 = s32 ** 2
    print(a32, p32)
";
    let art = compile_with_options_and_entry("standalone_core_rt", src, &core_opts, None)
        .expect("standalone_rt Core программа должна компилироваться");
    let rs = &art.rust_code;

    assert!(
        rs.contains("aoclang_rt_alloc::seq::bsearch("),
        "ожидался aoclang_rt_alloc::seq::bsearch:\n{rs}"
    );
    assert!(
        !rs.contains("aoclang::algo::bsearch("),
        "не должно оставаться aoclang::algo::bsearch:\n{rs}"
    );
    assert!(
        rs.contains("aoclang_rt_alloc::LocalFunc1"),
        "ожидался aoclang_rt_alloc::LocalFunc1:\n{rs}"
    );
    assert!(
        !rs.contains("aoclang::rt::LocalFunc"),
        "в standalone_rt не должно быть aoclang::rt::LocalFunc:\n{rs}"
    );
    assert!(
        rs.contains("aoclang_rt_alloc::rt::repeat_str_at_policy("),
        "ожидался repeat_str_at_policy:\n{rs}"
    );
    assert!(
        rs.contains("i64::try_from("),
        "для u64-множителя ожидался безопасный i64::try_from:\n{rs}"
    );
    assert!(
        rs.contains("RuntimeErrorKind::ReentrantBorrow"),
        "ожидался RuntimeErrorKind::ReentrantBorrow в LocalFunc::new_mut_with:\n{rs}"
    );
    assert!(
        !rs.contains("RuntimeErrorKind::UserFail, __l, \"reentrant borrow\""),
        "не должно оставаться UserFail для reentrant borrow:\n{rs}"
    );
    assert!(
        rs.contains("checked_abs().unwrap_or_else(|| aoclang_rt_core::fail_core("),
        "checked_abs должен использовать fail_core с RuntimeErrorKind::Overflow:\n{rs}"
    );
    assert!(
        rs.contains("checked_pow(")
            && rs.contains("RuntimeErrorKind::Overflow")
            && !rs.contains(".checked_abs().unwrap()")
            && !rs.contains(".checked_pow((2i64) as u32).unwrap()"),
        "checked_abs/checked_pow не должны использовать сырой .unwrap():\n{rs}"
    );
}

#[test]
fn f32_sized_int_math_seq_and_checked_overflow_compile_and_run() {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    let tmp = std::env::temp_dir().join("aoclang-m2-f32-sized-run");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf();

    let rt_core_rlib = tmp.join("libaoclang_rt_core.rlib");
    let rt_alloc_rlib = tmp.join("libaoclang_rt_alloc.rlib");
    let rt_std_rlib = tmp.join("libaoclang_rt_std.rlib");

    assert!(
        Command::new("rustc")
            .args([
                "--edition",
                "2024",
                "--crate-type",
                "rlib",
                "--crate-name",
                "aoclang_rt_core",
                "-o"
            ])
            .arg(&rt_core_rlib)
            .arg(repo_root.join("aoclang-rt-core/src/lib.rs"))
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("rustc")
            .args([
                "--edition",
                "2024",
                "--crate-type",
                "rlib",
                "--crate-name",
                "aoclang_rt_alloc",
                "--extern"
            ])
            .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
            .arg("-o")
            .arg(&rt_alloc_rlib)
            .arg(repo_root.join("aoclang-rt-alloc/src/lib.rs"))
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("rustc")
            .args([
                "--edition",
                "2024",
                "--crate-type",
                "rlib",
                "--crate-name",
                "aoclang_rt_std",
                "-L"
            ])
            .arg(&tmp)
            .arg("--extern")
            .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
            .arg("--extern")
            .arg(format!("aoclang_rt_alloc={}", rt_alloc_rlib.display()))
            .arg("-o")
            .arg(&rt_std_rlib)
            .arg(repo_root.join("aoclang-rt-std/src/lib.rs"))
            .status()
            .unwrap()
            .success()
    );

    let compile_and_run = |name: &str, src: &str| {
        let mut opts = CompileOptions::core_default();
        opts.standalone_rt = true;
        opts.overflow = OverflowPolicy::Checked;
        let art = compile_with_options_and_entry(name, src, &opts, None)
            .unwrap_or_else(|e| panic!("{name} failed to compile: {e:?}"));
        let rs_path = tmp.join(format!("{name}.rs"));
        let bin_path = tmp.join(format!("{name}_bin"));
        fs::write(&rs_path, &art.rust_code).unwrap();
        let out = Command::new("rustc")
            .args(["--edition", "2024", "-L"])
            .arg(&tmp)
            .arg("--extern")
            .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
            .arg("--extern")
            .arg(format!("aoclang_rt_alloc={}", rt_alloc_rlib.display()))
            .arg("--extern")
            .arg(format!("aoclang_rt_std={}", rt_std_rlib.display()))
            .arg("-o")
            .arg(&bin_path)
            .arg(&rs_path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{name} rustc failed:\n{}\n---\n{}",
            String::from_utf8_lossy(&out.stderr),
            art.rust_code
        );
        Command::new(&bin_path).output().unwrap()
    };

    let ok_src = "\
fn main():
    a_f32: f32 = f32(1.5)
    b_f32: f32 = f32(2.5)
    c_f32: f32 = f32(5.0)
    fs = [a_f32, b_f32, c_f32]
    print(sum(fs), prod(fs), mean(fs), median(fs), cumsum(fs), diff(fs))
    x_f32: f32 = f32(-2.25)
    lo_f32: f32 = f32(-1.0)
    hi_f32: f32 = f32(1.0)
    nine_f32: f32 = f32(9.0)
    print(sign(x_f32), floor(x_f32), ceil(x_f32), round(x_f32), sqrt(nine_f32), clamp(x_f32, lo_f32, hi_f32))

    u1: u8 = 2
    u2: u8 = 4
    u3: u8 = 6
    us = [u1, u2, u3]
    print(sum(us), prod(us), mean(us), median(us), cumsum(us), diff(us))
    u0: u8 = 0
    u_lo: u8 = 1
    u_hi: u8 = 5
    print(sign(u0), sign(u1), floor(u2), ceil(u2), round(u2), clamp(u3, u_lo, u_hi))

    s1: i8 = -3
    s2: i8 = 1
    s3: i8 = 5
    ss = [s1, s2, s3]
    print(sum(ss), prod(ss), mean(ss), median(ss), cumsum(ss), diff(ss))
    s_lo: i8 = -2
    s_hi: i8 = 2
    print(sign(s1), floor(s1), ceil(s1), round(s1), clamp(s1, s_lo, s_hi))
";
    let ok_out = compile_and_run("f32_sized_ok", ok_src);
    assert!(
        ok_out.status.success(),
        "f32_sized_ok failed:\n{}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    let expected = "\
9.0 18.75 3.0 2.5 [1.5, 4.0, 9.0] [1.0, 2.5]
-1 -3 -2 -2 3.0 -1.0
12 48 4.0 4 [2, 6, 12] [2, 2]
0 1 4 4 4 5
3 -15 1.0 1 [-3, -2, 3] [4, 4]
-1 -3 -3 -3 -2
";
    assert_eq!(stdout, expected);

    // Checked overflow on i64 sum, prod, and cumsum must fail instead of wrapping
    let ov_sum = "\
fn main():
    xs = [9223372036854775807, 1]
    print(sum(xs))
";
    assert!(!compile_and_run("ov_sum", ov_sum).status.success());

    let ov_prod = "\
fn main():
    xs = [9223372036854775807, 2]
    print(prod(xs))
";
    assert!(!compile_and_run("ov_prod", ov_prod).status.success());

    let ov_cumsum = "\
fn main():
    xs = [9223372036854775807, 1]
    print(cumsum(xs))
";
    assert!(!compile_and_run("ov_cumsum", ov_cumsum).status.success());

    let _ = fs::remove_dir_all(&tmp);
}
