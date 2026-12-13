//! Разрешение метаданных внешних Rust-крейтов (`import rust::...` и `[rust-dependencies]`)
//! через `aoclang-rustmeta` с кэшированием в `<build_dir>/rustmeta/`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use aoclang_core::ast::ImportRoot;
use aoclang_core::meta::{ExternCrateMeta, ExternFnMeta, ExternStructMeta};
use aoclang_core::{CompileOptions, lexer, module_graph, parser};
use aoclang_rustmeta::{
    CfgContext, RustCrateMeta, builtin_std_meta, cargo_check_json_manifest_paths,
    extract_with_cache_for_cfg, find_cached_crate_root,
};

use crate::manifest::AocManifest;

/// Проверяет, является ли строка допустимым именем Rust-крейта (без обхода путей).
pub(crate) fn is_valid_crate_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && !trimmed.starts_with('-')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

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
            if is_valid_crate_name(dep) {
                let norm = normalize_crate_name(dep);
                if !norm.is_empty() {
                    names.insert(norm);
                }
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
                    && is_valid_crate_name(crate_seg)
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
                        && is_valid_crate_name(crate_seg)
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
                    && is_valid_crate_name(crate_seg)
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
    let mut seen_fn_paths: HashSet<String> = HashSet::new();
    let mut fn_by_path: HashMap<String, ExternFnMeta> = HashMap::new();
    let mut methods_by_type: HashMap<String, Vec<ExternFnMeta>> = HashMap::new();

    let mut push_fn =
        |path: String, params: Vec<String>, ret: String, is_unsafe: bool, is_async: bool| {
            let entry = ExternFnMeta {
                path: path.clone(),
                params,
                ret,
                is_unsafe,
                is_async,
            };
            fn_by_path.insert(path.clone(), entry.clone());
            if seen_fn_paths.insert(path) {
                fns.push(entry.clone());
            }
            entry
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
        let mut type_methods = Vec::new();
        for m in &s.methods {
            let params = m.params.iter().map(|p| p.ty.clone()).collect();
            let entry = push_fn(
                m.path.clone(),
                params,
                m.ret.clone(),
                m.is_unsafe,
                m.is_async,
            );
            type_methods.push(entry);
        }
        methods_by_type.insert(s.path.clone(), type_methods);
    }
    for e in &rm.enums {
        let mut type_methods = Vec::new();
        for m in &e.methods {
            let params = m.params.iter().map(|p| p.ty.clone()).collect();
            let entry = push_fn(
                m.path.clone(),
                params,
                m.ret.clone(),
                m.is_unsafe,
                m.is_async,
            );
            type_methods.push(entry);
        }
        methods_by_type.insert(e.path.clone(), type_methods);
    }

    let mut structs = Vec::new();
    let mut seen_struct_paths: HashSet<String> = HashSet::new();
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
        if seen_struct_paths.insert(s.path.clone()) {
            structs.push(entry);
        }
    }

    // Разрешаем многошаговые цепочки и glob-реэкспорты (`::*`) до неподвижной точки.
    let mut direct_items_by_mod: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for path in rm
        .fns
        .iter()
        .map(|f| &f.path)
        .chain(rm.structs.iter().map(|s| &s.path))
        .chain(rm.enums.iter().map(|e| &e.path))
    {
        if let Some((parent, name)) = path.rsplit_once("::") {
            direct_items_by_mod
                .entry(parent.to_string())
                .or_default()
                .push((name.to_string(), path.clone()));
        }
    }

    let mut resolved_reexports: BTreeMap<String, String> = BTreeMap::new();
    let mut glob_edges: Vec<(String, String)> = Vec::new();
    for (alias_path, target_path) in &rm.reexports {
        if let Some(alias_mod) = alias_path.strip_suffix("::*") {
            if let Some(target_mod) = target_path.strip_suffix("::*") {
                glob_edges.push((alias_mod.to_string(), target_mod.to_string()));
            }
        } else {
            resolved_reexports
                .entry(alias_path.clone())
                .or_insert_with(|| target_path.clone());
        }
    }

    let mut changed = true;
    let mut iter_guard = 0usize;
    while changed && iter_guard < 64 {
        changed = false;
        iter_guard += 1;

        let keys: Vec<String> = resolved_reexports.keys().cloned().collect();
        for k in keys {
            let mut cur = resolved_reexports[&k].clone();
            let mut seen = HashSet::from([k.clone()]);
            while let Some(next) = resolved_reexports.get(&cur) {
                if !seen.insert(cur.clone()) {
                    break;
                }
                cur = next.clone();
            }
            if resolved_reexports[&k] != cur {
                resolved_reexports.insert(k, cur);
                changed = true;
            }
        }

        for (alias_mod, target_mod) in &glob_edges {
            let mut additions: Vec<(String, String)> = Vec::new();
            if let Some(items) = direct_items_by_mod.get(target_mod) {
                for (name, path) in items {
                    additions.push((format!("{alias_mod}::{name}"), path.clone()));
                }
            }
            let prefix = format!("{target_mod}::");
            for (re_alias, re_target) in &resolved_reexports {
                if let Some(name) = re_alias.strip_prefix(&prefix)
                    && !name.contains("::")
                {
                    additions.push((format!("{alias_mod}::{name}"), re_target.clone()));
                }
            }
            for (new_alias, new_target) in additions {
                if let std::collections::btree_map::Entry::Vacant(e) =
                    resolved_reexports.entry(new_alias)
                {
                    e.insert(new_target);
                    changed = true;
                }
            }
        }
    }

    // Распространяем реэкспорты (`pub use ser::to_string;` -> `serde_json::to_string`),
    // включая методы реэкспортированных структур и перечислений.
    for (alias_path, target_path) in &resolved_reexports {
        if let Some(orig) = fn_by_path.get(target_path).cloned()
            && seen_fn_paths.insert(alias_path.clone())
        {
            let mut aliased = orig;
            aliased.path = alias_path.clone();
            fns.push(aliased);
        }
        if let Some(orig) = struct_by_path.get(target_path).cloned()
            && seen_struct_paths.insert(alias_path.clone())
        {
            let mut aliased = orig;
            aliased.path = alias_path.clone();
            structs.push(aliased);
        }
        if let Some(methods) = methods_by_type.get(target_path) {
            for m in methods {
                if let Some((_, m_name)) = m.path.rsplit_once("::") {
                    let aliased_m_path = format!("{alias_path}::{m_name}");
                    if seen_fn_paths.insert(aliased_m_path.clone()) {
                        let mut aliased_m = m.clone();
                        aliased_m.path = aliased_m_path;
                        fns.push(aliased_m);
                    }
                }
            }
        }
    }

    let active_fn_paths: HashSet<&str> = fns.iter().map(|f| f.path.as_str()).collect();
    let mut cfg_out_fns = BTreeSet::new();
    for path in &rm.cfg_out_fns {
        if !active_fn_paths.contains(path.as_str()) {
            cfg_out_fns.insert(path.clone());
        }
    }
    for (alias_path, target_path) in &resolved_reexports {
        if !active_fn_paths.contains(alias_path.as_str()) && rm.cfg_out_fns.contains(target_path) {
            cfg_out_fns.insert(alias_path.clone());
        }
    }

    ExternCrateMeta {
        crate_name: rm.crate_name.clone(),
        fns,
        structs,
        macros: rm.macros.clone(),
        traits: rm.traits.iter().map(|t| t.path.clone()).collect(),
        cfg_out_fns,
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
    resolve_extern_crates_with_cfg(
        crate_names,
        manifest,
        manifest_dir,
        cache_dir,
        &CfgContext::host(),
        true,
    )
}

fn cfg_context_for_opts(opts: &CompileOptions, features: Option<BTreeSet<String>>) -> CfgContext {
    let mut cfg = CfgContext::from_target_parts(
        &opts.target.os,
        &opts.target.arch,
        &opts.target.family,
        &opts.target.env,
        opts.target.pointer_width,
        features,
    );
    cfg.target_endian.clone_from(&opts.target_endian);
    cfg.triple.clone_from(&opts.target_triple);
    cfg.debug_assertions = opts.debug_assertions;
    cfg
}

fn resolve_extern_crates_with_cfg(
    crate_names: &[String],
    manifest: Option<&AocManifest>,
    manifest_dir: Option<&Path>,
    cache_dir: &Path,
    cfg: &CfgContext,
    allow_registry_scan: bool,
) -> Vec<ExternCrateMeta> {
    let mut out = Vec::new();
    let cargo_roots = if allow_registry_scan
        && crate_names
            .iter()
            .any(|n| builtin_std_meta(&normalize_crate_name(n)).is_none())
    {
        discover_cargo_check_crate_roots(manifest_dir, cache_dir)
    } else {
        HashMap::new()
    };

    for raw_name in crate_names {
        if !is_valid_crate_name(raw_name) {
            continue;
        }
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

        let crate_root = if allow_registry_scan {
            find_cached_crate_root(&norm, &extra_roots)
        } else {
            extra_roots
                .into_iter()
                .find(|r| r.join("src").join("lib.rs").is_file() || r.join("Cargo.toml").is_file())
        };
        let Some(crate_root) = crate_root else {
            continue;
        };
        if let Ok(rmeta) =
            extract_with_cache_for_cfg(&norm, &crate_root, Some(cache_dir), cfg, None)
        {
            out.push(to_extern_crate_meta(&rmeta));
        }
    }
    out
}

#[derive(serde::Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
    resolve: CargoResolve,
}

#[derive(serde::Deserialize)]
struct CargoTarget {
    #[serde(default)]
    kind: Vec<String>,
    src_path: PathBuf,
}

#[derive(serde::Deserialize)]
struct CargoPackage {
    id: String,
    manifest_path: PathBuf,
    #[serde(default)]
    targets: Vec<CargoTarget>,
}

#[derive(serde::Deserialize)]
struct CargoResolve {
    root: String,
    nodes: Vec<CargoNode>,
}

#[derive(serde::Deserialize)]
struct CargoNode {
    id: String,
    deps: Vec<CargoDep>,
    #[serde(default)]
    features: Vec<String>,
}

#[derive(serde::Deserialize)]
struct CargoDep {
    name: String,
    pkg: String,
}

fn package_lib_entry(pkg: &CargoPackage) -> Option<&Path> {
    pkg.targets
        .iter()
        .find(|t| {
            t.kind.iter().any(|k| {
                matches!(
                    k.as_str(),
                    "lib" | "rlib" | "cdylib" | "staticlib" | "proc-macro"
                )
            })
        })
        .map(|t| t.src_path.as_path())
}

fn apply_cargo_metadata_extern_crates(
    metadata: &CargoMetadata,
    cargo_toml: &Path,
    source: &str,
    opts: &mut CompileOptions,
    entry_file: Option<&Path>,
    manifest: &AocManifest,
    cache_dir: &Path,
) -> Result<(), String> {
    let root = metadata
        .resolve
        .nodes
        .iter()
        .find(|node| node.id == metadata.resolve.root)
        .ok_or_else(|| {
            format!(
                "cargo metadata: отсутствует корневой пакет {}",
                cargo_toml.display()
            )
        })?;
    let packages_by_id: HashMap<&str, &CargoPackage> = metadata
        .packages
        .iter()
        .map(|package| (package.id.as_str(), package))
        .collect();
    let nodes_by_id: HashMap<&str, &CargoNode> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let names = collect_rust_crate_names(source, opts, entry_file, Some(manifest));
    for name in names {
        let meta = if let Some(meta) = builtin_std_meta(&name) {
            meta
        } else {
            let Some(dep) = root.deps.iter().find(|d| d.name == name) else {
                continue;
            };
            let Some(pkg) = packages_by_id.get(dep.pkg.as_str()) else {
                continue;
            };
            let Some(dir) = pkg.manifest_path.parent() else {
                continue;
            };
            let features = nodes_by_id
                .get(dep.pkg.as_str())
                .map(|node| node.features.iter().cloned().collect::<BTreeSet<String>>());
            let cfg_ctx = cfg_context_for_opts(opts, features);
            let lib_entry = package_lib_entry(pkg);
            let Ok(meta) =
                extract_with_cache_for_cfg(&name, dir, Some(cache_dir), &cfg_ctx, lib_entry)
            else {
                continue;
            };
            meta
        };
        if !opts.extern_crates.iter().any(|m| m.crate_name == name) {
            opts.extern_crates.push(to_extern_crate_meta(&meta));
        }
    }
    Ok(())
}

/// Resolve the *generated* crate before codegen. The root node names each imported
/// library, including renamed dependencies, and identifies its exact package version.
pub(crate) fn populate_build_extern_crates(
    source: &str,
    opts: &mut CompileOptions,
    entry_file: &Path,
    manifest: &AocManifest,
    build_dir: &Path,
    triple: Option<&str>,
) -> Result<bool, String> {
    let cargo_toml = build_dir.join("Cargo.toml");
    let resolve = |offline| {
        crate::cargo_metadata_command(&cargo_toml, triple, offline)
            .output()
            .map_err(|e| {
                format!(
                    "не удалось запустить cargo metadata для {}: {e}",
                    cargo_toml.display()
                )
            })
    };
    let forced = crate::forced_cargo_offline()?;
    let mut offline = forced.unwrap_or(true);
    let mut output = resolve(offline)?;
    if !output.status.success() && forced.is_none() {
        offline = false;
        output = resolve(false)?;
    }
    if !output.status.success() {
        return Err(format!(
            "cargo metadata для {}:\n{}",
            cargo_toml.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata: CargoMetadata = serde_json::from_slice(&output.stdout).map_err(|e| {
        format!(
            "не удалось прочитать вывод cargo metadata для {}: {e}",
            cargo_toml.display()
        )
    })?;
    let cache_dir = build_dir.join("rustmeta");
    apply_cargo_metadata_extern_crates(
        &metadata,
        &cargo_toml,
        source,
        opts,
        Some(entry_file),
        manifest,
        &cache_dir,
    )?;
    Ok(offline)
}

/// Разрешает `[rust-dependencies]` для `check`, `emit` и `dev --fullstack --dry-run` через
/// минимальный манифест + `cargo metadata` (строго оффлайн, если не задано `AOCLANG_OFFLINE=0`).
/// При недоступности кэша в оффлайн-режиме разрешает только встроенные std/core/alloc и явные
/// локальные `path`-зависимости, никогда не подставляя произвольную старшую версию из реестра.
#[allow(clippy::too_many_arguments)]
pub(crate) fn populate_manifest_extern_crates(
    source: &str,
    opts: &mut CompileOptions,
    entry_file: Option<&Path>,
    manifest: &AocManifest,
    project_root: &Path,
    build_dir: &Path,
    target_key: Option<&str>,
    triple: Option<&str>,
) -> Result<(), String> {
    let forced = crate::forced_cargo_offline()?;
    let extra_deps = manifest.render_build_rust_dependencies(project_root, target_key);
    let cache_dir = build_dir.join("rustmeta");
    let merged_manifest = if let Some(key) = target_key
        && let Some(tcfg) = manifest.target_config(key)
    {
        let mut m = manifest.clone();
        for (k, v) in tcfg.rust_dependencies {
            m.rust_dependencies.insert(k, v);
        }
        m
    } else {
        manifest.clone()
    };

    if extra_deps.is_empty() {
        populate_extern_crates(
            source,
            opts,
            entry_file,
            Some(&merged_manifest),
            Some(project_root),
            &cache_dir,
        );
        return Ok(());
    }

    let _guard = crate::build_dir::prepare(project_root, build_dir, &["rustmeta-resolve"])?;
    let resolve_dir = build_dir.join("rustmeta-resolve");
    let cargo_toml = resolve_dir.join("Cargo.toml");
    let stub_manifest = format!(
        "# AUTO-GENERATED BY aoclangc (rustmeta resolve) — DO NOT EDIT\n\
         [workspace]\n\n\
         [package]\n\
         name = \"aoclang_rustmeta_resolve\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lib]\n\
         path = \"stub.rs\"\n\n\
         [dependencies]\n\
         {extra_deps}"
    );
    crate::write_if_changed(&cargo_toml, &stub_manifest)?;
    crate::project_lock::sync_project_lock(project_root, &resolve_dir)?;

    let offline = forced.unwrap_or(true);
    if let Ok(output) = crate::cargo_metadata_command(&cargo_toml, triple, offline).output()
        && output.status.success()
        && let Ok(metadata) = serde_json::from_slice::<CargoMetadata>(&output.stdout)
    {
        apply_cargo_metadata_extern_crates(
            &metadata,
            &cargo_toml,
            source,
            opts,
            entry_file,
            &merged_manifest,
            &cache_dir,
        )?;
        return Ok(());
    }

    // Оффлайн-fallback без сканирования реестра: только std/core/alloc и явные локальные path-зависимости.
    let crate_names = collect_rust_crate_names(source, opts, entry_file, Some(&merged_manifest));
    if !crate_names.is_empty() {
        let cfg_ctx = cfg_context_for_opts(opts, None);
        let resolved = resolve_extern_crates_with_cfg(
            &crate_names,
            Some(&merged_manifest),
            Some(project_root),
            &cache_dir,
            &cfg_ctx,
            false,
        );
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
    Ok(())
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
    let cfg_ctx = cfg_context_for_opts(opts, None);
    let resolved = resolve_extern_crates_with_cfg(
        &crate_names,
        manifest,
        manifest_dir,
        cache_dir,
        &cfg_ctx,
        true,
    );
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
    fn build_uses_the_package_version_of_each_direct_dependency_alias() {
        let dir = tmp_dir("resolved_versions");
        for (alias, version, param) in [("old", "1.0.0", "i64"), ("new", "2.0.0", "&i64")] {
            let dep = dir.join(alias);
            fs::create_dir_all(dep.join("src")).unwrap();
            fs::write(
                dep.join("Cargo.toml"),
                format!("[package]\nname = 'probe'\nversion = '{version}'\nedition = '2024'\n"),
            )
            .unwrap();
            fs::write(
                dep.join("src/lib.rs"),
                format!("pub fn measure(value: {param}) {{}}"),
            )
            .unwrap();
        }
        let deps =
            "old = { package = 'probe', path = 'old' }\nnew = { package = 'probe', path = 'new' }";
        let manifest: AocManifest =
            toml::from_str(&format!("[rust-dependencies]\n{deps}")).unwrap();
        fs::write(dir.join("Cargo.toml"), format!("[workspace]\nexclude = ['old', 'new']\n[package]\nname = 'consumer'\nversion = '0.1.0'\nedition = '2024'\n[lib]\npath = 'generated.rs'\n[dependencies]\n{deps}")).unwrap();
        let mut opts = CompileOptions::core_default();
        populate_build_extern_crates(
            "import rust::old\nimport rust::new\nfn main():\n    pass\n",
            &mut opts,
            &dir.join("main.aoc"),
            &manifest,
            &dir,
            None,
        )
        .unwrap();
        for (alias, borrowed) in [("old", false), ("new", true)] {
            let krate = opts
                .extern_crates
                .iter()
                .find(|c| c.crate_name == alias)
                .unwrap();
            let func = krate
                .fns
                .iter()
                .find(|f| f.path.ends_with("::measure"))
                .unwrap();
            assert_eq!(func.params[0].starts_with('&'), borrowed, "{alias}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_serde_json_and_toml_from_offline_cache() {
        let dir = tmp_dir("offline_crates");
        let cache_dir = dir.join("rustmeta");
        let mut requested = vec!["serde_json".to_string(), "toml".to_string()];
        let tokio_cached = find_cached_crate_root("tokio", &[]).is_some();
        if tokio_cached {
            requested.push("tokio".to_string());
        }
        let resolved = resolve_extern_crates(&requested, None, None, &cache_dir);
        assert!(
            resolved.iter().any(|c| c.crate_name == "serde_json"),
            "serde_json должен извлекаться оффлайн"
        );
        assert!(
            resolved.iter().any(|c| c.crate_name == "toml"),
            "toml должен извлекаться оффлайн"
        );
        if tokio_cached {
            assert!(
                resolved.iter().any(|c| c.crate_name == "tokio"),
                "tokio должен извлекаться оффлайн при наличии в кэше"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
