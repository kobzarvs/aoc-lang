//! Конфигурация системных таргетов и релизного профиля (4A-sys):
//! - трансляция `[profile.release]` (`lto`, `strip`, `opt-level`, `codegen-units`, `panic`) в `.aocbuild/Cargo.toml`;
//! - синтез `[target.<triple>]` в `.aocbuild/.cargo/config.toml` для `musl`, `gnu` и `windows-msvc` (`crt = "static" | "dynamic"`).

use aoclang_core::{CompileOptions, TargetSpec};

use crate::manifest::{AocManifest, ReleaseProfileSpec, TargetConfig};

fn format_toml_scalar(v: &toml::Value) -> String {
    match v {
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::String(s) => format!("\"{}\"", crate::escape_toml_string(s)),
        toml::Value::Float(f) => f.to_string(),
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
        lines.push(format!("panic = \"{}\"", crate::escape_toml_string(panic)));
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n[profile.release]\n{}\n", lines.join("\n"))
    }
}

pub(crate) type TargetBlocks = std::collections::BTreeMap<String, (Option<String>, Vec<String>)>;

pub(crate) fn render_blocks(target_blocks: TargetBlocks) -> String {
    if target_blocks.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    for (triple, (linker, flags)) in target_blocks {
        out.push_str(&format!("[target.{}]\n", crate::format_toml_key(&triple)));
        if let Some(l) = linker {
            out.push_str(&format!("linker = \"{}\"\n", crate::escape_toml_string(&l)));
        }
        if !flags.is_empty() {
            let quoted: Vec<String> = flags
                .iter()
                .map(|f| format!("\"{}\"", crate::escape_toml_string(f)))
                .collect();
            out.push_str(&format!("rustflags = [{}]\n", quoted.join(", ")));
        }
        out.push('\n');
    }
    out
}

/// Only the selected profile may contribute flags to a named build. Multiple
/// profiles can share one target triple but disagree on its ABI and linker.
pub(crate) fn render_selected_config(manifest: Option<&AocManifest>, key: Option<&str>) -> String {
    if let (Some(mf), Some(key)) = (manifest, key)
        && mf.targets.contains_key(key)
    {
        let mut selected = mf.clone();
        selected.targets.retain(|name, _| name == key);
        return render_sys_target_configs(Some(&selected));
    }
    render_sys_target_configs(manifest)
}

/// Генерирует `[target.<triple>]` (и `[env]` для статических `musl`-сборок) из `[targets.<triple>]`.
pub fn render_sys_target_configs(manifest: Option<&AocManifest>) -> String {
    let Some(mf) = manifest else {
        return String::new();
    };
    let mut blocks = crate::targets_driver::driver_blocks(mf, None, false);
    for (triple, (linker, flags)) in crate::mobile_bundle::mobile_blocks(mf, None, false) {
        let block = blocks.entry(triple).or_default();
        if linker.is_some() {
            block.0 = linker;
        }
        block.1.extend(flags);
    }
    let mut has_static_musl = false;
    for (key, cfg) in mf.all_target_configs() {
        let mut triples: Vec<String> = cfg.triples().into_iter().map(str::to_string).collect();
        if triples.is_empty() {
            if key.matches('-').count() >= 2 {
                triples.push(key.clone());
            } else if key.eq_ignore_ascii_case("android") {
                triples.extend([
                    "aarch64-linux-android".to_string(),
                    "armv7-linux-androideabi".to_string(),
                    "x86_64-linux-android".to_string(),
                ]);
            } else if key.eq_ignore_ascii_case("ios") {
                triples.extend([
                    "aarch64-apple-ios".to_string(),
                    "aarch64-apple-ios-sim".to_string(),
                ]);
            } else if let Some(dm) = cfg.driver_model.as_deref() {
                match dm {
                    "kbuild" | "linux" => triples.push("x86_64-unknown-none".to_string()),
                    "wdk" | "windows" => triples.push("x86_64-pc-windows-msvc".to_string()),
                    "cortex-m" | "embedded" => triples.push("thumbv7em-none-eabi".to_string()),
                    _ => {}
                }
            }
        }
        for triple in triples {
            let block = blocks.entry(triple.clone()).or_default();
            if cfg.linker.is_some() {
                block.0.clone_from(&cfg.linker);
            }
            block.1.extend_from_slice(&cfg.rustflags);
            add_crt(&triple, &cfg, mf.codegen.crt.as_deref(), &mut block.1);
            has_static_musl |= triple.contains("musl")
                && cfg.crt.as_deref().or(mf.codegen.crt.as_deref()) != Some("dynamic");
        }
    }
    blocks.retain(|_, (linker, flags)| linker.is_some() || !flags.is_empty());
    let mut text = render_blocks(blocks);
    if has_static_musl {
        text.push_str("[env]\nPKG_CONFIG_ALL_STATIC = \"1\"\n");
    }
    text
}

fn add_crt(triple: &str, cfg: &TargetConfig, global_crt: Option<&str>, flags: &mut Vec<String>) {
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
}

fn merge_toml_tables(dst: &mut toml::Table, src: toml::Table) {
    for (k, v) in src {
        match (dst.get_mut(&k), v) {
            (Some(toml::Value::Table(d_tbl)), toml::Value::Table(s_tbl)) => {
                merge_toml_tables(d_tbl, s_tbl);
            }
            (Some(toml::Value::Array(d_arr)), toml::Value::Array(s_arr)) => {
                d_arr.extend(s_arr);
            }
            (_, val) => {
                dst.insert(k, val);
            }
        }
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
        (Some(base), false) => {
            if let (Ok(mut base_tbl), Ok(sys_tbl)) = (
                toml::from_str::<toml::Table>(&base),
                toml::from_str::<toml::Table>(sys_trimmed),
            ) {
                let has_overlap = base_tbl
                    .get("target")
                    .and_then(toml::Value::as_table)
                    .zip(sys_tbl.get("target").and_then(toml::Value::as_table))
                    .is_some_and(|(bt, st)| bt.keys().any(|k| st.contains_key(k)));
                if has_overlap {
                    merge_toml_tables(&mut base_tbl, sys_tbl);
                    if let Ok(merged) = toml::to_string_pretty(&base_tbl) {
                        return Some(format!(
                            "# AUTO-GENERATED BY aoclangc — DO NOT EDIT\n{merged}"
                        ));
                    }
                }
            }
            Some(format!("{}\n\n{sys_trimmed}\n", base.trim_end()))
        }
    }
}

/// Обновляет `CompileOptions::target` из строкового target-трипла (например, `x86_64-unknown-linux-musl`).
pub fn apply_triple_to_compile_options(
    triple: &str,
    manifest: Option<&AocManifest>,
    opts: &mut CompileOptions,
) -> Result<(), String> {
    use std::{
        collections::BTreeMap,
        sync::{Mutex, OnceLock},
    };
    static TARGETS: OnceLock<Mutex<BTreeMap<String, (TargetSpec, String)>>> = OnceLock::new();
    let mut cache = TARGETS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !cache.contains_key(triple) {
        let out =
            std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .args(["--print", "cfg", "--target", triple])
                .output()
                .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let cfg = stdout
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key, value.trim_matches('"')))
            .collect::<BTreeMap<_, _>>();
        let field = |key: &str| {
            cfg.get(key)
                .copied()
                .map(str::to_owned)
                .ok_or_else(|| format!("rustc: отсутствует {key} для {triple}"))
        };
        let target = TargetSpec {
            arch: field("target_arch")?,
            os: field("target_os")?,
            family: cfg.get("target_family").copied().unwrap_or("").to_string(),
            env: field("target_env")?,
            pointer_width: field("target_pointer_width")?
                .parse()
                .map_err(|_| format!("rustc: неверный target_pointer_width для {triple}"))?,
            features: Vec::new(),
        };
        cache.insert(triple.to_owned(), (target, field("target_endian")?));
    }
    let (mut target, endian) = cache[triple].clone();
    target.features = std::mem::take(&mut opts.target.features);
    opts.target = target;
    opts.target_endian = endian;
    opts.target_triple = Some(triple.to_owned());
    if let Some(mf) = manifest {
        mf.apply_target_overrides(triple, opts);
    }
    Ok(())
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
    fn named_target_excludes_other_flags_for_the_same_triple() {
        let mf: AocManifest = toml::from_str(
            r#"
[targets.restricted]
triple = "x86_64-unknown-linux-gnu"
fpu = "forbid"
rustflags = ["--cfg=restricted"]
[targets.normal]
triple = "x86_64-unknown-linux-gnu"
fpu = "enabled"
rustflags = ["--cfg=normal"]
"#,
        )
        .unwrap();
        let cfg = render_selected_config(Some(&mf), Some("normal"));
        assert!(cfg.contains("--cfg=normal"));
        assert!(!cfg.contains("restricted") && !cfg.contains("-sse"));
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
        apply_triple_to_compile_options("thumbv7em-none-eabihf", Some(&mf), &mut opts).unwrap();
        assert_eq!(opts.target.arch, "arm");
        assert_eq!(opts.target.pointer_width, 32);
        assert!(!opts.alloc);
        assert!(opts.forbid_implicit_panics);
        assert!(opts.forbid_recursion);
        assert!(opts.fpu_forbid);
        assert!(opts.target.features.contains(&"thumb2".to_string()));
        assert_eq!(opts.windows_subsystem.as_deref(), Some("native"));
    }

    #[test]
    fn rustc_layout_and_combined_cargo_config() {
        let mut opts = CompileOptions::core_default();
        for (triple, arch, family) in [
            ("thumbv6m-none-eabi", "arm", ""),
            ("wasm32-unknown-unknown", "wasm32", "wasm"),
        ] {
            apply_triple_to_compile_options(triple, None, &mut opts).unwrap();
            assert_eq!(opts.target.arch, arch);
            assert_eq!(opts.target.family, family);
            assert_eq!(opts.target.pointer_width, 32);
        }
        let mf: AocManifest = toml::from_str(
            r#"[targets.android]
triple = "aarch64-linux-android"
linker = "clang"
rustflags = ["-C","debuginfo=1","-C","opt-level=z"]
[targets.driver]
triple = "x86_64-pc-windows-msvc"
driver_model = "wdk"
rustflags = ["-C","debuginfo=1","-C","opt-level=z"]
"#,
        )
        .unwrap();
        let text = render_sys_target_configs(Some(&mf));
        let cfg: toml::Table = toml::from_str(&text).unwrap();
        for key in ["aarch64-linux-android", "x86_64-pc-windows-msvc"] {
            let flags = cfg["target"][key]["rustflags"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f.as_str().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(
                flags
                    .windows(4)
                    .filter(|a| *a == ["-C", "debuginfo=1", "-C", "opt-level=z"])
                    .count(),
                1
            );
        }
        assert!(text.contains("max-page-size"));
    }
}
