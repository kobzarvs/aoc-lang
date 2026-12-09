//! Сквозная проверка примеров: программы из `aoc-lang/examples/aoc` (задачи из каталога базы знаний)
//! собираются настоящим `cargo build`, запускаются на входах из условия и сравниваются
//! с ответами из условия Advent of Code.

use std::process::Command;

/// `aoc-lang/`.
fn lang_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

/// Ответы из условий задач (обе части).
const EXPECTED: &[(&str, &str)] = &[
    ("y2021d01", "7\n5\n"),
    ("y2022d01", "24000\n45000\n"),
    ("y2022d12", "31\n29\n"),
    ("y2020d03", "7\n336\n"),
    ("y2015d01", "0\n5\n"),
    ("y2021d06", "5934\n26984457539\n"),
    ("y2020d10", "35\n8\n"),
    ("y2021d02", "150\n900\n"),
    ("y2015d02", "717\n722\n"),
];

#[test]
fn examples_solve_the_samples_from_their_conditions() {
    let lang = lang_dir();
    let build = Command::new(env!("CARGO"))
        .current_dir(&lang)
        .env("CARGO_TERM_COLOR", "never")
        .args([
            "build",
            "--offline",
            "--color",
            "never",
            "-p",
            "aoclang-examples",
        ])
        .output()
        .expect("cargo запущен");
    assert!(
        build.status.success(),
        "примеры не собрались:\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let target_dir = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => {
            let p = std::path::PathBuf::from(dir);
            if p.is_absolute() { p } else { lang.join(p) }
        }
        _ => lang.join("target"),
    };
    let mut failures = Vec::new();
    for (name, expected) in EXPECTED {
        let output = Command::new(target_dir.join("debug").join(name))
            .current_dir(lang.join("examples/aoc"))
            .output()
            .expect("пример запущен");
        let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&output.stderr);
        // время частей уходит в поток ошибок — по одной строке на часть
        let timings = stderr
            .lines()
            .filter(|line| line.starts_with("part"))
            .count();
        if !output.status.success() {
            failures.push(format!("{name}: программа остановилась\n{stderr}"));
        } else if &stdout != expected {
            failures.push(format!(
                "{name}: ответы отличаются\n  в условии: {expected:?}\n  получено:  {stdout:?}"
            ));
        } else if timings != expected.lines().count() {
            failures.push(format!(
                "{name}: в потоке ошибок должно быть по строке времени на часть, а там:\n{stderr}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
