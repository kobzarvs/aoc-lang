use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("использование: aoclang-rustmeta <crate> [--src <dir>] [--cache-dir <dir>]");
        return ExitCode::from(2);
    }
    let crate_name = &args[0];
    let mut src_dir: Option<PathBuf> = None;
    let mut cache_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--src" if i + 1 < args.len() => {
                src_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--cache-dir" if i + 1 < args.len() => {
                cache_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    if let Some(std_meta) = aoclang_rustmeta::builtin_std_meta(crate_name) {
        match std_meta.to_json_pretty() {
            Ok(json) => {
                println!("{json}");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        }
    }

    let root = match src_dir.or_else(|| aoclang_rustmeta::find_cached_crate_root(crate_name, &[])) {
        Some(p) => p,
        None => {
            eprintln!("не найдены исходники крейта «{crate_name}»");
            return ExitCode::from(1);
        }
    };
    match aoclang_rustmeta::extract_with_cache(crate_name, &root, cache_dir.as_deref()) {
        Ok(meta) => match meta.to_json_pretty() {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}
