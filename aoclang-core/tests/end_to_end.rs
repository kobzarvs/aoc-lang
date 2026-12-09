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
    // На используемом стабильном тулчейне Rust (`proc_macro::Literal::subspan` возвращает `None`)
    // диагностика привязана к началу raw-литерала (`3:14`) и рисует выровненную каретку под `best`.
    // На тулчейнах со стабилизированным `Literal::subspan` ожидаемый спан сместится на `5:15`.
    assert!(
        text.contains("--> src/main.rs:3:14"),
        "на стабильном rustc без Literal::subspan ожидался спан raw-литерала `--> src/main.rs:3:14` \
         (для тулчейнов с Literal::subspan обновите ожидание на `5:15`):\n{text}"
    );
    assert!(
        aligned_caret,
        "для сырой строки ожидалась каретка точно под `best`:\n{text}"
    );

    // Раздел 4: обёртка с CRLF (`\r\n`) не должна смещать строки и колонки.
    let crlf_raw = "use aoclang::aoc;\r\n\r\naoc! { day01 r#\"\r\n    part1:\r\n        print(best)\r\n\"# }\r\n";
    let (ok, crlf_text) = check("raw-error-crlf", crlf_raw);
    assert!(!ok, "вывод:\n{crlf_text}");
    assert!(
        crlf_text.contains("aoc! day01, строка 2: неизвестное имя «best»"),
        "CRLF не должен смещать номер строки:\n{crlf_text}"
    );
    let crlf_aligned_caret = crlf_text.lines().collect::<Vec<_>>().windows(2).any(|w| {
        if let (Some(src_pos), Some(caret_pos)) = (w[0].find("best"), w[1].find('^')) {
            src_pos == caret_pos
        } else {
            false
        }
    });
    assert!(
        crlf_text.contains("--> src/main.rs:3:14") && crlf_aligned_caret,
        "CRLF не должен смещать спан 3:14 и каретку под `best`:\n{crlf_text}"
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

#[test]
fn wide_elif_and_or_chains_compile_and_run_through_macro() {
    // Н-17: 256 ветвей if/elif и 512 операндов or/and через настоящий макрос `aoc!` и `rustc`.
    let mut body =
        String::from("part1:\n    x = 255\n    res = -1\n    if x == 0:\n        res = 0\n");
    for i in 1..256 {
        body.push_str(&format!("    elif x == {i}:\n        res = {i}\n"));
    }
    body.push_str("    else:\n        res = -2\n");
    let mut or_chain = String::new();
    for i in 0..511 {
        if i > 0 {
            or_chain.push_str(" or ");
        }
        or_chain.push_str("false");
    }
    or_chain.push_str(" or true");
    let mut and_chain = String::new();
    for i in 0..512 {
        if i > 0 {
            and_chain.push_str(" and ");
        }
        and_chain.push_str("true");
    }
    body.push_str(&format!("    print(res, {or_chain}, {and_chain})\n"));
    let program = format!("use aoclang::aoc;\n\naoc! {{ wide_chains {{\n{body}}}}}\n");
    let (ok, stdout, stderr) = run_program("wide-chains", &program);
    assert!(
        ok,
        "широкие цепочки if/elif (256) и or/and (512) должны собираться и выполняться:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(stdout, "255 true true\n");
}

const AOC_ENUM_AND_AUTO_SHOW: &str = r##"use aoclang::aoc;

aoc! { aoc_enum_auto_show r#"
common:
    enum Dir:
        Up
        Down
        Step(int)
        Move { x: int, y: int }

    start_dir = Dir::Up

struct State:
    pos: (int, int)
    dir: Dir
    note: str?

part1:
    impl State:
        fn label(self) -> str:
            return str(self.dir)

    d1 = start_dir
    d2 = Dir::Down
    d3 = Dir::Step(5)
    d4 = Dir::Move { y: 9, x: 3 }
    st_a = State { pos: (1, 2), dir: d1, note: null }
    st_b = State { note: null, dir: Dir::Up, pos: (1, 2) }
    print(d1, d3, d4)
    print(st_a)
    print(st_a == st_b, st_a.label())
    print(sorted([d2, d1]), {d2, d1}, {d2: 2, d1: 1})
    dist = bfs(Dir::Up, cur => [Dir::Down] if cur == Dir::Up else [])
    print(dist)

part2:
    type Pair = (int, int)
    enum = 10
    struct = 20
    type = 30
    impl = 4
    if impl < 5:
        p: Pair = (enum + struct, type + impl)
        print(p)
"# }
"##;

const CORE_AUTO_SHOW_SPECIAL_TYPES: &str = r##"use aoclang::program;

program! { auto_show_special r#"
@repr(C, packed)
struct PackedHdr:
    tag: u8
    len: u32

@repr(C)
bitfield Flags(u16):
    ready: bool : 1
    mode: u8 : 3

struct Metric:
    name: str
    ratio: float

struct Handler:
    label: str
    cb: fn(int) -> int

fn main():
    hdr = PackedHdr { tag: 7, len: 512 }
    fl = Flags { ready: true, mode: 5 }
    m = Metric { name: "cpu", ratio: 0.5 }
    m2 = Metric { name: "cpu", ratio: 1.5 }
    h = Handler { label: "inc", cb: x => x + 1 }
    f = h.cb
    print(hdr)
    print(fl)
    print(m)
    print(sorted([m2, m]))
    print(h, f(41))
"# }
"##;

#[test]
fn aoc_enum_struct_anywhere_with_auto_show_ord_and_legacy_names() {
    let (ok, stdout, stderr) = run_program("aoc-enum-auto-show", AOC_ENUM_AND_AUTO_SHOW);
    assert!(
        ok,
        "enum/struct в секциях AoC с авто-Show/Debug/Ord должны собираться и выполняться:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        concat!(
            "Up Step(5) Move { x: 3, y: 9 }\n",
            "State { pos: (1, 2), dir: Up, note: null }\n",
            "true Up\n",
            "[Up, Down] {Up, Down} {Up: 1, Down: 2}\n",
            "{Up: 0, Down: 1}\n",
            "(30, 34)\n",
        )
    );
}

#[test]
fn core_auto_show_packed_bitfield_and_closure_struct() {
    let (ok, stdout, stderr) = run_program("core-auto-show-special", CORE_AUTO_SHOW_SPECIAL_TYPES);
    assert!(
        ok,
        "авто-Show/Debug на packed, bitfield, float и closure struct должны собираться и выполняться:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        concat!(
            "PackedHdr { tag: 7, len: 512 }\n",
            "Flags { ready: true, mode: 5 }\n",
            "Metric { name: \"cpu\", ratio: 0.5 }\n",
            "[Metric { name: \"cpu\", ratio: 0.5 }, Metric { name: \"cpu\", ratio: 1.5 }]\n",
            "Handler { label: \"inc\", cb: <fn> } 42\n",
        )
    );
}

const AOC_COMMON_AUG_ASSIGN_AND_CUSTOM_SHOW: &str = r###"use aoclang::aoc;

aoc! { aoc_common_aug_custom_show r##"
common:
    enum Cmd:
        Loc(int, int)
        Offset(int, int, int)
        Between(int, int)

    struct Point:
        name: str
        x: int
        y: int

    impl Point:
        fn to_str(self) -> str:
            return "(" + str(self.x) + ", " + str(self.y) + ")"

    enum Tag:
        Named(str)
        Empty

    impl Tag:
        fn show(self):
            return match self:
                Tag::Named(s) => "#" + s
                Tag::Empty => "<empty>"

    locs = {
        1: Cmd::Loc(0, 0),
        2: Cmd::Offset(10, 4, 1),
        3: Cmd::Between(1, 2),
    }
    c = 0
    fn get_loc(id):
        c += 1
        return match locs[id]:
            Cmd::Loc(x, y) => (x, y)
            Cmd::Offset(dx, dy, from_id) => get_loc(from_id) + (dx, dy)
            Cmd::Between(from_id, to_id) => (get_loc(from_id) + get_loc(to_id)) / 2

    warm = get_loc(2)

part1:
    res = get_loc(3)
    p = Point { name: "center", x: res[0], y: res[1] }
    t1 = Tag::Named("ok")
    t2 = Tag::Empty
    print(warm, res, c)
    print(p, str(p), [p], (p, t1, t2))

part2:
    print(c, get_loc(1), c)
"## }
"###;

#[test]
fn aoc_common_fn_aug_assign_and_custom_to_str_show() {
    let (ok, stdout, stderr) = run_program(
        "aoc-common-aug-custom-show",
        AOC_COMMON_AUG_ASSIGN_AND_CUSTOM_SHOW,
    );
    assert!(
        ok,
        "составное присваивание общей переменной из fn и оверрайд to_str/show должны собираться и выполняться:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        concat!(
            "(10, 4) (5, 2) 6\n",
            "(5, 2) (5, 2) [(5, 2)] ((5, 2), #ok, <empty>)\n",
            "2 (0, 0) 3\n",
        )
    );
}
