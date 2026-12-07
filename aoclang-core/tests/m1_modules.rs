//! Интеграционные тесты Milestone M1:
//! - локальный `import` и граф модулей с детектором циклов;
//! - изоляция `AocCommon` (импортируемый модуль не видит `common`/`const` и не получает `__ctx`,
//!   но передача `common` аргументом `mut` отражается в `mutated_where`);
//! - совместная сборка `program!` + `module!` + `tests!` в одном крейте без коллизий `fn main`;
//! - инкрементальная пересборка при изменении импортируемого `.aoc` через `include_bytes!` и
//!   отсутствие машинных абсолютных путей в `AOCLANG_DUMP`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use aoclang_core::{CompileOptions, CompileProfile, compile_with_options_and_entry};

fn lang_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("aoclang-core лежит в aoc-lang/")
        .to_path_buf()
}

#[test]
fn local_import_module_graph_cycles_and_aoc_common_isolation() {
    let tmp = std::env::temp_dir().join("aoclang-m1-isolation-probe");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let math_path = tmp.join("math.aoc");
    fs::write(
        &math_path,
        "\
pub const FACTOR: int = 3

pub fn push_twice(mut xs: List<int>, v: int):
    xs.append(v)
    xs.append(v)

pub fn scaled(n: int) -> int:
    return n * FACTOR
",
    )
    .unwrap();

    let entry_path = tmp.join("day.aoc");
    let day_src = "\
import ./math as m
import ./math.{push_twice}

const:
    BASE = 10

common:
    items = [1]
    fn add_to_items(v):
        push_twice(items, v)

part1:
    add_to_items(m::scaled(BASE))
    print(items)
";
    fs::write(&entry_path, day_src).unwrap();

    let mut opts = CompileOptions::aoc_default();
    opts.import_roots.push(tmp.clone());

    let artifact = compile_with_options_and_entry("day", day_src, &opts, Some(&entry_path))
        .expect("компиляция с локальным импортом");
    assert!(
        artifact.tracked_files.len() == 2,
        "ожидались day.aoc и math.aoc: {:?}",
        artifact.tracked_files
    );
    // В сгенерированном модуле `math` НЕ должно быть `__ctx: &AocCommon` или `__ctx: &mut AocCommon`.
    let mod_start = artifact
        .rust_code
        .find("pub mod __aoc_mod_0_math")
        .expect("сгенерирован модуль math");
    let mod_end = artifact.rust_code[mod_start..]
        .find("\nconst AOC_NAME:")
        .map(|off| mod_start + off)
        .unwrap();
    let mod_code = &artifact.rust_code[mod_start..mod_end];
    assert!(
        !mod_code.contains("AocCommon") && !mod_code.contains("__ctx"),
        "импортированный модуль не должен получать __ctx:\n{mod_code}"
    );
    // А вызывающая функция `aoc_fn_common_add_to_items` должна получить `&mut AocCommon`!
    assert!(
        artifact
            .rust_code
            .contains("fn aoc_fn_common_add_to_items(mut v_v: i64, __ctx: &mut AocCommon)"),
        "ожидалось косвенное изменение common через push_twice:\n{}",
        artifact.rust_code
    );

    // Модуль не видит `common` / `const` вызывающего файла.
    let leak_mod = tmp.join("leak.aoc");
    fs::write(
        &leak_mod,
        "pub fn peek() -> int:\n    return items[0] + BASE\n",
    )
    .unwrap();
    let leak_entry = tmp.join("leak_day.aoc");
    let leak_src = "import ./leak\nconst:\n    BASE = 10\ncommon:\n    items = [1]\npart1:\n    print(leak::peek())\n";
    fs::write(&leak_entry, leak_src).unwrap();
    assert!(
        compile_with_options_and_entry("leak_day", leak_src, &opts, Some(&leak_entry)).is_err(),
        "импортируемый модуль не должен видеть const/common вызывающего файла"
    );

    // Межфайловый цикл `cyc_a -> cyc_b -> cyc_a` отвергается с понятной цепочкой.
    let cyc_a = tmp.join("cyc_a.aoc");
    let cyc_b = tmp.join("cyc_b.aoc");
    fs::write(&cyc_a, "import ./cyc_b\npub fn a() -> int:\n    return 1\n").unwrap();
    fs::write(&cyc_b, "import ./cyc_a\npub fn b() -> int:\n    return 2\n").unwrap();
    let cyc_entry = tmp.join("cyc_main.aoc");
    let cyc_src = "import ./cyc_a\nfn main():\n    print(cyc_a::a())\n";
    fs::write(&cyc_entry, cyc_src).unwrap();
    let mut core_opts = CompileOptions::aoc_default();
    core_opts.profile = CompileProfile::Core;
    core_opts.entry_mode = aoclang_core::EntryMode::Bin;
    let errs = compile_with_options_and_entry("cyc_main", cyc_src, &core_opts, Some(&cyc_entry))
        .expect_err("цикл импорта должен отвергаться");
    assert!(
        errs[0].message.contains("цикл импорта")
            && errs[0]
                .message
                .contains("cyc_a.aoc -> cyc_b.aoc -> cyc_a.aoc"),
        "неожиданное сообщение цикла: {:?}",
        errs
    );

    // Внутрифайловая взаимная рекурсия остаётся разрешённой.
    let mutual_src = "\
fn is_even(n):
    if n == 0:
        return true
    return is_odd(n - 1)

fn is_odd(n):
    if n == 0:
        return false
    return is_even(n - 1)

fn main():
    print(is_even(6))
";
    assert!(
        compile_with_options_and_entry("mutual", mutual_src, &core_opts, None).is_ok(),
        "внутрифайловая взаимная рекурсия должна разрешаться"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn proc_macros_joint_crate_and_include_bytes_incremental_rebuild() {
    let dir = std::env::temp_dir().join("aoclang-m1-macros-joint");
    let dump_dir = dir.join("dump");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();

    let manifest = format!(
        "[package]\nname = \"probe-m1-joint\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n\n[dependencies]\naoclang = {{ path = {:?} }}\n",
        lang_dir().join("aoclang")
    );
    fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    fs::write(
        dir.join("src/shared.aoc"),
        "pub const MAGIC: int = 100\npub fn compute(x: int) -> int:\n    return x + MAGIC\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.rs"),
        r#"use aoclang::{module, program, tests};

module! { inline_mod {
    pub const OFFSET: int = 7

    pub fn get_offset() -> int:
        return OFFSET
} }

program! { app {
    import ./shared

    fn main():
        print(shared::compute(5))
} }

tests! { app_tests {
    import ./shared

    test "shared compute adds magic":
        assert shared::compute(5) == 105
} }
"#,
    )
    .unwrap();

    // 1. Первая сборка и запуск `cargo run` + `cargo test`
    let run1 = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang_dir().join("target/e2e"))
        .env("AOCLANG_DUMP", &dump_dir)
        .args(["run", "--offline", "--quiet"])
        .output()
        .expect("cargo run");
    assert!(
        run1.status.success(),
        "cargo run failed:\n{}",
        String::from_utf8_lossy(&run1.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run1.stdout).trim(), "105");

    let test1 = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang_dir().join("target/e2e"))
        .args(["test", "--offline", "--quiet"])
        .output()
        .expect("cargo test");
    assert!(
        test1.status.success(),
        "cargo test failed:\n{}",
        String::from_utf8_lossy(&test1.stderr)
    );

    // Проверка AOCLANG_DUMP: есть `include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/shared.aoc"))`
    // и нет машинных абсолютных путей.
    let dumped = fs::read_to_string(dump_dir.join("app.rs")).expect("дамп app.rs создан");
    assert!(
        dumped
            .contains("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/shared.aoc\"))"),
        "в дампе должен быть include_bytes! с относительным путём:\n{dumped}"
    );
    let abs_dir = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
    assert!(
        !dumped.contains(&*abs_dir.to_string_lossy()),
        "в дампе не должно быть машинных абсолютных путей:\n{dumped}"
    );

    // 2. Меняем ТОЛЬКО `src/shared.aoc` (не трогая `src/main.rs`) -> `cargo run` обязан пересобраться!
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::write(
        dir.join("src/shared.aoc"),
        "pub const MAGIC: int = 200\npub fn compute(x: int) -> int:\n    return x + MAGIC\n",
    )
    .unwrap();
    let run2 = Command::new(env!("CARGO"))
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", lang_dir().join("target/e2e"))
        .args(["run", "--offline", "--quiet"])
        .output()
        .expect("cargo run after editing shared.aoc");
    assert!(
        run2.status.success(),
        "cargo run 2 failed:\n{}",
        String::from_utf8_lossy(&run2.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run2.stdout).trim(),
        "205",
        "инкрементальная пересборка после изменения shared.aoc не сработала!"
    );

    let _ = fs::remove_dir_all(&dir);
}
