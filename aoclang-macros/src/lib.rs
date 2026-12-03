//! Тонкий процедурный макрос `aoc!`.
//!
//! Процедурный макрос не может экспортировать ничего, кроме макросов, поэтому весь компилятор
//! лежит в обычной библиотеке `aoclang-core`, которую тестируют без участия rustc.

#[proc_macro]
pub fn aoc(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input: proc_macro2::TokenStream = input.into();
    let errors = match aoclang_core::extract_source(input) {
        Ok((name, source)) => {
            match aoclang_core::compile(&name, &source) {
                Ok(code) => {
                    dump(&name, &code);
                    return match code.parse::<proc_macro2::TokenStream>() {
                    Ok(tokens) => tokens.into(),
                    // сгенерированный код не разбирается — дефект компилятора языка, а не программы
                    Err(error) => format!(
                        "fn main() {{}}\ncompile_error!({:?});",
                        format!("внутренняя ошибка aoclang: сгенерированный код не разбирается: {error}")
                    )
                    .parse()
                    .unwrap(),
                };
                }
                Err(errors) => aoclang_core::diag::render(&name, &source, &errors),
            }
        }
        Err(message) if message == aoclang_core::SOURCE_TEXT_UNAVAILABLE && in_rust_analyzer() => {
            // В rust-analyzer-proc-macro-srv метод Span::source_text() для блока `{ ... }` возвращает
            // None. Отдаём пустой main(), чтобы не показывать ложную ошибку в IDE; настоящую
            // компиляцию и ошибки языка проверяет rustc (в т. ч. через cargo check при сохранении).
            return "fn main() {}".parse().unwrap();
        }
        Err(message) => message,
    };
    // main нужен и при ошибке, иначе rustc добавит своё «main function not found»
    format!("fn main() {{}}\ncompile_error!({errors:?});")
        .parse()
        .unwrap()
}

fn in_rust_analyzer() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .is_some_and(|name| name.to_ascii_lowercase().contains("rust-analyzer"))
}

/// `AOCLANG_DUMP=<каталог>` сохраняет сгенерированный Rust в `<каталог>/<имя>.rs`.
fn dump(name: &str, code: &str) {
    if let Ok(dir) = std::env::var("AOCLANG_DUMP")
        && !dir.is_empty()
    {
        let path = std::path::Path::new(&dir).join(format!("{name}.rs"));
        if let Err(error) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, code))
        {
            eprintln!(
                "AOCLANG_DUMP: не удалось записать {}: {error}",
                path.display()
            );
        }
    }
}
