mod tools;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

fn aoclangc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoclangc"))
}

fn workspace_runtime_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("aoclang")
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "aoclang_m4a_cli_{tag}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn crates_cached(names: &[&str]) -> bool {
    names
        .iter()
        .all(|n| aoclang_rustmeta::find_cached_crate_root(n, &[]).is_some())
}

fn has_wasm_std() -> bool {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = Command::new(rustc)
        .args([
            "--print",
            "target-libdir",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .output()
        .expect("run rustc");
    out.status.success()
        && fs::read_dir(String::from_utf8_lossy(&out.stdout).trim()).is_ok_and(|mut entries| {
            entries.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("libstd-")))
        })
}

#[test]
fn sys_tokio_clap_bytes_forbid_unsafe_and_c_ffi_e2e() {
    // Part 1: Pure safe Core app (`forbid_unsafe_in_app = true`, `max_single_alloc_bytes = "unlimited"`,
    // `tokio` + `clap` + `bytes` + graceful shutdown + musl/windows target config & release profile).
    let dir = temp_dir("sys_safe");
    let proj = dir.join("sys_safe_app");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
[package]
name = \"sys_safe_app\"
version = \"0.1.0\"
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[codegen]
forbid_unsafe_in_app = true
max_single_alloc_bytes = \"unlimited\"

[profile.release]
lto = \"thin\"
strip = \"symbols\"
opt-level = 3
codegen-units = 1
panic = \"abort\"

[targets.x86_64-unknown-linux-musl]
crt = \"static\"

[targets.x86_64-pc-windows-msvc]
crt = \"dynamic\"

[rust-dependencies]
tokio = { version = \"1.48\", features = [\"full\"] }
clap = \"4.6\"
bytes = \"1.12\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/main.aoc"),
        "\
import rust::tokio
import rust::clap
import rust::bytes

@tokio::main
async fn main():
    cmd = clap::Command::new(\"sys_safe_app\".as_str()).arg(clap::Arg::new(\"graceful\".as_str()).long(\"graceful\".as_str()).action(clap::ArgAction::SetTrue))
    args = [\"sys_safe_app\".as_str(), \"--graceful\".as_str()]
    matches = cmd.get_matches_from(args)
    graceful = matches.get_flag(\"graceful\".as_str())

    payload = bytes::Bytes::from_static(\"HELLO_BYTES\".as_bytes())
    payload_len = payload.len()

    tx, rx = tokio::sync::watch::channel(false)
    _sent = tx.send(true)
    rx.changed().await.unwrap()
    done = rx.borrow().clone()

    print(graceful, payload_len, done)
",
    )
    .unwrap();

    if crates_cached(&["tokio", "clap", "bytes"]) {
        let out = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["run", "--release"])
            .output()
            .expect("run sys_safe_app");
        assert!(
            out.status.success(),
            "sys_safe_app failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("true 11 true"),
            "unexpected stdout: {stdout}"
        );

        let generated_rs = fs::read_to_string(proj.join(".aocbuild/src/bin/main.rs")).unwrap();
        assert!(
            generated_rs.contains("#![forbid(unsafe_code)]"),
            "expected #![forbid(unsafe_code)] in generated Rust:\n{generated_rs}"
        );
        assert!(
            generated_rs.contains("#[tokio::main]")
                && generated_rs.contains("set_max_single_alloc_bytes(u64::MAX)"),
            "expected tokio::main and unlimited alloc sentinel:\n{generated_rs}"
        );

        let generated_cargo = fs::read_to_string(proj.join(".aocbuild/Cargo.toml")).unwrap();
        assert!(
            generated_cargo.contains("[profile.release]")
                && generated_cargo.contains("lto = \"thin\"")
                && generated_cargo.contains("strip = \"symbols\"")
                && generated_cargo.contains("panic = \"abort\""),
            "expected [profile.release] in .aocbuild/Cargo.toml:\n{generated_cargo}"
        );

        let cargo_cfg = fs::read_to_string(proj.join(".aocbuild/.cargo/config.toml")).unwrap();
        assert!(
            cargo_cfg.contains("[target.x86_64-unknown-linux-musl]")
                && cargo_cfg.contains("+crt-static")
                && cargo_cfg.contains("[target.x86_64-pc-windows-msvc]")
                && cargo_cfg.contains("-crt-static"),
            "expected musl static and windows-msvc dynamic CRT in .cargo/config.toml:\n{cargo_cfg}"
        );
    } else {
        let emit = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["emit"])
            .output()
            .expect("emit sys_safe_app");
        assert!(
            emit.status.success(),
            "sys_safe_app emit failed:\nstderr:\n{}",
            String::from_utf8_lossy(&emit.stderr)
        );
        let generated_rs = String::from_utf8_lossy(&emit.stdout);
        assert!(
            generated_rs.contains("#![forbid(unsafe_code)]"),
            "expected #![forbid(unsafe_code)] in generated Rust:\n{generated_rs}"
        );
        assert!(
            generated_rs.contains("#[tokio::main]")
                && generated_rs.contains("set_max_single_alloc_bytes(u64::MAX)"),
            "expected tokio::main and unlimited alloc sentinel:\n{generated_rs}"
        );

        let mf = aoclang_cli::manifest::load_manifest(&proj.join("aoclang.toml")).unwrap();
        let release_toml = aoclang_cli::targets_sys::render_release_profile_toml(Some(&mf));
        assert!(
            release_toml.contains("[profile.release]")
                && release_toml.contains("lto = \"thin\"")
                && release_toml.contains("strip = \"symbols\"")
                && release_toml.contains("panic = \"abort\""),
            "expected [profile.release]:\n{release_toml}"
        );
        let cargo_cfg = aoclang_cli::targets_sys::render_sys_target_configs(Some(&mf));
        assert!(
            cargo_cfg.contains("[target.x86_64-unknown-linux-musl]")
                && cargo_cfg.contains("+crt-static")
                && cargo_cfg.contains("[target.x86_64-pc-windows-msvc]")
                && cargo_cfg.contains("-crt-static"),
            "expected musl static and windows-msvc dynamic CRT:\n{cargo_cfg}"
        );
    }

    // Part 2: C static library FFI + tokio + clap + bytes + graceful Notify shutdown
    let ffi_proj = dir.join("sys_c_ffi_app");
    fs::create_dir_all(ffi_proj.join("src")).unwrap();
    fs::create_dir_all(ffi_proj.join("csrc")).unwrap();
    fs::write(
        ffi_proj.join("csrc/syslib.h"),
        "#ifndef SYSLIB_H\n#define SYSLIB_H\n#include <stdint.h>\nint32_t sys_c_checksum(int32_t seed, int32_t len);\n#endif\n",
    )
    .unwrap();
    fs::write(
        ffi_proj.join("csrc/syslib.c"),
        "#include \"syslib.h\"\nint32_t sys_c_checksum(int32_t seed, int32_t len) { return seed * 100 + len; }\n",
    )
    .unwrap();
    fs::write(
        ffi_proj.join("aoclang.toml"),
        "\
[package]
name = \"sys_c_ffi_app\"
version = \"0.1.0\"
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[c-dependencies.syslib]
headers = [\"csrc/syslib.h\"]
sources = [\"csrc/syslib.c\"]
include_dirs = [\"csrc\"]

[rust-dependencies]
tokio = { version = \"1.48\", features = [\"full\"] }
clap = \"4.6\"
bytes = \"1.12\"
",
    )
    .unwrap();
    fs::write(
        ffi_proj.join("src/main.aoc"),
        "\
import c::syslib
import rust::tokio
import rust::clap
import rust::bytes

@tokio::main
async fn main():
    cmd = clap::Command::new(\"sys_c_ffi_app\".as_str()).arg(clap::Arg::new(\"ffi\".as_str()).long(\"ffi\".as_str()).action(clap::ArgAction::SetTrue))
    matches = cmd.get_matches_from([\"sys_c_ffi_app\".as_str(), \"--ffi\".as_str()])
    ffi_ok = matches.get_flag(\"ffi\".as_str())
    frame = bytes::Bytes::from_static(\"FRAME\".as_bytes())
    n = frame.len() as i32
    seed: i32 = 7
    csum: i32 = 0
    unsafe:
        csum = syslib::sys_c_checksum(seed, n)
    tx, rx = tokio::sync::watch::channel(0)
    _s = tx.send(csum as i64)
    rx.changed().await.unwrap()
    val = rx.borrow().clone()
    print(ffi_ok, val)
",
    )
    .unwrap();

    if crates_cached(&["tokio", "clap", "bytes", "bindgen", "cc"]) && tools::c_compiler().is_some()
    {
        let out2 = Command::new(aoclangc_bin())
            .current_dir(&ffi_proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["run"])
            .output()
            .expect("run sys_c_ffi_app");
        assert!(
            out2.status.success(),
            "sys_c_ffi_app failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out2.stdout),
            String::from_utf8_lossy(&out2.stderr)
        );
        let stdout2 = String::from_utf8_lossy(&out2.stdout);
        assert!(
            stdout2.contains("true 705"),
            "expected true 705 in stdout: {stdout2}"
        );
    } else {
        let emit2 = Command::new(aoclangc_bin())
            .current_dir(&ffi_proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["emit"])
            .output()
            .expect("emit sys_c_ffi_app");
        assert!(
            emit2.status.success(),
            "sys_c_ffi_app emit failed:\nstderr:\n{}",
            String::from_utf8_lossy(&emit2.stderr)
        );
        let rs2 = String::from_utf8_lossy(&emit2.stdout);
        assert!(rs2.contains("#[tokio::main]"), "{rs2}");
        assert!(rs2.contains("sys_c_checksum"), "{rs2}");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn desktop_winit_typecheck_windows_subsystem_mvu_and_bundle_e2e() {
    let dir = temp_dir("desktop");
    let proj = dir.join("desk_app");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
[package]
name = \"desk_app\"
version = \"0.2.0\"
lang_edition = \"1\"
profile = \"core\"
entry = \"src/main.aoc\"

[targets.x86_64-pc-windows-msvc]
subsystem = \"windows\"
bundle_id = \"org.aoclang.deskapp\"
publisher = \"AoCLang Contributors\"

[targets.linux]
categories = \"Utility;\"
comment = \"Desktop MVU Demo\"

[targets.aarch64-apple-darwin]
bundle_id = \"org.aoclang.deskapp\"
high_dpi = true

[rust-dependencies]
winit = \"0.30\"
",
    )
    .unwrap();

    // Compiles against real winit 0.30 + exercises reentrant LocalFuncN MVU state update without RefCell
    fs::write(
        proj.join("src/main.aoc"),
        "\
import rust::winit

struct MvuState:
    counter: i64

fn winit_window_title_smoke() -> str:
    attrs = winit::window::WindowAttributes::default().with_title(\"AoC Desktop\")
    return attrs.title.clone()

fn main():
    st = MvuState { counter: 10 }
    inc = 5
    add_fn = (n) => n + inc
    dispatch = (cur) => MvuState { counter: add_fn(cur.counter) }
    st2 = dispatch(st)
    title = winit_window_title_smoke()
    print(title, st2.counter)
",
    )
    .unwrap();

    // Build & run offline when winit is cached; otherwise verify emitted Rust codegen directly.
    let generated_rs = if crates_cached(&["winit"]) {
        let out = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["run"])
            .output()
            .expect("run desk_app");
        assert!(
            out.status.success(),
            "desk_app failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("AoC Desktop 15"),
            "expected AoC Desktop 15 in stdout: {stdout}"
        );
        fs::read_to_string(proj.join(".aocbuild/src/bin/main.rs")).unwrap()
    } else {
        let emit = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["emit"])
            .output()
            .expect("emit desk_app");
        assert!(
            emit.status.success(),
            "desk_app emit failed:\nstderr:\n{}",
            String::from_utf8_lossy(&emit.stderr)
        );
        String::from_utf8_lossy(&emit.stdout).into_owned()
    };
    assert!(
        generated_rs
            .contains("#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]"),
        "expected windows_subsystem attribute:\n{generated_rs}"
    );
    assert!(
        !generated_rs.contains("RefCell"),
        "MVU closure must not use RefCell:\n{generated_rs}"
    );

    // Verify `aoclangc bundle --target all -o dist` generates all desktop manifests
    let dist_dir = dir.join("dist");
    let bundle_out = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["bundle", "--target", "all", "-o"])
        .arg(&dist_dir)
        .output()
        .expect("run bundle");
    assert!(
        bundle_out.status.success(),
        "bundle failed:\n{}",
        String::from_utf8_lossy(&bundle_out.stderr)
    );

    let plist =
        fs::read_to_string(dist_dir.join("macos/desk_app.app/Contents/Info.plist")).unwrap();
    assert!(plist.contains("org.aoclang.deskapp") && plist.contains("NSHighResolutionCapable"));
    assert!(dist_dir.join("macos/package_dmg.sh").is_file());

    let rc = fs::read_to_string(dist_dir.join("windows/desk_app.rc")).unwrap();
    assert!(rc.contains("desk_app") && rc.contains("AoCLang Contributors"));
    let wxs = fs::read_to_string(dist_dir.join("windows/desk_app.wxs")).unwrap();
    assert!(wxs.contains("<Wix") && wxs.contains("desk_app.exe"));
    assert!(dist_dir.join("windows/desk_app.exe.manifest").is_file());

    let desktop =
        fs::read_to_string(dist_dir.join("linux/desk_app.AppDir/desk_app.desktop")).unwrap();
    assert!(desktop.contains("[Desktop Entry]") && desktop.contains("Categories=Utility;"));
    assert!(dist_dir.join("linux/desk_app.AppDir/AppRun").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn web_fullstack_taint_rejection_and_axum_wasm_binary_audit_e2e() {
    let dir = temp_dir("fullstack");
    let proj = dir.join("web_app");
    fs::create_dir_all(proj.join("src")).unwrap();

    fs::write(
        proj.join("aoclang.toml"),
        "\
[package]
name = \"web_app\"
version = \"0.1.0\"
lang_edition = \"1\"
profile = \"core\"

[codegen]
json_i64 = \"string\"

[rust-dependencies]
serde = { version = \"1.0\", features = [\"derive\"] }
serde_json = \"1.0\"

[targets.server]
entry = \"src/server.aoc\"
features = [\"server\"]

[targets.server.rust-dependencies]
axum = \"0.8\"
tokio = { version = \"1.48\", features = [\"full\"] }

[targets.frontend]
entry = \"src/frontend.aoc\"
triple = \"wasm32-unknown-unknown\"
crate-type = \"cdylib\"
features = [\"frontend\"]

[targets.frontend.rust-dependencies]
wasm-bindgen = \"0.2\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/shared.aoc"),
        "\
@derive(Serialize, Deserialize)
pub struct RpcEvent:
    pub id: i64
    pub label: str

when target(feature = \"server\"):
    @server_only
    pub fn fetch_db_secret() -> str:
        return \"ULTRA_SECRET_DATABASE_URL_TOKEN\"
else:
    pub fn fetch_client_banner() -> str:
        return \"public-ui-banner\"
",
    )
    .unwrap();

    fs::write(
        proj.join("src/server.aoc"),
        "\
import ./shared
import rust::axum
import rust::tokio
import rust::serde_json

@tokio::main
async fn main():
    _secret = shared::fetch_db_secret()
    evt = shared::RpcEvent { id: 9007199254740993, label: \"srv\" }
    _encoded = serde_json::to_string(evt).unwrap()
    _svc = axum::Router::new().into_make_service()
    print(\"server-ready\")
",
    )
    .unwrap();

    fs::write(
        proj.join("src/frontend.aoc"),
        "\
import ./shared
import rust::wasm_bindgen
import rust::serde_json

@wasm_bindgen
pub fn render_event_json() -> str:
    banner = shared::fetch_client_banner()
    evt = shared::RpcEvent { id: 9007199254740993, label: banner }
    return serde_json::to_string(evt).unwrap()
",
    )
    .unwrap();

    // 1. Dry-run orchestration plan check
    let dry_out = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
        .args(["dev", "--fullstack", "--dry-run"])
        .output()
        .expect("dev --fullstack --dry-run");
    assert!(
        dry_out.status.success(),
        "dev --fullstack --dry-run failed:\n{}",
        String::from_utf8_lossy(&dry_out.stderr)
    );
    let dry_stdout = String::from_utf8_lossy(&dry_out.stdout);
    assert!(
        dry_stdout.contains("wasm32-unknown-unknown") && dry_stdout.contains("server"),
        "unexpected dry-run output: {dry_stdout}"
    );

    // Audit generated frontend Rust source unconditionally for zero server-only leaks
    let client_rs = fs::read_to_string(proj.join(".aocbuild/client/src/lib.rs")).unwrap();
    for forbidden in [
        "ULTRA_SECRET_DATABASE_URL_TOKEN",
        "fetch_db_secret",
        "axum::Router",
    ] {
        assert!(
            !client_rs.contains(forbidden),
            "server-only symbol {forbidden} leaked into generated frontend Rust!"
        );
    }
    assert!(
        client_rs.contains("public-ui-banner"),
        "expected frontend string in generated frontend Rust"
    );

    // 2 & 3. Real `--check-only` + release `.wasm` binary audit when external crates are cached
    if has_wasm_std() && crates_cached(&["axum", "tokio", "wasm-bindgen"]) {
        let check_out = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
            .args(["dev", "--fullstack", "--check-only"])
            .output()
            .expect("dev --fullstack --check-only");
        assert!(
            check_out.status.success(),
            "dev --fullstack --check-only failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&check_out.stdout),
            String::from_utf8_lossy(&check_out.stderr)
        );

        let client_manifest = proj.join(".aocbuild/client/Cargo.toml");
        let wasm_build = Command::new("cargo")
            .args([
                "build",
                "--offline",
                "--release",
                "--target",
                "wasm32-unknown-unknown",
                "--manifest-path",
            ])
            .arg(&client_manifest)
            .output()
            .expect("build wasm32 client");
        assert!(
            wasm_build.status.success(),
            "wasm32 client release build failed:\n{}",
            String::from_utf8_lossy(&wasm_build.stderr)
        );

        let wasm_path = proj
            .join(".aocbuild/client/target/wasm32-unknown-unknown/release/web_app_frontend.wasm");
        let wasm_bytes = fs::read(&wasm_path).expect("read compiled .wasm");
        assert!(wasm_bytes.starts_with(b"\0asm"), "invalid wasm header");
        for forbidden in [
            b"ULTRA_SECRET_DATABASE_URL_TOKEN".as_slice(),
            b"fetch_db_secret".as_slice(),
            b"axum::Router".as_slice(),
        ] {
            assert!(
                !wasm_bytes.windows(forbidden.len()).any(|w| w == forbidden),
                "server-only artifact {:?} leaked into compiled .wasm!",
                String::from_utf8_lossy(forbidden)
            );
        }
        assert!(
            wasm_bytes
                .windows(b"public-ui-banner".len())
                .any(|w| w == b"public-ui-banner"),
            "expected frontend string in compiled .wasm"
        );
    }

    // 4. Negative check: leaky frontend touching @server_only / DATABASE_URL fails via CLI
    let leak_proj = dir.join("web_leak");
    fs::create_dir_all(leak_proj.join("src")).unwrap();
    fs::write(
        leak_proj.join("aoclang.toml"),
        fs::read_to_string(proj.join("aoclang.toml")).unwrap(),
    )
    .unwrap();
    fs::write(
        leak_proj.join("src/server.aoc"),
        "@tokio::main\nasync fn main():\n    print(\"ok\")\n",
    )
    .unwrap();
    fs::write(
        leak_proj.join("src/frontend.aoc"),
        "\
@server_only
fn secret_query() -> str:
    return \"DATABASE_URL=postgres://secret\"

pub fn leaked() -> str:
    return secret_query()
",
    )
    .unwrap();

    let leak_out = Command::new(aoclangc_bin())
        .current_dir(&leak_proj)
        .env("AOCLANG_RUNTIME_PATH", workspace_runtime_dir())
        .args(["dev", "--fullstack", "--check-only"])
        .output()
        .expect("run leaky dev --check-only");
    assert!(
        !leak_out.status.success(),
        "leaky frontend must fail cross-boundary taint check"
    );
    let leak_stderr = String::from_utf8_lossy(&leak_out.stderr);
    assert!(
        leak_stderr.contains("E_CROSS_BOUNDARY_LEAK"),
        "expected E_CROSS_BOUNDARY_LEAK in CLI stderr:\n{leak_stderr}"
    );

    let _ = fs::remove_dir_all(&dir);
}
