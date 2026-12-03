#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Стенды делят один временный проект: одновременные тесты выполняются по очереди.
fn bench_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
use std::process::Command;

/// Каталог workspace `aoc-lang/`.
pub fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

/// Проект с программами: живёт под `aoc-lang/target/`, чтобы пересобираться частично.
fn project_dir() -> PathBuf {
    lang_dir().join("target/language-programs")
}

/// Общий каталог сборки для одиночных проверок.
fn shared_target() -> PathBuf {
    lang_dir().join("target/e2e")
}

/// Одна программа: текст внутри блока `aoc!`, ожидаемый вывод.
pub struct Program {
    pub name: &'static str,
    pub source: &'static str,
    /// Содержимое файла для `input()`; `None` — программа его не читает.
    pub input: &'static str,
    pub stdout: &'static str,
    /// Значение `AOC_PART` при запуске; пусто — обе части.
    pub part: &'static str,
    /// Ожидаемый текст в потоке ошибок при остановке программы; пусто — программа должна завершиться нормально.
    pub error: &'static str,
    /// Не создавать файл ввода: программа должна сама не найти его.
    pub no_input: bool,
}

impl Program {
    pub const fn new(name: &'static str, source: &'static str, stdout: &'static str) -> Self {
        Self {
            name,
            source,
            input: "",
            stdout,
            part: "",
            error: "",
            no_input: false,
        }
    }

    pub const fn with_input(
        name: &'static str,
        source: &'static str,
        input: &'static str,
        stdout: &'static str,
    ) -> Self {
        Self {
            name,
            source,
            input,
            stdout,
            part: "",
            error: "",
            no_input: false,
        }
    }

    pub const fn stops_with(mut self, error: &'static str) -> Self {
        self.error = error;
        self
    }

    /// Запускает только одну часть (`AOC_PART`).
    pub const fn part(mut self, part: &'static str) -> Self {
        self.part = part;
        self
    }

    /// Не создаёт файл ввода и не задаёт `AOC_INPUT`.
    pub const fn missing_input(mut self) -> Self {
        self.no_input = true;
        self
    }
}

fn manifest(bins: &[&str]) -> String {
    let mut text = String::from(
        "[package]\nname = \"aoclang-programs\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = { path = \"",
    );
    text.push_str(&lang_dir().join("aoclang").display().to_string());
    text.push_str("\" }\n\n[profile.dev]\npanic = \"unwind\"\n");
    for bin in bins {
        text.push_str(&format!(
            "\n[[bin]]\nname = \"{bin}\"\npath = \"src/bin/{bin}.rs\"\n"
        ));
    }
    text
}

fn cargo(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(args)
        .env("CARGO_TARGET_DIR", shared_target())
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("cargo запущен")
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("есть родительский каталог"))
        .expect("каталог создан");
    std::fs::write(path, text).expect("файл записан");
}

/// Собирает все программы в одном проекте, запускает каждую и сверяет вывод.
pub fn run_all(programs: &[Program]) {
    let _serialized = bench_lock();
    let dir = project_dir();
    let _ = std::fs::remove_dir_all(dir.join("src"));
    write(
        &dir,
        "Cargo.toml",
        &manifest(&programs.iter().map(|p| p.name).collect::<Vec<_>>()),
    );
    for program in programs {
        write(
            &dir,
            &format!("src/bin/{}.rs", program.name),
            &format!(
                "use aoclang::aoc;\n\naoc! {{ {} {{\n{}}}}}\n",
                program.name, program.source
            ),
        );
        if !program.no_input {
            write(&dir, &format!("inputs/{}.txt", program.name), program.input);
        }
    }
    // сгенерированный код сохраняется рядом с проектом: по нему разбираются ошибки rustc
    let dump = dir.join("dump");
    let build = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", shared_target())
        .env("CARGO_TERM_COLOR", "never")
        .env("AOCLANG_DUMP", &dump)
        .args(["build", "--offline", "--color", "never"])
        .output()
        .expect("cargo запущен");
    assert!(
        build.status.success(),
        "сборка программ не удалась:\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    for program in programs {
        let code =
            std::fs::read_to_string(dump.join(format!("{}.rs", program.name))).unwrap_or_default();
        assert!(
            code.contains("fn main() {") && code.contains(&"fn aoc_".to_string()),
            "{}: сгенерированный код не сохранён в AOCLANG_DUMP:\n{code}",
            program.name
        );
    }

    let mut failures = Vec::new();
    for program in programs {
        let exe = shared_target().join("debug").join(program.name);
        let mut command = Command::new(&exe);
        command.current_dir(&dir);
        if !program.no_input {
            command.env(
                "AOC_INPUT",
                dir.join(format!("inputs/{}.txt", program.name)),
            );
        }
        if !program.part.is_empty() {
            command.env("AOC_PART", program.part);
        }
        let output = command.output().expect("программа запущена");
        let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n");
        if program.error.is_empty() {
            if !output.status.success() {
                failures.push(format!(
                    "{}: программа остановилась\n{stderr}",
                    program.name
                ));
            } else if stdout != program.stdout {
                failures.push(format!(
                    "{}: вывод отличается\n  ожидалось: {:?}\n  получено:   {:?}",
                    program.name, program.stdout, stdout
                ));
            }
        } else if output.status.success() {
            failures.push(format!(
                "{}: программа должна была остановиться, а завершилась нормально",
                program.name
            ));
        } else if !stderr.contains(program.error) {
            failures.push(format!(
                "{}: сообщение об остановке отличается\n  ожидалось вхождение: {:?}\n  получено: {:?}",
                program.name, program.error, stderr
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Программа, которая обязана не собраться, с ожидаемым сообщением.
pub struct Broken {
    pub name: &'static str,
    pub source: &'static str,
    pub messages: &'static [&'static str],
}

/// Каждая программа собирается отдельным проектом; сборка должна упасть со всеми ожидаемыми сообщениями.
pub fn reject_all(programs: &[Broken]) {
    let _serialized = bench_lock();
    let mut failures = Vec::new();
    for program in programs {
        let dir = lang_dir().join("target/language-broken").join(program.name);
        let _ = std::fs::remove_dir_all(&dir);
        let text = format!(
            "[package]\nname = \"{}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = \"{}\" }}\n",
            program.name.replace('_', "-"),
            lang_dir().join("aoclang").display()
        );
        write(&dir, "Cargo.toml", &text);
        write(
            &dir,
            "src/main.rs",
            &format!(
                "use aoclang::aoc;\n\naoc! {{ p {{\n{}}}}}\n",
                program.source
            ),
        );
        let output = cargo(&dir, &["check", "--offline"]);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = std::fs::remove_dir_all(&dir);
        if output.status.success() {
            failures.push(format!(
                "{}: программа собралась, а не должна была",
                program.name
            ));
            continue;
        }
        let found: Vec<&str> = program
            .messages
            .iter()
            .copied()
            .filter(|m| text.contains(m))
            .collect();
        if found.len() != program.messages.len() {
            failures.push(format!(
                "{}: не все сообщения найдены; ждали {:?}; вывод:\n{text}",
                program.name, program.messages
            ));
        }
        if text.contains("function not found in crate") {
            failures.push(format!(
                "{}: rustc добавил «function not found»",
                program.name
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
