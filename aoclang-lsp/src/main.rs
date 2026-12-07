use std::process::ExitCode;

fn main() -> ExitCode {
    let code = aoclang_lsp::run_stdio();
    ExitCode::from(code as u8)
}
