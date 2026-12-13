//! Синтез `.aocbuild/build.rs`, `[build-dependencies]` и `.aocbuild/.cargo/config.toml`
//! для C/C++ FFI (`[c-dependencies]`, `[cpp-dependencies]`), `crt`, `CXXSTDLIB`,
//! Cranelift (dev-fallback на LLVM), `lld`/`mold` и `sccache`.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use aoclang_core::CompileProfile;

use crate::manifest::{AocManifest, CDepSpec, CppDepSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkerKind {
    Mold,
    Lld,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CargoConfigInputs {
    pub profile: CompileProfile,
    pub is_release: bool,
    pub target_arch: String,
    pub backend: Option<String>,
    pub crt: Option<String>,
    pub use_sccache: bool,
    pub linker: Option<LinkerKind>,
}

impl CargoConfigInputs {
    pub fn from_manifest(
        manifest: Option<&AocManifest>,
        profile: CompileProfile,
        is_release: bool,
        target_arch: &str,
    ) -> Self {
        let (use_sccache, linker) = detect_host_toolchain();
        Self {
            profile,
            is_release,
            target_arch: target_arch.to_string(),
            backend: manifest.and_then(|m| m.codegen.backend.clone()),
            crt: manifest.and_then(|m| m.crt_policy().map(str::to_string)),
            use_sccache,
            linker,
        }
    }
}

/// Проверяет наличие `sccache`, `mold` и `lld` в `PATH`.
pub fn detect_host_toolchain() -> (bool, Option<LinkerKind>) {
    let use_sccache = find_on_path("sccache").is_some();
    let linker = if cfg!(target_os = "linux") {
        if find_on_path("mold").is_some() {
            Some(LinkerKind::Mold)
        } else if find_on_path("ld.lld").is_some() || find_on_path("lld").is_some() {
            Some(LinkerKind::Lld)
        } else {
            None
        }
    } else {
        None
    };
    (use_sccache, linker)
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    let exe = format!("{bin}{}", env::consts::EXE_SUFFIX);
    for dir in env::split_paths(&path_var) {
        let cand = dir.join(&exe);
        if cand.is_file() {
            return Some(cand);
        }
        if !env::consts::EXE_SUFFIX.is_empty() {
            let plain = dir.join(bin);
            if plain.is_file() {
                return Some(plain);
            }
        }
    }
    None
}

fn resolve_project_path(project_root: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        project_root.join(p)
    }
}

/// Возвращает дополнительные секции `[build-dependencies]` и (для `cxx`/`autocxx`) `[dependencies]`,
/// либо пустые строки для обычных AoC/non-FFI сборок.
pub fn render_ffi_cargo_sections(
    manifest: Option<&AocManifest>,
    profile: CompileProfile,
) -> (String, String) {
    let Some(mf) = manifest else {
        return (String::new(), String::new());
    };
    let c_deps = mf.c_deps_parsed();
    let cpp_deps = mf.cpp_deps_parsed();
    if c_deps.is_empty() && cpp_deps.is_empty() {
        return (String::new(), String::new());
    }

    let mut deps = String::new();
    let mut build_deps = String::new();

    let need_bindgen = c_deps.iter().any(|d| !d.headers.is_empty());
    let need_cc_c = c_deps.iter().any(|d| !d.sources.is_empty());
    let need_pkg_config = c_deps.iter().any(|d| d.pkg_config.is_some());
    let need_cmake = c_deps.iter().any(|d| d.cmake_dir.is_some());

    let mut need_cxx = false;
    let mut need_autocxx = false;
    let mut need_cc_cpp = false;
    for d in &cpp_deps {
        if profile == CompileProfile::NoStd || matches!(d.bridge.as_str(), "manual" | "extern_c") {
            if !d.sources.is_empty() {
                need_cc_cpp = true;
            }
        } else if d.bridge == "autocxx" {
            need_autocxx = true;
        } else {
            need_cxx = true;
        }
    }

    if need_cxx && !mf.rust_dependencies.contains_key("cxx") {
        deps.push_str("cxx = \"1.0\"\n");
    }
    if need_autocxx && !mf.rust_dependencies.contains_key("autocxx") {
        deps.push_str("autocxx = \"0.27\"\n");
    }

    if need_bindgen {
        build_deps.push_str("bindgen = \"0.72\"\n");
    }
    if need_cc_c || need_cc_cpp {
        build_deps.push_str("cc = \"1.2\"\n");
    }
    if need_pkg_config {
        build_deps.push_str("pkg-config = \"0.3\"\n");
    }
    if need_cmake {
        build_deps.push_str("cmake = \"0.1\"\n");
    }
    if need_cxx {
        build_deps.push_str("cxx-build = \"1.0\"\n");
    }
    if need_autocxx {
        build_deps.push_str("autocxx-build = \"0.27\"\n");
    }

    let build_section = if build_deps.is_empty() {
        String::new()
    } else {
        format!("\n[build-dependencies]\n{build_deps}")
    };

    (deps, build_section)
}

/// Синтезирует `.aocbuild/build.rs`: `cargo:rerun-if-changed`, `cc::Build`, `bindgen::Builder`,
/// `pkg_config`, `cmake` и `cxx_build`/`autocxx`/`extern "C"` C++ shims.
pub fn render_build_rs(
    manifest_path: Option<&Path>,
    manifest: Option<&AocManifest>,
    profile: CompileProfile,
    project_root: &Path,
    entry_file: &Path,
    tracked_files: &[PathBuf],
) -> String {
    try_render_build_rs(
        manifest_path,
        manifest,
        profile,
        project_root,
        entry_file,
        tracked_files,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Как `render_build_rs`, но возвращает ошибку при наличии управляющих символов или пустых
/// значений в `libs`, `cxx_stdlib` или `pkg_config`.
pub fn try_render_build_rs(
    manifest_path: Option<&Path>,
    manifest: Option<&AocManifest>,
    profile: CompileProfile,
    project_root: &Path,
    entry_file: &Path,
    tracked_files: &[PathBuf],
) -> Result<String, String> {
    let mut out = String::from("// AUTO-GENERATED BY aoclangc — DO NOT EDIT\n\nfn main() {\n");
    let mut emitted = HashSet::new();
    let mut push_watch = |p: &Path, out: &mut String| {
        let canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if emitted.insert(canon.clone()) {
            out.push_str(&format!(
                "    println!(\"cargo:rerun-if-changed={{}}\", {:?});\n",
                canon.to_string_lossy()
            ));
        }
    };

    if let Some(mp) = manifest_path {
        push_watch(mp, &mut out);
    }
    push_watch(entry_file, &mut out);
    for tracked in tracked_files {
        push_watch(tracked, &mut out);
    }

    let Some(mf) = manifest else {
        out.push_str("}\n");
        return Ok(out);
    };

    let c_deps: Vec<CDepSpec> = mf.c_deps_parsed();
    let cpp_deps: Vec<CppDepSpec> = mf.cpp_deps_parsed();
    if let Some(stdlib) = mf.codegen.cxx_stdlib.as_deref() {
        crate::manifest::validate_no_control_chars("codegen.cxx_stdlib", stdlib)?;
    }
    for dep in &c_deps {
        for lib in &dep.link_libs {
            crate::manifest::validate_no_control_chars(
                &format!("c-dependencies.{}.libs", dep.name),
                lib,
            )?;
        }
        if let Some(pkg) = dep.pkg_config.as_deref() {
            crate::manifest::validate_no_control_chars(
                &format!("c-dependencies.{}.pkg_config", dep.name),
                pkg,
            )?;
        }
    }
    for dep in &cpp_deps {
        if let Some(stdlib) = dep.cxx_stdlib.as_deref() {
            crate::manifest::validate_no_control_chars(
                &format!("cpp-dependencies.{}.cxx_stdlib", dep.name),
                stdlib,
            )?;
        }
    }

    if c_deps.is_empty() && cpp_deps.is_empty() {
        out.push_str("}\n");
        return Ok(out);
    }

    let global_crt_default = match mf.codegen.crt.as_deref() {
        Some("static") => "Some(true)",
        Some("dynamic") => "Some(false)",
        _ => "None",
    };
    let mut target_crt_arms = String::new();
    for (key, cfg) in mf.all_target_configs() {
        if let Some(crt_val) = cfg.crt.as_deref() {
            let static_flag = match crt_val {
                "static" => Some(true),
                "dynamic" => Some(false),
                _ => None,
            };
            if let Some(flag) = static_flag {
                let mut triples = cfg.triples();
                if triples.is_empty() && key.matches('-').count() >= 2 {
                    triples.push(&key);
                }
                for triple in triples {
                    target_crt_arms.push_str(&format!("        {:?} => Some({flag}),\n", triple));
                }
            }
        }
    }
    out.push_str(&format!(
        "    let target_triple = std::env::var(\"TARGET\").unwrap_or_default();\n\
         \x20   let explicit_target_crt: Option<bool> = match target_triple.as_str() {{\n\
         {target_crt_arms}\
         \x20       _ => None,\n\
         \x20   }};\n\
         \x20   let feature_crt_static = std::env::var(\"CARGO_CFG_TARGET_FEATURE\")\n\
         \x20       .map(|f| f.split(',').any(|feat| feat == \"crt-static\"))\n\
         \x20       .unwrap_or(false);\n\
         \x20   let crt_static_opt: Option<bool> = explicit_target_crt.or_else(|| {{\n\
         \x20       if feature_crt_static {{ Some(true) }} else {{ {global_crt_default} }}\n\
         \x20   }});\n"
    ));

    // Отслеживание всех заголовков, исходников и CMakeLists для FFI.
    for dep in &c_deps {
        for h in &dep.headers {
            push_watch(&resolve_project_path(project_root, h), &mut out);
        }
        for s in &dep.sources {
            push_watch(&resolve_project_path(project_root, s), &mut out);
        }
        if let Some(cmake_dir) = &dep.cmake_dir {
            push_watch(
                &resolve_project_path(project_root, cmake_dir).join("CMakeLists.txt"),
                &mut out,
            );
        }
    }
    for dep in &cpp_deps {
        for h in &dep.headers {
            push_watch(&resolve_project_path(project_root, h), &mut out);
        }
        for s in &dep.sources {
            push_watch(&resolve_project_path(project_root, s), &mut out);
        }
    }

    // [c-dependencies]
    let mut all_c_headers: Vec<PathBuf> = Vec::new();
    let mut all_c_includes: Vec<PathBuf> = Vec::new();
    for dep in &c_deps {
        if let Some(cmake_dir) = &dep.cmake_dir {
            let abs = resolve_project_path(project_root, cmake_dir);
            out.push_str(&format!(
                "    let cmake_dst_{} = cmake::Config::new({:?}).build();\n",
                sanitize_ident(&dep.name),
                abs.to_string_lossy()
            ));
            out.push_str(&format!(
                "    println!(\"cargo:rustc-link-search=native={{}}/lib\", cmake_dst_{}.display());\n",
                sanitize_ident(&dep.name)
            ));
        }
        if let Some(pkg) = &dep.pkg_config {
            out.push_str(&format!(
                "    pkg_config::Config::new().probe({:?}).expect(\"pkg-config probe failed\");\n",
                pkg
            ));
        }
        if !dep.sources.is_empty() {
            out.push_str("    {\n");
            out.push_str("        let mut cc_build = cc::Build::new();\n");
            for s in &dep.sources {
                let abs = resolve_project_path(project_root, s);
                out.push_str(&format!(
                    "        cc_build.file({:?});\n",
                    abs.to_string_lossy()
                ));
            }
            for inc in &dep.include_dirs {
                let abs = resolve_project_path(project_root, inc);
                out.push_str(&format!(
                    "        cc_build.include({:?});\n",
                    abs.to_string_lossy()
                ));
                if !all_c_includes.contains(&abs) {
                    all_c_includes.push(abs);
                }
            }
            out.push_str(
                "        if let Some(static_crt) = crt_static_opt {\n\
                 \x20           if static_crt {\n\
                 \x20               cc_build.static_crt(true);\n\
                 \x20           } else {\n\
                 \x20               cc_build.static_crt(false);\n\
                 \x20           }\n\
                 \x20       }\n",
            );
            out.push_str(&format!("        cc_build.compile({:?});\n", dep.name));
            out.push_str("    }\n");
        } else {
            for inc in &dep.include_dirs {
                let abs = resolve_project_path(project_root, inc);
                if !all_c_includes.contains(&abs) {
                    all_c_includes.push(abs);
                }
            }
        }
        for lib in &dep.link_libs {
            out.push_str(&format!(
                "    println!(\"cargo:rustc-link-lib={{}}\", {:?});\n",
                lib
            ));
        }
        for h in &dep.headers {
            let abs = resolve_project_path(project_root, h);
            if let Some(parent) = abs.parent()
                && !all_c_includes.contains(&parent.to_path_buf())
            {
                all_c_includes.push(parent.to_path_buf());
            }
            all_c_headers.push(abs);
        }
    }

    if !all_c_headers.is_empty() {
        out.push_str("    {\n");
        out.push_str(
            "        let out_dir = std::path::PathBuf::from(std::env::var(\"OUT_DIR\").expect(\"OUT_DIR\"));\n",
        );
        out.push_str("        let mut builder = bindgen::Builder::default()\n");
        out.push_str("            .use_core()\n");
        out.push_str("            .ctypes_prefix(\"core::ffi\")\n");
        out.push_str("            .layout_tests(false);\n");
        for h in &all_c_headers {
            out.push_str(&format!(
                "        builder = builder.header({:?});\n",
                h.to_string_lossy()
            ));
        }
        for inc in &all_c_includes {
            out.push_str(&format!(
                "        builder = builder.clang_arg(format!(\"-I{{}}\", {:?}));\n",
                inc.to_string_lossy()
            ));
        }
        out.push_str(
            "        let bindings = builder.generate().expect(\"bindgen failed to generate C bindings\");\n",
        );
        out.push_str(
            "        bindings.write_to_file(out_dir.join(\"bindings.rs\")).expect(\"failed to write bindings.rs\");\n",
        );
        out.push_str("    }\n");
    }

    // [cpp-dependencies]
    if !cpp_deps.is_empty() {
        out.push_str("    println!(\"cargo:rerun-if-env-changed=CXXSTDLIB\");\n");
    }
    for dep in &cpp_deps {
        let stdlib = dep
            .cxx_stdlib
            .as_deref()
            .or(mf.codegen.cxx_stdlib.as_deref());
        let is_manual = profile == CompileProfile::NoStd
            || matches!(dep.bridge.as_str(), "manual" | "extern_c");
        out.push_str("    {\n");
        if is_manual {
            // Ручной extern "C" shim для no_std или bridge = "manual"
            if !dep.sources.is_empty() {
                out.push_str("        let mut cpp_build = cc::Build::new();\n");
                out.push_str("        cpp_build.cpp(true);\n");
                for s in &dep.sources {
                    let abs = resolve_project_path(project_root, s);
                    out.push_str(&format!(
                        "        cpp_build.file({:?});\n",
                        abs.to_string_lossy()
                    ));
                }
                for inc in &dep.include_dirs {
                    let abs = resolve_project_path(project_root, inc);
                    out.push_str(&format!(
                        "        cpp_build.include({:?});\n",
                        abs.to_string_lossy()
                    ));
                }
                if !dep.exceptions {
                    out.push_str("        cpp_build.flag_if_supported(\"-fno-exceptions\");\n");
                }
                if let Some(lib) = stdlib {
                    out.push_str(&format!("        cpp_build.cpp_set_stdlib({:?});\n", lib));
                }
                out.push_str(
                    "        if let Some(static_crt) = crt_static_opt {\n\
                     \x20           if static_crt {\n\
                     \x20               cpp_build.static_crt(true);\n\
                     \x20           } else {\n\
                     \x20               cpp_build.static_crt(false);\n\
                     \x20           }\n\
                     \x20       }\n",
                );
                out.push_str(&format!("        cpp_build.compile({:?});\n", dep.name));
            }
            if let Some(lib) = stdlib {
                out.push_str(&format!(
                    "        println!(\"cargo:rustc-link-lib={{}}\", {:?});\n",
                    lib
                ));
            }
        } else if dep.bridge == "autocxx" {
            let inc_list: Vec<String> = dep
                .include_dirs
                .iter()
                .map(|inc| {
                    format!(
                        "{:?}",
                        resolve_project_path(project_root, inc).to_string_lossy()
                    )
                })
                .collect();
            out.push_str(&format!(
                "        let mut cpp_build = autocxx_build::Builder::new(\"src/lib.rs\", &[{}]).expect_build();\n",
                inc_list.join(", ")
            ));
            out.push_str("        cpp_build.std(\"c++17\");\n");
            for s in &dep.sources {
                let abs = resolve_project_path(project_root, s);
                out.push_str(&format!(
                    "        cpp_build.file({:?});\n",
                    abs.to_string_lossy()
                ));
            }
            if !dep.exceptions {
                out.push_str("        cpp_build.flag_if_supported(\"-fno-exceptions\");\n");
            }
            if let Some(lib) = stdlib {
                out.push_str(&format!("        cpp_build.cpp_set_stdlib({:?});\n", lib));
            }
            out.push_str(
                "        if let Some(static_crt) = crt_static_opt {\n\
                 \x20           if static_crt {\n\
                 \x20               cpp_build.static_crt(true);\n\
                 \x20           } else {\n\
                 \x20               cpp_build.static_crt(false);\n\
                 \x20           }\n\
                 \x20       }\n",
            );
            out.push_str(&format!("        cpp_build.compile({:?});\n", dep.name));
        } else {
            // cxx_build::bridge по умолчанию
            let bridge_rs = resolve_project_path(project_root, "src/cxx_bridge.rs");
            out.push_str(&format!(
                "        let mut cpp_build = cxx_build::bridge({:?});\n",
                bridge_rs.to_string_lossy()
            ));
            out.push_str("        cpp_build.std(\"c++17\");\n");
            for s in &dep.sources {
                let abs = resolve_project_path(project_root, s);
                out.push_str(&format!(
                    "        cpp_build.file({:?});\n",
                    abs.to_string_lossy()
                ));
            }
            for inc in &dep.include_dirs {
                let abs = resolve_project_path(project_root, inc);
                out.push_str(&format!(
                    "        cpp_build.include({:?});\n",
                    abs.to_string_lossy()
                ));
            }
            if !dep.exceptions {
                out.push_str("        cpp_build.flag_if_supported(\"-fno-exceptions\");\n");
            }
            if let Some(lib) = stdlib {
                out.push_str(&format!("        cpp_build.cpp_set_stdlib({:?});\n", lib));
                out.push_str(&format!(
                    "        println!(\"cargo:rustc-link-lib={{}}\", {:?});\n",
                    lib
                ));
            } else {
                out.push_str(
                    "        if let Ok(cxx_stdlib) = std::env::var(\"CXXSTDLIB\") && !cxx_stdlib.is_empty() {\n",
                );
                out.push_str("            cpp_build.cpp_set_stdlib(&cxx_stdlib);\n");
                out.push_str("        }\n");
            }
            out.push_str(
                "        if let Some(static_crt) = crt_static_opt {\n\
                 \x20           if static_crt {\n\
                 \x20               cpp_build.static_crt(true);\n\
                 \x20           } else {\n\
                 \x20               cpp_build.static_crt(false);\n\
                 \x20           }\n\
                 \x20       }\n",
            );
            out.push_str(&format!("        cpp_build.compile({:?});\n", dep.name));
        }
        out.push_str("    }\n");
    }

    out.push_str("}\n");
    Ok(out)
}

/// Синтезирует содержимое `.aocbuild/.cargo/config.toml` при необходимости (`cranelift`,
/// `lld`/`mold`, `sccache`, `crt = "static" | "dynamic"`).
/// Возвращает `None`, если специальных настроек нет (чтобы не замедлять обычные сборки).
pub fn render_cargo_config(inputs: &CargoConfigInputs) -> Option<String> {
    let mut build_lines: Vec<String> = Vec::new();
    let mut rustflags: Vec<String> = Vec::new();
    let mut extra_sections: Vec<String> = Vec::new();

    if inputs.use_sccache {
        build_lines.push("rustc-wrapper = \"sccache\"".to_string());
    }

    if let Some(linker) = inputs.linker {
        let flag = match linker {
            LinkerKind::Mold => "link-arg=-fuse-ld=mold",
            LinkerKind::Lld => "link-arg=-fuse-ld=lld",
        };
        let host = crate::format_toml_key(crate::host_triple());
        extra_sections.push(format!("[target.{host}]\nrustflags = [\"-C\", \"{flag}\"]"));
    }

    match inputs.crt.as_deref() {
        Some("static") => {
            rustflags.push("\"-C\"".to_string());
            rustflags.push("\"target-feature=+crt-static\"".to_string());
        }
        Some("dynamic") => {
            rustflags.push("\"-C\"".to_string());
            rustflags.push("\"target-feature=-crt-static\"".to_string());
        }
        _ => {}
    }

    if inputs.backend.as_deref() == Some("cranelift") {
        let allow_cranelift = !inputs.is_release
            && !inputs.target_arch.starts_with("wasm32")
            && inputs.profile != CompileProfile::NoStd;
        if allow_cranelift {
            extra_sections.push(
                "[unstable]\ncodegen-backend = true\n\n[profile.dev]\ncodegen-backend = \"cranelift\""
                    .to_string(),
            );
        } else {
            extra_sections.push("# codegen backend fallback: LLVM".to_string());
        }
    }

    if !rustflags.is_empty() {
        build_lines.push(format!("rustflags = [{}]", rustflags.join(", ")));
    }

    let mut out = String::new();
    if !build_lines.is_empty() {
        out.push_str("[build]\n");
        for line in build_lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    for sec in extra_sections {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&sec);
        out.push('\n');
    }

    if out.trim().is_empty() {
        None
    } else {
        Some(format!("# AUTO-GENERATED BY aoclangc — DO NOT EDIT\n{out}"))
    }
}

fn sanitize_ident(name: &str) -> String {
    crate::sanitize_c_rust_ident(name, "dep")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_ffi_manifest_produces_zero_extra_build_deps() {
        let mf: AocManifest = toml::from_str("profile = \"aoc\"\n").unwrap();
        let (deps, bdeps) = render_ffi_cargo_sections(Some(&mf), CompileProfile::Aoc);
        assert!(deps.is_empty());
        assert!(bdeps.is_empty());
    }

    #[test]
    fn cranelift_applies_only_in_dev_core_and_falls_back_to_llvm_otherwise() {
        let dev_core = CargoConfigInputs {
            profile: CompileProfile::Core,
            is_release: false,
            target_arch: "aarch64".to_string(),
            backend: Some("cranelift".to_string()),
            crt: Some("static".to_string()),
            use_sccache: true,
            linker: Some(LinkerKind::Lld),
        };
        let cfg_dev = render_cargo_config(&dev_core).expect("dev config");
        assert!(
            cfg_dev.contains("codegen-backend = \"cranelift\""),
            "{cfg_dev}"
        );
        assert!(cfg_dev.contains("rustc-wrapper = \"sccache\""), "{cfg_dev}");
        assert!(cfg_dev.contains("-fuse-ld=lld"), "{cfg_dev}");
        assert!(cfg_dev.contains("+crt-static"), "{cfg_dev}");

        for (name, mut case) in [
            ("release", dev_core.clone()),
            ("wasm32", dev_core.clone()),
            ("no_std", dev_core.clone()),
        ] {
            match name {
                "release" => case.is_release = true,
                "wasm32" => case.target_arch = "wasm32".to_string(),
                "no_std" => case.profile = CompileProfile::NoStd,
                _ => {}
            }
            let txt = render_cargo_config(&case).expect("fallback config");
            assert!(
                !txt.contains("cranelift"),
                "{name} must fall back to LLVM: {txt}"
            );
            assert!(txt.contains("LLVM"), "{name} fallback note: {txt}");
        }
    }
}
