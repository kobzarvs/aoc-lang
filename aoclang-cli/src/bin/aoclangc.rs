use std::process::ExitCode;

fn main() -> ExitCode {
    aoclang_cli::run_cli(std::env::args().skip(1))
}
