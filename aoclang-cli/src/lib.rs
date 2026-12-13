//! Автономный билдер и раннер для чистых `.aoc`-файлов.
//!
//! Переводит `.aoc` в Rust через `aoclang_core::compile`, кэширует сборку в `.aocbuild/`
//! (с лёгким рантаймом `aoclang` без процедурных макросов) и запускает нативный бинарник.

pub mod aocmap;
mod build_dir;
pub mod bundle_desktop;
pub mod ffi_build;
pub mod fullstack;
pub mod header_export;
pub mod manifest;
pub mod mobile_bundle;
mod project_lock;
pub mod rustmeta;
pub mod targets_driver;
pub mod targets_sys;

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use aoclang_core::diag::CompileError;
use aoclang_core::map::AocMap;
use aoclang_core::meta::AocMeta;
use aoclang_core::{CompileArtifact, CompileOptions, CompileProfile, CrateKind, EntryMode};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_RUNTIME_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../aoclang");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Init(InitOpts),
    Run(RunOpts),
    Build(BuildOpts),
    Bundle(bundle_desktop::BundleOpts),
    MobileBundle(mobile_bundle::MobileBundleOpts),
    Dev(fullstack::DevOpts),
    Test(TestOpts),
    Check(CheckOpts),
    Emit(EmitOpts),
    Help,
    Version,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitOpts {
    pub dir: Option<String>,
    pub profile: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestOpts {
    pub target: String,
    pub filter: Option<String>,
    pub build_dir: Option<PathBuf>,
    pub verbose: bool,
    pub verbose_rustc: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOpts {
    pub target: String,
    pub release: bool,
    pub part: Option<String>,
    pub input: Option<String>,
    pub build_dir: Option<PathBuf>,
    pub verbose: bool,
    pub verbose_rustc: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildOpts {
    pub target: String,
    pub target_triple: Option<String>,
    pub release: bool,
    pub out: Option<PathBuf>,
    pub build_dir: Option<PathBuf>,
    pub verbose: bool,
    pub verbose_rustc: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckOpts {
    pub target: String,
    pub json: bool,
    pub stdin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmitOpts {
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticSpan {
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
    pub message: String,
}

pub fn usage() -> &'static str {
    "\
aoc / aoclangc — компилятор и раннер для .aoc-файлов (aoclang)

Использование:
  aoclangc init [каталог] [--profile core|aoc|no_std]  Создать проект с aoclang.toml
  aoc run [файл|имя] [опции]      Собрать и запустить .aoc-файл или проект
  aoc build [файл|имя] [опции]    Собрать нативный бинарник или библиотеку
  aoclangc test [файл|имя] [фильтр] [опции] Собрать и запустить тесты (`test \"...\":`)
  aoclangc bundle [каталог|aoclang.toml] [опции] Подготовить файлы и сценарии упаковки (desktop/mobile)
  aoclangc dev --fullstack [каталог|aoclang.toml] [опции] Собрать фронтенд (wasm32) и запустить сервер
  aoc check [файл|имя] [опции]    Быстро проверить синтаксис и типы без rustc
  aoc emit [файл|имя]             Вывести сгенерированный Rust-код в stdout
  aoc <файл|имя> [опции]          Сокращение для `aoc run`

Опции `run`:
  -r, --release                   Сборка с оптимизациями (--release)
  -p, --part <1|2>                Запустить только указанную часть (AOC_PART)
  -i, --input <файл>              Указать файл ввода (AOC_INPUT)
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo build
      --verbose-rustc             Показать сырой вывод rustc без .aocmap

Опции `build`:
      --target <трипл|имя>        Целевой трипл или имя цели из [targets.*]
  -r, --release                   Сборка с оптимизациями (--release)
  -o, --out <путь>                Скопировать собранный бинарник в указанный путь
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo build
      --verbose-rustc             Показать сырой вывод rustc без .aocmap

Опции `test`:
      --filter <строка>           Фильтр имён тестов (или второй позиционный аргумент)
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo test
      --verbose-rustc             Показать сырой вывод rustc без .aocmap

Опции `bundle`:
      --target <цель>             Платформа: macos, windows, linux, all, ios, android, mobile
  -o, --out <каталог>             Каталог вывода артефактов (по умолчанию dist)

Опции `dev`:
      --fullstack                 Включить режим full-stack (обязательный флаг)
      --addr <хост:порт>          Адрес dev-сервера (по умолчанию AOC_DEV_ADDR или 127.0.0.1:3000)
      --check-only                Проверить сборку фронтенда и сервера без запуска
      --dry-run                   Сформировать план и исходники без вызова cargo
  -r, --release                   Сборка с оптимизациями (--release)
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo
      --verbose-rustc             Показать сырой вывод rustc

Опции `check`:
      --json                      Вывести диагностики в формате JSON (для IDE)
      --stdin                     Прочитать исходный код из stdin

Общие опции:
  -h, --help                      Показать эту справку
  -V, --version                   Показать версию"
}

/// Точка входа CLI, возвращает код завершения процесса:
/// `0` — успех, `1` — ошибка компиляции или сбой запущенной программы, `2` — ошибка аргументов/IO.
pub fn run_cli<I, S>(args: I) -> ExitCode
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let raw: Vec<String> = args.into_iter().map(Into::into).collect();
    let cmd = match parse_args(&raw) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("ошибка: {err}\n\nЗапустите `aoc --help` для справки.");
            return ExitCode::from(2);
        }
    };

    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match cmd {
        CliCommand::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        CliCommand::Version => {
            println!("aoc {VERSION}");
            ExitCode::SUCCESS
        }
        CliCommand::Init(opts) => cmd_init(&cwd, &opts),
        CliCommand::Emit(opts) => cmd_emit(&cwd, &opts),
        CliCommand::Check(opts) => cmd_check(&cwd, &opts),
        CliCommand::Build(opts) => cmd_build(&cwd, &opts),
        CliCommand::Bundle(opts) => cmd_bundle(&cwd, &opts),
        CliCommand::MobileBundle(opts) => cmd_mobile_bundle(&cwd, &opts),
        CliCommand::Dev(opts) => fullstack::cmd_dev(&cwd, &opts),
        CliCommand::Test(opts) => cmd_test(&cwd, &opts),
        CliCommand::Run(opts) => cmd_run(&cwd, &opts),
    }
}

pub fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    if args.is_empty() {
        return Ok(CliCommand::Help);
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" => Ok(CliCommand::Help),
        "-V" | "--version" | "version" => Ok(CliCommand::Version),
        "init" => parse_init_args(&args[1..]),
        "run" => parse_run_args(&args[1..]),
        "build" => parse_build_args(&args[1..]),
        "bundle" => parse_bundle_args(&args[1..]),
        "dev" => parse_dev_args(&args[1..]),
        "test" => parse_test_args(&args[1..]),
        "check" => parse_check_args(&args[1..]),
        "emit" => parse_emit_args(&args[1..]),
        first if !first.starts_with('-') => parse_run_args(args),
        unknown => Err(format!("неизвестная опция или команда «{unknown}»")),
    }
}

fn parse_init_args(args: &[String]) -> Result<CliCommand, String> {
    let mut dir: Option<String> = None;
    let mut profile = "core".to_string();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "--profile" => {
                let raw = take_value(args, &mut i, flag, inline)?;
                if !matches!(raw, "core" | "aoc" | "no_std") {
                    return Err(format!(
                        "неизвестный профиль «{raw}» (допустимы core, aoc, no_std)"
                    ));
                }
                profile = raw.to_string();
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды init"));
            }
            _ => {
                if dir.is_some() {
                    return Err(format!("лишний аргумент «{arg}» (каталог уже указан)"));
                }
                dir = Some(arg.to_string());
            }
        }
        i += 1;
    }
    Ok(CliCommand::Init(InitOpts { dir, profile }))
}

fn parse_test_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    let mut filter: Option<String> = None;
    let mut build_dir: Option<PathBuf> = None;
    let mut verbose = false;
    let mut verbose_rustc = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "-v" | "--verbose" if inline.is_none() => verbose = true,
            "--verbose-rustc" if inline.is_none() => verbose_rustc = true,
            "--build-dir" => {
                build_dir = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            "--filter" => {
                filter = Some(take_value(args, &mut i, flag, inline)?.to_string());
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды test"));
            }
            _ => {
                if target.is_none() {
                    target = Some(arg.to_string());
                } else if filter.is_none() {
                    filter = Some(arg.to_string());
                } else {
                    return Err(format!("лишний аргумент «{arg}» для команды test"));
                }
            }
        }
        i += 1;
    }
    Ok(CliCommand::Test(TestOpts {
        target: target.unwrap_or_default(),
        filter,
        build_dir,
        verbose,
        verbose_rustc,
    }))
}

fn take_value<'a>(
    args: &'a [String],
    idx: &mut usize,
    flag: &str,
    inline: Option<&'a str>,
) -> Result<&'a str, String> {
    if let Some(val) = inline {
        if val.is_empty() {
            return Err(format!("опция {flag} требует непустое значение"));
        }
        return Ok(val);
    }
    *idx += 1;
    let val = args
        .get(*idx)
        .ok_or_else(|| format!("опция {flag} требует значение"))?;
    if val.is_empty() {
        return Err(format!("опция {flag} требует непустое значение"));
    }
    Ok(val.as_str())
}

fn normalize_part(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "part1" => Ok("1".to_string()),
        "2" | "part2" => Ok("2".to_string()),
        other => Err(format!(
            "некорректный номер части «{other}» (ожидается 1 или 2)"
        )),
    }
}

fn parse_run_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    let mut release = false;
    let mut part: Option<String> = None;
    let mut input: Option<String> = None;
    let mut build_dir: Option<PathBuf> = None;
    let mut verbose = false;
    let mut verbose_rustc = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "-r" | "--release" if inline.is_none() => release = true,
            "-v" | "--verbose" if inline.is_none() => verbose = true,
            "--verbose-rustc" if inline.is_none() => verbose_rustc = true,
            "-p" | "--part" => {
                let raw = take_value(args, &mut i, flag, inline)?;
                part = Some(normalize_part(raw)?);
            }
            "-i" | "--input" => {
                input = Some(take_value(args, &mut i, flag, inline)?.to_string());
            }
            "--build-dir" => {
                build_dir = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды run"));
            }
            _ => {
                if target.is_some() {
                    return Err(format!("лишний аргумент «{arg}» (цель уже указана)"));
                }
                target = Some(arg.to_string());
            }
        }
        i += 1;
    }

    let target = target.unwrap_or_default();
    Ok(CliCommand::Run(RunOpts {
        target,
        release,
        part,
        input,
        build_dir,
        verbose,
        verbose_rustc,
    }))
}

fn parse_build_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    let mut target_triple: Option<String> = None;
    let mut release = false;
    let mut out: Option<PathBuf> = None;
    let mut build_dir: Option<PathBuf> = None;
    let mut verbose = false;
    let mut verbose_rustc = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "-r" | "--release" if inline.is_none() => release = true,
            "-v" | "--verbose" if inline.is_none() => verbose = true,
            "--verbose-rustc" if inline.is_none() => verbose_rustc = true,
            "--target" => {
                target_triple = Some(take_value(args, &mut i, flag, inline)?.to_string());
            }
            "-o" | "--out" => {
                out = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            "--build-dir" => {
                build_dir = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды build"));
            }
            _ => {
                if target.is_some() {
                    return Err(format!("лишний аргумент «{arg}» (цель уже указана)"));
                }
                target = Some(arg.to_string());
            }
        }
        i += 1;
    }

    let target = target.unwrap_or_default();
    Ok(CliCommand::Build(BuildOpts {
        target,
        target_triple,
        release,
        out,
        build_dir,
        verbose,
        verbose_rustc,
    }))
}

fn parse_bundle_args(args: &[String]) -> Result<CliCommand, String> {
    let mut project: Option<String> = None;
    let mut target = bundle_desktop::DesktopTarget::host_default();
    let mut mobile_target: Option<mobile_bundle::MobileTarget> = None;
    let mut out: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "--target" => {
                let val = take_value(args, &mut i, flag, inline)?;
                if let Ok(mt) = mobile_bundle::MobileTarget::parse(val) {
                    mobile_target = Some(mt);
                } else {
                    mobile_target = None;
                    target = bundle_desktop::DesktopTarget::parse(val)?;
                }
            }
            "-o" | "--out" => {
                out = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды bundle"));
            }
            _ => {
                if project.is_some() {
                    return Err(format!("лишний аргумент «{arg}» для команды bundle"));
                }
                project = Some(arg.to_string());
            }
        }
        i += 1;
    }
    if let Some(mt) = mobile_target {
        return Ok(CliCommand::MobileBundle(mobile_bundle::MobileBundleOpts {
            project: project.unwrap_or_default(),
            target: mt,
            out,
        }));
    }
    Ok(CliCommand::Bundle(bundle_desktop::BundleOpts {
        project: project.unwrap_or_default(),
        target,
        out,
    }))
}

fn parse_dev_args(args: &[String]) -> Result<CliCommand, String> {
    let mut fullstack = false;
    let mut target: Option<String> = None;
    let mut build_dir: Option<PathBuf> = None;
    let mut release = false;
    let mut dry_run = false;
    let mut check_only = false;
    let mut server_addr: Option<String> = None;
    let mut verbose = false;
    let mut verbose_rustc = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "--fullstack" if inline.is_none() => fullstack = true,
            "-r" | "--release" if inline.is_none() => release = true,
            "--dry-run" if inline.is_none() => dry_run = true,
            "--check-only" if inline.is_none() => check_only = true,
            "-v" | "--verbose" if inline.is_none() => verbose = true,
            "--verbose-rustc" if inline.is_none() => verbose_rustc = true,
            "--build-dir" => {
                build_dir = Some(PathBuf::from(take_value(args, &mut i, flag, inline)?));
            }
            "--addr" => {
                server_addr = Some(take_value(args, &mut i, flag, inline)?.to_string());
            }
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды dev"));
            }
            _ => {
                if target.is_some() {
                    return Err(format!("лишний аргумент «{arg}» для команды dev"));
                }
                target = Some(arg.to_string());
            }
        }
        i += 1;
    }

    Ok(CliCommand::Dev(fullstack::DevOpts {
        fullstack,
        target: target.unwrap_or_default(),
        build_dir,
        release,
        dry_run,
        check_only,
        server_addr,
        verbose,
        verbose_rustc,
    }))
}

fn parse_check_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    let mut json = false;
    let mut stdin = false;

    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--json" => json = true,
            "--stdin" => stdin = true,
            _ if arg.starts_with('-') => {
                return Err(format!("неизвестная опция «{arg}» для команды check"));
            }
            _ => {
                if target.is_some() {
                    return Err(format!("лишний аргумент «{arg}» (цель уже указана)"));
                }
                target = Some(arg.clone());
            }
        }
    }

    let target = target.unwrap_or_default();
    Ok(CliCommand::Check(CheckOpts {
        target,
        json,
        stdin,
    }))
}

fn parse_emit_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    for arg in args {
        if matches!(arg.as_str(), "-h" | "--help") {
            return Ok(CliCommand::Help);
        }
        if arg.starts_with('-') {
            return Err(format!("неизвестная опция «{arg}» для команды emit"));
        }
        if target.is_some() {
            return Err(format!("лишний аргумент «{arg}» (цель уже указана)"));
        }
        target = Some(arg.clone());
    }
    let target = target.unwrap_or_default();
    Ok(CliCommand::Emit(EmitOpts { target }))
}

fn split_long_flag(arg: &str) -> (&str, Option<&str>) {
    if arg.starts_with("--")
        && let Some((flag, val)) = arg.split_once('=')
    {
        return (flag, Some(val));
    }
    (arg, None)
}

/// Разрешает путь к `.aoc`-файлу: прямой путь, `<имя>.aoc`, `src/<имя>.aoc`, `src/bin/<имя>.aoc`, `days/<имя>.aoc`.
pub fn resolve_target(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err("пустой путь к .aoc-файлу".to_string());
    }
    let direct = cwd.join(raw);
    if direct.is_file() {
        return Ok(direct);
    }

    let mut checked = vec![direct];
    let has_aoc_ext = Path::new(raw)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("aoc"));
    if !has_aoc_ext {
        let with_ext = format!("{raw}.aoc");
        for candidate in [
            cwd.join(&with_ext),
            cwd.join("src").join(&with_ext),
            cwd.join("src").join("bin").join(&with_ext),
            cwd.join("days").join(&with_ext),
        ] {
            if candidate.is_file() {
                return Ok(candidate);
            }
            if !checked.contains(&candidate) {
                checked.push(candidate);
            }
        }
    }

    let listed = checked
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(",\n    ");
    Err(format!(
        "не найден файл «{raw}»; проверены пути:\n    {listed}"
    ))
}

/// Выводит имя программы/бинарника из имени `.aoc`-файла (`day01.aoc` -> `day01`).
pub fn program_name(path: &Path) -> Result<String, String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "не удалось определить имя программы из пути «{}»",
                path.display()
            )
        })?;

    let mut out = String::with_capacity(stem.len());
    for (idx, ch) in stem.chars().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if idx == 0 && ch.is_ascii_digit() {
                out.push_str("p_");
            }
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().all(|c| c == '_') {
        return Err(format!(
            "имя файла «{}» не содержит допустимых ASCII-символов для имени бинарника",
            path.display()
        ));
    }
    Ok(out)
}

/// Определяет корневой каталог проекта для `AOC_PROJECT_DIR` и `.aocbuild/`.
/// Для `.../2026/src/bin/day01.aoc`, `.../2026/src/day01.aoc`, `.../2026/days/day01.aoc` и
/// `.../2026/day01.aoc` одинаково возвращает `.../2026`.
pub fn infer_project_root(cwd: &Path, file_path: &Path) -> PathBuf {
    let abs = fs::canonicalize(file_path).unwrap_or_else(|_| {
        if file_path.is_absolute() {
            file_path.to_path_buf()
        } else {
            cwd.join(file_path)
        }
    });
    let Some(parent) = abs.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return cwd.to_path_buf();
    };
    let name = parent.file_name().and_then(|s| s.to_str());
    if name == Some("bin")
        && let Some(grand) = parent.parent()
        && grand.file_name().and_then(|s| s.to_str()) == Some("src")
        && let Some(root) = grand.parent()
    {
        return root.to_path_buf();
    }
    if matches!(name, Some("src" | "days"))
        && let Some(root) = parent.parent()
    {
        return root.to_path_buf();
    }
    parent.to_path_buf()
}

pub(crate) fn read_source_file(path: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("не удалось прочитать {}: {err}", path.display()))?;
    Ok(strip_bom(raw))
}

fn strip_bom(text: String) -> String {
    text.strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text)
}

pub(crate) fn display_path(cwd: &Path, path: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

/// Вычисляет точный диапазон `(line, col, end_col)` в 1-based символьных координатах для IDE и CLI.
pub fn diagnostic_span(source: &str, err: &CompileError) -> DiagnosticSpan {
    let line = err.line.max(1);
    let raw_line = source.split('\n').nth((line - 1) as usize).unwrap_or("");
    let line_text = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let line_chars: Vec<char> = line_text.chars().collect();
    let total_chars = line_chars.len();

    let (start_col, end_col) = if let Some(col) = err.col {
        let start_idx = (col.max(1) as usize - 1).min(total_chars);
        let tok_len = token_char_len(&line_chars[start_idx..]);
        let end_idx = (start_idx + tok_len).min(total_chars);
        let end_idx = if end_idx == start_idx {
            start_idx + 1
        } else {
            end_idx
        };
        ((start_idx + 1) as u32, (end_idx + 1) as u32)
    } else {
        let first_non_ws = line_chars
            .iter()
            .position(|c| !c.is_whitespace())
            .unwrap_or(0);
        let last_non_ws = line_chars
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map(|p| p + 1)
            .unwrap_or(first_non_ws + 1);
        ((first_non_ws + 1) as u32, (last_non_ws + 1) as u32)
    };

    DiagnosticSpan {
        line,
        col: start_col,
        end_col: end_col.max(start_col + 1),
        message: err.message.clone(),
    }
}

fn token_char_len(rest: &[char]) -> usize {
    let Some(&first) = rest.first() else {
        return 1;
    };
    if first.is_alphabetic() || first == '_' {
        let mut len = rest
            .iter()
            .take_while(|c| c.is_alphanumeric() || **c == '_')
            .count();
        if rest.get(len) == Some(&'!') {
            len += 1;
        }
        return len.max(1);
    }
    if first.is_ascii_digit() {
        return rest
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == '_' || **c == '.')
            .count()
            .max(1);
    }
    if first == '"' || first == '\'' {
        let mut i = 1;
        while i < rest.len() {
            if rest[i] == '\\' && i + 1 < rest.len() {
                i += 2;
                continue;
            }
            if rest[i] == first {
                return i + 1;
            }
            i += 1;
        }
        return rest.len().max(1);
    }
    let slice: String = rest.iter().take(4).collect();
    const MULTI: &[&str] = &[
        "|?>>", "|?>", "|>>", "|>", "..=", "..", "??", "<<", ">>", "=>", "++", "--", "**", "==",
        "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=",
    ];
    MULTI
        .iter()
        .find(|op| slice.starts_with(**op))
        .map_or(1, |op| op.chars().count())
}

pub fn render_diagnostics(path_label: &str, source: &str, errors: &[CompileError]) -> String {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut out = String::new();
    for (idx, err) in errors.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let span = diagnostic_span(source, err);
        let loc = match err.col {
            Some(c) => format!("{path_label}:{}:{c}", span.line),
            None => format!("{path_label}:{}", span.line),
        };
        out.push_str(&format!("{loc}: ошибка: {}\n", err.message));
        let raw_line = lines
            .get((span.line - 1) as usize)
            .copied()
            .unwrap_or("")
            .trim_end_matches(['\r', '\n']);
        if !raw_line.trim().is_empty() {
            let num = span.line.to_string();
            let pad = " ".repeat(num.len());
            out.push_str(&format!("  {num} | {raw_line}\n"));
            let mut caret_pad = String::new();
            for ch in raw_line.chars().take((span.col - 1) as usize) {
                caret_pad.push(if ch == '\t' { '\t' } else { ' ' });
            }
            let width = (span.end_col.saturating_sub(span.col)).max(1) as usize;
            let underline = if width > 1 {
                format!("^{}", "~".repeat(width - 1))
            } else {
                "^".to_string()
            };
            out.push_str(&format!("  {pad} | {caret_pad}{underline}\n"));
        }
    }
    out.trim_end_matches('\n').to_string()
}

pub fn format_diagnostics_json(source: &str, errors: &[CompileError]) -> String {
    let mut out = String::from("[");
    for (idx, err) in errors.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let span = diagnostic_span(source, err);
        out.push_str("{\"line\":");
        out.push_str(&span.line.to_string());
        out.push_str(",\"col\":");
        out.push_str(&span.col.to_string());
        out.push_str(",\"end_col\":");
        out.push_str(&span.end_col.to_string());
        out.push_str(",\"message\":");
        push_json_string(&mut out, &span.message);
        out.push('}');
    }
    out.push(']');
    out
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(crate) fn escape_toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn format_toml_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        key.to_string()
    } else {
        format!("\"{}\"", escape_toml_string(key))
    }
}

pub(crate) fn sanitize_c_rust_ident(raw: &str, fallback: &str) -> String {
    let mut out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.chars().all(|c| c == '_') {
        return fallback.to_string();
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert_str(0, "aoc_");
    }
    out
}

pub(crate) fn host_triple() -> &'static str {
    static HOST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HOST.get_or_init(|| {
        let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        if let Ok(out) = Command::new(rustc).arg("-vV").output()
            && out.status.success()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(triple) = stdout.lines().find_map(|line| line.strip_prefix("host: ")) {
                let trimmed = triple.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "aarch64-apple-darwin".to_string()
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            "x86_64-apple-darwin".to_string()
        } else if cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "musl"
        )) {
            "x86_64-unknown-linux-musl".to_string()
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "x86_64-unknown-linux-gnu".to_string()
        } else if cfg!(all(
            target_os = "linux",
            target_arch = "aarch64",
            target_env = "musl"
        )) {
            "aarch64-unknown-linux-musl".to_string()
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            "aarch64-unknown-linux-gnu".to_string()
        } else if cfg!(all(
            target_os = "windows",
            target_arch = "x86_64",
            target_env = "gnu"
        )) {
            "x86_64-pc-windows-gnu".to_string()
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            "x86_64-pc-windows-msvc".to_string()
        } else {
            format!("{}-unknown-{}", env::consts::ARCH, env::consts::OS)
        }
    })
}

pub(crate) fn resolve_runtime_path() -> Result<PathBuf, String> {
    if let Ok(val) = env::var("AOCLANG_RUNTIME_PATH")
        && !val.trim().is_empty()
    {
        let candidate = PathBuf::from(val);
        let abs = fs::canonicalize(&candidate).unwrap_or(candidate);
        if abs.join("Cargo.toml").is_file() {
            return Ok(abs);
        }
        return Err(format!(
            "не найден крейт рантайма `aoclang` по пути из AOCLANG_RUNTIME_PATH={}",
            abs.display()
        ));
    }

    let mut candidates = Vec::new();
    candidates.push(PathBuf::from(DEFAULT_RUNTIME_DIR));
    if let Ok(exe) = env::current_exe()
        && let Some(bin_dir) = exe.parent()
    {
        candidates.push(bin_dir.join("../share/aoclang/sdk/aoclang"));
    }
    if let Ok(home) = env::var("HOME")
        && !home.trim().is_empty()
    {
        let home_dir = PathBuf::from(home);
        candidates.push(home_dir.join(".local/share/aoclang/sdk/aoclang"));
        candidates.push(home_dir.join("Library/Application Support/aoclang/sdk/aoclang"));
    }

    for candidate in &candidates {
        if candidate.join("Cargo.toml").is_file() {
            return Ok(fs::canonicalize(candidate).unwrap_or_else(|_| candidate.clone()));
        }
    }

    Err(format!(
        "не найден крейт рантайма `aoclang` (проверены {} и ~/.local/share/aoclang/sdk/aoclang); установите SDK через `make install-sdk` или задайте AOCLANG_RUNTIME_PATH",
        DEFAULT_RUNTIME_DIR
    ))
}

fn parse_env_bool_value(key: &str, val: &str) -> Result<Option<bool>, String> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(Some(true)),
        "0" | "false" | "no" | "off" => Ok(Some(false)),
        _ => Err(format!(
            "некорректное значение переменной окружения {key}=«{val}» (ожидается 1/0, true/false, yes/no или on/off)"
        )),
    }
}

fn parse_env_bool(key: &str) -> Result<Option<bool>, String> {
    match env::var(key) {
        Ok(val) => parse_env_bool_value(key, &val),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(env::VarError::NotUnicode(_)) => Err(format!(
            "переменная окружения {key} содержит некорректную UTF-8 строку"
        )),
    }
}

pub(crate) fn forced_cargo_offline() -> Result<Option<bool>, String> {
    if let Some(v) = parse_env_bool("AOCLANG_OFFLINE")? {
        return Ok(Some(v));
    }
    parse_env_bool("CARGO_NET_OFFLINE")
}

fn cargo_metadata_command(manifest_path: &Path, triple: Option<&str>, offline: bool) -> Command {
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .args(["metadata", "--format-version=1", "--manifest-path"])
        .arg(manifest_path);
    if offline {
        cargo.arg("--offline");
    }
    if let Some(triple) = triple {
        cargo.arg("--filter-platform").arg(triple);
    }
    cargo
}

/// Check the versions and transitive dependencies actually selected by Cargo.
pub(crate) fn should_pass_cargo_offline(
    manifest_path: &Path,
    triple: Option<&str>,
) -> Result<bool, String> {
    if let Some(forced) = forced_cargo_offline()? {
        return Ok(forced);
    }
    Ok(cargo_metadata_command(manifest_path, triple, true)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success()))
}

pub(crate) fn write_if_changed(path: &Path, content: &str) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "выходной файл {} является символической ссылкой",
                path.display()
            ));
        }
        Ok(_) => {
            if let Ok(existing) = fs::read_to_string(path)
                && existing == content
            {
                return Ok(());
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!("не удалось проверить {}: {err}", path.display()));
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|err| format!("не удалось создать каталог {}: {err}", parent.display()))?;
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("aoc");
    let tmp_path = parent.join(format!(".{fname}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = fs::write(&tmp_path, content) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("не удалось записать {}: {err}", path.display()));
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("не удалось записать {}: {err}", path.display()));
    }
    Ok(())
}

struct ResolvedTarget {
    file_path: PathBuf,
    compile_opts: CompileOptions,
    manifest_path: Option<PathBuf>,
    manifest: Option<manifest::AocManifest>,
}

fn resolve_target_and_options(
    cwd: &Path,
    raw_target: &str,
    hint_msg: &str,
) -> Result<ResolvedTarget, String> {
    let manifest_path = manifest::find_manifest(cwd);
    let manifest = if let Some(ref mp) = manifest_path {
        Some(manifest::load_manifest(mp)?)
    } else {
        None
    };

    let file_path = if raw_target.trim().is_empty() {
        if let (Some(mp), Some(mf)) = (&manifest_path, &manifest) {
            let mdir = mp.parent().unwrap_or(cwd);
            mf.entry_file(mdir).ok_or_else(|| {
                format!(
                    "в {} не задан entry/bin/lib и не найден src/main.aoc",
                    mp.display()
                )
            })?
        } else {
            return Err(hint_msg.to_string());
        }
    } else {
        resolve_target(cwd, raw_target)?
    };

    let file_manifest_path = manifest::find_manifest(&file_path).or(manifest_path);
    let (final_mp, final_mf, mut compile_opts) = if let Some(mp) = file_manifest_path {
        let mf = manifest::load_manifest(&mp)?;
        let mdir = mp.parent().unwrap_or(cwd);
        let opts = mf.to_compile_options(mdir)?;
        (Some(mp), Some(mf), opts)
    } else {
        (None, None, CompileOptions::aoc_default())
    };
    if let Some(parent) = file_path.parent()
        && !compile_opts.import_roots.contains(&parent.to_path_buf())
    {
        compile_opts.import_roots.push(parent.to_path_buf());
    }

    Ok(ResolvedTarget {
        file_path,
        compile_opts,
        manifest_path: final_mp,
        manifest: final_mf,
    })
}

struct BuiltArtifact {
    bin_path: Option<PathBuf>,
    library: Option<PathBuf>,
    manifest_path: PathBuf,
    bin_name: String,
    is_lib: bool,
    project_root: PathBuf,
}

pub(crate) fn resolve_build_dir(
    cwd: &Path,
    build_dir_opt: Option<&Path>,
    project_root: &Path,
) -> PathBuf {
    if let Some(explicit) = build_dir_opt {
        if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            cwd.join(explicit)
        }
    } else if let Ok(env_dir) = env::var("AOC_BUILD_DIR")
        && !env_dir.trim().is_empty()
    {
        cwd.join(env_dir)
    } else {
        project_root.join(".aocbuild")
    }
}

struct PreparedBuild {
    _guard: build_dir::BuildDirGuard,
    package: String,
    manifest_path: PathBuf,
    name: String,
    is_lib: bool,
    project_root: PathBuf,
    label: String,
    aocmap: Option<AocMap>,
    resolved_triple: Option<String>,
    cargo_offline: bool,
}

fn prepare_build_crate(
    cwd: &Path,
    target: &str,
    target_triple: Option<&str>,
    hint_msg: &str,
    build_dir_opt: Option<&Path>,
    force_tests_mode: bool,
    is_release: bool,
) -> Result<PreparedBuild, (ExitCode, String)> {
    let mut resolved =
        resolve_target_and_options(cwd, target, hint_msg).map_err(|e| (ExitCode::from(2), e))?;
    let mut effective_triple = target_triple.map(str::to_string);
    if let Some(raw_target) = target_triple
        && let Some(mf) = resolved.manifest.as_ref()
        && let Some((key, tcfg)) = mf.find_target_config(raw_target)
        && key == raw_target
    {
        effective_triple = tcfg.primary_triple().map(str::to_string);
    }
    if let Some(ref triple) = effective_triple {
        targets_sys::apply_triple_to_compile_options(triple, None, &mut resolved.compile_opts)
            .map_err(|e| (ExitCode::from(2), e))?;
    }
    if let Some(raw_target) = target_triple
        && let Some(mf) = resolved.manifest.as_ref()
    {
        mf.apply_target_overrides(raw_target, &mut resolved.compile_opts);
    }
    resolved.compile_opts.debug_assertions = !is_release;
    if force_tests_mode {
        resolved.compile_opts.entry_mode = EntryMode::Tests;
    }
    let name = program_name(&resolved.file_path).map_err(|e| (ExitCode::from(2), e))?;
    let source = read_source_file(&resolved.file_path).map_err(|e| (ExitCode::from(2), e))?;
    let label = display_path(cwd, &resolved.file_path);

    let project_root = resolved
        .manifest_path
        .as_ref()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| infer_project_root(cwd, &resolved.file_path));
    let build_dir = resolve_build_dir(cwd, build_dir_opt, &project_root);
    let (driver_subdirs, driver_files) = match resolved.manifest.as_ref() {
        Some(mf) => {
            targets_driver::collect_driver_build_targets(mf).map_err(|e| (ExitCode::from(2), e))?
        }
        None => (Vec::new(), Vec::new()),
    };
    let sub_refs: Vec<&str> = driver_subdirs.iter().map(String::as_str).collect();
    let file_refs: Vec<&str> = driver_files.iter().map(String::as_str).collect();
    let _guard =
        build_dir::prepare_with_artifacts(&project_root, &build_dir, &sub_refs, &file_refs)
            .map_err(|e| (ExitCode::from(2), e))?;

    let runtime_path = resolve_runtime_path().map_err(|e| (ExitCode::from(2), e))?;
    let runtime_toml = escape_toml_string(&runtime_path.to_string_lossy());
    let rt_workspace = runtime_path.parent().unwrap_or(&runtime_path);
    let pkg_name = resolved
        .manifest
        .as_ref()
        .and_then(|m| m.package_name())
        .map(str::to_string)
        .unwrap_or_else(|| "aocbuild".to_string());
    manifest::validate_safe_path_component("package.name", &pkg_name)
        .map_err(|e| (ExitCode::from(2), e))?;
    let target_key = resolved.manifest.as_ref().and_then(|m| {
        target_triple.and_then(|target| m.find_target_config(target).map(|(key, _)| key))
    });
    let extra_deps = resolved
        .manifest
        .as_ref()
        .map(|m| m.render_build_rust_dependencies(&project_root, target_key.as_deref()))
        .unwrap_or_default();
    let (ffi_deps, ffi_build_deps) = ffi_build::render_ffi_cargo_sections(
        resolved.manifest.as_ref(),
        resolved.compile_opts.profile,
    );
    let is_lib = resolved.compile_opts.entry_mode == EntryMode::Lib;
    let safe_name_toml = escape_toml_string(&name);
    let safe_pkg_toml = escape_toml_string(&pkg_name);
    let cargo_target = if is_lib {
        let k = match resolved.compile_opts.crate_kind {
            CrateKind::Rlib => "rlib",
            CrateKind::Staticlib => "staticlib",
            CrateKind::Cdylib => "cdylib",
            CrateKind::Bin => "rlib",
        };
        format!("[lib]\npath = \"src/lib.rs\"\ncrate-type = [\"{k}\"]\n\n")
    } else {
        format!("[[bin]]\nname = \"{safe_name_toml}\"\npath = \"src/bin/{safe_name_toml}.rs\"\n\n")
    };
    let rt_deps = if resolved.compile_opts.standalone_rt {
        let mut lines = String::new();
        let rt_core_path =
            escape_toml_string(&rt_workspace.join("aoclang-rt-core").to_string_lossy());
        lines.push_str(&format!(
            "aoclang-rt-core = {{ path = \"{rt_core_path}\" }}\n"
        ));
        if resolved.compile_opts.alloc {
            let rt_alloc_path =
                escape_toml_string(&rt_workspace.join("aoclang-rt-alloc").to_string_lossy());
            lines.push_str(&format!(
                "aoclang-rt-alloc = {{ path = \"{rt_alloc_path}\" }}\n"
            ));
        }
        if resolved.compile_opts.profile == CompileProfile::Core {
            let rt_std_path =
                escape_toml_string(&rt_workspace.join("aoclang-rt-std").to_string_lossy());
            lines.push_str(&format!(
                "aoclang-rt-std = {{ path = \"{rt_std_path}\" }}\n"
            ));
        }
        lines
    } else {
        format!("aoclang = {{ path = \"{runtime_toml}\", default-features = false }}\n")
    };
    let release_profile_section =
        targets_sys::render_release_profile_toml(resolved.manifest.as_ref());
    let domain_dep = if resolved.compile_opts.standalone_rt
        && resolved.compile_opts.profile == CompileProfile::Core
    {
        format!("aoclang = {{ path = \"{runtime_toml}\", default-features = false }}\n")
    } else {
        String::new()
    };
    let render_manifest = |needs_aoc_runtime: bool| {
        let domain = if needs_aoc_runtime {
            domain_dep.as_str()
        } else {
            ""
        };
        format!(
            "# AUTO-GENERATED BY aoclangc — DO NOT EDIT\n\
         [workspace]\n\n\
         [package]\n\
         name = \"{safe_pkg_toml}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\
         build = \"build.rs\"\n\n\
         {cargo_target}\
         [dependencies]\n\
         {rt_deps}\
         {domain}\
         {extra_deps}\
         {ffi_deps}\
         {ffi_build_deps}\
         {release_profile_section}"
        )
    };
    let manifest_path = build_dir.join("Cargo.toml");
    let offline_after_metadata = if let Some(mf) = resolved
        .manifest
        .as_ref()
        .filter(|_| !extra_deps.is_empty())
    {
        let mut merged_mf = mf.clone();
        if let Some(key) = target_key.as_deref()
            && let Some(tcfg) = mf.target_config(key)
        {
            for (k, v) in tcfg.rust_dependencies {
                merged_mf.rust_dependencies.insert(k, v);
            }
        }
        write_if_changed(&manifest_path, &render_manifest(false))
            .map_err(|e| (ExitCode::from(2), e))?;
        crate::project_lock::sync_project_lock(&project_root, &build_dir)
            .map_err(|e| (ExitCode::from(2), e))?;
        Some(
            rustmeta::populate_build_extern_crates(
                &source,
                &mut resolved.compile_opts,
                &resolved.file_path,
                &merged_mf,
                &build_dir,
                effective_triple.as_deref(),
            )
            .map_err(|e| (ExitCode::from(2), e))?,
        )
    } else {
        let rustmeta_cache = build_dir.join("rustmeta");
        rustmeta::populate_extern_crates(
            &source,
            &mut resolved.compile_opts,
            Some(&resolved.file_path),
            resolved.manifest.as_ref(),
            resolved.manifest_path.as_deref().and_then(|p| p.parent()),
            &rustmeta_cache,
        );

        None
    };

    let artifact: CompileArtifact = aoclang_core::compile_with_options_and_entry(
        &name,
        &source,
        &resolved.compile_opts,
        Some(&resolved.file_path),
    )
    .map_err(|errors| {
        (
            ExitCode::from(1),
            render_diagnostics(&label, &source, &errors),
        )
    })?;

    let build_rs_path = build_dir.join("build.rs");
    let src_path = if is_lib {
        build_dir.join("src").join("lib.rs")
    } else {
        build_dir.join("src").join("bin").join(format!("{name}.rs"))
    };
    let gitignore_path = build_dir.join(".gitignore");

    let build_rs = ffi_build::try_render_build_rs(
        resolved.manifest_path.as_deref(),
        resolved.manifest.as_ref(),
        resolved.compile_opts.profile,
        &project_root,
        &resolved.file_path,
        &artifact.tracked_files,
    )
    .map_err(|e| (ExitCode::from(2), e))?;

    write_if_changed(&gitignore_path, "*\n").map_err(|e| (ExitCode::from(2), e))?;
    write_if_changed(&manifest_path, &render_manifest(artifact.needs_aoc_runtime))
        .map_err(|e| (ExitCode::from(2), e))?;
    if offline_after_metadata.is_none() {
        crate::project_lock::sync_project_lock(&project_root, &build_dir)
            .map_err(|e| (ExitCode::from(2), e))?;
    }
    write_if_changed(&build_rs_path, &build_rs).map_err(|e| (ExitCode::from(2), e))?;
    write_if_changed(&src_path, &artifact.rust_code).map_err(|e| (ExitCode::from(2), e))?;

    let cargo_cfg_inputs = ffi_build::CargoConfigInputs::from_manifest(
        resolved.manifest.as_ref(),
        resolved.compile_opts.profile,
        is_release,
        &resolved.compile_opts.target.arch,
    );
    let base_cfg = ffi_build::render_cargo_config(&cargo_cfg_inputs);
    let sys_cfg =
        targets_sys::render_selected_config(resolved.manifest.as_ref(), target_key.as_deref());
    if let Some(manifest) = resolved.manifest.as_ref() {
        for (tname, tcfg) in manifest.all_target_configs() {
            if tcfg.driver_model.is_some() || targets_driver::is_fpu_isolated(manifest, Some(&tcfg))
            {
                targets_driver::synthesize_driver_artifacts(manifest, Some(&tname), &build_dir)
                    .map_err(|e| (ExitCode::from(2), e))?;
            }
        }
        if manifest.targets.is_empty() && targets_driver::is_fpu_isolated(manifest, None) {
            targets_driver::synthesize_driver_artifacts(manifest, None, &build_dir)
                .map_err(|e| (ExitCode::from(2), e))?;
        }
    }
    let cargo_cfg_path = build_dir.join(".cargo").join("config.toml");
    if let Some(cfg_text) = targets_sys::merge_cargo_config(base_cfg, &sys_cfg) {
        write_if_changed(&cargo_cfg_path, &cfg_text).map_err(|e| (ExitCode::from(2), e))?;
    } else if cargo_cfg_path.is_file() {
        crate::build_dir::remove_config(&cargo_cfg_path).map_err(|e| (ExitCode::from(2), e))?;
    }

    let parsed_aocmap = if let Some(raw_map) = &artifact.aocmap {
        let map_path = build_dir.join(format!("{name}.aocmap"));
        write_if_changed(&map_path, raw_map).map_err(|e| (ExitCode::from(2), e))?;
        AocMap::from_json(raw_map).ok()
    } else {
        None
    };

    if let Some(meta_json) = &artifact.aocmeta {
        let meta_path = build_dir.join(format!("{name}.aocmeta"));
        write_if_changed(&meta_path, meta_json).map_err(|e| (ExitCode::from(2), e))?;

        if let Ok(parsed_meta) = AocMeta::from_json(meta_json) {
            let no_mangle_fns = header_export::extract_no_mangle_c_fns(&artifact.rust_code);
            let export_pkg = if pkg_name == "aocbuild" {
                name.as_str()
            } else {
                pkg_name.as_str()
            };
            if is_lib || header_export::has_c_exports(&parsed_meta, Some(&no_mangle_fns)) {
                let rendered = header_export::render_c_header_with_warnings(
                    export_pkg,
                    &parsed_meta,
                    Some(&no_mangle_fns),
                );
                for w in &rendered.warnings {
                    eprintln!("предупреждение (C-заголовок {export_pkg}.h): {w}");
                }
                let c_header = rendered.content;
                let build_inc = build_dir.join("include").join(format!("{export_pkg}.h"));
                write_if_changed(&build_inc, &c_header).map_err(|e| (ExitCode::from(2), e))?;

                let has_cpp = resolved
                    .manifest
                    .as_ref()
                    .is_some_and(|m| !m.cpp_dependencies.is_empty());
                let cpp_header = if has_cpp {
                    Some(header_export::render_cpp_header(export_pkg, &parsed_meta))
                } else {
                    None
                };
                if let Some(ref hpp) = cpp_header {
                    let build_hpp = build_dir.join("include").join(format!("{export_pkg}.hpp"));
                    write_if_changed(&build_hpp, hpp).map_err(|e| (ExitCode::from(2), e))?;
                }

                let export_to_project = is_lib
                    && (matches!(
                        resolved.compile_opts.crate_kind,
                        CrateKind::Staticlib | CrateKind::Cdylib
                    ) || resolved
                        .manifest
                        .as_ref()
                        .is_some_and(|m| m.effective_lib().is_some()));
                if export_to_project {
                    let proj_inc = project_root.join("include").join(format!("{export_pkg}.h"));
                    write_if_changed(&proj_inc, &c_header).map_err(|e| (ExitCode::from(2), e))?;
                    if let Some(ref hpp) = cpp_header {
                        let proj_hpp = project_root
                            .join("include")
                            .join(format!("{export_pkg}.hpp"));
                        write_if_changed(&proj_hpp, hpp).map_err(|e| (ExitCode::from(2), e))?;
                    }
                }
            }
        }
    }

    let cargo_offline = match offline_after_metadata {
        Some(v) => v,
        None => should_pass_cargo_offline(&manifest_path, effective_triple.as_deref())
            .map_err(|e| (ExitCode::from(2), e))?,
    };

    Ok(PreparedBuild {
        _guard,
        package: pkg_name,
        manifest_path,
        name,
        is_lib,
        project_root,
        label,
        aocmap: parsed_aocmap,
        resolved_triple: effective_triple,
        cargo_offline,
    })
}

fn cargo_config(cmd: &mut Command, manifest: &Path) {
    let path = manifest.with_file_name(".cargo").join("config.toml");
    if path.is_file() {
        cmd.arg("--config").arg(path);
    }
}

fn compile_and_build(
    cwd: &Path,
    target: &str,
    target_triple: Option<&str>,
    release: bool,
    build_dir_opt: Option<&Path>,
    verbose: bool,
    verbose_rustc: bool,
) -> Result<BuiltArtifact, (ExitCode, String)> {
    let PreparedBuild {
        _guard,
        package,
        manifest_path,
        name,
        is_lib,
        project_root,
        label,
        aocmap,
        resolved_triple,
        cargo_offline,
    } = prepare_build_crate(
        cwd,
        target,
        target_triple,
        "укажите .aoc-файл или имя дня (например, `aoc build day01`)",
        build_dir_opt,
        false,
        release,
    )?;

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.arg("build");
    if cargo_offline {
        cmd.arg("--offline");
    }
    cmd.arg("--manifest-path").arg(&manifest_path);
    cargo_config(&mut cmd, &manifest_path);
    if let Some(ref triple) = resolved_triple {
        cmd.arg("--target").arg(triple);
    }
    if is_lib {
        cmd.arg("--lib");
    } else {
        cmd.arg("--bin").arg(&name);
    }
    if release {
        cmd.arg("--release");
    }

    let verbose = verbose || verbose_rustc;
    cmd.arg("--message-format=json");
    if verbose {
        cmd.stderr(Stdio::inherit());
    }
    let output = cmd.output().map_err(|e| {
        (
            ExitCode::from(2),
            format!("не удалось запустить `{cargo}`: {e}"),
        )
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut bin_path = None;
    let mut library = None;
    let expected_manifest = manifest_path
        .canonicalize()
        .map_err(|e| (ExitCode::from(2), e.to_string()))?;
    let lib_name = package.replace('-', "_");
    let mut rendered = String::new();
    for line in stdout.lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if let Some(text) = message["message"]["rendered"].as_str() {
            if verbose {
                eprint!("{text}");
            }
            rendered.push_str(text);
        }
        if message["reason"] != "compiler-artifact"
            || message["profile"]["test"] == true
            || message["manifest_path"]
                .as_str()
                .and_then(|path| Path::new(path).canonicalize().ok())
                .as_ref()
                != Some(&expected_manifest)
        {
            continue;
        }
        let target = &message["target"];
        if !is_lib && target["name"] == name && target["kind"][0] == "bin" {
            bin_path = message["executable"].as_str().map(PathBuf::from);
        } else if is_lib
            && target["name"] == lib_name
            && let Some(kind) = target["kind"][0].as_str()
        {
            library = message["filenames"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| f.as_str())
                .map(PathBuf::from)
                .find(|path| {
                    matches!(
                        (kind, path.extension().and_then(|x| x.to_str())),
                        ("staticlib", Some("a" | "lib"))
                            | ("cdylib", Some("so" | "dylib" | "dll" | "wasm"))
                            | ("rlib" | "lib", Some("rlib"))
                    )
                });
        }
    }
    if !output.status.success() {
        if !verbose
            && let Some(ref map) = aocmap
            && let Some(mapped) = aocmap::map_cargo_json_errors(map, &label, &stdout)
        {
            return Err((ExitCode::from(1), mapped));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if verbose {
            rendered.clear();
        }
        return Err((
            ExitCode::from(1),
            format!("сборка Rust-кода для {label} завершилась с ошибкой\n{rendered}{stderr}"),
        ));
    }
    if !is_lib && !bin_path.as_ref().is_some_and(|p| p.is_file()) {
        return Err((
            ExitCode::from(2),
            format!(
                "Cargo не сообщил исполняемый файл {name} для {}",
                manifest_path.display()
            ),
        ));
    }

    Ok(BuiltArtifact {
        bin_path,
        library,
        manifest_path,
        bin_name: name,
        is_lib,
        project_root,
    })
}

fn cmd_init(cwd: &Path, opts: &InitOpts) -> ExitCode {
    let dir = match &opts.dir {
        Some(d) => {
            let p = Path::new(d);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                cwd.join(p)
            }
        }
        None => cwd.to_path_buf(),
    };
    if let Err(err) = fs::create_dir_all(dir.join("src")) {
        eprintln!(
            "ошибка: не удалось создать проект в {}: {err}",
            dir.display()
        );
        return ExitCode::from(2);
    }
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("aoc_project");
    let manifest_path = dir.join("aoclang.toml");
    if manifest_path.exists() {
        eprintln!("ошибка: {} уже существует", manifest_path.display());
        return ExitCode::from(2);
    }
    let manifest_content = manifest::default_manifest_toml(name, &opts.profile);
    if let Err(err) = fs::write(&manifest_path, manifest_content) {
        eprintln!(
            "ошибка: не удалось записать {}: {err}",
            manifest_path.display()
        );
        return ExitCode::from(2);
    }
    let entry_path = dir.join("src").join("main.aoc");
    if !entry_path.exists()
        && let Err(err) = fs::write(&entry_path, manifest::default_entry_source(&opts.profile))
    {
        eprintln!(
            "ошибка: не удалось записать {}: {err}",
            entry_path.display()
        );
        return ExitCode::from(2);
    }
    println!(
        "создан проект aoclang ({}) в {}",
        opts.profile,
        dir.display()
    );
    ExitCode::SUCCESS
}

fn cmd_test(cwd: &Path, opts: &TestOpts) -> ExitCode {
    let PreparedBuild {
        _guard,
        package: _,
        manifest_path,
        name,
        is_lib,
        project_root,
        label,
        aocmap,
        resolved_triple: _,
        cargo_offline,
    } = match prepare_build_crate(
        cwd,
        &opts.target,
        None,
        "укажите .aoc-файл или запустите в каталоге с aoclang.toml",
        opts.build_dir.as_deref(),
        true,
        false,
    ) {
        Ok(res) => res,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.arg("test");
    if cargo_offline {
        cmd.arg("--offline");
    }
    cmd.arg("--manifest-path").arg(&manifest_path);
    cargo_config(&mut cmd, &manifest_path);
    if is_lib {
        cmd.arg("--lib");
    } else {
        cmd.arg("--bin").arg(&name);
    }
    if let Some(filter) = &opts.filter {
        cmd.arg(filter);
    }
    cmd.env("AOC_PROJECT_DIR", &project_root);
    if !opts.verbose && !opts.verbose_rustc {
        cmd.arg("--quiet");
    }
    match cmd.status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => {
            if !opts.verbose_rustc
                && let Some(ref map) = aocmap
            {
                let mut diag_cmd = Command::new(&cargo);
                diag_cmd.args(["test", "--no-run"]);
                cargo_config(&mut diag_cmd, &manifest_path);
                if cargo_offline {
                    diag_cmd.arg("--offline");
                }
                diag_cmd
                    .args(["--message-format=json", "--manifest-path"])
                    .arg(&manifest_path);
                if is_lib {
                    diag_cmd.arg("--lib");
                } else {
                    diag_cmd.arg("--bin").arg(&name);
                }
                if let Ok(out) = diag_cmd.output()
                    && !out.status.success()
                {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    if let Some(mapped) = aocmap::map_cargo_json_errors(map, &label, &stdout) {
                        eprintln!("{mapped}");
                        return ExitCode::from(1);
                    }
                }
            }
            let code = status
                .code()
                .and_then(|c| u8::try_from(c).ok())
                .filter(|&c| c != 0)
                .unwrap_or(1);
            eprintln!("тесты для {label} завершились с ошибкой");
            ExitCode::from(code)
        }
        Err(err) => {
            eprintln!("ошибка: не удалось запустить `{cargo}`: {err}");
            ExitCode::from(2)
        }
    }
}

fn cmd_emit(cwd: &Path, opts: &EmitOpts) -> ExitCode {
    let mut resolved = match resolve_target_and_options(
        cwd,
        &opts.target,
        "укажите .aoc-файл или имя дня (например, `aoc emit day01`)",
    ) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let name = match program_name(&resolved.file_path) {
        Ok(n) => n,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let source = match read_source_file(&resolved.file_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let label = display_path(cwd, &resolved.file_path);
    let project_root = resolved
        .manifest_path
        .as_ref()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| infer_project_root(cwd, &resolved.file_path));
    let build_dir = resolve_build_dir(cwd, None, &project_root);
    if let Err(err) = build_dir::validate(&project_root, &build_dir) {
        eprintln!("ошибка: {err}");
        return ExitCode::from(2);
    }
    if let Some(mf) = resolved.manifest.as_ref() {
        if let Err(err) = rustmeta::populate_manifest_extern_crates(
            &source,
            &mut resolved.compile_opts,
            Some(&resolved.file_path),
            mf,
            &project_root,
            &build_dir,
            None,
            None,
        ) {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    } else {
        if let Err(err) = forced_cargo_offline() {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
        let rustmeta_cache = build_dir.join("rustmeta");
        rustmeta::populate_extern_crates(
            &source,
            &mut resolved.compile_opts,
            Some(&resolved.file_path),
            None,
            None,
            &rustmeta_cache,
        );
    }

    match aoclang_core::compile_with_options_and_entry(
        &name,
        &source,
        &resolved.compile_opts,
        Some(&resolved.file_path),
    ) {
        Ok(artifact) => {
            if let Err(err) = io::stdout().write_all(artifact.rust_code.as_bytes()) {
                eprintln!("ошибка записи в stdout: {err}");
                return ExitCode::from(2);
            }
            ExitCode::SUCCESS
        }
        Err(errors) => {
            eprintln!("{}", render_diagnostics(&label, &source, &errors));
            ExitCode::from(1)
        }
    }
}

fn cmd_check(cwd: &Path, opts: &CheckOpts) -> ExitCode {
    let (file_path, source, mut compile_opts, manifest_path, manifest) = if opts.stdin {
        let mut buf = String::new();
        if let Err(err) = io::stdin().read_to_string(&mut buf) {
            eprintln!("ошибка чтения stdin: {err}");
            return ExitCode::from(2);
        }
        let target_path = PathBuf::from(&opts.target);
        let mp = if !opts.target.trim().is_empty() {
            let abs_target = if target_path.is_absolute() {
                target_path.clone()
            } else {
                cwd.join(&target_path)
            };
            manifest::find_manifest(&abs_target).or_else(|| manifest::find_manifest(cwd))
        } else {
            manifest::find_manifest(cwd)
        };
        let (mf, co) = if let Some(ref p) = mp {
            let m = match manifest::load_manifest(p) {
                Ok(m) => m,
                Err(err) => {
                    eprintln!("ошибка: {err}");
                    return ExitCode::from(2);
                }
            };
            let opts = match m.to_compile_options(p.parent().unwrap_or(cwd)) {
                Ok(opts) => opts,
                Err(err) => {
                    eprintln!("ошибка: {err}");
                    return ExitCode::from(2);
                }
            };
            (Some(m), opts)
        } else {
            (None, CompileOptions::aoc_default())
        };
        (target_path, strip_bom(buf), co, mp, mf)
    } else {
        let resolved = match resolve_target_and_options(
            cwd,
            &opts.target,
            "укажите .aoc-файл или имя дня (например, `aoc check day01`)",
        ) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("ошибка: {err}");
                return ExitCode::from(2);
            }
        };
        let src = match read_source_file(&resolved.file_path) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("ошибка: {err}");
                return ExitCode::from(2);
            }
        };
        (
            resolved.file_path,
            src,
            resolved.compile_opts,
            resolved.manifest_path,
            resolved.manifest,
        )
    };

    let name = program_name(&file_path).unwrap_or_else(|_| "program".to_string());
    let label = display_path(cwd, &file_path);

    let entry = if opts.stdin {
        None
    } else {
        Some(file_path.as_path())
    };
    let project_root = manifest_path
        .as_ref()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| infer_project_root(cwd, &file_path));
    let check_build_dir = if opts.stdin {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in project_root.to_string_lossy().as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        env::temp_dir().join(format!("aoclang-rustmeta-stdin-{h:016x}"))
    } else {
        resolve_build_dir(cwd, None, &project_root)
    };
    if let Err(err) = build_dir::validate(&project_root, &check_build_dir) {
        eprintln!("ошибка: {err}");
        return ExitCode::from(2);
    }
    if let Some(mf) = manifest.as_ref() {
        if let Err(err) = rustmeta::populate_manifest_extern_crates(
            &source,
            &mut compile_opts,
            entry,
            mf,
            &project_root,
            &check_build_dir,
            None,
            None,
        ) {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    } else {
        if let Err(err) = forced_cargo_offline() {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
        let cache_dir = check_build_dir.join("rustmeta");
        rustmeta::populate_extern_crates(&source, &mut compile_opts, entry, None, None, &cache_dir);
    }

    match aoclang_core::compile_with_options_and_entry(&name, &source, &compile_opts, entry) {
        Ok(_) => {
            if opts.json {
                println!("[]");
            }
            ExitCode::SUCCESS
        }
        Err(errors) => {
            if opts.json {
                println!("{}", format_diagnostics_json(&source, &errors));
            } else {
                eprintln!("{}", render_diagnostics(&label, &source, &errors));
            }
            ExitCode::from(1)
        }
    }
}

fn cmd_bundle(cwd: &Path, opts: &bundle_desktop::BundleOpts) -> ExitCode {
    let project_path = if opts.project.trim().is_empty() {
        cwd.to_path_buf()
    } else {
        let p = PathBuf::from(&opts.project);
        let abs = if p.is_absolute() { p } else { cwd.join(p) };
        if !abs.exists() {
            eprintln!(
                "ошибка: указанный путь проекта не найден: {}",
                abs.display()
            );
            return ExitCode::from(2);
        }
        abs
    };
    let manifest_path = if project_path.is_file()
        && project_path.file_name().and_then(|n| n.to_str()) == Some("aoclang.toml")
    {
        Some(project_path.clone())
    } else {
        manifest::find_manifest(&project_path)
    };
    let loaded_manifest = match manifest_path.as_ref() {
        Some(mp) => match manifest::load_manifest(mp) {
            Ok(m) => Some(m),
            Err(err) => {
                eprintln!("ошибка: {err}");
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    let project_root = manifest_path
        .as_ref()
        .and_then(|mp| mp.parent().map(PathBuf::from))
        .unwrap_or_else(|| {
            if project_path.is_dir() {
                project_path
            } else {
                cwd.to_path_buf()
            }
        });
    let out_dir = match &opts.out {
        Some(p) if p.is_absolute() => p.clone(),
        Some(p) => cwd.join(p),
        None => project_root.join("dist"),
    };
    match bundle_desktop::synthesize_desktop_bundles(
        &project_root,
        loaded_manifest.as_ref(),
        opts.target,
        &out_dir,
    ) {
        Ok(report) => {
            for f in &report.generated_files {
                println!("{}", f.display());
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("ошибка: {err}");
            ExitCode::from(2)
        }
    }
}

fn cmd_mobile_bundle(cwd: &Path, opts: &mobile_bundle::MobileBundleOpts) -> ExitCode {
    let project_path = if opts.project.trim().is_empty() {
        cwd.to_path_buf()
    } else {
        let p = PathBuf::from(&opts.project);
        let abs = if p.is_absolute() { p } else { cwd.join(p) };
        if !abs.exists() {
            eprintln!(
                "ошибка: указанный путь проекта не найден: {}",
                abs.display()
            );
            return ExitCode::from(2);
        }
        abs
    };
    let manifest_path = if project_path.is_file()
        && project_path.file_name().and_then(|n| n.to_str()) == Some("aoclang.toml")
    {
        Some(project_path.clone())
    } else {
        manifest::find_manifest(&project_path)
    };
    let Some(mp) = manifest_path else {
        eprintln!("ошибка: не найден aoclang.toml для мобильного бандла");
        return ExitCode::from(2);
    };
    let loaded_manifest = match manifest::load_manifest(&mp) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let project_root = mp
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| cwd.to_path_buf());
    let out_dir = match &opts.out {
        Some(p) if p.is_absolute() => p.clone(),
        Some(p) => cwd.join(p),
        None => project_root.join("dist"),
    };
    let resolved_opts = mobile_bundle::MobileBundleOpts {
        project: opts.project.clone(),
        target: opts.target,
        out: Some(out_dir),
    };
    match mobile_bundle::bundle_mobile_project(&loaded_manifest, &project_root, &resolved_opts) {
        Ok(report) => {
            for f in &report.generated_files {
                println!("{}", f.display());
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("ошибка: {err}");
            ExitCode::from(2)
        }
    }
}

fn cmd_build(cwd: &Path, opts: &BuildOpts) -> ExitCode {
    let artifact = match compile_and_build(
        cwd,
        &opts.target,
        opts.target_triple.as_deref(),
        opts.release,
        opts.build_dir.as_deref(),
        opts.verbose,
        opts.verbose_rustc,
    ) {
        Ok(a) => a,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    let _ = (&artifact.manifest_path, &artifact.bin_name, artifact.is_lib);
    if let Some(dest) = &opts.out {
        let Some(bin_path) = artifact.bin_path.as_ref().or(artifact.library.as_ref()) else {
            eprintln!("ошибка: Cargo не сообщил артефакт для --out");
            return ExitCode::from(2);
        };
        let dest_abs = if dest.is_absolute() {
            dest.clone()
        } else {
            cwd.join(dest)
        };
        if let Some(parent) = dest_abs.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = fs::create_dir_all(parent)
        {
            eprintln!(
                "ошибка: не удалось создать каталог {}: {err}",
                parent.display()
            );
            return ExitCode::from(2);
        }
        if dest_abs.is_file() && bin_path.canonicalize().ok() == dest_abs.canonicalize().ok() {
            println!("{}", dest_abs.display());
            return ExitCode::SUCCESS;
        }
        if let Err(err) = fs::copy(bin_path, &dest_abs) {
            eprintln!(
                "ошибка: не удалось скопировать бинарник в {}: {err}",
                dest_abs.display()
            );
            return ExitCode::from(2);
        }
        println!("{}", dest_abs.display());
    } else if let Some(ref bin_path) = artifact.bin_path {
        println!("{}", bin_path.display());
    } else {
        println!("{}", artifact.manifest_path.display());
    }
    ExitCode::SUCCESS
}

fn cmd_run(cwd: &Path, opts: &RunOpts) -> ExitCode {
    let artifact = match compile_and_build(
        cwd,
        &opts.target,
        None,
        opts.release,
        opts.build_dir.as_deref(),
        opts.verbose,
        opts.verbose_rustc,
    ) {
        Ok(a) => a,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    let Some(ref bin_path) = artifact.bin_path else {
        eprintln!("ошибка: цель является библиотекой и не может быть запущена напрямую");
        return ExitCode::from(2);
    };
    let mut run = Command::new(bin_path);
    if env::var("AOC_PROJECT_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .is_none()
    {
        run.env("AOC_PROJECT_DIR", &artifact.project_root);
    }
    if let Some(part) = &opts.part {
        run.env("AOC_PART", part);
    }
    if let Some(input) = &opts.input {
        let input_path = Path::new(input);
        let resolved_input = if input_path.is_absolute() || cwd.join(input_path).is_file() {
            input_path.to_path_buf()
        } else {
            let in_project = artifact.project_root.join(input_path);
            if in_project.is_file() {
                in_project
            } else {
                input_path.to_path_buf()
            }
        };
        run.env("AOC_INPUT", resolved_input);
    }

    match run.status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => {
            let code = status
                .code()
                .and_then(|c| u8::try_from(c).ok())
                .filter(|&c| c != 0)
                .unwrap_or(1);
            ExitCode::from(code)
        }
        Err(err) => {
            eprintln!("ошибка: не удалось запустить {}: {err}", bin_path.display());
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parses_subcommands_and_shorthand() {
        assert_eq!(parse_args(&[]).unwrap(), CliCommand::Help);
        assert_eq!(parse_args(&s(&["--help"])).unwrap(), CliCommand::Help);
        assert_eq!(parse_args(&s(&["-V"])).unwrap(), CliCommand::Version);

        assert_eq!(
            parse_args(&s(&[
                "run",
                "-r",
                "day01",
                "-p",
                "2",
                "--input=day01.test.txt"
            ]))
            .unwrap(),
            CliCommand::Run(RunOpts {
                target: "day01".to_string(),
                release: true,
                part: Some("2".to_string()),
                input: Some("day01.test.txt".to_string()),
                build_dir: None,
                verbose: false,
                verbose_rustc: false,
            })
        );

        assert_eq!(
            parse_args(&s(&["day01.aoc", "--release", "--part=part1"])).unwrap(),
            CliCommand::Run(RunOpts {
                target: "day01.aoc".to_string(),
                release: true,
                part: Some("1".to_string()),
                input: None,
                build_dir: None,
                verbose: false,
                verbose_rustc: false,
            })
        );

        assert_eq!(
            parse_args(&s(&["check", "--json", "--stdin", "day01.aoc"])).unwrap(),
            CliCommand::Check(CheckOpts {
                target: "day01.aoc".to_string(),
                json: true,
                stdin: true,
            })
        );

        assert_eq!(
            parse_args(&s(&[
                "build",
                "day02",
                "-r",
                "-o",
                "out/day02",
                "--verbose-rustc"
            ]))
            .unwrap(),
            CliCommand::Build(BuildOpts {
                target: "day02".to_string(),
                target_triple: None,
                release: true,
                out: Some(PathBuf::from("out/day02")),
                build_dir: None,
                verbose: false,
                verbose_rustc: true,
            })
        );

        assert_eq!(
            parse_args(&s(&["bundle", "--target", "all", "-o", "dist"])).unwrap(),
            CliCommand::Bundle(bundle_desktop::BundleOpts {
                project: String::new(),
                target: bundle_desktop::DesktopTarget::All,
                out: Some(PathBuf::from("dist")),
            })
        );

        assert_eq!(
            parse_args(&s(&["dev", "--fullstack", "--dry-run", "--check-only"])).unwrap(),
            CliCommand::Dev(fullstack::DevOpts {
                fullstack: true,
                target: String::new(),
                build_dir: None,
                release: false,
                dry_run: true,
                check_only: true,
                server_addr: None,
                verbose: false,
                verbose_rustc: false,
            })
        );

        assert!(parse_args(&s(&["run", "day01", "-p", "3"])).is_err());
        assert!(parse_args(&s(&["--unknown"])).is_err());
    }

    #[test]
    fn sanitizes_program_names() {
        assert_eq!(program_name(Path::new("day01.aoc")).unwrap(), "day01");
        assert_eq!(program_name(Path::new("src/day-02.aoc")).unwrap(), "day_02");
        assert_eq!(program_name(Path::new("01.aoc")).unwrap(), "p_01");
        assert!(program_name(Path::new("...aoc")).is_err());
    }

    #[test]
    fn infers_project_root_across_layouts() {
        let cwd = Path::new("/tmp/aoc/2026");
        assert_eq!(
            infer_project_root(cwd, Path::new("day01.aoc")),
            PathBuf::from("/tmp/aoc/2026")
        );
        assert_eq!(
            infer_project_root(cwd, Path::new("/tmp/aoc/2026/day01.aoc")),
            PathBuf::from("/tmp/aoc/2026")
        );
        assert_eq!(
            infer_project_root(cwd, Path::new("/tmp/aoc/2026/src/day01.aoc")),
            PathBuf::from("/tmp/aoc/2026")
        );
        assert_eq!(
            infer_project_root(cwd, Path::new("/tmp/aoc/2026/src/bin/day01.aoc")),
            PathBuf::from("/tmp/aoc/2026")
        );
        assert_eq!(
            infer_project_root(cwd, Path::new("/tmp/aoc/2026/days/day01.aoc")),
            PathBuf::from("/tmp/aoc/2026")
        );
    }

    #[test]
    fn json_diagnostics_escape_and_compute_token_span() {
        let src = "part1:\n    print(unknown_var)\n";
        let err = CompileError::with_col(2, 11, "неизвестное имя \"unknown_var\"\nстрока");
        let json = format_diagnostics_json(src, &[err]);
        assert_eq!(
            json,
            r#"[{"line":2,"col":11,"end_col":22,"message":"неизвестное имя \"unknown_var\"\nстрока"}]"#
        );
    }

    #[test]
    fn json_diagnostics_without_col_span_trimmed_line() {
        let src = "part1:\n    x = 1 + \"a\"\n";
        let err = CompileError::new(2, "несовместимые типы");
        let span = diagnostic_span(src, &err);
        assert_eq!(span.line, 2);
        assert_eq!(span.col, 5);
        assert_eq!(span.end_col, 16);
    }

    #[test]
    fn parse_env_bool_value_accepts_known_values_and_rejects_typos() {
        assert_eq!(parse_env_bool_value("AOCLANG_OFFLINE", "").unwrap(), None);
        assert_eq!(
            parse_env_bool_value("AOCLANG_OFFLINE", "   ").unwrap(),
            None
        );
        for truthy in ["1", "true", "TRUE", "yes", "On"] {
            assert_eq!(
                parse_env_bool_value("AOCLANG_OFFLINE", truthy).unwrap(),
                Some(true),
                "{truthy}"
            );
        }
        for falsy in ["0", "false", "FALSE", "no", "Off"] {
            assert_eq!(
                parse_env_bool_value("AOCLANG_OFFLINE", falsy).unwrap(),
                Some(false),
                "{falsy}"
            );
        }
        for invalid in ["always", "2", "t", "enabled"] {
            let err = parse_env_bool_value("AOCLANG_OFFLINE", invalid).unwrap_err();
            assert!(err.contains("AOCLANG_OFFLINE"), "{err}");
            assert!(err.contains(invalid), "{err}");
        }
    }

    #[test]
    fn usage_documents_all_subcommand_options() {
        let help = usage();
        for needle in [
            "Опции `run`:",
            "Опции `build`:",
            "--target <трипл|имя>",
            "Опции `test`:",
            "--filter",
            "Опции `bundle`:",
            "ios, android, mobile",
            "Опции `dev`:",
            "--fullstack",
            "--addr",
            "--check-only",
            "--dry-run",
            "Опции `check`:",
            "--json",
            "--stdin",
        ] {
            assert!(
                help.contains(needle),
                "missing `{needle}` in usage:\n{help}"
            );
        }
    }
}
