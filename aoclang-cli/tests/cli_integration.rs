use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

fn aoc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoc"))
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
