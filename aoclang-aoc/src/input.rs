//! Чтение файла ввода: ищется в предсказуемых местах и читается один раз.
//! При передаче года (`input(2026)`) отсутствующий файл `<имя>.txt` автоматически
//! скачивается с adventofcode.com с cookie из `session.txt` и сохраняется в корень проекта.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use crate::rt::fail;

const AOC_BASE_URL: &str = "https://adventofcode.com";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CacheKey {
    name: String,
    source: PathBuf,
    year: Option<i64>,
}

type CachedInput = Arc<OnceLock<String>>;
static CACHE: OnceLock<Mutex<BTreeMap<CacheKey, CachedInput>>> = OnceLock::new();

fn cached(key: CacheKey, loader: impl FnOnce() -> String) -> String {
    let cache = CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let slot = cache
        .lock()
        .expect("блокировка кэша ввода")
        .entry(key)
        .or_default()
        .clone();
    slot.get_or_init(loader).clone()
}

fn source_key(name: &str, paths: &[PathBuf], fallback: &Path, year: Option<i64>) -> CacheKey {
    let path = paths
        .iter()
        .find(|p| p.exists())
        .map(PathBuf::as_path)
        .unwrap_or(fallback);
    let source = path
        .canonicalize()
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_owned());
    CacheKey {
        name: name.into(),
        source,
        year,
    }
}

fn resolve_crate_dir(env_project_dir: Option<&str>, crate_dir: &str) -> PathBuf {
    match env_project_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(crate_dir),
    }
}

fn effective_crate_dir(crate_dir: &str) -> PathBuf {
    let env_dir = std::env::var("AOC_PROJECT_DIR").ok();
    resolve_crate_dir(env_dir.as_deref(), crate_dir)
}

/// Весь файл ввода одной строкой (с завершающим переводом, если он есть в файле).
pub fn read(name: &'static str, crate_dir: &'static str, line: u32) -> String {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let project = effective_crate_dir(crate_dir);
    let input = std::env::var("AOC_INPUT").ok();
    let paths = candidates(&cwd, &project, input.as_deref(), name);
    cached(source_key(name, &paths, &paths[0], None), || {
        load_with(&cwd, &project, input.as_deref(), name)
            .unwrap_or_else(|message| fail(line, message))
    })
}

/// Чтение `<имя>.txt` для года `year`; если файла нет локально, скачивает его с adventofcode.com
/// в `<crate_dir>/<имя>.txt` (используя cookie из `AOC_SESSION` или `session.txt`).
pub fn read_year(name: &'static str, crate_dir: &'static str, year: i64, line: u32) -> String {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let project_dir = effective_crate_dir(crate_dir);
    let env_input = std::env::var("AOC_INPUT").ok();
    let file = format!("{name}.txt");
    let paths = match env_input.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(path) => vec![PathBuf::from(path)],
        None => file_candidates(&cwd, &project_dir, &file),
    };
    cached(
        source_key(name, &paths, &project_dir.join(&file), Some(year)),
        || {
            let env_session = std::env::var("AOC_SESSION").ok();
            load_year_with(
                &cwd,
                &project_dir,
                env_input.as_deref(),
                env_session.as_deref(),
                name,
                year,
                AOC_BASE_URL,
                download_url,
            )
            .unwrap_or_else(|message| fail(line, message))
        },
    )
}

/// Чтение конкретного файла ввода (без скачивания с сайта).
pub fn read_file(crate_dir: &'static str, file: &str, line: u32) -> String {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let project_dir = effective_crate_dir(crate_dir);
    let paths = file_candidates(&cwd, &project_dir, file);
    cached(source_key("", &paths, &paths[0], None), || {
        load_explicit_file(&cwd, &project_dir, file).unwrap_or_else(|message| fail(line, message))
    })
}

/// Чтение конкретного файла ввода в форме `input(year, "day01.test.txt")` (без скачивания).
pub fn read_year_file(crate_dir: &'static str, _year: i64, file: &str, line: u32) -> String {
    read_file(crate_dir, file, line)
}

/// Кандидаты в порядке проверки (раздел 3): при непустом `AOC_INPUT` — только он; иначе
/// `<имя>.txt` и `input.txt` в текущем каталоге и в каталоге проекта, затем внутри `src/` и `data/`.
fn candidates(cwd: &Path, crate_dir: &Path, env_input: Option<&str>, name: &str) -> Vec<PathBuf> {
    if let Some(path) = env_input.filter(|p| !p.trim().is_empty()) {
        return vec![PathBuf::from(path)];
    }
    let mut files = Vec::new();
    for base in ["", "src", "data"] {
        for file in [format!("{name}.txt"), "input.txt".to_string()] {
            for root in [cwd, crate_dir] {
                files.push(root.join(base).join(&file));
            }
        }
    }
    files
}

fn push_unique(files: &mut Vec<PathBuf>, path: PathBuf) {
    if !files.contains(&path) {
        files.push(path);
    }
}

/// Кандидаты для конкретного имени файла (например `<имя>.txt` или `day01.test.txt`).
fn file_candidates(cwd: &Path, crate_dir: &Path, file: &str) -> Vec<PathBuf> {
    let path = Path::new(file);
    if path.is_absolute() {
        return vec![path.to_path_buf()];
    }
    let mut files = Vec::new();
    for base in ["", "src", "data"] {
        for root in [cwd, crate_dir] {
            push_unique(&mut files, root.join(base).join(path));
        }
    }
    files
}

fn strip_bom(text: String) -> String {
    if let Some(rest) = text.strip_prefix('\u{feff}') {
        rest.to_string()
    } else {
        text
    }
}

fn load_with(
    cwd: &Path,
    crate_dir: &Path,
    env_input: Option<&str>,
    name: &str,
) -> Result<String, String> {
    if let Some(path) = env_input.filter(|p| !p.trim().is_empty()) {
        return read_first(&[PathBuf::from(path)])?
            .ok_or_else(|| format!("не найден файл ввода из AOC_INPUT:\n    {path}"));
    }
    let files = candidates(cwd, crate_dir, None, name);
    if let Some(text) = read_first(&files)? {
        return Ok(text);
    }
    let listed = format_paths(&files);
    Err(format!(
        "не найден файл ввода; проверены пути:\n    {listed}"
    ))
}

fn read_first(paths: &[PathBuf]) -> Result<Option<String>, String> {
    for path in paths {
        match std::fs::read_to_string(path) {
            Ok(text) => return Ok(Some(strip_bom(text))),
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(format!("не удалось прочитать {}: {err}", path.display())),
        }
    }
    Ok(None)
}

fn load_explicit_file(cwd: &Path, crate_dir: &Path, file: &str) -> Result<String, String> {
    if file.trim().is_empty() {
        return Err("пустое имя файла ввода".to_string());
    }
    let files = file_candidates(cwd, crate_dir, file);
    if let Some(text) = read_first(&files)? {
        return Ok(text);
    }
    let listed = format_paths(&files);
    Err(format!(
        "не найден файл ввода «{file}»; проверены пути:\n    {listed}"
    ))
}

#[allow(clippy::too_many_arguments)]
fn load_year_with(
    cwd: &Path,
    crate_dir: &Path,
    env_input: Option<&str>,
    env_session: Option<&str>,
    name: &str,
    year: i64,
    base_url: &str,
    fetcher: impl FnOnce(&str, &str) -> Result<String, String>,
) -> Result<String, String> {
    if let Some(path) = env_input.filter(|p| !p.trim().is_empty()) {
        return read_first(&[PathBuf::from(path)])?
            .ok_or_else(|| format!("не найден файл ввода из AOC_INPUT:\n    {path}"));
    }

    let file_name = format!("{name}.txt");
    let local = file_candidates(cwd, crate_dir, &file_name);
    if let Some(text) = read_first(&local)? {
        return Ok(text);
    }

    if !(2015..=9999).contains(&year) {
        return Err(format!(
            "недопустимый год Advent of Code: {year} (ожидается 2015 или позже)"
        ));
    }
    let day = parse_day(name).ok_or_else(|| {
        format!(
            "не удалось определить номер дня из имени блока «{name}» \
             (ожидается, например, day01 или y2026d01)"
        )
    })?;

    let cookie = load_session(cwd, crate_dir, env_session)?;
    let url = format!("{}/{year}/day/{day}/input", base_url.trim_end_matches('/'));
    let text = fetcher(&url, &cookie)?;

    let dest = crate_dir.join(&file_name);
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "не удалось создать каталог {} для сохранения датасета: {err}",
                parent.display()
            )
        })?;
    }
    match publish_input(&dest, text.as_bytes()) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {
            return std::fs::read_to_string(&dest)
                .map(strip_bom)
                .map_err(|err| format!("не удалось прочитать {}: {err}", dest.display()));
        }
        Err(err) => {
            return Err(format!(
                "датасет скачан с {url}, но не удалось сохранить в {}: {err}",
                dest.display()
            ));
        }
    }
    eprintln!("aoc! {name}: скачан {url} -> {}", dest.display());
    Ok(strip_bom(text))
}

/// Публикует только полностью записанный файл. Если за время загрузки появился
/// локальный ввод, hard_link вернёт AlreadyExists, сохранив этот ввод.
fn publish_input(dest: &Path, data: &[u8]) -> io::Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let (temp, mut file) = loop {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = dest.with_extension(format!("txt.{}.{serial}.tmp", std::process::id()));
        match std::fs::File::create_new(&temp) {
            Ok(file) => break (temp, file),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    };
    let written = file.write_all(data);
    drop(file);
    let result = written.and_then(|()| std::fs::hard_link(&temp, dest));
    let _ = std::fs::remove_file(temp);
    result
}

fn format_paths(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(",\n    ")
}

/// Извлекает номер дня (1..=25) из имени блока: `day01`, `day1`, `day_01`, `y2026d01`,
/// `y2026_day01`, `d01`, `t01`, `task01`.
fn parse_day(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let rest = if let Some(after_y) = lower.strip_prefix('y')
        && after_y.len() > 4
        && after_y.as_bytes()[..4].iter().all(u8::is_ascii_digit)
    {
        let tail = after_y[4..].strip_prefix('_').unwrap_or(&after_y[4..]);
        strip_day_prefix(tail)?
    } else {
        strip_day_prefix(&lower)?
    };
    let digits = rest.strip_prefix('_').unwrap_or(rest);
    if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let day = digits.parse::<u32>().ok()?;
    (1..=25).contains(&day).then_some(day)
}

fn strip_day_prefix(text: &str) -> Option<&str> {
    text.strip_prefix("day")
        .or_else(|| text.strip_prefix("task"))
        .or_else(|| text.strip_prefix('d'))
        .or_else(|| text.strip_prefix('t'))
}

/// Читает и нормализует cookie из `AOC_SESSION`, `<crate_dir>/session.txt` или `<cwd>/session.txt`.
fn load_session(cwd: &Path, crate_dir: &Path, env_session: Option<&str>) -> Result<String, String> {
    if let Some(raw) = env_session.filter(|s| !s.trim().is_empty()) {
        return normalize_session_cookie(raw)
            .map_err(|err| format!("некорректная переменная AOC_SESSION: {err}"));
    }
    let mut candidates = Vec::new();
    push_unique(&mut candidates, crate_dir.join("session.txt"));
    push_unique(&mut candidates, cwd.join("session.txt"));
    for path in &candidates {
        match std::fs::read_to_string(path) {
            Ok(raw) => {
                return normalize_session_cookie(&raw)
                    .map_err(|err| format!("некорректный файл {}: {err}", path.display()));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(format!("не удалось прочитать {}: {err}", path.display())),
        }
    }
    let listed = format_paths(&candidates);
    Err(format!(
        "не найден файл session.txt для скачивания датасета (или переменная AOC_SESSION); \
         проверены пути:\n    {listed}"
    ))
}

/// Приводит содержимое `session.txt` к виду `session=<токен>`.
/// Поддерживает форматы: `session=<токен>;`, `session=<токен>`, `<токен>`, `Cookie: session=<токен>;`.
fn normalize_session_cookie(raw: &str) -> Result<String, String> {
    let mut text = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    if text
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("cookie:"))
    {
        text = text[7..].trim();
    }
    text = text.trim_end_matches(';').trim();
    let token = if text
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("session="))
    {
        text[8..].trim_end_matches(';').trim()
    } else {
        text
    };
    if token.is_empty() {
        return Err("пустое значение session cookie".to_string());
    }
    if token.chars().any(|c| {
        !c.is_ascii() || c.is_control() || c.is_whitespace() || matches!(c, '"' | ';' | '\\')
    }) {
        return Err("недопустимые символы в значении session cookie".to_string());
    }
    Ok(format!("session={token}"))
}

/// Скачивает датасет через системный `curl`, передавая `Cookie` через stdin-конфиг (`-K -`),
/// чтобы токен не попадал в аргументы командной строки.
fn download_url(url: &str, cookie: &str) -> Result<String, String> {
    let mut child = Command::new("curl")
        .args([
            "-sS",
            "-L",
            "--connect-timeout",
            "15",
            "--max-time",
            "60",
            "-K",
            "-",
            "-w",
            "\n%{http_code}",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("не удалось запустить curl для скачивания {url}: {err}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let config = format!("header = \"Cookie: {cookie}\"\nheader = \"User-Agent: aoclang\"\n");
        let _ = stdin.write_all(config.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|err| format!("ошибка при ожидании curl для {url}: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!(
                "curl завершился с ошибкой ({}) при скачивании {url}",
                output.status
            )
        } else {
            format!("не удалось скачать {url}: {stderr}")
        });
    }

    let stdout = String::from_utf8(output.stdout)
        .map_err(|err| format!("ответ {url} не является текстом UTF-8: {err}"))?;
    let (body, status) = stdout
        .rsplit_once('\n')
        .ok_or_else(|| format!("неожиданный ответ curl для {url}"))?;
    let status = status.trim();
    if status != "200" {
        let preview = body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        let hint = if matches!(status, "400" | "401" | "403") {
            " (проверьте cookie в session.txt)"
        } else {
            ""
        };
        return Err(if preview.is_empty() {
            format!("сервер вернул HTTP {status} для {url}{hint}")
        } else {
            format!("сервер вернул HTTP {status} для {url}{hint}: {preview}")
        });
    }

    Ok(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(label: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoclang-input-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("временный каталог");
        dir
    }

    #[test]
    fn input_cache_is_bound_to_source() {
        let a = temp_dir("cache1");
        let b = temp_dir("cache2");
        let a: &'static str = a.to_str().unwrap().to_string().leak();
        let b: &'static str = b.to_str().unwrap().to_string().leak();
        for (root, file, text) in [(a, "alpha", "A"), (a, "beta", "B"), (b, "alpha", "C")] {
            std::fs::write(Path::new(root).join(format!("{file}.txt")), text).unwrap();
            assert_eq!(read(file, root, 1), text);
            assert_eq!(read_year(file, root, 2026, 1), text);
            assert_eq!(read_file(root, &format!("{file}.txt"), 1), text);
        }
        std::fs::write(Path::new(a).join("alpha.txt"), "changed").unwrap();
        assert_eq!(read("alpha", a, 1), "A");
        std::fs::remove_dir_all(a).unwrap();
        std::fs::remove_dir_all(b).unwrap();
    }

    fn shown(cwd: &Path, crate_dir: &Path, env_input: Option<&str>) -> Vec<String> {
        candidates(cwd, crate_dir, env_input, "day01")
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    }

    #[test]
    fn lookup_order_follows_the_specification() {
        let cwd = Path::new("/work");
        let crate_dir = Path::new("/project");
        assert_eq!(
            shown(cwd, crate_dir, None),
            [
                "/work/day01.txt",
                "/project/day01.txt",
                "/work/input.txt",
                "/project/input.txt",
                "/work/src/day01.txt",
                "/project/src/day01.txt",
                "/work/src/input.txt",
                "/project/src/input.txt",
                "/work/data/day01.txt",
                "/project/data/day01.txt",
                "/work/data/input.txt",
                "/project/data/input.txt",
            ]
        );
    }

    #[test]
    fn aoc_input_comes_first() {
        assert_eq!(
            shown(
                Path::new("/work"),
                Path::new("/project"),
                Some("/elsewhere/in.txt")
            )[0],
            "/elsewhere/in.txt"
        );
    }

    #[test]
    fn parse_day_handles_common_block_names() {
        assert_eq!(parse_day("day01"), Some(1));
        assert_eq!(parse_day("day1"), Some(1));
        assert_eq!(parse_day("day25"), Some(25));
        assert_eq!(parse_day("day_07"), Some(7));
        assert_eq!(parse_day("Day12"), Some(12));
        assert_eq!(parse_day("y2026d01"), Some(1));
        assert_eq!(parse_day("y2020d03"), Some(3));
        assert_eq!(parse_day("y2026_day09"), Some(9));
        assert_eq!(parse_day("d05"), Some(5));
        assert_eq!(parse_day("t10"), Some(10));
        assert_eq!(parse_day("task04"), Some(4));

        assert_eq!(parse_day("day0"), None);
        assert_eq!(parse_day("day26"), None);
        assert_eq!(parse_day("day001"), None);
        assert_eq!(parse_day("puzzle"), None);
        assert_eq!(parse_day("day01_part2"), None);
    }

    #[test]
    fn session_cookie_normalization() {
        assert_eq!(
            normalize_session_cookie("session=abc123;").unwrap(),
            "session=abc123"
        );
        assert_eq!(
            normalize_session_cookie("  session=abc123;\n").unwrap(),
            "session=abc123"
        );
        assert_eq!(
            normalize_session_cookie("abc123\n").unwrap(),
            "session=abc123"
        );
        assert_eq!(
            normalize_session_cookie("Cookie: session=abc123;").unwrap(),
            "session=abc123"
        );
        assert!(normalize_session_cookie("123456я").is_err());
        assert!(normalize_session_cookie("1234567я").is_err());
        assert!(normalize_session_cookie("").is_err());
        assert!(normalize_session_cookie("session=;").is_err());
        assert!(normalize_session_cookie("session=bad\"quote").is_err());
        assert!(normalize_session_cookie("session=bad\nline").is_err());
    }

    #[test]
    fn existing_input_is_preserved_on_read_error_or_concurrent_download() {
        let dir = temp_dir("preserve-input");
        let dest = dir.join("day01.txt");
        std::fs::write(&dest, [0xff]).unwrap();
        let error = load_year_with(
            &dir,
            &dir,
            None,
            None,
            "day01",
            2026,
            AOC_BASE_URL,
            |_, _| panic!("существующий файл нельзя скачивать повторно"),
        )
        .unwrap_err();
        assert!(error.contains("не удалось прочитать") && error.contains("day01.txt"));
        assert_eq!(std::fs::read(&dest).unwrap(), [0xff]);
        std::fs::remove_file(&dest).unwrap();
        let local = load_year_with(
            &dir,
            &dir,
            None,
            Some("test"),
            "day01",
            2026,
            AOC_BASE_URL,
            |_, _| {
                std::fs::write(&dest, "local").unwrap();
                Ok("download".to_owned())
            },
        )
        .unwrap();
        assert_eq!(local, "local");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "local");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_year_downloads_once_and_saves_to_crate_dir() {
        let dir = temp_dir("download");
        std::fs::write(dir.join("session.txt"), "session=deadbeef;\n").unwrap();

        let calls = Cell::new(0);
        let mut seen_url = String::new();
        let mut seen_cookie = String::new();

        let first = load_year_with(
            &dir,
            &dir,
            None,
            None,
            "day01",
            2026,
            "https://adventofcode.com",
            |url, cookie| {
                calls.set(calls.get() + 1);
                seen_url = url.to_string();
                seen_cookie = cookie.to_string();
                Ok("10\n20\n30\n".to_string())
            },
        )
        .unwrap();

        assert_eq!(first, "10\n20\n30\n");
        assert_eq!(calls.get(), 1);
        assert_eq!(seen_url, "https://adventofcode.com/2026/day/1/input");
        assert_eq!(seen_cookie, "session=deadbeef");
        assert_eq!(
            std::fs::read_to_string(dir.join("day01.txt")).unwrap(),
            "10\n20\n30\n"
        );

        // Повторный вызов читает сохранённый файл без обращения к сети
        let second = load_year_with(
            &dir,
            &dir,
            None,
            None,
            "day01",
            2026,
            "https://adventofcode.com",
            |_, _| {
                calls.set(calls.get() + 1);
                Err("не должно вызываться".to_string())
            },
        )
        .unwrap();
        assert_eq!(second, "10\n20\n30\n");
        assert_eq!(calls.get(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_year_respects_aoc_input_without_downloading() {
        let dir = temp_dir("env-override");
        let custom = dir.join("custom.txt");
        std::fs::write(&custom, "override\n").unwrap();

        let text = load_year_with(
            &dir,
            &dir,
            Some(custom.to_str().unwrap()),
            None,
            "day01",
            2026,
            "https://adventofcode.com",
            |_, _| Err("не должно скачивать при AOC_INPUT".to_string()),
        )
        .unwrap();
        assert_eq!(text, "override\n");
        assert!(!dir.join("day01.txt").exists());

        let missing = load_year_with(
            &dir,
            &dir,
            Some(dir.join("nope.txt").to_str().unwrap()),
            None,
            "day01",
            2026,
            "https://adventofcode.com",
            |_, _| Err("не должно скачивать при отсутствующем AOC_INPUT".to_string()),
        )
        .unwrap_err();
        assert!(missing.contains("AOC_INPUT"), "{missing}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_explicit_file_reads_named_file_only() {
        let dir = temp_dir("explicit");
        std::fs::write(dir.join("day01.txt"), "real\n").unwrap();
        std::fs::write(dir.join("day01.test.txt"), "sample\n").unwrap();

        assert_eq!(
            load_explicit_file(&dir, &dir, "day01.test.txt").unwrap(),
            "sample\n"
        );
        let err = load_explicit_file(&dir, &dir, "missing.txt").unwrap_err();
        assert!(err.contains("missing.txt"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_url_sends_cookie_header_and_checks_http_status() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("локальный сокет");
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            for (status, body) in [
                ("200 OK", "1\n2\n3\n"),
                ("400 Bad Request", "Puzzle inputs differ by user.\n"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(
                    req.contains("GET /2026/day/1/input HTTP/"),
                    "неожиданный запрос:\n{req}"
                );
                assert!(
                    req.to_ascii_lowercase()
                        .contains("cookie: session=testtoken123"),
                    "нет заголовка Cookie:\n{req}"
                );
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let url = format!("http://{addr}/2026/day/1/input");
        let ok = download_url(&url, "session=testtoken123").unwrap();
        assert_eq!(ok, "1\n2\n3\n");

        let err = download_url(&url, "session=testtoken123").unwrap_err();
        assert!(err.contains("HTTP 400"), "{err}");
        assert!(err.contains("session.txt"), "{err}");
        assert!(err.contains("Puzzle inputs differ by user."), "{err}");

        server.join().unwrap();
    }

    #[test]
    fn strips_utf8_bom_and_unifies_aoc_input_error() {
        let dir = temp_dir("bom_and_env");
        std::fs::write(dir.join("input.txt"), "\u{feff}123\n456\n").unwrap();

        // BOM stripped in load_with and empty AOC_INPUT ignored
        let text = load_with(&dir, &dir, Some("   "), "day01").unwrap();
        assert_eq!(text, "123\n456\n");

        // Non-empty missing AOC_INPUT fails immediately instead of falling back to input.txt
        let missing = load_with(
            &dir,
            &dir,
            Some(dir.join("missing_override.txt").to_str().unwrap()),
            "day01",
        )
        .unwrap_err();
        assert!(missing.contains("AOC_INPUT"), "{missing}");

        // BOM stripped in load_year_with as well
        std::fs::write(dir.join("day01.txt"), "\u{feff}789\n").unwrap();
        let year_text = load_year_with(
            &dir,
            &dir,
            None,
            None,
            "day01",
            2026,
            "https://adventofcode.com",
            |_, _| Err("не должно скачивать".to_string()),
        )
        .unwrap();
        assert_eq!(year_text, "789\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_crate_dir_prefers_non_empty_project_dir() {
        assert_eq!(
            resolve_crate_dir(Some("/tmp/aoc-2026"), "/tmp/.aocbuild"),
            PathBuf::from("/tmp/aoc-2026")
        );
        assert_eq!(
            resolve_crate_dir(Some("   "), "/tmp/.aocbuild"),
            PathBuf::from("/tmp/.aocbuild")
        );
        assert_eq!(
            resolve_crate_dir(None, "/tmp/.aocbuild"),
            PathBuf::from("/tmp/.aocbuild")
        );
    }

    #[test]
    fn load_session_strips_bom_and_propagates_non_notfound_errors() {
        let dir = temp_dir("session_bom_and_err");
        let session_path = dir.join("session.txt");
        std::fs::write(&session_path, "\u{feff}abc123\n").unwrap();
        assert_eq!(load_session(&dir, &dir, None).unwrap(), "session=abc123");

        // Если session.txt — каталог, чтение даёт IsADirectory/PermissionDenied (не NotFound),
        // и ошибка должна пробрасываться вместо «не найден файл session.txt».
        std::fs::remove_file(&session_path).unwrap();
        std::fs::create_dir(&session_path).unwrap();
        let err = load_session(&dir, &dir, None).unwrap_err();
        assert!(
            err.contains("не удалось прочитать"),
            "ожидалась ошибка I/O вместо NotFound: {err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
