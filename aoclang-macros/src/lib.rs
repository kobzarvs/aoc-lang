//! Тонкий процедурный макрос `aoc!`.
//!
//! Процедурный макрос не может экспортировать ничего, кроме макросов, поэтому весь компилятор
//! лежит в обычной библиотеке `aoclang-core`, которую тестируют без участия rustc.

#[proc_macro]
pub fn aoc(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input: proc_macro2::TokenStream = input.into();
    match aoclang_core::extract_source_with_spans(input) {
        Ok((name, source, spans)) => match aoclang_core::compile(&name, &source) {
            Ok(code) => {
                dump(&name, &code);
                match code.parse::<proc_macro2::TokenStream>() {
                    Ok(tokens) => tokens.into(),
                    // сгенерированный код не разбирается — дефект компилятора языка, а не программы
                    Err(error) => emit_errors([(
                        spans.body_span(),
                        format!(
                            "внутренняя ошибка aoclang: сгенерированный код не разбирается: {error}"
                        ),
                    )]),
                }
            }
            Err(errors) => {
                let items = errors.iter().map(|err| {
                    let span = spans.span_for(err.line, err.col);
                    let message = if spans.has_inner_spans() {
                        aoclang_core::diag::format_header(&name, err)
                    } else {
                        aoclang_core::diag::render_one(&name, &source, err)
                    };
                    (span, message)
                });
                emit_errors(items)
            }
        },
        Err(message) if message == aoclang_core::SOURCE_TEXT_UNAVAILABLE && in_rust_analyzer() => {
            // В rust-analyzer-proc-macro-srv метод Span::source_text() для блока `{ ... }` возвращает
            // None (как и start()/end()/local_file()). Отдаём пустой main(), чтобы не показывать
            // ложную ошибку; настоящую компиляцию и ошибки с точными позициями токенов проверяет
            // rustc (в т. ч. через cargo check при сохранении в rust-analyzer).
            "fn main() {}".parse().unwrap()
        }
        Err(message) => emit_errors([(proc_macro2::Span::call_site(), message)]),
    }
}

/// Выдаёт `fn main() {}` и отдельный `compile_error!` для каждой ошибки в её точном спане.
/// `main` нужен и при ошибке, иначе rustc добавит своё «main function not found».
fn emit_errors(
    errors: impl IntoIterator<Item = (proc_macro2::Span, String)>,
) -> proc_macro::TokenStream {
    let mut out: proc_macro2::TokenStream = "fn main() {}".parse().unwrap();
    for (span, message) in errors {
        out.extend(compile_error_at(span, &message));
    }
    out.into()
}

fn compile_error_at(span: proc_macro2::Span, message: &str) -> proc_macro2::TokenStream {
    use proc_macro2::{Delimiter, Group, Ident, Literal, Punct, Spacing, TokenStream, TokenTree};

    let mut lit = Literal::string(message);
    lit.set_span(span);

    let mut args = Group::new(
        Delimiter::Parenthesis,
        TokenStream::from(TokenTree::Literal(lit)),
    );
    args.set_span(span);

    let mut bang = Punct::new('!', Spacing::Alone);
    bang.set_span(span);

    let mut semi = Punct::new(';', Spacing::Alone);
    semi.set_span(span);

    TokenStream::from_iter([
        TokenTree::Ident(Ident::new("compile_error", span)),
        TokenTree::Punct(bang),
        TokenTree::Group(args),
        TokenTree::Punct(semi),
    ])
}

fn in_rust_analyzer() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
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
