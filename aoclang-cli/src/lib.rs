//! Автономный билдер и раннер для чистых `.aoc`-файлов.
//!
//! Переводит `.aoc` в Rust через `aoclang_core::compile`, кэширует сборку в `.aocbuild/`
//! (с лёгким рантаймом `aoclang` без процедурных макросов) и запускает нативный бинарник.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use aoclang_core::diag::CompileError;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_RUNTIME_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../aoclang");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliCommand {
    Run(RunOpts),
    Build(BuildOpts),
    Check(CheckOpts),
    Emit(EmitOpts),
    Help,
    Version,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOpts {
    pub target: String,
    pub release: bool,
    pub part: Option<String>,
    pub input: Option<String>,
    pub build_dir: Option<PathBuf>,
    pub verbose: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildOpts {
    pub target: String,
    pub release: bool,
    pub out: Option<PathBuf>,
    pub build_dir: Option<PathBuf>,
    pub verbose: bool,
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
aoc — компилятор и раннер для .aoc-файлов (aoclang)

Использование:
  aoc run <файл|имя> [опции]      Собрать и запустить .aoc-файл
  aoc build <файл|имя> [опции]    Собрать нативный бинарник
  aoc check <файл|имя> [опции]    Быстро проверить синтаксис и типы без rustc
  aoc emit <файл|имя>             Вывести сгенерированный Rust-код в stdout
  aoc <файл|имя> [опции]          Сокращение для `aoc run`

Опции `run`:
  -r, --release                   Сборка с оптимизациями (--release)
  -p, --part <1|2>                Запустить только указанную часть (AOC_PART)
  -i, --input <файл>              Указать файл ввода (AOC_INPUT)
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo build

Опции `build`:
  -r, --release                   Сборка с оптимизациями (--release)
  -o, --out <путь>                Скопировать собранный бинарник в указанный путь
      --build-dir <каталог>       Каталог кэша сборки (по умолчанию .aocbuild)
  -v, --verbose                   Показать вывод cargo build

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
        CliCommand::Emit(opts) => cmd_emit(&cwd, &opts),
        CliCommand::Check(opts) => cmd_check(&cwd, &opts),
        CliCommand::Build(opts) => cmd_build(&cwd, &opts),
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
        "run" => parse_run_args(&args[1..]),
        "build" => parse_build_args(&args[1..]),
        "check" => parse_check_args(&args[1..]),
        "emit" => parse_emit_args(&args[1..]),
        first if !first.starts_with('-') => parse_run_args(args),
        unknown => Err(format!("неизвестная опция или команда «{unknown}»")),
    }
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

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "-r" | "--release" if inline.is_none() => release = true,
            "-v" | "--verbose" if inline.is_none() => verbose = true,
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

    let target = target
        .ok_or_else(|| "укажите .aoc-файл или имя дня (например, `aoc run day01`)".to_string())?;
    Ok(CliCommand::Run(RunOpts {
        target,
        release,
        part,
        input,
        build_dir,
        verbose,
    }))
}

fn parse_build_args(args: &[String]) -> Result<CliCommand, String> {
    let mut target: Option<String> = None;
    let mut release = false;
    let mut out: Option<PathBuf> = None;
    let mut build_dir: Option<PathBuf> = None;
    let mut verbose = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = split_long_flag(arg);
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliCommand::Help),
            "-r" | "--release" if inline.is_none() => release = true,
            "-v" | "--verbose" if inline.is_none() => verbose = true,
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

    let target = target
        .ok_or_else(|| "укажите .aoc-файл или имя дня (например, `aoc build day01`)".to_string())?;
    Ok(CliCommand::Build(BuildOpts {
        target,
        release,
        out,
        build_dir,
        verbose,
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

    let target = target
        .ok_or_else(|| "укажите .aoc-файл или имя дня (например, `aoc check day01`)".to_string())?;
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
    let target = target
        .ok_or_else(|| "укажите .aoc-файл или имя дня (например, `aoc emit day01`)".to_string())?;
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

fn read_source_file(path: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("не удалось прочитать {}: {err}", path.display()))?;
    Ok(strip_bom(raw))
}

fn strip_bom(text: String) -> String {
    text.strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text)
}

fn display_path(cwd: &Path, path: &Path) -> String {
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

fn escape_toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn resolve_runtime_path() -> Result<PathBuf, String> {
    let candidate = match env::var("AOCLANG_RUNTIME_PATH") {
        Ok(val) if !val.trim().is_empty() => PathBuf::from(val),
        _ => PathBuf::from(DEFAULT_RUNTIME_DIR),
    };
    let abs = fs::canonicalize(&candidate).unwrap_or(candidate);
    if !abs.join("Cargo.toml").is_file() {
        return Err(format!(
            "не найден крейт рантайма `aoclang` по пути {}; задайте переменную AOCLANG_RUNTIME_PATH",
            abs.display()
        ));
    }
    Ok(abs)
}

fn write_if_changed(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(existing) = fs::read_to_string(path)
        && existing == content
    {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("не удалось создать каталог {}: {err}", parent.display()))?;
    }
    fs::write(path, content).map_err(|err| format!("не удалось записать {}: {err}", path.display()))
}

struct BuiltArtifact {
    bin_path: PathBuf,
    project_root: PathBuf,
}

fn compile_and_build(
    cwd: &Path,
    target: &str,
    release: bool,
    build_dir_opt: Option<&Path>,
    verbose: bool,
) -> Result<BuiltArtifact, (ExitCode, String)> {
    let file_path = resolve_target(cwd, target).map_err(|e| (ExitCode::from(2), e))?;
    let name = program_name(&file_path).map_err(|e| (ExitCode::from(2), e))?;
    let source = read_source_file(&file_path).map_err(|e| (ExitCode::from(2), e))?;
    let label = display_path(cwd, &file_path);

    let generated = aoclang_core::compile(&name, &source).map_err(|errors| {
        (
            ExitCode::from(1),
            render_diagnostics(&label, &source, &errors),
        )
    })?;

    let project_root = infer_project_root(cwd, &file_path);
    let build_dir = if let Some(explicit) = build_dir_opt {
        if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            cwd.join(explicit)
        }
    } else if let Ok(env_dir) = env::var("AOC_BUILD_DIR")
        && !env_dir.trim().is_empty()
    {
        PathBuf::from(env_dir)
    } else {
        project_root.join(".aocbuild")
    };

    let runtime_path = resolve_runtime_path().map_err(|e| (ExitCode::from(2), e))?;
    let runtime_toml = escape_toml_string(&runtime_path.to_string_lossy());
    let manifest = format!(
        "[workspace]\n\n\
         [package]\n\
         name = \"aocbuild\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [dependencies]\n\
         aoclang = {{ path = \"{runtime_toml}\", default-features = false }}\n"
    );

    let manifest_path = build_dir.join("Cargo.toml");
    let src_path = build_dir.join("src").join("bin").join(format!("{name}.rs"));
    let gitignore_path = build_dir.join(".gitignore");

    write_if_changed(&gitignore_path, "*\n").map_err(|e| (ExitCode::from(2), e))?;
    write_if_changed(&manifest_path, &manifest).map_err(|e| (ExitCode::from(2), e))?;
    write_if_changed(&src_path, &generated).map_err(|e| (ExitCode::from(2), e))?;

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.arg("build")
        .arg("--offline")
        .arg("--manifest-path")
        .arg(&manifest_path)
        .arg("--bin")
        .arg(&name);
    if release {
        cmd.arg("--release");
    }

    if verbose {
        let status = cmd.status().map_err(|err| {
            (
                ExitCode::from(2),
                format!("не удалось запустить `{cargo}`: {err}"),
            )
        })?;
        if !status.success() {
            return Err((
                ExitCode::from(1),
                format!("сборка Rust-кода для {label} завершилась с ошибкой"),
            ));
        }
    } else {
        cmd.arg("--quiet")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = cmd.output().map_err(|err| {
            (
                ExitCode::from(2),
                format!("не удалось запустить `{cargo}`: {err}"),
            )
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let msg = if stderr.trim().is_empty() {
                format!("внутренняя ошибка сборки Rust-кода для {label}")
            } else {
                format!("внутренняя ошибка сборки Rust-кода для {label}:\n{stderr}")
            };
            return Err((ExitCode::from(1), msg));
        }
    }

    let profile = if release { "release" } else { "debug" };
    let bin_name = format!("{name}{}", env::consts::EXE_SUFFIX);
    let bin_path = build_dir.join("target").join(profile).join(bin_name);
    if !bin_path.is_file() {
        return Err((
            ExitCode::from(2),
            format!(
                "собранный бинарник не найден по пути {}",
                bin_path.display()
            ),
        ));
    }

    Ok(BuiltArtifact {
        bin_path,
        project_root,
    })
}

fn cmd_emit(cwd: &Path, opts: &EmitOpts) -> ExitCode {
    let file_path = match resolve_target(cwd, &opts.target) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let name = match program_name(&file_path) {
        Ok(n) => n,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let source = match read_source_file(&file_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("ошибка: {err}");
            return ExitCode::from(2);
        }
    };
    let label = display_path(cwd, &file_path);

    match aoclang_core::compile(&name, &source) {
        Ok(code) => {
            if let Err(err) = io::stdout().write_all(code.as_bytes()) {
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
    let (file_path, source) = if opts.stdin {
        let mut buf = String::new();
        if let Err(err) = io::stdin().read_to_string(&mut buf) {
            eprintln!("ошибка чтения stdin: {err}");
            return ExitCode::from(2);
        }
        (PathBuf::from(&opts.target), strip_bom(buf))
    } else {
        let path = match resolve_target(cwd, &opts.target) {
            Ok(p) => p,
            Err(err) => {
                eprintln!("ошибка: {err}");
                return ExitCode::from(2);
            }
        };
        let src = match read_source_file(&path) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("ошибка: {err}");
                return ExitCode::from(2);
            }
        };
        (path, src)
    };

    let name = program_name(&file_path).unwrap_or_else(|_| "program".to_string());
    let label = display_path(cwd, &file_path);

    match aoclang_core::compile(&name, &source) {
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

fn cmd_build(cwd: &Path, opts: &BuildOpts) -> ExitCode {
    let artifact = match compile_and_build(
        cwd,
        &opts.target,
        opts.release,
        opts.build_dir.as_deref(),
        opts.verbose,
    ) {
        Ok(a) => a,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    if let Some(dest) = &opts.out {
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
        if let Err(err) = fs::copy(&artifact.bin_path, &dest_abs) {
            eprintln!(
                "ошибка: не удалось скопировать бинарник в {}: {err}",
                dest_abs.display()
            );
            return ExitCode::from(2);
        }
        println!("{}", dest_abs.display());
    } else {
        println!("{}", artifact.bin_path.display());
    }
    ExitCode::SUCCESS
}

fn cmd_run(cwd: &Path, opts: &RunOpts) -> ExitCode {
    let artifact = match compile_and_build(
        cwd,
        &opts.target,
        opts.release,
        opts.build_dir.as_deref(),
        opts.verbose,
    ) {
        Ok(a) => a,
        Err((code, msg)) => {
            eprintln!("{msg}");
            return code;
        }
    };

    let mut run = Command::new(&artifact.bin_path);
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
            eprintln!(
                "ошибка: не удалось запустить {}: {err}",
                artifact.bin_path.display()
            );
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
            parse_args(&s(&["build", "day02", "-r", "-o", "out/day02"])).unwrap(),
            CliCommand::Build(BuildOpts {
                target: "day02".to_string(),
                release: true,
                out: Some(PathBuf::from("out/day02")),
                build_dir: None,
                verbose: false,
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
}
