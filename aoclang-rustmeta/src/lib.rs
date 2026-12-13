//! Извлекает публичный API Rust-крейтов (функции, структуры, перечисления, трейты,
//! алиасы типов, константы, макросы, реэкспорты) без привязки `syn` к `aoclang-core`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use quote::ToTokens;
use serde::{Deserialize, Serialize};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprLit, Fields, FnArg, GenericParam, Item, ItemEnum, ItemFn, ItemImpl,
    ItemStruct, ItemTrait, Lit, Pat, ReturnType, Token, TraitItem, TraitItemFn, Type, UseTree,
    Visibility,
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
    #[serde(default)]
    pub source_files: Vec<PathBuf>,
    pub fns: Vec<RustFnMeta>,
    pub structs: Vec<RustStructMeta>,
    pub enums: Vec<RustEnumMeta>,
    pub traits: Vec<RustTraitMeta>,
    pub type_aliases: Vec<(String, String)>,
    pub consts: Vec<(String, String)>,
    pub macros: Vec<String>,
    pub reexports: Vec<(String, String)>,
    #[serde(default)]
    pub cfg_out_fns: BTreeSet<String>,
}

/// Целевой контекст для оценки атрибутов `#[cfg(...)]` / `#![cfg(...)]` при разборе Rust-крейтов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CfgContext {
    pub target_os: String,
    pub target_arch: String,
    pub target_family: Vec<String>,
    pub target_env: String,
    pub target_pointer_width: String,
    pub target_endian: String,
    pub target_vendor: String,
    pub triple: Option<String>,
    pub debug_assertions: bool,
    pub test: bool,
    pub doc: bool,
    pub features: Option<BTreeSet<String>>,
}

impl Default for CfgContext {
    fn default() -> Self {
        Self::host()
    }
}

impl CfgContext {
    pub fn host() -> Self {
        let mut target_family = Vec::new();
        if cfg!(target_family = "unix") {
            target_family.push("unix".to_string());
        }
        if cfg!(target_family = "windows") {
            target_family.push("windows".to_string());
        }
        if cfg!(target_family = "wasm") {
            target_family.push("wasm".to_string());
        }
        if target_family.is_empty() && !std::env::consts::FAMILY.is_empty() {
            target_family.push(std::env::consts::FAMILY.to_string());
        }
        let target_env = if cfg!(target_env = "gnu") {
            "gnu"
        } else if cfg!(target_env = "musl") {
            "musl"
        } else if cfg!(target_env = "msvc") {
            "msvc"
        } else {
            ""
        };
        let target_pointer_width = if cfg!(target_pointer_width = "16") {
            "16"
        } else if cfg!(target_pointer_width = "32") {
            "32"
        } else {
            "64"
        };
        let target_endian = if cfg!(target_endian = "big") {
            "big"
        } else {
            "little"
        };
        let target_vendor = if cfg!(target_vendor = "apple") {
            "apple"
        } else if cfg!(target_vendor = "pc") {
            "pc"
        } else {
            "unknown"
        };
        Self {
            target_os: std::env::consts::OS.to_string(),
            target_arch: std::env::consts::ARCH.to_string(),
            target_family,
            target_env: target_env.to_string(),
            target_pointer_width: target_pointer_width.to_string(),
            target_endian: target_endian.to_string(),
            target_vendor: target_vendor.to_string(),
            triple: None,
            debug_assertions: true,
            test: false,
            doc: false,
            features: None,
        }
    }

    pub fn from_target_parts(
        os: &str,
        arch: &str,
        family: &str,
        env: &str,
        pointer_width: u8,
        features: Option<BTreeSet<String>>,
    ) -> Self {
        let target_family = if family.is_empty() {
            Vec::new()
        } else {
            vec![family.to_string()]
        };
        let target_endian = if matches!(arch, "powerpc64" | "s390x" | "mips" | "sparc64") {
            "big"
        } else {
            "little"
        };
        let target_vendor = match os {
            "macos" | "ios" => "apple",
            "windows" => "pc",
            _ => "unknown",
        };
        Self {
            target_os: os.to_string(),
            target_arch: arch.to_string(),
            target_family,
            target_env: env.to_string(),
            target_pointer_width: pointer_width.to_string(),
            target_endian: target_endian.to_string(),
            target_vendor: target_vendor.to_string(),
            triple: None,
            debug_assertions: true,
            test: false,
            doc: false,
            features,
        }
    }

    pub fn cache_fingerprint(&self) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x100000001b3);
            }
            *h ^= 0xff;
            *h = h.wrapping_mul(0x100000001b3);
        };
        mix(&mut h, b"cfg-v2");
        mix(&mut h, self.triple.as_deref().unwrap_or("").as_bytes());
        mix(&mut h, &[u8::from(self.debug_assertions)]);
        mix(&mut h, self.target_os.as_bytes());
        mix(&mut h, self.target_arch.as_bytes());
        for fam in &self.target_family {
            mix(&mut h, fam.as_bytes());
        }
        mix(&mut h, b"|");
        mix(&mut h, self.target_env.as_bytes());
        mix(&mut h, self.target_pointer_width.as_bytes());
        mix(&mut h, self.target_endian.as_bytes());
        mix(&mut h, self.target_vendor.as_bytes());
        mix(&mut h, if self.test { b"t1" } else { b"t0" });
        mix(&mut h, if self.doc { b"d1" } else { b"d0" });
        match &self.features {
            Some(feats) => {
                mix(&mut h, b"feats:some");
                for f in feats {
                    mix(&mut h, f.as_bytes());
                }
            }
            None => mix(&mut h, b"feats:none"),
        }
        format!("{h:016x}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CfgVal {
    True,
    False,
    Unknown,
}

impl CfgVal {
    fn from_bool(b: bool) -> Self {
        if b { Self::True } else { Self::False }
    }
}

enum CfgExpr {
    Bool(bool),
    Ident(String),
    KeyValue(String, String),
    All(Vec<CfgExpr>),
    Any(Vec<CfgExpr>),
    Not(Box<CfgExpr>),
    Unknown,
}

fn skip_until_comma(input: ParseStream<'_>) {
    let _ = input.step(|cursor| {
        let mut cur = *cursor;
        while let Some((tt, next)) = cur.token_tree() {
            if tt.to_string() == "," {
                break;
            }
            cur = next;
        }
        Ok(((), cur))
    });
}

fn drain_stream(input: ParseStream<'_>) -> String {
    let mut out = String::new();
    let _ = input.step(|cursor| {
        let mut cur = *cursor;
        while let Some((tt, next)) = cur.token_tree() {
            out.push_str(&tt.to_string());
            out.push(' ');
            cur = next;
        }
        Ok(((), cur))
    });
    out
}

impl Parse for CfgExpr {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(syn::LitBool) {
            let b: syn::LitBool = input.parse()?;
            return Ok(Self::Bool(b.value));
        }
        if !input.peek(syn::Ident) {
            skip_until_comma(input);
            return Ok(Self::Unknown);
        }
        let ident: syn::Ident = input.parse()?;
        let name = ident.to_string();
        if input.peek(Token![=]) {
            let _: Token![=] = input.parse()?;
            if input.peek(syn::LitStr) {
                let s: syn::LitStr = input.parse()?;
                return Ok(Self::KeyValue(name, s.value()));
            }
            skip_until_comma(input);
            return Ok(Self::Unknown);
        }
        if input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in input);
            match name.as_str() {
                "all" => {
                    let args: Punctuated<CfgExpr, Token![,]> =
                        Punctuated::parse_terminated(&content)?;
                    return Ok(Self::All(args.into_iter().collect()));
                }
                "any" => {
                    let args: Punctuated<CfgExpr, Token![,]> =
                        Punctuated::parse_terminated(&content)?;
                    return Ok(Self::Any(args.into_iter().collect()));
                }
                "not" => {
                    let inner: CfgExpr = content.parse()?;
                    let _ = content.parse::<Option<Token![,]>>();
                    return Ok(Self::Not(Box::new(inner)));
                }
                _ => {
                    let _ = drain_stream(&content);
                    return Ok(Self::Unknown);
                }
            }
        }
        Ok(Self::Ident(name))
    }
}

fn eval_cfg_expr(expr: &CfgExpr, ctx: &CfgContext) -> CfgVal {
    match expr {
        CfgExpr::Bool(b) => CfgVal::from_bool(*b),
        CfgExpr::Ident(name) => match name.as_str() {
            "unix" => CfgVal::from_bool(ctx.target_family.iter().any(|f| f == "unix")),
            "windows" => CfgVal::from_bool(ctx.target_family.iter().any(|f| f == "windows")),
            "debug_assertions" => CfgVal::from_bool(ctx.debug_assertions),
            "test" => CfgVal::from_bool(ctx.test),
            "doc" => CfgVal::from_bool(ctx.doc),
            "proc_macro" => CfgVal::False,
            _ => CfgVal::Unknown,
        },
        CfgExpr::KeyValue(key, val) => match key.as_str() {
            "target_os" => CfgVal::from_bool(ctx.target_os == *val),
            "target_arch" => CfgVal::from_bool(ctx.target_arch == *val),
            "target_family" => CfgVal::from_bool(ctx.target_family.iter().any(|f| f == val)),
            "target_env" => CfgVal::from_bool(ctx.target_env == *val),
            "target_pointer_width" => CfgVal::from_bool(ctx.target_pointer_width == *val),
            "target_endian" => CfgVal::from_bool(ctx.target_endian == *val),
            "target_vendor" => CfgVal::from_bool(ctx.target_vendor == *val),
            "feature" => match &ctx.features {
                Some(feats) => CfgVal::from_bool(feats.contains(val)),
                None => CfgVal::Unknown,
            },
            _ => CfgVal::Unknown,
        },
        CfgExpr::All(args) => {
            let mut saw_unknown = false;
            for arg in args {
                match eval_cfg_expr(arg, ctx) {
                    CfgVal::False => return CfgVal::False,
                    CfgVal::Unknown => saw_unknown = true,
                    CfgVal::True => {}
                }
            }
            if saw_unknown {
                CfgVal::Unknown
            } else {
                CfgVal::True
            }
        }
        CfgExpr::Any(args) => {
            let mut saw_unknown = false;
            for arg in args {
                match eval_cfg_expr(arg, ctx) {
                    CfgVal::True => return CfgVal::True,
                    CfgVal::Unknown => saw_unknown = true,
                    CfgVal::False => {}
                }
            }
            if saw_unknown {
                CfgVal::Unknown
            } else {
                CfgVal::False
            }
        }
        CfgExpr::Not(inner) => match eval_cfg_expr(inner, ctx) {
            CfgVal::True => CfgVal::False,
            CfgVal::False => CfgVal::True,
            CfgVal::Unknown => CfgVal::Unknown,
        },
        CfgExpr::Unknown => CfgVal::Unknown,
    }
}

fn eval_cfg_attrs(attrs: &[Attribute], ctx: &CfgContext) -> CfgVal {
    let mut saw_unknown = false;
    for attr in attrs {
        if !attr.path().is_ident("cfg") {
            continue;
        }
        let val = attr
            .parse_args::<CfgExpr>()
            .map(|e| eval_cfg_expr(&e, ctx))
            .unwrap_or(CfgVal::Unknown);
        match val {
            CfgVal::False => return CfgVal::False,
            CfgVal::Unknown => saw_unknown = true,
            CfgVal::True => {}
        }
    }
    if saw_unknown {
        CfgVal::Unknown
    } else {
        CfgVal::True
    }
}

fn extract_path_attr(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if attr.path().is_ident("path")
            && let syn::Meta::NameValue(nv) = &attr.meta
            && let Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) = &nv.value
        {
            return Some(s.value());
        }
    }
    None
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
    hash_sources(&files)
}

fn hash_sources(files: &[PathBuf]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    for p in files {
        mix(&mut h, p.to_string_lossy().as_bytes());
        if let Ok(text) = fs::read(p) {
            mix(&mut h, &text.len().to_le_bytes());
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
    extract_with_cache_for_cfg(crate_name, crate_root, cache_dir, &CfgContext::host(), None)
}

fn is_valid_crate_ident(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['/', '\\', '\0', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Как `extract_with_cache`, но с учётом целевого `CfgContext` и опционального пути `[lib] path`.
pub fn extract_with_cache_for_cfg(
    crate_name: &str,
    crate_root: &Path,
    cache_dir: Option<&Path>,
    cfg: &CfgContext,
    lib_entry: Option<&Path>,
) -> Result<RustCrateMeta, String> {
    if !is_valid_crate_ident(crate_name) {
        return Err(format!("некорректное имя Rust-крейта «{crate_name}»"));
    }
    let src_dir = if crate_root.join("src").is_dir() {
        crate_root.join("src")
    } else if let Some(entry_parent) = lib_entry.and_then(Path::parent).filter(|p| p.is_dir()) {
        entry_parent.to_path_buf()
    } else {
        crate_root.to_path_buf()
    };
    let entry = lib_entry
        .map(Path::to_owned)
        .unwrap_or_else(|| src_dir.join("lib.rs"));
    let cfg_hash = cfg.cache_fingerprint();
    let hash = |files: &[PathBuf]| format!("{}-{cfg_hash}", hash_sources(files));
    let norm = crate_name.replace('-', "_");
    let file = cache_dir.map(|dir| dir.join(format!("{norm}-{}.json", hash(&[entry]))));
    if let Some(path) = &file
        && let Ok(text) = fs::read_to_string(path)
        && let Ok(meta) = RustCrateMeta::from_json(&text)
        && !meta.source_files.is_empty()
        && meta.source_hash == hash(&meta.source_files)
    {
        return Ok(meta);
    }
    let mut meta = extract_from_src_dir_for_cfg(&norm, &src_dir, cfg, lib_entry)?;
    meta.source_hash = hash(&meta.source_files);
    if let (Some(dir), Some(file)) = (cache_dir, file) {
        let _ = fs::create_dir_all(dir);
        let _ = fs::write(file, meta.to_json_pretty()?);
    }
    Ok(meta)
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
    let ver_no_build = match ver.split_once('+') {
        Some((v, b)) if !b.is_empty() => v,
        Some(_) => return None,
        None => ver,
    };
    let (core, pre_opt) = match ver_no_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (ver_no_build, None),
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
            && let Some(mp) = v.get("manifest_path").and_then(|s| s.as_str())
        {
            let p = PathBuf::from(mp);
            if let Some(parent) = p.parent() {
                out.push(parent.to_path_buf());
            }
        }
    }
    out
}

/// Извлекает публичный API крейта напрямую через `syn` из дерева исходников (`src/lib.rs`).
pub fn extract_from_src_dir(crate_name: &str, src_dir: &Path) -> Result<RustCrateMeta, String> {
    extract_from_src_dir_for_cfg(crate_name, src_dir, &CfgContext::host(), None)
}

/// Как `extract_from_src_dir`, но с учётом целевого `CfgContext` и опционального пути `[lib] path`.
pub fn extract_from_src_dir_for_cfg(
    crate_name: &str,
    src_dir: &Path,
    cfg: &CfgContext,
    lib_entry: Option<&Path>,
) -> Result<RustCrateMeta, String> {
    if !is_valid_crate_ident(crate_name) {
        return Err(format!("некорректное имя Rust-крейта «{crate_name}»"));
    }
    let lib_rs = if let Some(entry) = lib_entry
        && entry.is_file()
    {
        entry.to_path_buf()
    } else if src_dir.join("lib.rs").is_file() {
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
    let mut visited_cfg_out = HashSet::new();
    let mut all_fns: Vec<RustFnMeta> = Vec::new();
    let mut all_structs: Vec<RustStructMeta> = Vec::new();
    let mut all_enums: Vec<RustEnumMeta> = Vec::new();
    let mut all_traits: Vec<RustTraitMeta> = Vec::new();
    let mut all_type_aliases: Vec<(String, String)> = Vec::new();
    let mut all_consts: Vec<(String, String)> = Vec::new();
    let mut all_reexports: Vec<(String, String)> = Vec::new();
    let mut pub_mod_paths: HashSet<String> = HashSet::new();
    let mut struct_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut enum_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut pending_impls: Vec<(String, Vec<RustFnMeta>)> = Vec::new();
    let mut raw_cfg_out_fns: BTreeSet<String> = BTreeSet::new();
    let mut active_glob_mods: HashSet<String> = HashSet::new();

    let root_mod = meta.crate_name.clone();
    let mut state = ExtractState {
        cfg,
        visited: &mut visited,
        visited_cfg_out: &mut visited_cfg_out,
        crate_name: &root_mod,
        source_files: &mut meta.source_files,
        macros: &mut meta.macros,
        all_fns: &mut all_fns,
        all_structs: &mut all_structs,
        all_enums: &mut all_enums,
        all_traits: &mut all_traits,
        all_type_aliases: &mut all_type_aliases,
        all_consts: &mut all_consts,
        all_reexports: &mut all_reexports,
        pub_mod_paths: &mut pub_mod_paths,
        struct_idx: &mut struct_idx,
        enum_idx: &mut enum_idx,
        pending_impls: &mut pending_impls,
        raw_cfg_out_fns: &mut raw_cfg_out_fns,
        active_glob_mods: &mut active_glob_mods,
    };
    extract_module_file(&lib_rs, &root_mod, false, true, &mut state)?;
    meta.source_files.sort();
    meta.source_files.dedup();

    let all_non_glob_reexports: HashMap<String, String> = all_reexports
        .iter()
        .filter(|(a, _)| !a.ends_with("::*"))
        .map(|(a, t)| (a.clone(), t.clone()))
        .collect();

    for (target_full, methods) in pending_impls {
        let mut resolved_target = target_full.clone();
        let mut seen_hops = HashSet::new();
        while !struct_idx.contains_key(&resolved_target)
            && !enum_idx.contains_key(&resolved_target)
            && seen_hops.insert(resolved_target.clone())
        {
            if let Some(next) = all_non_glob_reexports.get(&resolved_target) {
                resolved_target = next.clone();
            } else {
                break;
            }
        }
        if let Some(&idx) = struct_idx.get(&resolved_target) {
            let canonical_type = all_structs[idx].path.clone();
            all_structs[idx]
                .methods
                .extend(rebind_methods_path(methods, &canonical_type));
        } else if let Some(&idx) = enum_idx.get(&resolved_target) {
            let canonical_type = all_enums[idx].path.clone();
            all_enums[idx]
                .methods
                .extend(rebind_methods_path(methods, &canonical_type));
        } else {
            let short = resolved_target
                .rsplit("::")
                .next()
                .unwrap_or(&resolved_target);
            let matching_structs: Vec<usize> = all_structs
                .iter()
                .enumerate()
                .filter(|(_, s)| s.name == short)
                .map(|(i, _)| i)
                .collect();
            let matching_enums: Vec<usize> = all_enums
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name == short)
                .map(|(i, _)| i)
                .collect();
            if matching_structs.len() + matching_enums.len() == 1 {
                if let Some(&idx) = matching_structs.first() {
                    let canonical_type = all_structs[idx].path.clone();
                    all_structs[idx]
                        .methods
                        .extend(rebind_methods_path(methods, &canonical_type));
                } else if let Some(&idx) = matching_enums.first() {
                    let canonical_type = all_enums[idx].path.clone();
                    all_enums[idx]
                        .methods
                        .extend(rebind_methods_path(methods, &canonical_type));
                }
            }
        }
    }

    let is_in_pub_mod = |path: &str| -> bool {
        path.rsplit_once("::")
            .is_some_and(|(parent, _)| pub_mod_paths.contains(parent))
    };

    // Expand multi-hop and glob (`::*`) reexports across both public and private modules.
    let fn_by_path: HashMap<String, RustFnMeta> = all_fns
        .iter()
        .map(|f| (f.path.clone(), f.clone()))
        .collect();
    let struct_by_path: HashMap<String, RustStructMeta> = all_structs
        .iter()
        .map(|s| (s.path.clone(), s.clone()))
        .collect();
    let enum_by_path: HashMap<String, RustEnumMeta> = all_enums
        .iter()
        .map(|e| (e.path.clone(), e.clone()))
        .collect();
    let trait_by_path: HashMap<String, RustTraitMeta> = all_traits
        .iter()
        .map(|t| (t.path.clone(), t.clone()))
        .collect();
    let alias_by_path: HashMap<String, String> = all_type_aliases.iter().cloned().collect();
    let const_by_path: HashMap<String, String> = all_consts.iter().cloned().collect();

    let mut direct_items_by_mod: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for path in fn_by_path
        .keys()
        .chain(struct_by_path.keys())
        .chain(enum_by_path.keys())
        .chain(trait_by_path.keys())
        .chain(alias_by_path.keys())
        .chain(const_by_path.keys())
    {
        if let Some((parent, name)) = path.rsplit_once("::") {
            direct_items_by_mod
                .entry(parent.to_string())
                .or_default()
                .push((name.to_string(), path.clone()));
        }
    }

    let mut resolved_reexport_map: BTreeMap<String, String> = BTreeMap::new();
    let mut glob_edges: Vec<(String, String)> = Vec::new();
    for (alias, target) in &all_reexports {
        if let Some(alias_mod) = alias.strip_suffix("::*") {
            if let Some(target_mod) = target.strip_suffix("::*") {
                glob_edges.push((alias_mod.to_string(), target_mod.to_string()));
            }
        } else {
            resolved_reexport_map
                .entry(alias.clone())
                .or_insert_with(|| target.clone());
        }
    }

    let mut changed = true;
    let mut iter_guard = 0usize;
    while changed && iter_guard < 64 {
        changed = false;
        iter_guard += 1;

        // Flatten multi-hop non-glob aliases.
        let keys: Vec<String> = resolved_reexport_map.keys().cloned().collect();
        for k in keys {
            let mut cur = resolved_reexport_map[&k].clone();
            let mut seen = HashSet::from([k.clone()]);
            while let Some(next) = resolved_reexport_map.get(&cur) {
                if !seen.insert(cur.clone()) {
                    break;
                }
                cur = next.clone();
            }
            if resolved_reexport_map[&k] != cur {
                resolved_reexport_map.insert(k, cur);
                changed = true;
            }
        }

        // Expand glob edges from direct items and already-resolved reexports in target_mod.
        for (alias_mod, target_mod) in &glob_edges {
            let mut additions: Vec<(String, String)> = Vec::new();
            if let Some(items) = direct_items_by_mod.get(target_mod) {
                for (name, path) in items {
                    additions.push((format!("{alias_mod}::{name}"), path.clone()));
                }
            }
            let prefix = format!("{target_mod}::");
            for (re_alias, re_target) in &resolved_reexport_map {
                if let Some(name) = re_alias.strip_prefix(&prefix)
                    && !name.contains("::")
                {
                    additions.push((format!("{alias_mod}::{name}"), re_target.clone()));
                }
            }
            for (new_alias, new_target) in additions {
                if let std::collections::btree_map::Entry::Vacant(e) =
                    resolved_reexport_map.entry(new_alias)
                {
                    e.insert(new_target);
                    changed = true;
                }
            }
        }
    }

    // Keep public raw reexports first (preserves compatibility with existing expectations),
    // plus resolved non-glob public reexports.
    let mut seen_reexports: HashSet<(String, String)> = HashSet::new();
    for (alias, target) in &all_reexports {
        if is_in_pub_mod(alias) && seen_reexports.insert((alias.clone(), target.clone())) {
            meta.reexports.push((alias.clone(), target.clone()));
        }
    }
    for (alias, target) in &resolved_reexport_map {
        if is_in_pub_mod(alias) && seen_reexports.insert((alias.clone(), target.clone())) {
            meta.reexports.push((alias.clone(), target.clone()));
        }
    }

    // Emit public direct items first.
    let mut seen_fns: HashSet<String> = HashSet::new();
    for f in all_fns {
        if is_in_pub_mod(&f.path) && seen_fns.insert(f.path.clone()) {
            meta.fns.push(f);
        }
    }
    let mut seen_structs: HashSet<String> = HashSet::new();
    for s in all_structs {
        if is_in_pub_mod(&s.path) && seen_structs.insert(s.path.clone()) {
            meta.structs.push(s);
        }
    }
    let mut seen_enums: HashSet<String> = HashSet::new();
    for e in all_enums {
        if is_in_pub_mod(&e.path) && seen_enums.insert(e.path.clone()) {
            meta.enums.push(e);
        }
    }
    let mut seen_traits: HashSet<String> = HashSet::new();
    for t in all_traits {
        if is_in_pub_mod(&t.path) && seen_traits.insert(t.path.clone()) {
            meta.traits.push(t);
        }
    }
    let mut seen_aliases: HashSet<String> = HashSet::new();
    for (p, ty) in all_type_aliases {
        if is_in_pub_mod(&p) && seen_aliases.insert(p.clone()) {
            meta.type_aliases.push((p, ty));
        }
    }
    let mut seen_consts: HashSet<String> = HashSet::new();
    for (p, ty) in all_consts {
        if is_in_pub_mod(&p) && seen_consts.insert(p.clone()) {
            meta.consts.push((p, ty));
        }
    }

    // Materialize public reexports (including items originating in private modules).
    for (alias, target) in &resolved_reexport_map {
        if !is_in_pub_mod(alias) {
            continue;
        }
        let short_name = alias.rsplit("::").next().unwrap_or(alias).to_string();
        if let Some(orig) = fn_by_path.get(target)
            && seen_fns.insert(alias.clone())
        {
            let mut aliased = orig.clone();
            aliased.path = alias.clone();
            aliased.name = short_name.clone();
            meta.fns.push(aliased);
        }
        if let Some(orig) = struct_by_path.get(target)
            && seen_structs.insert(alias.clone())
        {
            let mut aliased = orig.clone();
            aliased.path = alias.clone();
            aliased.name = short_name.clone();
            aliased.methods = rebind_methods_path(aliased.methods, alias);
            meta.structs.push(aliased);
        }
        if let Some(orig) = enum_by_path.get(target)
            && seen_enums.insert(alias.clone())
        {
            let mut aliased = orig.clone();
            aliased.path = alias.clone();
            aliased.name = short_name.clone();
            aliased.methods = rebind_methods_path(aliased.methods, alias);
            meta.enums.push(aliased);
        }
        if let Some(orig) = trait_by_path.get(target)
            && seen_traits.insert(alias.clone())
        {
            let mut aliased = orig.clone();
            aliased.path = alias.clone();
            aliased.name = short_name.clone();
            aliased.methods = rebind_methods_path(aliased.methods, alias);
            meta.traits.push(aliased);
        }
        if let Some(orig_ty) = alias_by_path.get(target)
            && seen_aliases.insert(alias.clone())
        {
            meta.type_aliases.push((alias.clone(), orig_ty.clone()));
        }
        if let Some(orig_ty) = const_by_path.get(target)
            && seen_consts.insert(alias.clone())
        {
            meta.consts.push((alias.clone(), orig_ty.clone()));
        }
    }

    let mut active_paths: HashSet<String> = HashSet::new();
    for f in &meta.fns {
        active_paths.insert(f.path.clone());
    }
    for s in &meta.structs {
        for m in &s.methods {
            active_paths.insert(m.path.clone());
        }
    }
    for e in &meta.enums {
        for m in &e.methods {
            active_paths.insert(m.path.clone());
        }
    }
    // Propagate cfg_out through active non-glob reexports whose target is cfg-out and not active.
    let mut propagated_cfg_out = raw_cfg_out_fns.clone();
    for (alias, target) in &meta.reexports {
        if alias.ends_with("::*") {
            continue;
        }
        if active_paths.contains(target) || !raw_cfg_out_fns.contains(target) {
            if active_paths.contains(target) {
                active_paths.insert(alias.clone());
            }
        } else {
            propagated_cfg_out.insert(alias.clone());
        }
    }
    for path in propagated_cfg_out {
        if active_paths.contains(&path) {
            continue;
        }
        if let Some((parent_mod, _)) = path.rsplit_once("::")
            && active_glob_mods.contains(parent_mod)
        {
            continue;
        }
        meta.cfg_out_fns.insert(path);
    }

    Ok(meta)
}

fn rebind_methods_path(methods: Vec<RustFnMeta>, target_type_path: &str) -> Vec<RustFnMeta> {
    methods
        .into_iter()
        .map(|mut m| {
            m.path = format!("{target_type_path}::{}", m.name);
            m
        })
        .collect()
}

struct ExtractState<'a> {
    cfg: &'a CfgContext,
    visited: &'a mut HashSet<PathBuf>,
    visited_cfg_out: &'a mut HashSet<PathBuf>,
    crate_name: &'a str,
    source_files: &'a mut Vec<PathBuf>,
    macros: &'a mut Vec<String>,
    all_fns: &'a mut Vec<RustFnMeta>,
    all_structs: &'a mut Vec<RustStructMeta>,
    all_enums: &'a mut Vec<RustEnumMeta>,
    all_traits: &'a mut Vec<RustTraitMeta>,
    all_type_aliases: &'a mut Vec<(String, String)>,
    all_consts: &'a mut Vec<(String, String)>,
    all_reexports: &'a mut Vec<(String, String)>,
    pub_mod_paths: &'a mut HashSet<String>,
    struct_idx: &'a mut BTreeMap<String, usize>,
    enum_idx: &'a mut BTreeMap<String, usize>,
    pending_impls: &'a mut Vec<(String, Vec<RustFnMeta>)>,
    raw_cfg_out_fns: &'a mut BTreeSet<String>,
    active_glob_mods: &'a mut HashSet<String>,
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

fn derive_meta_list_has_copy(ml: &syn::MetaList) -> bool {
    let Ok(paths) = ml.parse_args_with(Punctuated::<syn::Path, Token![,]>::parse_terminated) else {
        return false;
    };
    paths.iter().any(|p| {
        p.is_ident("Copy")
            || p.segments.last().is_some_and(|seg| {
                seg.ident == "Copy"
                    && (p.segments.len() == 1
                        || matches!(
                            p.segments.first().map(|s| s.ident.to_string()).as_deref(),
                            Some("core" | "std")
                        ))
            })
    })
}

fn has_copy_derive(attrs: &[syn::Attribute], cfg: &CfgContext) -> bool {
    attrs.iter().any(|a| {
        if a.path().is_ident("derive") {
            if let syn::Meta::List(ml) = &a.meta {
                return derive_meta_list_has_copy(ml);
            }
            return false;
        }
        if a.path().is_ident("cfg_attr") {
            return a
                .parse_args_with(|input: ParseStream<'_>| {
                    let cond: CfgExpr = input.parse()?;
                    let _ = input.parse::<Token![,]>()?;
                    if eval_cfg_expr(&cond, cfg) == CfgVal::False {
                        let _ = drain_stream(input);
                        return Ok(false);
                    }
                    let metas = Punctuated::<syn::Meta, Token![,]>::parse_terminated(input)?;
                    Ok(metas.into_iter().any(|m| {
                        matches!(
                            m,
                            syn::Meta::List(ref ml)
                                if ml.path.is_ident("derive") && derive_meta_list_has_copy(ml)
                        )
                    }))
                })
                .unwrap_or(false);
        }
        false
    })
}

fn fn_from_sig(mod_path: &str, sig: &syn::Signature, is_unsafe: bool) -> RustFnMeta {
    let name = sig.ident.to_string();
    let mut params = Vec::new();
    for arg in &sig.inputs {
        match arg {
            FnArg::Receiver(rec) => {
                let (ty, is_mut_self) = match &rec.kind {
                    syn::ReceiverKind::Reference(_, _, mut_tok) => {
                        let is_mut = mut_tok.is_some() || rec.mutability.is_some();
                        (
                            if is_mut { "&mut Self" } else { "&Self" }.to_string(),
                            is_mut,
                        )
                    }
                    syn::ReceiverKind::Typed(_, rec_ty) => {
                        let mut is_mut = rec.mutability.is_some();
                        let ty_str = match rec_ty.as_ref() {
                            Type::Reference(tr)
                                if matches!(
                                    tr.elem.as_ref(),
                                    Type::Path(tp) if tp.path.is_ident("Self")
                                ) =>
                            {
                                is_mut = tr.mutability.is_some();
                                if is_mut { "&mut Self" } else { "&Self" }.to_string()
                            }
                            other => type_to_clean_string(other),
                        };
                        (ty_str, is_mut)
                    }
                    _ => ("Self".to_string(), rec.mutability.is_some()),
                };
                params.push(RustParamMeta {
                    name: "self".to_string(),
                    ty,
                    is_self: true,
                    is_mut_self,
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

fn resolve_impl_target(
    crate_name: &str,
    mod_path: &str,
    target_base: &str,
    local_uses: &HashMap<String, String>,
) -> String {
    let trimmed = target_base.trim().trim_start_matches("::");
    if !trimmed.contains("::") {
        if let Some(aliased) = local_uses.get(trimmed) {
            return aliased.clone();
        }
        return format!("{mod_path}::{trimmed}");
    }
    if let Some((first, rest)) = trimmed.split_once("::") {
        if matches!(first, "crate" | "self" | "super") {
            return resolve_use_target(crate_name, mod_path, false, trimmed);
        }
        if let Some(aliased) = local_uses.get(first) {
            return format!("{aliased}::{rest}");
        }
        if first == crate_name {
            return trimmed.to_string();
        }
    }
    format!("{mod_path}::{trimmed}")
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
            if ident == "self" {
                if !prefix.is_empty() {
                    let alias = prefix.rsplit("::").next().unwrap_or(prefix).to_string();
                    out.push((alias, prefix.to_string()));
                }
            } else {
                let target = if prefix.is_empty() {
                    ident.clone()
                } else {
                    format!("{prefix}::{ident}")
                };
                out.push((ident, target));
            }
        }
        UseTree::Rename(r) => {
            let orig = r.ident.to_string();
            let target = if orig == "self" && !prefix.is_empty() {
                prefix.to_string()
            } else if prefix.is_empty() {
                orig
            } else {
                format!("{prefix}::{orig}")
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
    cfg_out_only: bool,
    in_pub_mod: bool,
    state: &mut ExtractState<'_>,
) -> Result<(), String> {
    state.source_files.push(file_path.to_owned());
    let canon = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    let seen = if cfg_out_only {
        &mut *state.visited_cfg_out
    } else {
        &mut *state.visited
    };
    if !seen.insert(canon) {
        return Ok(());
    }
    let Ok(src) = fs::read_to_string(file_path) else {
        return Ok(());
    };
    let Ok(parsed) = syn::parse_file(&src) else {
        // Если файл содержит макро-конструкции, не ломаем весь экстрактор.
        return Ok(());
    };

    let file_cfg_out = cfg_out_only || eval_cfg_attrs(&parsed.attrs, state.cfg) == CfgVal::False;
    if !file_cfg_out && in_pub_mod {
        state.pub_mod_paths.insert(mod_path.to_string());
    }

    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));
    let mod_stem = file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let sub_dir = if mod_path == state.crate_name || mod_stem == "lib" || mod_stem == "mod" {
        base_dir.to_path_buf()
    } else {
        base_dir.join(mod_stem)
    };

    extract_items(
        &parsed.items,
        mod_path,
        base_dir,
        &sub_dir,
        file_cfg_out,
        in_pub_mod,
        state,
    )
}

fn extract_items(
    items: &[Item],
    mod_path: &str,
    base_dir: &Path,
    sub_dir: &Path,
    cfg_out_only: bool,
    in_pub_mod: bool,
    state: &mut ExtractState<'_>,
) -> Result<(), String> {
    if !cfg_out_only && in_pub_mod {
        state.pub_mod_paths.insert(mod_path.to_string());
    }

    let mut local_uses: HashMap<String, String> = HashMap::new();
    for item in items {
        if let Item::Use(u) = item
            && eval_cfg_attrs(&u.attrs, state.cfg) != CfgVal::False
        {
            let mut pairs = Vec::new();
            collect_use_tree("", &u.tree, &mut pairs);
            for (alias, target) in pairs {
                if alias != "*" {
                    let resolved = resolve_use_target(
                        state.crate_name,
                        mod_path,
                        u.leading_colon.is_some(),
                        &target,
                    );
                    local_uses.insert(alias, resolved);
                }
            }
        }
    }

    for item in items {
        match item {
            Item::Fn(ItemFn {
                attrs, vis, sig, ..
            }) if is_pub(vis) => {
                let item_cfg_out =
                    cfg_out_only || eval_cfg_attrs(attrs, state.cfg) == CfgVal::False;
                if item_cfg_out {
                    if in_pub_mod {
                        state
                            .raw_cfg_out_fns
                            .insert(format!("{mod_path}::{}", sig.ident));
                    }
                } else {
                    state.all_fns.push(fn_from_sig(
                        mod_path,
                        sig,
                        matches!(sig.safety, syn::Safety::Unsafe(_)),
                    ));
                }
            }
            Item::Struct(ItemStruct {
                vis,
                attrs,
                ident,
                generics,
                fields,
                ..
            }) if is_pub(vis) => {
                if cfg_out_only || eval_cfg_attrs(attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                let name = ident.to_string();
                let fpath = format!("{mod_path}::{name}");
                let mut flds = Vec::new();
                if let Fields::Named(named) = fields {
                    for f in &named.named {
                        if eval_cfg_attrs(&f.attrs, state.cfg) == CfgVal::False {
                            continue;
                        }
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
                let idx = state.all_structs.len();
                state.struct_idx.insert(fpath.clone(), idx);
                state.all_structs.push(RustStructMeta {
                    path: fpath,
                    name,
                    generics: extract_generics(generics),
                    fields: flds,
                    is_copy: has_copy_derive(attrs, state.cfg),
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
                if cfg_out_only || eval_cfg_attrs(attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                let name = ident.to_string();
                let fpath = format!("{mod_path}::{name}");
                let mut vars = Vec::new();
                for v in variants {
                    if eval_cfg_attrs(&v.attrs, state.cfg) == CfgVal::False {
                        continue;
                    }
                    let mut vfields = Vec::new();
                    match &v.fields {
                        Fields::Unit => {}
                        Fields::Unnamed(un) => {
                            for f in &un.unnamed {
                                if eval_cfg_attrs(&f.attrs, state.cfg) != CfgVal::False {
                                    vfields.push(type_to_clean_string(&f.ty));
                                }
                            }
                        }
                        Fields::Named(nm) => {
                            for f in &nm.named {
                                if eval_cfg_attrs(&f.attrs, state.cfg) != CfgVal::False {
                                    vfields.push(type_to_clean_string(&f.ty));
                                }
                            }
                        }
                    }
                    vars.push(RustVariantMeta {
                        name: v.ident.to_string(),
                        fields: vfields,
                    });
                }
                let idx = state.all_enums.len();
                state.enum_idx.insert(fpath.clone(), idx);
                state.all_enums.push(RustEnumMeta {
                    path: fpath,
                    name,
                    generics: extract_generics(generics),
                    variants: vars,
                    is_copy: has_copy_derive(attrs, state.cfg),
                    is_send_sync: true,
                    methods: Vec::new(),
                });
            }
            Item::Impl(ItemImpl {
                attrs,
                self_ty,
                items: impl_items,
                trait_,
                unsafety,
                ..
            }) => {
                let impl_cfg_out =
                    cfg_out_only || eval_cfg_attrs(attrs, state.cfg) == CfgVal::False;
                let target = type_to_clean_string(self_ty);
                let target_base = target
                    .split('<')
                    .next()
                    .unwrap_or(&target)
                    .trim()
                    .to_string();
                let target_full =
                    resolve_impl_target(state.crate_name, mod_path, &target_base, &local_uses);
                let mut methods = Vec::new();
                for ii in impl_items {
                    if let syn::ImplItem::Fn(m) = ii
                        && (trait_.is_some() || is_pub(&m.vis))
                    {
                        let method_cfg_out =
                            impl_cfg_out || eval_cfg_attrs(&m.attrs, state.cfg) == CfgVal::False;
                        if method_cfg_out {
                            if trait_.is_none() {
                                state
                                    .raw_cfg_out_fns
                                    .insert(format!("{target_full}::{}", m.sig.ident));
                            }
                        } else {
                            methods.push(fn_from_sig(
                                &target_full,
                                &m.sig,
                                unsafety.is_some()
                                    || matches!(m.sig.safety, syn::Safety::Unsafe(_)),
                            ));
                        }
                    }
                }
                if !methods.is_empty() {
                    state.pending_impls.push((target_full, methods));
                }
            }
            Item::Trait(ItemTrait {
                attrs,
                vis,
                ident,
                items: trait_items,
                ..
            }) if is_pub(vis) => {
                if cfg_out_only || eval_cfg_attrs(attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                let name = ident.to_string();
                let tpath = format!("{mod_path}::{name}");
                let mut methods = Vec::new();
                for ti in trait_items {
                    if let TraitItem::Fn(TraitItemFn { attrs, sig, .. }) = ti
                        && eval_cfg_attrs(attrs, state.cfg) != CfgVal::False
                    {
                        methods.push(fn_from_sig(
                            &tpath,
                            sig,
                            matches!(sig.safety, syn::Safety::Unsafe(_)),
                        ));
                    }
                }
                state.all_traits.push(RustTraitMeta {
                    path: tpath,
                    name,
                    methods,
                });
            }
            Item::Type(t) if is_pub(&t.vis) => {
                if cfg_out_only || eval_cfg_attrs(&t.attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                state.all_type_aliases.push((
                    format!("{mod_path}::{}", t.ident),
                    type_to_clean_string(&t.ty),
                ));
            }
            Item::Const(c) if is_pub(&c.vis) => {
                if cfg_out_only || eval_cfg_attrs(&c.attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                state.all_consts.push((
                    format!("{mod_path}::{}", c.ident),
                    type_to_clean_string(&c.ty),
                ));
            }
            Item::Macro(mac) => {
                if cfg_out_only || eval_cfg_attrs(&mac.attrs, state.cfg) == CfgVal::False {
                    continue;
                }
                if let Some(id) = &mac.ident
                    && mac.attrs.iter().any(|a| a.path().is_ident("macro_export"))
                {
                    state.macros.push(format!("{id}!"));
                }
            }
            Item::Use(u) if is_pub(&u.vis) => {
                let use_cfg_out =
                    cfg_out_only || eval_cfg_attrs(&u.attrs, state.cfg) == CfgVal::False;
                let mut pairs = Vec::new();
                collect_use_tree("", &u.tree, &mut pairs);
                for (alias, target) in pairs {
                    if use_cfg_out {
                        if alias != "*" && in_pub_mod {
                            state.raw_cfg_out_fns.insert(format!("{mod_path}::{alias}"));
                        }
                        continue;
                    }
                    if alias == "*" && in_pub_mod {
                        state.active_glob_mods.insert(mod_path.to_string());
                    }
                    let resolved = resolve_use_target(
                        state.crate_name,
                        mod_path,
                        u.leading_colon.is_some(),
                        &target,
                    );
                    state
                        .all_reexports
                        .push((format!("{mod_path}::{alias}"), resolved));
                }
            }
            Item::Mod(m) => {
                let mod_cfg_out =
                    cfg_out_only || eval_cfg_attrs(&m.attrs, state.cfg) == CfgVal::False;
                let next_pub = in_pub_mod && is_pub(&m.vis);
                let next_path = format!("{mod_path}::{}", m.ident);
                if let Some((_, inline)) = &m.content {
                    let next_sub = sub_dir.join(m.ident.to_string());
                    extract_items(
                        inline,
                        &next_path,
                        base_dir,
                        &next_sub,
                        mod_cfg_out,
                        next_pub,
                        state,
                    )?;
                } else {
                    let target_file = if let Some(custom_rel) = extract_path_attr(&m.attrs) {
                        let via_sub = sub_dir.join(&custom_rel);
                        if via_sub.is_file() {
                            via_sub
                        } else {
                            base_dir.join(&custom_rel)
                        }
                    } else {
                        let direct = sub_dir.join(format!("{}.rs", m.ident));
                        let nested = sub_dir.join(m.ident.to_string()).join("mod.rs");
                        state.source_files.push(direct.clone());
                        if direct.is_file() { direct } else { nested }
                    };
                    extract_module_file(&target_file, &next_path, mod_cfg_out, next_pub, state)?;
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
    fn cache_tracks_custom_root_and_external_module() {
        let tmp = std::env::temp_dir().join(format!("aoc-meta-root-{}", std::process::id()));
        fs::create_dir_all(tmp.join("src")).unwrap();
        let entry = tmp.join("custom.rs");
        let module = tmp.join("external.rs");
        let cache = tmp.join("cache");
        fs::write(&entry, "pub mod external;").unwrap();
        fs::write(&module, "pub fn test(_:i32) {}").unwrap();
        let get = || {
            extract_with_cache_for_cfg(
                "demo",
                &tmp,
                Some(&cache),
                &CfgContext::host(),
                Some(&entry),
            )
            .unwrap()
        };
        let first = get();
        assert_eq!(first.fns.len(), 1);
        fs::write(&module, "pub fn test(_:i32,_:i32) {}").unwrap();
        assert_eq!(get().fns[0].params.len(), 2);
        fs::write(&entry, "pub fn changed() {}").unwrap();
        assert_eq!(get().fns[0].name, "changed");
        fs::remove_dir_all(tmp).unwrap();
    }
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
        let with_build = parse_cached_crate_semver("toml-1.1.8+spec-1.1.0", "toml", "toml")
            .expect("SemVer build metadata should parse");
        assert_eq!(
            (
                with_build.major,
                with_build.minor,
                with_build.patch,
                with_build.is_stable
            ),
            (1, 1, 8, true)
        );
        let pre_with_build = parse_cached_crate_semver("foo-1.0.0-rc.1+build.42", "foo", "foo")
            .expect("SemVer prerelease + build metadata should parse");
        assert!(!pre_with_build.is_stable);
        assert!(stable > pre_with_build);
        assert!(parse_cached_crate_semver("foo-1.0.0+", "foo", "foo").is_none());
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

    #[test]
    fn cfg_evaluation_filters_target_features_test_and_keeps_unknown_cfgs() {
        let tmp =
            std::env::temp_dir().join(format!("aoclang-rustmeta-cfg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(
            tmp.join("src/lib.rs"),
            r#"
#[cfg(target_os = "linux")]
pub fn linux_only(x: i64) -> i64 { x }

#[cfg(target_os = "macos")]
pub fn macos_only(x: i64) -> i64 { x }

#[cfg(target_os = "linux")]
pub fn platform_sig(x: i64) -> i64 { x }

#[cfg(target_os = "macos")]
pub fn platform_sig(x: &i64) -> i64 { *x }

#[cfg(all(unix, not(target_os = "linux")))]
pub fn non_linux_unix() -> i64 { 1 }

#[cfg(any(target_arch = "aarch64", target_arch = "wasm32"))]
pub fn arm_or_wasm() -> i64 { 2 }

#[cfg(feature = "extra")]
pub fn with_extra() -> i64 { 3 }

#[cfg(test)]
pub fn test_helper() -> i64 { 4 }

#[cfg(custom_build_rs_flag)]
pub fn unknown_build_cfg() -> i64 { 5 }

#[cfg(all(target_os = "windows", custom_build_rs_flag))]
pub fn windows_and_unknown() -> i64 { 6 }

#[cfg(target_os = "linux")]
#[path = "sys_linux.rs"]
pub mod sys;

#[cfg(target_os = "macos")]
#[path = "sys_macos.rs"]
pub mod sys;

#[cfg(target_os = "linux")]
mod priv_linux { pub fn reexp() {} }
#[cfg(target_os = "macos")]
mod priv_macos { pub fn reexp() {} }
#[cfg(target_os = "linux")]
pub use priv_linux::reexp;
#[cfg(target_os = "macos")]
pub use priv_macos::reexp;
"#,
        )
        .unwrap();
        fs::write(
            tmp.join("src/sys_linux.rs"),
            "pub fn sys_call() -> i64 { 10 }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("src/sys_macos.rs"),
            "pub fn sys_call(a: &i64) -> i64 { *a }\n",
        )
        .unwrap();

        let mac_cfg = CfgContext::from_target_parts(
            "macos",
            "aarch64",
            "unix",
            "",
            64,
            Some(BTreeSet::from(["default".to_string()])),
        );
        let mac_meta =
            extract_from_src_dir_for_cfg("demo", &tmp.join("src"), &mac_cfg, None).unwrap();

        let names: Vec<&str> = mac_meta.fns.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"macos_only"), "{names:?}");
        assert!(names.contains(&"non_linux_unix"), "{names:?}");
        assert!(names.contains(&"arm_or_wasm"), "{names:?}");
        assert!(names.contains(&"unknown_build_cfg"), "{names:?}");
        assert!(!names.contains(&"linux_only"), "{names:?}");
        assert!(!names.contains(&"with_extra"), "{names:?}");
        assert!(!names.contains(&"test_helper"), "{names:?}");
        assert!(!names.contains(&"windows_and_unknown"), "{names:?}");

        let sig = mac_meta
            .fns
            .iter()
            .find(|f| f.path == "demo::platform_sig")
            .expect("macos platform_sig");
        assert_eq!(sig.params[0].ty, "&i64");
        assert!(
            !mac_meta.cfg_out_fns.contains("demo::platform_sig"),
            "active sibling overrides cfg_out: {:?}",
            mac_meta.cfg_out_fns
        );
        assert!(
            !mac_meta.cfg_out_fns.contains("demo::reexp"),
            "active private-mod reexport overrides cfg_out: {:?}",
            mac_meta.cfg_out_fns
        );
        assert!(
            mac_meta.cfg_out_fns.contains("demo::linux_only"),
            "{:?}",
            mac_meta.cfg_out_fns
        );
        assert!(
            mac_meta.cfg_out_fns.contains("demo::with_extra"),
            "{:?}",
            mac_meta.cfg_out_fns
        );
        let sys_fn = mac_meta
            .fns
            .iter()
            .find(|f| f.path == "demo::sys::sys_call")
            .expect("macos #[path] sys_call");
        assert_eq!(sys_fn.params.len(), 1);

        // Cache keys must separate different targets/features.
        let cache = tmp.join("cache");
        let linux_cfg = CfgContext::from_target_parts(
            "linux",
            "x86_64",
            "unix",
            "gnu",
            64,
            Some(BTreeSet::from(["extra".to_string()])),
        );
        let m1 = extract_with_cache_for_cfg("demo", &tmp, Some(&cache), &mac_cfg, None).unwrap();
        let m2 = extract_with_cache_for_cfg("demo", &tmp, Some(&cache), &linux_cfg, None).unwrap();
        assert_ne!(m1.source_hash, m2.source_hash);
        assert!(m2.fns.iter().any(|f| f.name == "linux_only"));
        assert!(m2.fns.iter().any(|f| f.name == "with_extra"));
        assert!(!m2.fns.iter().any(|f| f.name == "macos_only"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn custom_lib_entry_path_extracts_api() {
        let tmp = std::env::temp_dir().join(format!(
            "aoclang-rustmeta-custom-lib-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        let custom = tmp.join("src/custom_entry.rs");
        fs::write(&custom, "pub fn custom_fn(v: i64) -> i64 { v }\n").unwrap();
        let meta = extract_with_cache_for_cfg(
            "custom_crate",
            &tmp,
            None,
            &CfgContext::host(),
            Some(&custom),
        )
        .unwrap();
        assert!(meta.fns.iter().any(|f| f.path == "custom_crate::custom_fn"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_traversal_crate_names_in_extract_cache() {
        let tmp =
            std::env::temp_dir().join(format!("aoclang-rustmeta-traversal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(tmp.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
        for bad in ["../evil", "a/b", "a\\b", "", "foo.bar"] {
            assert!(
                extract_with_cache_for_cfg(bad, &tmp, Some(&tmp), &CfgContext::host(), None)
                    .is_err(),
                "must reject invalid crate name `{bad}`"
            );
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extracts_private_mod_reexports_globs_multihop_and_disambiguates_impls() {
        let tmp = std::env::temp_dir().join(format!(
            "aoclang-rustmeta-reexp-impl-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(
            tmp.join("src/lib.rs"),
            r#"
mod inner {
    pub fn secret(x: &i64) -> i64 { *x }
    pub fn hidden_priv_only() {}
    pub struct Boxed { pub v: i64 }
    impl Boxed {
        pub fn new(v: i64) -> Self { Self { v } }
        pub fn danger(&self) -> i64 { self.v }
    }
}
pub use inner::secret;
pub use inner::Boxed;

pub mod a {
    pub struct Item;
    impl Item {
        pub fn fa(&self) {}
    }
    pub fn orig(x: i64) -> i64 { x }
}
pub mod b {
    pub struct Item;
    impl Item {
        pub fn fb(&self) {}
    }
    impl crate::a::Item {
        pub fn fq(&self) {}
    }
    pub use super::a::orig as step1;
}
pub use a::*;
pub use b::step1 as step2;

pub mod sub {
    pub fn ping() {}
}
pub mod reexp_self {
    pub use super::sub::{self};
    pub use super::sub::{self as renamed_sub};
}
"#,
        )
        .unwrap();

        let meta = extract_from_src_dir("mydep", &tmp.join("src")).unwrap();
        // #57: private module reexport materialized, hidden fn not leaked
        assert!(meta.fns.iter().any(|f| f.path == "mydep::secret"));
        assert!(
            !meta.fns.iter().any(|f| f.path.contains("hidden_priv_only")),
            "{:?}",
            meta.fns
        );
        let boxed = meta
            .structs
            .iter()
            .find(|s| s.path == "mydep::Boxed")
            .expect("reexported Boxed");
        assert!(boxed.methods.iter().any(|m| m.path == "mydep::Boxed::new"));
        assert!(
            boxed
                .methods
                .iter()
                .any(|m| m.path == "mydep::Boxed::danger")
        );
        // #57: glob & multi-hop reexport
        assert!(meta.fns.iter().any(|f| f.path == "mydep::orig"));
        assert!(meta.fns.iter().any(|f| f.path == "mydep::step2"));

        // #126: duplicate Item in different modules + qualified crate::a::Item impl
        let item_a = meta
            .structs
            .iter()
            .find(|s| s.path == "mydep::a::Item")
            .expect("a::Item");
        let a_methods: Vec<&str> = item_a.methods.iter().map(|m| m.path.as_str()).collect();
        assert!(a_methods.contains(&"mydep::a::Item::fa"), "{a_methods:?}");
        assert!(a_methods.contains(&"mydep::a::Item::fq"), "{a_methods:?}");
        assert!(
            !a_methods.iter().any(|m| m.ends_with("::fb")),
            "{a_methods:?}"
        );

        let item_b = meta
            .structs
            .iter()
            .find(|s| s.path == "mydep::b::Item")
            .expect("b::Item");
        let b_methods: Vec<&str> = item_b.methods.iter().map(|m| m.path.as_str()).collect();
        assert!(b_methods.contains(&"mydep::b::Item::fb"), "{b_methods:?}");
        assert!(
            !b_methods.iter().any(|m| m.ends_with("::fa")),
            "{b_methods:?}"
        );

        // #127: {self} in UseTree must not emit `::self`
        assert!(
            !meta
                .reexports
                .iter()
                .any(|(a, t)| a.ends_with("::self") || t.ends_with("::self")),
            "{:?}",
            meta.reexports
        );
        assert!(
            meta.reexports.contains(&(
                "mydep::reexp_self::sub".to_string(),
                "mydep::sub".to_string()
            )),
            "{:?}",
            meta.reexports
        );
        assert!(
            meta.reexports.contains(&(
                "mydep::reexp_self::renamed_sub".to_string(),
                "mydep::sub".to_string()
            )),
            "{:?}",
            meta.reexports
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn copy_derive_and_receiver_classification_avoid_string_heuristics() {
        let tmp =
            std::env::temp_dir().join(format!("aoclang-rustmeta-copy-recv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(
            tmp.join("src/lib.rs"),
            r#"
#[derive(NoCopy, ZeroCopy)]
pub struct FakeCopy { pub x: i32 }

#[derive(Clone, Copy)]
pub struct RealCopy { pub x: i32 }

#[derive(core::marker::Copy, Clone)]
pub struct PathCopy { pub x: i32 }

#[cfg_attr(target_os = "macos", derive(NoCopy))]
pub struct CfgFakeCopy { pub x: i32 }

pub struct RecvProbe;
impl RecvProbe {
    pub fn by_ref_attr(#[allow(unused)] &self) -> i32 { 1 }
    pub fn by_mut_attr(#[allow(unused)] &mut self) -> i32 { 2 }
    pub fn by_pinned(self: std::pin::Pin<&mut Self>) -> i32 { 3 }
    pub fn by_val(self) -> i32 { 4 }
}
"#,
        )
        .unwrap();

        let mac_cfg = CfgContext::from_target_parts("macos", "aarch64", "unix", "", 64, None);
        let meta = extract_from_src_dir_for_cfg("demo", &tmp.join("src"), &mac_cfg, None).unwrap();

        let is_copy = |name: &str| {
            meta.structs
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .is_copy
        };
        assert!(!is_copy("FakeCopy"), "NoCopy/ZeroCopy must not be Copy");
        assert!(is_copy("RealCopy"));
        assert!(is_copy("PathCopy"));
        assert!(!is_copy("CfgFakeCopy"), "cfg_attr NoCopy must not be Copy");

        let probe = meta.structs.iter().find(|s| s.name == "RecvProbe").unwrap();
        let recv_ty = |mname: &str| {
            let m = probe.methods.iter().find(|m| m.name == mname).unwrap();
            (m.params[0].ty.clone(), m.params[0].is_mut_self)
        };
        assert_eq!(recv_ty("by_ref_attr"), ("&Self".to_string(), false));
        assert_eq!(recv_ty("by_mut_attr"), ("&mut Self".to_string(), true));
        assert_eq!(
            recv_ty("by_pinned"),
            ("std::pin::Pin<&mut Self>".to_string(), false)
        );
        assert_eq!(recv_ty("by_val"), ("Self".to_string(), false));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cargo_check_json_uses_manifest_path_for_custom_lib_path() {
        let tmp = std::env::temp_dir().join(format!(
            "aoclang-rustmeta-custom-manifest-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let crate_dir = tmp.join("valid_dep");
        fs::create_dir_all(&crate_dir).unwrap();
        fs::write(
            crate_dir.join("Cargo.toml"),
            "[package]\nname = \"valid_dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\npath = \"custom_root.rs\"\n",
        )
        .unwrap();
        fs::write(
            crate_dir.join("custom_root.rs"),
            "pub fn ok() -> i32 { 1 }\n",
        )
        .unwrap();

        let paths = cargo_check_json_manifest_paths(&crate_dir.join("Cargo.toml"));
        assert!(
            paths
                .iter()
                .any(|p| p.canonicalize().ok() == crate_dir.canonicalize().ok()),
            "expected {}, got {:?}",
            crate_dir.display(),
            paths
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
