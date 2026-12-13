//! Метаданные модуля `.aocmeta`:
//! - таблица `pub`-символов (константы, функции, дженерики, структуры, перечисления, псевдонимы);
//! - канонические типы, `ParamMode`, `OwnershipMode`, эффекты модуля и layout-метаданные;
//! - компактный детерминированный JSON-сериализатор/парсер без внешних зависимостей и `ExternEnv`
//!   для независимого модульного вывода типов.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::types::{FuncTier, Type, TypeId};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleEffects {
    pub is_no_std: bool,
    pub uses_alloc: bool,
    pub uses_float: bool,
    pub can_panic: bool,
    pub is_unsafe: bool,
    pub is_async: bool,
    pub server_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericParamMeta {
    pub name: String,
    pub bounds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubParamMeta {
    pub name: String,
    pub canonical_type: String,
    pub ownership: String,
    pub param_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubFnMeta {
    pub name: String,
    pub generics: Vec<GenericParamMeta>,
    pub params: Vec<PubParamMeta>,
    pub ret: String,
    pub is_method_of: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubConstMeta {
    pub name: String,
    pub canonical_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubFieldMeta {
    pub name: String,
    pub is_pub: bool,
    pub canonical_type: String,
}

/// Максимальное допустимое выравнивание Rust (`2^29` байт).
pub const MAX_REPR_ALIGNMENT: usize = 1 << 29;

/// Вид объявления типа для валидации атрибутов `@repr(...)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReprTargetKind {
    Struct,
    Union,
    Bitfield,
    Enum,
    UnitEnum,
}

/// Выравнивание из аргументов `repr`, используемое и метаданными, и C-заголовком.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct ReprAlignment {
    pub packed: Option<usize>,
    pub aligned: Option<usize>,
}

fn parse_repr_alignment_arg(part: &str, prefix: &str) -> Option<Result<usize, ()>> {
    let inner = part.strip_prefix(prefix)?.strip_suffix(')')?.trim();
    match inner.parse::<usize>() {
        Ok(n) if n >= 1 && n.is_power_of_two() && n <= MAX_REPR_ALIGNMENT => Some(Ok(n)),
        _ => Some(Err(())),
    }
}

/// Проверяет все атрибуты `@repr(...)` объявления типа и возвращает извлечённое выравнивание.
pub fn validate_repr(
    kind: ReprTargetKind,
    attrs: &[crate::ast::Attr],
) -> Result<ReprAlignment, Vec<(u32, String)>> {
    let mut errors = Vec::new();
    let mut layout = ReprAlignment::default();
    let mut has_c = false;
    let mut has_rust = false;
    let mut has_transparent = false;
    let mut int_repr: Option<&str> = None;
    let mut last_repr_line = 1u32;
    let mut saw_bitfield_invalid = false;

    for attr in attrs {
        if attr.name != "repr" {
            continue;
        }
        last_repr_line = attr.line;
        if attr.args.is_empty() {
            errors.push((
                attr.line,
                "атрибут @repr требует хотя бы один аргумент".to_string(),
            ));
            continue;
        }
        for raw_arg in &attr.args {
            let part = raw_arg.trim();
            if kind == ReprTargetKind::Bitfield {
                match part {
                    "C" => has_c = true,
                    "transparent" => has_transparent = true,
                    _ => {
                        if !saw_bitfield_invalid {
                            saw_bitfield_invalid = true;
                            errors.push((
                                attr.line,
                                "bitfield наследует раскладку своей основы; допустимы @repr(C) и @repr(transparent)".to_string(),
                            ));
                        }
                    }
                }
                continue;
            }
            match part {
                "C" => has_c = true,
                "Rust" => has_rust = true,
                "transparent" => has_transparent = true,
                "packed" => {
                    if matches!(kind, ReprTargetKind::Enum | ReprTargetKind::UnitEnum) {
                        errors.push((
                            attr.line,
                            "@repr(packed) недопустим для перечисления (enum)".to_string(),
                        ));
                    } else {
                        layout.packed = Some(1);
                    }
                }
                "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64"
                | "i128" | "isize" => {
                    if !matches!(kind, ReprTargetKind::Enum | ReprTargetKind::UnitEnum) {
                        errors.push((
                            attr.line,
                            format!(
                                "целочисленное представление @repr({part}) допустимо только для перечисления (enum)"
                            ),
                        ));
                    } else if let Some(prev) = int_repr
                        && prev != part
                    {
                        errors.push((
                            attr.line,
                            format!(
                                "конфликтующие представления перечисления: «{prev}» и «{part}»"
                            ),
                        ));
                    } else {
                        int_repr = Some(part);
                    }
                }
                _ => {
                    if let Some(res) = parse_repr_alignment_arg(part, "packed(") {
                        if matches!(kind, ReprTargetKind::Enum | ReprTargetKind::UnitEnum) {
                            errors.push((
                                attr.line,
                                "@repr(packed) недопустим для перечисления (enum)".to_string(),
                            ));
                        } else {
                            match res {
                                Ok(n) => {
                                    layout.packed = Some(layout.packed.map_or(n, |p| p.min(n)));
                                }
                                Err(()) => errors.push((
                                    attr.line,
                                    format!(
                                        "некорректное значение выравнивания в @repr({part}): ожидается степень двойки от 1 до {MAX_REPR_ALIGNMENT}"
                                    ),
                                )),
                            }
                        }
                    } else if let Some(res) = parse_repr_alignment_arg(part, "align(") {
                        match res {
                            Ok(n) => {
                                layout.aligned = Some(layout.aligned.map_or(n, |a| a.max(n)));
                            }
                            Err(()) => errors.push((
                                attr.line,
                                format!(
                                    "некорректное значение выравнивания в @repr({part}): ожидается степень двойки от 1 до {MAX_REPR_ALIGNMENT}"
                                ),
                            )),
                        }
                    } else {
                        errors.push((
                            attr.line,
                            format!("неизвестный аргумент атрибута @repr: «{part}»"),
                        ));
                    }
                }
            }
        }
    }

    if layout.packed.is_some() && layout.aligned.is_some() {
        errors.push((
            last_repr_line,
            "конфликтующие атрибуты @repr: packed и align нельзя указывать вместе".to_string(),
        ));
    }
    if has_transparent
        && (has_c
            || has_rust
            || int_repr.is_some()
            || layout.packed.is_some()
            || layout.aligned.is_some())
    {
        errors.push((
            last_repr_line,
            "@repr(transparent) нельзя сочетать с другими аргументами @repr".to_string(),
        ));
    }
    if has_c && has_rust {
        errors.push((
            last_repr_line,
            "конфликтующие атрибуты @repr: C и Rust нельзя указывать вместе".to_string(),
        ));
    }
    if has_rust && int_repr.is_some() {
        errors.push((
            last_repr_line,
            "конфликтующие атрибуты @repr: Rust и целочисленное представление нельзя указывать вместе".to_string(),
        ));
    }
    if kind == ReprTargetKind::UnitEnum && has_c && int_repr.is_some() {
        errors.push((
            last_repr_line,
            "конфликтующие атрибуты @repr: для перечисления без полей нельзя сочетать C и целочисленное представление (E0566)".to_string(),
        ));
    }

    if errors.is_empty() {
        Ok(layout)
    } else {
        Err(errors)
    }
}

impl ReprAlignment {
    pub fn from_repr(repr: Option<&str>) -> Self {
        let mut layout = Self::default();
        for part in repr.unwrap_or_default().split(',').map(str::trim) {
            if part == "packed" {
                layout.packed = Some(1);
            } else if let Some(Ok(n)) = parse_repr_alignment_arg(part, "packed(") {
                layout.packed = Some(layout.packed.map_or(n, |p| p.min(n)));
            } else if let Some(Ok(n)) = parse_repr_alignment_arg(part, "align(") {
                layout.aligned = Some(layout.aligned.map_or(n, |p| p.max(n)));
            }
        }
        layout
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubStructMeta {
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<PubFieldMeta>,
    pub repr: Option<String>,
    pub derives: Vec<String>,
    pub size: Option<usize>,
    pub align: Option<usize>,
    pub is_union: bool,
    pub bitfield_backing: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubVariantMeta {
    pub name: String,
    pub kind: String,
    pub payload_types: Vec<String>,
    pub field_names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubEnumMeta {
    pub name: String,
    pub generics: Vec<String>,
    pub variants: Vec<PubVariantMeta>,
    pub repr: Option<String>,
    pub derives: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PubTypeAliasMeta {
    pub name: String,
    pub generics: Vec<String>,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeLayoutMeta {
    pub name: String,
    pub size: Option<usize>,
    pub align: Option<usize>,
    pub repr: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AocMeta {
    pub schema_version: u32,
    pub module_name: String,
    pub profile: String,
    pub effects: ModuleEffects,
    pub consts: Vec<PubConstMeta>,
    pub fns: Vec<PubFnMeta>,
    pub structs: Vec<PubStructMeta>,
    pub enums: Vec<PubEnumMeta>,
    pub type_aliases: Vec<PubTypeAliasMeta>,
    pub layouts: Vec<TypeLayoutMeta>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternFnMeta {
    pub path: String,
    pub params: Vec<String>,
    pub ret: String,
    pub is_unsafe: bool,
    pub is_async: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternStructMeta {
    pub path: String,
    pub is_copy: bool,
    pub is_send_sync: bool,
    pub fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ExternCrateMeta {
    pub crate_name: String,
    pub fns: Vec<ExternFnMeta>,
    pub structs: Vec<ExternStructMeta>,
    pub macros: Vec<String>,
    pub traits: Vec<String>,
    pub cfg_out_fns: BTreeSet<String>,
}

/// Внешнее read-only окружение зависимостей для модульной проверки типов.
#[derive(Clone, Debug, Default)]
pub struct ExternEnv {
    pub modules: BTreeMap<String, AocMeta>,
}

impl ExternEnv {
    pub fn insert(&mut self, name: impl Into<String>, meta: AocMeta) {
        self.modules.insert(name.into(), meta);
    }

    pub fn from_json_entries<'a>(
        entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, String> {
        let mut env = Self::default();
        for (name, json) in entries {
            env.insert(name, AocMeta::from_json(json)?);
        }
        Ok(env)
    }
}

/// Каноническое строковое представление `Type` для `.aocmeta`.
pub fn canonical_type_str(ty: &Type, type_names: &HashMap<TypeId, String>) -> String {
    match ty {
        Type::Int => "i64".to_string(),
        Type::I8 => "i8".to_string(),
        Type::I16 => "i16".to_string(),
        Type::I32 => "i32".to_string(),
        Type::I128 => "i128".to_string(),
        Type::Isize => "isize".to_string(),
        Type::U8 => "u8".to_string(),
        Type::U16 => "u16".to_string(),
        Type::U32 => "u32".to_string(),
        Type::U64 => "u64".to_string(),
        Type::U128 => "u128".to_string(),
        Type::Usize => "usize".to_string(),
        Type::Float => "f64".to_string(),
        Type::F32 => "f32".to_string(),
        Type::Bool => "bool".to_string(),
        Type::Char => "char".to_string(),
        Type::Str => "str".to_string(),
        Type::Bytes => "Bytes".to_string(),
        Type::Slice { elem, mutable } => {
            if *mutable {
                format!("&mut [{}]", canonical_type_str(elem, type_names))
            } else {
                format!("&[{}]", canonical_type_str(elem, type_names))
            }
        }
        Type::StrSlice => "&str".to_string(),
        Type::Array { elem, len } => {
            format!("[{}; {len}]", canonical_type_str(elem, type_names))
        }
        Type::Grid => "Grid".to_string(),
        Type::RectIndex => "RectIndex".to_string(),
        Type::Bits => "Bits".to_string(),
        Type::VisScene => "VisScene".to_string(),
        Type::AABox(d) => format!("AABox<{d}>"),
        Type::Segment(d) => format!("Segment<{d}>"),
        Type::Ray(d) => format!("Ray<{d}>"),
        Type::Line(d) => format!("Line<{d}>"),
        Type::Ball(d) => format!("Ball<{d}>"),
        Type::Unit => "()".to_string(),
        Type::Never => "!".to_string(),
        Type::Null => "null".to_string(),
        Type::Error => "<error>".to_string(),
        Type::List(inner) => format!("List<{}>", canonical_type_str(inner, type_names)),
        Type::Set(inner) => format!("Set<{}>", canonical_type_str(inner, type_names)),
        Type::Dict(k, v) => format!(
            "Dict<{}, {}>",
            canonical_type_str(k, type_names),
            canonical_type_str(v, type_names)
        ),
        Type::Tuple(items) => format!(
            "({})",
            items
                .iter()
                .map(|t| canonical_type_str(t, type_names))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Type::Opt(inner) => format!("{}?", canonical_type_str(inner, type_names)),
        Type::Result(ok, err) => format!(
            "Result<{}, {}>",
            canonical_type_str(ok, type_names),
            canonical_type_str(err, type_names)
        ),
        Type::Ptr { mutable, inner } => {
            if *mutable {
                format!("*mut {}", canonical_type_str(inner, type_names))
            } else {
                format!("*const {}", canonical_type_str(inner, type_names))
            }
        }
        Type::NonNull(inner) => format!("NonNull<{}>", canonical_type_str(inner, type_names)),
        Type::CStr => "CStr".to_string(),
        Type::CString => "CString".to_string(),
        Type::Opaque(id) => type_names
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("Opaque#{id}")),
        Type::ForeignRust { path, args, .. } => {
            if args.is_empty() {
                path.clone()
            } else {
                format!(
                    "{path}<{}>",
                    args.iter()
                        .map(|a| canonical_type_str(a, type_names))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Type::Future(inner) => format!("Future<{}>", canonical_type_str(inner, type_names)),
        Type::Struct { id, args } | Type::Enum { id, args } => {
            let base = type_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("Type#{id}"));
            if args.is_empty() {
                base
            } else {
                format!(
                    "{base}<{}>",
                    args.iter()
                        .map(|t| canonical_type_str(t, type_names))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Type::Generic(n) => n.clone(),
        Type::Func { tier, params, ret } => {
            let prefix = match tier {
                FuncTier::FnPtr => "fn",
                FuncTier::Local => "LocalFn",
                FuncTier::Sync => "SyncFn",
                FuncTier::ExternC => "extern_c_fn",
            };
            format!(
                "{prefix}({}) -> {}",
                params
                    .iter()
                    .map(|p| canonical_type_str(p, type_names))
                    .collect::<Vec<_>>()
                    .join(", "),
                canonical_type_str(ret, type_names)
            )
        }
        Type::Var(v) => format!("?{v}"),
    }
}

pub fn estimated_primitive_layout(ty: &Type) -> Option<(usize, usize)> {
    estimated_primitive_layout_for_pointer_width(ty, 8)
}

pub fn estimated_primitive_layout_for_pointer_width(
    ty: &Type,
    pointer_width_bytes: usize,
) -> Option<(usize, usize)> {
    let ptr = pointer_width_bytes.max(1);
    match ty {
        Type::Unit => Some((0, 1)),
        Type::Bool | Type::I8 | Type::U8 => Some((1, 1)),
        Type::I16 | Type::U16 => Some((2, 2)),
        Type::I32 | Type::U32 | Type::F32 | Type::Char => Some((4, 4)),
        Type::Int | Type::U64 | Type::Float => Some((8, 8)),
        Type::Isize | Type::Usize | Type::Ptr { .. } | Type::NonNull(_) => Some((ptr, ptr)),
        Type::StrSlice => Some((ptr.saturating_mul(2), ptr)),
        Type::I128 | Type::U128 => Some((16, 16)),
        Type::Array { elem, len } => {
            let (s, a) = estimated_primitive_layout_for_pointer_width(elem, ptr)?;
            let stride = if s == 0 { 0 } else { s.div_ceil(a) * a };
            Some((stride.saturating_mul(*len), a))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- JSON-сериализация

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_opt_str(out: &mut String, s: Option<&str>) {
    match s {
        Some(v) => push_json_str(out, v),
        None => out.push_str("null"),
    }
}

fn push_opt_usize(out: &mut String, v: Option<usize>) {
    match v {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

fn push_str_slice(out: &mut String, xs: &[String]) {
    out.push('[');
    for (i, s) in xs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_str(out, s);
    }
    out.push(']');
}

impl AocMeta {
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push('{');
        let _ = write!(out, "\"schema_version\":{},", self.schema_version);
        out.push_str("\"module_name\":");
        push_json_str(&mut out, &self.module_name);
        out.push_str(",\"profile\":");
        push_json_str(&mut out, &self.profile);

        out.push_str(",\"effects\":{");
        let _ = write!(
            out,
            "\"is_no_std\":{},\"uses_alloc\":{},\"uses_float\":{},\"can_panic\":{},\"is_unsafe\":{},\"is_async\":{},\"server_only\":{}",
            self.effects.is_no_std,
            self.effects.uses_alloc,
            self.effects.uses_float,
            self.effects.can_panic,
            self.effects.is_unsafe,
            self.effects.is_async,
            self.effects.server_only,
        );
        out.push('}');

        out.push_str(",\"consts\":[");
        for (i, c) in self.consts.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &c.name);
            out.push_str(",\"canonical_type\":");
            push_json_str(&mut out, &c.canonical_type);
            out.push('}');
        }
        out.push(']');

        out.push_str(",\"fns\":[");
        for (i, f) in self.fns.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &f.name);
            out.push_str(",\"generics\":[");
            for (gi, g) in f.generics.iter().enumerate() {
                if gi > 0 {
                    out.push(',');
                }
                out.push_str("{\"name\":");
                push_json_str(&mut out, &g.name);
                out.push_str(",\"bounds\":");
                push_str_slice(&mut out, &g.bounds);
                out.push('}');
            }
            out.push_str("],\"params\":[");
            for (pi, p) in f.params.iter().enumerate() {
                if pi > 0 {
                    out.push(',');
                }
                out.push_str("{\"name\":");
                push_json_str(&mut out, &p.name);
                out.push_str(",\"canonical_type\":");
                push_json_str(&mut out, &p.canonical_type);
                out.push_str(",\"ownership\":");
                push_json_str(&mut out, &p.ownership);
                out.push_str(",\"param_mode\":");
                push_json_str(&mut out, &p.param_mode);
                out.push('}');
            }
            out.push_str("],\"ret\":");
            push_json_str(&mut out, &f.ret);
            out.push_str(",\"is_method_of\":");
            push_opt_str(&mut out, f.is_method_of.as_deref());
            out.push('}');
        }
        out.push(']');

        out.push_str(",\"structs\":[");
        for (i, s) in self.structs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &s.name);
            out.push_str(",\"generics\":");
            push_str_slice(&mut out, &s.generics);
            out.push_str(",\"fields\":[");
            for (fi, f) in s.fields.iter().enumerate() {
                if fi > 0 {
                    out.push(',');
                }
                out.push_str("{\"name\":");
                push_json_str(&mut out, &f.name);
                let _ = write!(out, ",\"is_pub\":{}", f.is_pub);
                out.push_str(",\"canonical_type\":");
                push_json_str(&mut out, &f.canonical_type);
                out.push('}');
            }
            out.push_str("],\"repr\":");
            push_opt_str(&mut out, s.repr.as_deref());
            out.push_str(",\"derives\":");
            push_str_slice(&mut out, &s.derives);
            out.push_str(",\"size\":");
            push_opt_usize(&mut out, s.size);
            out.push_str(",\"align\":");
            push_opt_usize(&mut out, s.align);
            let _ = write!(out, ",\"is_union\":{}", s.is_union);
            out.push_str(",\"bitfield_backing\":");
            push_opt_str(&mut out, s.bitfield_backing.as_deref());
            out.push('}');
        }
        out.push(']');

        out.push_str(",\"enums\":[");
        for (i, e) in self.enums.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &e.name);
            out.push_str(",\"generics\":");
            push_str_slice(&mut out, &e.generics);
            out.push_str(",\"variants\":[");
            for (vi, v) in e.variants.iter().enumerate() {
                if vi > 0 {
                    out.push(',');
                }
                out.push_str("{\"name\":");
                push_json_str(&mut out, &v.name);
                out.push_str(",\"kind\":");
                push_json_str(&mut out, &v.kind);
                out.push_str(",\"payload_types\":");
                push_str_slice(&mut out, &v.payload_types);
                out.push_str(",\"field_names\":");
                push_str_slice(&mut out, &v.field_names);
                out.push('}');
            }
            out.push_str("],\"repr\":");
            push_opt_str(&mut out, e.repr.as_deref());
            out.push_str(",\"derives\":");
            push_str_slice(&mut out, &e.derives);
            out.push('}');
        }
        out.push(']');

        out.push_str(",\"type_aliases\":[");
        for (i, a) in self.type_aliases.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &a.name);
            out.push_str(",\"generics\":");
            push_str_slice(&mut out, &a.generics);
            out.push_str(",\"target\":");
            push_json_str(&mut out, &a.target);
            out.push('}');
        }
        out.push(']');

        out.push_str(",\"layouts\":[");
        for (i, l) in self.layouts.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            push_json_str(&mut out, &l.name);
            out.push_str(",\"size\":");
            push_opt_usize(&mut out, l.size);
            out.push_str(",\"align\":");
            push_opt_usize(&mut out, l.align);
            out.push_str(",\"repr\":");
            push_json_str(&mut out, &l.repr);
            out.push('}');
        }
        out.push_str("]}");
        out
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut p = JsonParser {
            bytes: text.as_bytes(),
            pos: 0,
            depth: 0,
        };
        let root = p.parse_value()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err("лишние символы после JSON".to_string());
        }
        Self::from_json_value(&root)
    }

    fn from_json_value(v: &JsonVal) -> Result<Self, String> {
        let obj = v.as_obj()?;
        let eff = obj.get("effects").ok_or("missing effects")?.as_obj()?;
        let effects = ModuleEffects {
            is_no_std: eff.get("is_no_std").ok_or("is_no_std")?.as_bool()?,
            uses_alloc: eff.get("uses_alloc").ok_or("uses_alloc")?.as_bool()?,
            uses_float: eff.get("uses_float").ok_or("uses_float")?.as_bool()?,
            can_panic: eff.get("can_panic").ok_or("can_panic")?.as_bool()?,
            is_unsafe: eff.get("is_unsafe").ok_or("is_unsafe")?.as_bool()?,
            is_async: eff.get("is_async").ok_or("is_async")?.as_bool()?,
            server_only: eff.get("server_only").ok_or("server_only")?.as_bool()?,
        };
        let mut consts = Vec::new();
        for c in obj.get("consts").ok_or("consts")?.as_arr()? {
            let co = c.as_obj()?;
            consts.push(PubConstMeta {
                name: co.get("name").ok_or("name")?.as_str()?.to_string(),
                canonical_type: co
                    .get("canonical_type")
                    .ok_or("canonical_type")?
                    .as_str()?
                    .to_string(),
            });
        }
        let mut fns = Vec::new();
        for f in obj.get("fns").ok_or("fns")?.as_arr()? {
            let fo = f.as_obj()?;
            let mut generics = Vec::new();
            for g in fo.get("generics").ok_or("generics")?.as_arr()? {
                let go = g.as_obj()?;
                generics.push(GenericParamMeta {
                    name: go.get("name").ok_or("name")?.as_str()?.to_string(),
                    bounds: go
                        .get("bounds")
                        .ok_or("bounds")?
                        .as_arr()?
                        .iter()
                        .map(|x| x.as_str().map(str::to_string))
                        .collect::<Result<_, _>>()?,
                });
            }
            let mut params = Vec::new();
            for pm in fo.get("params").ok_or("params")?.as_arr()? {
                let po = pm.as_obj()?;
                params.push(PubParamMeta {
                    name: po.get("name").ok_or("name")?.as_str()?.to_string(),
                    canonical_type: po
                        .get("canonical_type")
                        .ok_or("canonical_type")?
                        .as_str()?
                        .to_string(),
                    ownership: po
                        .get("ownership")
                        .ok_or("ownership")?
                        .as_str()?
                        .to_string(),
                    param_mode: po
                        .get("param_mode")
                        .ok_or("param_mode")?
                        .as_str()?
                        .to_string(),
                });
            }
            fns.push(PubFnMeta {
                name: fo.get("name").ok_or("name")?.as_str()?.to_string(),
                generics,
                params,
                ret: fo.get("ret").ok_or("ret")?.as_str()?.to_string(),
                is_method_of: fo
                    .get("is_method_of")
                    .ok_or("is_method_of")?
                    .as_opt_str()?
                    .map(str::to_string),
            });
        }
        let mut structs = Vec::new();
        for s in obj.get("structs").ok_or("structs")?.as_arr()? {
            let so = s.as_obj()?;
            let mut fields = Vec::new();
            for f in so.get("fields").ok_or("fields")?.as_arr()? {
                let fo = f.as_obj()?;
                fields.push(PubFieldMeta {
                    name: fo.get("name").ok_or("name")?.as_str()?.to_string(),
                    is_pub: fo.get("is_pub").ok_or("is_pub")?.as_bool()?,
                    canonical_type: fo
                        .get("canonical_type")
                        .ok_or("canonical_type")?
                        .as_str()?
                        .to_string(),
                });
            }
            structs.push(PubStructMeta {
                name: so.get("name").ok_or("name")?.as_str()?.to_string(),
                generics: so
                    .get("generics")
                    .ok_or("generics")?
                    .as_arr()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Result<_, _>>()?,
                fields,
                repr: so
                    .get("repr")
                    .ok_or("repr")?
                    .as_opt_str()?
                    .map(str::to_string),
                derives: so
                    .get("derives")
                    .ok_or("derives")?
                    .as_arr()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Result<_, _>>()?,
                size: so.get("size").ok_or("size")?.as_opt_usize()?,
                align: so.get("align").ok_or("align")?.as_opt_usize()?,
                is_union: match so.get("is_union") {
                    Some(v) => v.as_bool()?,
                    None => false,
                },
                bitfield_backing: match so.get("bitfield_backing") {
                    Some(v) => v.as_opt_str()?.map(str::to_string),
                    None => None,
                },
            });
        }
        let mut enums = Vec::new();
        for e in obj.get("enums").ok_or("enums")?.as_arr()? {
            let eo = e.as_obj()?;
            let mut variants = Vec::new();
            for vr in eo.get("variants").ok_or("variants")?.as_arr()? {
                let vo = vr.as_obj()?;
                variants.push(PubVariantMeta {
                    name: vo.get("name").ok_or("name")?.as_str()?.to_string(),
                    kind: vo.get("kind").ok_or("kind")?.as_str()?.to_string(),
                    payload_types: vo
                        .get("payload_types")
                        .ok_or("payload_types")?
                        .as_arr()?
                        .iter()
                        .map(|x| x.as_str().map(str::to_string))
                        .collect::<Result<_, _>>()?,
                    field_names: vo
                        .get("field_names")
                        .ok_or("field_names")?
                        .as_arr()?
                        .iter()
                        .map(|x| x.as_str().map(str::to_string))
                        .collect::<Result<_, _>>()?,
                });
            }
            enums.push(PubEnumMeta {
                name: eo.get("name").ok_or("name")?.as_str()?.to_string(),
                generics: eo
                    .get("generics")
                    .ok_or("generics")?
                    .as_arr()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Result<_, _>>()?,
                variants,
                repr: eo
                    .get("repr")
                    .ok_or("repr")?
                    .as_opt_str()?
                    .map(str::to_string),
                derives: eo
                    .get("derives")
                    .ok_or("derives")?
                    .as_arr()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Result<_, _>>()?,
            });
        }
        let mut type_aliases = Vec::new();
        for a in obj.get("type_aliases").ok_or("type_aliases")?.as_arr()? {
            let ao = a.as_obj()?;
            type_aliases.push(PubTypeAliasMeta {
                name: ao.get("name").ok_or("name")?.as_str()?.to_string(),
                generics: ao
                    .get("generics")
                    .ok_or("generics")?
                    .as_arr()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string))
                    .collect::<Result<_, _>>()?,
                target: ao.get("target").ok_or("target")?.as_str()?.to_string(),
            });
        }
        let mut layouts = Vec::new();
        for l in obj.get("layouts").ok_or("layouts")?.as_arr()? {
            let lo = l.as_obj()?;
            layouts.push(TypeLayoutMeta {
                name: lo.get("name").ok_or("name")?.as_str()?.to_string(),
                size: lo.get("size").ok_or("size")?.as_opt_usize()?,
                align: lo.get("align").ok_or("align")?.as_opt_usize()?,
                repr: lo.get("repr").ok_or("repr")?.as_str()?.to_string(),
            });
        }
        Ok(Self {
            schema_version: obj
                .get("schema_version")
                .ok_or("schema_version")?
                .as_u32()?,
            module_name: obj
                .get("module_name")
                .ok_or("module_name")?
                .as_str()?
                .to_string(),
            profile: obj.get("profile").ok_or("profile")?.as_str()?.to_string(),
            effects,
            consts,
            fns,
            structs,
            enums,
            type_aliases,
            layouts,
        })
    }
}

enum JsonVal {
    Null,
    Bool(bool),
    Num(u64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_obj(&self) -> Result<&BTreeMap<String, JsonVal>, String> {
        match self {
            Self::Obj(m) => Ok(m),
            _ => Err("expected JSON object".to_string()),
        }
    }
    fn as_arr(&self) -> Result<&[JsonVal], String> {
        match self {
            Self::Arr(a) => Ok(a),
            _ => Err("expected JSON array".to_string()),
        }
    }
    fn as_str(&self) -> Result<&str, String> {
        match self {
            Self::Str(s) => Ok(s),
            _ => Err("expected JSON string".to_string()),
        }
    }
    fn as_opt_str(&self) -> Result<Option<&str>, String> {
        match self {
            Self::Null => Ok(None),
            Self::Str(s) => Ok(Some(s)),
            _ => Err("expected JSON string or null".to_string()),
        }
    }
    fn as_bool(&self) -> Result<bool, String> {
        match self {
            Self::Bool(b) => Ok(*b),
            _ => Err("expected JSON bool".to_string()),
        }
    }
    fn as_u32(&self) -> Result<u32, String> {
        match self {
            Self::Num(n) => u32::try_from(*n).map_err(|_| "u32 overflow".to_string()),
            _ => Err("expected JSON number".to_string()),
        }
    }
    fn as_opt_usize(&self) -> Result<Option<usize>, String> {
        match self {
            Self::Null => Ok(None),
            Self::Num(n) => usize::try_from(*n)
                .map(Some)
                .map_err(|_| "usize overflow".to_string()),
            _ => Err("expected JSON number or null".to_string()),
        }
    }
}

const MAX_JSON_DEPTH: usize = 64;

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Result<u8, String> {
        self.skip_ws();
        self.bytes
            .get(self.pos)
            .copied()
            .ok_or_else(|| "unexpected EOF in .aocmeta".to_string())
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        match self.peek()? {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => {
                self.expect_bytes(b"true")?;
                Ok(JsonVal::Bool(true))
            }
            b'f' => {
                self.expect_bytes(b"false")?;
                Ok(JsonVal::Bool(false))
            }
            b'n' => {
                self.expect_bytes(b"null")?;
                Ok(JsonVal::Null)
            }
            b'0'..=b'9' => self.parse_num().map(JsonVal::Num),
            other => Err(format!("unexpected byte '{}' in .aocmeta", other as char)),
        }
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err("invalid literal in .aocmeta".to_string())
        }
    }

    fn parse_num(&mut self) -> Result<u64, String> {
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        s.parse::<u64>().map_err(|e| e.to_string())
    }

    fn hex_unit(&mut self) -> Result<u16, String> {
        let hex = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or("short \\u escape")?;
        self.pos += 4;
        if !hex.iter().all(u8::is_ascii_hexdigit) {
            return Err("invalid unicode escape".to_string());
        }
        u16::from_str_radix(core::str::from_utf8(hex).map_err(|e| e.to_string())?, 16)
            .map_err(|e| e.to_string())
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or("unterminated escape in .aocmeta")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let head = self.hex_unit()?;
                        let mut code = u32::from(head);
                        if (0xd800..=0xdbff).contains(&head) {
                            if !self.bytes[self.pos..].starts_with(br"\u") {
                                return Err("unpaired high surrogate in .aocmeta".to_string());
                            }
                            self.pos += 2;
                            let tail = self.hex_unit()?;
                            if !(0xdc00..=0xdfff).contains(&tail) {
                                return Err("invalid low surrogate in .aocmeta".to_string());
                            }
                            code = 0x10000 + ((code - 0xd800) << 10) + u32::from(tail - 0xdc00);
                        }
                        let ch = char::from_u32(code).ok_or("invalid unicode escape")?;
                        out.push(ch);
                    }
                    _ => return Err("invalid escape in .aocmeta".to_string()),
                }
            } else {
                let start = self.pos - 1;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'"'
                    && self.bytes[self.pos] != b'\\'
                {
                    self.pos += 1;
                }
                let slice = core::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|e| e.to_string())?;
                out.push_str(slice);
            }
        }
        Err("unterminated string in .aocmeta".to_string())
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded in .aocmeta".to_string());
        }
        self.depth += 1;
        let res = self.parse_arr_inner();
        self.depth -= 1;
        res
    }

    fn parse_arr_inner(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        if self.peek()? == b']' {
            self.pos += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.parse_value()?);
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err("expected ',' or ']' in .aocmeta".to_string()),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded in .aocmeta".to_string());
        }
        self.depth += 1;
        let res = self.parse_obj_inner();
        self.depth -= 1;
        res
    }

    fn parse_obj_inner(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        if self.peek()? == b'}' {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            if self.peek()? != b'"' {
                return Err("expected string key in .aocmeta".to_string());
            }
            let k = self.parse_str()?;
            if self.peek()? != b':' {
                return Err("expected ':' in .aocmeta".to_string());
            }
            self.pos += 1;
            let v = self.parse_value()?;
            map.insert(k, v);
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                _ => return Err("expected ',' or '}' in .aocmeta".to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aocmeta_roundtrip_json() {
        let meta = AocMeta {
            schema_version: 1,
            module_name: "net".to_string(),
            profile: "core".to_string(),
            effects: ModuleEffects {
                is_no_std: false,
                uses_alloc: true,
                uses_float: false,
                can_panic: true,
                is_unsafe: false,
                is_async: false,
                server_only: false,
            },
            consts: vec![PubConstMeta {
                name: "PORT".to_string(),
                canonical_type: "u16".to_string(),
            }],
            fns: vec![PubFnMeta {
                name: "id".to_string(),
                generics: vec![GenericParamMeta {
                    name: "T".to_string(),
                    bounds: vec!["Clone".to_string(), "Ord".to_string()],
                }],
                params: vec![PubParamMeta {
                    name: "x".to_string(),
                    canonical_type: "T".to_string(),
                    ownership: "Default".to_string(),
                    param_mode: "Read".to_string(),
                }],
                ret: "T".to_string(),
                is_method_of: None,
            }],
            structs: vec![PubStructMeta {
                name: "Point".to_string(),
                generics: vec![],
                fields: vec![PubFieldMeta {
                    name: "x".to_string(),
                    is_pub: true,
                    canonical_type: "i32".to_string(),
                }],
                repr: Some("C".to_string()),
                derives: vec!["Clone".to_string(), "Debug".to_string()],
                size: Some(4),
                align: Some(4),
                is_union: false,
                bitfield_backing: None,
            }],
            enums: vec![],
            type_aliases: vec![],
            layouts: vec![TypeLayoutMeta {
                name: "Point".to_string(),
                size: Some(4),
                align: Some(4),
                repr: "C".to_string(),
            }],
        };
        let json = meta.to_json();
        let parsed = AocMeta::from_json(&json).expect("roundtrip parse");
        assert_eq!(parsed, meta);
    }

    #[test]
    fn validate_repr_rejects_invalid_and_conflicting_attributes() {
        let attr = |args: &[&str]| {
            vec![crate::ast::Attr {
                line: 1,
                name: "repr".to_string(),
                args: args.iter().map(|s| s.to_string()).collect(),
            }]
        };
        // Валидные формы
        assert_eq!(
            validate_repr(ReprTargetKind::Struct, &attr(&["C", "packed"])).unwrap(),
            ReprAlignment {
                packed: Some(1),
                aligned: None
            }
        );
        assert_eq!(
            validate_repr(ReprTargetKind::Struct, &attr(&["C", "packed(2)"])).unwrap(),
            ReprAlignment {
                packed: Some(2),
                aligned: None
            }
        );
        assert_eq!(
            validate_repr(ReprTargetKind::Struct, &attr(&["C", "align(4096)"])).unwrap(),
            ReprAlignment {
                packed: None,
                aligned: Some(4096)
            }
        );
        assert!(validate_repr(ReprTargetKind::Struct, &attr(&["align(536870912)"])).is_ok());
        assert!(validate_repr(ReprTargetKind::Enum, &attr(&["C", "u8"])).is_ok());
        assert!(validate_repr(ReprTargetKind::Bitfield, &attr(&["C"])).is_ok());
        assert!(validate_repr(ReprTargetKind::Bitfield, &attr(&["transparent"])).is_ok());

        // Некорректные значения выравнивания и конфликты
        for bad in [
            &["C", "packed(3)"][..],
            &["C", "align(3)"][..],
            &["C", "packed(0)"][..],
            &["C", "align(0)"][..],
            &["C", "packed(-2)"][..],
            &["C", "align(1073741824)"][..],
            &["C", "packed(abc)"][..],
            &[][..],
            &["C", "packed", "align(4)"][..],
            &["C", "transparent"][..],
            &["u8"][..],
            &["foo"][..],
        ] {
            assert!(
                validate_repr(ReprTargetKind::Struct, &attr(bad)).is_err(),
                "expected error for Struct @repr({bad:?})"
            );
        }
        assert!(validate_repr(ReprTargetKind::Enum, &attr(&["packed"])).is_err());
        assert!(validate_repr(ReprTargetKind::Enum, &attr(&["packed(2)"])).is_err());
        assert!(validate_repr(ReprTargetKind::Enum, &attr(&["u8", "u16"])).is_err());
        assert!(validate_repr(ReprTargetKind::Bitfield, &attr(&["C", "transparent"])).is_err());
        assert!(validate_repr(ReprTargetKind::Bitfield, &attr(&["packed"])).is_err());
    }
}
