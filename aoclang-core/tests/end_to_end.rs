//! Сквозная проверка макроса `aoc!` настоящим компилятором.
//!
//! Процедурный макрос нельзя вызвать из теста напрямую, поэтому каждый тест создаёт во временном
//! каталоге маленький проект, зависящий от `aoclang` по пути, и запускает в нём `cargo check`.
//! Сборка идёт в общий каталог `target/e2e`, чтобы три проверки не пересобирали зависимости.

use std::path::PathBuf;
use std::process::Command;

/// Каталог workspace `aoc-lang/`.
fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

/// Сообщения компилятора языка из вывода cargo: rustc печатает первое с префиксом `error:`,
/// остальные — с отступом внутри того же блока.
fn aoc_messages(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| line.contains("aoc! day01, строка") || line.contains("после имени day01"))
        .map(|line| line.trim().trim_start_matches("error: ").trim().to_string())
        .collect()
}

/// Собирает проект с одной программой; возвращает `true`, если сборка прошла, и весь вывод cargo.
fn check(name: &str, program: &str) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("aoclang-end-to-end-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("временный каталог создан");
    let manifest = format!(
        // имя пакета уникально для каждого теста: три проекта делят общий каталог сборки
        "[package]\nname = \"probe-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("манифест записан");
    std::fs::write(dir.join("src/main.rs"), program).expect("программа записана");
    let output = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang_dir().join("target/e2e"))
        .env("CARGO_TERM_COLOR", "never")
        .args(["check", "--offline", "--color", "never"])
        .output()
        .expect("cargo запущен");
    let _ = std::fs::remove_dir_all(&dir);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

const VALID: &str = "use aoclang::aoc;\n\naoc! { day01 {\n    common:\n        n = 5\n\n    part1:\n        x = n * 2 + 1\n        print(x)\n        print(\"привет\")\n\n    part2:\n        if n > 5:\n            print(1)\n        else:\n            print(2)\n}}\n";

const INVALID: &str = "use aoclang::aoc;\n\naoc! { day01 {\n    part1:\n        total = 0\n        for i in range(3):\n            total += i\n        print(total)\n        print(best)\n        x = null\n        print(x + 1)\n}}\n";

const MALFORMED: &str = "use aoclang::aoc;\n\naoc! { day01 (x = 1) }\n";

const RAW_STRING: &str = r##"use aoclang::aoc;

aoc! { day01 r#"
    part1:
        print(1) // скобка ) и тире — и 'текст'
        print('abc')
"# }
"##;

const SPEC_COMMENT: &str = "use aoclang::aoc;\n\naoc! { day01 {\n    part1:\n        g = Grid(\"S.\")\n        start = g.find(\"S\")\n        if start != null:\n            print(g.bfs(start))       // start проверен — скобка ) и 'текст' внутри комментария\n}}\n";

#[test]
fn a_valid_program_compiles() {
    let (ok, text) = check("valid", VALID);
    assert!(ok, "верная программа должна собираться:\n{text}");
}

#[test]
fn a_raw_string_program_compiles() {
    let (ok, text) = check("raw-string", RAW_STRING);
    assert!(
        ok,
        "программа в сырой строке r#\"...\"# должна собираться:\n{text}"
    );
}

#[test]
fn spec_comment_example_compiles() {
    let (ok, text) = check("spec-comment", SPEC_COMMENT);
    assert!(
        ok,
        "пример комментария из SPEC.md внутри {{ … }} должен собираться:\n{text}"
    );
}

#[test]
fn errors_of_a_program_are_reported_at_build_time() {
    let (ok, text) = check("invalid", INVALID);
    assert!(!ok, "программа с ошибками не должна собираться:\n{text}");
    assert_eq!(
        aoc_messages(&text),
        vec![
            "aoc! day01, строка 6: неизвестное имя «best»",
            "aoc! day01, строка 8: значение может оказаться null: проверьте его на null до использования",
        ],
        "вывод:\n{text}"
    );
    // вместе с compile_error! выдаётся fn main, иначе rustc добавляет своё сообщение
    // «`main` function not found in crate …»
    assert!(
        !text.contains("function not found in crate"),
        "вывод:\n{text}"
    );
    // каждая ошибка указывает на свой токен и строку исходного файла, а не на весь блок aoc!
    assert!(
        text.contains("--> src/main.rs:9:15"),
        "ожидался спан токена `best` в строке 9:15:\n{text}"
    );
    assert!(
        text.contains("--> src/main.rs:11:15"),
        "ожидался спан токена `x` в строке 11:15:\n{text}"
    );
}

#[test]
fn named_arg_type_error_points_at_argument_token() {
    let program = "use aoclang::aoc;\n\naoc! { day02 {\n    part1:\n        colors = \"roygbv\".chars()\n        result = colors.sorted(reverse=true, first='r')\n        print(result)\n}}\n";
    let (ok, text) = check("named-arg-span", program);
    assert!(
        !ok,
        "программа с ошибкой типа не должна собираться:\n{text}"
    );
    assert!(
        text.contains("aoc! day02, строка 3: строковый литерал не может быть целое число"),
        "вывод:\n{text}"
    );
    assert!(
        text.contains("--> src/main.rs:6:52"),
        "ожидался спан именно литерала `'r'` в строке 6:52:\n{text}"
    );
}

#[test]
fn single_line_brace_and_raw_string_errors_report_correctly() {
    let inline = "use aoclang::aoc;\n\naoc! { day01 { part1: print(best) } }\n";
    let (ok, text) = check("inline-span", inline);
    assert!(!ok, "вывод:\n{text}");
    assert!(
        text.contains("aoc! day01, строка 1: ожидался конец строки, а найден «print»"),
        "вывод:\n{text}"
    );
    assert!(
        text.contains("--> src/main.rs:3:23"),
        "ожидался спан токена `print` в однострочном блоке 3:23:\n{text}"
    );

    let inline_multiline = "use aoclang::aoc;\n\naoc! { day01 { part1:\n    print(best)\n} }\n";
    let (ok, text) = check("inline-multiline-span", inline_multiline);
    assert!(!ok, "вывод:\n{text}");
    assert!(
        text.contains("aoc! day01, строка 2: неизвестное имя «best»"),
        "вывод:\n{text}"
    );
    assert!(
        text.contains("--> src/main.rs:4:11"),
        "ожидался спан токена `best` в строке 4:11:\n{text}"
    );

    let raw = "use aoclang::aoc;\n\naoc! { day01 r#\"\n    part1:\n        print(best)\n\"# }\n";
    let (ok, text) = check("raw-error", raw);
    assert!(!ok, "вывод:\n{text}");
    assert!(
        text.contains("aoc! day01, строка 2: неизвестное имя «best»"),
        "вывод:\n{text}"
    );
    assert!(
        text.contains("print(best)"),
        "для сырой строки должен сохраняться фрагмент исходной строки:\n{text}"
    );
    let aligned_caret = text.lines().collect::<Vec<_>>().windows(2).any(|w| {
        if let (Some(src_pos), Some(caret_pos)) = (w[0].find("best"), w[1].find('^')) {
            src_pos == caret_pos
        } else {
            false
        }
    });
    assert!(
        text.contains("--> src/main.rs:5:15") || aligned_caret,
        "для сырой строки r#\"...\"# ожидался точный subspan 5:15 или каретка точно под `best`:\n{text}"
    );
}

#[test]
fn a_malformed_call_is_explained() {
    let (ok, text) = check("malformed", MALFORMED);
    assert!(
        !ok,
        "неверно оформленный вызов не должен собираться:\n{text}"
    );
    assert_eq!(
        aoc_messages(&text),
        vec!["после имени day01 ожидается блок в фигурных скобках: aoc! { day01 { … } }"],
        "вывод:\n{text}"
    );
}

fn run_program(name: &str, program: &str) -> (bool, String, String) {
    let dir = std::env::temp_dir().join(format!("aoclang-end-to-end-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("временный каталог создан");
    let manifest = format!(
        "[package]\nname = \"probe-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("манифест записан");
    std::fs::write(dir.join("src/main.rs"), program).expect("программа записана");
    let output = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang_dir().join("target/e2e"))
        .env("CARGO_TERM_COLOR", "never")
        .args(["run", "--quiet", "--offline", "--color", "never"])
        .output()
        .expect("cargo запущен");
    let _ = std::fs::remove_dir_all(&dir);
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

const EMPTY_CONTAINERS: &str = r##"use aoclang::aoc;

aoc! { empty_containers r#"
    part1:
        print(",".join([]) == "")
        print([].nums())
        print(len([]), len({}), len(set()))
        print([], {}, set())
        print({}.keys(), {}.values(), {}.items(), {}.most_common())
        if []:
            print("bad")
        else:
            print("ok", [] == [], set() | set(), [] ++ [])
        f = _ => [ys.pop() for ys in [[42]]][0]
        print(f(0))
"# }
"##;

#[test]
fn empty_container_literals_compile_and_run() {
    let (ok, stdout, stderr) = run_program("empty-containers", EMPTY_CONTAINERS);
    assert!(
        ok,
        "пустые литералы контейнеров должны собираться и выполняться:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        "true\n[]\n0 0 0\n[] {} {}\n[] [] [] []\nok [] {} []\n42\n"
    );
}
