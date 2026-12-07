//! Конфигурация системных таргетов и релизного профиля (4A-sys):
//! - трансляция `[profile.release]` (`lto`, `strip`, `opt-level`, `codegen-units`, `panic`) в `.aocbuild/Cargo.toml`;
//! - синтез `[target.<triple>]` в `.aocbuild/.cargo/config.toml` для `musl`, `gnu` и `windows-msvc` (`crt = "static" | "dynamic"`).

use aoclang_core::{CompileOptions, TargetSpec};

use crate::manifest::{AocManifest, ReleaseProfileSpec, TargetConfig};

fn format_toml_scalar(v: &toml::Value) -> String {
    match v {
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::String(s) => format!("{s:?}"),
        other => other.to_string(),
    }
}

/// Транслирует `[profile.release]` из `aoclang.toml` в секцию `[profile.release]` для `.aocbuild/Cargo.toml`.
pub fn render_release_profile_toml(manifest: Option<&AocManifest>) -> String {
    let Some(mf) = manifest else {
        return String::new();
    };
    let Some(spec) = mf.release_profile() else {
        return String::new();
    };
    render_release_profile_spec(&spec)
}

pub fn render_release_profile_spec(spec: &ReleaseProfileSpec) -> String {
    let mut lines = Vec::new();
    if let Some(opt) = &spec.opt_level {
        lines.push(format!("opt-level = {}", format_toml_scalar(opt)));
    }
    if let Some(lto) = &spec.lto {
        lines.push(format!("lto = {}", format_toml_scalar(lto)));
    }
    if let Some(cgu) = spec.codegen_units {
        lines.push(format!("codegen-units = {cgu}"));
    }
    if let Some(strip) = &spec.strip {
        lines.push(format!("strip = {}", format_toml_scalar(strip)));
    }
    if let Some(panic) = &spec.panic {
        lines.push(format!("panic = {panic:?}"));
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n[profile.release]\n{}\n", lines.join("\n"))
    }
}

fn is_target_triple_key(key: &str) -> bool {
    key.contains("-linux-") || key.contains("-windows-") || key.contains("-apple-")
}

/// Генерирует `[target.<triple>]` (и `[env]` для статических `musl`-сборок) из `[targets.<triple>]`.
pub fn render_sys_target_configs(manifest: Option<&AocManifest>) -> String {
    let Some(mf) = manifest else {
        return String::new();
    };
    let mut sections = Vec::new();
    let mut has_static_musl = false;

    for (key, cfg) in mf.all_target_configs() {
        let triples: Vec<String> = if is_target_triple_key(&key) {
            vec![key.clone()]
        } else {
            match &cfg.triple {
                Some(toml::Value::String(s)) if is_target_triple_key(s) => vec![s.clone()],
                Some(toml::Value::Array(arr)) => arr
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .filter(|s| is_target_triple_key(s))
                    .map(str::to_string)
                    .collect(),
                _ => Vec::new(),
            }
        };

        for triple in triples {
            let block = render_one_sys_target(&triple, &cfg, mf.codegen.crt.as_deref());
            if triple.contains("musl")
                && cfg.crt.as_deref().or(mf.codegen.crt.as_deref()) != Some("dynamic")
            {
                has_static_musl = true;
            }
            if !block.is_empty() {
                sections.push(block);
            }
        }
    }

    if has_static_musl {
        sections.push("[env]\nPKG_CONFIG_ALL_STATIC = \"1\"\n".to_string());
    }

    sections.join("\n")
}

fn render_one_sys_target(triple: &str, cfg: &TargetConfig, global_crt: Option<&str>) -> String {
    let mut lines = Vec::new();
    if let Some(linker) = &cfg.linker {
        lines.push(format!("linker = {linker:?}"));
    }

    let mut flags: Vec<String> = cfg.rustflags.clone();
    let effective_crt = cfg.crt.as_deref().or(global_crt);
    let crt_flag = match (
        triple.contains("musl"),
        triple.contains("windows-msvc"),
        effective_crt,
    ) {
        (true, _, Some("dynamic")) => Some("target-feature=-crt-static"),
        (true, _, _) => Some("target-feature=+crt-static"),
        (false, true, Some("static")) => Some("target-feature=+crt-static"),
        (false, true, Some("dynamic")) => Some("target-feature=-crt-static"),
        (false, false, Some("static")) => Some("target-feature=+crt-static"),
        (false, false, Some("dynamic")) => Some("target-feature=-crt-static"),
        _ => None,
    };
    if let Some(cf) = crt_flag
        && !flags.iter().any(|f| f.contains("crt-static"))
    {
        flags.push("-C".to_string());
        flags.push(cf.to_string());
    }

    if !flags.is_empty() {
        let quoted: Vec<String> = flags.iter().map(|f| format!("{f:?}")).collect();
        lines.push(format!("rustflags = [{}]", quoted.join(", ")));
    }

    if lines.is_empty() {
        String::new()
    } else {
        format!("[target.{triple}]\n{}\n", lines.join("\n"))
    }
}

/// Объединяет базовый `.cargo/config.toml` из `ffi_build` и системные секции `[target.<triple>]`.
pub fn merge_cargo_config(base_cfg: Option<String>, sys_cfg: &str) -> Option<String> {
    let sys_trimmed = sys_cfg.trim();
    match (base_cfg, sys_trimmed.is_empty()) {
        (None, true) => None,
        (Some(base), true) => Some(base),
        (None, false) => Some(format!(
            "# AUTO-GENERATED BY aoclangc — DO NOT EDIT\n{sys_trimmed}\n"
        )),
        (Some(base), false) => Some(format!("{}\n\n{sys_trimmed}\n", base.trim_end())),
    }
}

/// Обновляет `CompileOptions::target` из строкового target-трипла (например, `x86_64-unknown-linux-musl`).
pub fn apply_triple_to_compile_options(
    triple: &str,
    manifest: Option<&AocManifest>,
    opts: &mut CompileOptions,
) {
    let parts: Vec<&str> = triple.split('-').collect();
    let arch = parts.first().copied().unwrap_or("x86_64");
    let os = if triple.contains("windows") {
        "windows"
    } else if triple.contains("apple-darwin") {
        "macos"
    } else if triple.contains("apple-ios") {
        "ios"
    } else if triple.contains("android") {
        "android"
    } else if triple.contains("linux") {
        "linux"
    } else if triple.contains("freebsd") {
        "freebsd"
    } else {
        "unknown"
    };
    let family = if os == "windows" {
        "windows"
    } else if arch == "wasm32" || arch == "wasm64" {
        "wasm"
    } else {
        "unix"
    };
    let env = if triple.contains("musl") {
        "musl"
    } else if triple.contains("msvc") {
        "msvc"
    } else if triple.contains("gnu") {
        "gnu"
    } else {
        ""
    };
    let pointer_width = if matches!(arch, "wasm32" | "armv7" | "thumbv7em" | "i686") {
        32
    } else {
        64
    };
    let features = opts.target.features.clone();
    opts.target = TargetSpec {
        os: os.to_string(),
        arch: arch.to_string(),
        family: family.to_string(),
        env: env.to_string(),
        pointer_width,
        features,
    };
    if let Some(mf) = manifest {
        mf.apply_target_overrides(triple, opts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_musl_gnu_windows_msvc_targets_and_release_profile() {
        let toml_src = "\
[package]
name = \"sys-app\"
version = \"0.1.0\"
profile = \"core\"

[profile.release]
opt-level = \"z\"
lto = \"fat\"
strip = \"symbols\"
codegen-units = 1
panic = \"abort\"

[targets.x86_64-unknown-linux-musl]
rustflags = [\"-C\", \"link-arg=-s\"]

[targets.x86_64-unknown-linux-gnu]
linker = \"x86_64-linux-gnu-gcc\"
crt = \"dynamic\"

[targets.x86_64-pc-windows-msvc]
crt = \"static\"

[targets.aarch64-pc-windows-msvc]
crt = \"dynamic\"
";
        let mf: AocManifest = toml::from_str(toml_src).unwrap();
        let rel = render_release_profile_toml(Some(&mf));
        assert!(rel.contains("[profile.release]"), "{rel}");
        assert!(rel.contains("opt-level = \"z\""), "{rel}");
        assert!(rel.contains("lto = \"fat\""), "{rel}");
        assert!(rel.contains("strip = \"symbols\""), "{rel}");
        assert!(rel.contains("codegen-units = 1"), "{rel}");
        assert!(rel.contains("panic = \"abort\""), "{rel}");

        let sys_cfg = render_sys_target_configs(Some(&mf));
        assert!(
            sys_cfg.contains("[target.x86_64-unknown-linux-musl]"),
            "{sys_cfg}"
        );
        assert!(sys_cfg.contains("target-feature=+crt-static"), "{sys_cfg}");
        assert!(
            sys_cfg.contains("PKG_CONFIG_ALL_STATIC = \"1\""),
            "{sys_cfg}"
        );
        assert!(
            sys_cfg.contains("[target.x86_64-unknown-linux-gnu]"),
            "{sys_cfg}"
        );
        assert!(
            sys_cfg.contains("linker = \"x86_64-linux-gnu-gcc\""),
            "{sys_cfg}"
        );
        assert!(
            sys_cfg.contains("[target.x86_64-pc-windows-msvc]"),
            "{sys_cfg}"
        );
        assert!(
            sys_cfg.contains("[target.aarch64-pc-windows-msvc]"),
            "{sys_cfg}"
        );
        assert!(sys_cfg.contains("target-feature=-crt-static"), "{sys_cfg}");
    }

    #[test]
    fn apply_triple_matches_named_target_by_triple_field() {
        let toml_src = "\
[package]
name = \"emb_app\"
version = \"0.1.0\"
profile = \"no_std\"

[targets.mcu]
triple = \"thumbv7em-none-eabihf\"
alloc = false
forbid_implicit_panics = true
forbid_recursion = true
fpu = \"forbid\"
features = [\"thumb2\"]
subsystem = \"native\"
";
        let mf: AocManifest = toml::from_str(toml_src).unwrap();
        let mut opts = CompileOptions::nostd_default();
        apply_triple_to_compile_options("thumbv7em-none-eabihf", Some(&mf), &mut opts);
        assert_eq!(opts.target.arch, "thumbv7em");
        assert_eq!(opts.target.pointer_width, 32);
        assert!(!opts.alloc);
        assert!(opts.forbid_implicit_panics);
        assert!(opts.forbid_recursion);
        assert!(opts.fpu_forbid);
        assert!(opts.target.features.contains(&"thumb2".to_string()));
        assert_eq!(opts.windows_subsystem.as_deref(), Some("native"));
    }
}
