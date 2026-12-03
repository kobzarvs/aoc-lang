//! Отладка компилятора: читает программу со стандартного ввода.
//!
//! * без аргументов — печатает токены и результат разбора;
//! * `gen` — печатает сгенерированный Rust (или сообщения об ошибках);
//! * `rust` — то же, что `gen`, но код собирается `cargo build` во временном проекте,
//!   зависящем от `aoclang`, и программа запускается: ошибки rustc в сгенерированном коде видны сразу.
//!
//! Пример: `cargo run -p aoclang-core --example tokens -- gen < prog.txt`.
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).expect("чтение ввода");
    if mode == "gen" || mode == "rust" {
        print_generated(&text, mode == "rust");
        return;
    }
    let tokens = match aoclang_core::lexer::lex(&text) {
        Ok(tokens) => tokens,
        Err(error) => {
            println!("ОШИБКА ЛЕКСЕРА, строка {}: {}", error.line, error.message);
            return;
        }
    };
    for token in &tokens {
        println!("{:>2}:{:<2} {:?}", token.line, token.col, token.tok);
    }
    match aoclang_core::parser::parse(&tokens) {
        Ok(program) => println!("OK: секций {}", program.sections.len()),
        Err(error) => println!("ОШИБКА ПАРСЕРА, строка {}: {}", error.line, error.message),
    }
}

fn print_generated(text: &str, check: bool) {
    match aoclang_core::compile("probe", text) {
        Ok(code) => {
            if check {
                check_with_cargo(text, &code);
            } else {
                print!("{code}");
            }
        }
        Err(errors) => print!("{}", aoclang_core::diag::render("probe", text, &errors)),
    }
}

/// Собирает программу настоящим cargo и запускает её.
/// Сгенерированный код сохраняется рядом с временным проектом — по нему видно, какая строка
/// языка вызвала ошибку rustc.
fn check_with_cargo(text: &str, code: &str) {
    let lang = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf();
    let dir = lang.join("target/tokens-probe");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("временный каталог создан");
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"tokens-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
            lang.join("aoclang")
        ),
    )
    .expect("манифест записан");
    std::fs::write(dir.join("program.txt"), text).expect("программа записана");
    std::fs::write(dir.join("generated.rs"), code).expect("код записан");
    std::fs::write(
        dir.join("src/main.rs"),
        format!("use aoclang::aoc;\n\naoc! {{ probe {{\n{text}}}}}\n"),
    )
    .expect("программа записана");
    let output = std::process::Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang.join("target/e2e"))
        .args(["build", "--offline"])
        .output()
        .expect("cargo запущен");
    println!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        println!(
            "сгенерированный код сохранён: {}",
            dir.join("generated.rs").display()
        );
        return;
    }
    let run = std::process::Command::new(lang.join("target/e2e/debug/tokens-probe"))
        .current_dir(&dir)
        .output()
        .expect("программа запущена");
    print!("{}", String::from_utf8_lossy(&run.stdout));
    eprint!("{}", String::from_utf8_lossy(&run.stderr));
}
