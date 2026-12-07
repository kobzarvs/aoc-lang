//! Генератор артефактов для драйверов и embedded `#![no_std]` (4A-drv):
//! - `.cargo/config.toml` с soft-float / kernel флагами (`-C target-feature=-mmx,-sse,-sse2,-x87`);
//! - обёртка модуля ядра Linux (`Kbuild` + C-shim);
//! - заглушки Windows WDK (`sources` + `.inf`);
//! - линкер-скрипт Cortex-M (`memory.x`);
//! - изолированный FPU-подкрейт (`Cargo.toml` + `src/lib.rs` с `extern "C"` ABI без `f32`/`f64` по значению).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::{AocManifest, TargetConfig};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriverArtifactReport {
    pub cargo_config: String,
    pub written_files: Vec<PathBuf>,
}

/// Нормализует имя пакета в идентификатор Rust/архива `lib<crate>.a`.
fn rust_ident_name(pkg_name: &str) -> String {
    pkg_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Определяет, запрещён ли FPU для цели / манифеста.
pub fn is_fpu_forbidden(manifest: &AocManifest, target_cfg: Option<&TargetConfig>) -> bool {
    if let Some(t) = target_cfg
        && let Some(fpu) = t.fpu.as_deref().map(str::trim)
    {
        return matches!(fpu, "forbid" | "soft" | "disable");
    }
    manifest.codegen.fpu_forbid.unwrap_or_else(|| {
        matches!(
            manifest.codegen.fpu.as_deref().map(str::trim),
            Some("forbid" | "soft" | "disable")
        )
    })
}

/// Определяет, включён ли изолированный FPU-подкрейт.
pub fn is_fpu_isolated(manifest: &AocManifest, target_cfg: Option<&TargetConfig>) -> bool {
    if let Some(t) = target_cfg {
        if let Some(iso) = t.fpu_isolated {
            return iso;
        }
        if t.fpu.as_deref().map(str::trim) == Some("isolated") || t.fpu_subcrate.is_some() {
            return true;
        }
    }
    manifest.codegen.fpu_isolated.unwrap_or(false)
        || manifest.codegen.fpu.as_deref().map(str::trim) == Some("isolated")
}

/// Вычисляет специфичные для драйвера/embedded rustflags под целевой triple.
pub fn driver_rustflags_for_triple(
    triple: &str,
    fpu_forbid: bool,
    driver_model: Option<&str>,
    linker_script: Option<&str>,
) -> Vec<String> {
    let mut flags = Vec::new();
    let lower = triple.to_ascii_lowercase();
    let is_kernel_x86 = lower.starts_with("x86_64")
        && (fpu_forbid
            || lower.contains("none")
            || matches!(driver_model, Some("kbuild" | "linux" | "wdk" | "windows")));
    if is_kernel_x86 {
        flags.push("-C".to_string());
        flags.push("target-feature=-mmx,-sse,-sse2,-x87".to_string());
    } else if lower.starts_with("aarch64") && (fpu_forbid || lower.contains("none")) {
        flags.push("-C".to_string());
        flags.push("target-feature=-neon,-fp-armv8".to_string());
    } else if fpu_forbid
        && (lower.starts_with("arm") || lower.starts_with("thumb") || lower.starts_with("riscv"))
    {
        flags.push("-C".to_string());
        flags.push("target-feature=+soft-float".to_string());
    }

    if let Some(script) = linker_script
        && !script.trim().is_empty()
    {
        flags.push("-C".to_string());
        flags.push(format!("link-arg=-T{}", script.trim()));
    } else if matches!(driver_model, Some("cortex-m" | "embedded")) {
        flags.push("-C".to_string());
        flags.push("link-arg=-Tmemory.x".to_string());
    }

    if matches!(driver_model, Some("kbuild" | "linux")) {
        flags.push("-C".to_string());
        flags.push("relocation-model=static".to_string());
        flags.push("-C".to_string());
        flags.push("code-model=kernel".to_string());
    }

    flags
}

/// Генерирует секции `.cargo/config.toml` для драйверных/embedded целей.
pub fn render_driver_cargo_config(manifest: &AocManifest, target_name: Option<&str>) -> String {
    let mut target_blocks: BTreeMap<String, (Option<String>, Vec<String>)> = BTreeMap::new();

    if let Some(tname) = target_name {
        let target_cfg = manifest.target_config(tname);
        let fpu_forbid = is_fpu_forbidden(manifest, target_cfg.as_ref());
        let driver_model = target_cfg.as_ref().and_then(|t| t.driver_model.as_deref());
        let linker_script = target_cfg.as_ref().and_then(|t| t.linker_script.as_deref());
        let triples: Vec<String> = match target_cfg.as_ref() {
            Some(cfg) if !cfg.triples().is_empty() => {
                cfg.triples().into_iter().map(str::to_string).collect()
            }
            _ => match driver_model {
                Some("kbuild" | "linux") => vec!["x86_64-unknown-none".to_string()],
                Some("wdk" | "windows") => vec!["x86_64-pc-windows-msvc".to_string()],
                Some("cortex-m" | "embedded") => vec!["thumbv7em-none-eabi".to_string()],
                _ if fpu_forbid => vec!["x86_64-unknown-none".to_string()],
                _ => Vec::new(),
            },
        };
        for triple in triples {
            let mut flags =
                driver_rustflags_for_triple(&triple, fpu_forbid, driver_model, linker_script);
            if let Some(cfg) = target_cfg.as_ref() {
                for extra in &cfg.rustflags {
                    if !flags.contains(extra) {
                        flags.push(extra.clone());
                    }
                }
            }
            let linker = target_cfg.as_ref().and_then(|c| c.linker.clone());
            target_blocks.insert(triple, (linker, flags));
        }
    } else {
        let all_targets = manifest.all_target_configs();
        for target_cfg in all_targets.values() {
            let is_driver_target = target_cfg.driver_model.is_some()
                || target_cfg.linker_script.is_some()
                || target_cfg.fpu.is_some()
                || target_cfg
                    .primary_triple()
                    .is_some_and(|tr| tr.contains("none") || tr.contains("thumb"));
            if !is_driver_target {
                continue;
            }
            let fpu_forbid = is_fpu_forbidden(manifest, Some(target_cfg));
            let driver_model = target_cfg.driver_model.as_deref();
            let linker_script = target_cfg.linker_script.as_deref();
            let triples: Vec<String> = if !target_cfg.triples().is_empty() {
                target_cfg
                    .triples()
                    .into_iter()
                    .map(str::to_string)
                    .collect()
            } else {
                match driver_model {
                    Some("kbuild" | "linux") => vec!["x86_64-unknown-none".to_string()],
                    Some("wdk" | "windows") => vec!["x86_64-pc-windows-msvc".to_string()],
                    Some("cortex-m" | "embedded") => vec!["thumbv7em-none-eabi".to_string()],
                    _ => Vec::new(),
                }
            };
            for triple in triples {
                let mut flags =
                    driver_rustflags_for_triple(&triple, fpu_forbid, driver_model, linker_script);
                for extra in &target_cfg.rustflags {
                    if !flags.contains(extra) {
                        flags.push(extra.clone());
                    }
                }
                target_blocks.insert(triple, (target_cfg.linker.clone(), flags));
            }
        }
        if target_blocks.is_empty() && is_fpu_forbidden(manifest, None) {
            let flags = driver_rustflags_for_triple("x86_64-unknown-none", true, None, None);
            target_blocks.insert("x86_64-unknown-none".to_string(), (None, flags));
        }
    }

    if target_blocks.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    for (triple, (linker, flags)) in target_blocks {
        out.push_str(&format!("[target.{triple}]\n"));
        if let Some(l) = linker {
            out.push_str(&format!("linker = {l:?}\n"));
        }
        if !flags.is_empty() {
            let quoted: Vec<String> = flags.iter().map(|f| format!("{f:?}")).collect();
            out.push_str(&format!("rustflags = [{}]\n", quoted.join(", ")));
        }
        out.push('\n');
    }
    out
}

/// Генерирует Linux Kernel `Kbuild` файл для сборки `.ko` из `staticlib` `.a`.
pub fn render_kbuild(pkg_name: &str, fpu_subcrate: Option<&str>) -> String {
    let crate_ident = rust_ident_name(pkg_name);
    let mut kbuild = format!(
        "# Автоматически сгенерировано aoclang (4A-drv Kbuild)\n\
         obj-m += {crate_ident}.o\n\
         {crate_ident}-y := aoc_kmod_wrapper.o lib{crate_ident}.a\n"
    );
    if let Some(sub) = fpu_subcrate {
        let sub_ident = rust_ident_name(sub);
        kbuild.push_str(&format!(
            "# Изолированный FPU-подкрейт (вызовы строго в kernel_fpu_begin()/kernel_fpu_end()):\n\
             {crate_ident}-y += lib{sub_ident}.a\n\
             CFLAGS_{crate_ident}.o += -mno-sse -mno-mmx -mno-sse2 -mno-3dnow -mno-avx\n"
        ));
    } else {
        kbuild.push_str("ccflags-y += -mno-sse -mno-mmx -mno-sse2 -mno-3dnow -mno-avx\n");
    }
    kbuild
}

/// Генерирует минимальный C wrapper (`aoc_kmod_wrapper.c`) для Linux kernel module.
pub fn render_kbuild_wrapper_c(pkg_name: &str) -> String {
    let crate_ident = rust_ident_name(pkg_name);
    format!(
        "/* Автоматически сгенерировано aoclang (4A-drv Linux kernel wrapper) */\n\
         #include <linux/module.h>\n\
         #include <linux/kernel.h>\n\
         #include <linux/init.h>\n\n\
         extern int {crate_ident}_init(void);\n\
         extern void {crate_ident}_exit(void);\n\n\
         static int __init aoc_drv_init(void) {{\n\
             return {crate_ident}_init();\n\
         }}\n\n\
         static void __exit aoc_drv_exit(void) {{\n\
             {crate_ident}_exit();\n\
         }}\n\n\
         module_init(aoc_drv_init);\n\
         module_exit(aoc_drv_exit);\n\
         MODULE_LICENSE(\"Dual MIT/GPL\");\n\
         MODULE_DESCRIPTION(\"{pkg_name} aoclang kernel driver\");\n"
    )
}

/// Генерирует файл `sources` для Windows WDK.
pub fn render_wdk_sources(pkg_name: &str) -> String {
    let crate_ident = rust_ident_name(pkg_name);
    format!(
        "# Автоматически сгенерировано aoclang (4A-drv WDK sources)\n\
         TARGETNAME={crate_ident}\n\
         TARGETTYPE=DRIVER\n\
         DRIVER_ALIGNMENT=0x1000\n\
         TARGETLIBS=$(DDK_LIB_PATH)\\ntoskrnl.lib $(OBJ_PATH)\\$O\\{crate_ident}.lib\n\
         SOURCES=aoc_wdk_entry.c\n\
         MSC_WARNING_LEVEL=/W4 /WX\n"
    )
}

/// Генерирует `.inf` файл установки для Windows WDK драйвера.
pub fn render_wdk_inf(pkg_name: &str) -> String {
    let crate_ident = rust_ident_name(pkg_name);
    format!(
        "; Автоматически сгенерировано aoclang (4A-drv WDK INF)\n\
         [Version]\n\
         Signature=\"$WINDOWS NT$\"\n\
         Class=System\n\
         ClassGuid={{4D36E97D-E325-11CE-BFC1-08002BE10318}}\n\
         Provider=%ManufacturerName%\n\
         DriverVer=01/01/2026,1.0.0.0\n\n\
         [DestinationDirs]\n\
         DefaultDestDir = 12\n\n\
         [SourceDisksNames]\n\
         1 = %DiskName%,,,\n\n\
         [SourceDisksFiles]\n\
         {crate_ident}.sys = 1,,\n\n\
         [Standard.NTamd64]\n\
         %{crate_ident}.DeviceDesc%={crate_ident}_Device, Root\\{crate_ident}\n\n\
         [{crate_ident}_Device.NT]\n\
         CopyFiles=Drivers_Dir\n\n\
         [Drivers_Dir]\n\
         {crate_ident}.sys\n\n\
         [{crate_ident}_Device.NT.Services]\n\
         AddService = {crate_ident},%SPSVCINST_ASSOCSERVICE%, {crate_ident}_Service_Inst\n\n\
         [{crate_ident}_Service_Inst]\n\
         DisplayName    = %{crate_ident}.SVCDESC%\n\
         ServiceType    = 1\n\
         StartType      = 3\n\
         ErrorControl   = 1\n\
         ServiceBinary  = %12%\\{crate_ident}.sys\n\n\
         [Strings]\n\
         SPSVCINST_ASSOCSERVICE= 0x00000002\n\
         ManufacturerName=\"aoclang\"\n\
         DiskName=\"{pkg_name} Installation Disk\"\n\
         {crate_ident}.DeviceDesc=\"{pkg_name} Driver\"\n\
         {crate_ident}.SVCDESC=\"{pkg_name} Kernel Service\"\n"
    )
}

/// Генерирует стандартный линкер-скрипт Cortex-M `memory.x`.
pub fn render_cortex_m_memory_x(
    flash_origin: &str,
    flash_len: &str,
    ram_origin: &str,
    ram_len: &str,
) -> String {
    format!(
        "/* Автоматически сгенерировано aoclang (4A-drv Cortex-M memory.x) */\n\
         MEMORY\n\
         {{\n\
           FLASH : ORIGIN = {flash_origin}, LENGTH = {flash_len}\n\
           RAM   : ORIGIN = {ram_origin}, LENGTH = {ram_len}\n\
         }}\n"
    )
}

/// Генерирует манифест и заготовку исходного кода для изолированного FPU-подкрейта.
/// Контракт: только `extern "C"` функции, без передачи `f32`/`f64` по значению в ABI
/// (используются только указатели `*const`/`*mut` и целые `u32`/`u64`/`i32`/`i64`/`usize`).
pub fn render_fpu_subcrate_files(subcrate_name: &str) -> (String, String) {
    let lib_name = rust_ident_name(subcrate_name);
    let cargo_toml = format!(
        "[package]\n\
         name = \"{subcrate_name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lib]\n\
         name = \"{lib_name}\"\n\
         crate-type = [\"staticlib\", \"rlib\"]\n\n\
         [profile.release]\n\
         panic = \"abort\"\n\
         lto = true\n"
    );
    let lib_rs = format!(
        "#![no_std]\n\
         //! Изолированный FPU-подкрейт для `{subcrate_name}`.\n\
         //! ВНИМАНИЕ: Вызывать только внутри `kernel_fpu_begin()` / `kernel_fpu_end()`.\n\
         //! ABI `extern \"C\"` принимает только указатели и целые числа.\n\n\
         /// Пример векторно-математической процедуры без `f32`/`f64` по значению в ABI.\n\
         #[unsafe(no_mangle)]\n\
         pub unsafe extern \"C\" fn {lib_name}_scale_i32_q16(\n\
             input_ptr: *const i32,\n\
             output_ptr: *mut i32,\n\
             len: usize,\n\
             scale_num: i32,\n\
             scale_den: i32,\n\
         ) -> i32 {{\n\
             if input_ptr.is_null() || output_ptr.is_null() || scale_den == 0 {{\n\
                 return -1;\n\
             }}\n\
             let factor = (scale_num as f64) / (scale_den as f64);\n\
             let mut i = 0usize;\n\
             while i < len {{\n\
                 let v = unsafe {{ *input_ptr.add(i) }} as f64;\n\
                 let out_val = (v * factor) as i32;\n\
                 unsafe {{ *output_ptr.add(i) = out_val; }}\n\
                 i += 1;\n\
             }}\n\
             0\n\
         }}\n"
    );
    (cargo_toml, lib_rs)
}

/// Записывает артефакты 4A-drv в `build_dir` согласно конфигурации манифеста и целевого блока.
pub fn synthesize_driver_artifacts(
    manifest: &AocManifest,
    target_name: Option<&str>,
    build_dir: &Path,
) -> Result<DriverArtifactReport, String> {
    let target_cfg = target_name.and_then(|t| manifest.target_config(t));
    let cargo_config = render_driver_cargo_config(manifest, target_name);
    let mut written_files = Vec::new();

    let driver_model = target_cfg.as_ref().and_then(|t| t.driver_model.as_deref());
    let fpu_subcrate = target_cfg.as_ref().and_then(|t| t.fpu_subcrate.as_deref());
    let pkg_name = manifest.package_name().unwrap_or("aoc_drv");
    let crate_ident = rust_ident_name(pkg_name);

    match driver_model {
        Some("kbuild" | "linux") => {
            let kbuild_path = build_dir.join("Kbuild");
            fs::write(&kbuild_path, render_kbuild(pkg_name, fpu_subcrate))
                .map_err(|e| format!("не удалось записать {}: {e}", kbuild_path.display()))?;
            written_files.push(kbuild_path);

            let c_path = build_dir.join("aoc_kmod_wrapper.c");
            fs::write(&c_path, render_kbuild_wrapper_c(pkg_name))
                .map_err(|e| format!("не удалось записать {}: {e}", c_path.display()))?;
            written_files.push(c_path);
        }
        Some("wdk" | "windows") => {
            let sources_path = build_dir.join("sources");
            fs::write(&sources_path, render_wdk_sources(pkg_name))
                .map_err(|e| format!("не удалось записать {}: {e}", sources_path.display()))?;
            written_files.push(sources_path);

            let inf_path = build_dir.join(format!("{crate_ident}.inf"));
            fs::write(&inf_path, render_wdk_inf(pkg_name))
                .map_err(|e| format!("не удалось записать {}: {e}", inf_path.display()))?;
            written_files.push(inf_path);
        }
        Some("cortex-m" | "embedded") => {
            let mem_name = target_cfg
                .as_ref()
                .and_then(|t| t.linker_script.as_deref())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("memory.x");
            let mem_path = build_dir.join(mem_name);
            if let Some(parent) = mem_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("не удалось создать каталог {}: {e}", parent.display()))?;
            }
            if !mem_path.exists() {
                fs::write(
                    &mem_path,
                    render_cortex_m_memory_x("0x08000000", "256K", "0x20000000", "64K"),
                )
                .map_err(|e| format!("не удалось записать {}: {e}", mem_path.display()))?;
            }
            written_files.push(mem_path);
        }
        _ => {}
    }

    if is_fpu_isolated(manifest, target_cfg.as_ref()) {
        let sub_name = fpu_subcrate
            .map(str::to_string)
            .unwrap_or_else(|| format!("{crate_ident}_fpu"));
        let sub_dir = build_dir.join(&sub_name);
        let sub_src = sub_dir.join("src");
        fs::create_dir_all(&sub_src).map_err(|e| {
            format!(
                "не удалось создать каталог FPU-подкрейта {}: {e}",
                sub_src.display()
            )
        })?;
        let (sub_toml, sub_lib) = render_fpu_subcrate_files(&sub_name);
        let toml_path = sub_dir.join("Cargo.toml");
        let lib_path = sub_src.join("lib.rs");
        fs::write(&toml_path, sub_toml)
            .map_err(|e| format!("не удалось записать {}: {e}", toml_path.display()))?;
        fs::write(&lib_path, sub_lib)
            .map_err(|e| format!("не удалось записать {}: {e}", lib_path.display()))?;
        written_files.push(toml_path);
        written_files.push(lib_path);
    }

    Ok(DriverArtifactReport {
        cargo_config,
        written_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_kernel_soft_float_cargo_config_and_driver_artifacts() {
        let manifest: AocManifest = toml::from_str(
            r#"
[package]
name = "nvme-drv"
version = "0.1.0"
profile = "no_std"
alloc = false

[codegen]
fpu = "forbid"
forbid_implicit_panics = true
forbid_recursion = true

[targets.linux_kmod]
triple = "x86_64-unknown-none"
driver-model = "kbuild"
fpu = "forbid"
fpu-isolated = true
fpu-subcrate = "nvme_drv_fpu"

[targets.win_wdk]
triple = "x86_64-pc-windows-msvc"
driver-model = "wdk"
fpu = "forbid"

[targets.mcu]
triple = "thumbv7em-none-eabi"
driver-model = "cortex-m"
linker-script = "memory.x"
fpu = "forbid"
"#,
        )
        .expect("parse manifest");

        let kcfg = render_driver_cargo_config(&manifest, Some("linux_kmod"));
        assert!(kcfg.contains("[target.x86_64-unknown-none]"));
        assert!(kcfg.contains("target-feature=-mmx,-sse,-sse2,-x87"));
        assert!(kcfg.contains("code-model=kernel"));

        let mcu_cfg = render_driver_cargo_config(&manifest, Some("mcu"));
        assert!(mcu_cfg.contains("target-feature=+soft-float"));
        assert!(mcu_cfg.contains("link-arg=-Tmemory.x"));

        let tmp =
            std::env::temp_dir().join(format!("aoclang_m4b_driver_unit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let k_dir = tmp.join("kbuild");
        fs::create_dir_all(&k_dir).unwrap();
        let rep = synthesize_driver_artifacts(&manifest, Some("linux_kmod"), &k_dir).unwrap();
        assert!(rep.written_files.iter().any(|p| p.ends_with("Kbuild")));
        assert!(
            rep.written_files
                .iter()
                .any(|p| p.ends_with("nvme_drv_fpu/Cargo.toml"))
        );
        let kbuild_txt = fs::read_to_string(k_dir.join("Kbuild")).unwrap();
        assert!(kbuild_txt.contains("libnvme_drv.a"));
        assert!(kbuild_txt.contains("libnvme_drv_fpu.a"));

        let w_dir = tmp.join("wdk");
        fs::create_dir_all(&w_dir).unwrap();
        synthesize_driver_artifacts(&manifest, Some("win_wdk"), &w_dir).unwrap();
        assert!(w_dir.join("sources").is_file());
        assert!(w_dir.join("nvme_drv.inf").is_file());

        let m_dir = tmp.join("mcu");
        fs::create_dir_all(&m_dir).unwrap();
        synthesize_driver_artifacts(&manifest, Some("mcu"), &m_dir).unwrap();
        assert!(
            fs::read_to_string(m_dir.join("memory.x"))
                .unwrap()
                .contains("FLASH")
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
