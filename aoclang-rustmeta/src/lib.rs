//! Извлекает публичный API Rust-крейтов (функции, структуры, перечисления, трейты,
//! алиасы типов, константы, макросы, реэкспорты) без привязки `syn` к `aoclang-core`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use quote::ToTokens;
use serde::{Deserialize, Serialize};
use syn::{
    Fields, FnArg, GenericParam, Item, ItemEnum, ItemFn, ItemImpl, ItemStruct, ItemTrait, Pat,
    ReturnType, TraitItem, TraitItemFn, Type, UseTree, Visibility,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustParamMeta {
    pub name: String,
    pub ty: String,
    pub is_self: bool,
    pub is_mut_self: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustFnMeta {
    pub path: String,
    pub name: String,
    pub params: Vec<RustParamMeta>,
    pub ret: String,
    pub is_async: bool,
    pub is_unsafe: bool,
    pub generics: Vec<String>,
    pub borrows_self: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustFieldMeta {
    pub name: String,
    pub ty: String,
    pub is_pub: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustStructMeta {
    pub path: String,
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<RustFieldMeta>,
    pub is_copy: bool,
    pub is_send_sync: bool,
    pub methods: Vec<RustFnMeta>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustVariantMeta {
    pub name: String,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustEnumMeta {
    pub path: String,
    pub name: String,
    pub generics: Vec<String>,
    pub variants: Vec<RustVariantMeta>,
    pub is_copy: bool,
    pub is_send_sync: bool,
    pub methods: Vec<RustFnMeta>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustTraitMeta {
    pub path: String,
    pub name: String,
    pub methods: Vec<RustFnMeta>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RustCrateMeta {
    pub crate_name: String,
    pub source_hash: String,
    pub fns: Vec<RustFnMeta>,
    pub structs: Vec<RustStructMeta>,
    pub enums: Vec<RustEnumMeta>,
    pub traits: Vec<RustTraitMeta>,
    pub type_aliases: Vec<(String, String)>,
    pub consts: Vec<(String, String)>,
    pub macros: Vec<String>,
    pub reexports: Vec<(String, String)>,
}

impl RustCrateMeta {
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("не удалось сериализовать rustmeta JSON: {e}"))
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("не удалось прочитать rustmeta JSON: {e}"))
    }
}

/// Быстрые встроенные метаданные для `std` / `core` / `alloc`.
pub fn builtin_std_meta(crate_name: &str) -> Option<RustCrateMeta> {
    let norm = crate_name.replace('-', "_");
    match norm.as_str() {
        "std" | "core" | "alloc" => {
            let mut m = RustCrateMeta {
                crate_name: norm.clone(),
                source_hash: "builtin-stdlib-v1".to_string(),
                ..Default::default()
            };
            m.fns.push(RustFnMeta {
                path: format!("{norm}::ffi::CStr::from_ptr"),
                name: "from_ptr".to_string(),
                params: vec![RustParamMeta {
                    name: "ptr".to_string(),
                    ty: "*const core::ffi::c_char".to_string(),
                    is_self: false,
                    is_mut_self: false,
                }],
                ret: "&core::ffi::CStr".to_string(),
                is_async: false,
                is_unsafe: true,
                generics: Vec::new(),
                borrows_self: false,
            });
            m.fns.push(RustFnMeta {
                path: format!("{norm}::sync::atomic::fence"),
                name: "fence".to_string(),
                params: vec![RustParamMeta {
                    name: "order".to_string(),
                    ty: "Ordering".to_string(),
                    is_self: false,
                    is_mut_self: false,
                }],
                ret: "()".to_string(),
                is_async: false,
                is_unsafe: false,
                generics: Vec::new(),
                borrows_self: false,
            });
            for (spath, copy, send_sync, methods) in [
                (
                    format!("{norm}::sync::Arc"),
                    false,
                    true,
                    vec![RustFnMeta {
                        path: format!("{norm}::sync::Arc::new"),
                        name: "new".to_string(),
                        params: vec![RustParamMeta {
                            name: "data".to_string(),
                            ty: "T".to_string(),
                            is_self: false,
                            is_mut_self: false,
                        }],
                        ret: "Self".to_string(),
                        is_async: false,
                        is_unsafe: false,
                        generics: vec!["T".to_string()],
                        borrows_self: false,
                    }],
                ),
                (
                    format!("{norm}::sync::Mutex"),
                    false,
                    true,
                    vec![
                        RustFnMeta {
                            path: format!("{norm}::sync::Mutex::new"),
                            name: "new".to_string(),
                            params: vec![RustParamMeta {
                                name: "t".to_string(),
                                ty: "T".to_string(),
                                is_self: false,
                                is_mut_self: false,
                            }],
                            ret: "Self".to_string(),
                            is_async: false,
                            is_unsafe: false,
                            generics: vec!["T".to_string()],
                            borrows_self: false,
                        },
                        RustFnMeta {
                            path: format!("{norm}::sync::Mutex::lock"),
                            name: "lock".to_string(),
                            params: vec![RustParamMeta {
                                name: "self".to_string(),
                                ty: "&Self".to_string(),
                                is_self: true,
                                is_mut_self: false,
                            }],
                            ret: "Result<MutexGuard<T>, PoisonError>".to_string(),
                            is_async: false,
                            is_unsafe: false,
                            generics: Vec::new(),
                            borrows_self: true,
                        },
                    ],
                ),
                (
                    format!("{norm}::sync::atomic::AtomicU64"),
                    false,
                    true,
                    vec![
                        RustFnMeta {
                            path: format!("{norm}::sync::atomic::AtomicU64::new"),
                            name: "new".to_string(),
                            params: vec![RustParamMeta {
                                name: "v".to_string(),
                                ty: "u64".to_string(),
                                is_self: false,
                                is_mut_self: false,
                            }],
                            ret: "Self".to_string(),
                            is_async: false,
                            is_unsafe: false,
                            generics: Vec::new(),
                            borrows_self: false,
                        },
                        RustFnMeta {
                            path: format!("{norm}::sync::atomic::AtomicU64::fetch_add"),
                            name: "fetch_add".to_string(),
                            params: vec![
                                RustParamMeta {
                                    name: "self".to_string(),
                                    ty: "&Self".to_string(),
                                    is_self: true,
                                    is_mut_self: false,
                                },
                                RustParamMeta {
                                    name: "val".to_string(),
                                    ty: "u64".to_string(),
                                    is_self: false,
                                    is_mut_self: false,
                                },
                                RustParamMeta {
                                    name: "order".to_string(),
                                    ty: "Ordering".to_string(),
                                    is_self: false,
                                    is_mut_self: false,
                                },
                            ],
                            ret: "u64".to_string(),
                            is_async: false,
                            is_unsafe: false,
                            generics: Vec::new(),
                            borrows_self: false,
                        },
                        RustFnMeta {
                            path: format!("{norm}::sync::atomic::AtomicU64::load"),
                            name: "load".to_string(),
                            params: vec![
                                RustParamMeta {
                                    name: "self".to_string(),
                                    ty: "&Self".to_string(),
                                    is_self: true,
                                    is_mut_self: false,
                                },
                                RustParamMeta {
                                    name: "order".to_string(),
                                    ty: "Ordering".to_string(),
                                    is_self: false,
                                    is_mut_self: false,
                                },
                            ],
                            ret: "u64".to_string(),
                            is_async: false,
                            is_unsafe: false,
                            generics: Vec::new(),
                            borrows_self: false,
                        },
                    ],
                ),
            ] {
                let short = spath.rsplit("::").next().unwrap_or(&spath).to_string();
                m.structs.push(RustStructMeta {
                    path: spath,
                    name: short,
                    generics: Vec::new(),
                    fields: Vec::new(),
                    is_copy: copy,
                    is_send_sync: send_sync,
                    methods,
                });
            }
            m.enums.push(RustEnumMeta {
                path: format!("{norm}::sync::atomic::Ordering"),
                name: "Ordering".to_string(),
                generics: Vec::new(),
                variants: vec![
                    RustVariantMeta {
                        name: "Relaxed".to_string(),
                        fields: Vec::new(),
                    },
                    RustVariantMeta {
                        name: "Release".to_string(),
                        fields: Vec::new(),
                    },
                    RustVariantMeta {
                        name: "Acquire".to_string(),
                        fields: Vec::new(),
                    },
                    RustVariantMeta {
                        name: "AcqRel".to_string(),
                        fields: Vec::new(),
                    },
                    RustVariantMeta {
                        name: "SeqCst".to_string(),
                        fields: Vec::new(),
                    },
                ],
                is_copy: true,
                is_send_sync: true,
                methods: Vec::new(),
            });
            m.type_aliases
                .push((format!("{norm}::ffi::c_char"), "i8".to_string()));
            m.type_aliases
                .push((format!("{norm}::ffi::c_int"), "i32".to_string()));
            m.type_aliases
                .push((format!("{norm}::ffi::c_uint"), "u32".to_string()));
            m.type_aliases
                .push((format!("{norm}::ffi::c_void"), "c_void".to_string()));
            m.macros.push("println!".to_string());
            m.macros.push("eprintln!".to_string());
            m.macros.push("format!".to_string());
            Some(m)
        }
        _ => None,
    }
}

/// Вычисляет детерминированный FNV-1a 64-битный хэш каталога исходников для ключа кэша.
pub fn hash_crate_dir(src_dir: &Path) -> String {
    let mut files = Vec::new();
    collect_rs_files(src_dir, &mut files);
    files.sort();
    let mut h: u64 = 0xcbf29ce484222325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    for p in &files {
        mix(&mut h, p.to_string_lossy().as_bytes());
        if let Ok(text) = fs::read(p) {
            mix(&mut h, &text);
        }
    }
    format!("{h:016x}")
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Читает из кэша `.aocbuild/rustmeta/<crate>-<hash>.json` или извлекает через `syn` и сохраняет кэш.
pub fn extract_with_cache(
    crate_name: &str,
    crate_root: &Path,
    cache_dir: Option<&Path>,
) -> Result<RustCrateMeta, String> {
    let src_dir = if crate_root.join("src").is_dir() {
        crate_root.join("src")
    } else {
        crate_root.to_path_buf()
    };
    let hash = hash_crate_dir(&src_dir);
    let norm = crate_name.replace('-', "_");
    if let Some(cdir) = cache_dir {
        let cache_file = cdir.join(format!("{norm}-{hash}.json"));
        if let Ok(cached_text) = fs::read_to_string(&cache_file)
            && let Ok(meta) = RustCrateMeta::from_json(&cached_text)
        {
            return Ok(meta);
        }
        let mut meta = extract_from_src_dir(&norm, &src_dir)?;
        meta.source_hash = hash;
        let _ = fs::create_dir_all(cdir);
        let json = meta.to_json_pretty()?;
        let _ = fs::write(cache_file, json);
        Ok(meta)
    } else {
        let mut meta = extract_from_src_dir(&norm, &src_dir)?;
        meta.source_hash = hash;
        Ok(meta)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SemverKey {
    major: u64,
    minor: u64,
    patch: u64,
    is_stable: bool,
    pre: String,
}

fn parse_cached_crate_semver(dir_name: &str, hyphen: &str, under: &str) -> Option<SemverKey> {
    let ver = dir_name
        .strip_prefix(&format!("{hyphen}-"))
        .or_else(|| dir_name.strip_prefix(&format!("{under}-")))?;
    if !ver.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let (core, pre_opt) = match ver.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (ver, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemverKey {
        major,
        minor,
        patch,
        is_stable: pre_opt.is_none(),
        pre: pre_opt.unwrap_or("").to_string(),
    })
}

/// Находит исходники крейта по Cargo.lock / Cargo registry / локальному пути.
pub fn find_cached_crate_root(crate_name: &str, extra_roots: &[PathBuf]) -> Option<PathBuf> {
    let hyphen = crate_name.replace('_', "-");
    let under = crate_name.replace('-', "_");
    for root in extra_roots {
        if root.join("src").join("lib.rs").is_file() || root.join("Cargo.toml").is_file() {
            return Some(root.clone());
        }
    }
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))?;
    let reg_src = cargo_home.join("registry").join("src");
    let Ok(indices) = fs::read_dir(&reg_src) else {
        return None;
    };
    let mut best: Option<(SemverKey, PathBuf)> = None;
    for idx in indices.flatten() {
        let Ok(crates) = fs::read_dir(idx.path()) else {
            continue;
        };
        for entry in crates.flatten() {
            let fname = entry.file_name();
            let s = fname.to_string_lossy();
            if let Some(ver) = parse_cached_crate_semver(&s, &hyphen, &under)
                && entry.path().is_dir()
            {
                let p = entry.path();
                if best.as_ref().is_none_or(|(bver, _)| ver > *bver) {
                    best = Some((ver, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Опционально запускает `cargo check --offline --message-format=json` для подтверждения путей манифеста.
pub fn cargo_check_json_manifest_paths(manifest_path: &Path) -> Vec<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let Ok(output) = Command::new(cargo)
        .args([
            "check",
            "--offline",
            "--message-format=json",
            "--manifest-path",
        ])
        .arg(manifest_path)
        .output()
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
            && v.get("reason").and_then(|r| r.as_str()) == Some("compiler-artifact")
            && let Some(mp) = v
                .get("target")
                .and_then(|t| t.get("src_path"))
                .and_then(|s| s.as_str())
        {
            let p = PathBuf::from(mp);
            if let Some(parent) = p.parent().and_then(|d| d.parent()) {
                out.push(parent.to_path_buf());
            }
        }
    }
    out
}

/// Извлекает публичный API крейта напрямую через `syn` из дерева исходников (`src/lib.rs`).
pub fn extract_from_src_dir(crate_name: &str, src_dir: &Path) -> Result<RustCrateMeta, String> {
    let lib_rs = if src_dir.join("lib.rs").is_file() {
        src_dir.join("lib.rs")
    } else if src_dir.join("src").join("lib.rs").is_file() {
        src_dir.join("src").join("lib.rs")
    } else {
        return Err(format!(
            "в каталоге {} не найден lib.rs для разбора крейта «{crate_name}»",
            src_dir.display()
        ));
    };

    let mut meta = RustCrateMeta {
        crate_name: crate_name.replace('-', "_"),
        ..Default::default()
    };
    let mut visited = HashSet::new();
    let mut struct_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut enum_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut pending_impls: Vec<(String, Vec<RustFnMeta>)> = Vec::new();

    let root_mod = meta.crate_name.clone();
    extract_module_file(
        &lib_rs,
        &root_mod,
        &mut visited,
        &mut meta,
        &mut struct_idx,
        &mut enum_idx,
        &mut pending_impls,
    )?;

    for (target_name, methods) in pending_impls {
        if let Some(&idx) = struct_idx.get(&target_name) {
            meta.structs[idx].methods.extend(methods);
        } else if let Some(&idx) = enum_idx.get(&target_name) {
            meta.enums[idx].methods.extend(methods);
        } else {
            // Сопоставление по короткому имени в пределах крейта
            if let Some(s) = meta.structs.iter_mut().find(|s| s.name == target_name) {
                s.methods.extend(methods);
            } else if let Some(e) = meta.enums.iter_mut().find(|e| e.name == target_name) {
                e.methods.extend(methods);
            }
        }
    }

    Ok(meta)
}

fn is_pub(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

fn type_to_clean_string(ty: &Type) -> String {
    ty.to_token_stream()
        .to_string()
        .replace(" < ", "<")
        .replace(" >", ">")
        .replace(" :: ", "::")
        .replace(" , ", ", ")
        .replace("& ", "&")
}

fn extract_generics(generics: &syn::Generics) -> Vec<String> {
    generics
        .params
        .iter()
        .filter_map(|p| match p {
            GenericParam::Type(tp) => Some(tp.ident.to_string()),
            GenericParam::Const(cp) => Some(cp.ident.to_string()),
            GenericParam::Lifetime(_) => None,
        })
        .collect()
}

fn has_copy_derive(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("derive") && a.to_token_stream().to_string().contains("Copy"))
}

fn fn_from_sig(mod_path: &str, sig: &syn::Signature, is_unsafe: bool) -> RustFnMeta {
    let name = sig.ident.to_string();
    let mut params = Vec::new();
    for arg in &sig.inputs {
        match arg {
            FnArg::Receiver(rec) => {
                let rec_str = rec.to_token_stream().to_string();
                let is_ref = rec_str.trim_start().starts_with('&');
                params.push(RustParamMeta {
                    name: "self".to_string(),
                    ty: if is_ref {
                        if rec.mutability.is_some() {
                            "&mut Self".to_string()
                        } else {
                            "&Self".to_string()
                        }
                    } else {
                        "Self".to_string()
                    },
                    is_self: true,
                    is_mut_self: rec.mutability.is_some(),
                });
            }
            FnArg::Typed(pt) => {
                let pname = match pt.pat.as_ref() {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => "_".to_string(),
                };
                params.push(RustParamMeta {
                    name: pname,
                    ty: type_to_clean_string(&pt.ty),
                    is_self: false,
                    is_mut_self: false,
                });
            }
        }
    }
    let ret = match &sig.output {
        ReturnType::Default => "()".to_string(),
        ReturnType::Type(_, ty) => type_to_clean_string(ty),
    };
    let borrows_self = params.first().is_some_and(|p| p.is_self)
        && (ret.starts_with('&') || ret.contains("Guard"));
    RustFnMeta {
        path: format!("{mod_path}::{name}"),
        name,
        params,
        ret,
        is_async: sig.asyncness.is_some(),
        is_unsafe: is_unsafe || matches!(sig.safety, syn::Safety::Unsafe(_)),
        generics: extract_generics(&sig.generics),
        borrows_self,
    }
}

fn resolve_use_target(
    crate_name: &str,
    mod_path: &str,
    leading_colon: bool,
    target: &str,
) -> String {
    if leading_colon {
        return target.to_string();
    }
    let segs: Vec<&str> = target.split("::").collect();
    if segs.is_empty() {
        return target.to_string();
    }
    match segs[0] {
        "crate" => {
            if segs.len() == 1 {
                crate_name.to_string()
            } else {
                format!("{crate_name}::{}", segs[1..].join("::"))
            }
        }
        "self" => {
            if segs.len() == 1 {
                mod_path.to_string()
            } else {
                format!("{mod_path}::{}", segs[1..].join("::"))
            }
        }
        "super" => {
            let mut mod_parts: Vec<&str> = mod_path.split("::").collect();
            let mut idx = 0usize;
            while idx < segs.len() && segs[idx] == "super" {
                if mod_parts.len() > 1 {
                    mod_parts.pop();
                }
                idx += 1;
            }
            let base = mod_parts.join("::");
            if idx < segs.len() {
                format!("{base}::{}", segs[idx..].join("::"))
            } else {
                base
            }
        }
        _ => format!("{mod_path}::{target}"),
    }
}

fn collect_use_tree(prefix: &str, tree: &UseTree, out: &mut Vec<(String, String)>) {
    match tree {
        UseTree::Path(p) => {
            let next = if prefix.is_empty() {
                p.ident.to_string()
            } else {
                format!("{prefix}::{}", p.ident)
            };
            collect_use_tree(&next, &p.tree, out);
        }
        UseTree::Name(n) => {
            let ident = n.ident.to_string();
            let target = if prefix.is_empty() {
                ident.clone()
            } else {
                format!("{prefix}::{ident}")
            };
            out.push((ident, target));
        }
        UseTree::Rename(r) => {
            let target = if prefix.is_empty() {
                r.ident.to_string()
            } else {
                format!("{prefix}::{}", r.ident)
            };
            out.push((r.rename.to_string(), target));
        }
        UseTree::Glob(_) => {
            out.push(("*".to_string(), format!("{prefix}::*")));
        }
        UseTree::Group(g) => {
            for item in &g.items {
                collect_use_tree(prefix, item, out);
            }
        }
    }
}

fn extract_module_file(
    file_path: &Path,
    mod_path: &str,
    visited: &mut HashSet<PathBuf>,
    meta: &mut RustCrateMeta,
    struct_idx: &mut BTreeMap<String, usize>,
    enum_idx: &mut BTreeMap<String, usize>,
    pending_impls: &mut Vec<(String, Vec<RustFnMeta>)>,
) -> Result<(), String> {
    let canon = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let Ok(src) = fs::read_to_string(file_path) else {
        return Ok(());
    };
    let Ok(parsed) = syn::parse_file(&src) else {
        // Если файл содержит макро-конструкции, не ломаем весь экстрактор.
        return Ok(());
    };

    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));
    let mod_stem = file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let sub_dir = if mod_stem == "lib" || mod_stem == "mod" {
        base_dir.to_path_buf()
    } else {
        base_dir.join(mod_stem)
    };

    extract_items(
        &parsed.items,
        mod_path,
        &sub_dir,
        visited,
        meta,
        struct_idx,
        enum_idx,
        pending_impls,
    )
}

#[allow(clippy::too_many_arguments)]
fn extract_items(
    items: &[Item],
    mod_path: &str,
    sub_dir: &Path,
    visited: &mut HashSet<PathBuf>,
    meta: &mut RustCrateMeta,
    struct_idx: &mut BTreeMap<String, usize>,
    enum_idx: &mut BTreeMap<String, usize>,
    pending_impls: &mut Vec<(String, Vec<RustFnMeta>)>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Fn(ItemFn { vis, sig, .. }) if is_pub(vis) => {
                meta.fns.push(fn_from_sig(
                    mod_path,
                    sig,
                    matches!(sig.safety, syn::Safety::Unsafe(_)),
                ));
            }
            Item::Struct(ItemStruct {
                vis,
                attrs,
                ident,
                generics,
                fields,
                ..
            }) if is_pub(vis) => {
                let name = ident.to_string();
                let fpath = format!("{mod_path}::{name}");
                let mut flds = Vec::new();
                if let Fields::Named(named) = fields {
                    for f in &named.named {
                        if let Some(fid) = &f.ident {
                            flds.push(RustFieldMeta {
                                name: fid.to_string(),
                                ty: type_to_clean_string(&f.ty),
                                is_pub: is_pub(&f.vis),
                            });
                        }
                    }
                }
                let is_send_sync = !flds
                    .iter()
                    .any(|f| f.ty.contains("*const") || f.ty.contains("*mut"));
                let idx = meta.structs.len();
                struct_idx.insert(fpath.clone(), idx);
                meta.structs.push(RustStructMeta {
                    path: fpath,
                    name,
                    generics: extract_generics(generics),
                    fields: flds,
                    is_copy: has_copy_derive(attrs),
                    is_send_sync,
                    methods: Vec::new(),
                });
            }
            Item::Enum(ItemEnum {
                vis,
                attrs,
                ident,
                generics,
                variants,
                ..
            }) if is_pub(vis) => {
                let name = ident.to_string();
                let fpath = format!("{mod_path}::{name}");
                let mut vars = Vec::new();
                for v in variants {
                    let mut vfields = Vec::new();
                    match &v.fields {
                        Fields::Unit => {}
                        Fields::Unnamed(un) => {
                            for f in &un.unnamed {
                                vfields.push(type_to_clean_string(&f.ty));
                            }
                        }
                        Fields::Named(nm) => {
                            for f in &nm.named {
                                vfields.push(type_to_clean_string(&f.ty));
                            }
                        }
                    }
                    vars.push(RustVariantMeta {
                        name: v.ident.to_string(),
                        fields: vfields,
                    });
                }
                let idx = meta.enums.len();
                enum_idx.insert(fpath.clone(), idx);
                meta.enums.push(RustEnumMeta {
                    path: fpath,
                    name,
                    generics: extract_generics(generics),
                    variants: vars,
                    is_copy: has_copy_derive(attrs),
                    is_send_sync: true,
                    methods: Vec::new(),
                });
            }
            Item::Impl(ItemImpl {
                self_ty,
                items: impl_items,
                trait_,
                unsafety,
                ..
            }) => {
                let target = type_to_clean_string(self_ty);
                let target_base = target
                    .split('<')
                    .next()
                    .unwrap_or(&target)
                    .trim()
                    .to_string();
                let target_full = if target_base.contains("::") {
                    target_base.clone()
                } else {
                    format!("{mod_path}::{target_base}")
                };
                let mut methods = Vec::new();
                for ii in impl_items {
                    if let syn::ImplItem::Fn(m) = ii
                        && (trait_.is_some() || is_pub(&m.vis))
                    {
                        methods.push(fn_from_sig(
                            &target_full,
                            &m.sig,
                            unsafety.is_some() || matches!(m.sig.safety, syn::Safety::Unsafe(_)),
                        ));
                    }
                }
                if !methods.is_empty() {
                    pending_impls.push((target_base, methods));
                }
            }
            Item::Trait(ItemTrait {
                vis,
                ident,
                items: trait_items,
                ..
            }) if is_pub(vis) => {
                let name = ident.to_string();
                let tpath = format!("{mod_path}::{name}");
                let mut methods = Vec::new();
                for ti in trait_items {
                    if let TraitItem::Fn(TraitItemFn { sig, .. }) = ti {
                        methods.push(fn_from_sig(
                            &tpath,
                            sig,
                            matches!(sig.safety, syn::Safety::Unsafe(_)),
                        ));
                    }
                }
                meta.traits.push(RustTraitMeta {
                    path: tpath,
                    name,
                    methods,
                });
            }
            Item::Type(t) if is_pub(&t.vis) => {
                meta.type_aliases.push((
                    format!("{mod_path}::{}", t.ident),
                    type_to_clean_string(&t.ty),
                ));
            }
            Item::Const(c) if is_pub(&c.vis) => {
                meta.consts.push((
                    format!("{mod_path}::{}", c.ident),
                    type_to_clean_string(&c.ty),
                ));
            }
            Item::Macro(mac) => {
                if let Some(id) = &mac.ident
                    && mac.attrs.iter().any(|a| a.path().is_ident("macro_export"))
                {
                    meta.macros.push(format!("{id}!"));
                }
            }
            Item::Use(u) if is_pub(&u.vis) => {
                let mut pairs = Vec::new();
                collect_use_tree("", &u.tree, &mut pairs);
                for (alias, target) in pairs {
                    let resolved = resolve_use_target(
                        &meta.crate_name,
                        mod_path,
                        u.leading_colon.is_some(),
                        &target,
                    );
                    meta.reexports
                        .push((format!("{mod_path}::{alias}"), resolved));
                }
            }
            Item::Mod(m) if is_pub(&m.vis) => {
                let next_path = format!("{mod_path}::{}", m.ident);
                if let Some((_, inline)) = &m.content {
                    let next_sub = sub_dir.join(m.ident.to_string());
                    extract_items(
                        inline,
                        &next_path,
                        &next_sub,
                        visited,
                        meta,
                        struct_idx,
                        enum_idx,
                        pending_impls,
                    )?;
                } else {
                    let direct = sub_dir.join(format!("{}.rs", m.ident));
                    let nested = sub_dir.join(m.ident.to_string()).join("mod.rs");
                    let target_file = if direct.is_file() { direct } else { nested };
                    extract_module_file(
                        &target_file,
                        &next_path,
                        visited,
                        meta,
                        struct_idx,
                        enum_idx,
                        pending_impls,
                    )?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_serde_json_from_offline_cache_and_writes_rustmeta_cache() {
        let Some(root) = find_cached_crate_root("serde_json", &[]) else {
            panic!("serde_json должен присутствовать в оффлайн-кэше cargo");
        };
        let cache = std::env::temp_dir().join("aoclang-rustmeta-test-cache");
        let _ = fs::remove_dir_all(&cache);
        let meta = extract_with_cache("serde_json", &root, Some(&cache)).expect("rustmeta extract");
        assert_eq!(meta.crate_name, "serde_json");
        assert!(
            meta.macros.iter().any(|m| m == "json!")
                || meta.fns.iter().any(|f| f.name == "to_string")
                || meta.reexports.iter().any(|(a, _)| a.ends_with("Value")),
            "ожидалось извлечение API serde_json: macros={:?}, fns={}, reexports={}",
            meta.macros,
            meta.fns.len(),
            meta.reexports.len()
        );
        // Повторный вызов читает из кэша
        let cached = extract_with_cache("serde_json", &root, Some(&cache)).expect("cache hit");
        assert_eq!(meta, cached);
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn builtin_std_meta_provides_sync_and_ffi_apis() {
        let std_meta = builtin_std_meta("std").expect("std meta");
        assert!(std_meta.structs.iter().any(|s| s.name == "Mutex"));
        assert!(std_meta.structs.iter().any(|s| s.name == "AtomicU64"));
        assert!(std_meta.enums.iter().any(|e| e.name == "Ordering"));
    }

    #[test]
    fn semver_ordering_prefers_numeric_and_stable_versions() {
        let v_9 = parse_cached_crate_semver("foo-0.2.9", "foo", "foo").unwrap();
        let v_16 = parse_cached_crate_semver("foo-0.2.16", "foo", "foo").unwrap();
        assert!(v_16 > v_9);
        let pre = parse_cached_crate_semver("foo-1.0.0-alpha.1", "foo", "foo").unwrap();
        let stable = parse_cached_crate_semver("foo-1.0.0", "foo", "foo").unwrap();
        assert!(stable > pre);
        assert!(parse_cached_crate_semver("foo-bar-1.0.0", "foo", "foo").is_none());
    }

    #[test]
    fn resolves_crate_self_super_use_reexports() {
        let tmp = std::env::temp_dir().join("aoclang-rustmeta-use-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src/sub")).unwrap();
        fs::write(
            tmp.join("src/lib.rs"),
            "pub mod sub;\npub fn top() -> i64 { 1 }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("src/sub/mod.rs"),
            "pub mod inner { pub fn leaf() -> i64 { 2 } }\n\
             pub use crate::top;\n\
             pub use self::inner::leaf;\n\
             pub use super::top as parent_top;\n",
        )
        .unwrap();

        let meta = extract_from_src_dir("demo", &tmp.join("src")).expect("extract");
        assert!(
            meta.reexports
                .contains(&("demo::sub::top".to_string(), "demo::top".to_string())),
            "{:?}",
            meta.reexports
        );
        assert!(
            meta.reexports.contains(&(
                "demo::sub::leaf".to_string(),
                "demo::sub::inner::leaf".to_string()
            )),
            "{:?}",
            meta.reexports
        );
        assert!(
            meta.reexports
                .contains(&("demo::sub::parent_top".to_string(), "demo::top".to_string())),
            "{:?}",
            meta.reexports
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
