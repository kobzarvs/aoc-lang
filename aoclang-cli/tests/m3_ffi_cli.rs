mod tools;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use aoclang_cli::aocmap::map_cargo_json_errors;
use aoclang_cli::ffi_build::{
    CargoConfigInputs, LinkerKind, render_build_rs, render_cargo_config, render_ffi_cargo_sections,
};
use aoclang_cli::manifest::AocManifest;
use aoclang_core::CompileProfile;
use aoclang_core::map::AocMap;

fn aoclangc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoclangc"))
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "aoclang_m3_cli_{tag}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn check_c11(source: &std::path::Path) {
    if let Some(cc) = tools::c_compiler() {
        let out = Command::new(cc)
            .args([
                "-x",
                "c",
                "-fsyntax-only",
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
            ])
            .arg(source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{cc}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn uart_example_header_matches_the_export() {
    use aoclang_cli::header_export::{extract_no_mangle_c_fns, render_c_header_with_warnings};
    use aoclang_core::{CompileOptions, EntryMode, compile_with_options_and_entry, meta::AocMeta};
    let mut opts = CompileOptions::nostd_default();
    opts.entry_mode = EntryMode::Lib;
    opts.alloc = false;
    let source = include_str!("../../examples/05_nostd_driver/src/lib.aoc");
    let artifact = compile_with_options_and_entry("uart_drv", source, &opts, None).unwrap();
    let meta = AocMeta::from_json(artifact.aocmeta.as_ref().unwrap()).unwrap();
    let exports = extract_no_mangle_c_fns(&artifact.rust_code);
    let rendered = render_c_header_with_warnings("uart_drv", &meta, Some(&exports));
    assert!(
        rendered.warnings.is_empty(),
        "uart_drv must produce zero header warnings: {:?}",
        rendered.warnings
    );
    assert_eq!(
        rendered.content,
        include_str!("../../examples/05_nostd_driver/include/uart_drv.h")
    );
}

#[test]
fn exported_header_with_unsupported_fields_warns_and_compiles_cleanly_in_c11() {
    let dir = temp_dir("header_opaque_c11");
    let proj = dir.join("opaque_lib");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
lib = \"src/lib.aoc\"

[package]
name = \"opaque_lib\"
version = \"0.1.0\"

[codegen]
crate_type = \"staticlib\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/lib.aoc"),
        "\
@repr(C)
pub struct WithOpt:
    pub val: i32?

@repr(C)
pub struct ValidHolder:
    pub ptr: *const WithOpt
    pub count: u32

@no_mangle
pub extern \"C\" fn holder_count(h: ValidHolder) -> u32:
    return h.count

@no_mangle
pub extern \"C\" fn bad_opt_export(x: i32?) -> i32:
    return match x:
        v => v
        null => 0
",
    )
    .unwrap();

    let build = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "build failed:\nstderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let stderr = String::from_utf8_lossy(&build.stderr);
    assert!(
        stderr.contains("предупреждение") && stderr.contains("WithOpt"),
        "expected WithOpt warning on stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("bad_opt_export"),
        "expected bad_opt_export warning on stderr:\n{stderr}"
    );

    let proj_header = proj.join("include/opaque_lib.h");
    let h_text = fs::read_to_string(&proj_header).unwrap();
    assert!(!h_text.contains("#error"), "{h_text}");
    assert!(
        h_text.contains("typedef struct WithOpt WithOpt; /* opaque:"),
        "{h_text}"
    );
    assert!(h_text.contains("const WithOpt* ptr;"), "{h_text}");
    assert!(
        h_text.contains("uint32_t holder_count(ValidHolder h);"),
        "{h_text}"
    );
    assert!(!h_text.contains("bad_opt_export"), "{h_text}");

    check_c11(&proj_header);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn c_ffi_project_with_bindgen_cc_packed_nonnull_and_trampoline_runs_offline() {
    let dir = temp_dir("c_ffi_e2e");
    let proj = dir.join("c_bridge_app");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::create_dir_all(proj.join("csrc")).unwrap();

    fs::write(
        proj.join("csrc/native.h"),
        "\
#ifndef NATIVE_H
#define NATIVE_H
#include <stdint.h>

int32_t c_add_scaled(int32_t a, int32_t b);
int32_t c_sum_pair(const int32_t* ptr);
#endif
",
    )
    .unwrap();
    fs::write(
        proj.join("csrc/native.c"),
        "\
#include \"native.h\"

int32_t c_add_scaled(int32_t a, int32_t b) {
    return a * 10 + b;
}

int32_t c_sum_pair(const int32_t* ptr) {
    if (!ptr) return -1;
    return *ptr + 5;
}
",
    )
    .unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[package]
name = \"c_bridge_app\"
version = \"0.1.0\"

[c-dependencies.native]
headers = [\"csrc/native.h\"]
sources = [\"csrc/native.c\"]
include_dirs = [\"csrc\"]
",
    )
    .unwrap();

    fs::write(
        proj.join("src/main.aoc"),
        "\
import c::native

@repr(packed)
pub struct PackedPair:
    pub tag: u8
    pub value: i32

@no_mangle
pub extern \"C\" fn aoc_trampoline(x: i32) -> i32:
    return x + 100

fn main():
    p = PackedPair { tag: 7, value: 35 }
    v = p.value
    four: i32 = 4
    seven: i32 = 7
    res: i32 = 0
    cb_val: i32 = 0
    unsafe:
        res = native::c_add_scaled(four, v)
        cb_val = aoc_trampoline(seven)
    nn: NonNull<i32>? = NonNull::new(0 as *mut i32)
    nn_tag = 1 if nn != null else 0
    print(res, nn_tag, cb_val)
",
    )
    .unwrap();

    let emit = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["emit"])
        .output()
        .unwrap();
    assert!(
        emit.status.success(),
        "C FFI emit failed:\nstderr: {}",
        String::from_utf8_lossy(&emit.stderr)
    );
    let emitted = String::from_utf8_lossy(&emit.stdout);
    assert!(emitted.contains("#[repr(packed)]"), "{emitted}");
    // A packed field is copied by value without borrowing an unaligned place.
    assert!(emitted.contains("{ (v_p).value }"), "{emitted}");
    assert!(
        !emitted.contains("addr_of!") && !emitted.contains("read_unaligned()"),
        "{emitted}"
    );
    assert!(
        emitted.contains("extern \"C\" fn aoc_trampoline"),
        "{emitted}"
    );
    assert!(emitted.contains("NonNull::new"), "{emitted}");

    let c_ffi_cached = aoclang_rustmeta::find_cached_crate_root("bindgen", &[]).is_some()
        && aoclang_rustmeta::find_cached_crate_root("cc", &[]).is_some();

    if c_ffi_cached && tools::c_compiler().is_some() {
        let run = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .args(["run"])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "C FFI offline build/run failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "75 0 107");

        let build_rs = fs::read_to_string(proj.join(".aocbuild/build.rs")).unwrap();
        assert!(
            build_rs.contains("bindgen::Builder::default()"),
            "{build_rs}"
        );
        assert!(build_rs.contains(".use_core()"), "{build_rs}");
        assert!(
            build_rs.contains(".ctypes_prefix(\"core::ffi\")"),
            "{build_rs}"
        );
        assert!(build_rs.contains(".layout_tests(false)"), "{build_rs}");
        assert!(build_rs.contains("cc::Build::new()"), "{build_rs}");
        assert!(build_rs.contains("cargo:rerun-if-changed="), "{build_rs}");

        let gen_toml = fs::read_to_string(proj.join(".aocbuild/Cargo.toml")).unwrap();
        assert!(gen_toml.contains("[build-dependencies]"), "{gen_toml}");
        assert!(gen_toml.contains("bindgen ="), "{gen_toml}");
        assert!(gen_toml.contains("cc ="), "{gen_toml}");
    } else {
        let mf = aoclang_cli::manifest::load_manifest(&proj.join("aoclang.toml")).unwrap();
        let entry = proj.join("src/main.aoc");
        let build_rs = render_build_rs(
            Some(&proj.join("aoclang.toml")),
            Some(&mf),
            CompileProfile::Core,
            &proj,
            &entry,
            &[],
        );
        assert!(
            build_rs.contains("bindgen::Builder::default()"),
            "{build_rs}"
        );
        assert!(build_rs.contains(".use_core()"), "{build_rs}");
        assert!(
            build_rs.contains(".ctypes_prefix(\"core::ffi\")"),
            "{build_rs}"
        );
        assert!(build_rs.contains(".layout_tests(false)"), "{build_rs}");
        assert!(build_rs.contains("cc::Build::new()"), "{build_rs}");
        assert!(build_rs.contains("cargo:rerun-if-changed="), "{build_rs}");

        let (_, bdeps) = render_ffi_cargo_sections(Some(&mf), CompileProfile::Core);
        assert!(bdeps.contains("[build-dependencies]"), "{bdeps}");
        assert!(bdeps.contains("bindgen ="), "{bdeps}");
        assert!(bdeps.contains("cc ="), "{bdeps}");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn exported_c_header_compiles_cleanly_with_system_clang() {
    let dir = temp_dir("header_clang");
    let proj = dir.join("mylib");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
lib = \"src/lib.aoc\"

[package]
name = \"mylib\"
version = \"0.1.0\"

[codegen]
crate_type = \"staticlib\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/lib.aoc"),
        "\
@repr(C)
pub enum Mode:
    Fast
    Safe

@repr(C)
pub struct Vec2i:
    pub x: i32
    pub y: i32

@repr(C, packed)
pub union Packed:
    a: u32
    b: u8

@repr(C, packed(2))
pub struct Pack2:
    a: u8
    b: u32

@repr(C)
pub struct Container:
    pub parts: [Pack2; 2]
    pub next: *mut Container

@repr(C, align(32))
pub struct Aligned:
    a: u8

@repr(C)
pub bitfield Wide(u128):
    top: u128 : 128

@no_mangle
pub extern \"C\" fn vec2_dot(a: Vec2i, b: Vec2i) -> i32:
    return a.x * b.x + a.y * b.y
",
    )
    .unwrap();

    let build = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "lib build failed:\nstderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let build_header = proj.join(".aocbuild/include/mylib.h");
    let proj_header = proj.join("include/mylib.h");
    assert!(
        build_header.is_file(),
        "expected {}",
        build_header.display()
    );
    assert!(proj_header.is_file(), "expected {}", proj_header.display());

    let h_text = fs::read_to_string(&proj_header).unwrap();
    assert!(h_text.contains("typedef enum Mode"), "{h_text}");
    assert!(h_text.contains("typedef struct Vec2i"), "{h_text}");
    assert!(
        h_text.contains("int32_t vec2_dot(Vec2i a, Vec2i b);"),
        "{h_text}"
    );

    let probe = proj.join("layout.c");
    fs::write(&probe, r#"#include "include/mylib.h"
_Static_assert(sizeof(Packed) == 4 && _Alignof(Packed) == 1, "packed union");
_Static_assert(offsetof(Packed, b) == 0, "union offset");
_Static_assert(sizeof(Pack2) == 6 && _Alignof(Pack2) == 2, "packed(2)");
_Static_assert(offsetof(Pack2, b) == 2, "packed(2) field offset");
_Static_assert(offsetof(Container, next) >= sizeof(Pack2) * 2, "nested array and self pointer");
_Static_assert(sizeof(Aligned) == 32 && _Alignof(Aligned) == 32, "explicit alignment");
_Static_assert(sizeof(Wide) == 16 && _Alignof(Wide) == _Alignof(unsigned __int128), "128-bit bitfield");
"#).unwrap();
    check_c11(&probe);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn import_rust_serde_json_builds_and_runs_offline_via_rustmeta() {
    let dir = temp_dir("rust_serde_json");
    let proj = dir.join("json_app");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[package]
name = \"json_app\"
version = \"0.1.0\"

[rust-dependencies]
serde_json = \"1.0\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/main.aoc"),
        "\
import rust::serde_json

fn main():
    v = serde_json::json!({\"answer\": 42})
    print(v.to_string())
",
    )
    .unwrap();

    let run = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["run"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "serde_json run failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "{\"answer\":42}"
    );

    let cache_dir = proj.join(".aocbuild/rustmeta");
    let has_cache = fs::read_dir(&cache_dir)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("serde_json-"));
    assert!(
        has_cache,
        "ожидался файл кэша serde_json в {}",
        cache_dir.display()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cpp_bridge_crt_cxxstdlib_and_cranelift_synthesis_snapshots() {
    let dir = temp_dir("cpp_synth");
    let mf: AocManifest = toml::from_str(
        "\
lang_edition = \"1\"
profile = \"core\"

[package]
name = \"cpp_app\"
version = \"0.1.0\"

[codegen]
backend = \"cranelift\"
crt = \"static\"
cxx_stdlib = \"libc++\"

[cpp-dependencies.engine]
bridge = \"cxx\"
headers = [\"include/engine.hpp\"]
sources = [\"src/engine.cpp\"]
include_dirs = [\"include\"]
exceptions = true
",
    )
    .unwrap();

    let (deps, bdeps) = render_ffi_cargo_sections(Some(&mf), CompileProfile::Core);
    assert!(deps.contains("cxx = \"1.0\""), "{deps}");
    assert!(bdeps.contains("cxx-build = \"1.0\""), "{bdeps}");

    let entry = dir.join("src/main.aoc");
    let build_rs = render_build_rs(None, Some(&mf), CompileProfile::Core, &dir, &entry, &[]);
    assert!(build_rs.contains("cxx_build::bridge"), "{build_rs}");
    assert!(
        build_rs.contains("cpp_set_stdlib(\"libc++\")"),
        "{build_rs}"
    );
    assert!(
        build_rs.contains("println!(\"cargo:rustc-link-lib={}\", \"libc++\")"),
        "{build_rs}"
    );
    assert!(build_rs.contains("static_crt(true)"), "{build_rs}");
    assert!(
        build_rs.contains("cargo:rerun-if-env-changed=CXXSTDLIB"),
        "{build_rs}"
    );

    // no_std переключает C++ на ручной extern "C" shim без cxx_build
    let build_rs_nostd = render_build_rs(None, Some(&mf), CompileProfile::NoStd, &dir, &entry, &[]);
    assert!(
        !build_rs_nostd.contains("cxx_build::bridge"),
        "{build_rs_nostd}"
    );
    assert!(
        build_rs_nostd.contains("cc::Build::new()"),
        "{build_rs_nostd}"
    );
    assert!(
        build_rs_nostd.contains("cpp_build.cpp(true)"),
        "{build_rs_nostd}"
    );

    let cfg_dev = render_cargo_config(&CargoConfigInputs {
        profile: CompileProfile::Core,
        is_release: false,
        target_arch: "x86_64".to_string(),
        backend: mf.codegen.backend.clone(),
        crt: mf.crt_policy().map(str::to_string),
        use_sccache: true,
        linker: Some(LinkerKind::Mold),
    })
    .unwrap();
    assert!(
        cfg_dev.contains("codegen-backend = \"cranelift\""),
        "{cfg_dev}"
    );
    assert!(cfg_dev.contains("+crt-static"), "{cfg_dev}");
    assert!(cfg_dev.contains("-fuse-ld=mold"), "{cfg_dev}");
    assert!(cfg_dev.contains("rustc-wrapper = \"sccache\""), "{cfg_dev}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn aocmap_persists_and_maps_shadowed_variables_in_rustc_diagnostics() {
    let dir = temp_dir("aocmap_e2e");
    let proj = dir.join("shadow_app");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[package]
name = \"shadow_app\"
version = \"0.1.0\"
",
    )
    .unwrap();
    fs::write(
        proj.join("src/main.aoc"),
        "\
fn main():
    x = 10
    x = 20
    print(x)
",
    )
    .unwrap();

    let build = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let map_path = proj.join(".aocbuild/main.aocmap");
    assert!(map_path.is_file(), "ожидался {}", map_path.display());
    let raw_map = fs::read_to_string(&map_path).unwrap();
    let parsed_map = AocMap::from_json(&raw_map).unwrap();

    // Находим запись о затенённой переменной `x` и имитируем JSON-ошибку rustc на её спане.
    let x_entries: Vec<_> = parsed_map
        .symbols
        .iter()
        .filter(|s| {
            matches!(
                &s.origin,
                aoclang_core::map::SymbolOrigin::UserBinding { aoc_name, .. } if aoc_name == "x"
            )
        })
        .collect();
    assert!(
        !x_entries.is_empty(),
        "в .aocmap должны присутствовать привязки переменной x: {:?}",
        parsed_map.symbols
    );
    let target_sym = x_entries.last().unwrap();
    let span_for_sym = parsed_map.spans.last().unwrap();
    let fake_rustc = format!(
        "{{\"reason\":\"compiler-message\",\"message\":{{\"level\":\"error\",\"message\":\"cannot assign twice to `{}` with `__ctx`\",\"spans\":[{{\"file_name\":\"src/bin/main.rs\",\"byte_start\":{},\"byte_end\":{},\"line_start\":{},\"is_primary\":true,\"label\":\"used `{}`\"}}],\"children\":[]}}}}\n",
        target_sym.rs_name,
        target_sym.rs_start,
        target_sym.rs_end,
        span_for_sym.rs_line,
        target_sym.rs_name
    );
    let mapped = map_cargo_json_errors(&parsed_map, "src/main.aoc", &fake_rustc).unwrap();
    assert!(mapped.contains("src/main.aoc:"), "{mapped}");
    assert!(mapped.contains("«x»"), "{mapped}");
    assert!(!mapped.contains("__ctx"), "{mapped}");

    // End-to-end проверка реальной ошибки rustc: по умолчанию маппится через .aocmap,
    // а с `--verbose-rustc` выводит сырой stderr rustc.
    fs::write(
        proj.join("src/main.aoc"),
        "\
extern \"C\":
    fn missing_extern_sym(v: i32) -> i32

fn main():
    v = 123
    unsafe:
        _ = missing_extern_sym(v)
",
    )
    .unwrap();

    let mapped_fail = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(!mapped_fail.status.success());
    let mapped_stderr = String::from_utf8_lossy(&mapped_fail.stderr);
    assert!(
        mapped_stderr.contains("src/main.aoc:") && mapped_stderr.contains("ошибка:"),
        "ожидался маппинг rustc-ошибки в .aoc:\n{mapped_stderr}"
    );

    let raw_fail = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build", "--verbose-rustc"])
        .output()
        .unwrap();
    assert!(!raw_fail.status.success());
    let raw_stderr = String::from_utf8_lossy(&raw_fail.stderr);
    assert!(
        raw_stderr.contains("error: linking with") || raw_stderr.contains("error[E"),
        "с --verbose-rustc ожидался сырой вывод rustc:\n{raw_stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn staticlib_with_entry_and_repr_u8_enum_and_nullable_nonnull_builds_cleanly() {
    let dir = temp_dir("staticlib_entry_m2_m1");
    let proj = dir.join("cabi_lib");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/lib.aoc\"

[package]
name = \"cabi_lib\"
version = \"0.1.0\"

[codegen]
crate_type = \"staticlib\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/lib.aoc"),
        "\
@repr(u8)
pub enum Kind:
    Alpha
    Beta

@no_mangle
pub extern \"C\" fn pick_ptr(k: Kind, p: NonNull<i32>?) -> NonNull<i32>?:
    if k == Kind::Alpha:
        return p
    return null
",
    )
    .unwrap();

    let build = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "staticlib build failed:\nstderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let gen_toml = fs::read_to_string(proj.join(".aocbuild/Cargo.toml")).unwrap();
    assert!(gen_toml.contains("[lib]"), "{gen_toml}");
    assert!(
        gen_toml.contains("crate-type = [\"staticlib\"]"),
        "{gen_toml}"
    );
    assert!(proj.join(".aocbuild/src/lib.rs").is_file());

    let proj_header = proj.join("include/cabi_lib.h");
    assert!(proj_header.is_file());
    let h_text = fs::read_to_string(&proj_header).unwrap();
    assert!(h_text.contains("/* @repr(u8) */"), "{h_text}");
    assert!(h_text.contains("typedef uint8_t Kind;"), "{h_text}");
    assert!(
        h_text.contains("int32_t* pick_ptr(Kind k, int32_t* p);"),
        "{h_text}"
    );

    check_c11(&proj_header);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_rustc_error_on_shadowed_x_is_mapped_via_aocmap() {
    let dir = temp_dir("shadowed_rustc_e2e");
    let proj = dir.join("shadow_diag");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[package]
name = \"shadow_diag\"
version = \"0.1.0\"

[rust-dependencies]
serde_json = \"1.0\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/main.aoc"),
        "\
import rust::std::sync

fn first():
    x = 10
    print(x)

fn main():
    first()
    x = sync::Mutex::new(10)
    g = x.lock()
    x = sync::Mutex::new(20)
    print(g.is_ok())
",
    )
    .unwrap();

    let build = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build"])
        .output()
        .unwrap();
    assert!(!build.status.success(), "expected rustc failure");
    let stderr = String::from_utf8_lossy(&build.stderr);
    assert!(
        stderr.contains("src/main.aoc:") && stderr.contains("ошибка:"),
        "expected mapped .aoc error:\n{stderr}"
    );
    assert!(
        stderr.contains("«x» (объявлена в строке 9)"),
        "expected shadowed x disambiguation in real rustc diagnostic:\n{stderr}"
    );
    assert!(
        !stderr.contains("v_x"),
        "internal Rust identifier v_x must not leak:\n{stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}
