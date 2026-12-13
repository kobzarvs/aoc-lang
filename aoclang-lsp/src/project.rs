use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use aoclang_core::ast::ImportRoot;
use aoclang_core::meta::{AocMeta, ExternCrateMeta, ExternFnMeta, ExternStructMeta};
use aoclang_core::{
    CompileOptions, CompileProfile, CrateKind, EntryMode, OverflowPolicy, RuntimePolicy,
    TargetSpec, lexer, module_graph, parser,
};
use aoclang_rustmeta::{
    RustCrateMeta, builtin_std_meta, extract_with_cache, find_cached_crate_root,
};
use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BinTargetConfig {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetManifestConfig {
    pub entry: Option<String>,
    pub triples: Vec<String>,
    pub crate_types: Vec<String>,
    pub features: Vec<String>,
    pub fpu: Option<String>,
    pub fpu_isolated: Option<bool>,
    pub fpu_subcrate: Option<String>,
    pub forbid_recursion: Option<bool>,
    pub forbid_implicit_panics: Option<bool>,
    pub alloc: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct ManifestConfig {
    pub lang_edition: Option<String>,
    pub profile: Option<String>,
    pub entry: Option<String>,
    pub lib: Option<String>,
    pub bin: Vec<BinTargetConfig>,
    pub alloc: Option<bool>,
    pub panic: Option<String>,
    pub overflow: Option<String>,
    pub forbid_implicit_panics: Option<bool>,
    pub fpu: Option<String>,
    pub fpu_forbid: Option<bool>,
    pub fpu_isolated: Option<bool>,
    pub fpu_subcrate: Option<String>,
    pub forbid_recursion: Option<bool>,
    pub forbid_unsafe_in_app: Option<bool>,
    pub json_i64: Option<String>,
    pub crate_type: Option<String>,
    pub entry_kind: Option<String>,
    pub features: BTreeMap<String, Vec<String>>,
    pub targets: BTreeMap<String, TargetManifestConfig>,
    pub rust_dep_paths: BTreeMap<String, PathBuf>,
    pub rust_dep_names: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawManifest {
    #[serde(default)]
    lang_edition: Option<String>,
    #[serde(default)]
    profile: Option<toml::Value>,
    #[serde(default)]
    package: Option<RawPackageSection>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    lib: Option<String>,
    #[serde(default)]
    bin: Vec<RawBinTarget>,
    #[serde(default)]
    alloc: Option<bool>,
    #[serde(default)]
    panic: Option<String>,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    codegen: RawCodegenSection,
    #[serde(default, rename = "rust-dependencies", alias = "rust_dependencies")]
    rust_dependencies: BTreeMap<String, toml::Value>,
    #[serde(default)]
    targets: BTreeMap<String, RawTargetConfig>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawPackageSection {
    #[serde(default)]
    lang_edition: Option<String>,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    lib: Option<String>,
    #[serde(default)]
    alloc: Option<bool>,
    #[serde(default)]
    panic: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawBinTarget {
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawCodegenSection {
    #[serde(default)]
    overflow: Option<String>,
    #[serde(default)]
    forbid_implicit_panics: Option<bool>,
    #[serde(default)]
    fpu_forbid: Option<bool>,
    #[serde(default)]
    fpu: Option<String>,
    #[serde(default, rename = "fpu-isolated", alias = "fpu_isolated")]
    fpu_isolated: Option<bool>,
    #[serde(default, rename = "fpu-subcrate", alias = "fpu_subcrate")]
    fpu_subcrate: Option<String>,
    #[serde(default, rename = "forbid-recursion", alias = "forbid_recursion")]
    forbid_recursion: Option<bool>,
    #[serde(default, rename = "entry-kind", alias = "entry_kind")]
    entry_kind: Option<String>,
    #[serde(default)]
    forbid_unsafe_in_app: Option<bool>,
    #[serde(default)]
    json_i64: Option<String>,
    #[serde(default)]
    crate_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawTargetConfig {
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    triple: Option<toml::Value>,
    #[serde(default, rename = "crate-type", alias = "crate_type")]
    crate_type: Option<toml::Value>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    fpu: Option<String>,
    #[serde(default, rename = "fpu-isolated", alias = "fpu_isolated")]
    fpu_isolated: Option<bool>,
    #[serde(default, rename = "fpu-subcrate", alias = "fpu_subcrate")]
    fpu_subcrate: Option<String>,
    #[serde(default, rename = "forbid-recursion", alias = "forbid_recursion")]
    forbid_recursion: Option<bool>,
    #[serde(
        default,
        rename = "forbid-implicit-panics",
        alias = "forbid_implicit_panics"
    )]
    forbid_implicit_panics: Option<bool>,
    #[serde(default)]
    alloc: Option<bool>,
    #[serde(default, rename = "rust-dependencies", alias = "rust_dependencies")]
    rust_dependencies: BTreeMap<String, toml::Value>,
}

#[derive(Clone, Debug)]
pub struct ProjectContext {
    pub compile_opts: CompileOptions,
    pub manifest_dir: Option<PathBuf>,
    pub rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
}

pub fn find_manifest(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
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

pub fn infer_project_root(file_path: &Path) -> PathBuf {
    let abs = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    let Some(parent) = abs.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return PathBuf::from(".");
    };
    let name = parent.file_name().and_then(|s| s.to_str());
    if name == Some("bin")
        && let Some(grand) = parent.parent()
        && grand.file_name().and_then(|s| s.to_str()) == Some("src")
        && let Some(root) = grand.parent()
    {
        return root.to_path_buf();
    }
    if matches!(name, Some("src" | "days"))
        && let Some(root) = parent.parent()
    {
        return root.to_path_buf();
    }
    parent.to_path_buf()
}

fn collect_rust_deps(
    deps: &BTreeMap<String, toml::Value>,
    manifest_dir: &Path,
    rust_dep_names: &mut BTreeSet<String>,
    rust_dep_paths: &mut BTreeMap<String, PathBuf>,
) {
    for (raw_name, val) in deps {
        let norm = raw_name.trim().replace('-', "_");
        if norm.is_empty() {
            continue;
        }
        rust_dep_names.insert(norm.clone());
        if let Some(tbl) = val.as_table()
            && let Some(path_str) = tbl.get("path").and_then(toml::Value::as_str)
        {
            let p = PathBuf::from(path_str);
            let resolved = if p.is_absolute() {
                p
            } else {
                manifest_dir.join(p)
            };
            rust_dep_paths.insert(norm, resolved);
        }
    }
}

fn value_as_string_list(val: Option<&toml::Value>) -> Vec<String> {
    match val {
        Some(toml::Value::String(s)) => vec![s.clone()],
        Some(toml::Value::Array(arr)) => arr
            .iter()
            .filter_map(toml::Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn parse_manifest_toml(text: &str, manifest_dir: &Path) -> ManifestConfig {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(raw) = toml::from_str::<RawManifest>(text) else {
        return ManifestConfig::default();
    };
    let mut cfg = ManifestConfig {
        lang_edition: raw
            .package
            .as_ref()
            .and_then(|p| p.lang_edition.clone())
            .or(raw.lang_edition),
        profile: raw
            .package
            .as_ref()
            .and_then(|p| p.profile.clone())
            .or_else(|| {
                raw.profile
                    .as_ref()
                    .and_then(toml::Value::as_str)
                    .map(str::to_string)
            }),
        entry: raw
            .package
            .as_ref()
            .and_then(|p| p.entry.clone())
            .or(raw.entry),
        lib: raw.package.as_ref().and_then(|p| p.lib.clone()).or(raw.lib),
        bin: raw
            .bin
            .into_iter()
            .map(|b| BinTargetConfig {
                name: b.name,
                path: b.path,
            })
            .collect(),
        alloc: raw.package.as_ref().and_then(|p| p.alloc).or(raw.alloc),
        panic: raw
            .package
            .as_ref()
            .and_then(|p| p.panic.clone())
            .or(raw.panic),
        overflow: raw.codegen.overflow,
        forbid_implicit_panics: raw.codegen.forbid_implicit_panics,
        fpu: raw.codegen.fpu,
        fpu_forbid: raw.codegen.fpu_forbid,
        fpu_isolated: raw.codegen.fpu_isolated,
        fpu_subcrate: raw.codegen.fpu_subcrate,
        forbid_recursion: raw.codegen.forbid_recursion,
        forbid_unsafe_in_app: raw.codegen.forbid_unsafe_in_app,
        json_i64: raw.codegen.json_i64,
        crate_type: raw.codegen.crate_type,
        entry_kind: raw.codegen.entry_kind,
        features: raw.features,
        targets: BTreeMap::new(),
        rust_dep_paths: BTreeMap::new(),
        rust_dep_names: BTreeSet::new(),
    };

    collect_rust_deps(
        &raw.rust_dependencies,
        manifest_dir,
        &mut cfg.rust_dep_names,
        &mut cfg.rust_dep_paths,
    );

    for (target_name, t) in raw.targets {
        collect_rust_deps(
            &t.rust_dependencies,
            manifest_dir,
            &mut cfg.rust_dep_names,
            &mut cfg.rust_dep_paths,
        );
        cfg.targets.insert(
            target_name,
            TargetManifestConfig {
                entry: t.entry,
                triples: value_as_string_list(t.triple.as_ref()),
                crate_types: value_as_string_list(t.crate_type.as_ref()),
                features: t.features,
                fpu: t.fpu,
                fpu_isolated: t.fpu_isolated,
                fpu_subcrate: t.fpu_subcrate,
                forbid_recursion: t.forbid_recursion,
                forbid_implicit_panics: t.forbid_implicit_panics,
                alloc: t.alloc,
            },
        );
    }

    cfg
}

impl ManifestConfig {
    pub fn to_compile_options(&self, manifest_dir: &Path) -> CompileOptions {
        let profile = match self.profile.as_deref() {
            Some("aoc") => CompileProfile::Aoc,
            Some("no_std" | "nostd") => CompileProfile::NoStd,
            _ => CompileProfile::Core,
        };
        let mut opts = CompileOptions::for_profile(profile);
        opts.crate_kind = match self.crate_type.as_deref() {
            Some("staticlib") => CrateKind::Staticlib,
            Some("cdylib") => CrateKind::Cdylib,
            Some("rlib") => CrateKind::Rlib,
            Some("bin") => CrateKind::Bin,
            _ => {
                if self.lib.is_some()
                    && self.entry.is_none()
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
                    ) || (self.lib.is_some() && self.entry.is_none()))
                {
                    EntryMode::Lib
                } else {
                    EntryMode::Bin
                }
            }
        };
        opts.alloc = self.alloc.unwrap_or(profile != CompileProfile::NoStd);
        opts.standalone_rt = profile != CompileProfile::Aoc;
        opts.runtime_policy = match self.panic.as_deref() {
            Some("exit101") => RuntimePolicy::Exit101,
            Some("panic" | "unwind") => RuntimePolicy::Panic,
            Some("trap_abort" | "abort") => RuntimePolicy::TrapAbort,
            Some("return_result" | "result") => RuntimePolicy::ReturnResult,
            _ => opts.runtime_policy,
        };
        opts.overflow = match self.overflow.as_deref() {
            Some("cargo_default" | "default") => OverflowPolicy::CargoDefault,
            Some("checked") => OverflowPolicy::Checked,
            Some("wrapping") => OverflowPolicy::Wrapping,
            Some("saturating") => OverflowPolicy::Saturating,
            _ => opts.overflow,
        };
        opts.forbid_implicit_panics = self.forbid_implicit_panics.unwrap_or(false);
        let fpu_mode = self.fpu.as_deref().map(str::trim);
        opts.fpu_forbid = self
            .fpu_forbid
            .unwrap_or(matches!(fpu_mode, Some("forbid" | "soft" | "disable")));
        opts.fpu_isolated = self
            .fpu_isolated
            .unwrap_or_else(|| fpu_mode == Some("isolated"));
        opts.forbid_recursion = self.forbid_recursion.unwrap_or(false);
        opts.forbid_unsafe_in_app = self.forbid_unsafe_in_app.unwrap_or(false);
        opts.json_i64_string = self.json_i64.as_deref() == Some("string");
        opts.target = TargetSpec::host();

        let src_dir = manifest_dir.join("src");
        if src_dir.is_dir() {
            opts.import_roots.push(src_dir);
        }
        opts.import_roots.push(manifest_dir.to_path_buf());
        opts
    }
}

pub fn resolve_project_context(
    file_path: Option<&Path>,
    workspace_root: Option<&Path>,
    source: &str,
    fixed_profile: Option<(CompileProfile, EntryMode)>,
) -> ProjectContext {
    let manifest_path = file_path
        .and_then(find_manifest)
        .or_else(|| workspace_root.and_then(find_manifest));
    let manifest_dir = manifest_path
        .as_ref()
        .and_then(|p| p.parent().map(PathBuf::from));
    let manifest = manifest_path
        .as_ref()
        .zip(manifest_dir.as_ref())
        .and_then(|(mp, mdir)| {
            fs::read_to_string(mp)
                .ok()
                .map(|raw| parse_manifest_toml(&raw, mdir))
        });

    let mut opts = if let Some((prof, entry_mode)) = fixed_profile {
        let mut o = CompileOptions::for_profile(prof);
        o.entry_mode = entry_mode;
        if let Some(mdir) = &manifest_dir {
            let src_dir = mdir.join("src");
            if src_dir.is_dir() {
                o.import_roots.push(src_dir);
            }
            o.import_roots.push(mdir.clone());
        }
        o
    } else if let (Some(mf), Some(mdir)) = (&manifest, &manifest_dir) {
        mf.to_compile_options(mdir)
    } else {
        CompileOptions::aoc_default()
    };

    if let Some(fp) = file_path
        && let Some(parent) = fp.parent()
        && !parent.as_os_str().is_empty()
        && !opts.import_roots.contains(&parent.to_path_buf())
    {
        opts.import_roots.push(parent.to_path_buf());
    }
    if let Some(wr) = workspace_root
        && !opts.import_roots.contains(&wr.to_path_buf())
    {
        let src_dir = wr.join("src");
        if src_dir.is_dir() && !opts.import_roots.contains(&src_dir) {
            opts.import_roots.push(src_dir);
        }
        opts.import_roots.push(wr.to_path_buf());
    }

    let project_root = manifest_dir.clone().or_else(|| {
        file_path
            .map(infer_project_root)
            .or_else(|| workspace_root.map(PathBuf::from))
    });

    // Load `.aocmeta` files from `.aocbuild/` and project/file directories
    let mut meta_search_dirs = Vec::new();
    if let Some(ref pr) = project_root {
        meta_search_dirs.push(pr.join(".aocbuild"));
        meta_search_dirs.push(pr.clone());
    }
    if let Some(fp) = file_path
        && let Some(parent) = fp.parent()
    {
        meta_search_dirs.push(parent.join(".aocbuild"));
        meta_search_dirs.push(parent.to_path_buf());
    }
    load_aocmetas(&meta_search_dirs, &mut opts.extern_metas);

    // Load cached `.aocbuild/rustmeta/*.json` files and resolve `import rust::...` / `[rust-dependencies]`
    let mut rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)> = BTreeMap::new();
    let mut rustmeta_dirs = Vec::new();
    if let Some(ref pr) = project_root {
        rustmeta_dirs.push(pr.join(".aocbuild").join("rustmeta"));
    }
    if let Some(fp) = file_path
        && let Some(parent) = fp.parent()
    {
        let d = parent.join(".aocbuild").join("rustmeta");
        if !rustmeta_dirs.contains(&d) {
            rustmeta_dirs.push(d);
        }
    }
    for dir in &rustmeta_dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json")
                    && let Ok(raw) = fs::read_to_string(&p)
                    && let Ok(rm) = RustCrateMeta::from_json(&raw)
                {
                    let extra_roots: Vec<PathBuf> = manifest
                        .as_ref()
                        .and_then(|m| m.rust_dep_paths.get(&rm.crate_name))
                        .cloned()
                        .into_iter()
                        .collect();
                    let crate_root = find_cached_crate_root(&rm.crate_name, &extra_roots);
                    push_extern_crate(&mut opts.extern_crates, to_extern_crate_meta(&rm));
                    rust_crates.insert(rm.crate_name.clone(), (rm, crate_root));
                }
            }
        }
    }

    let mut needed_crates = BTreeSet::new();
    if let Some(mf) = &manifest {
        for dep in &mf.rust_dep_names {
            needed_crates.insert(dep.clone());
        }
    }
    collect_rust_crate_names(source, &opts, file_path, &mut needed_crates);

    let writable_cache = project_root
        .as_ref()
        .map(|pr| pr.join(".aocbuild"))
        .filter(|d| d.is_dir())
        .map(|d| d.join("rustmeta"));

    for crate_name in needed_crates {
        let norm = crate_name.replace('-', "_");
        if let Some(std_meta) = builtin_std_meta(&norm) {
            push_extern_crate(&mut opts.extern_crates, to_extern_crate_meta(&std_meta));
            rust_crates.entry(norm).or_insert((std_meta, None));
            continue;
        }
        let extra_roots: Vec<PathBuf> = manifest
            .as_ref()
            .and_then(|m| m.rust_dep_paths.get(&norm))
            .cloned()
            .into_iter()
            .collect();
        let crate_root = find_cached_crate_root(&norm, &extra_roots);
        if let Some((_, existing_root)) = rust_crates.get_mut(&norm) {
            if existing_root.is_none() {
                *existing_root = crate_root;
            }
            continue;
        }
        if let Some(ref root) = crate_root
            && let Ok(rm) = extract_with_cache(&norm, root, writable_cache.as_deref())
        {
            push_extern_crate(&mut opts.extern_crates, to_extern_crate_meta(&rm));
            rust_crates.insert(norm, (rm, Some(root.clone())));
        }
    }

    ProjectContext {
        compile_opts: opts,
        manifest_dir,
        rust_crates,
    }
}

fn load_aocmetas(dirs: &[PathBuf], out: &mut Vec<AocMeta>) {
    let mut seen_names: BTreeSet<String> = out.iter().map(|m| m.module_name.clone()).collect();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("aocmeta")
                && let Ok(raw) = fs::read_to_string(&p)
                && let Ok(meta) = AocMeta::from_json(&raw)
                && seen_names.insert(meta.module_name.clone())
            {
                out.push(meta);
            }
        }
    }
}

fn push_extern_crate(out: &mut Vec<ExternCrateMeta>, meta: ExternCrateMeta) {
    if !out.iter().any(|c| c.crate_name == meta.crate_name) {
        out.push(meta);
    }
}

fn collect_rust_crate_names(
    source: &str,
    opts: &CompileOptions,
    entry_file: Option<&Path>,
    out: &mut BTreeSet<String>,
) {
    if let Ok(tokens) = lexer::lex_with_profile(source, opts.profile)
        && let Ok(mut program) = parser::parse_with_profile(&tokens, opts.profile)
    {
        if let Ok(graph) =
            module_graph::load_module_graph_with_options(&mut program, opts, entry_file)
        {
            for decl in &program.imports {
                if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(seg) = decl.sub_path.first()
                {
                    let norm = seg.trim().replace('-', "_");
                    if !norm.is_empty() {
                        out.insert(norm);
                    }
                }
            }
            for m in &graph.modules {
                for decl in &m.program.imports {
                    if let ImportRoot::Package(pkg) = &decl.root
                        && pkg == "rust"
                        && let Some(seg) = decl.sub_path.first()
                    {
                        let norm = seg.trim().replace('-', "_");
                        if !norm.is_empty() {
                            out.insert(norm);
                        }
                    }
                }
            }
            return;
        }
        for decl in &program.imports {
            if let ImportRoot::Package(pkg) = &decl.root
                && pkg == "rust"
                && let Some(seg) = decl.sub_path.first()
            {
                let norm = seg.trim().replace('-', "_");
                if !norm.is_empty() {
                    out.insert(norm);
                }
            }
        }
        return;
    }

    for (idx, raw_line) in source.lines().enumerate() {
        let raw_line = if idx == 0 {
            raw_line.strip_prefix('\u{feff}').unwrap_or(raw_line)
        } else {
            raw_line
        };
        let trimmed = raw_line.trim();
        let rest = trimmed
            .strip_prefix("pub import ")
            .or_else(|| trimmed.strip_prefix("import "));
        let Some(after) = rest else {
            continue;
        };
        if let Some(tail) = after.trim_start().strip_prefix("rust::") {
            let crate_name: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let norm = crate_name.replace('-', "_");
            if !norm.is_empty() {
                out.insert(norm);
            }
        }
    }
}

pub fn to_extern_crate_meta(rm: &RustCrateMeta) -> ExternCrateMeta {
    let mut fns = Vec::new();
    let mut fn_by_path = BTreeMap::new();
    for f in &rm.fns {
        let entry = ExternFnMeta {
            path: f.path.clone(),
            params: f.params.iter().map(|p| p.ty.clone()).collect(),
            ret: f.ret.clone(),
            is_unsafe: f.is_unsafe,
            is_async: f.is_async,
        };
        fn_by_path.insert(f.path.clone(), entry.clone());
        fns.push(entry);
    }
    for s in &rm.structs {
        for m in &s.methods {
            let entry = ExternFnMeta {
                path: m.path.clone(),
                params: m.params.iter().map(|p| p.ty.clone()).collect(),
                ret: m.ret.clone(),
                is_unsafe: m.is_unsafe,
                is_async: m.is_async,
            };
            fn_by_path.insert(m.path.clone(), entry.clone());
            fns.push(entry);
        }
    }
    for e in &rm.enums {
        for m in &e.methods {
            let entry = ExternFnMeta {
                path: m.path.clone(),
                params: m.params.iter().map(|p| p.ty.clone()).collect(),
                ret: m.ret.clone(),
                is_unsafe: m.is_unsafe,
                is_async: m.is_async,
            };
            fn_by_path.insert(m.path.clone(), entry.clone());
            fns.push(entry);
        }
    }
    let mut structs = Vec::new();
    let mut struct_by_path = BTreeMap::new();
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
    for (alias_path, target_path) in &rm.reexports {
        if let Some(mut orig) = fn_by_path.get(target_path).cloned() {
            orig.path = alias_path.clone();
            fns.push(orig);
        }
        if let Some(mut orig) = struct_by_path.get(target_path).cloned() {
            orig.path = alias_path.clone();
            structs.push(orig);
        }
    }
    ExternCrateMeta {
        crate_name: rm.crate_name.clone(),
        fns,
        structs,
        macros: rm.macros.clone(),
        traits: rm.traits.iter().map(|t| t.path.clone()).collect(),
        cfg_out_fns: rm.cfg_out_fns.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staticlib_with_entry_sets_entry_mode_lib() {
        let dir = Path::new("/tmp/fake_proj");
        let toml = r#"
profile = "core"
entry = "lib.aoc"
[codegen]
crate_type = "staticlib"
"#;
        let mf = parse_manifest_toml(toml, dir);
        let opts = mf.to_compile_options(dir);
        assert_eq!(opts.crate_kind, CrateKind::Staticlib);
        assert_eq!(opts.entry_mode, EntryMode::Lib);
    }

    #[test]
    fn fixed_profile_does_not_leak_manifest_codegen_or_alloc() {
        let dir = std::env::temp_dir().join(format!("aoc_lsp_proj_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("aoclang.toml"),
            "profile = \"no_std\"\nalloc = false\n[codegen]\nfpu_forbid = true\nforbid_recursion = true\n",
        )
        .unwrap();
        let rs_file = dir.join("src/main.rs");
        fs::write(&rs_file, "").unwrap();

        let ctx = resolve_project_context(
            Some(&rs_file),
            Some(&dir),
            "fn main():\n    pass\n",
            Some((CompileProfile::Core, EntryMode::ProgramBlock)),
        );
        assert_eq!(ctx.compile_opts.profile, CompileProfile::Core);
        assert_eq!(ctx.compile_opts.entry_mode, EntryMode::ProgramBlock);
        assert!(ctx.compile_opts.alloc);
        assert!(!ctx.compile_opts.fpu_forbid);
        assert!(!ctx.compile_opts.forbid_recursion);

        let _ = fs::remove_dir_all(&dir);
    }
}
