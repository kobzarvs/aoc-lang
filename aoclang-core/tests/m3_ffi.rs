//! Интеграционные тесты Milestone M3 (Phase 3) для `aoclang-core`:
//! - `unsafe` блоки/функции и проверка `E_UNSAFE_REQUIRED`;
//! - `extern "C"` / `extern "C-unwind"`, `@no_mangle pub extern "C" fn` с `catch_unwind` (CTrampoline);
//! - `@repr(C, packed)` (`addr_of!` / `read_unaligned` / `write_unaligned`), `union`, `bitfield`;
//! - `@pinned` (`E_PINNED_MOVE`), `ScopedBorrow` (`E_SCOPED_BORROW_ESCAPE`);
//! - `when target(...)` отсечение неактивной ветки до кодогенерации;
//! - `import rust::serde_json` с `ExternCrateMeta` и `.aocmap` lookup.

use aoclang_core::map::{AocMap, SymbolOrigin};
use aoclang_core::meta::{AocMeta, ExternCrateMeta, ExternFnMeta};
use aoclang_core::{
    CompileOptions, CompileProfile, EntryMode, TargetSpec, compile_with_options_and_entry,
};

fn core_opts_for_target(os: &str, arch: &str, family: &str) -> CompileOptions {
    let mut opts = CompileOptions::core_default();
    opts.profile = CompileProfile::Core;
    opts.target = TargetSpec {
        os: os.to_string(),
        arch: arch.to_string(),
        family: family.to_string(),
        env: String::new(),
        pointer_width: 64,
        features: Vec::new(),
    };
    opts
}

#[test]
fn packed_union_bitfield_and_unsafe_enforcement() {
    let ok_src = "\
@repr(C, packed)
pub struct PktHeader:
    pub tag: u8
    pub len: u32

@repr(packed)
pub struct PackedPayload:
    pub len: u32
    pub words: [u16; 2]

@repr(C)
pub union RawWord:
    pub u: u32
    pub i: i32

@repr(C)
pub bitfield CtrlReg(u32):
    enable: bool : 1
    mode: u8 : 3

pub fn inspect(h: PktHeader, p: PackedPayload, w: RawWord) -> u32:
    a = p.len
    b = p.words[0]
    reg = CtrlReg { enable: true, mode: 5 }
    raw: u32 = 0
    unsafe:
        raw = w.u
    return (h.tag as u32) + a + (b as u32) + raw + (reg.mode as u32)
";
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;
    let art = compile_with_options_and_entry("ffi_types", ok_src, &opts, None)
        .expect("packed/union/bitfield должны компилироваться");
    assert!(
        art.rust_code.contains("#[repr(C, packed)]"),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("addr_of!") && art.rust_code.contains("read_unaligned()"),
        "ожидалось чтение packed-полей через addr_of!/read_unaligned:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("pub union RawWord"),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("pub struct CtrlReg(pub u32);"),
        "{}",
        art.rust_code
    );

    // Чтение поля union вне unsafe в Core должно отвергаться с E_UNSAFE_REQUIRED
    let bad_union_src = "\
@repr(C)
pub union RawWord:
    pub u: u32
    pub i: i32

pub fn bad_read(w: RawWord) -> u32:
    return w.u
";
    let errs = compile_with_options_and_entry("bad_union", bad_union_src, &opts, None)
        .expect_err("чтение union без unsafe должно отклоняться");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(joined.contains("E_UNSAFE_REQUIRED"), "{joined}");
}

#[test]
fn extern_c_trampoline_catch_unwind_and_unsafe_calls() {
    let src = "\
extern \"C\":
    fn c_compute(x: i32, y: i32) -> i32

@no_mangle
pub extern \"C\" fn rust_trampoline(x: i32) -> i32:
    return x * 2 + 1

@no_mangle
pub extern \"C-unwind\" fn rust_unwind_cb(x: i32) -> i32:
    return x + 10

pub unsafe fn call_c(v: i32) -> i32:
    return c_compute(v, rust_trampoline(v))
";
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;
    let art = compile_with_options_and_entry("trampoline", src, &opts, None)
        .expect("extern \"C\" и trampoline компилируются");
    assert!(
        art.rust_code.contains("unsafe extern \"C\""),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("#[unsafe(no_mangle)]"),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("std::panic::catch_unwind"),
        "extern \"C\" функция в std-профиле должна оборачиваться в catch_unwind:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code
            .contains("extern \"C-unwind\" fn rust_unwind_cb"),
        "{}",
        art.rust_code
    );

    // Вызов extern "C" из безопасной функции без unsafe отвергается
    let bad_src = "\
extern \"C\":
    fn c_ping() -> i32

pub fn caller() -> i32:
    return c_ping()
";
    let errs = compile_with_options_and_entry("bad_extern_call", bad_src, &opts, None)
        .expect_err("вызов extern \"C\" вне unsafe должен отклоняться");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(joined.contains("E_UNSAFE_REQUIRED"), "{joined}");
}

#[test]
fn pinned_and_scoped_borrow_checks_reject_escapes() {
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;

    // 1. @pinned запрещает перемещение значения
    let pinned_bad = "\
@pinned
pub struct CppHandle:
    pub raw: usize

pub fn bad_move() -> CppHandle:
    h = CppHandle { raw: 1 }
    return h
";
    let errs = compile_with_options_and_entry("pinned_move", pinned_bad, &opts, None)
        .expect_err("@pinned запрещает перемещение значения");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(joined.contains("E_PINNED_MOVE"), "{joined}");

    // 2. ScopedBorrow: запрет хранения заимствованного среза/CStr в структуре и возврата без входа
    let borrow_struct_bad = "\
pub struct BadHolder:
    pub slice: &[u8]
";
    let errs = compile_with_options_and_entry("borrow_struct", borrow_struct_bad, &opts, None)
        .expect_err("хранение &[u8] в структуре запрещено");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(joined.contains("E_SCOPED_BORROW_ESCAPE"), "{joined}");

    let borrow_ret_bad = "\
pub fn bad_ret() -> CStr:
    pass
";
    let errs2 = compile_with_options_and_entry("borrow_ret", borrow_ret_bad, &opts, None)
        .expect_err("возврат CStr без входного заимствования запрещён");
    let joined2: String = errs2.iter().map(|e| e.message.as_str()).collect();
    assert!(joined2.contains("E_SCOPED_BORROW_ESCAPE"), "{joined2}");
}

#[test]
fn when_target_prunes_inactive_branch_before_codegen() {
    let src = "\
when target(os = \"linux\"):
    import rust::only_linux_crate
    pub fn platform_id() -> i32:
        return 1
else:
    pub fn platform_id() -> i32:
        return 2

fn main():
    print(platform_id())
";
    let mac_opts = core_opts_for_target("macos", "aarch64", "unix");
    let art = compile_with_options_and_entry("when_prune", src, &mac_opts, None)
        .expect("неактивная linux-ветка с rust::only_linux_crate должна отсекаться");
    assert!(art.rust_code.contains("2i32"), "{}", art.rust_code);
    assert!(
        !art.rust_code.contains("only_linux_crate"),
        "{}",
        art.rust_code
    );
}

#[test]
fn rust_serde_json_and_aocmap_span_symbol_lookup() {
    let src = "\
import rust::serde_json

fn main():
    x = 10
    x = 20
    s = serde_json::to_string(x)
    match s:
        Ok(txt) => print(txt)
        Err(_) => print(\"err\")
";
    let mut opts = CompileOptions::core_default();
    opts.extern_crates.push(ExternCrateMeta {
        crate_name: "serde_json".to_string(),
        fns: vec![ExternFnMeta {
            path: "serde_json::to_string".to_string(),
            params: vec!["&T".to_string()],
            ret: "Result<String, Error>".to_string(),
            is_unsafe: false,
            is_async: false,
        }],
        structs: Vec::new(),
        macros: vec!["json!".to_string()],
        traits: Vec::new(),
    });

    let art = compile_with_options_and_entry("serde_app", src, &opts, None)
        .expect("import rust::serde_json компилируется");
    assert!(
        art.rust_code.contains("serde_json::to_string(&v_x)"),
        "ожидалось автоматическое заимствование &v_x для &T:\n{}",
        art.rust_code
    );

    let raw_map = art
        .aocmap
        .as_deref()
        .expect(".aocmap должен генерироваться");
    let parsed_map = AocMap::from_json(raw_map).expect("валидный JSON .aocmap");
    assert!(!parsed_map.spans.is_empty(), "ожидались спаны в .aocmap");
    assert!(
        parsed_map.symbols.iter().any(|s| matches!(
            &s.origin,
            SymbolOrigin::UserBinding { aoc_name, .. } if aoc_name == "x"
        )),
        "ожидалась привязка символа x в .aocmap: {:?}",
        parsed_map.symbols
    );
    let first_span = &parsed_map.spans[0];
    let found = parsed_map
        .lookup_span(&first_span.rs_file, first_span.rs_start, first_span.rs_end)
        .expect("lookup_span должен находить спан");
    assert_eq!(found.aoc_line, first_span.aoc_line);
}

#[test]
fn repr_multi_args_and_layout_metadata() {
    let src = "\
@repr(C, packed)
pub struct PktHeader:
    pub tag: u8
    pub len: u32

@repr(C, align(4096))
pub struct PageBuf:
    pub data: [u8; 64]

@repr(transparent)
pub struct HandleWrap:
    pub raw: usize
";
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;
    let art = compile_with_options_and_entry("repr_layouts", src, &opts, None)
        .expect("@repr(C, packed) и @repr(C, align(4096)) компилируются");
    assert!(
        art.rust_code.contains("#[repr(C, packed)]"),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("#[repr(C, align(4096))]"),
        "{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("#[repr(transparent)]"),
        "{}",
        art.rust_code
    );

    let meta = AocMeta::from_json(art.aocmeta.as_deref().expect(".aocmeta"))
        .expect("валидный JSON .aocmeta");
    let pkt = meta
        .layouts
        .iter()
        .find(|l| l.name == "PktHeader")
        .expect("layout PktHeader");
    assert_eq!(pkt.repr, "C, packed");
    assert_eq!(pkt.size, Some(5));
    assert_eq!(pkt.align, Some(1));

    let page = meta
        .layouts
        .iter()
        .find(|l| l.name == "PageBuf")
        .expect("layout PageBuf");
    assert_eq!(page.repr, "C, align(4096)");
    assert_eq!(page.align, Some(4096));
    assert_eq!(page.size, Some(4096));

    let wrap = meta
        .structs
        .iter()
        .find(|s| s.name == "HandleWrap")
        .expect("struct HandleWrap");
    assert_eq!(wrap.repr.as_deref(), Some("transparent"));
}

#[test]
fn struct_packed_bitfield_union_field_writes_and_defaults() {
    let ok_src = "\
pub struct Point:
    pub x: i32
    pub tag: i32?

@repr(C, packed)
pub struct PktHeader:
    pub tag: u8
    pub len: u32

@repr(C)
pub union RawWord:
    pub u: u32
    pub i: i32

@repr(C)
pub bitfield CtrlReg(u32):
    enable: bool : 1
    mode: u8 : 3

pub fn mutate_all(flag: bool) -> u32:
    p = Point { x: 1, tag: null }
    p.x = 10
    p.x += 5
    p.tag = 7

    h = PktHeader { tag: 1, len: 20 }
    h.len = 99
    h.len += 1

    if flag:
        reg = CtrlReg { enable: true, mode: 5 }
    else:
        reg = CtrlReg { enable: false, mode: 1 }
    reg.mode = 3
    reg.mode += 2

    if flag:
        w = RawWord { u: 10 }
    else:
        w = RawWord { i: -1 }
    unsafe:
        w.u = 42
        w.u += 1
        return (p.x as u32) + h.len + (reg.mode as u32) + w.u
";
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;
    let art = compile_with_options_and_entry("field_writes", ok_src, &opts, None)
        .expect("запись и += в поля struct/packed/bitfield/union должны компилироваться");

    assert!(
        art.rust_code.contains("CtrlReg::new(0u32)"),
        "bitfield default_value должен использовать CtrlReg::new(0u32):\n{}",
        art.rust_code
    );
    assert!(
        !art.rust_code.contains("CtrlReg { enable:"),
        "bitfield default_value не должен использовать struct literal:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("RawWord { u: 0u32 }"),
        "union default_value должен инициализировать ровно одно поле:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("write_unaligned("),
        "запись в packed-поле должна использовать write_unaligned:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains(".set_mode("),
        "запись в bitfield должна использовать set_mode:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("v_p.tag = Some(7i32);"),
        "запись в Opt-поле должна оборачивать в Some:\n{}",
        art.rust_code
    );

    // Запись в поле union без unsafe должна отвергаться с E_UNSAFE_REQUIRED
    let bad_union_write = "\
@repr(C)
pub union RawWord:
    pub u: u32
    pub i: i32

pub fn bad_write():
    w = RawWord { u: 1 }
    w.u = 2
";
    let errs = compile_with_options_and_entry("bad_union_write", bad_union_write, &opts, None)
        .expect_err("запись в union вне unsafe должна отклоняться");
    let joined: String = errs.iter().map(|e| e.message.as_str()).collect();
    assert!(joined.contains("E_UNSAFE_REQUIRED"), "{joined}");

    // Запись в несуществующее поле должна отклоняться
    let bad_field = "\
pub struct Point:
    pub x: i32

pub fn bad():
    p = Point { x: 1 }
    p.missing = 2
";
    assert!(compile_with_options_and_entry("bad_field", bad_field, &opts, None).is_err());
}

#[test]
fn extern_c_callback_lambda_trampoline_and_ffi_helpers() {
    let src = "\
extern \"C\":
    fn c_apply(cb: extern \"C\" fn(i32) -> i32, x: i32) -> i32
    fn c_notify(cb: extern \"C\" fn(i32), x: i32)

pub unsafe fn run_cb(v: i32) -> i32:
    stored_cb: extern \"C\" fn(i32) -> i32 = x => x + 2
    c_notify(n => do { pass }, v)
    a = c_apply(x => x * 3 + 1, v)
    b = stored_cb(v)
    return a + b
";
    let mut opts = CompileOptions::core_default();
    opts.entry_mode = EntryMode::Lib;
    let art = compile_with_options_and_entry("extern_cb", src, &opts, None)
        .expect("captureless лямбды должны приводиться к extern \"C\" fn");

    assert!(
        art.rust_code.contains("extern \"C\" fn __t"),
        "ожидался trampoline extern \"C\" fn:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("std::panic::catch_unwind"),
        "extern \"C\" trampoline в std-профиле должен оборачиваться в catch_unwind:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("pub struct CAllocated<T>")
            && art.rust_code.contains("pub struct RustBoxed<T>")
            && art.rust_code.contains("pub struct CallbackGuard<")
            && art
                .rust_code
                .contains("pub unsafe extern \"C\" fn __drop_trampoline<T>"),
        "ожидались FFI-хелперы владения и коллбэков:\n{}",
        art.rust_code
    );

    // В no_std профиле catch_unwind не генерируется
    let mut nostd_opts = CompileOptions::nostd_default();
    nostd_opts.entry_mode = EntryMode::Lib;
    let nostd_art = compile_with_options_and_entry("extern_cb_nostd", src, &nostd_opts, None)
        .expect("no_std extern \"C\" trampoline должен компилироваться");
    assert!(
        nostd_art.rust_code.contains("extern \"C\" fn __t"),
        "{}",
        nostd_art.rust_code
    );
    assert!(
        !nostd_art.rust_code.contains("std::panic::catch_unwind"),
        "в no_std не должно быть std::panic::catch_unwind:\n{}",
        nostd_art.rust_code
    );

    // Захватывающая лямбда не может приводиться к extern "C" fn
    let bad_capture = "\
extern \"C\":
    fn c_apply(cb: extern \"C\" fn(i32) -> i32, x: i32) -> i32

pub unsafe fn bad_cb(v: i32, k: i32) -> i32:
    return c_apply(x => x + k, v)
";
    compile_with_options_and_entry("bad_capture_cb", bad_capture, &opts, None)
        .expect_err("захватывающая лямбда несовместима с extern \"C\" fn");
}

#[test]
fn external_path_auto_borrows_ref_and_mut_ref_params() {
    let src = "\
import rust::my_crate

fn main():
    val = 10
    buf = [1, 2, 3]
    my_crate::inspect(val)
    my_crate::mutate(buf)
";
    let mut opts = CompileOptions::core_default();
    opts.extern_crates.push(ExternCrateMeta {
        crate_name: "my_crate".to_string(),
        fns: vec![
            ExternFnMeta {
                path: "my_crate::inspect".to_string(),
                params: vec!["&i64".to_string()],
                ret: "()".to_string(),
                is_unsafe: false,
                is_async: false,
            },
            ExternFnMeta {
                path: "my_crate::mutate".to_string(),
                params: vec!["&mut Vec<i64>".to_string()],
                ret: "()".to_string(),
                is_unsafe: false,
                is_async: false,
            },
        ],
        structs: Vec::new(),
        macros: Vec::new(),
        traits: Vec::new(),
    });
    let art = compile_with_options_and_entry("ext_refs", src, &opts, None)
        .expect("ExternalPath с &T и &mut T должен компилироваться");
    assert!(
        art.rust_code.contains("my_crate::inspect(&v_val)"),
        "ожидалось &v_val:\n{}",
        art.rust_code
    );
    assert!(
        art.rust_code.contains("my_crate::mutate(&mut v_buf)"),
        "ожидалось &mut v_buf:\n{}",
        art.rust_code
    );
}

#[test]
fn aug_assign_array_slice_struct_and_packed_bounds_runtime() {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    let tmp = std::env::temp_dir().join("aoclang-m3-aug-packed-run");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf();

    let rt_core_rlib = tmp.join("libaoclang_rt_core.rlib");
    let rt_alloc_rlib = tmp.join("libaoclang_rt_alloc.rlib");
    let rt_std_rlib = tmp.join("libaoclang_rt_std.rlib");

    let st1 = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "rlib",
            "--crate-name",
            "aoclang_rt_core",
            "-o",
        ])
        .arg(&rt_core_rlib)
        .arg(repo_root.join("aoclang-rt-core/src/lib.rs"))
        .status()
        .unwrap();
    assert!(st1.success(), "rustc aoclang_rt_core failed");

    let st2 = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "rlib",
            "--crate-name",
            "aoclang_rt_alloc",
            "--extern",
        ])
        .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
        .arg("-o")
        .arg(&rt_alloc_rlib)
        .arg(repo_root.join("aoclang-rt-alloc/src/lib.rs"))
        .status()
        .unwrap();
    assert!(st2.success(), "rustc aoclang_rt_alloc failed");

    let st3 = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "rlib",
            "--crate-name",
            "aoclang_rt_std",
            "-L",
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
        .unwrap();
    assert!(st3.success(), "rustc aoclang_rt_std failed");

    let compile_and_run = |name: &str, src: &str, entry_lib: bool, runner_main: Option<&str>| {
        let mut opts = CompileOptions::core_default();
        opts.standalone_rt = true;
        if entry_lib {
            opts.entry_mode = EntryMode::Lib;
        }
        let art = compile_with_options_and_entry(name, src, &opts, None)
            .unwrap_or_else(|e| panic!("{name} failed to compile: {e:?}"));
        let rs_path = tmp.join(format!("{name}.rs"));
        let bin_path = tmp.join(format!("{name}_bin"));
        if let Some(wrapper) = runner_main {
            let lib_path = tmp.join(format!("lib{name}.rlib"));
            fs::write(&rs_path, &art.rust_code).unwrap();
            let out_lib = Command::new("rustc")
                .args(["--edition", "2024", "--crate-type", "rlib", "--crate-name"])
                .arg(name)
                .arg("-L")
                .arg(&tmp)
                .arg("--extern")
                .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
                .arg("--extern")
                .arg(format!("aoclang_rt_alloc={}", rt_alloc_rlib.display()))
                .arg("--extern")
                .arg(format!("aoclang_rt_std={}", rt_std_rlib.display()))
                .arg("-o")
                .arg(&lib_path)
                .arg(&rs_path)
                .output()
                .unwrap();
            assert!(
                out_lib.status.success(),
                "{name} lib rustc failed:\n{}\n---\n{}",
                String::from_utf8_lossy(&out_lib.stderr),
                art.rust_code
            );
            let main_rs = tmp.join(format!("{name}_main.rs"));
            fs::write(&main_rs, wrapper).unwrap();
            let out_bin = Command::new("rustc")
                .args(["--edition", "2024", "-L"])
                .arg(&tmp)
                .arg("--extern")
                .arg(format!("{name}={}", lib_path.display()))
                .arg("--extern")
                .arg(format!("aoclang_rt_core={}", rt_core_rlib.display()))
                .arg("-o")
                .arg(&bin_path)
                .arg(&main_rs)
                .output()
                .unwrap();
            assert!(
                out_bin.status.success(),
                "{name} bin rustc failed:\n{}",
                String::from_utf8_lossy(&out_bin.stderr)
            );
        } else {
            fs::write(&rs_path, &art.rust_code).unwrap();
            let out_bin = Command::new("rustc")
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
                out_bin.status.success(),
                "{name} rustc failed:\n{}\n---\n{}",
                String::from_utf8_lossy(&out_bin.stderr),
                art.rust_code
            );
        }
        Command::new(&bin_path).output().unwrap()
    };

    // 1. a[0] += 1, h.arr[1] += 2, p.words[2] += 5
    let ok_src = "\
pub struct Holder:
    pub arr: [int; 3]

@repr(C, packed)
pub struct Pkt:
    pub tag: u8
    pub words: [u16; 3]

fn main():
    a: [int; 3] = [10, 20, 30]
    a[0] += 1
    h = Holder { arr: [1, 2, 3] }
    h.arr[1] += 2
    p = Pkt { tag: 7, words: [10, 20, 30] }
    p.words[2] += 5
    print(a[0], h.arr[1], p.words[2])
";
    let ok_out = compile_and_run("aug_ok", ok_src, false, None);
    assert!(
        ok_out.status.success(),
        "aug_ok exited non-zero: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok_out.stdout), "11 4 35\n");

    // 2. &mut [int] slice aug-assign s[0] += 1 (both ParamMode::Mutate and own ParamMode::Value)
    let slice_src = "\
pub fn bump(s: &mut [int]):
    s[0] += 1

pub fn bump_own(own s: &mut [int]):
    s[1] += 2
";
    let slice_runner = "\
fn main() {
    let mut xs = [41i64, 8i64];
    let mut sl = &mut xs[..];
    aug_slice::bump(&mut sl);
    aug_slice::bump_own(sl);
    println!(\"{} {}\", xs[0], xs[1]);
}
";
    let slice_out = compile_and_run("aug_slice", slice_src, true, Some(slice_runner));
    assert!(
        slice_out.status.success(),
        "aug_slice failed: {}",
        String::from_utf8_lossy(&slice_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&slice_out.stdout), "42 10\n");

    // 3. Runtime out-of-bounds checks on @repr(C, packed) array read & write
    let oob_read_src = "\
@repr(C, packed)
pub struct Pkt:
    pub tag: u8
    pub words: [u16; 3]

fn main():
    p = Pkt { tag: 1, words: [10, 20, 30] }
    i = 3
    print(p.words[i])
";
    let oob_read_out = compile_and_run("oob_packed_read", oob_read_src, false, None);
    assert!(
        !oob_read_out.status.success(),
        "packed OOB read p.words[3] должен завершаться ошибкой"
    );

    let oob_write_src = "\
@repr(C, packed)
pub struct Pkt:
    pub tag: u8
    pub words: [u16; 3]

fn main():
    p = Pkt { tag: 1, words: [10, 20, 30] }
    i = 3
    p.words[i] = 99
    print(p.words[0])
";
    let oob_write_out = compile_and_run("oob_packed_write", oob_write_src, false, None);
    assert!(
        !oob_write_out.status.success(),
        "packed OOB write p.words[3] = 99 должен завершаться ошибкой"
    );

    let _ = fs::remove_dir_all(&tmp);
}
