//! Тонкий процедурный макрос `aoc!`.
//!
//! Процедурный макрос не может экспортировать ничего, кроме макросов, поэтому весь компилятор
//! лежит в обычной библиотеке `aoclang-core`, которую тестируют без участия rustc.

#[proc_macro]
pub fn aoc(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand_macro(input, MacroKind::Aoc)
}

#[proc_macro]
pub fn program(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand_macro(input, MacroKind::Program)
}

#[proc_macro]
pub fn module(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand_macro(input, MacroKind::Module)
}

#[proc_macro]
pub fn tests(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand_macro(input, MacroKind::Tests)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MacroKind {
    Aoc,
    Program,
    Module,
    Tests,
}

impl MacroKind {
    fn stub_tokens(self, name: &str) -> String {
        match self {
            Self::Aoc | Self::Program => "fn main() {}".to_string(),
            Self::Module => format!("pub mod {name} {{}}"),
            Self::Tests => format!("#[cfg(test)] mod {name} {{}}"),
        }
    }
}

fn first_local_file(raw: &proc_macro::TokenStream) -> Option<std::path::PathBuf> {
    for tt in raw.clone() {
        if let Some(path) = tt.span().local_file() {
            if path.is_relative()
                && !path.exists()
                && let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR")
            {
                let cand = std::path::Path::new(&manifest_dir).join(&path);
                if cand.exists() {
                    return Some(cand);
                }
            }
            return Some(path);
        }
    }
    None
}

fn fallback_block_name(input: &proc_macro2::TokenStream) -> String {
    match input.clone().into_iter().next() {
        Some(proc_macro2::TokenTree::Ident(id)) => id.to_string(),
        _ => "__aoc_block".to_string(),
    }
}

fn expand_macro(raw_input: proc_macro::TokenStream, kind: MacroKind) -> proc_macro::TokenStream {
    let entry_file = first_local_file(&raw_input);
    let input: proc_macro2::TokenStream = raw_input.into();
    let fallback_name = fallback_block_name(&input);
    match aoclang_core::extract_source_with_spans(input) {
        Ok((name, source, spans)) => {
            let mut opts = match kind {
                MacroKind::Aoc => aoclang_core::CompileOptions::aoc_default(),
                MacroKind::Program => {
                    let mut opts = aoclang_core::CompileOptions::core_default();
                    opts.entry_mode = aoclang_core::EntryMode::ProgramBlock;
                    opts
                }
                MacroKind::Module => {
                    let mut opts = aoclang_core::CompileOptions::core_default();
                    opts.entry_mode = aoclang_core::EntryMode::Lib;
                    opts
                }
                MacroKind::Tests => {
                    let mut opts = aoclang_core::CompileOptions::core_default();
                    opts.entry_mode = aoclang_core::EntryMode::Tests;
                    opts
                }
            };
            if let Some(dir) = entry_file.as_ref().and_then(|p| p.parent()) {
                opts.import_roots.push(dir.to_path_buf());
            }
            let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
                .ok()
                .map(std::path::PathBuf::from);
            if let Some(mdir) = &manifest_dir {
                let src_dir = mdir.join("src");
                if src_dir.is_dir() && !opts.import_roots.contains(&src_dir) {
                    opts.import_roots.push(src_dir);
                }
                if !opts.import_roots.contains(mdir) {
                    opts.import_roots.push(mdir.clone());
                }
            }
            match aoclang_core::compile_with_options_and_entry(
                &name,
                &source,
                &opts,
                entry_file.as_deref(),
            ) {
                Ok(artifact) => {
                    let mut track_lines = String::new();
                    let entry_canon = entry_file
                        .as_ref()
                        .and_then(|p| std::fs::canonicalize(p).ok());
                    for tracked in &artifact.tracked_files {
                        if entry_canon.as_ref() == Some(tracked) {
                            continue;
                        }
                        if let Some(mdir) = &manifest_dir {
                            match aoclang_core::module_graph::relative_path_for_include_bytes(
                                mdir, tracked,
                            ) {
                                Ok(rel) => {
                                    let with_slash = format!("/{rel}");
                                    track_lines.push_str(&format!(
                                        "const _: &[u8] = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {with_slash:?}));\n"
                                    ));
                                }
                                Err(msg) => {
                                    return emit_errors(kind, &name, [(spans.body_span(), msg)]);
                                }
                            }
                        }
                    }
                    let full_code = match kind {
                        MacroKind::Aoc => format!("{track_lines}{}", artifact.rust_code),
                        MacroKind::Program => format!(
                            "mod {name} {{\n{track_lines}{}\n}}\nfn main() {{ {name}::main(); }}\n",
                            artifact.rust_code
                        ),
                        MacroKind::Module => format!(
                            "pub mod {name} {{\n{track_lines}{}\n}}\n",
                            artifact.rust_code
                        ),
                        MacroKind::Tests => format!(
                            "#[cfg(test)]\nmod {name} {{\n{track_lines}{}\n}}\n",
                            artifact.rust_code
                        ),
                    };
                    dump(&name, &full_code);
                    match full_code.parse::<proc_macro2::TokenStream>() {
                        Ok(tokens) => tokens.into(),
                        Err(error) => emit_errors(
                            kind,
                            &name,
                            [(
                                spans.body_span(),
                                format!(
                                    "внутренняя ошибка aoclang: сгенерированный код не разбирается: {error}"
                                ),
                            )],
                        ),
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
                    emit_errors(kind, &name, items)
                }
            }
        }
        Err(message) if message == aoclang_core::SOURCE_TEXT_UNAVAILABLE && in_rust_analyzer() => {
            // В rust-analyzer-proc-macro-srv метод Span::source_text() для блока `{ ... }` возвращает
            // None (как и start()/end()/local_file()). Отдаём чистую заглушку без ложных ошибок.
            kind.stub_tokens(&fallback_name).parse().unwrap()
        }
        Err(message) => emit_errors(
            kind,
            &fallback_name,
            [(proc_macro2::Span::call_site(), message)],
        ),
    }
}

/// Выдаёт заглушку модуля/main и отдельный `compile_error!` для каждой ошибки в её точном спане.
fn emit_errors(
    kind: MacroKind,
    name: &str,
    errors: impl IntoIterator<Item = (proc_macro2::Span, String)>,
) -> proc_macro::TokenStream {
    let mut out: proc_macro2::TokenStream = kind.stub_tokens(name).parse().unwrap();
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
