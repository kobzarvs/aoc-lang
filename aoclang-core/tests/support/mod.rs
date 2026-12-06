#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const CARGO_CMD_TIMEOUT: Duration = Duration::from_secs(180);
const PROGRAM_RUN_TIMEOUT: Duration = Duration::from_secs(15);

/// Стенды делят один временный проект: одновременные сборки внутри процесса идут по очереди.
fn bench_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Межпроцессная изоляция временного каталога стенда:
/// при свободном основном каталоге переиспользуем тёплый кэш,
/// а при параллельном запуске (`cargo nextest` / IDE) уходим в собственный каталог по PID.
fn acquire_project_dir(base_name: &str) -> (PathBuf, File, Option<u32>) {
    let target = lang_dir().join("target");
    let primary = target.join(base_name);
    std::fs::create_dir_all(&primary).expect("каталог стенда создан");
    let lock_path = primary.join(".harness.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .expect("файл блокировки стенда открыт");
    match file.try_lock() {
        Ok(()) => (primary, file, None),
        Err(TryLockError::WouldBlock) => {
            let pid = std::process::id();
            let fallback = target.join(format!("{base_name}-pid-{pid}"));
            std::fs::create_dir_all(&fallback).expect("резервный каталог стенда создан");
            let fb_lock = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(fallback.join(".harness.lock"))
                .expect("резервный файл блокировки открыт");
            fb_lock.lock().expect("резервная блокировка получена");
            (fallback, fb_lock, Some(pid))
        }
        Err(TryLockError::Error(err)) => {
            panic!(
                "не удалось получить файловую блокировку {}: {err}",
                lock_path.display()
            )
        }
    }
}

fn run_with_timeout(command: &mut Command, timeout: Duration, desc: &str) -> Output {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .unwrap_or_else(|err| panic!("не удалось запустить {desc}: {err}"));
    let mut stdout_pipe = child.stdout.take().expect("stdout pipe");
    let mut stderr_pipe = child.stderr.take().expect("stderr pipe");
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let stdout = out_reader.join().unwrap_or_default();
                    let stderr = err_reader.join().unwrap_or_default();
                    panic!(
                        "превышен таймаут ({} с) при выполнении {desc}\nstdout:\n{}\nstderr:\n{}",
                        timeout.as_secs(),
                        String::from_utf8_lossy(&stdout),
                        String::from_utf8_lossy(&stderr),
                    );
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => panic!("ошибка ожидания {desc}: {err}"),
        }
    };
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Output {
        status,
        stdout,
        stderr,
    }
}

/// Каталог workspace `aoc-lang/`.
pub fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

/// Общий каталог сборки для сквозных проверок.
fn shared_target() -> PathBuf {
    lang_dir().join("target/e2e")
}

/// Одна программа: текст внутри блока `aoc!`, ожидаемый вывод.
pub struct Program {
    pub name: &'static str,
    pub source: &'static str,
    /// Содержимое файла для `input()`; пусто — программа его не читает.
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

fn manifest(pkg_name: &str, bins: &[&str]) -> String {
    let mut text = format!(
        "[package]\nname = \"{pkg_name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = \"{}\" }}\n\n[profile.dev]\npanic = \"unwind\"\n",
        lang_dir().join("aoclang").display()
    );
    for bin in bins {
        text.push_str(&format!(
            "\n[[bin]]\nname = \"{bin}\"\npath = \"src/bin/{bin}.rs\"\n"
        ));
    }
    text
}

fn write_always(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("есть родительский каталог"))
        .expect("каталог создан");
    std::fs::write(path, text).expect("файл записан");
}

fn write_if_changed(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text) {
        return;
    }
    write_always(dir, rel, text);
}

fn prune_stale_files(dir: &Path, subdir: &str, ext: &str, active: &HashSet<String>) {
    let target_dir = dir.join(subdir);
    let Ok(entries) = std::fs::read_dir(&target_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some(ext)
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && !active.contains(stem)
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn case_mod_ident(name: &str) -> String {
    let mut out = String::from("case_");
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out
}

/// Результат сборки всех наборов `Program` в компактные групповые раннеры.
pub struct BuiltPrograms {
    dir: PathBuf,
    bin_for: HashMap<String, String>,
    _lock: File,
}

fn build_programs_project(all: &[&[Program]]) -> Result<BuiltPrograms, String> {
    let _serialized = bench_lock();
    let (dir, lock_file, fallback_pid) = acquire_project_dir("language-programs");
    let dump = dir.join("dump");
    let mut bin_names: Vec<String> = Vec::new();
    let mut active_bins: HashSet<String> = HashSet::new();
    let mut active_cases: HashSet<String> = HashSet::new();
    let mut active_inputs: HashSet<String> = HashSet::new();
    let mut bin_for: HashMap<String, String> = HashMap::new();

    for (group_idx, slice) in all.iter().enumerate() {
        if slice.is_empty() {
            continue;
        }
        let bin_name = match fallback_pid {
            Some(pid) => format!("group_{group_idx}_p{pid}"),
            None => format!("group_{group_idx}"),
        };
        active_bins.insert(bin_name.clone());
        bin_names.push(bin_name.clone());

        let mut driver = String::from("#![allow(warnings)]\n\n");
        let mut arms = String::new();
        for program in *slice {
            if !active_cases.insert(program.name.to_string()) {
                return Err(format!(
                    "дублирующееся имя программы в стенде: {}",
                    program.name
                ));
            }
            bin_for.insert(program.name.to_string(), bin_name.clone());
            let mod_ident = case_mod_ident(program.name);
            let rel_case = format!("src/cases/{}.rs", program.name);
            let case_src = format!(
                "use aoclang::aoc;\n\naoc! {{ {} {{\n{}}}}}\n\npub fn run() {{\n    main();\n}}\n",
                program.name, program.source
            );
            let dump_path = dump.join(format!("{}.rs", program.name));
            if dump_path.exists() {
                write_if_changed(&dir, &rel_case, &case_src);
            } else {
                write_always(&dir, &rel_case, &case_src);
            }
            if !program.no_input {
                active_inputs.insert(program.name.to_string());
                write_if_changed(&dir, &format!("inputs/{}.txt", program.name), program.input);
            }
            driver.push_str(&format!(
                "#[path = \"../cases/{}.rs\"]\nmod {mod_ident};\n",
                program.name
            ));
            arms.push_str(&format!(
                "        {:?} => {mod_ident}::run(),\n",
                program.name
            ));
        }
        driver.push_str(
            "\nfn main() {\n    let name = std::env::args().nth(1).expect(\"имя теста\");\n    match name.as_str() {\n",
        );
        driver.push_str(&arms);
        driver
            .push_str("        other => panic!(\"неизвестный тест стенда: {other}\"),\n    }\n}\n");
        write_if_changed(&dir, &format!("src/bin/{bin_name}.rs"), &driver);
    }

    prune_stale_files(&dir, "src/bin", "rs", &active_bins);
    prune_stale_files(&dir, "src/cases", "rs", &active_cases);
    prune_stale_files(&dir, "inputs", "txt", &active_inputs);
    let bin_refs: Vec<&str> = bin_names.iter().map(String::as_str).collect();
    let pkg_name = match fallback_pid {
        Some(pid) => format!("aoclang-programs-p{pid}"),
        None => "aoclang-programs".to_string(),
    };
    write_if_changed(&dir, "Cargo.toml", &manifest(&pkg_name, &bin_refs));

    // сгенерированный код сохраняется рядом с проектом: по нему разбираются ошибки rustc
    let mut build_cmd = Command::new(env!("CARGO"));
    build_cmd
        .current_dir(&dir)
        .env_remove("AOC_INPUT")
        .env_remove("AOC_PART")
        .env_remove("AOC_SESSION")
        .env("CARGO_TARGET_DIR", shared_target())
        .env("CARGO_TERM_COLOR", "never")
        .env("AOCLANG_DUMP", &dump)
        .args(["build", "--offline", "--bins", "--color", "never"]);
    let build = run_with_timeout(
        &mut build_cmd,
        CARGO_CMD_TIMEOUT,
        "cargo build программ стенда",
    );
    if !build.status.success() {
        return Err(format!(
            "сборка программ не удалась:\n{}{}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    for slice in all {
        for program in *slice {
            let code = std::fs::read_to_string(dump.join(format!("{}.rs", program.name)))
                .unwrap_or_default();
            if !(code.contains("fn main() {") && code.contains("fn aoc_")) {
                return Err(format!(
                    "{}: сгенерированный код не сохранён в AOCLANG_DUMP:\n{code}",
                    program.name
                ));
            }
        }
    }
    Ok(BuiltPrograms {
        dir,
        bin_for,
        _lock: lock_file,
    })
}

/// Один раз на процесс собирает все наборы `Program` одним `cargo build --bins` без очистки `src/`.
pub fn build_all_programs_once(all: &[&[Program]]) -> &'static BuiltPrograms {
    static BUILT: OnceLock<Result<BuiltPrograms, String>> = OnceLock::new();
    match BUILT.get_or_init(|| build_programs_project(all)) {
        Ok(built) => built,
        Err(msg) => panic!("{msg}"),
    }
}

fn run_one_program(built: &BuiltPrograms, program: &Program) -> Option<String> {
    let bin = built
        .bin_for
        .get(program.name)
        .expect("групповой бинарник зарегистрирован");
    let exe = shared_target().join("debug").join(bin);
    let mut command = Command::new(&exe);
    command.arg(program.name);
    command.current_dir(&built.dir);
    command
        .env_remove("AOC_INPUT")
        .env_remove("AOC_PART")
        .env_remove("AOC_SESSION");
    if !program.no_input {
        command.env(
            "AOC_INPUT",
            built.dir.join(format!("inputs/{}.txt", program.name)),
        );
    }
    if !program.part.is_empty() {
        command.env("AOC_PART", program.part);
    }
    let output = run_with_timeout(
        &mut command,
        PROGRAM_RUN_TIMEOUT,
        &format!("программы стенда «{}»", program.name),
    );
    let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n");
    if program.error.is_empty() {
        if !output.status.success() {
            return Some(format!(
                "{}: программа остановилась\n{stderr}",
                program.name
            ));
        }
        if stdout != program.stdout {
            return Some(format!(
                "{}: вывод отличается\n  ожидалось: {:?}\n  получено:   {:?}",
                program.name, program.stdout, stdout
            ));
        }
    } else if output.status.success() {
        return Some(format!(
            "{}: программа должна была остановиться, а завершилась нормально",
            program.name
        ));
    } else if !stderr.contains(program.error) {
        return Some(format!(
            "{}: сообщение об остановке отличается\n  ожидалось вхождение: {:?}\n  получено: {:?}",
            program.name, program.error, stderr
        ));
    }
    None
}

/// Параллельно запускает уже собранные программы из набора `programs` и сверяет вывод.
pub fn run_built(built: &BuiltPrograms, programs: &[Program]) {
    if programs.is_empty() {
        return;
    }
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .min(programs.len());
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx >= programs.len() {
                        break;
                    }
                    if let Some(err) = run_one_program(built, &programs[idx]) {
                        failures.lock().unwrap().push((idx, err));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort_by_key(|(idx, _)| *idx);
    let messages: Vec<String> = failures.into_iter().map(|(_, msg)| msg).collect();
    assert!(messages.is_empty(), "{}", messages.join("\n\n"));
}

/// Собирает и запускает один набор программ.
pub fn run_all(programs: &[Program]) {
    let built = build_programs_project(&[programs]).unwrap_or_else(|msg| panic!("{msg}"));
    run_built(&built, programs);
}

/// Программа, которая обязана не собраться, с ожидаемым сообщением.
pub struct Broken {
    pub name: &'static str,
    pub source: &'static str,
    pub messages: &'static [&'static str],
}

/// Результат пакетной проверки всех `Broken`-программ одним `cargo check --bins --keep-going`.
pub struct BrokenBatch {
    diagnostics: HashMap<String, String>,
    succeeded: HashSet<String>,
    stderr: String,
}

fn check_broken_project(all: &[&[Broken]]) -> BrokenBatch {
    let _serialized = bench_lock();
    let (dir, _lock_file, fallback_pid) = acquire_project_dir("language-broken-batch");
    let mut names: Vec<&str> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for slice in all {
        for program in *slice {
            assert!(
                seen.insert(program.name.to_string()),
                "дублирующееся имя сломанной программы в стенде: {}",
                program.name
            );
            names.push(program.name);
        }
    }
    prune_stale_files(&dir, "src/bin", "rs", &seen);
    let pkg_name = match fallback_pid {
        Some(pid) => format!("aoclang-broken-p{pid}"),
        None => "aoclang-broken".to_string(),
    };
    write_if_changed(&dir, "Cargo.toml", &manifest(&pkg_name, &names));
    for slice in all {
        for program in *slice {
            write_if_changed(
                &dir,
                &format!("src/bin/{}.rs", program.name),
                &format!(
                    "use aoclang::aoc;\n\naoc! {{ p {{\n{}}}}}\n",
                    program.source
                ),
            );
        }
    }
    let mut check_cmd = Command::new(env!("CARGO"));
    check_cmd
        .current_dir(&dir)
        .env_remove("AOC_INPUT")
        .env_remove("AOC_PART")
        .env_remove("AOC_SESSION")
        .env("CARGO_TARGET_DIR", shared_target())
        .env("CARGO_TERM_COLOR", "never")
        .args([
            "check",
            "--offline",
            "--bins",
            "--keep-going",
            "--message-format=json",
            "--color",
            "never",
        ]);
    let output = run_with_timeout(
        &mut check_cmd,
        CARGO_CMD_TIMEOUT,
        "cargo check сломанных программ стенда",
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let mut diagnostics: HashMap<String, String> = HashMap::new();
    let mut succeeded: HashSet<String> = HashSet::new();

    for line in stdout.lines() {
        let Some(Json::Obj(root)) = parse_json(line) else {
            continue;
        };
        let Some(reason) = json_str(&root, "reason") else {
            continue;
        };
        let Some(Json::Obj(target)) = root.get("target") else {
            continue;
        };
        let is_bin = matches!(
            target.get("kind"),
            Some(Json::Arr(kinds))
                if kinds.iter().any(|k| matches!(k, Json::Str(s) if s == "bin"))
        );
        if !is_bin {
            continue;
        }
        let Some(bin_name) = json_str(target, "name") else {
            continue;
        };
        match reason {
            "compiler-message" => {
                if let Some(Json::Obj(msg)) = root.get("message")
                    && let Some(rendered) = json_str(msg, "rendered")
                {
                    let entry = diagnostics.entry(bin_name.to_string()).or_default();
                    entry.push_str(rendered);
                    entry.push('\n');
                }
            }
            "compiler-artifact" => {
                succeeded.insert(bin_name.to_string());
            }
            _ => {}
        }
    }

    BrokenBatch {
        diagnostics,
        succeeded,
        stderr,
    }
}

/// Один раз на процесс проверяет все наборы `Broken` одним `cargo check --bins --keep-going`.
pub fn check_all_broken_once(all: &[&[Broken]]) -> &'static BrokenBatch {
    static CHECKED: OnceLock<BrokenBatch> = OnceLock::new();
    CHECKED.get_or_init(|| check_broken_project(all))
}

/// Сверяет диагностики для набора `programs` из уже выполненной пакетной проверки.
pub fn verify_broken(batch: &BrokenBatch, programs: &[Broken]) {
    let mut failures = Vec::new();
    for program in programs {
        if batch.succeeded.contains(program.name) {
            failures.push(format!(
                "{}: программа собралась, а не должна была",
                program.name
            ));
            continue;
        }
        let text = batch
            .diagnostics
            .get(program.name)
            .map(String::as_str)
            .unwrap_or("");
        if text.is_empty() {
            failures.push(format!(
                "{}: нет диагностики rustc; stderr:\n{}",
                program.name, batch.stderr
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

/// Проверяет один набор `Broken`-программ пакетным `cargo check`.
pub fn reject_all(programs: &[Broken]) {
    let batch = check_broken_project(&[programs]);
    verify_broken(&batch, programs);
}

// ---------------------------------------------------------------- минимальный JSON-парсер для Cargo

enum Json {
    Obj(HashMap<String, Json>),
    Arr(Vec<Json>),
    Str(String),
    Other,
}

fn json_str<'a>(obj: &'a HashMap<String, Json>, key: &str) -> Option<&'a str> {
    match obj.get(key) {
        Some(Json::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn parse_json(text: &str) -> Option<Json> {
    let mut p = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    p.value()
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self) -> Option<Json> {
        self.skip_ws();
        match *self.bytes.get(self.pos)? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Str),
            _ => self.primitive(),
        }
    }

    fn object(&mut self) -> Option<Json> {
        self.pos += 1; // '{'
        let mut map = HashMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Some(Json::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return None;
            }
            self.pos += 1;
            let val = self.value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(Json::Obj(map));
                }
                _ => return None,
            }
        }
    }

    fn array(&mut self) -> Option<Json> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Some(Json::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(Json::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.hex4()?;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            self.pos += 2;
                            let low = self.hex4()?;
                            let combined = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            out.push(char::from_u32(combined)?);
                        } else {
                            out.push(char::from_u32(u32::from(code))?);
                        }
                    }
                    _ => return None,
                }
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'"'
                    && self.bytes[self.pos] != b'\\'
                {
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                out.push_str(chunk);
            }
        }
        None
    }

    fn hex4(&mut self) -> Option<u16> {
        let slice = self.bytes.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        let s = std::str::from_utf8(slice).ok()?;
        u16::from_str_radix(s, 16).ok()
    }

    fn primitive(&mut self) -> Option<Json> {
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                break;
            }
            self.pos += 1;
        }
        (self.pos > start).then_some(Json::Other)
    }
}
