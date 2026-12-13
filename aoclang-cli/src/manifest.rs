//! Разбор и генерация `aoclang.toml` и преобразование манифеста в `CompileOptions`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use aoclang_core::{
    CompileOptions, CompileProfile, CrateKind, EntryMode, OverflowPolicy, RuntimePolicy, TargetSpec,
};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AocManifest {
    #[serde(default)]
    pub lang_edition: Option<String>,
    /// Может быть строкой (`profile = "core"`) или таблицей секций (`[profile.release]`).
    #[serde(default)]
    pub profile: Option<toml::Value>,
    #[serde(default)]
    pub package: Option<PackageSection>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub lib: Option<String>,
    #[serde(default)]
    pub bin: Vec<BinTarget>,
    #[serde(default)]
    pub alloc: Option<bool>,
    #[serde(default)]
    pub panic: Option<String>,
    #[serde(default)]
    pub features: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub codegen: CodegenSection,
    #[serde(default)]
    pub dependencies: BTreeMap<String, toml::Value>,
    #[serde(default, rename = "rust-dependencies")]
    pub rust_dependencies: BTreeMap<String, toml::Value>,
    #[serde(default, rename = "c-dependencies")]
    pub c_dependencies: BTreeMap<String, toml::Value>,
    #[serde(default, rename = "cpp-dependencies")]
    pub cpp_dependencies: BTreeMap<String, toml::Value>,
    #[serde(default)]
    pub targets: BTreeMap<String, toml::Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PackageSection {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub lang_edition: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub lib: Option<String>,
    #[serde(default)]
    pub alloc: Option<bool>,
    #[serde(default)]
    pub panic: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct BinTarget {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CodegenSection {
    #[serde(default)]
    pub overflow: Option<String>,
    #[serde(default)]
    pub forbid_implicit_panics: Option<bool>,
    #[serde(default)]
    pub fpu_forbid: Option<bool>,
    #[serde(default)]
    pub fpu: Option<String>,
    #[serde(default, rename = "fpu-isolated", alias = "fpu_isolated")]
    pub fpu_isolated: Option<bool>,
    #[serde(default, rename = "forbid-recursion", alias = "forbid_recursion")]
    pub forbid_recursion: Option<bool>,
    #[serde(default)]
    pub subprofile: Option<String>,
    #[serde(default, rename = "entry-kind", alias = "entry_kind")]
    pub entry_kind: Option<String>,
    #[serde(default)]
    pub forbid_unsafe_in_app: Option<bool>,
    #[serde(default)]
    pub max_single_alloc_bytes: Option<toml::Value>,
    #[serde(default)]
    pub json_i64: Option<String>,
    #[serde(default)]
    pub windows_subsystem: Option<String>,
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub cxx_stdlib: Option<String>,
    #[serde(default)]
    pub crt: Option<String>,
    #[serde(default)]
    pub crate_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ReleaseProfileSpec {
    #[serde(default)]
    pub lto: Option<toml::Value>,
    #[serde(default)]
    pub strip: Option<toml::Value>,
    #[serde(default, rename = "opt-level", alias = "opt_level")]
    pub opt_level: Option<toml::Value>,
    #[serde(default, rename = "codegen-units", alias = "codegen_units")]
    pub codegen_units: Option<u32>,
    #[serde(default)]
    pub panic: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TargetConfig {
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub triple: Option<toml::Value>,
    #[serde(default, rename = "crate-type", alias = "crate_type")]
    pub crate_type: Option<toml::Value>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub crt: Option<String>,
    #[serde(default)]
    pub rustflags: Vec<String>,
    #[serde(default)]
    pub linker: Option<String>,
    #[serde(default)]
    pub subsystem: Option<String>,
    #[serde(default)]
    pub runtime_sink: Option<String>,
    #[serde(default)]
    pub bundle_id: Option<String>,
    #[serde(default)]
    pub high_dpi: Option<bool>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub categories: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default, rename = "linker-script", alias = "linker_script")]
    pub linker_script: Option<String>,
    #[serde(default, rename = "driver-model", alias = "driver_model")]
    pub driver_model: Option<String>,
    #[serde(default)]
    pub fpu: Option<String>,
    #[serde(default, rename = "fpu-isolated", alias = "fpu_isolated")]
    pub fpu_isolated: Option<bool>,
    #[serde(default, rename = "fpu-subcrate", alias = "fpu_subcrate")]
    pub fpu_subcrate: Option<String>,
    #[serde(default, rename = "forbid-recursion", alias = "forbid_recursion")]
    pub forbid_recursion: Option<bool>,
    #[serde(
        default,
        rename = "forbid-implicit-panics",
        alias = "forbid_implicit_panics"
    )]
    pub forbid_implicit_panics: Option<bool>,
    #[serde(default)]
    pub alloc: Option<bool>,
    #[serde(default)]
    pub bridge: Option<String>,
    #[serde(default, rename = "page-size-16kb", alias = "page_size_16kb")]
    pub page_size_16kb: Option<bool>,
    #[serde(default, rename = "bundle-cpp-shared", alias = "bundle_cpp_shared")]
    pub bundle_cpp_shared: Option<bool>,
    #[serde(default, rename = "ndk-home", alias = "ndk_home")]
    pub ndk_home: Option<String>,
    #[serde(default, rename = "cxx-stdlib", alias = "cxx_stdlib")]
    pub cxx_stdlib: Option<String>,
    #[serde(default, rename = "min-sdk", alias = "min_sdk")]
    pub min_sdk: Option<u32>,
    #[serde(
        default,
        rename = "ios-deployment-target",
        alias = "ios_deployment_target"
    )]
    pub ios_deployment_target: Option<String>,
    #[serde(default, rename = "jni-package", alias = "jni_package")]
    pub jni_package: Option<String>,
    #[serde(default, rename = "jni-class", alias = "jni_class")]
    pub jni_class: Option<String>,
    #[serde(default, rename = "rust-dependencies")]
    pub rust_dependencies: BTreeMap<String, toml::Value>,
}

impl TargetConfig {
    pub fn primary_triple(&self) -> Option<&str> {
        match &self.triple {
            Some(toml::Value::String(s)) => Some(s.as_str()),
            Some(toml::Value::Array(arr)) => arr.first().and_then(toml::Value::as_str),
            _ => None,
        }
    }

    pub fn triples(&self) -> Vec<&str> {
        match &self.triple {
            Some(toml::Value::String(s)) => vec![s.as_str()],
            Some(toml::Value::Array(arr)) => arr.iter().filter_map(toml::Value::as_str).collect(),
            _ => Vec::new(),
        }
    }

    pub fn crate_types(&self) -> Vec<String> {
        match &self.crate_type {
            Some(toml::Value::String(s)) => vec![s.clone()],
            Some(toml::Value::Array(arr)) => arr
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }
}

pub fn parse_max_single_alloc_bytes(val: &toml::Value) -> Result<u64, String> {
    match val {
        toml::Value::Integer(n) => u64::try_from(*n).map_err(|_| {
            format!("некорректный max_single_alloc_bytes = {n}: ожидается неотрицательное целое")
        }),
        toml::Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("unlimited") {
                return Ok(u64::MAX);
            }
            let lower = trimmed.to_ascii_lowercase();
            let (digits, mult) = if let Some(d) = lower.strip_suffix("gib") {
                (d, 1024u64 * 1024 * 1024)
            } else if let Some(d) = lower.strip_suffix("mib") {
                (d, 1024u64 * 1024)
            } else if let Some(d) = lower.strip_suffix("kib") {
                (d, 1024u64)
            } else if let Some(d) = lower.strip_suffix("gb") {
                (d, 1000u64 * 1000 * 1000)
            } else if let Some(d) = lower.strip_suffix("mb") {
                (d, 1000u64 * 1000)
            } else if let Some(d) = lower.strip_suffix("kb") {
                (d, 1000u64)
            } else if let Some(d) = lower.strip_suffix('b') {
                (d, 1u64)
            } else {
                (lower.as_str(), 1u64)
            };
            let base = digits
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("некорректное значение max_single_alloc_bytes = «{raw}»"))?;
            base.checked_mul(mult)
                .ok_or_else(|| format!("переполнение при разборе max_single_alloc_bytes = «{raw}»"))
        }
        other => Err(format!(
            "некорректный тип max_single_alloc_bytes = {other}: ожидалась строка или целое"
        )),
    }
}

pub fn validate_safe_path_component(label: &str, raw: &str) -> Result<String, String> {
    if raw.trim().is_empty() {
        return Err(format!("некорректный {label}: пустое значение"));
    }
    if raw.chars().any(char::is_control) {
        return Err(format!(
            "некорректный {label}: управляющие символы не допускаются"
        ));
    }
    if raw.contains(['/', '\\', '\0', ':']) || raw == "." || raw == ".." {
        return Err(format!(
            "некорректный {label} «{raw}»: ожидается безопасное одиночное имя без разделителей и обхода каталогов"
        ));
    }
    let mut comps = Path::new(raw).components();
    match (comps.next(), comps.next()) {
        (Some(std::path::Component::Normal(_)), None) => Ok(raw.to_string()),
        _ => Err(format!(
            "некорректный {label} «{raw}»: ожидается безопасное одиночное имя"
        )),
    }
}

pub(crate) fn validate_crate_key(key: &str) -> Result<(), String> {
    if !crate::rustmeta::is_valid_crate_name(key) {
        return Err(format!(
            "некорректное имя зависимости «{key}» в [rust-dependencies]"
        ));
    }
    Ok(())
}

pub(crate) fn validate_no_control_chars(label: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("некорректное значение {label}: пустая строка"));
    }
    if value.chars().any(char::is_control) {
        return Err(format!(
            "некорректное значение {label}: управляющие символы не допускаются"
        ));
    }
    Ok(())
}

impl AocManifest {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(name) = self.package_name() {
            validate_safe_path_component("package.name", name)?;
        }
        if let Some(prof) = &self.profile {
            match prof {
                toml::Value::String(_) => {}
                toml::Value::Table(tbl) => {
                    if let Some(rel) = tbl.get("release") {
                        let spec: ReleaseProfileSpec = rel
                            .clone()
                            .try_into()
                            .map_err(|e| format!("некорректная секция [profile.release]: {e}"))?;
                        if let Some(opt) = &spec.opt_level
                            && !matches!(opt, toml::Value::String(_) | toml::Value::Integer(_))
                        {
                            return Err(
                                "некорректное поле [profile.release].opt-level: ожидается строка или целое"
                                    .to_string(),
                            );
                        }
                        if let Some(lto) = &spec.lto
                            && !matches!(lto, toml::Value::Boolean(_) | toml::Value::String(_))
                        {
                            return Err(
                                "некорректное поле [profile.release].lto: ожидается bool или строка"
                                    .to_string(),
                            );
                        }
                        if let Some(strip) = &spec.strip
                            && !matches!(strip, toml::Value::Boolean(_) | toml::Value::String(_))
                        {
                            return Err(
                                "некорректное поле [profile.release].strip: ожидается bool или строка"
                                    .to_string(),
                            );
                        }
                        if let Some(panic) = &spec.panic {
                            validate_no_control_chars("profile.release.panic", panic)?;
                        }
                    }
                }
                _ => {
                    return Err(
                        "некорректное поле profile: ожидается строка или таблица".to_string()
                    );
                }
            }
        }
        for key in self.rust_dependencies.keys() {
            validate_crate_key(key)?;
        }
        for (key, val) in &self.targets {
            let tcfg: TargetConfig = val
                .clone()
                .try_into()
                .map_err(|e| format!("некорректная секция [targets.{key}]: {e}"))?;
            if let Some(tr) = &tcfg.triple {
                match tr {
                    toml::Value::String(s) => {
                        validate_no_control_chars(&format!("targets.{key}.triple"), s)?;
                    }
                    toml::Value::Array(arr) => {
                        for item in arr {
                            let s = item.as_str().ok_or_else(|| {
                                format!(
                                    "некорректный элемент в targets.{key}.triple: ожидается строка"
                                )
                            })?;
                            validate_no_control_chars(&format!("targets.{key}.triple"), s)?;
                        }
                    }
                    _ => {
                        return Err(format!(
                            "некорректное поле targets.{key}.triple: ожидается строка или массив строк"
                        ));
                    }
                }
            }
            if let Some(ct) = &tcfg.crate_type {
                match ct {
                    toml::Value::String(_) => {}
                    toml::Value::Array(arr) if arr.iter().all(|v| v.is_str()) => {}
                    _ => {
                        return Err(format!(
                            "некорректное поле targets.{key}.crate-type: ожидается строка или массив строк"
                        ));
                    }
                }
            }
            if let Some(sub) = &tcfg.fpu_subcrate {
                let clean = validate_safe_path_component("fpu-subcrate", sub)?;
                if matches!(
                    clean.as_str(),
                    "src" | ".cargo" | "include" | "rustmeta" | "target"
                ) {
                    return Err(format!(
                        "некорректный fpu-subcrate «{clean}»: зарезервированное имя каталога сборки"
                    ));
                }
            }
            if let Some(ls) = &tcfg.linker_script
                && !ls.trim().is_empty()
            {
                validate_safe_path_component("linker-script", ls.trim())?;
            }
            for dep_key in tcfg.rust_dependencies.keys() {
                validate_crate_key(dep_key)?;
            }
        }
        if let Some(stdlib) = &self.codegen.cxx_stdlib {
            validate_no_control_chars("codegen.cxx_stdlib", stdlib)?;
        }
        for dep in self.c_deps_parsed() {
            for lib in &dep.link_libs {
                validate_no_control_chars(&format!("c-dependencies.{}.libs", dep.name), lib)?;
            }
            if let Some(pkg) = &dep.pkg_config {
                validate_no_control_chars(&format!("c-dependencies.{}.pkg_config", dep.name), pkg)?;
            }
        }
        for dep in self.cpp_deps_parsed() {
            if let Some(stdlib) = &dep.cxx_stdlib {
                validate_no_control_chars(
                    &format!("cpp-dependencies.{}.cxx_stdlib", dep.name),
                    stdlib,
                )?;
            }
        }
        Ok(())
    }

    pub fn package_name(&self) -> Option<&str> {
        self.package
            .as_ref()
            .and_then(|p| p.name.as_deref())
            .or(self.name.as_deref())
    }

    pub fn package_version(&self) -> &str {
        self.package
            .as_ref()
            .and_then(|p| p.version.as_deref())
            .or(self.version.as_deref())
            .unwrap_or("0.1.0")
    }

    pub fn effective_lang_edition(&self) -> Option<&str> {
        self.package
            .as_ref()
            .and_then(|p| p.lang_edition.as_deref())
            .or(self.lang_edition.as_deref())
    }

    pub fn effective_entry(&self) -> Option<&str> {
        self.package
            .as_ref()
            .and_then(|p| p.entry.as_deref())
            .or(self.entry.as_deref())
    }

    pub fn effective_lib(&self) -> Option<&str> {
        self.package
            .as_ref()
            .and_then(|p| p.lib.as_deref())
            .or(self.lib.as_deref())
    }

    pub fn effective_alloc(&self) -> Option<bool> {
        self.package.as_ref().and_then(|p| p.alloc).or(self.alloc)
    }

    pub fn effective_panic(&self) -> Option<&str> {
        self.package
            .as_ref()
            .and_then(|p| p.panic.as_deref())
            .or(self.panic.as_deref())
    }

    pub fn release_profile(&self) -> Option<ReleaseProfileSpec> {
        let tbl = self.profile.as_ref()?.as_table()?;
        let rel = tbl.get("release")?;
        rel.clone().try_into::<ReleaseProfileSpec>().ok()
    }

    pub fn target_config(&self, name: &str) -> Option<TargetConfig> {
        self.targets
            .get(name)
            .and_then(|v| v.clone().try_into::<TargetConfig>().ok())
    }

    pub fn find_target_config(&self, name_or_triple: &str) -> Option<(String, TargetConfig)> {
        if let Some(cfg) = self.target_config(name_or_triple) {
            return Some((name_or_triple.to_string(), cfg));
        }
        for (k, cfg) in self.all_target_configs() {
            if cfg.triples().contains(&name_or_triple) {
                return Some((k, cfg));
            }
        }
        None
    }

    pub fn all_target_configs(&self) -> BTreeMap<String, TargetConfig> {
        let mut out = BTreeMap::new();
        for (k, v) in &self.targets {
            if let Ok(cfg) = v.clone().try_into::<TargetConfig>() {
                out.insert(k.clone(), cfg);
            }
        }
        out
    }

    pub fn windows_subsystem_policy(&self) -> Option<String> {
        if let Some(sub) = &self.codegen.windows_subsystem {
            return Some(sub.clone());
        }
        for (k, v) in &self.targets {
            if k.contains("windows")
                && let Some(sub) = v
                    .as_table()
                    .and_then(|t| t.get("subsystem"))
                    .and_then(toml::Value::as_str)
            {
                return Some(sub.to_string());
            }
        }
        None
    }

    pub fn compile_profile(&self) -> Result<CompileProfile, String> {
        let raw = self
            .package
            .as_ref()
            .and_then(|p| p.profile.as_deref())
            .or_else(|| self.profile.as_ref().and_then(toml::Value::as_str))
            .unwrap_or("core");
        match raw {
            "core" => Ok(CompileProfile::Core),
            "aoc" => Ok(CompileProfile::Aoc),
            "no_std" | "nostd" => Ok(CompileProfile::NoStd),
            other => Err(format!(
                "неизвестный профиль «{other}» в aoclang.toml (допустимы core, aoc, no_std)"
            )),
        }
    }

    pub fn to_compile_options(&self, manifest_dir: &Path) -> Result<CompileOptions, String> {
        if let Some(ed) = self.effective_lang_edition()
            && ed != "1"
        {
            return Err(format!(
                "неподдерживаемая lang_edition = \"{ed}\" в aoclang.toml (ожидалась \"1\")"
            ));
        }

        let profile = self.compile_profile()?;
        let mut opts = CompileOptions::for_profile(profile);
        opts.crate_kind = match self.codegen.crate_type.as_deref() {
            Some("staticlib") => CrateKind::Staticlib,
            Some("cdylib") => CrateKind::Cdylib,
            Some("rlib") => CrateKind::Rlib,
            Some("bin") => CrateKind::Bin,
            _ => {
                if self.effective_lib().is_some()
                    && self.effective_entry().is_none()
                    && self.bin.is_empty()
                    && profile != CompileProfile::Aoc
                {
                    CrateKind::Rlib
                } else {
                    CrateKind::Bin
                }
            }
        };
        opts.entry_mode = match profile {
            CompileProfile::Aoc => EntryMode::AocBinary,
            CompileProfile::Core | CompileProfile::NoStd => {
                if self.bin.is_empty()
                    && (matches!(
                        opts.crate_kind,
                        CrateKind::Staticlib | CrateKind::Cdylib | CrateKind::Rlib
                    ) || (self.effective_lib().is_some() && self.effective_entry().is_none()))
                {
                    EntryMode::Lib
                } else {
                    EntryMode::Bin
                }
            }
        };
        opts.alloc = self
            .effective_alloc()
            .unwrap_or(!matches!(profile, CompileProfile::NoStd));
        opts.standalone_rt = profile != CompileProfile::Aoc;
        opts.runtime_policy = match self.effective_panic() {
            None => opts.runtime_policy,
            Some("exit101") => RuntimePolicy::Exit101,
            Some("panic" | "unwind") => RuntimePolicy::Panic,
            Some("trap_abort" | "abort") => RuntimePolicy::TrapAbort,
            Some("return_result" | "result") => RuntimePolicy::ReturnResult,
            Some(other) => {
                return Err(format!(
                    "неизвестная политика panic = «{other}» в aoclang.toml"
                ));
            }
        };
        opts.overflow = match self.codegen.overflow.as_deref() {
            None => opts.overflow,
            Some("cargo_default" | "default") => OverflowPolicy::CargoDefault,
            Some("checked") => OverflowPolicy::Checked,
            Some("wrapping") => OverflowPolicy::Wrapping,
            Some("saturating") => OverflowPolicy::Saturating,
            Some(other) => {
                return Err(format!(
                    "неизвестная политика overflow = «{other}» в aoclang.toml"
                ));
            }
        };
        opts.forbid_implicit_panics = self.codegen.forbid_implicit_panics.unwrap_or(false);
        let fpu_mode = self.codegen.fpu.as_deref().map(str::trim);
        opts.fpu_forbid = self
            .codegen
            .fpu_forbid
            .unwrap_or(matches!(fpu_mode, Some("forbid" | "soft" | "disable")));
        opts.fpu_isolated = self
            .codegen
            .fpu_isolated
            .unwrap_or_else(|| fpu_mode == Some("isolated"));
        opts.forbid_recursion = self.codegen.forbid_recursion.unwrap_or(false);
        opts.forbid_unsafe_in_app = self.codegen.forbid_unsafe_in_app.unwrap_or(false);
        if let Some(val) = &self.codegen.max_single_alloc_bytes {
            opts.max_single_alloc_bytes = Some(parse_max_single_alloc_bytes(val)?);
        }
        opts.windows_subsystem = self.windows_subsystem_policy();
        opts.json_i64_string = self.codegen.json_i64.as_deref() == Some("string");
        opts.target = TargetSpec::host();

        let src_dir = manifest_dir.join("src");
        if src_dir.is_dir() {
            opts.import_roots.push(src_dir);
        }
        opts.import_roots.push(manifest_dir.to_path_buf());
        Ok(opts)
    }

    pub fn to_compile_options_for_target(
        &self,
        manifest_dir: &Path,
        target_name: Option<&str>,
    ) -> Result<CompileOptions, String> {
        let mut opts = self.to_compile_options(manifest_dir)?;
        if let Some(target) = target_name {
            self.apply_target_overrides(target, &mut opts);
        }
        Ok(opts)
    }

    pub fn apply_target_overrides(&self, target_name: &str, opts: &mut CompileOptions) {
        let Some((_, tcfg)) = self.find_target_config(target_name) else {
            return;
        };
        if let Some(alloc) = tcfg.alloc {
            opts.alloc = alloc;
        }
        if let Some(p) = tcfg.forbid_implicit_panics {
            opts.forbid_implicit_panics = p;
        }
        if let Some(rec) = tcfg.forbid_recursion {
            opts.forbid_recursion = rec;
        }
        match tcfg.fpu.as_deref().map(str::trim) {
            Some("forbid" | "soft" | "disable") => opts.fpu_forbid = true,
            Some("enabled") => opts.fpu_forbid = false,
            Some("isolated") => opts.fpu_isolated = true,
            _ => {}
        }
        if let Some(iso) = tcfg.fpu_isolated {
            opts.fpu_isolated = iso;
        }
        for f in &tcfg.features {
            if !opts.target.features.contains(f) {
                opts.target.features.push(f.clone());
            }
        }
        if let Some(sub) = &tcfg.subsystem {
            opts.windows_subsystem = Some(sub.clone());
        }
        if opts.profile != CompileProfile::Aoc
            && let Some(ct) = tcfg.crate_types().first().map(String::as_str)
        {
            match ct {
                "staticlib" => {
                    opts.crate_kind = CrateKind::Staticlib;
                    if self.bin.is_empty() {
                        opts.entry_mode = EntryMode::Lib;
                    }
                }
                "cdylib" => {
                    opts.crate_kind = CrateKind::Cdylib;
                    if self.bin.is_empty() {
                        opts.entry_mode = EntryMode::Lib;
                    }
                }
                "rlib" => {
                    opts.crate_kind = CrateKind::Rlib;
                    if self.bin.is_empty() {
                        opts.entry_mode = EntryMode::Lib;
                    }
                }
                "bin" => {
                    opts.crate_kind = CrateKind::Bin;
                    opts.entry_mode = EntryMode::Bin;
                }
                _ => {}
            }
        }
    }

    pub fn entry_file(&self, manifest_dir: &Path) -> Option<PathBuf> {
        if let Some(entry) = self.effective_entry() {
            return Some(manifest_dir.join(entry));
        }
        if let Some(first_bin) = self.bin.first() {
            return Some(manifest_dir.join(&first_bin.path));
        }
        if let Some(lib) = self.effective_lib() {
            return Some(manifest_dir.join(lib));
        }
        let default_main = manifest_dir.join("src").join("main.aoc");
        if default_main.is_file() {
            return Some(default_main);
        }
        let default_lib = manifest_dir.join("src").join("lib.aoc");
        if default_lib.is_file() {
            return Some(default_lib);
        }
        None
    }

    pub fn render_rust_dependencies(&self) -> String {
        self.render_build_rust_dependencies(Path::new(""), None)
    }

    pub fn render_rust_dependencies_for_target(&self, target_key: &str) -> String {
        self.render_build_rust_dependencies(Path::new(""), Some(target_key))
    }

    /// Cargo resolves path dependencies relative to the generated manifest. Rebase paths
    /// declared in aoclang.toml to their original project directory.
    pub(crate) fn render_build_rust_dependencies(
        &self,
        project_root: &Path,
        target_key: Option<&str>,
    ) -> String {
        let mut deps = self.rust_dependencies.clone();
        if let Some(config) = target_key.and_then(|key| self.target_config(key)) {
            deps.extend(config.rust_dependencies);
        }
        let mut out = String::new();
        for (name, mut val) in deps {
            if let Some(path) = val.get_mut("path")
                && let Some(relative) = path.as_str()
                && Path::new(relative).is_relative()
            {
                *path =
                    toml::Value::String(project_root.join(relative).to_string_lossy().into_owned());
            }
            out.push_str(&format!("{} = {val}\n", crate::format_toml_key(&name)));
        }
        out
    }

    pub fn crt_policy(&self) -> Option<&str> {
        self.codegen.crt.as_deref()
    }

    pub fn rust_dep_local_path(&self, crate_name: &str, manifest_dir: &Path) -> Option<PathBuf> {
        let val = self.rust_dependencies.get(crate_name)?;
        let tbl = val.as_table()?;
        let p = tbl.get("path")?.as_str()?;
        let path = PathBuf::from(p);
        Some(if path.is_absolute() {
            path
        } else {
            manifest_dir.join(path)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CDepSpec {
    pub name: String,
    pub headers: Vec<String>,
    pub sources: Vec<String>,
    pub include_dirs: Vec<String>,
    pub link_libs: Vec<String>,
    pub pkg_config: Option<String>,
    pub cmake_dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CppDepSpec {
    pub name: String,
    pub bridge: String,
    pub headers: Vec<String>,
    pub sources: Vec<String>,
    pub include_dirs: Vec<String>,
    pub cxx_stdlib: Option<String>,
    pub exceptions: bool,
}

impl AocManifest {
    pub fn c_deps_parsed(&self) -> Vec<CDepSpec> {
        self.c_dependencies
            .iter()
            .map(|(name, val)| {
                let tbl = val.as_table();
                let str_vec = |k: &str| -> Vec<String> {
                    tbl.and_then(|t| t.get(k))
                        .and_then(toml::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(toml::Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let mut headers = str_vec("headers");
                if let Some(h) = tbl
                    .and_then(|t| t.get("header"))
                    .and_then(toml::Value::as_str)
                {
                    headers.push(h.to_string());
                }
                let mut sources = str_vec("sources");
                if let Some(s) = tbl
                    .and_then(|t| t.get("source"))
                    .and_then(toml::Value::as_str)
                {
                    sources.push(s.to_string());
                }
                let mut link_libs = str_vec("libs");
                if let Some(l) = tbl
                    .and_then(|t| t.get("link"))
                    .and_then(toml::Value::as_str)
                {
                    link_libs.push(l.to_string());
                }
                CDepSpec {
                    name: name.clone(),
                    headers,
                    sources,
                    include_dirs: str_vec("include_dirs"),
                    link_libs,
                    pkg_config: tbl
                        .and_then(|t| t.get("pkg_config").or_else(|| t.get("pkg-config")))
                        .and_then(toml::Value::as_str)
                        .map(str::to_string),
                    cmake_dir: tbl
                        .and_then(|t| t.get("cmake"))
                        .and_then(toml::Value::as_str)
                        .map(str::to_string),
                }
            })
            .collect()
    }

    pub fn cpp_deps_parsed(&self) -> Vec<CppDepSpec> {
        self.cpp_dependencies
            .iter()
            .map(|(name, val)| {
                let tbl = val.as_table();
                let str_vec = |k: &str| -> Vec<String> {
                    tbl.and_then(|t| t.get(k))
                        .and_then(toml::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(toml::Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let mut headers = str_vec("headers");
                if let Some(h) = tbl
                    .and_then(|t| t.get("header"))
                    .and_then(toml::Value::as_str)
                {
                    headers.push(h.to_string());
                }
                let mut sources = str_vec("sources");
                if let Some(s) = tbl
                    .and_then(|t| t.get("source"))
                    .and_then(toml::Value::as_str)
                {
                    sources.push(s.to_string());
                }
                CppDepSpec {
                    name: name.clone(),
                    bridge: tbl
                        .and_then(|t| t.get("bridge"))
                        .and_then(toml::Value::as_str)
                        .unwrap_or("cxx")
                        .to_string(),
                    headers,
                    sources,
                    include_dirs: str_vec("include_dirs"),
                    cxx_stdlib: tbl
                        .and_then(|t| t.get("cxx_stdlib"))
                        .and_then(toml::Value::as_str)
                        .map(str::to_string)
                        .or_else(|| self.codegen.cxx_stdlib.clone()),
                    exceptions: tbl
                        .and_then(|t| t.get("exceptions"))
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(true),
                }
            })
            .collect()
    }
}

pub fn load_manifest(path: &Path) -> Result<AocManifest, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("не удалось прочитать {}: {err}", path.display()))?;
    let mf = toml::from_str::<AocManifest>(&raw)
        .map_err(|err| format!("ошибка разбора {}: {err}", path.display()))?;
    mf.validate()
        .map_err(|err| format!("ошибка валидации {}: {err}", path.display()))?;
    Ok(mf)
}

pub fn find_manifest(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    loop {
        let cand = cur.join("aoclang.toml");
        if cand.is_file() {
            return Some(cand);
        }
        if !cur.pop() {
            return None;
        }
    }
}

pub fn default_manifest_toml(name: &str, profile: &str) -> String {
    let (alloc, panic_val, entry) = match profile {
        "no_std" => (false, "trap_abort", "src/main.aoc"),
        "aoc" => (true, "exit101", "src/main.aoc"),
        _ => (true, "panic", "src/main.aoc"),
    };
    format!(
        "lang_edition = \"1\"\n\
         profile = \"{}\"\n\
         entry = \"{}\"\n\
         alloc = {alloc}\n\
         panic = \"{}\"\n\n\
         [package]\n\
         name = \"{}\"\n\
         version = \"0.1.0\"\n",
        crate::escape_toml_string(profile),
        crate::escape_toml_string(entry),
        crate::escape_toml_string(panic_val),
        crate::escape_toml_string(name),
    )
}

pub fn default_entry_source(profile: &str) -> &'static str {
    match profile {
        "aoc" => "part1:\n    print(1)\n\npart2:\n    print(2)\n",
        "no_std" => {
            "const ANSWER: int = 42\n\nfn main():\n    pass\n\ntest \"smoke\":\n    assert ANSWER == 42\n"
        }
        _ => {
            "fn main():\n    print(\"hello from aoclang core\")\n\ntest \"smoke\":\n    assert 1 + 1 == 2\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staticlib_with_entry_uses_lib_entry_mode_and_applies_named_target_overrides() {
        let toml_src = "\
lang_edition = \"1\"
profile = \"core\"
entry = \"src/lib.aoc\"

[package]
name = \"my_ffi_lib\"
version = \"0.1.0\"

[codegen]
crate_type = \"staticlib\"

[targets.emb]
triple = \"thumbv7em-none-eabihf\"
alloc = false
forbid_implicit_panics = true
forbid_recursion = true
fpu = \"forbid\"
fpu_isolated = false
features = [\"cortex-m\"]
subsystem = \"windows\"
";
        let mf: AocManifest = toml::from_str(toml_src).unwrap();
        let dir = Path::new("/tmp/nonexistent_manifest_dir");
        let base = mf.to_compile_options(dir).unwrap();
        assert_eq!(base.entry_mode, EntryMode::Lib);
        assert_eq!(base.crate_kind, CrateKind::Staticlib);

        let by_name = mf.to_compile_options_for_target(dir, Some("emb")).unwrap();
        assert!(!by_name.alloc);
        assert!(by_name.forbid_implicit_panics);
        assert!(by_name.forbid_recursion);
        assert!(by_name.fpu_forbid);
        assert!(!by_name.fpu_isolated);
        assert!(by_name.target.features.contains(&"cortex-m".to_string()));
        assert_eq!(by_name.windows_subsystem.as_deref(), Some("windows"));

        let mut by_triple = mf.to_compile_options(dir).unwrap();
        mf.apply_target_overrides("thumbv7em-none-eabihf", &mut by_triple);
        assert!(!by_triple.alloc);
        assert!(by_triple.forbid_implicit_panics);
        assert!(by_triple.forbid_recursion);
        assert!(by_triple.fpu_forbid);
        assert!(by_triple.target.features.contains(&"cortex-m".to_string()));
        assert_eq!(by_triple.windows_subsystem.as_deref(), Some("windows"));
    }
}
