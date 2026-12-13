use aoclang_core::{
    infer::{AOC_PRELUDE, CORE_PRELUDE_ALLOC, CORE_PRELUDE_ALWAYS, CORE_PRELUDE_FPU, STD_PRELUDE},
    math,
};
use std::{fmt::Write, fs, path::Path};

fn reference(page: &str, body: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/src/content/docs/reference")
        .join(page);
    let source = fs::read_to_string(&path).unwrap();
    let (before, rest) = source.split_once("{/* BEGIN generated */}").unwrap();
    let (_, after) = rest.split_once("{/* END generated */}").unwrap();
    let expected = format!(
        "{before}{{/* BEGIN generated */}}\n\n{}\n\n{{/* END generated */}}{after}",
        body.trim()
    );
    if source != expected {
        assert!(
            std::env::var("UPDATE_AOC_DOCS").as_deref() == Ok("1"),
            "{page} устарел. Выполните UPDATE_AOC_DOCS=1 cargo test --locked -p aoclang-cli --test docs_reference"
        );
        fs::write(path, &expected).unwrap();
    }
    expected
}

#[test]
fn cli_help_and_manifest() {
    let doc = reference(
        "modules-and-ffi.mdx",
        &format!("```text\n{}\n```", aoclang_cli::usage().trim()),
    );
    let example = doc
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let manifest: aoclang_cli::manifest::AocManifest = toml::from_str(example).unwrap();
    manifest.to_compile_options(Path::new(".")).unwrap();
}

#[test]
fn builtin_catalogue() {
    let mut body = String::new();
    for (label, names) in [
        ("Все профили", CORE_PRELUDE_ALWAYS),
        ("Все профили с поддержкой FPU", CORE_PRELUDE_FPU),
        ("Все профили с alloc", CORE_PRELUDE_ALLOC),
        ("Core и AoC", STD_PRELUDE),
        ("AoC и явный импорт в Core", AOC_PRELUDE),
    ] {
        writeln!(
            body,
            "### {label} ({})\n\n`{}`\n",
            names.len(),
            names.join("`, `")
        )
        .unwrap();
    }
    writeln!(body,"## Математические функции ({})\n\nДоступны в Core и AoC с поддержкой FPU. `log(x)` равнозначен `ln(x)`. Для другого основания используйте `log(x, base)`.\n\n| Вызов | Результат |\n|---|---|",math::NAMES.len()).unwrap();
    for name in math::NAMES {
        let f = math::lookup(name).unwrap();
        writeln!(
            body,
            "| `{}` | {} |",
            f.signature,
            f.description.replace('|', "\\|")
        )
        .unwrap();
    }
    reference("builtins.mdx", &body);
}
