//! Разрешение метаданных внешних Rust-крейтов (`import rust::...` и `[rust-dependencies]`)
//! через `aoclang-rustmeta` с кэшированием в `<build_dir>/rustmeta/`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use aoclang_core::ast::ImportRoot;
use aoclang_core::meta::{ExternCrateMeta, ExternFnMeta, ExternStructMeta};
use aoclang_core::{CompileOptions, lexer, module_graph, parser};
use aoclang_rustmeta::{
    RustCrateMeta, builtin_std_meta, cargo_check_json_manifest_paths, extract_with_cache,
    find_cached_crate_root,
};

use crate::manifest::AocManifest;

/// Нормализует имя Rust-крейта (`serde-json` -> `serde_json`).
pub fn normalize_crate_name(name: &str) -> String {
    name.trim().replace('-', "_")
}

/// Собирает список имён Rust-крейтов из entry `.aoc` (включая транзитивные локальные импорты
/// после отсечения `when target(...)`) и секции `[rust-dependencies]` манифеста `aoclang.toml`.
pub fn collect_rust_crate_names(
    source: &str,
    opts: &CompileOptions,
    entry_file: Option<&Path>,
    manifest: Option<&AocManifest>,
) -> Vec<String> {
    let mut names = BTreeSet::new();

    if let Some(mf) = manifest {
        for dep in mf.rust_dependencies.keys() {
            let norm = normalize_crate_name(dep);
            if !norm.is_empty() {
                names.insert(norm);
            }
        }
    }

    let mut parsed_ok = false;
    if let Ok(tokens) = lexer::lex_with_profile(source, opts.profile)
        && let Ok(mut program) = parser::parse_with_profile(&tokens, opts.profile)
    {
        parsed_ok = true;
        if let Ok(graph) =
            module_graph::load_module_graph_with_options(&mut program, opts, entry_file)
        {
            for decl in &program.imports {
                if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(crate_seg) = decl.sub_path.first()
                {
                    let norm = normalize_crate_name(crate_seg);
                    if !norm.is_empty() {
                        names.insert(norm);
                    }
                }
            }
            for loaded in &graph.modules {
                for decl in &loaded.program.imports {
                    if let ImportRoot::Package(pkg) = &decl.root
                        && pkg == "rust"
                        && let Some(crate_seg) = decl.sub_path.first()
                    {
                        let norm = normalize_crate_name(crate_seg);
                        if !norm.is_empty() {
                            names.insert(norm);
                        }
                    }
                }
            }
        } else {
            for decl in &program.imports {
                if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(crate_seg) = decl.sub_path.first()
                {
                    let norm = normalize_crate_name(crate_seg);
                    if !norm.is_empty() {
                        names.insert(norm);
                    }
                }
            }
        }
    }

    if !parsed_ok {
        scan_rust_imports_fallback(source, &mut names);
    }

    names.into_iter().collect()
}

fn scan_rust_imports_fallback(source: &str, out: &mut BTreeSet<String>) {
    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        let rest = trimmed
            .strip_prefix("pub import ")
            .or_else(|| trimmed.strip_prefix("import "));
        let Some(after) = rest else {
            continue;
        };
        let after = after.trim_start();
        if let Some(rust_tail) = after.strip_prefix("rust::") {
            let crate_name: String = rust_tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let norm = normalize_crate_name(&crate_name);
            if !norm.is_empty() {
                out.insert(norm);
            }
        }
    }
}

/// Преобразует `RustCrateMeta` (из `aoclang-rustmeta`) в `ExternCrateMeta` для `aoclang-core`.
pub fn to_extern_crate_meta(rm: &RustCrateMeta) -> ExternCrateMeta {
    let mut fns = Vec::new();
    let mut fn_by_path: HashMap<String, ExternFnMeta> = HashMap::new();

    let mut push_fn =
        |path: String, params: Vec<String>, ret: String, is_unsafe: bool, is_async: bool| {
            let entry = ExternFnMeta {
                path: path.clone(),
                params,
                ret,
                is_unsafe,
                is_async,
            };
            fn_by_path.insert(path, entry.clone());
            fns.push(entry);
        };

    for f in &rm.fns {
        let params = f.params.iter().map(|p| p.ty.clone()).collect();
        push_fn(
            f.path.clone(),
            params,
            f.ret.clone(),
            f.is_unsafe,
            f.is_async,
        );
    }
    for s in &rm.structs {
        for m in &s.methods {
            let params = m.params.iter().map(|p| p.ty.clone()).collect();
            push_fn(
                m.path.clone(),
                params,
                m.ret.clone(),
                m.is_unsafe,
                m.is_async,
            );
        }
    }
    for e in &rm.enums {
        for m in &e.methods {
            let params = m.params.iter().map(|p| p.ty.clone()).collect();
            push_fn(
                m.path.clone(),
                params,
                m.ret.clone(),
                m.is_unsafe,
                m.is_async,
            );
        }
    }

    let mut structs = Vec::new();
    let mut struct_by_path: HashMap<String, ExternStructMeta> = HashMap::new();
    for s in &rm.structs {
        let entry = ExternStructMeta {
            path: s.path.clone(),
            is_copy: s.is_copy,
            is_send_sync: s.is_send_sync,
            fields: s
                .fields
                .iter()
                .map(|f| (f.name.clone(), f.ty.clone()))
                .collect(),
        };
        struct_by_path.insert(s.path.clone(), entry.clone());
        structs.push(entry);
    }

    // Распространяем реэкспорты (`pub use ser::to_string;` -> `serde_json::to_string`).
    for (alias_path, target_path) in &rm.reexports {
        if let Some(orig) = fn_by_path.get(target_path).cloned() {
            let mut aliased = orig;
            aliased.path = alias_path.clone();
            fns.push(aliased);
        }
        if let Some(orig) = struct_by_path.get(target_path).cloned() {
            let mut aliased = orig;
            aliased.path = alias_path.clone();
            structs.push(aliased);
        }
    }

    ExternCrateMeta {
        crate_name: rm.crate_name.clone(),
        fns,
        structs,
        macros: rm.macros.clone(),
        traits: rm.traits.iter().map(|t| t.path.clone()).collect(),
    }
}

fn cargo_package_name(crate_root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(crate_root.join("Cargo.toml")).ok()?;
    let val: toml::Value = toml::from_str(&raw).ok()?;
    let name = val.get("package")?.get("name")?.as_str()?;
    Some(normalize_crate_name(name))
}

fn discover_cargo_check_crate_roots(
    manifest_dir: Option<&Path>,
    cache_dir: &Path,
) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let mut candidate_manifests = Vec::new();
    if let Some(build_dir) = cache_dir.parent() {
        let build_toml = build_dir.join("Cargo.toml");
        if build_toml.is_file() {
            candidate_manifests.push(build_toml);
        }
    }
    if let Some(mdir) = manifest_dir {
        let proj_toml = mdir.join("Cargo.toml");
        if proj_toml.is_file() && !candidate_manifests.contains(&proj_toml) {
            candidate_manifests.push(proj_toml);
        }
    }
    for mp in candidate_manifests {
        for root in cargo_check_json_manifest_paths(&mp) {
            if let Some(pkg) = cargo_package_name(&root) {
                map.entry(pkg).or_insert(root);
            }
        }
    }
    map
}

/// Загружает метаданные для указанных Rust-крейтов в оффлайн-режиме (локальные пути,
/// `cargo check --message-format=json`, встроенные std/core/alloc и `~/.cargo/registry/src`)
/// и кэширует их в `cache_dir`.
pub fn resolve_extern_crates(
    crate_names: &[String],
    manifest: Option<&AocManifest>,
    manifest_dir: Option<&Path>,
    cache_dir: &Path,
) -> Vec<ExternCrateMeta> {
    let mut out = Vec::new();
    let cargo_roots = if crate_names
        .iter()
        .any(|n| builtin_std_meta(&normalize_crate_name(n)).is_none())
    {
        discover_cargo_check_crate_roots(manifest_dir, cache_dir)
    } else {
        HashMap::new()
    };

    for raw_name in crate_names {
        let norm = normalize_crate_name(raw_name);
        if norm.is_empty() {
            continue;
        }
        if let Some(std_meta) = builtin_std_meta(&norm) {
            out.push(to_extern_crate_meta(&std_meta));
            continue;
        }

        let mut extra_roots: Vec<PathBuf> = Vec::new();
        if let (Some(mf), Some(mdir)) = (manifest, manifest_dir) {
            let hyphen = norm.replace('_', "-");
            for candidate in [raw_name.as_str(), norm.as_str(), hyphen.as_str()] {
                if let Some(local_path) = mf.rust_dep_local_path(candidate, mdir)
                    && !extra_roots.contains(&local_path)
                {
                    extra_roots.push(local_path);
                }
            }
        }
        if let Some(checked_root) = cargo_roots.get(&norm)
            && !extra_roots.contains(checked_root)
        {
            extra_roots.push(checked_root.clone());
        }

        let Some(crate_root) = find_cached_crate_root(&norm, &extra_roots) else {
            continue;
        };
        if let Ok(rmeta) = extract_with_cache(&norm, &crate_root, Some(cache_dir)) {
            out.push(to_extern_crate_meta(&rmeta));
        }
    }
    out
}

/// Сканирует проект и заполняет `opts.extern_crates` при наличии `import rust::...` или `[rust-dependencies]`.
pub fn populate_extern_crates(
    source: &str,
    opts: &mut CompileOptions,
    entry_file: Option<&Path>,
    manifest: Option<&AocManifest>,
    manifest_dir: Option<&Path>,
    cache_dir: &Path,
) {
    let crate_names = collect_rust_crate_names(source, opts, entry_file, manifest);
    if crate_names.is_empty() {
        return;
    }
    let resolved = resolve_extern_crates(&crate_names, manifest, manifest_dir, cache_dir);
    for meta in resolved {
        if !opts
            .extern_crates
            .iter()
            .any(|existing| existing.crate_name == meta.crate_name)
        {
            opts.extern_crates.push(meta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tmp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "aoclang_cli_rustmeta_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_local_path_crate_and_std_into_extern_crates_with_cache() {
        let dir = tmp_dir("local_and_std");
        let crate_dir = dir.join("my_local_crate");
        fs::create_dir_all(crate_dir.join("src")).unwrap();
        fs::write(
            crate_dir.join("Cargo.toml"),
            "[package]\nname = \"my_local_crate\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(
            crate_dir.join("src/lib.rs"),
            "pub struct Pair { pub a: i64, pub b: i64 }\npub fn answer(v: i64) -> i64 { v + 1 }\n",
        )
        .unwrap();

        let toml_raw = "[rust-dependencies]\nmy_local_crate = { path = \"my_local_crate\" }\n";
        let manifest: AocManifest = toml::from_str(toml_raw).unwrap();

        let src = "import rust::std::sync\nimport rust::my_local_crate\n\nfn main():\n    pass\n";
        let mut opts = CompileOptions::core_default();
        let cache_dir = dir.join(".aocbuild").join("rustmeta");
        populate_extern_crates(
            src,
            &mut opts,
            None,
            Some(&manifest),
            Some(&dir),
            &cache_dir,
        );

        assert!(
            opts.extern_crates.iter().any(|c| c.crate_name == "std"),
            "std должен резолвиться встроенно"
        );
        let local = opts
            .extern_crates
            .iter()
            .find(|c| c.crate_name == "my_local_crate")
            .expect("локальный крейт должен резолвиться");
        assert!(local.fns.iter().any(|f| f.path == "my_local_crate::answer"));
        assert!(
            local
                .structs
                .iter()
                .any(|s| s.path == "my_local_crate::Pair")
        );
        assert!(cache_dir.is_dir(), "кэш rustmeta должен быть создан");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_serde_json_and_tokio_from_offline_cache() {
        let dir = tmp_dir("offline_crates");
        let cache_dir = dir.join("rustmeta");
        let resolved = resolve_extern_crates(
            &["serde_json".to_string(), "tokio".to_string()],
            None,
            None,
            &cache_dir,
        );
        assert!(
            resolved.iter().any(|c| c.crate_name == "serde_json"),
            "serde_json должен извлекаться оффлайн"
        );
        assert!(
            resolved.iter().any(|c| c.crate_name == "tokio"),
            "tokio должен извлекаться оффлайн"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
