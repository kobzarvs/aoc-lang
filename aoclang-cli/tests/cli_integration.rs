use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn aoc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoc"))
}

fn aoclangc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoclangc"))
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "aoclang_cli_test_{}_{}_{}",
        tag,
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cold_build_resolves_relative_rust_dependency_before_generating_calls() {
    let dir = temp_dir("rust_dependency");
    let app = dir.join("app");
    let dependency = dir.join("measure");
    fs::create_dir_all(dependency.join("src")).unwrap();
    fs::create_dir_all(app.join("src")).unwrap();
    fs::write(
        dependency.join("Cargo.toml"),
        "[package]\nname = \"measure\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        dependency.join("src/lib.rs"),
        "pub fn doubled(value: &i64) -> i64 { *value * 2 }\n",
    )
    .unwrap();
    fs::write(app.join("aoclang.toml"), "[package]\nname = \"app\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n[rust-dependencies]\nmeasure = { path = \"../measure\" }\n").unwrap();
    fs::write(app.join("src/main.aoc"), "import rust::measure\nimport std::aoc::Grid\nfn main():\n    g = Grid(\"abc\")\n    print(measure::doubled(g.w))\n").unwrap();
    let run = Command::new(aoclangc_bin())
        .current_dir(&app)
        .env("CARGO_NET_OFFLINE", "true")
        .arg("run")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "6");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_valid_and_invalid_with_json_and_stdin() {
    let dir = temp_dir("check");
    let valid_path = dir.join("day01.aoc");
    fs::write(&valid_path, "part1:\n    print(1 + 2)\n").unwrap();

    let ok = Command::new(aoc_bin())
        .args(["check", "--json"])
        .arg(&valid_path)
        .output()
        .unwrap();
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "[]");

    let mut child = Command::new(aoc_bin())
        .args(["check", "--json", "--stdin", "day01.aoc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"part1:\n    print(missing_name)\n")
        .unwrap();
    let bad = child.wait_with_output().unwrap();
    assert_eq!(bad.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&bad.stdout);
    assert!(stdout.contains(r#""line":2"#), "{stdout}");
    assert!(stdout.contains(r#""col":11"#), "{stdout}");
    assert!(stdout.contains(r#""end_col":23"#), "{stdout}");
    assert!(stdout.contains("missing_name"), "{stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn aoclangc_init_core_build_run_test_and_aocbuild_layout() {
    let dir = temp_dir("aoclangc_core");
    let proj = dir.join("my_core_app");

    let init = Command::new(aoclangc_bin())
        .args(["init", "--profile", "core"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(
        init.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    assert!(proj.join("aoclang.toml").is_file());
    assert!(proj.join("src/main.aoc").is_file());

    // Добавим локальный модуль и тест (M2: явная сигнатура pub fn)
    fs::write(
        proj.join("src/helper.aoc"),
        "pub fn double(x: int) -> int:\n    return x * 2\n",
    )
    .unwrap();
    fs::write(
        proj.join("src/main.aoc"),
        "import ./helper\n\nfn main():\n    print(helper::double(21))\n\ntest \"helper doubles\":\n    assert helper::double(21) == 42\n",
    )
    .unwrap();

    let check = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["check"])
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let run = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["run"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");

    let test = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["test"])
        .output()
        .unwrap();
    assert!(
        test.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&test.stderr)
    );

    let gen_toml = fs::read_to_string(proj.join(".aocbuild/Cargo.toml")).unwrap();
    assert!(
        gen_toml.starts_with("# AUTO-GENERATED BY aoclangc — DO NOT EDIT"),
        "{gen_toml}"
    );
    assert!(gen_toml.contains("edition = \"2024\""), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-core"), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-alloc"), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-std"), "{gen_toml}");
    assert!(!gen_toml.contains("\naoclang ="), "{gen_toml}");
    assert!(proj.join(".aocbuild/main.aocmeta").is_file());
    let build_rs = fs::read_to_string(proj.join(".aocbuild/build.rs")).unwrap();
    assert!(build_rs.contains("cargo:rerun-if-changed="), "{build_rs}");
    assert!(build_rs.contains("helper.aoc"), "{build_rs}");

    for helper in [
        "import std::aoc::Grid\npub fn double(x: int) -> int:\n    g = Grid(\"ab\")\n    return x * g.w\n",
        "pub fn double(x: int) -> int:\n    g = std::aoc::Grid(\"ab\")\n    return x * g.w\n",
    ] {
        fs::write(proj.join("src/helper.aoc"), helper).unwrap();
        let run = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .arg("run")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
    }

    // Автономный .aoc без aoclang.toml по умолчанию использует CompileProfile::Aoc
    let standalone = temp_dir("standalone_default");
    let day = standalone.join("solo.aoc");
    fs::write(&day, "part1:\n    print(sum([1, 2, 3]))\n").unwrap();
    let solo_check = Command::new(aoc_bin())
        .current_dir(&standalone)
        .args(["check", "solo.aoc"])
        .output()
        .unwrap();
    assert!(
        solo_check.status.success(),
        "standalone aoc check failed: {}",
        String::from_utf8_lossy(&solo_check.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&standalone);
}

#[test]
fn aoclangc_init_no_std_check_and_emit() {
    let dir = temp_dir("aoclangc_nostd");
    let proj = dir.join("fw");

    let init = Command::new(aoclangc_bin())
        .args(["init", "--profile", "no_std"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(
        init.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let toml_text = fs::read_to_string(proj.join("aoclang.toml")).unwrap();
    assert!(toml_text.contains("profile = \"no_std\""), "{toml_text}");
    assert!(toml_text.contains("alloc = false"), "{toml_text}");

    let check = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["check"])
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let emit = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["emit"])
        .output()
        .unwrap();
    assert!(
        emit.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&emit.stderr)
    );
    let rust = String::from_utf8_lossy(&emit.stdout);
    assert!(rust.contains("NoStd"), "{rust}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn emit_outputs_generated_rust_source() {
    let dir = temp_dir("emit");
    let path = dir.join("day02.aoc");
    fs::write(&path, "part1:\n    print(42)\n").unwrap();

    let out = Command::new(aoc_bin())
        .args(["emit"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rust = String::from_utf8_lossy(&out.stdout);
    assert!(rust.contains("fn main()"), "{rust}");
    assert!(rust.contains("aoclang::rt::run_part"), "{rust}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_and_build_execute_native_binary_with_project_inputs() {
    let dir = temp_dir("run_build");
    let build_dir = dir.join("shared_build");
    let bin_dir = dir.join("src").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();

    fs::write(dir.join("day01.txt"), "10 20 30\n").unwrap();
    fs::write(dir.join("day01.test.txt"), "2 3 4\n").unwrap();
    fs::write(
        bin_dir.join("day01.aoc"),
        "common:\n    nums = input().nums()\n\npart1:\n    print(sum(nums))\n\npart2:\n    print(prod(nums))\n",
    )
    .unwrap();

    // Короткий вызов по имени дня из корня проекта (находит src/bin/day01.aoc и day01.txt)
    let out = Command::new(aoc_bin())
        .current_dir(&dir)
        .args(["run", "day01", "--build-dir"])
        .arg(&build_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "60\n6000\n");

    // Выбор части и тестового ввода
    let part2_test = Command::new(aoc_bin())
        .current_dir(&dir)
        .args([
            "run",
            "day01",
            "-p",
            "2",
            "-i",
            "day01.test.txt",
            "--build-dir",
        ])
        .arg(&build_dir)
        .output()
        .unwrap();
    assert!(
        part2_test.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&part2_test.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&part2_test.stdout), "24\n");

    // Сборка автономного бинарника через `aoc build -o`
    let exported = dir.join(format!("my_day01{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new(aoc_bin())
        .current_dir(&dir)
        .args(["build", "day01", "--build-dir"])
        .arg(&build_dir)
        .arg("-o")
        .arg(&exported)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(
        exported.is_file(),
        "бинарник не создан: {}",
        exported.display()
    );

    let direct = Command::new(&exported)
        .current_dir(&dir)
        .env("AOC_PART", "1")
        .output()
        .unwrap();
    assert!(direct.status.success());
    assert_eq!(String::from_utf8_lossy(&direct.stdout), "60\n");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn core_profile_release_uses_checked_overflow_and_result_try() {
    let dir = temp_dir("core_checked_release");
    let proj = dir.join("app");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\nprofile = \"core\"\n",
    )
    .unwrap();
    fs::write(
        proj.join("src/main.aoc"),
        r#"
fn parse_pos(x: int) -> Result<int, str>:
    if x < 0:
        return Err("negative")
    return Ok(x * 2)

fn use_pos(x: int) -> Result<int, str>:
    v = parse_pos(x)?
    return Ok(v + 1)

fn main():
    match use_pos(5):
        Ok(n) => print(n)
        Err(e) => print(e)
    match use_pos(-1):
        Ok(n) => print(n)
        Err(e) => print(e)
"#,
    )
    .unwrap();

    let ok_run = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["run", "--release"])
        .output()
        .unwrap();
    assert!(
        ok_run.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ok_run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok_run.stdout), "11\nnegative\n");

    // Checked overflow по умолчанию для Core даже в `--release`
    fs::write(
        proj.join("src/main.aoc"),
        "fn main():\n    x = 9223372036854775807\n    print(x + 1)\n",
    )
    .unwrap();
    let overflow_run = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["run", "--release"])
        .output()
        .unwrap();
    assert!(
        !overflow_run.status.success(),
        "Core в release обязан ловить переполнение i64:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&overflow_run.stdout),
        String::from_utf8_lossy(&overflow_run.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn core_profile_builtins_compile_and_run_without_aoclang_crate() {
    let dir = temp_dir("core_builtins_no_aoclang");
    let proj = dir.join("core_builtins");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\n[package]\nname = \"core_builtins\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        proj.join("src/main.aoc"),
        "\
fn main():
    xs = sorted([3, 1, 2])
    m = {\"a\": 10}
    r = 1..5
    n = int(\"42\")
    s = sum(xs) + sum(r)
    _ = dbg(\"ok=\", s)
    print(xs[0], m[\"a\"], n, s)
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
        "Core builtins run failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "ok=161 10 42 16"
    );

    let gen_toml = fs::read_to_string(proj.join(".aocbuild/Cargo.toml")).unwrap();
    assert!(!gen_toml.contains("\naoclang ="), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-core"), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-alloc"), "{gen_toml}");
    assert!(gen_toml.contains("aoclang-rt-std"), "{gen_toml}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_emit_and_fullstack_dry_run_resolve_exact_pinned_rust_dependency_version() {
    let dir = temp_dir("k03_pinned_version");
    let vendor = dir.join("vendor");
    let cargo_home = dir.join("cargo-home");
    let reg_crate = cargo_home.join("registry/src/index.crates.io-0000000000000000/probe-1.0.1");
    let vendored_crate = vendor.join("probe-1.0.0");
    fs::create_dir_all(vendored_crate.join("src")).unwrap();
    fs::create_dir_all(reg_crate.join("src")).unwrap();
    fs::create_dir_all(&cargo_home).unwrap();

    fs::write(
        vendored_crate.join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        vendored_crate.join("src/lib.rs"),
        "pub fn measure(value: &i64) -> i64 { *value * 10 }\n",
    )
    .unwrap();
    fs::write(
        vendored_crate.join(".cargo-checksum.json"),
        "{\"files\":{}}\n",
    )
    .unwrap();

    // Newer version in registry cache has 2 by-value parameters instead of 1 borrowed parameter.
    fs::write(
        reg_crate.join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"1.0.1\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        reg_crate.join("src/lib.rs"),
        "pub fn measure(value: i64, extra: i64) -> i64 { value + extra }\n",
    )
    .unwrap();

    let vendor_toml = vendor.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        cargo_home.join("config.toml"),
        format!(
            "[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n\
             [source.vendored-sources]\ndirectory = \"{vendor_toml}\"\n"
        ),
    )
    .unwrap();

    let proj = dir.join("app");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nlang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\n[rust-dependencies]\nprobe = \"=1.0.0\"\n",
    )
    .unwrap();

    // 1. `check` must catch arity mismatch against pinned probe 1.0.0 (not cached 1.0.1).
    fs::write(
        proj.join("src/main.aoc"),
        "import rust::probe\n\nfn main():\n    print(probe::measure(3, 4))\n",
    )
    .unwrap();
    let bad_check = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .env("CARGO_HOME", &cargo_home)
        .args(["check"])
        .output()
        .unwrap();
    assert_eq!(
        bad_check.status.code(),
        Some(1),
        "check must reject 2 args for probe 1.0.0:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&bad_check.stdout),
        String::from_utf8_lossy(&bad_check.stderr)
    );
    let bad_stderr = String::from_utf8_lossy(&bad_check.stderr);
    assert!(
        bad_stderr.contains("probe::measure") && bad_stderr.contains("1 аргумент"),
        "expected arity diagnostic:\n{bad_stderr}"
    );

    // 2. `check --stdin` in project dir must also resolve pinned probe 1.0.0.
    let mut stdin_child = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .env("CARGO_HOME", &cargo_home)
        .args(["check", "--stdin", "src/main.aoc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    stdin_child
        .stdin
        .take()
        .unwrap()
        .write_all(b"import rust::probe\n\nfn main():\n    print(probe::measure(3, 4))\n")
        .unwrap();
    let stdin_out = stdin_child.wait_with_output().unwrap();
    assert_eq!(
        stdin_out.status.code(),
        Some(1),
        "stdin check must also resolve probe 1.0.0:\n{}",
        String::from_utf8_lossy(&stdin_out.stderr)
    );

    // 3. `emit` must generate `&v_x` matching probe 1.0.0's `&i64` parameter.
    fs::write(
        proj.join("src/main.aoc"),
        "import rust::probe\n\nfn main():\n    x = 3\n    print(probe::measure(x))\n",
    )
    .unwrap();
    let emit = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .env("CARGO_HOME", &cargo_home)
        .args(["emit"])
        .output()
        .unwrap();
    assert!(
        emit.status.success(),
        "emit failed:\n{}",
        String::from_utf8_lossy(&emit.stderr)
    );
    let emitted = String::from_utf8_lossy(&emit.stdout);
    assert!(
        emitted.contains("probe::measure(&v_x)"),
        "emit must use probe 1.0.0 borrowed signature:\n{emitted}"
    );

    // 4. `dev --fullstack --dry-run` must also resolve pinned probe 1.0.0.
    let fs_proj = dir.join("fs_app");
    fs::create_dir_all(fs_proj.join("src")).unwrap();
    fs::write(
        fs_proj.join("aoclang.toml"),
        "[package]\nname = \"fs_app\"\nversion = \"0.1.0\"\nlang_edition = \"1\"\nprofile = \"core\"\n\n\
         [targets.server]\nentry = \"src/server.aoc\"\nfeatures = [\"server\"]\n\n\
         [targets.server.rust-dependencies]\nprobe = \"=1.0.0\"\n\n\
         [targets.frontend]\nentry = \"src/frontend.aoc\"\ntriple = \"wasm32-unknown-unknown\"\ncrate-type = \"cdylib\"\nfeatures = [\"frontend\"]\n",
    )
    .unwrap();
    fs::write(
        fs_proj.join("src/server.aoc"),
        "import rust::probe\n\nfn main():\n    x = 3\n    print(probe::measure(x))\n",
    )
    .unwrap();
    fs::write(
        fs_proj.join("src/frontend.aoc"),
        "pub fn ping() -> i64:\n    return 1\n",
    )
    .unwrap();
    let dry = Command::new(aoclangc_bin())
        .current_dir(&fs_proj)
        .env("CARGO_HOME", &cargo_home)
        .args(["dev", "--fullstack", "--dry-run"])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "dry-run failed:\n{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let server_rs = fs::read_to_string(fs_proj.join(".aocbuild/server/src/main.rs")).unwrap();
    assert!(
        server_rs.contains("probe::measure(&v_x)"),
        "fullstack dry-run must use probe 1.0.0 borrowed signature:\n{server_rs}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_rejects_cfg_gated_rust_functions_and_respects_features_and_custom_lib_path() {
    let dir = temp_dir("s05_cfg_and_custom_lib");
    let dep = dir.join("plat_dep");
    let app = dir.join("app");
    fs::create_dir_all(dep.join("src")).unwrap();
    fs::create_dir_all(app.join("src")).unwrap();

    fs::write(
        dep.join("Cargo.toml"),
        "[package]\nname = \"plat_dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [lib]\npath = \"src/custom_lib.rs\"\n\n\
         [features]\nbonus = []\n",
    )
    .unwrap();
    fs::write(
        dep.join("src/custom_lib.rs"),
        r#"
#[cfg(target_os = "linux")]
pub fn only_linux() -> i64 { 1 }

#[cfg(target_os = "windows")]
pub fn only_windows() -> i64 { 2 }

#[cfg(feature = "bonus")]
pub fn bonus_fn(v: &i64) -> i64 { *v + 1 }
"#,
    )
    .unwrap();

    let foreign_fn = if cfg!(target_os = "linux") {
        "only_windows"
    } else {
        "only_linux"
    };

    fs::write(
        app.join("aoclang.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nlang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\n\
         [rust-dependencies]\nplat_dep = { path = \"../plat_dep\" }\n",
    )
    .unwrap();
    fs::write(
        app.join("src/main.aoc"),
        format!("import rust::plat_dep\n\nfn main():\n    print(plat_dep::{foreign_fn}())\n"),
    )
    .unwrap();

    let foreign_check = Command::new(aoclangc_bin())
        .current_dir(&app)
        .args(["check"])
        .output()
        .unwrap();
    assert_eq!(
        foreign_check.status.code(),
        Some(1),
        "check must reject foreign-OS #[cfg] function:\n{}",
        String::from_utf8_lossy(&foreign_check.stderr)
    );
    let foreign_stderr = String::from_utf8_lossy(&foreign_check.stderr);
    assert!(
        foreign_stderr.contains("#[cfg(") && foreign_stderr.contains(foreign_fn),
        "{foreign_stderr}"
    );

    // Feature-gated function without feature enabled fails check.
    fs::write(
        app.join("src/main.aoc"),
        "import rust::plat_dep\n\nfn main():\n    x = 5\n    print(plat_dep::bonus_fn(x))\n",
    )
    .unwrap();
    let no_feat_check = Command::new(aoclangc_bin())
        .current_dir(&app)
        .args(["check"])
        .output()
        .unwrap();
    assert_eq!(
        no_feat_check.status.code(),
        Some(1),
        "check must reject feature-gated fn when feature disabled:\n{}",
        String::from_utf8_lossy(&no_feat_check.stderr)
    );

    // Enabling the feature makes check pass and emit auto-borrow `&v_x` from custom_lib.rs.
    fs::write(
        app.join("aoclang.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nlang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\n\
         [rust-dependencies]\nplat_dep = { path = \"../plat_dep\", features = [\"bonus\"] }\n",
    )
    .unwrap();
    let with_feat_emit = Command::new(aoclangc_bin())
        .current_dir(&app)
        .args(["emit"])
        .output()
        .unwrap();
    assert!(
        with_feat_emit.status.success(),
        "emit with bonus feature failed:\n{}",
        String::from_utf8_lossy(&with_feat_emit.stderr)
    );
    let emitted = String::from_utf8_lossy(&with_feat_emit.stdout);
    assert!(
        emitted.contains("plat_dep::bonus_fn(&v_x)"),
        "expected &v_x from custom_lib.rs:\n{emitted}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_aoclang_offline_env_fails_with_exit_code_2() {
    let dir = temp_dir("invalid_offline_env");
    let src = dir.join("solo.aoc");
    fs::write(&src, "part1:\n    print(1)\n").unwrap();

    let out = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .env("AOCLANG_OFFLINE", "always")
        .args(["check", "solo.aoc"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "invalid AOCLANG_OFFLINE must exit 2:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("AOCLANG_OFFLINE"), "{stderr}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn build_does_not_replace_user_files_or_follow_aliases() {
    let dir = temp_dir("owned");
    fs::write(dir.join("day.aoc"), "part1:\n    print(1)\n").unwrap();
    let files = [
        "Cargo.toml",
        "Cargo.lock",
        ".gitignore",
        "build.rs",
        ".cargo/config.toml",
        "src/bin/day.rs",
    ];
    for target in [dir.clone(), dir.join("other")] {
        fs::create_dir_all(target.join(".cargo")).unwrap();
        fs::create_dir_all(target.join("src/bin")).unwrap();
        for f in files {
            fs::write(target.join(f), "# original\n").unwrap();
        }
        let mut paths = vec![target.clone()];
        #[cfg(unix)]
        {
            let alias = target.with_extension("alias");
            std::os::unix::fs::symlink(&target, &alias).unwrap();
            paths.push(alias);
        }
        for path in paths {
            let out = Command::new(aoc_bin())
                .current_dir(&dir)
                .env("AOC_BUILD_DIR", &path)
                .args(["build", "day.aoc"])
                .output()
                .unwrap();
            assert!(!out.status.success());
            for f in files {
                assert_eq!(fs::read(target.join(f)).unwrap(), b"# original\n", "{f}");
            }
            assert!(!target.join(".aoclang-build").exists());
            if path != target {
                fs::remove_file(path).unwrap();
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cargo_reports_current_artifact_and_profile() {
    let dir = temp_dir("current");
    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname=\"current\"\nprofile=\"core\"\nentry=\"main.aoc\"\n",
    )
    .unwrap();
    fs::write(dir.join("main.aoc"),"fn main():\n    when target(debug_assertions):\n        print(1)\n    else:\n        print(2)\n").unwrap();
    for (target, args, expected) in [
        ("one", vec!["run"], "1"),
        ("two", vec!["run", "--verbose"], "1"),
        ("two", vec!["run", "-r"], "2"),
        ("two", vec!["run", "--verbose-rustc"], "1"),
    ] {
        let out = Command::new(aoclangc_bin())
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", target)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
    }
    let out = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", "two")
        .args(["build", "-o", "copy"])
        .output()
        .unwrap();
    assert!(out.status.success() && dir.join("copy").is_file());
    let host = Command::new("rustc").arg("-vV").output().unwrap();
    let host = String::from_utf8(host.stdout).unwrap();
    let triple = host
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    fs::write(dir.join("aoclang.toml"),format!("[package]\nname=\"current\"\nprofile=\"core\"\nentry=\"main.aoc\"\n[targets.{triple}]\nlinker=\"missing-aoc-linker\"\n")).unwrap();
    let out = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .args(["build", "--verbose"])
        .output()
        .unwrap();
    assert!(
        !out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("missing-aoc-linker"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_parity() {
    let dir = temp_dir("parity");
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../tests/parity.json")).unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let policy = case["policy"].as_str().unwrap();
        let profile = case["profile"].as_str().unwrap();
        let mut manifest =
            format!("[package]\nname=\"parity\"\nprofile=\"{profile}\"\nentry=\"main.aoc\"\n");
        if !policy.is_empty() {
            manifest.push_str(&format!("[codegen]\noverflow=\"{policy}\"\n"));
        }
        fs::write(dir.join("aoclang.toml"), manifest).unwrap();
        fs::write(dir.join("main.aoc"), case["code"].as_str().unwrap()).unwrap();
        let mut cmd = Command::new(aoclangc_bin());
        cmd.current_dir(&dir).arg("run");
        if profile == "aoc" {
            cmd.args(["-r", "-p", "1"]);
        }
        let out = cmd.output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let expected = case["output"].as_str().unwrap();
        let ok = if let Some(line) = case["line"].as_u64() {
            !out.status.success() && stderr.contains(expected) && stderr.contains(&line.to_string())
        } else {
            out.status.success() && stdout == expected
        };
        if !ok {
            failures.push(format!("{}: {stdout} {stderr}", case["name"]));
        }
    }
    fs::remove_dir_all(dir).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn no_alloc_steps_and_signed_pointer_offset() {
    let dir = temp_dir("noalloc");
    fs::write(dir.join("aoclang.toml"),"[package]\nname=\"count\"\nprofile=\"no_std\"\nlib=\"lib.aoc\"\nalloc=false\npanic=\"abort\"\n[codegen]\ncrate_type=\"rlib\"\n").unwrap();
    fs::write(dir.join("lib.aoc"),"pub fn count() -> int:\n    n = 0\n    for i in range(0,8,2):\n        n = n.wrapping_add(1)\n    for c in range('A','E',2):\n        n = n.wrapping_add(1)\n    return n\n\npub unsafe fn prev(p: *const u8) -> *const u8:\n    return p.offset(-1)\n").unwrap();
    let out = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .args(["build", "-o", "out.rlib"])
        .output()
        .unwrap();
    assert!(
        out.status.success() && dir.join("out.rlib").is_file(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn char_range_observes_actual_allocation_limit() {
    let dir = temp_dir("chars");
    fs::write(dir.join("aoclang.toml"),"[package]\nname=\"chars\"\nprofile=\"core\"\nentry=\"main.aoc\"\n[codegen]\nmax_single_alloc_bytes=8\n").unwrap();
    fs::write(
        dir.join("main.aoc"),
        "fn main():\n    cs = 'A'..='C'\n    print(cs)\n",
    )
    .unwrap();
    let out = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .arg("run")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains("8 байт") && err.contains("range"),
        "{err}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fullstack_dry_run_checks_frontend_resolver_before_writing_server() {
    let dir = temp_dir("nested_resolver");
    fs::write(
        dir.join("aoclang.toml"),
        r#"[package]
name = "app"
profile = "core"
[targets.server]
entry = "server.aoc"
[targets.frontend]
entry = "frontend.aoc"
triple = "wasm32-unknown-unknown"
crate-type = "cdylib"
[targets.frontend.rust-dependencies]
probe = "=1.0.0"
"#,
    )
    .unwrap();
    fs::write(dir.join("server.aoc"), "fn main():\n    print(1)\n").unwrap();
    fs::write(
        dir.join("frontend.aoc"),
        "pub fn ping() -> i64:\n    return 1\n",
    )
    .unwrap();
    let root = dir.join(".aocbuild");
    let helper = root.join("client/rustmeta-resolve");
    fs::create_dir_all(&helper).unwrap();
    fs::write(helper.join("Cargo.lock"), "manual").unwrap();
    let result = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .env_remove("AOC_BUILD_DIR")
        .args(["dev", "--fullstack", "--dry-run"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(
        !result.status.success() && err.contains("Cargo.lock"),
        "{err}"
    );
    assert_eq!(fs::read(helper.join("Cargo.lock")).unwrap(), b"manual");
    assert!(!root.join("server").exists());
    assert!(!root.join(".aoclang-build").exists());
    assert!(!root.join("client/.aoclang-build").exists());
    fs::remove_dir_all(dir).unwrap();
}
