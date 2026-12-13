//! Генерация Rust по синтаксическому дереву и результату вывода типов.
//!
//! Каждое выражение превращается в подготовку — строки операторов с отступом относительно строки
//! оператора, по временной переменной на каждый вызов, слева направо — и в итоговое выражение.
//! Итоговое выражение знает свою форму: «место» (переменная, элемент контейнера), «по ссылке»
//! и «по значению» (с копированием, когда тип некопируемый). Благодаря этому присваивание копирует,
//! а чтение не копирует лишнего. Данные (коллекции, методы, включения, стрелочные функции) — в `data`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use crate::ast::*;
use crate::infer::{
    Analysis, EnumVariantInfo, ParamMode, ROOT_MODULE_ID, ResolvedRef, Scope, is_lambda, rust_ident,
};
use crate::module_graph::LoadedModule;
use crate::types::{FuncTier, Type, TypeId};
use crate::{CompileOptions, CompileProfile, EntryMode, OverflowPolicy};

mod data;
mod dataset;
mod geom;
#[cfg(test)]
mod tests;
mod vis;
mod web;

/// Сгенерированный код не обязан быть безупречным для rustc: переменные объявлены заранее,
/// поэтому часть присваиваний «не используется», а имена пользователя могут нарушать змеиный регистр.
// arithmetic_overflow проверяет константы до запуска. Сами проверки операций
// CargoDefault должны зависеть от overflow-checks выбранного профиля Rust.
const ALLOW: &str = "#[allow(unused_mut, unused_variables, unused_assignments, unused_parens, \
     unused_braces, unreachable_code, non_snake_case, dead_code, arithmetic_overflow, clippy::all)]";

const INDENT: &str = "    ";

/// Сгенерированный код программы `name`.
pub fn generate(name: &str, program: &Program, analysis: &Analysis) -> String {
    generate_with_options(name, program, analysis, &CompileOptions::aoc_default(), &[])
}

/// Сгенерированный код программы `name` с учётом профиля, режима точки входа и графа модулей.
pub fn generate_with_options(
    name: &str,
    program: &Program,
    analysis: &Analysis,
    opts: &CompileOptions,
    modules: &[LoadedModule],
) -> String {
    generate_with_options_and_map(name, program, analysis, opts, modules, "src/main.rs").0
}

/// То же, что [`generate_with_options`], с одновременной сборкой спан-карты `.aocmap`.
pub fn generate_with_options_and_map(
    name: &str,
    program: &Program,
    analysis: &Analysis,
    opts: &CompileOptions,
    modules: &[LoadedModule],
    rs_file: &str,
) -> (String, String) {
    generate_with_options_and_map_with_entry(
        name, program, analysis, opts, modules, rs_file, "main.aoc",
    )
}

/// Вариант [`generate_with_options_and_map`] с явным именем исходного `.aoc`-файла.
pub fn generate_with_options_and_map_with_entry(
    name: &str,
    program: &Program,
    analysis: &Analysis,
    opts: &CompileOptions,
    modules: &[LoadedModule],
    rs_file: &str,
    aoc_file: &str,
) -> (String, String) {
    let mut generator = Gen::new(program, analysis, opts, modules, rs_file, aoc_file);
    generator.module(name);
    let aocmap_json = generator.aocmap.to_json();
    (generator.out, aocmap_json)
}

/// Строка подготовки: отступ относительно строки оператора и текст.
#[derive(Clone, Debug)]
struct Line(usize, String);

fn stmt_line(text: impl Into<String>) -> Line {
    Line(0, text.into())
}

fn deep(level: usize, text: impl Into<String>) -> Line {
    Line(level, text.into())
}

/// Строки подготовки на `by` уровней глубже.
fn shift(mut pre: Vec<Line>, by: usize) -> Vec<Line> {
    for Line(rel, _) in &mut pre {
        *rel += by;
    }
    pre
}

fn is_temp_ident(s: &str) -> bool {
    s.strip_prefix("__t")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn is_rust_quoted(s: &str, quote: u8) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != quote || bytes[bytes.len() - 1] != quote {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() - 1 {
        if bytes[i] == b'\\' {
            i += 2;
            if i > bytes.len() - 1 {
                return false;
            }
        } else if bytes[i] == quote {
            return false;
        } else {
            i += 1;
        }
    }
    true
}

fn is_numeric_literal(s: &str) -> bool {
    let body = [
        "i128", "u128", "isize", "usize", "i64", "u64", "i32", "u32", "i16", "u16", "i8", "u8",
        "f64", "f32",
    ]
    .iter()
    .find_map(|sfx| s.strip_suffix(sfx));
    let Some(body) = body else {
        return false;
    };
    let body = body.strip_prefix('-').unwrap_or(body);
    if body.is_empty() {
        return false;
    }
    let mut bytes = body.bytes().peekable();
    let mut has_digits = false;
    while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
        has_digits = true;
        bytes.next();
    }
    if !has_digits {
        return false;
    }
    if bytes.peek() == Some(&b'.') {
        bytes.next();
        let mut frac_digits = false;
        while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
            frac_digits = true;
            bytes.next();
        }
        if !frac_digits {
            return false;
        }
    }
    if matches!(bytes.peek(), Some(b'e' | b'E')) {
        bytes.next();
        if matches!(bytes.peek(), Some(b'+' | b'-')) {
            bytes.next();
        }
        let mut exp_digits = false;
        while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
            exp_digits = true;
            bytes.next();
        }
        if !exp_digits {
            return false;
        }
    }
    bytes.next().is_none()
}

fn is_pure_literal(s: &str, ty: &Type) -> bool {
    if matches!(
        s,
        "true"
            | "false"
            | "()"
            | "f64::NAN"
            | "f64::INFINITY"
            | "f64::NEG_INFINITY"
            | "f32::NAN"
            | "f32::INFINITY"
            | "f32::NEG_INFINITY"
    ) {
        return true;
    }
    if *ty == Type::Null && s.starts_with("None::<") && s.ends_with('>') {
        return true;
    }
    if let Some(inner) = s
        .strip_prefix("String::from(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return is_rust_quoted(inner, b'"');
    }
    if is_rust_quoted(s, b'\'') {
        return true;
    }
    is_numeric_literal(s)
}

/// Выражение уже заморожено во временной переменной или чистом литерале и не зависит от
/// изменяемого состояния программы (последующие побочные эффекты не могут его исказить).
fn is_frozen(code: &Code) -> bool {
    if matches!(code.ty, Type::Unit) {
        return true;
    }
    if code.deferred_effect {
        return false;
    }
    let Val::Owned(s) = &code.val else {
        return false;
    };
    if matches!(code.ty, Type::Func { .. }) && s.starts_with('|') {
        return true;
    }
    is_temp_ident(s) || is_pure_literal(s, &code.ty)
}

/// Как получить значение выражения.
#[derive(Clone, Debug)]
enum Val {
    /// Место: переменная или элемент контейнера — читается и пишется без копирования.
    Place(String),
    /// Выражение типа `&T` (проверенное значение «может отсутствовать», элемент по индексу).
    Ref(String),
    /// Готовое значение во владении; использовать один раз.
    Owned(String),
}

/// Результат выражения: подготовка, итоговое выражение и его тип.
#[derive(Clone, Debug)]
struct Code {
    pre: Vec<Line>,
    val: Val,
    ty: Type,
    /// Внутри `val` есть отложенный побочный эффект (ленивая ветка `if`, `and`/`or`, цепочка сравнений).
    deferred_effect: bool,
}

impl Code {
    fn owned(text: impl Into<String>, ty: Type) -> Self {
        Code {
            pre: Vec::new(),
            val: Val::Owned(text.into()),
            ty,
            deferred_effect: false,
        }
    }

    fn unit(pre: Vec<Line>) -> Self {
        Code {
            pre,
            val: Val::Owned("()".to_string()),
            ty: Type::Unit,
            deferred_effect: false,
        }
    }

    fn has_effect(&self) -> bool {
        !self.pre.is_empty() || self.deferred_effect
    }

    /// Значение для чтения или записи (без копирования).
    fn place(&self) -> String {
        match &self.val {
            Val::Place(s) => s.clone(),
            Val::Ref(s) => format!("(*{s})"),
            Val::Owned(s) => s.clone(),
        }
    }

    /// Заимствование `&T`.
    fn refer(&self) -> String {
        match &self.val {
            Val::Place(s) => format!("&{s}"),
            Val::Ref(s) => s.clone(),
            Val::Owned(s) => format!("&({s})"),
        }
    }

    /// Изменяемое заимствование `&mut T` (для параметра, который функция меняет).
    fn mut_ref(&self) -> String {
        match &self.val {
            Val::Place(s) => format!("&mut {s}"),
            Val::Ref(s) => format!("&mut (*{s})"),
            Val::Owned(s) => format!("&mut ({s})"),
        }
    }

    /// Значение во владении: некопируемое копируется явно.
    fn value(&self) -> String {
        match &self.val {
            Val::Owned(s) => s.clone(),
            val if is_copy(&self.ty) => Code {
                pre: Vec::new(),
                val: val.clone(),
                ty: self.ty.clone(),
                deferred_effect: false,
            }
            .place(),
            // выражение-ссылка разыменовывается до клонирования: `(&t).clone()` клонировал бы
            // ссылку; место берётся в скобки — `&t.0.clone()` тоже клонирует ссылку
            Val::Ref(s) => format!("(*({s})).clone()"),
            Val::Place(s) => format!("({s}).clone()"),
        }
    }

    /// Значение как выражение; подготовка выполняется внутри блока — для ветвления и короткого
    /// замыкания. `level` — отступ строки, в которой стоит выражение.
    fn block(&self, level: usize) -> String {
        let value = self.value();
        if self.pre.is_empty() {
            return value;
        }
        let mut text = String::from("{\n");
        for Line(rel, statement) in &self.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(level + 1 + rel));
        }
        let _ = write!(
            text,
            "{}{value}\n{}}}",
            INDENT.repeat(level),
            INDENT.repeat(level)
        );
        text
    }
}

pub(crate) fn rust_int_suffix(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Int => Some("i64"),
        Type::I8 => Some("i8"),
        Type::I16 => Some("i16"),
        Type::I32 => Some("i32"),
        Type::I128 => Some("i128"),
        Type::Isize => Some("isize"),
        Type::U8 => Some("u8"),
        Type::U16 => Some("u16"),
        Type::U32 => Some("u32"),
        Type::U64 => Some("u64"),
        Type::U128 => Some("u128"),
        Type::Usize => Some("usize"),
        _ => None,
    }
}

/// Тип языка в типе Rust.
pub fn rust_type(ty: &Type) -> String {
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
        Type::Str => "String".to_string(),
        Type::Bytes => "Vec<u8>".to_string(),
        Type::StrSlice => "&'static str".to_string(),
        Type::Slice { elem, mutable } => {
            if *mutable {
                format!("&mut [{}]", rust_type(elem))
            } else {
                format!("&[{}]", rust_type(elem))
            }
        }
        Type::Array { elem, len } => format!("[{}; {len}]", rust_type(elem)),
        Type::Ptr { mutable, inner } => {
            if *mutable {
                format!("*mut {}", rust_type(inner))
            } else {
                format!("*const {}", rust_type(inner))
            }
        }
        Type::NonNull(inner) => format!("core::ptr::NonNull<{}>", rust_type(inner)),
        Type::CStr => "&'static core::ffi::CStr".to_string(),
        Type::CString => "std::ffi::CString".to_string(),
        Type::Opaque(id) => format!("__AocType_{id}"),
        Type::ForeignRust { path, args, .. } => {
            if args.is_empty() {
                path.clone()
            } else {
                format!(
                    "{path}<{}>",
                    args.iter().map(rust_type).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Type::Future(inner) => format!("/* Future<{}> */ _", rust_type(inner)),
        Type::Grid => "aoclang::Grid".to_string(),
        Type::VisScene => "aoclang::vis::VisScene".to_string(),
        Type::RectIndex => "aoclang::RectIndex".to_string(),
        Type::Bits => "aoclang::Bits".to_string(),
        Type::AABox(d) => format!("aoclang::AABox<{d}>"),
        Type::Segment(d) => format!("aoclang::Segment<{d}>"),
        Type::Ray(d) => format!("aoclang::Ray<{d}>"),
        Type::Line(d) => format!("aoclang::Line<{d}>"),
        Type::Ball(d) => format!("aoclang::Ball<{d}>"),
        Type::Unit => "()".to_string(),
        Type::Null => "Option<()>".to_string(),
        Type::Error | Type::Var(_) | Type::Never => "()".to_string(),
        Type::Generic(name) => name.clone(),
        Type::Struct { id, args } | Type::Enum { id, args } => {
            if args.is_empty() {
                format!("__AocType_{id}")
            } else {
                format!(
                    "__AocType_{id}<{}>",
                    args.iter().map(rust_type).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Type::Result(ok, err) => format!("Result<{}, {}>", rust_type(ok), rust_type(err)),
        Type::Func { tier, params, ret } => match tier {
            FuncTier::FnPtr => {
                let ps: Vec<String> = params
                    .iter()
                    .map(|p| format!("&{}", rust_type(p)))
                    .collect();
                format!("fn({}) -> {}", ps.join(", "), rust_type(ret))
            }
            FuncTier::ExternC => {
                let ps: Vec<String> = params.iter().map(rust_type).collect();
                format!("extern \"C\" fn({}) -> {}", ps.join(", "), rust_type(ret))
            }
            FuncTier::Local => {
                let mut parts: Vec<String> = params.iter().map(rust_type).collect();
                parts.push(rust_type(ret));
                format!(
                    "aoclang::rt::LocalFunc{}<'static, {}>",
                    params.len(),
                    parts.join(", ")
                )
            }
            FuncTier::Sync => {
                let mut parts: Vec<String> = params.iter().map(rust_type).collect();
                parts.push(rust_type(ret));
                format!(
                    "aoclang::rt::SyncFunc{}<'static, {}>",
                    params.len(),
                    parts.join(", ")
                )
            }
        },
        Type::List(item) => format!("Vec<{}>", rust_type(item)),
        Type::Tuple(items) => {
            let parts = items.iter().map(rust_type).collect::<Vec<_>>().join(", ");
            format!("({parts},)")
        }
        Type::Dict(key, value) => format!(
            "std::collections::BTreeMap<{}, {}>",
            rust_type(key),
            rust_type(value)
        ),
        Type::Set(item) => format!("std::collections::BTreeSet<{}>", rust_type(item)),
        Type::Opt(inner) => format!("Option<{}>", rust_type(inner)),
    }
}

/// Копируется ли значение присваиванием само (числа, символы, логические, кортежи из них).
pub(crate) fn is_copy(ty: &Type) -> bool {
    if ty.is_int() || ty.is_float() {
        return true;
    }
    match ty {
        Type::Bool
        | Type::Char
        | Type::StrSlice
        | Type::CStr
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::VisScene
        | Type::Unit
        | Type::Null
        | Type::Never => true,
        Type::ForeignRust { copy, .. } => *copy,
        Type::Slice { mutable: false, .. } => true,
        Type::Func {
            tier: FuncTier::FnPtr | FuncTier::ExternC,
            ..
        } => true,
        Type::Array { elem, .. } | Type::Opt(elem) => is_copy(elem),
        Type::Tuple(items) => items.iter().all(is_copy),
        Type::Result(ok, err) => is_copy(ok) && is_copy(err),
        _ => false,
    }
}

/// Начальное значение переменной: читается только после присваивания, поэтому любое.
fn default_value(ty: &Type) -> String {
    match ty {
        Type::Int => "0".to_string(),
        t if rust_int_suffix(t).is_some() => format!("0{}", rust_int_suffix(t).unwrap()),
        Type::Float => "0.0".to_string(),
        Type::F32 => "0.0f32".to_string(),
        Type::Bool => "false".to_string(),
        Type::Char => "' '".to_string(),
        Type::Str => "String::new()".to_string(),
        Type::Bytes => "Vec::new()".to_string(),
        Type::StrSlice => "\"\"".to_string(),
        Type::Slice { mutable: false, .. } => "&[]".to_string(),
        Type::Slice { mutable: true, .. } => "&mut []".to_string(),
        Type::Ptr { mutable: true, .. } => "core::ptr::null_mut()".to_string(),
        Type::Ptr { mutable: false, .. } => "core::ptr::null()".to_string(),
        Type::NonNull(_) => "core::ptr::NonNull::dangling()".to_string(),
        Type::CStr => "c\"\"".to_string(),
        Type::CString => "std::ffi::CString::default()".to_string(),
        Type::Array { elem, len } => {
            if is_copy(elem) {
                format!("[{}; {len}]", default_value(elem))
            } else {
                format!("core::array::from_fn(|_| {})", default_value(elem))
            }
        }
        Type::List(_) => "Vec::new()".to_string(),
        Type::Dict(_, _) => "std::collections::BTreeMap::new()".to_string(),
        Type::Set(_) => "std::collections::BTreeSet::new()".to_string(),
        Type::Tuple(items) => format!(
            "({})",
            items
                .iter()
                .map(default_value)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Type::Opt(_) | Type::Null => "None".to_string(),
        Type::Result(_, err) => format!("Err({})", default_value(err)),
        Type::Grid => "aoclang::Grid::default()".to_string(),
        Type::VisScene => "aoclang::vis::VisScene::default()".to_string(),
        Type::RectIndex => "aoclang::RectIndex::default()".to_string(),
        Type::Bits => "aoclang::Bits::ZERO".to_string(),
        Type::AABox(d) => format!("aoclang::AABox::<{d}>::default()"),
        Type::Segment(d) => format!("aoclang::Segment::<{d}>::default()"),
        Type::Ray(d) => format!("aoclang::Ray::<{d}>::default()"),
        Type::Line(d) => format!("aoclang::Line::<{d}>::default()"),
        Type::Ball(d) => format!("aoclang::Ball::<{d}>::default()"),
        Type::Func { tier, params, ret } => match tier {
            FuncTier::FnPtr => {
                let ps: Vec<String> = params
                    .iter()
                    .map(|p| format!("_: &{}", rust_type(p)))
                    .collect();
                format!(
                    "((|{}| {}) as {})",
                    ps.join(", "),
                    default_value(ret),
                    rust_type(ty)
                )
            }
            FuncTier::ExternC => {
                let ps: Vec<String> = params
                    .iter()
                    .map(|p| format!("_: {}", rust_type(p)))
                    .collect();
                let ret_sig = if **ret == Type::Unit {
                    String::new()
                } else {
                    format!(" -> {}", rust_type(ret))
                };
                format!(
                    "{{ extern \"C\" fn __aoc_uninit({}){ret_sig} {{ unreachable!() }} __aoc_uninit }}",
                    ps.join(", ")
                )
            }
            FuncTier::Local => {
                let mut parts: Vec<String> = params.iter().map(rust_type).collect();
                parts.push(rust_type(ret));
                format!(
                    "aoclang::rt::LocalFunc{}::<{}>::empty()",
                    params.len(),
                    parts.join(", ")
                )
            }
            FuncTier::Sync => {
                let mut parts: Vec<String> = params.iter().map(rust_type).collect();
                parts.push(rust_type(ret));
                format!(
                    "aoclang::rt::SyncFunc{}::<{}>::empty()",
                    params.len(),
                    parts.join(", ")
                )
            }
        },
        Type::Unit | Type::Error | Type::Var(_) | Type::Never => "()".to_string(),
        _ => "Default::default()".to_string(),
    }
}

pub(crate) fn subst_generic_type(ty: &Type, gmap: &HashMap<String, Type>) -> Type {
    if gmap.is_empty() {
        return ty.clone();
    }
    match ty {
        Type::Generic(name) => gmap.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Type::List(t) => Type::List(Box::new(subst_generic_type(t, gmap))),
        Type::Set(t) => Type::Set(Box::new(subst_generic_type(t, gmap))),
        Type::Opt(t) => Type::Opt(Box::new(subst_generic_type(t, gmap))),
        Type::Future(t) => Type::Future(Box::new(subst_generic_type(t, gmap))),
        Type::NonNull(t) => Type::NonNull(Box::new(subst_generic_type(t, gmap))),
        Type::Ptr { mutable, inner } => Type::Ptr {
            mutable: *mutable,
            inner: Box::new(subst_generic_type(inner, gmap)),
        },
        Type::Slice { elem, mutable } => Type::Slice {
            elem: Box::new(subst_generic_type(elem, gmap)),
            mutable: *mutable,
        },
        Type::Array { elem, len } => Type::Array {
            elem: Box::new(subst_generic_type(elem, gmap)),
            len: *len,
        },
        Type::Tuple(ts) => Type::Tuple(ts.iter().map(|t| subst_generic_type(t, gmap)).collect()),
        Type::Dict(k, v) => Type::Dict(
            Box::new(subst_generic_type(k, gmap)),
            Box::new(subst_generic_type(v, gmap)),
        ),
        Type::Result(ok, err) => Type::Result(
            Box::new(subst_generic_type(ok, gmap)),
            Box::new(subst_generic_type(err, gmap)),
        ),
        Type::Struct { id, args } => Type::Struct {
            id: *id,
            args: args.iter().map(|a| subst_generic_type(a, gmap)).collect(),
        },
        Type::Enum { id, args } => Type::Enum {
            id: *id,
            args: args.iter().map(|a| subst_generic_type(a, gmap)).collect(),
        },
        Type::ForeignRust {
            path,
            args,
            copy,
            send_sync,
        } => Type::ForeignRust {
            path: path.clone(),
            args: args.iter().map(|a| subst_generic_type(a, gmap)).collect(),
            copy: *copy,
            send_sync: *send_sync,
        },
        Type::Func { tier, params, ret } => Type::Func {
            tier: *tier,
            params: params.iter().map(|p| subst_generic_type(p, gmap)).collect(),
            ret: Box::new(subst_generic_type(ret, gmap)),
        },
        _ => ty.clone(),
    }
}

fn is_concrete_type_arg(ty: &Type) -> bool {
    match ty {
        Type::Var(_) | Type::Error | Type::Null | Type::Never => false,
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Future(t)
        | Type::NonNull(t)
        | Type::Ptr { inner: t, .. }
        | Type::Slice { elem: t, .. }
        | Type::Array { elem: t, .. } => is_concrete_type_arg(t),
        Type::Tuple(ts) => ts.iter().all(is_concrete_type_arg),
        Type::Dict(a, b) | Type::Result(a, b) => is_concrete_type_arg(a) && is_concrete_type_arg(b),
        Type::Struct { args, .. } | Type::Enum { args, .. } | Type::ForeignRust { args, .. } => {
            args.iter().all(is_concrete_type_arg)
        }
        Type::Func { params, ret, .. } => {
            params.iter().all(is_concrete_type_arg) && is_concrete_type_arg(ret)
        }
        _ => true,
    }
}

fn float_literal(value: f64) -> String {
    if value.is_nan() {
        "f64::NAN".to_string()
    } else if value.is_infinite() {
        if value > 0.0 {
            "f64::INFINITY".to_string()
        } else {
            "f64::NEG_INFINITY".to_string()
        }
    } else {
        // суффикс типа отделяет литерал от следующего вызова метода: 5.5f64.abs()
        format!("{value:?}f64")
    }
}

fn format_float_literal(value: f64, ty: &Type) -> String {
    if *ty == Type::F32 {
        let v32 = value as f32;
        if v32.is_nan() {
            "f32::NAN".to_string()
        } else if v32.is_infinite() {
            if v32 > 0.0 {
                "f32::INFINITY".to_string()
            } else {
                "f32::NEG_INFINITY".to_string()
            }
        } else {
            format!("{v32:?}f32")
        }
    } else {
        float_literal(value)
    }
}

fn format_int_literal(neg: bool, mag: u128, ty: &Type) -> String {
    if *ty == Type::F32 {
        if (mag as f32).is_finite() {
            if neg {
                format!("(-{mag}f32)")
            } else {
                format!("{mag}f32")
            }
        } else if neg {
            format!("(-({mag}u128 as f32))")
        } else {
            format!("({mag}u128 as f32)")
        }
    } else if *ty == Type::Float {
        if neg {
            format!("(-{mag}f64)")
        } else {
            format!("{mag}f64")
        }
    } else {
        let sfx = rust_int_suffix(ty).unwrap_or("i64");
        if neg {
            format!("-{mag}{sfx}")
        } else {
            format!("{mag}{sfx}")
        }
    }
}

fn positive_int_fits(mag: u128, ty: &Type) -> bool {
    match ty {
        Type::Float | Type::F32 => true,
        Type::I8 => mag <= i8::MAX as u128,
        Type::I16 => mag <= i16::MAX as u128,
        Type::I32 => mag <= i32::MAX as u128,
        Type::Int => mag <= i64::MAX as u128,
        Type::I128 => mag <= i128::MAX as u128,
        Type::Isize => mag <= isize::MAX as u128,
        _ => false,
    }
}

fn is_scalar_literal_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Int { .. } | ExprKind::Float(_)),
        _ => false,
    }
}

fn cmp_operator(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "==",
        CmpOp::Ne => "!=",
        CmpOp::Lt => "<",
        CmpOp::Le => "<=",
        CmpOp::Gt => ">",
        CmpOp::Ge => ">=",
        CmpOp::In | CmpOp::NotIn => unreachable!("операция in — в data"),
    }
}

fn section_number(kind: SectionKind) -> u8 {
    match kind {
        SectionKind::Part1 => 1,
        SectionKind::Part2 => 2,
        SectionKind::Const | SectionKind::Common => 0,
    }
}

fn section_scope(kind: SectionKind) -> Scope {
    match kind {
        SectionKind::Const | SectionKind::Common => Scope::Common,
        other => Scope::Part(other),
    }
}

fn scope_section(scope: &Scope) -> SectionKind {
    match scope {
        Scope::Common => SectionKind::Common,
        Scope::Part(kind) => *kind,
        Scope::Fn { section, .. } => *section,
        Scope::Module(_) | Scope::ModFn { .. } | Scope::Test(_) => SectionKind::Common,
    }
}

pub(crate) fn module_of(scope: &Scope) -> Option<usize> {
    match scope {
        Scope::Module(id) | Scope::ModFn { module_id: id, .. } => Some(*id),
        Scope::Test(_) => Some(ROOT_MODULE_ID),
        _ => None,
    }
}

fn scope_of(scope: &Scope) -> Scope {
    match scope {
        Scope::Fn { section, .. } => section_scope(*section),
        Scope::ModFn { module_id, .. } | Scope::Module(module_id) => Scope::Module(*module_id),
        Scope::Test(_) => Scope::Module(ROOT_MODULE_ID),
        other => other.clone(),
    }
}

fn is_optional(ty: &Type) -> bool {
    matches!(ty, Type::Opt(_) | Type::Null)
}

fn eval_const_scalar(expr: &Expr, ty: &Type) -> Option<String> {
    match &expr.kind {
        ExprKind::Int { neg, mag } => Some(format_int_literal(*neg, *mag, ty)),
        ExprKind::Float(v) => Some(format_float_literal(*v, ty)),
        ExprKind::Bool(b) => Some(b.to_string()),
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => {
            if let ExprKind::Int { neg, mag } = &operand.kind
                && (!*neg || positive_int_fits(*mag, ty))
            {
                Some(format_int_literal(!*neg, *mag, ty))
            } else {
                eval_const_scalar(operand, ty).map(|s| format!("(-({s}))"))
            }
        }
        _ => None,
    }
}

fn rust_item_ident(name: &str) -> String {
    match name {
        "self" | "super" | "crate" | "Self" => format!("__aoc_item_{name}"),
        "as" | "break" | "const" | "continue" | "else" | "enum" | "extern" | "false" | "fn"
        | "for" | "if" | "impl" | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut"
        | "pub" | "ref" | "return" | "static" | "struct" | "trait" | "true" | "type" | "unsafe"
        | "use" | "where" | "while" | "async" | "await" | "dyn" | "abstract" | "become" | "box"
        | "do" | "final" | "macro" | "override" | "priv" | "typeof" | "unsized" | "virtual"
        | "yield" | "try" | "gen" => format!("r#{name}"),
        _ => name.to_string(),
    }
}

/// Имя функции в Rust: в разных секциях могут быть одноимённые функции.
fn rust_fn_name(owner: &Scope, name: &str) -> String {
    match owner {
        Scope::Common => format!("aoc_fn_common_{name}"),
        Scope::Part(kind) => format!("aoc_fn_part{}_{}", section_number(*kind), name),
        Scope::Module(_) => rust_item_ident(name),
        Scope::Fn { .. } | Scope::ModFn { .. } | Scope::Test(_) => {
            unreachable!("владелец функции — секция или модуль")
        }
    }
}

/// Стабильные строковые переменные и кэши `RectIndex` внутри одного цикла или включения.
struct LoopStrings {
    id: usize,
    scope: Scope,
    rebound: HashSet<String>,
    modified: HashSet<String>,
    iteration_names: Vec<String>,
    caches: BTreeSet<String>,
    rect_caches: BTreeSet<String>,
}

impl LoopStrings {
    fn declarations(self) -> impl Iterator<Item = String> {
        let chars = self
            .caches
            .into_iter()
            .map(|name| format!("let {name} = core::cell::OnceCell::<Vec<char>>::new();"));
        let rects = self
            .rect_caches
            .into_iter()
            .map(|name| format!("let {name} = aoclang::rt::LoopRectCache::new();"));
        chars.chain(rects)
    }
}

struct Gen<'a> {
    program: &'a Program,
    analysis: &'a Analysis,
    opts: &'a CompileOptions,
    modules: &'a [LoadedModule],
    module_idents: HashMap<usize, String>,
    out: String,
    indent: usize,
    temp: usize,
    /// Цепочка областей видимости, последняя — текущая (стрелочная функция вложена в функцию).
    scopes: Vec<Scope>,
    /// Тело секции const: константы — поля строящейся структуры `__const_init`.
    building_const: bool,
    /// Тело общей секции: общие переменные — поля строящейся структуры `c`.
    building_common: bool,
    /// Тип результата текущей функции без «может отсутствовать»; для частей — отсутствие значения.
    ret: Type,
    may_return_null: bool,
    /// Общие переменные в алфавитном порядке.
    common: Vec<String>,
    /// Параметры текущей функции (или стрелочной функции), хранящиеся по ссылке, и изменяемые из них.
    by_ref: HashSet<String>,
    by_mut: HashSet<String>,
    /// Общие переменные, захваченные по значению в снимки текущей сохранённой стрелочной функции.
    captured_common: HashSet<String>,
    /// Общая структура захвачена во владение (внутри сохранённой стрелочной функции).
    ctx_owned: bool,
    loop_strings: Vec<LoopStrings>,
    loop_id: usize,
    /// Имя источника активного for, его исходное место и ячейка для первого переприсваивания.
    loop_sources: Vec<(String, String, String)>,
    /// Функции, которым общая структура нужна изменяемой.
    ctx_mut: HashSet<(Scope, String)>,
    aocmap: crate::map::AocMap,
    rs_file: String,
    aoc_file: String,
    rs_line: u32,
    current_aoc_line: u32,
    in_temp_buf: usize,
}

enum AugStep<'e> {
    Index {
        recv: &'e Expr,
        index: &'e Expr,
        line: u32,
    },
    Attr {
        recv: &'e Expr,
        name: &'e str,
    },
    Unwrap {
        line: u32,
    },
}

impl<'a> Gen<'a> {
    fn new(
        program: &'a Program,
        analysis: &'a Analysis,
        opts: &'a CompileOptions,
        modules: &'a [LoadedModule],
        rs_file: &str,
        aoc_file: &str,
    ) -> Self {
        let mut module_idents = HashMap::new();
        for m in modules {
            module_idents.insert(m.id, m.rust_ident.clone());
        }
        // поля структуры — общие переменные; имена циклов и включений общей секции — её локальные
        let mut common: Vec<String> = analysis
            .vars
            .keys()
            .filter(|(scope, name)| *scope == Scope::Common && !name.contains('#'))
            .map(|(_, name)| name.clone())
            .collect();
        common.sort();
        let common_set: BTreeSet<String> = common.iter().cloned().collect();
        let ctx_mut = crate::params::ctx_mutable(
            program,
            &analysis.functions,
            &analysis.lowered,
            &analysis.mutated_where,
            &analysis.lambda_roots,
            &common_set,
        );
        Gen {
            program,
            analysis,
            opts,
            modules,
            module_idents,
            out: String::new(),
            indent: 0,
            temp: 0,
            scopes: Vec::new(),
            building_const: false,
            building_common: false,
            ret: Type::Unit,
            may_return_null: false,
            common,
            by_ref: HashSet::new(),
            by_mut: HashSet::new(),
            captured_common: HashSet::new(),
            ctx_owned: false,
            loop_strings: Vec::new(),
            loop_id: 0,
            loop_sources: Vec::new(),
            ctx_mut,
            aocmap: crate::map::AocMap::new(),
            rs_file: rs_file.to_string(),
            aoc_file: aoc_file.to_string(),
            rs_line: 1,
            current_aoc_line: 1,
            in_temp_buf: 0,
        }
    }

    fn has_common(&self) -> bool {
        !self.common.is_empty()
    }

    fn scope(&self) -> Scope {
        self.scopes.last().expect("есть текущая область").clone()
    }

    // ---------------------------------------------------------------- вывод

    fn line(&mut self, text: &str) {
        self.line_at(self.indent, text);
    }

    fn line_at(&mut self, indent: usize, text: &str) {
        let byte_start = self.out.len();
        for _ in 0..indent {
            self.out.push_str(INDENT);
        }
        let text_start = self.out.len();
        self.out.push_str(text);
        let byte_end = self.out.len();
        self.out.push('\n');
        if self.in_temp_buf > 0 {
            return;
        }
        let line_no = self.rs_line;
        self.rs_line += 1;
        if !text.is_empty() {
            self.aocmap.push_span(
                &self.rs_file,
                byte_start,
                byte_end,
                line_no,
                &self.aoc_file,
                self.current_aoc_line,
                1,
                "stmt",
            );
            let mut found = Vec::new();
            scan_rust_idents(text, |rs, re, tok| {
                found.push((rs, re, tok.to_string()));
            });
            for (rs, re, tok) in found {
                let sym_start = text_start + rs;
                let sym_end = text_start + re;
                if tok == "__ctx" {
                    self.aocmap.push_symbol(
                        &self.rs_file,
                        sym_start,
                        sym_end,
                        &tok,
                        crate::map::SymbolOrigin::HiddenCtx,
                    );
                } else if is_temp_ident(&tok) || tok.starts_with("__pipe_") {
                    self.aocmap.push_symbol(
                        &self.rs_file,
                        sym_start,
                        sym_end,
                        &tok,
                        crate::map::SymbolOrigin::CompilerTemp {
                            role: "temp".to_string(),
                        },
                    );
                } else if let Some((internal, aoc_name)) = parse_user_rust_ident(&tok)
                    && let Some((decl_line, scope_id)) = self.lookup_var_decl(&internal)
                {
                    self.aocmap.push_symbol(
                        &self.rs_file,
                        sym_start,
                        sym_end,
                        &tok,
                        crate::map::SymbolOrigin::UserBinding {
                            aoc_name,
                            decl_line,
                            scope_id,
                        },
                    );
                }
            }
        }
    }

    fn lookup_var_decl(&self, internal: &str) -> Option<(u32, String)> {
        for s in self.scopes.iter().rev() {
            if let Some(&decl_line) = self
                .analysis
                .var_lines
                .get(&(s.clone(), internal.to_string()))
            {
                return Some((decl_line, format!("{s:?}")));
            }
        }
        if let Some(mod_id) = self.scopes.last().and_then(module_of) {
            let ms = Scope::Module(mod_id);
            if let Some(&decl_line) = self
                .analysis
                .var_lines
                .get(&(ms.clone(), internal.to_string()))
            {
                return Some((decl_line, format!("{ms:?}")));
            }
        }
        if let Some(&decl_line) = self
            .analysis
            .var_lines
            .get(&(Scope::Common, internal.to_string()))
        {
            return Some((decl_line, format!("{:?}", Scope::Common)));
        }
        None
    }

    /// Печатает подготовку выражения в текущем блоке.
    fn emit(&mut self, code: &Code) {
        for Line(rel, statement) in &code.pre {
            self.line_at(self.indent + rel, statement);
        }
    }

    fn fresh(&mut self) -> String {
        self.temp += 1;
        format!("__t{}", self.temp)
    }

    fn ty(&self, expr: &Expr) -> Type {
        self.analysis
            .expr_types
            .get(&expr.id)
            .cloned()
            .unwrap_or_else(|| panic!("тип выражения в строке {} выведен", expr.line))
    }

    /// Вызов во временную переменную; отсутствие значения — просто оператор.
    fn result(&mut self, text: String, ty: Type, pre: Vec<Line>) -> Code {
        let mut pre = pre;
        if ty == Type::Unit {
            pre.push(stmt_line(format!("{text};")));
            Code::unit(pre)
        } else {
            let temp = self.fresh();
            pre.push(stmt_line(format!("let mut {temp} = {text};")));
            Code {
                pre,
                val: Val::Owned(temp),
                ty,
                deferred_effect: false,
            }
        }
    }

    /// Результат выражения, вычисление которого заведомо завершилось расходящимся подвыражением (`fail`).
    fn never_code(&mut self, mut pre: Vec<Line>, ty: Type) -> Code {
        if ty == Type::Unit {
            Code::unit(pre)
        } else {
            let temp = self.fresh();
            pre.push(stmt_line(format!(
                "let mut {temp}: {} = unreachable!();",
                self.rust_type(&ty)
            )));
            Code {
                pre,
                val: Val::Owned(temp),
                ty,
                deferred_effect: false,
            }
        }
    }

    /// То же, что `never_code`, но сначала исполняет любые ленивые `Never`-значения (например `if c { fail(..) } else { fail(..) }`),
    /// чьё расхождение лежит в `val`, а не в `pre`.
    fn never_code_from(&mut self, mut pre: Vec<Line>, codes: &[Code], ty: Type) -> Code {
        for c in codes {
            if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                pre.push(stmt_line(format!("let _ = {};", c.value())));
            }
        }
        self.never_code(pre, ty)
    }

    fn touches_common_place(&self, code: &Code) -> bool {
        let place = code.place();
        place.contains("c.c_")
            || place.contains("__ctx.c_")
            || place.contains("c.__const.c_")
            || place.contains("__ctx.__const.c_")
    }

    fn expr_calls_ctx_mut(&self, expr: &Expr) -> bool {
        let mut found = false;
        crate::params::walk_expr(expr, &self.analysis.lowered, &mut |node| {
            if found {
                return;
            }
            if let ExprKind::Call { func, .. } = &node.kind
                && let ExprKind::Name(name) = &func.kind
                && !self.analysis.names.contains_key(&func.id)
                && let Some(key) = self.function_key(name)
                && self.ctx_mut.contains(&key)
            {
                found = true;
            }
        });
        found
    }

    fn inline_args_need_mut_ctx(&self, args: &[Arg]) -> bool {
        args.iter().any(|arg| {
            let node = self
                .analysis
                .lowered
                .get(&arg.value.id)
                .unwrap_or(&arg.value);
            matches!(node.kind, ExprKind::Lambda { .. })
                && !self.analysis.stored_lambdas.contains(&node.id)
                && self.expr_calls_ctx_mut(node)
        })
    }

    fn inline_args_mutate_var(&self, args: &[Arg], target: &Expr) -> bool {
        args.iter()
            .any(|arg| self.lambda_mutates_var(&arg.value, target))
    }

    fn lambda_mutates_var(&self, candidate: &Expr, target: &Expr) -> bool {
        let Some(root) = crate::params::place_root(target, &self.analysis.lowered) else {
            return false;
        };
        let node = self
            .analysis
            .lowered
            .get(&candidate.id)
            .unwrap_or(candidate);
        if !(matches!(node.kind, ExprKind::Lambda { .. })
            && !self.analysis.stored_lambdas.contains(&node.id))
        {
            return false;
        }
        let mut found = false;
        crate::params::walk_expr(node, &self.analysis.lowered, &mut |n| {
            if found {
                return;
            }
            match &n.kind {
                ExprKind::Method { recv, name, .. }
                    if data::MUTATING.contains(&name.as_str())
                        && crate::params::place_root(recv, &self.analysis.lowered)
                            == Some(root) =>
                {
                    found = true;
                }
                ExprKind::DoBlock { stmts, .. } => {
                    fn hits_target(
                        ss: &[Stmt],
                        root: &str,
                        lowered: &std::collections::HashMap<usize, Expr>,
                    ) -> bool {
                        for s in ss {
                            match &s.kind {
                                StmtKind::Assign { targets, .. } => {
                                    if targets.iter().any(|t| {
                                        crate::params::place_root(t, lowered) == Some(root)
                                    }) {
                                        return true;
                                    }
                                }
                                StmtKind::TypedAssign {
                                    is_let: false,
                                    name,
                                    ..
                                } if name == root => {
                                    return true;
                                }
                                StmtKind::AugAssign { target, .. } => {
                                    if crate::params::place_root(target, lowered) == Some(root) {
                                        return true;
                                    }
                                }
                                StmtKind::If { arms, otherwise } => {
                                    if arms.iter().any(|(_, b)| hits_target(b, root, lowered))
                                        || otherwise
                                            .as_deref()
                                            .is_some_and(|b| hits_target(b, root, lowered))
                                    {
                                        return true;
                                    }
                                }
                                StmtKind::Match { arms, .. } => {
                                    if arms.iter().any(|a| hits_target(&a.body, root, lowered)) {
                                        return true;
                                    }
                                }
                                StmtKind::While { body, .. }
                                | StmtKind::For { body, .. }
                                | StmtKind::Unsafe { body }
                                    if hits_target(body, root, lowered) =>
                                {
                                    return true;
                                }
                                StmtKind::When {
                                    body, otherwise, ..
                                } if hits_target(body, root, lowered)
                                    || otherwise
                                        .as_deref()
                                        .is_some_and(|b| hits_target(b, root, lowered)) =>
                                {
                                    return true;
                                }
                                _ => {}
                            }
                        }
                        false
                    }
                    if hits_target(stmts, root, &self.analysis.lowered) {
                        found = true;
                    }
                }
                ExprKind::Call { func, args: cargs } => {
                    if let ExprKind::Name(name) = &func.kind {
                        if matches!(
                            name.as_str(),
                            "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
                        ) && cargs.iter().find(|a| a.name.is_none()).and_then(|a| {
                            crate::params::place_root(&a.value, &self.analysis.lowered)
                        }) == Some(root)
                        {
                            found = true;
                        } else if !self.analysis.names.contains_key(&func.id)
                            && let Some(key) = self.function_key(name)
                            && let Some(modes) = self.analysis.param_modes.get(&key)
                            && cargs.iter().zip(modes).any(|(a, m)| {
                                *m == ParamMode::Mutate
                                    && crate::params::place_root(&a.value, &self.analysis.lowered)
                                        == Some(root)
                            })
                        {
                            found = true;
                        }
                    }
                }
                _ => {}
            }
        });
        found
    }

    /// Считывает значение до того, как вызов заимствует изменяемый аргумент.
    fn snapshot(&mut self, mut code: Code) -> Code {
        if !is_frozen(&code) {
            let value = self.fresh();
            code.pre
                .push(stmt_line(format!("let mut {value} = {};", code.value())));
            code.val = Val::Owned(value);
            code.deferred_effect = false;
        }
        code
    }

    /// Выстраивает подготовку операндов слева направо: каждый незамороженный операнд перед
    /// последующим побочным эффектом сохраняется во временную переменную до более правых `pre`.
    fn materialize(&mut self, codes: Vec<Code>) -> (Vec<Line>, Vec<Code>) {
        let keep_place = vec![false; codes.len()];
        self.materialize_except(codes, &keep_place)
    }

    /// То же, но позиции с `keep_place[i] == true` остаются изменяемыми местами без копирования.
    fn materialize_except(
        &mut self,
        mut codes: Vec<Code>,
        keep_place: &[bool],
    ) -> (Vec<Line>, Vec<Code>) {
        let mut pre = Vec::new();
        let mut suffix = vec![(false, false); codes.len()];
        let mut effects = (false, false);
        for (code, later) in codes.iter().zip(&mut suffix).rev() {
            *later = effects;
            effects.0 |= code.has_effect();
            effects.1 |= !is_frozen(code);
        }
        for (i, (later_has_effect, later_unfrozen)) in suffix.into_iter().enumerate() {
            pre.append(&mut codes[i].pre);
            let should_freeze = !keep_place[i]
                && !is_frozen(&codes[i])
                && (later_has_effect || (codes[i].deferred_effect && later_unfrozen));
            if should_freeze {
                let temp = self.fresh();
                pre.push(stmt_line(format!("let mut {temp} = {};", codes[i].value())));
                codes[i] = Code::owned(temp, codes[i].ty.clone());
            }
        }
        (pre, codes)
    }

    fn materialize_pair(&mut self, left: Code, right: Code) -> (Vec<Line>, [Code; 2]) {
        let (pre, codes) = self.materialize(vec![left, right]);
        let mut iter = codes.into_iter();
        let first = iter.next().expect("первый операнд");
        let second = iter.next().expect("второй операнд");
        (pre, [first, second])
    }

    // ---------------------------------------------------------------- имена

    /// Внутреннее имя переменной по выражению-имени.
    fn name_key(&self, expr: &Expr) -> String {
        self.analysis
            .names
            .get(&expr.id)
            .cloned()
            .unwrap_or_else(|| panic!("имя в строке {} разрешено", expr.line))
    }

    /// Область, которой принадлежит внутреннее имя: ищем от текущей области наружу, затем common.
    fn owner_of(&self, key: &str) -> Scope {
        for scope in self.scopes.iter().rev() {
            if self
                .analysis
                .vars
                .contains_key(&(scope.clone(), key.to_string()))
            {
                // в секции-части имя общей переменной обозначает её собственную копию общей переменной
                if matches!(scope, Scope::Part(_)) && self.common.iter().any(|c| c == key) {
                    return Scope::Common;
                }
                return scope.clone();
            }
        }
        if let Some(mod_id) = self.scopes.last().and_then(module_of) {
            return Scope::Module(mod_id);
        }
        Scope::Common
    }

    fn var_type(&self, owner: &Scope, key: &str) -> &Type {
        self.analysis
            .vars
            .get(&(owner.clone(), key.to_string()))
            .unwrap_or_else(|| panic!("тип переменной «{key}» выведен"))
    }

    /// Место переменной во владении (не по ссылке).
    fn owned_place(&self, owner: &Scope, key: &str) -> String {
        if key.contains('#') {
            // имя цикла или включения — всегда локальное, даже в общей секции
            rust_ident(key)
        } else if owner == &Scope::Common {
            if self.analysis.constants.contains(key) {
                if self.building_const {
                    format!("__const_init.c_{key}")
                } else if self.building_common {
                    format!("c.__const.c_{key}")
                } else {
                    format!("__ctx.__const.c_{key}")
                }
            } else if self.building_common {
                format!("c.c_{key}")
            } else {
                format!("__ctx.c_{key}")
            }
        } else {
            rust_ident(key)
        }
    }

    /// Функция, видимая из текущей области: сначала своя секция, затем common.
    fn function_key(&self, name: &str) -> Option<(Scope, String)> {
        let own = (scope_of(&self.scope()), name.to_string());
        if self.analysis.functions.contains_key(&own) {
            return Some(own);
        }
        let shared = (Scope::Common, name.to_string());
        if own.0 != Scope::Common && self.analysis.functions.contains_key(&shared) {
            return Some(shared);
        }
        None
    }

    /// Скрытый параметр у функции, читающей общие переменные; изменяемый — если она их меняет.
    fn ctx_parameter(&self, key: &(Scope, String)) -> Option<&'static str> {
        if matches!(key.0, Scope::Module(_)) {
            return None;
        }
        if !self.has_common() || !self.fn_reads_common(&self.scope_of_key(key)) {
            return None;
        }
        Some(if self.ctx_mut.contains(key) {
            "__ctx: &mut AocCommon"
        } else {
            "__ctx: &AocCommon"
        })
    }

    fn scope_of_key(&self, key: &(Scope, String)) -> Scope {
        match key.0 {
            Scope::Module(module_id) => Scope::ModFn {
                module_id,
                name: key.1.clone(),
            },
            _ => Scope::Fn {
                section: scope_section(&key.0),
                name: key.1.clone(),
            },
        }
    }

    fn current_module_id(&self) -> Option<usize> {
        self.scopes.last().and_then(module_of)
    }

    fn path_prefix_for_module(&self, target_id: usize) -> String {
        if target_id == ROOT_MODULE_ID || self.current_module_id() == Some(target_id) {
            return String::new();
        }
        let target_ident = &self.module_idents[&target_id];
        if self
            .current_module_id()
            .is_some_and(|cur| cur != ROOT_MODULE_ID)
        {
            format!("super::{target_ident}::")
        } else {
            format!("{target_ident}::")
        }
    }

    fn call_fn_target(&self, key: &(Scope, String)) -> String {
        match key.0 {
            Scope::Module(target_id) => {
                let prefix = self.path_prefix_for_module(target_id);
                format!("{prefix}{}", rust_item_ident(&key.1))
            }
            _ => rust_fn_name(&key.0, &key.1),
        }
    }

    fn mod_const_code(&self, module_id: usize, name: &str, ty: Type) -> Code {
        let prefix = self.path_prefix_for_module(module_id);
        let ident = rust_item_ident(name);
        let c_decl = self.find_module_const(module_id, name);
        let is_const_lit = c_decl.is_some_and(|c| {
            (ty.is_int() || ty.is_float() || ty == Type::Bool)
                && eval_const_scalar(&c.value, &ty).is_some()
        });
        if is_const_lit {
            Code::owned(format!("{prefix}{ident}"), ty)
        } else if self.opts.profile == CompileProfile::NoStd {
            Code::owned(format!("{prefix}__aoc_const_{name}()"), ty)
        } else {
            Code {
                pre: Vec::new(),
                val: Val::Place(format!("(*{prefix}__aoc_const_{name})")),
                ty,
                deferred_effect: false,
            }
        }
    }

    fn find_module_const(&self, module_id: usize, name: &str) -> Option<&'a ConstDecl> {
        let items = if module_id == ROOT_MODULE_ID {
            &self.program.items
        } else {
            &self.modules.get(module_id)?.program.items
        };
        items.iter().find_map(|item| match item {
            TopItem::Const(c) if c.name == name => Some(c),
            _ => None,
        })
    }

    fn fn_reads_common(&self, scope: &Scope) -> bool {
        self.analysis
            .common_reads
            .get(scope)
            .is_some_and(|names| !names.is_empty())
    }

    /// Аргумент-структура при вызове функции пользователя.
    fn ctx_argument(&self, key: &(Scope, String)) -> Option<String> {
        self.ctx_parameter(key).map(|_| {
            if self.ctx_owned {
                if self.ctx_mut.contains(key) {
                    "&mut __ctx".to_string()
                } else {
                    "&__ctx".to_string()
                }
            } else if self.building_common {
                if self.ctx_mut.contains(key) {
                    "&mut c".to_string()
                } else {
                    "&c".to_string()
                }
            } else {
                "__ctx".to_string()
            }
        })
    }

    pub(super) fn is_standalone_core(&self) -> bool {
        self.opts.standalone_rt
    }

    pub(super) fn runtime_policy_expr(&self) -> &'static str {
        match self.opts.runtime_policy {
            crate::RuntimePolicy::Exit101 => "aoclang_rt_core::RuntimePolicy::Exit101",
            crate::RuntimePolicy::Panic => "aoclang_rt_core::RuntimePolicy::Panic",
            crate::RuntimePolicy::TrapAbort => "aoclang_rt_core::RuntimePolicy::TrapAbort",
            crate::RuntimePolicy::ReturnResult => "aoclang_rt_core::RuntimePolicy::ReturnResult",
        }
    }

    pub(super) fn collections_mod(&self) -> &'static str {
        if self.opts.profile == CompileProfile::NoStd {
            "alloc::collections"
        } else {
            "std::collections"
        }
    }

    pub(super) fn cstring_path(&self) -> &'static str {
        if self.opts.profile == CompileProfile::NoStd {
            "alloc::ffi::CString"
        } else {
            "std::ffi::CString"
        }
    }

    pub(super) fn policy_expr(&self) -> String {
        let variant = match self.opts.runtime_policy {
            crate::RuntimePolicy::Exit101 => "Exit101",
            crate::RuntimePolicy::Panic => "Panic",
            crate::RuntimePolicy::TrapAbort => "TrapAbort",
            crate::RuntimePolicy::ReturnResult => "ReturnResult",
        };
        format!("{}::RuntimePolicy::{variant}", self.rt_mod())
    }

    pub(super) fn is_inline_lambda(&self, expr: &Expr) -> bool {
        let resolved = self.analysis.lowered.get(&expr.id).unwrap_or(expr);
        matches!(resolved.kind, ExprKind::Lambda { .. })
            && !self.analysis.stored_lambdas.contains(&expr.id)
            && !self.analysis.stored_lambdas.contains(&resolved.id)
    }

    pub(super) fn local_var_decl(&self, scope: &Scope, local: &str, ty: &Type) -> String {
        fn omit_uninit_annotation(t: &Type) -> bool {
            fn has_unresolved(a: &Type) -> bool {
                match a {
                    Type::Future(_) | Type::Var(_) | Type::Error | Type::Null => true,
                    Type::Tuple(ts) => ts.iter().any(has_unresolved),
                    Type::Opt(i)
                    | Type::List(i)
                    | Type::Set(i)
                    | Type::Array { elem: i, .. }
                    | Type::Slice { elem: i, .. }
                    | Type::Ptr { inner: i, .. }
                    | Type::NonNull(i) => has_unresolved(i),
                    Type::Dict(k, v) | Type::Result(k, v) => has_unresolved(k) || has_unresolved(v),
                    Type::Struct { args, .. }
                    | Type::Enum { args, .. }
                    | Type::ForeignRust { args, .. } => args.iter().any(has_unresolved),
                    Type::Func { params, ret, .. } => {
                        params.iter().any(has_unresolved) || has_unresolved(ret)
                    }
                    _ => false,
                }
            }
            match t {
                Type::Future(_) | Type::Opaque(_) | Type::Var(_) | Type::Error | Type::Null => true,
                Type::ForeignRust { path, args, .. } => {
                    !(is_nonzero_rust_path(path)
                        || path == "bytes::Bytes"
                        || (path == "aoclang_rt_core::mmio::MmioReg"
                            && !args.is_empty()
                            && args.iter().all(|a| !has_unresolved(a))))
                }
                Type::Tuple(ts) => ts.iter().any(omit_uninit_annotation),
                Type::Opt(i)
                | Type::List(i)
                | Type::Set(i)
                | Type::Array { elem: i, .. }
                | Type::Slice { elem: i, .. }
                | Type::Ptr { inner: i, .. }
                | Type::NonNull(i) => omit_uninit_annotation(i),
                Type::Dict(k, v) | Type::Result(k, v) => {
                    omit_uninit_annotation(k) || omit_uninit_annotation(v)
                }
                Type::Struct { args, .. } | Type::Enum { args, .. } => {
                    args.iter().any(omit_uninit_annotation)
                }
                Type::Func { params, ret, .. } => {
                    params.iter().any(omit_uninit_annotation) || omit_uninit_annotation(ret)
                }
                _ => false,
            }
        }
        let ident = rust_ident(local);
        let uninit = matches!(
            ty,
            Type::Future(_)
                | Type::ForeignRust { .. }
                | Type::Opaque(_)
                | Type::CStr
                | Type::Result(..)
                | Type::Func {
                    tier: FuncTier::ExternC,
                    ..
                }
        );
        if self.needs_generic_default(ty) {
            format!("let mut {ident}: {};", self.rust_var_type(scope, local, ty))
        } else if uninit {
            if omit_uninit_annotation(ty) {
                format!("let mut {ident};")
            } else {
                format!("let mut {ident}: {};", self.rust_var_type(scope, local, ty))
            }
        } else {
            format!(
                "let mut {ident}: {} = {};",
                self.rust_var_type(scope, local, ty),
                self.default_value(ty)
            )
        }
    }

    fn emit_max_single_alloc_guard(&mut self) {
        if self.opts.alloc
            && let Some(limit) = self.opts.max_single_alloc_bytes
        {
            let limit_expr = if limit == u64::MAX {
                "u64::MAX".to_string()
            } else {
                format!("{limit}u64")
            };
            let alloc_mod = if self.is_standalone_core() {
                "aoclang_rt_alloc"
            } else {
                "aoclang::rt_alloc"
            };
            self.line(&format!(
                "{alloc_mod}::set_max_single_alloc_bytes({limit_expr});",
            ));
        }
    }

    fn emit_nostd_alloc_prelude(&mut self, is_submod: bool) {
        if self.opts.profile == CompileProfile::NoStd
            && self.opts.alloc
            && self.opts.entry_mode != EntryMode::ProgramBlock
        {
            if !is_submod {
                self.line("extern crate alloc;");
            }
            self.line("use alloc::boxed::Box;");
            self.line("use alloc::string::{String, ToString};");
            self.line("use alloc::vec::Vec;");
            self.line("use alloc::vec;");
            self.line("use alloc::format;");
            self.line("use alloc::collections::{BTreeMap, BTreeSet};");
        }
    }

    fn emit_trait_imports(&mut self, imports: &[crate::ast::ImportDecl]) {
        for decl in imports {
            if let crate::ast::ImportRoot::Package(p) = &decl.root
                && p == "rust"
                && let crate::ast::ImportSpec::Items(items) = &decl.spec
            {
                let base = decl.sub_path.join("::");
                for it in items {
                    let tail = it.path.join("::");
                    let full = if base.is_empty() {
                        tail.clone()
                    } else {
                        format!("{base}::{tail}")
                    };
                    if let Some(last) = it.path.last()
                        && matches!(
                            last.as_str(),
                            "Read"
                                | "Write"
                                | "BufRead"
                                | "AsyncReadExt"
                                | "AsyncWriteExt"
                                | "Serialize"
                                | "Deserialize"
                        )
                    {
                        self.line(&format!("use {full} as _;"));
                    }
                }
            }
        }
    }

    pub(super) fn rt_mod(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_core"
        } else {
            "aoclang::rt"
        }
    }

    pub(super) fn alloc_rt_mod(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_alloc::rt"
        } else {
            "aoclang::rt"
        }
    }

    pub(super) fn alloc_seq_mod(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_alloc::seq"
        } else {
            "aoclang::seq"
        }
    }

    pub(super) fn func_mod(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_alloc"
        } else {
            "aoclang::rt"
        }
    }

    pub(super) fn io_mod(&self) -> &'static str {
        if self.is_standalone_core() {
            if self.opts.profile == CompileProfile::Core {
                "aoclang_rt_std"
            } else if self.opts.alloc {
                "aoclang_rt_alloc"
            } else {
                "aoclang_rt_core"
            }
        } else {
            "aoclang"
        }
    }

    pub(super) fn call_seq_policy(&self, fn_name: &str, args: &str) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_alloc::seq::{fn_name}_policy({args}, {})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::seq::{fn_name}({args})")
        }
    }

    pub(super) fn call_rt_policy(&self, fn_name: &str, args: &str) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_alloc::rt::{fn_name}_policy({args}, {})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::{fn_name}({args})")
        }
    }

    pub(super) fn call_rt_core_bin(&self, fn_name: &str, a: &str, b: &str, line: u32) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::{fn_name}_policy({a}, {b}, {line}, {})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::{fn_name}({a}, {b}, {line})")
        }
    }

    pub(super) fn call_rt_core_neg(&self, sfx: &str, a: &str, line: u32) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::checked_neg_{sfx}_policy({a}, {line}, {})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::checked_neg_{sfx}({a}, {line})")
        }
    }

    pub(super) fn call_std_policy(&self, fn_name: &str, args: &str, line: u32) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_std::{fn_name}_policy({args}, {line}, {})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::{fn_name}({args}, {line})")
        }
    }

    pub(super) fn call_rt_at(&self, recv: &str, idx: &str, line: u32) -> String {
        self.call_rt_policy("at", &format!("{recv}, {idx}, {line}"))
    }

    pub(super) fn call_rt_at_mut(&self, recv_mut: &str, idx: &str, line: u32) -> String {
        self.call_rt_policy("at_mut", &format!("{recv_mut}, {idx}, {line}"))
    }

    pub(super) fn call_rt_char_at(&self, recv: &str, idx: &str, line: u32) -> String {
        self.call_rt_policy("char_at", &format!("{recv}, {idx}, {line}"))
    }

    pub(super) fn call_rt_dict_at(&self, recv: &str, key_ref: &str, line: u32) -> String {
        self.call_rt_policy("dict_at", &format!("{recv}, {key_ref}, {line}"))
    }

    pub(super) fn call_rt_dict_at_mut(&self, recv_mut: &str, key_ref: &str, line: u32) -> String {
        self.call_rt_policy("dict_at_mut", &format!("{recv_mut}, {key_ref}, {line}"))
    }

    pub(super) fn call_rt_check_unpack_len(
        &self,
        actual: &str,
        expected: usize,
        line: u32,
    ) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::check_unpack_len_policy({actual}, {expected}, {line}, {});",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::check_unpack_len({actual}, {expected}, {line});")
        }
    }

    fn no_return_call(&self, name: &str, line: u32) -> String {
        if self.is_standalone_core() {
            let pol = self.runtime_policy_expr();
            if self.opts.profile == CompileProfile::Core {
                format!("aoclang_rt_std::no_return_policy({name:?}, {line}, {pol})")
            } else {
                format!(
                    "aoclang_rt_core::fail_core({pol}, aoclang_rt_core::RuntimeErrorKind::NoReturn, {line}, \"no return\")"
                )
            }
        } else {
            format!("aoclang::rt::no_return({name:?}, {line})")
        }
    }

    pub(super) fn checked_overflow_fail(&self, line: u32, msg: &str) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::fail_core({}, aoclang_rt_core::RuntimeErrorKind::Overflow, {line}, {msg:?})",
                self.runtime_policy_expr()
            )
        } else {
            format!(
                "aoclang::rt::fail_kind(aoclang::rt::RuntimeErrorKind::Overflow, {line}, {msg:?})"
            )
        }
    }

    pub(super) fn index_oob_fail(&self, line: u32) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::fail_core({}, aoclang_rt_core::RuntimeErrorKind::IndexOutOfBounds, {line}, \"index out of bounds\")",
                self.runtime_policy_expr()
            )
        } else {
            format!(
                "aoclang::rt::fail_kind(aoclang::rt::RuntimeErrorKind::IndexOutOfBounds, {line}, \"индекс за пределами диапазона\")"
            )
        }
    }

    pub(super) fn user_fail_call(&self, line: u32, msg: &str) -> String {
        if self.is_standalone_core() {
            format!(
                "aoclang_rt_core::fail_core({}, aoclang_rt_core::RuntimeErrorKind::UserFail, {line}, {msg:?})",
                self.runtime_policy_expr()
            )
        } else {
            format!("aoclang::rt::fail({line}, {msg:?})")
        }
    }

    pub(super) fn fail_expr_call(&self, kind: &str, line: u32, msg_expr: &str) -> String {
        if self.is_standalone_core() {
            let pol = self.runtime_policy_expr();
            if self.opts.profile == CompileProfile::Core {
                format!(
                    "aoclang_rt_std::fail_kind_policy(aoclang_rt_core::RuntimeErrorKind::{kind}, {line}, {pol}, {msg_expr})"
                )
            } else {
                format!(
                    "aoclang_rt_core::fail_core({pol}, aoclang_rt_core::RuntimeErrorKind::{kind}, {line}, \"runtime error\")"
                )
            }
        } else {
            format!("aoclang::rt::fail({line}, {msg_expr})")
        }
    }

    fn assert_failed_call(&self, line: u32, msg_fn: &str) -> String {
        if self.is_standalone_core() {
            let pol = self.runtime_policy_expr();
            if self.opts.profile == CompileProfile::Core {
                format!("aoclang_rt_std::assert_failed_policy({line}, {pol}, {msg_fn})")
            } else {
                format!(
                    "aoclang_rt_core::fail_core({pol}, aoclang_rt_core::RuntimeErrorKind::AssertFailed, {line}, \"assert failed\")"
                )
            }
        } else {
            format!("aoclang::rt::assert_failed({line}, {msg_fn})")
        }
    }

    fn unwrap_opt_call(&self, opt_val: &str, line: u32) -> String {
        if self.is_standalone_core() {
            let pol = self.runtime_policy_expr();
            if self.opts.profile == CompileProfile::Core {
                format!("aoclang_rt_std::unwrap_opt_policy({opt_val}, {line}, {pol})")
            } else {
                format!(
                    "({opt_val}).unwrap_or_else(|| aoclang_rt_core::fail_core({pol}, aoclang_rt_core::RuntimeErrorKind::UnwrapNull, {line}, \"unwrap of null\"))"
                )
            }
        } else {
            format!("aoclang::rt::unwrap_opt({opt_val}, {line})")
        }
    }

    fn match_failed_call(&self, line: u32) -> String {
        if self.is_standalone_core() {
            self.fail_expr_call("MatchFailed", line, "\"не подошёл ни один вариант match\"")
        } else {
            format!("aoclang::rt::match_failed({line})")
        }
    }

    fn nominal_rust_path(&self, id: TypeId) -> String {
        let (def_mod, def_name) = if let Some(sd) = self.analysis.struct_defs.get(&id) {
            (sd.module_id, sd.name.as_str())
        } else if let Some(ed) = self.analysis.enum_defs.get(&id) {
            (ed.module_id, ed.name.as_str())
        } else {
            return format!("__AocType_{id}");
        };
        let cur_mod = self.scopes.last().and_then(module_of);
        let ident = rust_item_ident(def_name);
        if cur_mod == Some(def_mod) || (cur_mod.is_none() && def_mod == ROOT_MODULE_ID) {
            ident
        } else if def_mod == ROOT_MODULE_ID {
            format!("super::{ident}")
        } else if let Some(mod_ident) = self.module_idents.get(&def_mod) {
            if cur_mod.is_some_and(|m| m != ROOT_MODULE_ID) {
                format!("super::{mod_ident}::{ident}")
            } else {
                format!("{mod_ident}::{ident}")
            }
        } else {
            ident
        }
    }

    pub(super) fn is_copy_val(&self, ty: &Type) -> bool {
        let mut visited = HashSet::new();
        self.is_copy_val_rec(ty, &mut visited)
    }

    fn is_copy_val_rec(&self, ty: &Type, visited: &mut HashSet<TypeId>) -> bool {
        if ty.is_int() || ty.is_float() {
            return true;
        }
        match ty {
            Type::Bool
            | Type::Char
            | Type::StrSlice
            | Type::CStr
            | Type::Ptr { .. }
            | Type::NonNull(_)
            | Type::AABox(_)
            | Type::Segment(_)
            | Type::Ray(_)
            | Type::Line(_)
            | Type::Ball(_)
            | Type::VisScene
            | Type::Unit
            | Type::Null
            | Type::Never
            | Type::Slice { mutable: false, .. }
            | Type::Func {
                tier: FuncTier::FnPtr | FuncTier::ExternC,
                ..
            } => true,
            Type::ForeignRust { copy, args, .. } => {
                *copy && args.iter().all(|a| self.is_copy_val_rec(a, visited))
            }
            Type::Struct { id, args } => {
                if !args.iter().all(|a| self.is_copy_val_rec(a, visited)) {
                    return false;
                }
                self.analysis.struct_defs.get(id).is_some_and(|s| {
                    if s.is_bitfield || s.derives.iter().any(|d| d == "Copy") {
                        return true;
                    }
                    if s.is_union && visited.insert(*id) {
                        let gmap: HashMap<String, Type> = s
                            .generics
                            .iter()
                            .zip(args)
                            .map(|(g, a)| (g.name.clone(), a.clone()))
                            .collect();
                        let ok = s.fields.iter().all(|(_, _, t)| {
                            let sub = subst_generic_type(t, &gmap);
                            self.is_copy_val_rec(&sub, visited)
                        });
                        visited.remove(id);
                        return ok;
                    }
                    false
                })
            }
            Type::Enum { id, args } => {
                args.iter().all(|a| self.is_copy_val_rec(a, visited))
                    && self
                        .analysis
                        .enum_defs
                        .get(id)
                        .is_some_and(|e| e.derives.iter().any(|d| d == "Copy"))
            }
            Type::Tuple(items) => items.iter().all(|t| self.is_copy_val_rec(t, visited)),
            Type::Opt(inner) | Type::Array { elem: inner, .. } => {
                self.is_copy_val_rec(inner, visited)
            }
            Type::Result(ok, err) => {
                self.is_copy_val_rec(ok, visited) && self.is_copy_val_rec(err, visited)
            }
            _ => false,
        }
    }

    pub(super) fn rust_type(&self, ty: &Type) -> String {
        match ty {
            Type::Struct { id, args } | Type::Enum { id, args } => {
                let path = self.nominal_rust_path(*id);
                if args.is_empty() {
                    path
                } else {
                    format!(
                        "{path}<{}>",
                        args.iter()
                            .map(|a| self.rust_type(a))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Type::Opaque(id) => self.nominal_rust_path(*id),
            Type::Ptr { mutable, inner } => {
                if *mutable {
                    format!("*mut {}", self.rust_type(inner))
                } else {
                    format!("*const {}", self.rust_type(inner))
                }
            }
            Type::NonNull(inner) => format!("core::ptr::NonNull<{}>", self.rust_type(inner)),
            Type::CStr => "&'static core::ffi::CStr".to_string(),
            Type::CString => self.cstring_path().to_string(),
            Type::ForeignRust { path, args, .. } => {
                if args.is_empty() {
                    path.clone()
                } else {
                    format!(
                        "{path}<{}>",
                        args.iter()
                            .map(|a| self.rust_type(a))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Type::Future(inner) => format!("/* Future<{}> */ _", self.rust_type(inner)),
            Type::VisScene => format!("{}::vis::VisScene", self.io_mod()),
            Type::List(item) => format!("Vec<{}>", self.rust_type(item)),
            Type::Tuple(items) => {
                let parts = items
                    .iter()
                    .map(|i| self.rust_type(i))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({parts},)")
            }
            Type::Dict(key, value) => format!(
                "{}::BTreeMap<{}, {}>",
                self.collections_mod(),
                self.rust_type(key),
                self.rust_type(value)
            ),
            Type::Set(item) => format!(
                "{}::BTreeSet<{}>",
                self.collections_mod(),
                self.rust_type(item)
            ),
            Type::Opt(inner) => format!("Option<{}>", self.rust_type(inner)),
            Type::Result(ok, err) => {
                format!("Result<{}, {}>", self.rust_type(ok), self.rust_type(err))
            }
            Type::Slice { elem, mutable } => {
                if *mutable {
                    format!("&mut [{}]", self.rust_type(elem))
                } else {
                    format!("&[{}]", self.rust_type(elem))
                }
            }
            Type::Array { elem, len } => format!("[{}; {len}]", self.rust_type(elem)),
            Type::Func { tier, params, ret } => match tier {
                FuncTier::FnPtr => {
                    let ps: Vec<String> = params
                        .iter()
                        .map(|p| format!("&{}", self.rust_type(p)))
                        .collect();
                    format!("fn({}) -> {}", ps.join(", "), self.rust_type(ret))
                }
                FuncTier::ExternC => {
                    let ps: Vec<String> = params.iter().map(|p| self.rust_type(p)).collect();
                    format!(
                        "extern \"C\" fn({}) -> {}",
                        ps.join(", "),
                        self.rust_type(ret)
                    )
                }
                FuncTier::Local => {
                    let mut parts: Vec<String> = params.iter().map(|p| self.rust_type(p)).collect();
                    parts.push(self.rust_type(ret));
                    format!(
                        "{}::LocalFunc{}<'static, {}>",
                        self.func_mod(),
                        params.len(),
                        parts.join(", ")
                    )
                }
                FuncTier::Sync => {
                    let mut parts: Vec<String> = params.iter().map(|p| self.rust_type(p)).collect();
                    parts.push(self.rust_type(ret));
                    format!(
                        "{}::SyncFunc{}<'static, {}>",
                        self.func_mod(),
                        params.len(),
                        parts.join(", ")
                    )
                }
            },
            _ => rust_type(ty),
        }
    }

    pub(super) fn is_packed_non_union_struct(&self, id: TypeId) -> bool {
        self.analysis
            .struct_defs
            .get(&id)
            .is_some_and(|sd| !sd.is_union && crate::infer::struct_is_packed(sd))
    }

    fn split_packed_attr_chain<'e>(&self, mut expr: &'e Expr) -> (&'e Expr, Vec<String>) {
        let mut fields = Vec::new();
        while let ExprKind::Attr { recv, name } = &expr.kind {
            if let Type::Struct { id, .. } = self.ty(recv)
                && self.is_packed_non_union_struct(id)
            {
                fields.push(rust_item_ident(name));
                expr = recv;
            } else {
                break;
            }
        }
        fields.reverse();
        (expr, fields)
    }

    #[allow(dead_code)]
    fn record_user_symbol(&mut self, rust_ident: &str, aoc_name: &str, decl_line: u32) {
        let scope_id = self
            .scopes
            .last()
            .map_or_else(|| "mod".to_string(), |s| format!("{s:?}"));
        let origin = if rust_ident.starts_with("__ctx") || rust_ident == "c" {
            crate::map::SymbolOrigin::HiddenCtx
        } else if is_temp_ident(rust_ident) || rust_ident.starts_with("__pipe_") {
            crate::map::SymbolOrigin::CompilerTemp {
                role: "temp".to_string(),
            }
        } else {
            crate::map::SymbolOrigin::UserBinding {
                aoc_name: aoc_name.to_string(),
                decl_line,
                scope_id,
            }
        };
        let pos = self.out.len();
        self.aocmap.push_symbol(
            &self.rs_file,
            pos,
            pos + rust_ident.len(),
            rust_ident,
            origin,
        );
    }

    pub(super) fn default_value(&self, ty: &Type) -> String {
        let mut visited = HashSet::new();
        self.default_value_rec(ty, &mut visited)
    }

    fn default_value_rec(&self, ty: &Type, visited: &mut HashSet<TypeId>) -> String {
        match ty {
            Type::Struct { id, args } => {
                if let Some(sdef) = self.analysis.struct_defs.get(id)
                    && (sdef.generics.is_empty() || sdef.generics.len() == args.len())
                    && visited.insert(*id)
                {
                    let gmap: HashMap<String, Type> = sdef
                        .generics
                        .iter()
                        .zip(args)
                        .map(|(g, a)| (g.name.clone(), a.clone()))
                        .collect();
                    let path = self.nominal_rust_path(*id);
                    let turbo = self.generic_turbofish(args);
                    let res = if sdef.is_bitfield {
                        let backing_default = sdef.bitfield_backing.as_ref().map_or_else(
                            || "0".to_string(),
                            |b| self.default_value_rec(b, visited),
                        );
                        format!("{path}::new({backing_default})")
                    } else if sdef.is_union {
                        if let Some((n, _, fty)) = sdef.fields.first() {
                            let sub_ty = subst_generic_type(fty, &gmap);
                            let val = if self.is_copy_val(&sub_ty) {
                                self.default_value_rec(&sub_ty, visited)
                            } else {
                                format!(
                                    "core::mem::ManuallyDrop::new({})",
                                    self.default_value_rec(&sub_ty, visited)
                                )
                            };
                            format!("{path}{turbo} {{ {}: {val} }}", rust_item_ident(n))
                        } else {
                            "unsafe { core::mem::zeroed() }".to_string()
                        }
                    } else {
                        let fields: Vec<String> = sdef
                            .fields
                            .iter()
                            .map(|(n, _, fty)| {
                                let sub_ty = subst_generic_type(fty, &gmap);
                                format!(
                                    "{}: {}",
                                    rust_item_ident(n),
                                    self.default_value_rec(&sub_ty, visited)
                                )
                            })
                            .collect();
                        format!("{path}{turbo} {{ {} }}", fields.join(", "))
                    };
                    visited.remove(id);
                    return res;
                }
                "Default::default()".to_string()
            }
            Type::Enum { id, args } => {
                if let Some(edef) = self.analysis.enum_defs.get(id)
                    && (edef.generics.is_empty() || edef.generics.len() == args.len())
                    && let Some((vname, vk)) = edef.variants.first()
                    && visited.insert(*id)
                {
                    let gmap: HashMap<String, Type> = edef
                        .generics
                        .iter()
                        .zip(args)
                        .map(|(g, a)| (g.name.clone(), a.clone()))
                        .collect();
                    let path = self.nominal_rust_path(*id);
                    let turbo = self.generic_turbofish(args);
                    let vident = rust_item_ident(vname);
                    let res = match vk {
                        EnumVariantInfo::Unit => format!("{path}{turbo}::{vident}"),
                        EnumVariantInfo::Tuple(ts) => format!(
                            "{path}{turbo}::{vident}({})",
                            ts.iter()
                                .map(|t| {
                                    let sub_t = subst_generic_type(t, &gmap);
                                    self.default_value_rec(&sub_t, visited)
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        EnumVariantInfo::Struct(fs) => format!(
                            "{path}{turbo}::{vident} {{ {} }}",
                            fs.iter()
                                .map(|(n, _, t)| {
                                    let sub_t = subst_generic_type(t, &gmap);
                                    format!(
                                        "{}: {}",
                                        rust_item_ident(n),
                                        self.default_value_rec(&sub_t, visited)
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    };
                    visited.remove(id);
                    return res;
                }
                "Default::default()".to_string()
            }
            Type::CString => format!("{}::default()", self.cstring_path()),
            Type::Dict(_, _) => format!("{}::BTreeMap::new()", self.collections_mod()),
            Type::Set(_) => format!("{}::BTreeSet::new()", self.collections_mod()),
            Type::Tuple(items) => format!(
                "({})",
                items
                    .iter()
                    .map(|i| self.default_value_rec(i, visited))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Type::Array { elem, len } => {
                if self.is_copy_val(elem) {
                    format!("[{}; {len}]", self.default_value_rec(elem, visited))
                } else {
                    format!(
                        "core::array::from_fn(|_| {})",
                        self.default_value_rec(elem, visited)
                    )
                }
            }
            Type::VisScene => format!("{}::vis::VisScene::default()", self.io_mod()),
            Type::Result(_, err) => format!("Err({})", self.default_value_rec(err, visited)),
            Type::Func { tier, params, ret } => match tier {
                FuncTier::FnPtr => {
                    let ps: Vec<String> = params
                        .iter()
                        .map(|p| format!("_: &{}", self.rust_type(p)))
                        .collect();
                    format!(
                        "((|{}| {}) as {})",
                        ps.join(", "),
                        self.default_value_rec(ret, visited),
                        self.rust_type(ty)
                    )
                }
                FuncTier::ExternC => {
                    let ps: Vec<String> = params
                        .iter()
                        .map(|p| format!("_: {}", self.rust_type(p)))
                        .collect();
                    let ret_sig = if **ret == Type::Unit {
                        String::new()
                    } else {
                        format!(" -> {}", self.rust_type(ret))
                    };
                    format!(
                        "{{ extern \"C\" fn __aoc_uninit({}){ret_sig} {{ unreachable!() }} __aoc_uninit }}",
                        ps.join(", ")
                    )
                }
                FuncTier::Local => {
                    let mut parts: Vec<String> = params.iter().map(|p| self.rust_type(p)).collect();
                    parts.push(self.rust_type(ret));
                    format!(
                        "{}::LocalFunc{}::<{}>::empty()",
                        self.func_mod(),
                        params.len(),
                        parts.join(", ")
                    )
                }
                FuncTier::Sync => {
                    let mut parts: Vec<String> = params.iter().map(|p| self.rust_type(p)).collect();
                    parts.push(self.rust_type(ret));
                    format!(
                        "{}::SyncFunc{}::<{}>::empty()",
                        self.func_mod(),
                        params.len(),
                        parts.join(", ")
                    )
                }
            },
            _ => default_value(ty),
        }
    }

    fn generic_turbofish(&self, args: &[Type]) -> String {
        if args.is_empty() || !args.iter().all(is_concrete_type_arg) {
            return String::new();
        }
        let rargs: Vec<String> = args.iter().map(|a| self.rust_type(a)).collect();
        format!("::<{}>", rargs.join(", "))
    }

    pub(super) fn needs_generic_default(&self, ty: &Type) -> bool {
        let mut visited = HashSet::new();
        self.needs_generic_default_rec(ty, &mut visited)
    }

    fn needs_generic_default_rec(&self, ty: &Type, visited: &mut HashSet<TypeId>) -> bool {
        match ty {
            Type::Generic(_) => true,
            Type::Tuple(items) => items
                .iter()
                .any(|t| self.needs_generic_default_rec(t, visited)),
            Type::Array { elem, .. } => self.needs_generic_default_rec(elem, visited),
            Type::Result(_, err) => self.needs_generic_default_rec(err, visited),
            Type::Func {
                tier: FuncTier::FnPtr | FuncTier::ExternC,
                params,
                ret,
            } => {
                params
                    .iter()
                    .any(|p| self.needs_generic_default_rec(p, visited))
                    || self.needs_generic_default_rec(ret, visited)
            }
            Type::Struct { id, args } if !args.is_empty() => {
                let Some(sdef) = self.analysis.struct_defs.get(id) else {
                    return false;
                };
                if !visited.insert(*id) {
                    return false;
                }
                let gmap: HashMap<String, Type> = sdef
                    .generics
                    .iter()
                    .zip(args)
                    .map(|(g, a)| (g.name.clone(), a.clone()))
                    .collect();
                let needs = if sdef.is_union {
                    sdef.fields.first().is_some_and(|(_, _, fty)| {
                        let sub = subst_generic_type(fty, &gmap);
                        self.needs_generic_default_rec(&sub, visited)
                    })
                } else {
                    sdef.fields.iter().any(|(_, _, fty)| {
                        let sub = subst_generic_type(fty, &gmap);
                        self.needs_generic_default_rec(&sub, visited)
                    })
                };
                visited.remove(id);
                needs
            }
            Type::Enum { id, args } if !args.is_empty() => {
                let Some(edef) = self.analysis.enum_defs.get(id) else {
                    return false;
                };
                let Some((_, vk)) = edef.variants.first() else {
                    return false;
                };
                if !visited.insert(*id) {
                    return false;
                }
                let gmap: HashMap<String, Type> = edef
                    .generics
                    .iter()
                    .zip(args)
                    .map(|(g, a)| (g.name.clone(), a.clone()))
                    .collect();
                let needs = match vk {
                    EnumVariantInfo::Unit => false,
                    EnumVariantInfo::Tuple(ts) => ts.iter().any(|t| {
                        let sub = subst_generic_type(t, &gmap);
                        self.needs_generic_default_rec(&sub, visited)
                    }),
                    EnumVariantInfo::Struct(fs) => fs.iter().any(|(_, _, t)| {
                        let sub = subst_generic_type(t, &gmap);
                        self.needs_generic_default_rec(&sub, visited)
                    }),
                };
                visited.remove(id);
                needs
            }
            _ => false,
        }
    }

    fn push_rust_generic_bound(&self, b: &str, out: &mut Vec<String>) {
        let mut add = |trait_name: String| {
            if !out.iter().any(|existing| existing == &trait_name) {
                out.push(trait_name);
            }
        };
        match b {
            "Eq" => {
                add("PartialEq".to_string());
                add("Eq".to_string());
            }
            "Ord" => {
                add("PartialOrd".to_string());
                add("Ord".to_string());
            }
            "Show" | "Display" => {
                let tr = if self.opts.alloc {
                    self.show_trait_path()
                } else {
                    self.show_core_trait_path()
                };
                add(tr.to_string());
            }
            "AocCmp" => {
                add(self.aoc_cmp_trait_path().to_string());
            }
            "Debug" => add("core::fmt::Debug".to_string()),
            "Hash" => add("core::hash::Hash".to_string()),
            other => add(other.to_string()),
        }
    }

    fn format_generics_decl(&self, generics: &[GenericParam]) -> String {
        self.format_generics_decl_with_inferred(generics, None)
    }

    fn format_generics_decl_with_inferred(
        &self,
        generics: &[GenericParam],
        body_scope: Option<&Scope>,
    ) -> String {
        if generics.is_empty() {
            return String::new();
        }
        let inferred_map = body_scope.and_then(|sc| self.analysis.inferred_fn_bounds.get(sc));
        let parts: Vec<String> = generics
            .iter()
            .map(|g| {
                let mut expanded: Vec<String> = Vec::new();
                for b in &g.bounds {
                    self.push_rust_generic_bound(b, &mut expanded);
                }
                if let Some(inferred) = inferred_map.and_then(|m| m.get(&g.name)) {
                    for b in inferred {
                        self.push_rust_generic_bound(b, &mut expanded);
                    }
                }
                if expanded.is_empty() {
                    g.name.clone()
                } else {
                    format!("{}: {}", g.name, expanded.join(" + "))
                }
            })
            .collect();
        format!("<{}>", parts.join(", "))
    }

    #[allow(clippy::only_used_in_recursion)]
    fn rust_type_expr(&self, module_id: usize, te: &TypeExpr) -> String {
        match te {
            TypeExpr::Unit => "()".to_string(),
            TypeExpr::StrSlice => "&'static str".to_string(),
            TypeExpr::Ptr { mutable, inner } => {
                if *mutable {
                    format!("*mut {}", self.rust_type_expr(module_id, inner))
                } else {
                    format!("*const {}", self.rust_type_expr(module_id, inner))
                }
            }
            TypeExpr::Opt(inner) => format!("Option<{}>", self.rust_type_expr(module_id, inner)),
            TypeExpr::Tuple(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|i| self.rust_type_expr(module_id, i))
                    .collect();
                format!("({},)", parts.join(", "))
            }
            TypeExpr::Slice { elem, mutable } => {
                if *mutable {
                    format!("&mut [{}]", self.rust_type_expr(module_id, elem))
                } else {
                    format!("&[{}]", self.rust_type_expr(module_id, elem))
                }
            }
            TypeExpr::Array { elem, len } => {
                format!("[{}; {len}]", self.rust_type_expr(module_id, elem))
            }
            TypeExpr::FnPtr { tier, params, ret } => {
                let r = ret
                    .as_ref()
                    .map_or_else(|| "()".to_string(), |rt| self.rust_type_expr(module_id, rt));
                match tier {
                    FuncTier::FnPtr => {
                        let ps: Vec<String> = params
                            .iter()
                            .map(|p| format!("&{}", self.rust_type_expr(module_id, p)))
                            .collect();
                        format!("fn({}) -> {r}", ps.join(", "))
                    }
                    FuncTier::ExternC => {
                        let ps: Vec<String> = params
                            .iter()
                            .map(|p| self.rust_type_expr(module_id, p))
                            .collect();
                        format!("extern \"C\" fn({}) -> {r}", ps.join(", "))
                    }
                    FuncTier::Local => {
                        let mut parts: Vec<String> = params
                            .iter()
                            .map(|p| self.rust_type_expr(module_id, p))
                            .collect();
                        parts.push(r);
                        format!(
                            "{}::LocalFunc{}<'static, {}>",
                            self.func_mod(),
                            params.len(),
                            parts.join(", ")
                        )
                    }
                    FuncTier::Sync => {
                        let mut parts: Vec<String> = params
                            .iter()
                            .map(|p| self.rust_type_expr(module_id, p))
                            .collect();
                        parts.push(r);
                        format!(
                            "{}::SyncFunc{}<'static, {}>",
                            self.func_mod(),
                            params.len(),
                            parts.join(", ")
                        )
                    }
                }
            }
            TypeExpr::Named { path, args } => {
                let rargs: Vec<String> = args
                    .iter()
                    .map(|a| self.rust_type_expr(module_id, a))
                    .collect();
                if path.len() == 1 {
                    match path[0].as_str() {
                        "int" | "i64" => return "i64".to_string(),
                        "i8" | "i16" | "i32" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
                        | "u128" | "usize" | "f32" | "bool" | "char" => return path[0].clone(),
                        "float" | "f64" => return "f64".to_string(),
                        "str" => return "String".to_string(),
                        "Bytes" => return "Vec<u8>".to_string(),
                        "List" => return format!("Vec<{}>", rargs.join(", ")),
                        "Set" => {
                            return format!(
                                "{}::BTreeSet<{}>",
                                self.collections_mod(),
                                rargs.join(", ")
                            );
                        }
                        "Dict" => {
                            return format!(
                                "{}::BTreeMap<{}>",
                                self.collections_mod(),
                                rargs.join(", ")
                            );
                        }
                        "Opt" | "Option" => return format!("Option<{}>", rargs.join(", ")),
                        "Result" => return format!("Result<{}>", rargs.join(", ")),
                        "NonNull" => return format!("core::ptr::NonNull<{}>", rargs.join(", ")),
                        "CStr" => return "&'static core::ffi::CStr".to_string(),
                        "CString" => return self.cstring_path().to_string(),
                        "Grid" => return self.rust_type(&Type::Grid),
                        "RectIndex" => return self.rust_type(&Type::RectIndex),
                        "Bits" => return self.rust_type(&Type::Bits),
                        "AABox" => return self.rust_type(&Type::AABox(2)),
                        "VisScene" => return format!("{}::vis::VisScene", self.io_mod()),
                        "c_void" => return "core::ffi::c_void".to_string(),
                        "c_char" | "c_int" | "c_uint" | "c_long" | "c_ulong" => {
                            return format!("core::ffi::{}", path[0]);
                        }
                        "c_size_t" => return "usize".to_string(),
                        _ => {}
                    }
                    let base = rust_item_ident(&path[0]);
                    if rargs.is_empty() {
                        base
                    } else {
                        format!("{base}<{}>", rargs.join(", "))
                    }
                } else {
                    if rargs.is_empty()
                        && (path.as_slice() == ["vis", "VisScene"]
                            || path.as_slice() == ["std", "vis", "VisScene"])
                    {
                        return format!("{}::vis::VisScene", self.io_mod());
                    }
                    let ident = path
                        .iter()
                        .map(|s| rust_item_ident(s))
                        .collect::<Vec<_>>()
                        .join("::");
                    if rargs.is_empty() {
                        ident
                    } else {
                        format!("{ident}<{}>", rargs.join(", "))
                    }
                }
            }
        }
    }

    fn show_core_trait_path(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_core::ShowCore"
        } else {
            "aoclang::rt_core::ShowCore"
        }
    }

    fn show_trait_path(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_alloc::Show"
        } else {
            "aoclang::Show"
        }
    }

    fn aoc_cmp_trait_path(&self) -> &'static str {
        if self.is_standalone_core() {
            "aoclang_rt_alloc::seq::AocCmp"
        } else {
            "aoclang::seq::AocCmp"
        }
    }

    fn format_generics_args(&self, generics: &[GenericParam]) -> String {
        if generics.is_empty() {
            return String::new();
        }
        let names: Vec<String> = generics.iter().map(|g| rust_item_ident(&g.name)).collect();
        format!("<{}>", names.join(", "))
    }

    fn format_generics_where(&self, generics: &[GenericParam], bound: &str) -> String {
        if generics.is_empty() {
            return String::new();
        }
        let preds: Vec<String> = generics
            .iter()
            .map(|g| format!("{}: {bound}", rust_item_ident(&g.name)))
            .collect();
        format!(" where {}", preds.join(", "))
    }

    fn emit_derive_and_repr(&mut self, attrs: &[Attr], target_ty: Option<&Type>) {
        let mut explicit_derives: Vec<String> = Vec::new();
        let mut is_packed = false;
        let mut is_pinned = false;
        for attr in attrs {
            if attr.name == "pinned" {
                is_pinned = true;
            } else if attr.name == "repr" && !attr.args.is_empty() {
                if attr.args.iter().any(|a| {
                    let t = a.trim();
                    t == "packed" || t.starts_with("packed(")
                }) {
                    is_packed = true;
                }
                self.line(&format!("#[repr({})]", attr.args.join(", ")));
            } else if attr.name == "derive" {
                for d in &attr.args {
                    let cleaned = d.trim();
                    let cleaned = cleaned.strip_prefix("rust::").unwrap_or(cleaned);
                    match cleaned {
                        "Eq" => {
                            if !explicit_derives.iter().any(|x| x == "PartialEq") {
                                explicit_derives.push("PartialEq".to_string());
                            }
                            if !explicit_derives.iter().any(|x| x == "Eq") {
                                explicit_derives.push("Eq".to_string());
                            }
                        }
                        "Ord" => {
                            if !explicit_derives.iter().any(|x| x == "PartialOrd") {
                                explicit_derives.push("PartialOrd".to_string());
                            }
                            if !explicit_derives.iter().any(|x| x == "Ord") {
                                explicit_derives.push("Ord".to_string());
                            }
                        }
                        "Serialize" | "serde::Serialize" => {
                            if !explicit_derives.iter().any(|x| x == "serde::Serialize") {
                                explicit_derives.push("serde::Serialize".to_string());
                            }
                        }
                        "Deserialize" | "serde::Deserialize" => {
                            if !explicit_derives.iter().any(|x| x == "serde::Deserialize") {
                                explicit_derives.push("serde::Deserialize".to_string());
                            }
                        }
                        other => {
                            if !explicit_derives.iter().any(|x| x == other) {
                                explicit_derives.push(other.to_string());
                            }
                        }
                    }
                }
            }
        }
        let mut derives: Vec<String> = Vec::new();
        let push_unique = |list: &mut Vec<String>, item: &str| {
            if !list.iter().any(|x| x == item) {
                list.push(item.to_string());
            }
        };
        if let Some(ty) = target_ty {
            let sd = &self.analysis.struct_defs;
            let ed = &self.analysis.enum_defs;
            if !is_pinned && crate::infer::type_can_clone(ty, sd, ed) {
                push_unique(&mut derives, "Clone");
                if is_packed {
                    push_unique(&mut derives, "Copy");
                }
            }
            if crate::infer::type_can_debug(ty, sd, ed) {
                push_unique(&mut derives, "Debug");
            }
            if crate::infer::type_can_derive_comparison(
                ty,
                crate::infer::ComparisonTrait::Ord,
                sd,
                ed,
            ) {
                push_unique(&mut derives, "PartialEq");
                push_unique(&mut derives, "Eq");
                push_unique(&mut derives, "PartialOrd");
                push_unique(&mut derives, "Ord");
                if crate::infer::type_can_derive_comparison(
                    ty,
                    crate::infer::ComparisonTrait::Hash,
                    sd,
                    ed,
                ) {
                    push_unique(&mut derives, "Hash");
                }
            } else if crate::infer::type_can_derive_comparison(
                ty,
                crate::infer::ComparisonTrait::PartialOrd,
                sd,
                ed,
            ) {
                push_unique(&mut derives, "PartialEq");
                push_unique(&mut derives, "PartialOrd");
            } else if crate::infer::type_can_derive_comparison(
                ty,
                crate::infer::ComparisonTrait::PartialEq,
                sd,
                ed,
            ) {
                push_unique(&mut derives, "PartialEq");
            }
        } else if !is_packed && !is_pinned {
            push_unique(&mut derives, "Clone");
            push_unique(&mut derives, "Debug");
            push_unique(&mut derives, "PartialEq");
        }
        for d in explicit_derives {
            push_unique(&mut derives, &d);
        }
        if !derives.is_empty() {
            self.line(&format!("#[derive({})]", derives.join(", ")));
        }
    }

    fn custom_show_ids(&self, core_only: bool) -> HashSet<TypeId> {
        let alloc = if core_only { false } else { self.opts.alloc };
        let mut out = HashSet::new();
        for &id in self
            .analysis
            .struct_defs
            .keys()
            .chain(self.analysis.enum_defs.keys())
        {
            if let Some((_, fn_key, ret)) = crate::infer::find_custom_show_method(
                id,
                self.opts.alloc,
                &self.analysis.functions,
                &self.analysis.impl_methods,
                &self.analysis.fn_sigs,
                |t| t.clone(),
            ) && (alloc || self.opts.alloc || ret == Type::StrSlice)
            {
                let mode = self
                    .analysis
                    .param_modes
                    .get(&fn_key)
                    .and_then(|m| m.first())
                    .copied();
                let ty = if self.analysis.enum_defs.contains_key(&id) {
                    Type::Enum {
                        id,
                        args: Vec::new(),
                    }
                } else {
                    Type::Struct {
                        id,
                        args: Vec::new(),
                    }
                };
                if mode == Some(ParamMode::Read)
                    || self.is_copy_val(&ty)
                    || crate::infer::type_can_clone(
                        &ty,
                        &self.analysis.struct_defs,
                        &self.analysis.enum_defs,
                    )
                {
                    out.insert(id);
                }
            }
        }
        out
    }

    fn custom_show_override(
        &self,
        type_id: TypeId,
        target_name: &str,
        ty: &Type,
        type_generics: &[GenericParam],
        items: &[TopItem],
    ) -> Option<(String, String, Type)> {
        let (mname, fn_key, ret_ty) = crate::infer::find_custom_show_method(
            type_id,
            self.opts.alloc,
            &self.analysis.functions,
            &self.analysis.impl_methods,
            &self.analysis.fn_sigs,
            |t| t.clone(),
        )?;
        let fn_ident = &fn_key.1;
        let mode = self
            .analysis
            .param_modes
            .get(&fn_key)
            .and_then(|m| m.first())
            .copied();
        let (call_expr, needs_clone) = match mode {
            Some(ParamMode::Read) => (format!("{fn_ident}(self)"), false),
            Some(ParamMode::Mutate) => {
                if !(self.is_copy_val(ty)
                    || crate::infer::type_can_clone(
                        ty,
                        &self.analysis.struct_defs,
                        &self.analysis.enum_defs,
                    ))
                {
                    return None;
                }
                (
                    format!("{{ let mut __s = (*self).clone(); {fn_ident}(&mut __s) }}"),
                    true,
                )
            }
            _ => {
                if !(self.is_copy_val(ty)
                    || crate::infer::type_can_clone(
                        ty,
                        &self.analysis.struct_defs,
                        &self.analysis.enum_defs,
                    ))
                {
                    return None;
                }
                (format!("{fn_ident}((*self).clone())"), true)
            }
        };
        let mut merged: Vec<GenericParam> = type_generics.to_vec();
        if let Some(imp) = items.iter().find_map(|it| match it {
            TopItem::Impl(imp)
                if imp.target == target_name
                    && imp.methods.iter().any(
                        |(_, m)| matches!(&m.kind, StmtKind::FnDef { name, .. } if name == &mname),
                    ) =>
            {
                Some(imp)
            }
            _ => None,
        }) {
            for g in &mut merged {
                if let Some(ig) = imp.generics.iter().find(|ig| ig.name == g.name) {
                    for b in &ig.bounds {
                        if !g.bounds.iter().any(|existing| existing == b) {
                            g.bounds.push(b.clone());
                        }
                    }
                }
            }
        }
        if needs_clone {
            for g in &mut merged {
                if !g.bounds.iter().any(|b| b == "Clone") {
                    g.bounds.push("Clone".to_string());
                }
            }
        }
        let body_scope = match &fn_key.0 {
            Scope::Module(module_id) => Some(Scope::ModFn {
                module_id: *module_id,
                name: fn_key.1.clone(),
            }),
            _ => None,
        };
        let impl_gens = self.format_generics_decl_with_inferred(&merged, body_scope.as_ref());
        Some((impl_gens, call_expr, ret_ty))
    }

    fn emit_struct_show_impls(
        &mut self,
        s: &StructDecl,
        struct_id: TypeId,
        ty: &Type,
        is_packed: bool,
        items: &[TopItem],
    ) {
        let ident = rust_item_ident(&s.name);
        let impl_gens = self.format_generics_decl(&s.generics);
        let ty_args = self.format_generics_args(&s.generics);
        let sd = &self.analysis.struct_defs;
        let ed = &self.analysis.enum_defs;
        let custom = self.custom_show_override(struct_id, &s.name, ty, &s.generics, items);

        if let Some((c_impl_gens, call_expr, ret_ty)) = custom {
            if ret_ty == Type::StrSlice || self.opts.alloc {
                let tr = self.show_core_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl{c_impl_gens} {tr} for {ident}{ty_args} {{"));
                self.indent += 1;
                self.line(
                    "fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {",
                );
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.write_str(__s.as_ref())");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
            if self.opts.alloc {
                let tr = self.show_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl{c_impl_gens} {tr} for {ident}{ty_args} {{"));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.push_str(__s.as_ref());");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        } else {
            let custom_core = self.custom_show_ids(true);
            let custom_alloc = self.custom_show_ids(false);
            if crate::infer::type_can_show_with_custom(ty, true, sd, ed, &custom_core) {
                let tr = self.show_core_trait_path();
                let where_cl = self.format_generics_where(&s.generics, tr);
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line(
                    "fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {",
                );
                self.indent += 1;
                if s.fields.is_empty() {
                    self.line(&format!("out.write_str({:?})", format!("{} {{}}", s.name)));
                } else {
                    self.line(&format!("out.write_str({:?})?;", format!("{} {{ ", s.name)));
                    for (idx, f) in s.fields.iter().enumerate() {
                        let fident = rust_item_ident(&f.name);
                        if idx > 0 {
                            self.line("out.write_str(\", \")?;");
                        }
                        self.line(&format!("out.write_str({:?})?;", format!("{}: ", f.name)));
                        if is_packed {
                            self.line(&format!(
                                "{{ let __f = self.{fident}; {tr}::show_core(&__f, out)?; }}"
                            ));
                        } else {
                            self.line(&format!("{tr}::show_core(&self.{fident}, out)?;"));
                        }
                    }
                    self.line("out.write_str(\" }\")");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }

            if self.opts.alloc
                && crate::infer::type_can_show_with_custom(ty, false, sd, ed, &custom_alloc)
            {
                let tr = self.show_trait_path();
                let where_cl = self.format_generics_where(&s.generics, tr);
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                if s.fields.is_empty() {
                    self.line(&format!("out.push_str({:?});", format!("{} {{}}", s.name)));
                } else {
                    self.line(&format!("out.push_str({:?});", format!("{} {{ ", s.name)));
                    for (idx, f) in s.fields.iter().enumerate() {
                        let fident = rust_item_ident(&f.name);
                        if idx > 0 {
                            self.line("out.push_str(\", \");");
                        }
                        self.line(&format!("out.push_str({:?});", format!("{}: ", f.name)));
                        if is_packed {
                            self.line(&format!(
                                "{{ let __f = self.{fident}; {tr}::show(&__f, out); }}"
                            ));
                        } else {
                            self.line(&format!("{tr}::show(&self.{fident}, out);"));
                        }
                    }
                    self.line("out.push_str(\" }\");");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        }

        if self.opts.alloc {
            let tr = self.aoc_cmp_trait_path();
            if crate::infer::type_can_derive_comparison(
                ty,
                crate::infer::ComparisonTrait::Ord,
                sd,
                ed,
            ) {
                let where_cl = self.format_generics_where(&s.generics, "core::cmp::Ord");
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {");
                self.indent += 1;
                self.line("core::cmp::Ord::cmp(self, other)");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            } else if crate::infer::type_can_aoc_cmp(ty, sd, ed) {
                let where_cl = self.format_generics_where(&s.generics, tr);
                self.line("#[allow(clippy::all, unused_variables)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {");
                self.indent += 1;
                for f in &s.fields {
                    let fident = rust_item_ident(&f.name);
                    if is_packed {
                        self.line(&format!(
                            "{{ let __a = self.{fident}; let __b = other.{fident}; let __o = {tr}::aoc_cmp(&__a, &__b); if __o != core::cmp::Ordering::Equal {{ return __o; }} }}"
                        ));
                    } else {
                        self.line(&format!(
                            "{{ let __o = {tr}::aoc_cmp(&self.{fident}, &other.{fident}); if __o != core::cmp::Ordering::Equal {{ return __o; }} }}"
                        ));
                    }
                }
                self.line("core::cmp::Ordering::Equal");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        }
    }

    fn emit_bitfield_show_impls(
        &mut self,
        bf: &BitfieldDecl,
        bf_id: Option<TypeId>,
        items: &[TopItem],
    ) {
        let ident = rust_item_ident(&bf.name);
        let custom = bf_id.and_then(|id| {
            let ty = Type::Struct {
                id,
                args: Vec::new(),
            };
            self.custom_show_override(id, &bf.name, &ty, &[], items)
        });
        if let Some((_, call_expr, ret_ty)) = custom {
            if ret_ty == Type::StrSlice || self.opts.alloc {
                let tr_core = self.show_core_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl {tr_core} for {ident} {{"));
                self.indent += 1;
                self.line(
                    "fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {",
                );
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.write_str(__s.as_ref())");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
            if self.opts.alloc {
                let tr = self.show_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl {tr} for {ident} {{"));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.push_str(__s.as_ref());");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        } else {
            let tr_core = self.show_core_trait_path();
            self.line("#[allow(clippy::all)]");
            self.line(&format!("impl {tr_core} for {ident} {{"));
            self.indent += 1;
            self.line("fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {");
            self.indent += 1;
            if bf.fields.is_empty() {
                self.line(&format!("out.write_str({:?})", format!("{} {{}}", bf.name)));
            } else {
                self.line(&format!(
                    "out.write_str({:?})?;",
                    format!("{} {{ ", bf.name)
                ));
                for (idx, f) in bf.fields.iter().enumerate() {
                    let fident = rust_item_ident(&f.name);
                    if idx > 0 {
                        self.line("out.write_str(\", \")?;");
                    }
                    self.line(&format!("out.write_str({:?})?;", format!("{}: ", f.name)));
                    self.line(&format!("{tr_core}::show_core(&self.{fident}(), out)?;"));
                }
                self.line("out.write_str(\" }\")");
            }
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.line("");

            if self.opts.alloc {
                let tr = self.show_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl {tr} for {ident} {{"));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                if bf.fields.is_empty() {
                    self.line(&format!("out.push_str({:?});", format!("{} {{}}", bf.name)));
                } else {
                    self.line(&format!("out.push_str({:?});", format!("{} {{ ", bf.name)));
                    for (idx, f) in bf.fields.iter().enumerate() {
                        let fident = rust_item_ident(&f.name);
                        if idx > 0 {
                            self.line("out.push_str(\", \");");
                        }
                        self.line(&format!("out.push_str({:?});", format!("{}: ", f.name)));
                        self.line(&format!("{tr}::show(&self.{fident}(), out);"));
                    }
                    self.line("out.push_str(\" }\");");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        }

        if self.opts.alloc {
            let tr_cmp = self.aoc_cmp_trait_path();
            self.line("#[allow(clippy::all)]");
            self.line(&format!("impl {tr_cmp} for {ident} {{"));
            self.indent += 1;
            self.line("fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {");
            self.indent += 1;
            self.line("core::cmp::Ord::cmp(self, other)");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.line("");
        }
    }

    fn emit_enum_show_impls(
        &mut self,
        e: &EnumDecl,
        enum_id: TypeId,
        ty: &Type,
        items: &[TopItem],
    ) {
        let ident = rust_item_ident(&e.name);
        let impl_gens = self.format_generics_decl(&e.generics);
        let ty_args = self.format_generics_args(&e.generics);
        let sd = &self.analysis.struct_defs;
        let ed = &self.analysis.enum_defs;
        let custom = self.custom_show_override(enum_id, &e.name, ty, &e.generics, items);

        if let Some((c_impl_gens, call_expr, ret_ty)) = custom {
            if ret_ty == Type::StrSlice || self.opts.alloc {
                let tr = self.show_core_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl{c_impl_gens} {tr} for {ident}{ty_args} {{"));
                self.indent += 1;
                self.line(
                    "fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {",
                );
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.write_str(__s.as_ref())");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
            if self.opts.alloc {
                let tr = self.show_trait_path();
                self.line("#[allow(clippy::all)]");
                self.line(&format!("impl{c_impl_gens} {tr} for {ident}{ty_args} {{"));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                self.line(&format!("let __s = {call_expr};"));
                self.line("out.push_str(__s.as_ref());");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        } else {
            let custom_core = self.custom_show_ids(true);
            let custom_alloc = self.custom_show_ids(false);
            if crate::infer::type_can_show_with_custom(ty, true, sd, ed, &custom_core) {
                let tr = self.show_core_trait_path();
                let where_cl = self.format_generics_where(&e.generics, tr);
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line(
                    "fn show_core(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {",
                );
                self.indent += 1;
                if e.variants.is_empty() {
                    self.line("match *self {}");
                } else {
                    self.line("match self {");
                    self.indent += 1;
                    for v in &e.variants {
                        let vident = rust_item_ident(&v.name);
                        match &v.kind {
                            EnumVariantKind::Unit => {
                                self.line(&format!(
                                    "Self::{vident} => out.write_str({:?}),",
                                    v.name
                                ));
                            }
                            EnumVariantKind::Tuple(ts) => {
                                let binds: Vec<String> =
                                    (0..ts.len()).map(|i| format!("__f{i}")).collect();
                                self.line(&format!("Self::{vident}({}) => {{", binds.join(", ")));
                                self.indent += 1;
                                if ts.is_empty() {
                                    self.line(&format!("out.write_str({:?})", v.name));
                                } else {
                                    self.line(&format!(
                                        "out.write_str({:?})?;",
                                        format!("{}(", v.name)
                                    ));
                                    for (i, b) in binds.iter().enumerate() {
                                        if i > 0 {
                                            self.line("out.write_str(\", \")?;");
                                        }
                                        self.line(&format!("{tr}::show_core({b}, out)?;"));
                                    }
                                    self.line("out.write_str(\")\")");
                                }
                                self.indent -= 1;
                                self.line("}");
                            }
                            EnumVariantKind::Struct(fs) => {
                                if fs.is_empty() {
                                    self.line(&format!(
                                        "Self::{vident} {{}} => out.write_str({:?}),",
                                        v.name
                                    ));
                                } else {
                                    let pats: Vec<String> = fs
                                        .iter()
                                        .enumerate()
                                        .map(|(i, f)| {
                                            format!("{}: __f{i}", rust_item_ident(&f.name))
                                        })
                                        .collect();
                                    self.line(&format!(
                                        "Self::{vident} {{ {} }} => {{",
                                        pats.join(", ")
                                    ));
                                    self.indent += 1;
                                    self.line(&format!(
                                        "out.write_str({:?})?;",
                                        format!("{} {{ ", v.name)
                                    ));
                                    for (i, f) in fs.iter().enumerate() {
                                        if i > 0 {
                                            self.line("out.write_str(\", \")?;");
                                        }
                                        self.line(&format!(
                                            "out.write_str({:?})?;",
                                            format!("{}: ", f.name)
                                        ));
                                        self.line(&format!("{tr}::show_core(__f{i}, out)?;"));
                                    }
                                    self.line("out.write_str(\" }\")");
                                    self.indent -= 1;
                                    self.line("}");
                                }
                            }
                        }
                    }
                    self.indent -= 1;
                    self.line("}");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }

            if self.opts.alloc
                && crate::infer::type_can_show_with_custom(ty, false, sd, ed, &custom_alloc)
            {
                let tr = self.show_trait_path();
                let where_cl = self.format_generics_where(&e.generics, tr);
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn show(&self, out: &mut String) {");
                self.indent += 1;
                if e.variants.is_empty() {
                    self.line("match *self {}");
                } else {
                    self.line("match self {");
                    self.indent += 1;
                    for v in &e.variants {
                        let vident = rust_item_ident(&v.name);
                        match &v.kind {
                            EnumVariantKind::Unit => {
                                self.line(&format!(
                                    "Self::{vident} => out.push_str({:?}),",
                                    v.name
                                ));
                            }
                            EnumVariantKind::Tuple(ts) => {
                                let binds: Vec<String> =
                                    (0..ts.len()).map(|i| format!("__f{i}")).collect();
                                self.line(&format!("Self::{vident}({}) => {{", binds.join(", ")));
                                self.indent += 1;
                                if ts.is_empty() {
                                    self.line(&format!("out.push_str({:?});", v.name));
                                } else {
                                    self.line(&format!(
                                        "out.push_str({:?});",
                                        format!("{}(", v.name)
                                    ));
                                    for (i, b) in binds.iter().enumerate() {
                                        if i > 0 {
                                            self.line("out.push_str(\", \");");
                                        }
                                        self.line(&format!("{tr}::show({b}, out);"));
                                    }
                                    self.line("out.push(')');");
                                }
                                self.indent -= 1;
                                self.line("}");
                            }
                            EnumVariantKind::Struct(fs) => {
                                if fs.is_empty() {
                                    self.line(&format!(
                                        "Self::{vident} {{}} => out.push_str({:?}),",
                                        v.name
                                    ));
                                } else {
                                    let pats: Vec<String> = fs
                                        .iter()
                                        .enumerate()
                                        .map(|(i, f)| {
                                            format!("{}: __f{i}", rust_item_ident(&f.name))
                                        })
                                        .collect();
                                    self.line(&format!(
                                        "Self::{vident} {{ {} }} => {{",
                                        pats.join(", ")
                                    ));
                                    self.indent += 1;
                                    self.line(&format!(
                                        "out.push_str({:?});",
                                        format!("{} {{ ", v.name)
                                    ));
                                    for (i, f) in fs.iter().enumerate() {
                                        if i > 0 {
                                            self.line("out.push_str(\", \");");
                                        }
                                        self.line(&format!(
                                            "out.push_str({:?});",
                                            format!("{}: ", f.name)
                                        ));
                                        self.line(&format!("{tr}::show(__f{i}, out);"));
                                    }
                                    self.line("out.push_str(\" }\");");
                                    self.indent -= 1;
                                    self.line("}");
                                }
                            }
                        }
                    }
                    self.indent -= 1;
                    self.line("}");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        }

        if self.opts.alloc {
            let tr = self.aoc_cmp_trait_path();
            if crate::infer::type_can_derive_comparison(
                ty,
                crate::infer::ComparisonTrait::Ord,
                sd,
                ed,
            ) {
                let where_cl = self.format_generics_where(&e.generics, "core::cmp::Ord");
                self.line("#[allow(clippy::all)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {");
                self.indent += 1;
                self.line("core::cmp::Ord::cmp(self, other)");
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            } else if crate::infer::type_can_aoc_cmp(ty, sd, ed) {
                let where_cl = self.format_generics_where(&e.generics, tr);
                self.line("#[allow(clippy::all, unused_variables, unreachable_patterns)]");
                self.line(&format!(
                    "impl{impl_gens} {tr} for {ident}{ty_args}{where_cl} {{"
                ));
                self.indent += 1;
                self.line("fn aoc_cmp(&self, other: &Self) -> core::cmp::Ordering {");
                self.indent += 1;
                if e.variants.is_empty() {
                    self.line("match *self {}");
                } else {
                    self.line("let __tag = |v: &Self| -> usize {");
                    self.indent += 1;
                    self.line("match v {");
                    self.indent += 1;
                    for (idx, v) in e.variants.iter().enumerate() {
                        let vident = rust_item_ident(&v.name);
                        match &v.kind {
                            EnumVariantKind::Unit => {
                                self.line(&format!("Self::{vident} => {idx},"))
                            }
                            EnumVariantKind::Tuple(_) => {
                                self.line(&format!("Self::{vident}(..) => {idx},"))
                            }
                            EnumVariantKind::Struct(_) => {
                                self.line(&format!("Self::{vident} {{ .. }} => {idx},"))
                            }
                        }
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.indent -= 1;
                    self.line("};");
                    self.line("let __o = __tag(self).cmp(&__tag(other));");
                    self.line("if __o != core::cmp::Ordering::Equal { return __o; }");
                    self.line("match (self, other) {");
                    self.indent += 1;
                    for v in &e.variants {
                        let vident = rust_item_ident(&v.name);
                        match &v.kind {
                            EnumVariantKind::Unit => {
                                self.line(&format!(
                                    "(Self::{vident}, Self::{vident}) => core::cmp::Ordering::Equal,"
                                ));
                            }
                            EnumVariantKind::Tuple(ts) => {
                                if ts.is_empty() {
                                    self.line(&format!(
                                        "(Self::{vident}(), Self::{vident}()) => core::cmp::Ordering::Equal,"
                                    ));
                                } else {
                                    let a_binds: Vec<String> =
                                        (0..ts.len()).map(|i| format!("__a{i}")).collect();
                                    let b_binds: Vec<String> =
                                        (0..ts.len()).map(|i| format!("__b{i}")).collect();
                                    self.line(&format!(
                                        "(Self::{vident}({}), Self::{vident}({})) => {{",
                                        a_binds.join(", "),
                                        b_binds.join(", ")
                                    ));
                                    self.indent += 1;
                                    for i in 0..ts.len() {
                                        self.line(&format!(
                                            "{{ let __o = {tr}::aoc_cmp(__a{i}, __b{i}); if __o != core::cmp::Ordering::Equal {{ return __o; }} }}"
                                        ));
                                    }
                                    self.line("core::cmp::Ordering::Equal");
                                    self.indent -= 1;
                                    self.line("}");
                                }
                            }
                            EnumVariantKind::Struct(fs) => {
                                if fs.is_empty() {
                                    self.line(&format!(
                                        "(Self::{vident} {{}}, Self::{vident} {{}}) => core::cmp::Ordering::Equal,"
                                    ));
                                } else {
                                    let a_pats: Vec<String> = fs
                                        .iter()
                                        .enumerate()
                                        .map(|(i, f)| {
                                            format!("{}: __a{i}", rust_item_ident(&f.name))
                                        })
                                        .collect();
                                    let b_pats: Vec<String> = fs
                                        .iter()
                                        .enumerate()
                                        .map(|(i, f)| {
                                            format!("{}: __b{i}", rust_item_ident(&f.name))
                                        })
                                        .collect();
                                    self.line(&format!(
                                        "(Self::{vident} {{ {} }}, Self::{vident} {{ {} }}) => {{",
                                        a_pats.join(", "),
                                        b_pats.join(", ")
                                    ));
                                    self.indent += 1;
                                    for i in 0..fs.len() {
                                        self.line(&format!(
                                            "{{ let __o = {tr}::aoc_cmp(__a{i}, __b{i}); if __o != core::cmp::Ordering::Equal {{ return __o; }} }}"
                                        ));
                                    }
                                    self.line("core::cmp::Ordering::Equal");
                                    self.indent -= 1;
                                    self.line("}");
                                }
                            }
                        }
                    }
                    self.line("_ => core::cmp::Ordering::Equal,");
                    self.indent -= 1;
                    self.line("}");
                }
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                self.line("");
            }
        }
    }

    /// Тип переменной в Rust. Переменная, которой присваивали только `null`, не знает, чего именно
    /// не оказалось: тип её значения берётся из первого использования после проверки на `null`.
    fn rust_var_type(&self, owner: &Scope, key: &str, ty: &Type) -> String {
        if *ty != Type::Null {
            return self.rust_type(ty);
        }
        match self
            .analysis
            .null_inner
            .get(&(owner.clone(), key.to_string()))
        {
            Some(inner) => format!("Option<{}>", self.rust_type(inner)),
            None => self.rust_type(ty),
        }
    }

    // ---------------------------------------------------------------- программа

    fn module(&mut self, name: &str) {
        if self.opts.profile != CompileProfile::Aoc {
            self.module_core(name);
            return;
        }
        let program = self.program;
        let safe_name: String = name.chars().filter(|c| !c.is_control()).collect();
        self.line(&format!(
            "// aoclang: блок «{safe_name}», сгенерировано макросом aoc!"
        ));
        if web::needs_json_i64_helpers(self.program, self.modules, self.opts) {
            for line in web::json_i64_helper_lines() {
                self.line(&line);
            }
        }
        for m in self.modules {
            self.emit_imported_module(m);
        }
        self.emit_module_items(ROOT_MODULE_ID, &self.program.items, false);
        self.line(&format!("const AOC_NAME: &str = {name:?};"));
        // константы из секции const — хранятся один раз в Arc и не клонируются между частями
        let constants: Vec<String> = self.analysis.constants.iter().cloned().collect();
        let has_consts = !constants.is_empty();
        if has_consts {
            self.line("#[allow(non_snake_case, dead_code)]");
            self.line("struct AocConst {");
            self.indent += 1;
            for key in &constants {
                let ty = self.var_type(&Scope::Common, key);
                let field = format!("c_{key}: {},", self.rust_var_type(&Scope::Common, key, ty));
                self.line(&field);
            }
            self.indent -= 1;
            self.line("}");
            self.line("");
        }
        // общая секция — структура и функция её заполнения (пустые, если секции нет)
        let common = self.common.clone();
        self.line("#[derive(Clone)]");
        self.line("#[allow(non_snake_case, dead_code)]");
        self.line("struct AocCommon {");
        self.indent += 1;
        if has_consts {
            self.line("__const: std::sync::Arc<AocConst>,");
        }
        for key in &common {
            if self.analysis.constants.contains(key) {
                continue;
            }
            let ty = self.var_type(&Scope::Common, key);
            let field = format!("c_{key}: {},", self.rust_var_type(&Scope::Common, key, ty));
            self.line(&field);
        }
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.line(ALLOW);
        self.line("fn aoc_common() -> AocCommon {");
        self.indent += 1;
        self.temp = 0;
        self.ret = Type::Unit;
        self.may_return_null = false;
        self.captured_common.clear();
        self.ctx_owned = false;
        if program.section(SectionKind::Const).is_some()
            || program.section(SectionKind::Common).is_some()
        {
            // имена циклов и включений секций const/common — локальные переменные загрузчика
            let scoped = self.locals(&Scope::Common);
            for (key, ty) in scoped {
                if key.contains('#') {
                    let declaration = format!(
                        "let mut {}: {} = {};",
                        rust_ident(&key),
                        self.rust_var_type(&Scope::Common, &key, &ty),
                        self.default_value(&ty)
                    );
                    self.line(&declaration);
                }
            }
        }
        if has_consts {
            self.line("let mut __const_init = AocConst {");
            self.indent += 1;
            for key in &constants {
                let ty = self.var_type(&Scope::Common, key);
                let field = format!("c_{key}: {},", self.default_value(ty));
                self.line(&field);
            }
            self.indent -= 1;
            self.line("};");
        }
        if let Some(section) = program.section(SectionKind::Const) {
            let body = &section.body;
            self.building_const = true;
            self.scopes = vec![Scope::Common];
            self.stmts(body);
            self.building_const = false;
            self.scopes.clear();
        }
        if has_consts {
            self.line("let __const = std::sync::Arc::new(__const_init);");
        }
        self.line("let mut c = AocCommon {");
        self.indent += 1;
        if has_consts {
            self.line("__const,");
        }
        for key in &common {
            if self.analysis.constants.contains(key) {
                continue;
            }
            let ty = self.var_type(&Scope::Common, key);
            let field = format!("c_{key}: {},", self.default_value(ty));
            self.line(&field);
        }
        self.indent -= 1;
        self.line("};");
        if let Some(section) = program.section(SectionKind::Common) {
            let body = &section.body;
            self.building_common = true;
            self.scopes = vec![Scope::Common];
            self.stmts(body);
            self.building_common = false;
            self.scopes.clear();
        }
        self.line("c");
        self.indent -= 1;
        self.line("}");
        for section in &program.sections {
            for stmt in &section.body {
                if matches!(stmt.kind, StmtKind::FnDef { .. }) {
                    self.function(&section_scope(section.kind), stmt);
                }
            }
        }
        for kind in [SectionKind::Part1, SectionKind::Part2] {
            if let Some(section) = program.section(kind) {
                let body = &section.body;
                self.part(kind, body);
            }
        }
        self.line("");
        self.line(ALLOW);
        self.line("fn main() {");
        self.indent += 1;
        self.line("aoclang::rt::set_program(AOC_NAME);");
        self.emit_max_single_alloc_guard();
        self.line("let _aoc_vis_flush = aoclang::vis::FlushGuard;");
        self.line("let __common = aoc_common();");
        for kind in [SectionKind::Part1, SectionKind::Part2] {
            if program.section(kind).is_some() {
                let number = section_number(kind);
                let call = format!(
                    "aoclang::rt::run_part(&__common, \"part{number}\", {number}, aoc_part{number});"
                );
                self.line(&call);
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    fn module_core(&mut self, name: &str) {
        let safe_name: String = name.chars().filter(|c| !c.is_control()).collect();
        self.line(&format!(
            "// aoclang: модуль «{safe_name}» ({:?})",
            self.opts.profile
        ));
        if self.opts.profile == CompileProfile::Core
            && self.opts.forbid_unsafe_in_app
            && self.opts.entry_mode != EntryMode::ProgramBlock
        {
            self.line("#![forbid(unsafe_code)]");
        }
        if self.opts.profile == CompileProfile::Core
            && self.opts.entry_mode == EntryMode::Bin
            && self.opts.windows_subsystem.as_deref() == Some("windows")
        {
            self.line("#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]");
        }
        if self.opts.profile == CompileProfile::NoStd
            && self.opts.entry_mode != EntryMode::ProgramBlock
        {
            self.line("#![no_std]");
            self.emit_nostd_alloc_prelude(false);
        }
        let has_c_import = self
            .program
            .imports
            .iter()
            .any(|d| matches!(&d.root, crate::ast::ImportRoot::Package(p) if p == "c"))
            || self.modules.iter().any(|m| {
                m.program
                    .imports
                    .iter()
                    .any(|d| matches!(&d.root, crate::ast::ImportRoot::Package(p) if p == "c"))
            });
        if has_c_import {
            self.line(
                "#[allow(non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code)]",
            );
            self.line("mod __aoc_c_ffi {");
            self.indent += 1;
            self.line("include!(concat!(env!(\"OUT_DIR\"), \"/bindings.rs\"));");
            self.indent -= 1;
            self.line("}");
        }
        let uses_ffi_helpers = has_c_import
            || !self.analysis.extern_blocks.is_empty()
            || self.modules.iter().any(|m| {
                m.program
                    .items
                    .iter()
                    .any(|it| matches!(it, TopItem::Extern(_)))
            })
            || self.analysis.vars.values().any(|t| {
                matches!(
                    t,
                    Type::ForeignRust { path, .. }
                        if matches!(path.as_str(), "CAllocated" | "RustBoxed" | "CallbackGuard")
                )
            })
            || self.analysis.expr_types.values().any(|t| {
                matches!(
                    t,
                    Type::ForeignRust { path, .. }
                        if matches!(path.as_str(), "CAllocated" | "RustBoxed" | "CallbackGuard")
                )
            });
        if uses_ffi_helpers {
            self.emit_ffi_helpers();
        }
        self.emit_trait_imports(&self.program.imports);
        if web::needs_json_i64_helpers(self.program, self.modules, self.opts) {
            for line in web::json_i64_helper_lines() {
                self.line(&line);
            }
        }
        for m in self.modules {
            self.emit_imported_module(m);
        }
        self.emit_module_items(ROOT_MODULE_ID, &self.program.items, false);
    }

    fn emit_ffi_helpers(&mut self) {
        self.line("");
        self.line("#[allow(dead_code)]");
        self.line("#[repr(C)]");
        self.line("pub struct CAllocated<T> {");
        self.indent += 1;
        self.line("ptr: core::ptr::NonNull<T>,");
        self.line("free_fn: unsafe extern \"C\" fn(*mut T),");
        self.indent -= 1;
        self.line("}");
        self.line("#[allow(dead_code)]");
        self.line("impl<T> CAllocated<T> {");
        self.indent += 1;
        self.line("pub fn new(ptr: core::ptr::NonNull<T>, free_fn: unsafe extern \"C\" fn(*mut T)) -> Self {");
        self.indent += 1;
        self.line("Self { ptr, free_fn }");
        self.indent -= 1;
        self.line("}");
        self.line("pub fn as_ptr(&self) -> *mut T { self.ptr.as_ptr() }");
        self.indent -= 1;
        self.line("}");
        self.line("impl<T> Drop for CAllocated<T> {");
        self.indent += 1;
        self.line("fn drop(&mut self) { unsafe { (self.free_fn)(self.ptr.as_ptr()); } }");
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.line("#[allow(dead_code)]");
        self.line("pub struct CallbackGuard<F: FnOnce()> {");
        self.indent += 1;
        self.line("unregister: Option<F>,");
        self.indent -= 1;
        self.line("}");
        self.line("#[allow(dead_code)]");
        self.line("impl<F: FnOnce()> CallbackGuard<F> {");
        self.indent += 1;
        self.line("pub fn new(unregister: F) -> Self { Self { unregister: Some(unregister) } }");
        self.line("pub fn disarm(mut self) { self.unregister = None; }");
        self.indent -= 1;
        self.line("}");
        self.line("impl<F: FnOnce()> Drop for CallbackGuard<F> {");
        self.indent += 1;
        self.line("fn drop(&mut self) { if let Some(f) = self.unregister.take() { f(); } }");
        self.indent -= 1;
        self.line("}");
        if self.opts.profile != CompileProfile::NoStd || self.opts.alloc {
            self.line("");
            self.line("#[allow(dead_code)]");
            self.line("#[repr(transparent)]");
            self.line("pub struct RustBoxed<T>(*mut T);");
            self.line("#[allow(dead_code)]");
            self.line("impl<T> RustBoxed<T> {");
            self.indent += 1;
            self.line("pub fn new(val: T) -> Self { Self(Box::into_raw(Box::new(val))) }");
            self.line("pub fn as_raw(&self) -> *mut T { self.0 }");
            self.line("pub unsafe fn from_raw(ptr: *mut T) -> Self { Self(ptr) }");
            self.indent -= 1;
            self.line("}");
            self.line("impl<T> Drop for RustBoxed<T> {");
            self.indent += 1;
            self.line("fn drop(&mut self) { if !self.0.is_null() { unsafe { drop(Box::from_raw(self.0)); } } }");
            self.indent -= 1;
            self.line("}");
            self.line("");
            self.line("#[allow(dead_code)]");
            self.line(
                "pub unsafe extern \"C\" fn __drop_trampoline<T>(ctx: *mut core::ffi::c_void) {",
            );
            self.indent += 1;
            self.line("if !ctx.is_null() { unsafe { drop(Box::from_raw(ctx.cast::<T>())); } }");
            self.indent -= 1;
            self.line("}");
        }
    }

    fn find_extern_fn_meta(&self, full: &str) -> Option<&crate::meta::ExternFnMeta> {
        let crate_root = full.split("::").next().unwrap_or("");
        for ec in &self.opts.extern_crates {
            if ec.crate_name != crate_root {
                continue;
            }
            if let Some(fm) = ec.fns.iter().find(|f| f.path == full) {
                return Some(fm);
            }
            if let Some(fm) = ec
                .fns
                .iter()
                .find(|f| f.path.ends_with(&format!("::{full}")))
            {
                return Some(fm);
            }
            if let Some(fm) = ec
                .fns
                .iter()
                .find(|f| f.path.split("::").last() == full.split("::").last())
            {
                return Some(fm);
            }
        }
        None
    }

    fn emit_imported_module(&mut self, m: &'a LoadedModule) {
        self.line("");
        if self.analysis.host_modules.contains(&m.id) {
            // Interface bodies exist only for type checking. Never emit their dummy returns.
            self.line("// Реализацию модуля предоставляет приложение при запуске.");
            self.line(&format!("pub mod {};", m.rust_ident));
            return;
        }
        self.line(&format!("pub mod {} {{", m.rust_ident));
        self.indent += 1;
        self.emit_nostd_alloc_prelude(true);
        self.emit_trait_imports(&m.program.imports);
        let mod_has_c = m
            .program
            .imports
            .iter()
            .any(|d| matches!(&d.root, crate::ast::ImportRoot::Package(p) if p == "c"));
        if mod_has_c {
            self.line("#[allow(unused_imports)]");
            self.line("use super::__aoc_c_ffi;");
        }
        let mod_has_extern = mod_has_c
            || m.program
                .items
                .iter()
                .any(|it| matches!(it, TopItem::Extern(_)));
        if mod_has_extern {
            self.line("#[allow(unused_imports)]");
            self.line("use super::{CAllocated, CallbackGuard};");
            if self.opts.profile != CompileProfile::NoStd || self.opts.alloc {
                self.line("#[allow(unused_imports)]");
                self.line("use super::{RustBoxed, __drop_trampoline};");
            }
        }
        let saved_aoc_file = std::mem::replace(&mut self.aoc_file, m.path.display().to_string());
        self.emit_module_items(m.id, &m.program.items, true);
        self.aoc_file = saved_aoc_file;
        self.indent -= 1;
        self.line("}");
    }

    fn emit_module_items(
        &mut self,
        module_id: usize,
        items: &'a [TopItem],
        is_imported_submod: bool,
    ) {
        if let Some(imports) = self.analysis.vis_type_imports.get(&module_id) {
            for (name, target) in imports {
                self.line("#[allow(unused_imports)]");
                self.line(&format!(
                    "use {}::{target} as {};",
                    self.io_mod(),
                    rust_item_ident(name)
                ));
            }
        }
        let mod_scope = Scope::Module(module_id);
        for item in items {
            match item {
                TopItem::TypeAlias(ta) => {
                    let vis = if is_imported_submod || ta.is_pub {
                        "pub "
                    } else {
                        ""
                    };
                    let ident = rust_item_ident(&ta.name);
                    let gens = self.format_generics_decl(&ta.generics);
                    let target = self.rust_type_expr(module_id, &ta.target);
                    self.line(&format!("{vis}type {ident}{gens} = {target};"));
                }
                TopItem::Struct(s) => {
                    let struct_id = self
                        .analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == module_id && sd.name == s.name)
                        .map(|sd| sd.id);
                    let struct_ty = struct_id.map(|id| Type::Struct {
                        id,
                        args: Vec::new(),
                    });
                    let is_packed = struct_id
                        .and_then(|id| self.analysis.struct_defs.get(&id))
                        .is_some_and(crate::infer::struct_is_packed);
                    self.emit_derive_and_repr(&s.attrs, struct_ty.as_ref());
                    let vis = if is_imported_submod || s.is_pub {
                        "pub "
                    } else {
                        ""
                    };
                    let ident = rust_item_ident(&s.name);
                    let gens = self.format_generics_decl(&s.generics);
                    self.line(&format!("{vis}struct {ident}{gens} {{"));
                    self.indent += 1;
                    let apply_json_i64 =
                        self.opts.json_i64_string && web::struct_has_serde_derive(&s.attrs);
                    for f in &s.fields {
                        if apply_json_i64
                            && let Some(serde_attr) =
                                web::field_serde_with_attr(&f.ty, is_imported_submod)
                        {
                            self.line(serde_attr);
                        }
                        let fvis = if f.is_pub || is_imported_submod {
                            "pub "
                        } else {
                            ""
                        };
                        let fty = self.rust_type_expr(module_id, &f.ty);
                        self.line(&format!("{fvis}{}: {fty},", rust_item_ident(&f.name)));
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.line("");
                    if let (Some(sid), Some(ty)) = (struct_id, &struct_ty) {
                        self.emit_struct_show_impls(s, sid, ty, is_packed, items);
                    }
                    if s.attrs.iter().any(|a| a.name == "pinned") {
                        let ty_args = self.format_generics_args(&s.generics);
                        self.line(&format!("impl{gens} !Unpin for {ident}{ty_args} {{}}"));
                        self.line("");
                    }
                }
                TopItem::Union(u) => {
                    let has_repr = u.attrs.iter().any(|a| a.name == "repr");
                    if !has_repr {
                        self.line("#[repr(C)]");
                    } else {
                        for attr in &u.attrs {
                            if attr.name == "repr" && !attr.args.is_empty() {
                                self.line(&format!("#[repr({})]", attr.args.join(", ")));
                            }
                        }
                    }
                    let sdef_fields = self
                        .analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == module_id && sd.name == u.name)
                        .map(|sd| sd.fields.clone())
                        .unwrap_or_default();
                    let all_copy = sdef_fields.iter().all(|(_, _, t)| self.is_copy_val(t));
                    if all_copy {
                        self.line("#[derive(Clone, Copy)]");
                    }
                    let vis = if is_imported_submod || u.is_pub {
                        "pub "
                    } else {
                        ""
                    };
                    let ident = rust_item_ident(&u.name);
                    let gens = self.format_generics_decl(&u.generics);
                    self.line(&format!("{vis}union {ident}{gens} {{"));
                    self.indent += 1;
                    for f in &u.fields {
                        let fvis = if f.is_pub || is_imported_submod {
                            "pub "
                        } else {
                            ""
                        };
                        let fty_str = self.rust_type_expr(module_id, &f.ty);
                        let is_fcopy = sdef_fields
                            .iter()
                            .find(|(n, _, _)| n == &f.name)
                            .is_none_or(|(_, _, t)| self.is_copy_val(t));
                        let wrapped = if is_fcopy {
                            fty_str
                        } else {
                            format!("core::mem::ManuallyDrop<{fty_str}>")
                        };
                        self.line(&format!("{fvis}{}: {wrapped},", rust_item_ident(&f.name)));
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.line("");
                }
                TopItem::Bitfield(bf) => {
                    let vis = if is_imported_submod || bf.is_pub {
                        "pub "
                    } else {
                        ""
                    };
                    let ident = rust_item_ident(&bf.name);
                    let backing = self.rust_type_expr(module_id, &bf.backing);
                    self.line("#[repr(transparent)]");
                    self.line(
                        "#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]",
                    );
                    self.line(&format!("{vis}struct {ident}(pub {backing});"));
                    self.line(&format!("impl {ident} {{"));
                    self.indent += 1;
                    self.line(&format!(
                        "{vis}const fn new(raw: {backing}) -> Self {{ Self(raw) }}"
                    ));
                    let bf_info = self
                        .analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == module_id && sd.name == bf.name);
                    let mut shift = 0u32;
                    for (i, f) in bf.fields.iter().enumerate() {
                        let fname = rust_item_ident(&f.name);
                        let fty = self.rust_type_expr(module_id, &f.ty);
                        let bits = u32::from(f.bits);
                        let field_type = bf_info.map(|info| &info.bitfield_fields[i].2);
                        let mask: u128 = if bits >= 128 {
                            u128::MAX
                        } else {
                            (1u128 << bits) - 1
                        };
                        if field_type == Some(&Type::Bool) {
                            self.line(&format!(
                                "{vis}fn {fname}(self) -> bool {{ ((self.0 >> {shift}) & 1) != 0 }}"
                            ));
                            self.line(&format!(
                                "{vis}fn set_{}(&mut self, v: bool) {{ if v {{ self.0 |= (1 as {backing}) << {shift}; }} else {{ self.0 &= !((1 as {backing}) << {shift}); }} }}",
                                f.name
                            ));
                        } else {
                            let value = format!(
                                "((self.0 >> {shift}) & ({mask}u128 as {backing})) as {fty}"
                            );
                            let value = if field_type.is_some_and(Type::is_signed_int) {
                                format!(
                                    "(({value}) << ({fty}::BITS - {bits})) >> ({fty}::BITS - {bits})"
                                )
                            } else {
                                value
                            };
                            self.line(&format!("{vis}fn {fname}(self) -> {fty} {{ {value} }}"));
                            self.line(&format!(
                                "{vis}fn set_{}(&mut self, v: {fty}) {{ self.0 = (self.0 & !(({mask}u128 as {backing}) << {shift})) | (((v as {backing}) & ({mask}u128 as {backing})) << {shift}); }}",
                                f.name
                            ));
                        }
                        shift += bits;
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.line("");
                    self.emit_bitfield_show_impls(bf, bf_info.map(|sd| sd.id), items);
                }
                TopItem::Extern(eb) => {
                    self.line(&format!("unsafe extern \"{}\" {{", eb.abi));
                    self.indent += 1;
                    for ex in &eb.items {
                        match ex {
                            ExternItem::Type { name, .. } => {
                                let tident = rust_item_ident(name);
                                self.line(&format!("pub type {tident};"));
                            }
                            ExternItem::Static {
                                name, mutable, ty, ..
                            } => {
                                let sident = rust_item_ident(name);
                                let mut_kw = if *mutable { "mut " } else { "" };
                                let rty = self.rust_type_expr(module_id, ty);
                                self.line(&format!("pub static {mut_kw}{sident}: {rty};"));
                            }
                            ExternItem::Fn(ef) => {
                                let fident = rust_item_ident(&ef.name);
                                let mut ps: Vec<String> = ef
                                    .sig
                                    .params
                                    .iter()
                                    .map(|pa| {
                                        let pty = pa.ty.as_ref().map_or_else(
                                            || "()".into(),
                                            |te| self.rust_type_expr(module_id, te),
                                        );
                                        format!("{}: {pty}", rust_ident(&pa.name))
                                    })
                                    .collect();
                                if ef.is_variadic {
                                    ps.push("...".to_string());
                                }
                                let ret = ef.sig.ret.as_ref().map_or_else(String::new, |te| {
                                    format!(" -> {}", self.rust_type_expr(module_id, te))
                                });
                                self.line(&format!("pub fn {fident}({}){ret};", ps.join(", ")));
                            }
                        }
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.line("");
                }
                TopItem::Enum(e) => {
                    let enum_id = self
                        .analysis
                        .enum_defs
                        .values()
                        .find(|ed| ed.module_id == module_id && ed.name == e.name)
                        .map(|ed| ed.id);
                    let enum_ty = enum_id.map(|id| Type::Enum {
                        id,
                        args: Vec::new(),
                    });
                    self.emit_derive_and_repr(&e.attrs, enum_ty.as_ref());
                    let vis = if is_imported_submod || e.is_pub {
                        "pub "
                    } else {
                        ""
                    };
                    let ident = rust_item_ident(&e.name);
                    let gens = self.format_generics_decl(&e.generics);
                    let apply_json_i64 =
                        self.opts.json_i64_string && web::struct_has_serde_derive(&e.attrs);
                    self.line(&format!("{vis}enum {ident}{gens} {{"));
                    self.indent += 1;
                    for v in &e.variants {
                        let vident = rust_item_ident(&v.name);
                        match &v.kind {
                            EnumVariantKind::Unit => self.line(&format!("{vident},")),
                            EnumVariantKind::Tuple(ts) => {
                                let pts: Vec<String> = ts
                                    .iter()
                                    .map(|te| {
                                        let rty = self.rust_type_expr(module_id, te);
                                        if apply_json_i64
                                            && let Some(sa) = web::field_serde_with_attr_for_named(
                                                te,
                                                is_imported_submod,
                                                false,
                                            )
                                        {
                                            format!("{sa} {rty}")
                                        } else {
                                            rty
                                        }
                                    })
                                    .collect();
                                self.line(&format!("{vident}({}),", pts.join(", ")));
                            }
                            EnumVariantKind::Struct(fs) => {
                                let flds: Vec<String> = fs
                                    .iter()
                                    .map(|f| {
                                        let rty = self.rust_type_expr(module_id, &f.ty);
                                        let prefix = if apply_json_i64
                                            && let Some(sa) = web::field_serde_with_attr(
                                                &f.ty,
                                                is_imported_submod,
                                            ) {
                                            format!("{sa} ")
                                        } else {
                                            String::new()
                                        };
                                        format!("{prefix}{}: {rty}", rust_item_ident(&f.name))
                                    })
                                    .collect();
                                self.line(&format!("{vident} {{ {} }},", flds.join(", ")));
                            }
                        }
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.line("");
                    if let (Some(eid), Some(ty)) = (enum_id, &enum_ty) {
                        self.emit_enum_show_impls(e, eid, ty, items);
                    }
                }
                _ => {}
            }
        }
        for item in items {
            if let TopItem::Const(c) = item {
                let ty = self
                    .analysis
                    .vars
                    .get(&(mod_scope.clone(), c.name.clone()))
                    .cloned()
                    .unwrap_or(Type::Int);
                let vis = if is_imported_submod
                    || (c.is_pub && matches!(self.opts.entry_mode, EntryMode::Lib))
                {
                    "pub "
                } else {
                    ""
                };
                let ident = rust_item_ident(&c.name);
                let raw_name = &c.name;
                let rty = self.rust_type(&ty);
                if (ty.is_int() || ty.is_float() || ty == Type::Bool)
                    && let Some(lit) = eval_const_scalar(&c.value, &ty)
                {
                    self.line(&format!("{vis}const {ident}: {rty} = {lit};"));
                } else if self.opts.profile == CompileProfile::NoStd {
                    self.line("");
                    self.line(ALLOW);
                    self.line(&format!(
                        "#[inline] {vis}fn __aoc_const_{raw_name}() -> {rty} {{"
                    ));
                    self.indent += 1;
                    self.scopes = vec![mod_scope.clone()];
                    self.temp = 0;
                    let code = self.expr_as(&c.value, Some(&ty));
                    self.emit(&code);
                    self.line(&self.stored(&ty, &code));
                    self.scopes.clear();
                    self.indent -= 1;
                    self.line("}");
                } else {
                    self.line("");
                    self.line(&format!(
                        "{vis}static __aoc_const_{raw_name}: std::sync::LazyLock<{rty}> = std::sync::LazyLock::new(|| {{"
                    ));
                    self.indent += 1;
                    self.scopes = vec![mod_scope.clone()];
                    self.temp = 0;
                    let code = self.expr_as(&c.value, Some(&ty));
                    self.emit(&code);
                    self.line(&self.stored(&ty, &code));
                    self.scopes.clear();
                    self.indent -= 1;
                    self.line("});");
                }
            }
        }
        for item in items {
            if let TopItem::Fn { is_pub, stmt } = item {
                let StmtKind::FnDef { name, .. } = &stmt.kind else {
                    continue;
                };
                let force_pub = is_imported_submod
                    || *is_pub
                    || (self.opts.entry_mode == EntryMode::ProgramBlock && name == "main");
                self.module_function(module_id, stmt, force_pub, None);
            } else if let TopItem::Impl(imp) = item {
                let type_id = self
                    .analysis
                    .struct_defs
                    .values()
                    .find(|s| s.module_id == module_id && s.name == imp.target)
                    .map(|s| s.id)
                    .or_else(|| {
                        self.analysis
                            .enum_defs
                            .values()
                            .find(|e| e.module_id == module_id && e.name == imp.target)
                            .map(|e| e.id)
                    });
                if let Some(tid) = type_id {
                    for (m_pub, m_stmt) in &imp.methods {
                        self.module_function(
                            module_id,
                            m_stmt,
                            is_imported_submod || *m_pub,
                            Some((tid, &imp.generics)),
                        );
                    }
                }
            }
        }
        if !is_imported_submod {
            for item in items {
                if let TopItem::Test(t) = item {
                    self.emit_test(t);
                }
            }
        }
    }

    fn module_function(
        &mut self,
        module_id: usize,
        stmt: &Stmt,
        is_pub: bool,
        impl_ctx: Option<(TypeId, &[GenericParam])>,
    ) {
        let StmtKind::FnDef {
            name, params, body, ..
        } = &stmt.kind
        else {
            unreachable!("module_function вызывается для FnDef");
        };
        let fn_key_name = if let Some((tid, _)) = impl_ctx {
            format!("__impl_{tid}_{name}")
        } else {
            name.clone()
        };
        let key = (Scope::Module(module_id), fn_key_name.clone());
        let info = self
            .analysis
            .functions
            .get(&key)
            .expect("типы функции модуля выведены")
            .clone();
        let sig_opt = self.analysis.fn_sigs.get(&key).cloned();
        let scope = Scope::ModFn {
            module_id,
            name: fn_key_name.clone(),
        };
        self.scopes = vec![scope.clone()];
        self.ret = info.ret.clone();
        self.may_return_null = info.may_return_null;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let is_no_mangle = sig_opt
            .as_ref()
            .is_some_and(|s| s.sig.attrs.iter().any(|a| a.name == "no_mangle"));
        let wasm_bindgen_attr = sig_opt
            .as_ref()
            .and_then(|s| s.sig.attrs.iter().find(|a| a.name == "wasm_bindgen"))
            .cloned();
        let tokio_main_attr = sig_opt
            .as_ref()
            .and_then(|s| s.sig.attrs.iter().find(|a| a.name == "tokio::main"))
            .cloned();
        let is_unsafe_fn = sig_opt.as_ref().is_some_and(|s| s.sig.is_unsafe);
        let is_async_fn = sig_opt.as_ref().is_some_and(|s| s.sig.is_async);
        let extern_abi = sig_opt.as_ref().and_then(|s| s.sig.extern_abi.clone());
        let modes = self
            .analysis
            .param_modes
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let mut signature: Vec<String> = Vec::new();
        for (position, (param, ty)) in params.iter().zip(&info.params).enumerate() {
            let ident = rust_ident(param);
            let _ = ident;
            let rty = self.rust_type(ty);
            if extern_abi.is_some() || wasm_bindgen_attr.is_some() {
                signature.push(format!("mut {ident}: {rty}"));
                continue;
            }
            match modes.get(position) {
                Some(ParamMode::Read) => {
                    signature.push(format!("{ident}: &{rty}"));
                    self.by_ref.insert(param.clone());
                }
                Some(ParamMode::Mutate) => {
                    signature.push(format!("{ident}: &mut {rty}"));
                    self.by_ref.insert(param.clone());
                    self.by_mut.insert(param.clone());
                }
                _ => signature.push(format!("mut {ident}: {rty}")),
            }
        }
        let mut all_generics: Vec<GenericParam> = Vec::new();
        if let Some((_, impl_gens)) = impl_ctx {
            all_generics.extend(impl_gens.iter().cloned());
        }
        if let Some(rsig) = &sig_opt {
            for g in &rsig.sig.generics {
                if !all_generics.iter().any(|existing| existing.name == g.name) {
                    all_generics.push(g.clone());
                }
            }
        }
        let generics_str = self.format_generics_decl_with_inferred(&all_generics, Some(&scope));
        let effective_ret = match &info.ret {
            Type::Future(inner) if is_async_fn => inner.as_ref(),
            other => other,
        };
        let returns_value = !matches!(effective_ret, Type::Unit | Type::Var(_) | Type::Error)
            || info.may_return_null;
        let result = if !returns_value {
            String::new()
        } else if info.may_return_null {
            format!(" -> Option<{}>", self.rust_type(effective_ret))
        } else {
            format!(" -> {}", self.rust_type(effective_ret))
        };
        self.current_aoc_line = stmt.line;
        self.line("");
        let is_tokio_main = is_async_fn
            && name == "main"
            && impl_ctx.is_none()
            && self.opts.entry_mode == EntryMode::Bin;
        if is_no_mangle {
            self.line("#[unsafe(no_mangle)]");
        }
        if let Some(wb) = &wasm_bindgen_attr {
            if wb.args.is_empty() {
                self.line("#[wasm_bindgen::prelude::wasm_bindgen]");
            } else {
                self.line(&format!(
                    "#[wasm_bindgen::prelude::wasm_bindgen({})]",
                    wb.args.join(", ")
                ));
            }
        }
        if is_tokio_main {
            if let Some(tm) = &tokio_main_attr
                && !tm.args.is_empty()
            {
                self.line(&format!("#[tokio::main({})]", tm.args.join(", ")));
            } else {
                self.line("#[tokio::main]");
            }
        }
        self.line(ALLOW);
        let vis = if is_pub || extern_abi.is_some() {
            "pub "
        } else {
            ""
        };
        let unsafe_kw = if is_unsafe_fn { "unsafe " } else { "" };
        let async_kw = if is_async_fn { "async " } else { "" };
        let abi_kw = match &extern_abi {
            Some(abi) => format!("extern \"{abi}\" "),
            None => String::new(),
        };
        let rust_name = if impl_ctx.is_some() {
            fn_key_name.clone()
        } else {
            rust_item_ident(name)
        };
        self.line(&format!(
            "{vis}{unsafe_kw}{async_kw}{abi_kw}fn {rust_name}{generics_str}({}){result} {{",
            signature.join(", ")
        ));
        self.indent += 1;
        let wrap_catch_unwind =
            extern_abi.as_deref() == Some("C") && self.opts.profile != CompileProfile::NoStd;
        if wrap_catch_unwind {
            self.line("std::panic::catch_unwind(core::panic::AssertUnwindSafe(move || {");
            self.indent += 1;
        }
        for (local, ty) in self.locals(&scope) {
            if params.contains(&local) {
                continue;
            }
            let declaration = self.local_var_decl(&scope, &local, &ty);
            self.line(&declaration);
        }
        if self.opts.profile == CompileProfile::Core
            && self.opts.entry_mode == EntryMode::Bin
            && impl_ctx.is_none()
            && name == "main"
        {
            let rt_std = if self.is_standalone_core() {
                "aoclang_rt_std"
            } else {
                "aoclang::rt_std"
            };
            self.line(&format!("{rt_std}::init_core_runtime();"));
            self.emit_max_single_alloc_guard();
            if self.analysis.resolved_refs.values().any(|r| {
                matches!(r, ResolvedRef::Builtin(b) if crate::infer::vis::strip_vis_builtin(b).is_some())
            }) {
                let vis_mod = self.vis_mod();
                self.line(&format!(
                    "struct __AocVisFlush; impl Drop for __AocVisFlush {{ fn drop(&mut self) {{ {vis_mod}::flush(); }} }} let _aoc_vis_flush = __AocVisFlush;"
                ));
            }
        }
        self.stmts(body);
        if returns_value && !(self.opts.forbid_implicit_panics && stmt_list_always_returns(body)) {
            let tail = self.no_return_call(name, stmt.line);
            self.line(&format!("{tail};"));
        }
        if wrap_catch_unwind {
            self.indent -= 1;
            self.line("})).unwrap_or_else(|_| std::process::abort())");
        }
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    fn emit_test(&mut self, t: &TestDecl) {
        let scope = Scope::Test(t.id);
        self.scopes = vec![scope.clone()];
        self.ret = Type::Unit;
        self.may_return_null = false;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let slug: String = t
            .desc
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let slug = slug.trim_matches('_');
        let fn_name = if slug.is_empty() {
            format!("__aoc_test_{}", t.id)
        } else {
            format!("__aoc_test_{}_{}", t.id, slug)
        };
        self.line("");
        self.line("#[cfg(test)]");
        self.line("#[test]");
        self.line(ALLOW);
        self.line(&format!("fn {fn_name}() {{"));
        self.indent += 1;
        if self.opts.profile == CompileProfile::Core {
            let rt_std = if self.is_standalone_core() {
                "aoclang_rt_std"
            } else {
                "aoclang::rt_std"
            };
            self.line(&format!("{rt_std}::init_core_runtime();"));
        }
        self.emit_max_single_alloc_guard();
        for (local, ty) in self.locals(&scope) {
            let declaration = self.local_var_decl(&scope, &local, &ty);
            self.line(&declaration);
        }
        self.stmts(&t.body);
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    /// Переменные области видимости: внутреннее имя и тип, в алфавитном порядке.
    fn locals(&self, scope: &Scope) -> Vec<(String, Type)> {
        let mut names = self
            .analysis
            .vars
            .iter()
            .filter(|((owner, _), _)| owner == scope)
            .map(|((_, name), ty)| (name.clone(), ty.clone()))
            .collect::<Vec<_>>();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        names
    }

    fn function(&mut self, owner: &Scope, stmt: &Stmt) {
        let StmtKind::FnDef {
            name, params, body, ..
        } = &stmt.kind
        else {
            unreachable!("function вызывается для определения функции");
        };
        let key = (owner.clone(), name.clone());
        let info = self
            .analysis
            .functions
            .get(&key)
            .expect("типы функции выведены")
            .clone();
        let scope = Scope::Fn {
            section: scope_section(owner),
            name: name.clone(),
        };
        self.scopes = vec![scope.clone()];
        self.ret = info.ret.clone();
        self.may_return_null = info.may_return_null;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let modes = self
            .analysis
            .param_modes
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let mut signature: Vec<String> = Vec::new();
        for (position, (param, ty)) in params.iter().zip(&info.params).enumerate() {
            let ident = rust_ident(param);
            let _ = ident;
            let rty = self.rust_type(ty);
            match modes.get(position) {
                Some(ParamMode::Read) => {
                    signature.push(format!("{ident}: &{rty}"));
                    self.by_ref.insert(param.clone());
                }
                Some(ParamMode::Mutate) => {
                    signature.push(format!("{ident}: &mut {rty}"));
                    self.by_ref.insert(param.clone());
                    self.by_mut.insert(param.clone());
                }
                // изменяемый: функция может менять параметр на месте до присваивания ему нового значения
                _ => signature.push(format!("mut {ident}: {rty}")),
            }
        }
        // структура общих переменных — последним параметром: к этому моменту аргументы уже вычислены
        if let Some(ctx) = self.ctx_parameter(&key) {
            signature.push(ctx.to_string());
        }
        let returns_value =
            !matches!(info.ret, Type::Unit | Type::Var(_) | Type::Error) || info.may_return_null;
        let result = if !returns_value {
            String::new()
        } else if info.may_return_null {
            format!(" -> Option<{}>", self.rust_type(&info.ret))
        } else {
            format!(" -> {}", self.rust_type(&info.ret))
        };
        self.line("");
        self.line(ALLOW);
        let rust_name = rust_fn_name(owner, name);
        let generics = self
            .analysis
            .fn_sigs
            .get(&key)
            .map(|sig| self.format_generics_decl_with_inferred(&sig.sig.generics, Some(&scope)))
            .unwrap_or_default();
        self.line(&format!(
            "fn {rust_name}{generics}({}){result} {{",
            signature.join(", ")
        ));
        self.indent += 1;
        for (local, ty) in self.locals(&scope) {
            if params.contains(&local) {
                continue;
            }
            let declaration = self.local_var_decl(&scope, &local, &ty);
            self.line(&declaration);
        }
        self.stmts(body);
        if returns_value {
            let tail = format!("{};", self.no_return_call(name, stmt.line));
            self.line(&tail);
        }
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    fn part(&mut self, kind: SectionKind, body: &[Stmt]) {
        let scope = Scope::Part(kind);
        self.scopes = vec![scope.clone()];
        self.ret = Type::Unit;
        self.may_return_null = false;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let number = section_number(kind);
        self.line("");
        self.line(ALLOW);
        self.line(&format!("fn aoc_part{number}(__ctx: &mut AocCommon) {{"));
        self.indent += 1;
        for (key, ty) in self.locals(&scope) {
            // общая переменная живёт в структуре — у части её собственная копия
            if self.common.contains(&key) {
                continue;
            }
            let declaration = self.local_var_decl(&scope, &key, &ty);
            self.line(&declaration);
        }
        self.stmts(body);
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    // ---------------------------------------------------------------- операторы

    /// `true` — блок заканчивается выходом (`return`, `break`, `continue`).
    fn stmts(&mut self, stmts: &[Stmt]) -> bool {
        let mut diverges = false;
        for stmt in stmts {
            if diverges {
                break; // код после выхода недостижим — вывод типов его не проверял
            }
            diverges = self.stmt(stmt);
        }
        diverges
    }

    /// `true` — оператор заканчивает блок выходом.
    fn stmt(&mut self, stmt: &Stmt) -> bool {
        let line = stmt.line;
        self.current_aoc_line = line;
        match &stmt.kind {
            StmtKind::Pass | StmtKind::FnDef { .. } => {}
            StmtKind::Unsafe { body } => {
                self.line("unsafe {");
                self.indent += 1;
                let diverged = self.stmts(body);
                self.indent -= 1;
                self.line("}");
                return diverged;
            }
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => {
                if crate::module_graph::eval_when_cond(cond, self.opts) {
                    return self.stmts(body);
                } else if let Some(alt) = otherwise {
                    return self.stmts(alt);
                }
                return false;
            }
            StmtKind::Expr(expr) => {
                let code = self.expr(expr);
                self.emit(&code);
                if code.ty == Type::Never {
                    if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", code.value()));
                    }
                    return true;
                }
                if self.is_fail_call(expr) {
                    return true;
                }
                // вызовы без результата уже выполнены в подготовке
                if code.ty != Type::Unit {
                    self.line(&format!("let _ = {};", code.value()));
                }
            }
            StmtKind::Assert(expr) => self.assert(expr, line),
            StmtKind::Break => {
                self.line("break;");
                return true;
            }
            StmtKind::Continue => {
                self.line("continue;");
                return true;
            }
            StmtKind::Return(value) => {
                self.return_statement(value.as_ref(), line);
                return true;
            }
            StmtKind::Assign { targets, value } => match targets.as_slice() {
                [target] => self.assign_to(target, value),
                parts => self.unpack(parts, value, line),
            },
            StmtKind::TypedAssign { name, value, .. } => {
                if name == "_" {
                    let code = self.expr(value);
                    self.emit(&code);
                    if code.ty != Type::Unit {
                        self.line(&format!("let _ = {};", code.value()));
                    }
                    return false;
                }
                let scope = self.scope();
                let key = self
                    .analysis
                    .typed_assign_vars
                    .get(&stmt.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        if self
                            .analysis
                            .vars
                            .contains_key(&(scope.clone(), name.clone()))
                        {
                            name.clone()
                        } else {
                            self.analysis
                                .vars
                                .keys()
                                .find(|(s, n)| {
                                    *s == scope
                                        && n.starts_with(name.as_str())
                                        && n[name.len()..].starts_with('#')
                                })
                                .map(|(_, n)| n.clone())
                                .unwrap_or_else(|| name.clone())
                        }
                    });
                let owner = self.owner_of(&key);
                let hint = self.value_hint(&owner, &key);
                let code = self.expr_as(value, Some(&hint));
                self.emit(&code);
                if code.ty == Type::Never {
                    if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", code.value()));
                    }
                    return true;
                }
                let place = if owner == Scope::Common && self.captured_common.contains(&key) {
                    rust_ident(&key)
                } else {
                    self.owned_place(&owner, &key)
                };
                let expected = self.var_type(&owner, &key).clone();
                let rhs = self.stored(&expected, &code);
                self.line(&format!("{place} = {rhs};"));
            }
            StmtKind::AugAssign { target, op, value } => self.aug_assign(target, *op, value),
            StmtKind::If { arms, otherwise } => {
                // блок заканчивается выходом, только если выходят все ветки и ветка «иначе» есть
                let mut all_exit = otherwise.is_some();
                self.if_statement(stmt.id, arms, otherwise.as_deref(), &mut all_exit);
                return all_exit;
            }
            StmtKind::Match { subject, arms } => return self.match_stmt(stmt, subject, arms),
            StmtKind::While { cond, body } => {
                let iter_names = self
                    .analysis
                    .cond_vars
                    .get(&(stmt.id, 0))
                    .cloned()
                    .unwrap_or_default();
                self.with_loop_strings(body, &[cond.expr()], iter_names, |g| {
                    g.while_statement(stmt.id, cond, body)
                });
                return self.analysis.diverging_loops.contains(&stmt.id);
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                let names = self.analysis.loop_vars[&stmt.id].clone();
                if let Some(iter_ty) =
                    self.analysis.expr_types.get(&iter.id).cloned().filter(|t| {
                        matches!(t, Type::Array { .. } | Type::Slice { .. } | Type::Bytes)
                    })
                {
                    self.with_loop_strings(body, &[iter], names.clone(), |g| {
                        g.for_slice_or_array_stmt(pattern, iter, &iter_ty, &names, body);
                    });
                } else {
                    self.with_loop_strings(body, &[iter], names, |g| {
                        g.for_statement(stmt, pattern, iter, body)
                    });
                }
            }
        }
        false
    }

    fn next_loop_id(&mut self) -> usize {
        let id = self.loop_id;
        self.loop_id += 1;
        id
    }

    fn with_loop_strings(
        &mut self,
        body: &[Stmt],
        extra_exprs: &[&Expr],
        iteration_names: Vec<String>,
        emit_loop: impl FnOnce(&mut Self),
    ) {
        let id = self.next_loop_id();
        let scope = self.scope();
        let modified = crate::params::loop_modified_vars(self.analysis, &scope, body, extra_exprs);
        self.loop_strings.push(LoopStrings {
            id,
            scope,
            rebound: crate::infer::assigned_names(body),
            modified,
            iteration_names,
            caches: BTreeSet::new(),
            rect_caches: BTreeSet::new(),
        });
        let start = self.out.len();
        emit_loop(self);
        let indent = INDENT.repeat(self.indent);
        let mut declarations = String::new();
        for decl in self.loop_strings.pop().expect("цикл").declarations() {
            let _ = writeln!(declarations, "{indent}{decl}");
        }
        if !declarations.is_empty() {
            let inserted_bytes = declarations.len();
            let inserted_lines = declarations.bytes().filter(|&b| b == b'\n').count() as u32;
            self.out.insert_str(start, &declarations);
            if self.in_temp_buf == 0 {
                self.rs_line += inserted_lines;
                for sp in &mut self.aocmap.spans {
                    if sp.rs_file == self.rs_file && sp.rs_start >= start {
                        sp.rs_start += inserted_bytes;
                        sp.rs_end += inserted_bytes;
                        sp.rs_line += inserted_lines;
                    }
                }
                for sym in &mut self.aocmap.symbols {
                    if sym.rs_file == self.rs_file && sym.rs_start >= start {
                        sym.rs_start += inserted_bytes;
                        sym.rs_end += inserted_bytes;
                    }
                }
            }
        }
    }

    fn is_fail_call(&self, expr: &Expr) -> bool {
        let expr = self.analysis.lowered.get(&expr.id).unwrap_or(expr);
        matches!(
            &expr.kind,
            ExprKind::Call { func, .. }
                if matches!(&func.kind, ExprKind::Name(n) if n == "fail")
                    && self.function_key("fail").is_none()
                    && !self.analysis.names.contains_key(&func.id)
        )
    }

    fn needs_func_tier_coerce(target: &Type, source: &Type) -> bool {
        let target_inner = match target {
            Type::Opt(inner) => inner.as_ref(),
            other => other,
        };
        let source_inner = match source {
            Type::Opt(inner) => inner.as_ref(),
            other => other,
        };
        matches!(
            (target_inner, source_inner),
            (
                Type::Func {
                    tier: FuncTier::Local | FuncTier::Sync,
                    ..
                },
                Type::Func {
                    tier: FuncTier::FnPtr,
                    ..
                }
            )
        )
    }

    /// Значение для записи в переменную типа `var_ty`: проверенное значение заворачивается в `Some`,
    /// а значение типа `Type::Null` (в Rust оно может иметь тип `Option<()>` или другой `Option<U>`)
    /// приводится к целевому `Option<T>`.
    fn stored(&self, var_ty: &Type, code: &Code) -> String {
        if code.ty == Type::Never && *var_ty != Type::Never {
            return if matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                "unreachable!()".to_string()
            } else {
                format!("{{ let _ = {}; unreachable!() }}", code.value())
            };
        }
        if code.ty == Type::Null && is_optional(var_ty) {
            let inner_rs = match var_ty {
                Type::Opt(inner) => self.rust_type(inner),
                _ => "()".to_string(),
            };
            if matches!(&code.val, Val::Owned(s) if is_pure_literal(s, &Type::Null)) {
                return format!("None::<{inner_rs}>");
            }
            return format!("{{ let _ = {}; None::<{inner_rs}> }}", code.refer());
        }
        let value = code.value();
        let target_inner = match var_ty {
            Type::Opt(inner) => inner.as_ref(),
            other => other,
        };
        let code_inner = match &code.ty {
            Type::Opt(inner) => inner.as_ref(),
            other => other,
        };
        let value = match (target_inner, code_inner) {
            (
                Type::Func {
                    tier: FuncTier::Local,
                    params,
                    ..
                },
                Type::Func {
                    tier: FuncTier::FnPtr,
                    ..
                },
            ) => {
                let ctor = format!("{}::LocalFunc{}::new", self.func_mod(), params.len());
                if is_optional(&code.ty) {
                    format!("({value}).map({ctor})")
                } else {
                    format!("{ctor}({value})")
                }
            }
            (
                Type::Func {
                    tier: FuncTier::Sync,
                    params,
                    ..
                },
                Type::Func {
                    tier: FuncTier::FnPtr,
                    ..
                },
            ) => {
                let ctor = format!("{}::SyncFunc{}::new", self.func_mod(), params.len());
                if is_optional(&code.ty) {
                    format!("({value}).map({ctor})")
                } else {
                    format!("{ctor}({value})")
                }
            }
            _ => value,
        };
        if is_optional(var_ty) && !is_optional(&code.ty) {
            format!("Some({value})")
        } else {
            value
        }
    }

    /// Значение как блок `{ …; значение }` с приведением к `target_ty` (для веток условного выражения).
    fn braced_as(&self, code: &Code, target_ty: &Type, level: usize) -> String {
        let value = self.stored(target_ty, code);
        if code.pre.is_empty() {
            return format!("{{ {value} }}");
        }
        let mut text = String::from("{\n");
        for Line(rel, statement) in &code.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(level + 1 + rel));
        }
        let _ = write!(
            text,
            "{}{value}\n{}}}",
            INDENT.repeat(level + 1),
            INDENT.repeat(level)
        );
        text
    }

    fn aug_assign(&mut self, target: &Expr, op: BinOp, value: &Expr) {
        match &target.kind {
            ExprKind::Name(_) => {
                let code = self.binary(target, op, target, value);
                self.store(target, code);
            }
            ExprKind::Index { .. } | ExprKind::Attr { .. } | ExprKind::Unwrap(_) => {
                self.aug_assign_index(target, op, value);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.aug_assign_index_default(target, recv, index, default, op, value),
            _ => unreachable!("слева от «+=» — имя, поле или элемент контейнера"),
        }
    }

    /// `m[k, default=expr] += v`: лениво читает текущее значение или `default`, вычисляет новое и записывает обратно.
    /// Заимствование словаря завершается до `default` и `v`, чтобы оба могли читать и менять словарь.
    fn aug_assign_index_default(
        &mut self,
        target: &Expr,
        recv: &Expr,
        index: &Expr,
        default: &Expr,
        op: BinOp,
        value: &Expr,
    ) {
        let elem_ty = self.ty(target);
        let rhs_ty = self.ty(value);
        let recv_code = self.expr_mut(recv);
        let index_code = self.expr(index);
        let (pre, mut parts) = self.materialize_except(vec![recv_code, index_code], &[true, false]);
        let index_code = parts.pop().expect("индекс");
        let recv_code = parts.pop().expect("словарь");
        for Line(rel, statement) in &pre {
            self.line_at(self.indent + rel, statement);
        }
        if recv_code.ty == Type::Never || index_code.ty == Type::Never {
            for c in [&recv_code, &index_code] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let key_temp = self.fresh();
        self.line(&format!("let mut {key_temp} = {};", index_code.value()));
        let recv_place = match &recv_code.val {
            Val::Place(s) if s.starts_with('*') => format!("({s})"),
            _ => recv_code.place(),
        };
        let opt_temp = self.fresh();
        self.line(&format!(
            "let {opt_temp} = (&{recv_place}).get(&{key_temp}).cloned();"
        ));
        let def_code = self.expr_as(default, Some(&elem_ty));
        let def_body = self.braced_as(&def_code, &elem_ty, self.indent);
        let old_temp = self.fresh();
        self.line(&format!(
            "let {old_temp} = match {opt_temp} {{ Some(__v) => __v, None => {def_body} }};"
        ));
        let rhs_code = self.expr(value);
        self.emit(&rhs_code);
        if rhs_code.ty == Type::Never {
            if !matches!(&rhs_code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", rhs_code.value()));
            }
            return;
        }
        let old_code = Code::owned(old_temp, elem_ty.clone());
        let new_expr = self.binary_text(
            op,
            &old_code,
            &elem_ty,
            &rhs_code,
            &rhs_ty,
            &elem_ty,
            target.line,
        );
        let new_temp = self.fresh();
        self.line(&format!("let mut {new_temp} = {new_expr};"));
        self.line(&format!(
            "{}::dict_insert(&mut {recv_place}, {key_temp}, {new_temp});",
            self.alloc_rt_mod()
        ));
    }

    /// `xs[i] += v`, `m[k][j] += v`, `p![0] += v`: корень и каждый индекс вычисляются строго один раз,
    /// старое значение читается до вычисления правой части (освобождая заимствование контейнера).
    fn aug_assign_index(&mut self, target: &Expr, op: BinOp, value: &Expr) {
        fn is_lvalue_place(expr: &Expr) -> bool {
            matches!(&expr.kind, ExprKind::Name(_))
        }
        let mut steps: Vec<AugStep<'_>> = Vec::new();
        let mut cur = target;
        loop {
            match &cur.kind {
                ExprKind::Index { recv, index } => {
                    steps.push(AugStep::Index {
                        recv,
                        index,
                        line: cur.line,
                    });
                    cur = recv;
                }
                ExprKind::Attr { recv, name } => {
                    steps.push(AugStep::Attr { recv, name });
                    cur = recv;
                }
                ExprKind::Unwrap(inner) => {
                    steps.push(AugStep::Unwrap { line: cur.line });
                    cur = inner;
                }
                _ => break,
            }
        }
        steps.reverse();
        let root_expr = cur;
        let packed_first = match steps.first() {
            Some(AugStep::Index { recv, line, .. }) => {
                if let Type::Array { elem, len } = self.ty(recv)
                    && let ExprKind::Attr {
                        recv: struct_recv,
                        name: field_name,
                    } = &recv.kind
                    && let Type::Struct { id, .. } = self.ty(struct_recv)
                    && self.is_packed_non_union_struct(id)
                {
                    Some((struct_recv.as_ref(), field_name.as_str(), *elem, len, *line))
                } else {
                    None
                }
            }
            _ => None,
        };

        // Вычисляем все индексы цепочки строго один раз слева направо.
        let mut raw_indices: Vec<Code> = Vec::new();
        let mut idx_tys: Vec<Type> = Vec::new();
        for step in &steps {
            if let AugStep::Index { index, .. } = step {
                idx_tys.push(self.ty(index));
                raw_indices.push(self.expr(index));
            }
        }
        let (idx_pre, idx_codes) = self.materialize(raw_indices);
        for Line(rel, statement) in &idx_pre {
            self.line_at(self.indent + rel, statement);
        }
        if idx_codes.iter().any(|c| c.ty == Type::Never) {
            for c in &idx_codes {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let mut idx_vars: Vec<(String, Type)> = Vec::with_capacity(idx_codes.len());
        for (idx_code, idx_ty) in idx_codes.into_iter().zip(idx_tys) {
            if let Val::Owned(ref name) = idx_code.val
                && is_temp_ident(name)
            {
                idx_vars.push((name.clone(), idx_ty));
            } else {
                let temp = self.fresh();
                self.line(&format!("let mut {temp} = {};", idx_code.value()));
                idx_vars.push((temp, idx_ty));
            }
        }

        if let Some((struct_recv, field_name, slot_ty, len, first_line)) = packed_first {
            let (idx0_var, idx0_ty) = &idx_vars[0];
            let oob0 = self.index_oob_fail(first_line);
            let conv0 = if *idx0_ty == Type::Usize {
                idx0_var.clone()
            } else {
                format!("usize::try_from({idx0_var}).unwrap_or_else(|_| {oob0})")
            };
            let cidx0 = self.fresh();
            self.line(&format!("let {cidx0}: usize = {conv0};"));
            let (base_expr, chain) = self.split_packed_attr_chain(struct_recv);
            let chain_suffix = if chain.is_empty() {
                String::new()
            } else {
                format!(".{}", chain.join("."))
            };
            let struct_read = self.expr(base_expr);
            self.emit(&struct_read);
            if struct_read.ty == Type::Never {
                return;
            }
            let ident = rust_item_ident(field_name);
            self.line(&format!("if {cidx0} >= {len}usize {{ {oob0} }}"));
            let rs_slot_ty = self.rust_type(&slot_ty);
            if steps.len() == 1 {
                let arr_read = self.fresh();
                let old_temp = self.fresh();
                self.line(&format!(
                    "let {arr_read} = ({}){chain_suffix}.{ident};",
                    struct_read.place()
                ));
                self.line(&format!("let {old_temp} = {arr_read}[{cidx0}];"));
                let rhs_ty = self.ty(value);
                let rhs = self.expr(value);
                self.emit(&rhs);
                if rhs.ty == Type::Never {
                    if !matches!(&rhs.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", rhs.value()));
                    }
                    return;
                }
                let old_code = Code::owned(old_temp, slot_ty.clone());
                let new_expr = self.binary_text(
                    op,
                    &old_code,
                    &slot_ty,
                    &rhs,
                    &rhs_ty,
                    &slot_ty,
                    target.line,
                );
                let new_temp = self.fresh();
                self.line(&format!("let mut {new_temp} = {new_expr};"));
                let struct_write = self.expr_mut(base_expr);
                self.emit(&struct_write);
                let ptr_tmp = self.fresh();
                let arr_tmp = self.fresh();
                self.line(&format!("let {ptr_tmp} = &mut ({});", struct_write.place()));
                self.line(&format!(
                    "let mut {arr_tmp} = {ptr_tmp}{chain_suffix}.{ident};"
                ));
                self.line(&format!("{arr_tmp}[{cidx0}] = {new_temp};"));
                self.line(&format!("{ptr_tmp}{chain_suffix}.{ident} = {arr_tmp};"));
                return;
            }
            let arr_read = self.fresh();
            let slot_temp = self.fresh();
            self.line(&format!(
                "let {arr_read} = ({}){chain_suffix}.{ident};",
                struct_read.place()
            ));
            self.line(&format!(
                "let mut {slot_temp}: {rs_slot_ty} = {arr_read}[{cidx0}];"
            ));
            let slot_code = Code {
                pre: Vec::new(),
                val: Val::Place(slot_temp.clone()),
                ty: slot_ty,
                deferred_effect: false,
            };
            self.aug_assign_index_from_root(
                target,
                op,
                value,
                &steps[1..],
                &idx_vars[1..],
                None,
                Some(slot_code),
            );
            let struct_write = self.expr_mut(base_expr);
            self.emit(&struct_write);
            let ptr_tmp = self.fresh();
            let arr_tmp = self.fresh();
            self.line(&format!("let {ptr_tmp} = &mut ({});", struct_write.place()));
            self.line(&format!(
                "let mut {arr_tmp} = {ptr_tmp}{chain_suffix}.{ident};"
            ));
            self.line(&format!("{arr_tmp}[{cidx0}] = {slot_temp};"));
            self.line(&format!("{ptr_tmp}{chain_suffix}.{ident} = {arr_tmp};"));
            return;
        }

        let non_name_root = if is_lvalue_place(root_expr) {
            None
        } else {
            let root_code = self.expr(root_expr);
            self.emit(&root_code);
            if root_code.ty == Type::Never {
                if !matches!(&root_code.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", root_code.value()));
                }
                return;
            }
            let root_temp = self.fresh();
            self.line(&format!("let mut {root_temp} = {};", root_code.value()));
            Some(Code {
                pre: Vec::new(),
                val: Val::Place(root_temp),
                ty: root_code.ty,
                deferred_effect: false,
            })
        };

        self.aug_assign_index_from_root(
            target,
            op,
            value,
            &steps,
            &idx_vars,
            Some(root_expr),
            non_name_root,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn aug_assign_index_from_root(
        &mut self,
        target: &Expr,
        op: BinOp,
        value: &Expr,
        steps: &[AugStep<'_>],
        idx_vars: &[(String, Type)],
        root_expr: Option<&Expr>,
        non_name_root: Option<Code>,
    ) {
        // Читаем старое значение элемента и сразу завершаем заимствование контейнера до `value`.
        let read_root = match &non_name_root {
            Some(root) => root.clone(),
            None => {
                let r = self.expr(root_expr.expect("lvalue корень"));
                self.emit(&r);
                if r.ty == Type::Never {
                    return;
                }
                r
            }
        };
        let mut cur_ref = read_root.refer();
        let mut idx_pos = 0usize;
        let mut checked_idx_vars: Vec<Option<String>> = vec![None; idx_vars.len()];
        for step in steps {
            match step {
                AugStep::Index {
                    recv,
                    line: step_line,
                    ..
                } => {
                    let (idx_var, idx_ty) = &idx_vars[idx_pos];
                    let pos = idx_pos;
                    idx_pos += 1;
                    cur_ref = match self.ty(recv) {
                        Type::List(_) => self.call_rt_at(&cur_ref, idx_var, *step_line),
                        Type::Dict(..) => {
                            self.call_rt_dict_at(&cur_ref, &format!("&{idx_var}"), *step_line)
                        }
                        Type::Array { .. } | Type::Slice { .. } | Type::Bytes => {
                            let oob = self.index_oob_fail(*step_line);
                            let conv = if *idx_ty == Type::Usize {
                                idx_var.clone()
                            } else {
                                format!("usize::try_from({idx_var}).unwrap_or_else(|_| {oob})")
                            };
                            let cidx = self.fresh();
                            self.line(&format!("let {cidx}: usize = {conv};"));
                            self.line(&format!("if {cidx} >= ({cur_ref}).len() {{ {oob} }}"));
                            checked_idx_vars[pos] = Some(cidx.clone());
                            format!("(&({cur_ref})[{cidx}])")
                        }
                        _ => unreachable!(
                            "изменяемый элемент — в списке, словаре, массиве или срезе"
                        ),
                    };
                }
                AugStep::Attr { recv, name } => {
                    let ident = rust_item_ident(name);
                    let rty = self.ty(recv);
                    if let Type::Struct { id, .. } = rty
                        && let Some(sd) = self.analysis.struct_defs.get(&id)
                    {
                        if sd.is_bitfield || self.analysis.host_modules.contains(&sd.module_id) {
                            let tmp = self.fresh();
                            self.line(&format!("let {tmp} = ({cur_ref}).{ident}();"));
                            cur_ref = format!("&{tmp}");
                        } else if self.is_packed_non_union_struct(id) {
                            let tmp = self.fresh();
                            self.line(&format!("let {tmp} = ({cur_ref}).{ident};"));
                            cur_ref = format!("&{tmp}");
                        } else {
                            cur_ref = format!("&({cur_ref}).{ident}");
                        }
                    } else {
                        cur_ref = format!("&({cur_ref}).{ident}");
                    }
                }
                AugStep::Unwrap { line: step_line } => {
                    let unwrapped =
                        self.unwrap_opt_call(&format!("({cur_ref}).as_ref()"), *step_line);
                    cur_ref = format!("&(*{unwrapped})");
                }
            }
        }
        let elem_ty = self.ty(target);
        let old_temp = self.fresh();
        if self.is_copy_val(&elem_ty) {
            self.line(&format!("let {old_temp} = (*{cur_ref});"));
        } else {
            self.line(&format!("let {old_temp} = (*({cur_ref})).clone();"));
        }

        // Вычисляем правую часть и новое значение.
        let rhs_ty = self.ty(value);
        let rhs = self.expr(value);
        self.emit(&rhs);
        if rhs.ty == Type::Never {
            if !matches!(&rhs.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", rhs.value()));
            }
            return;
        }
        let old_code = Code::owned(old_temp, elem_ty.clone());
        let new_expr = self.binary_text(
            op,
            &old_code,
            &elem_ty,
            &rhs,
            &rhs_ty,
            &elem_ty,
            target.line,
        );
        let new_temp = self.fresh();
        self.line(&format!("let mut {new_temp} = {new_expr};"));

        // Записываем новое значение по уже сохранённым индексам.
        let write_root = match non_name_root {
            Some(root) => root,
            None => {
                let w = self.expr_mut(root_expr.expect("lvalue корень"));
                self.emit(&w);
                w
            }
        };
        let mut cur_mut = write_root.place();
        let last = steps.len() - 1;
        let mut write_idx_pos = 0usize;
        // (parent_place, setter_or_field, tmp_var, is_setter)
        let mut writebacks: Vec<(String, String, String, bool)> = Vec::new();
        for step in &steps[..last] {
            match step {
                AugStep::Index {
                    recv,
                    line: step_line,
                    ..
                } => {
                    let (idx_var, _) = &idx_vars[write_idx_pos];
                    let pos = write_idx_pos;
                    write_idx_pos += 1;
                    cur_mut = match self.ty(recv) {
                        Type::List(_) => format!(
                            "*{}",
                            self.call_rt_at_mut(&format!("&mut {cur_mut}"), idx_var, *step_line)
                        ),
                        Type::Dict(..) => format!(
                            "*{}",
                            self.call_rt_dict_at_mut(
                                &format!("&mut {cur_mut}"),
                                &format!("&{idx_var}"),
                                *step_line,
                            )
                        ),
                        Type::Bytes | Type::Array { .. } | Type::Slice { mutable: true, .. } => {
                            let cidx = checked_idx_vars[pos].as_deref().expect("checked");
                            format!("({cur_mut})[{cidx}]")
                        }
                        _ => unreachable!(
                            "изменяемый элемент — в списке, словаре, массиве или срезе"
                        ),
                    };
                }
                AugStep::Attr { recv, name } => {
                    let ident = rust_item_ident(name);
                    let rty = self.ty(recv);
                    if let Type::Struct { id, .. } = rty
                        && let Some(sd) = self.analysis.struct_defs.get(&id)
                    {
                        if sd.is_bitfield || self.analysis.host_modules.contains(&sd.module_id) {
                            let tmp = self.fresh();
                            self.line(&format!("let mut {tmp} = ({cur_mut}).{ident}();"));
                            writebacks.push((cur_mut, (*name).to_string(), tmp.clone(), true));
                            cur_mut = tmp;
                        } else if self.is_packed_non_union_struct(id) {
                            let tmp = self.fresh();
                            self.line(&format!("let mut {tmp} = ({cur_mut}).{ident};"));
                            writebacks.push((cur_mut, ident, tmp.clone(), false));
                            cur_mut = tmp;
                        } else {
                            cur_mut = format!("({cur_mut}).{ident}");
                        }
                    } else {
                        cur_mut = format!("({cur_mut}).{ident}");
                    }
                }
                AugStep::Unwrap { line: step_line } => {
                    let unwrapped =
                        self.unwrap_opt_call(&format!("({cur_mut}).as_mut()"), *step_line);
                    cur_mut = format!("*{unwrapped}");
                }
            }
        }
        match &steps[last] {
            AugStep::Index {
                recv: last_recv,
                line: last_line,
                ..
            } => {
                let (last_idx, _) = &idx_vars[write_idx_pos];
                match self.ty(last_recv) {
                    Type::List(_) => {
                        let target_mut =
                            self.call_rt_at_mut(&format!("&mut {cur_mut}"), last_idx, *last_line);
                        self.line(&format!("*{target_mut} = {new_temp};"));
                    }
                    Type::Dict(..) => {
                        self.line(&format!(
                            "{}::dict_insert(&mut {cur_mut}, {last_idx}, {new_temp});",
                            self.alloc_rt_mod()
                        ));
                    }
                    Type::Bytes | Type::Array { .. } | Type::Slice { mutable: true, .. } => {
                        let cidx = checked_idx_vars[write_idx_pos].as_deref().expect("checked");
                        self.line(&format!("({cur_mut})[{cidx}] = {new_temp};"));
                    }
                    _ => unreachable!(
                        "запись по индексу — в список, словарь, массив или изменяемый срез"
                    ),
                }
            }
            AugStep::Attr { recv, name } => {
                let ident = rust_item_ident(name);
                let rty = self.ty(recv);
                if let Type::Struct { id, args } = &rty
                    && let Some(sd) = self.analysis.struct_defs.get(id)
                {
                    if sd.is_bitfield || self.analysis.host_modules.contains(&sd.module_id) {
                        self.line(&format!("({cur_mut}).set_{name}({new_temp});"));
                    } else if sd.is_union {
                        let gmap: HashMap<String, Type> = sd
                            .generics
                            .iter()
                            .zip(args)
                            .map(|(g, a)| (g.name.clone(), a.clone()))
                            .collect();
                        let field_ty = sd
                            .fields
                            .iter()
                            .find(|(n, _, _)| n == name)
                            .map(|(_, _, t)| subst_generic_type(t, &gmap));
                        if field_ty.as_ref().is_some_and(|ft| !self.is_copy_val(ft)) {
                            self.line(&format!(
                                "({cur_mut}).{ident} = core::mem::ManuallyDrop::new({new_temp});"
                            ));
                        } else {
                            self.line(&format!("({cur_mut}).{ident} = {new_temp};"));
                        }
                    } else {
                        self.line(&format!("({cur_mut}).{ident} = {new_temp};"));
                    }
                } else {
                    self.line(&format!("({cur_mut}).{ident} = {new_temp};"));
                }
            }
            AugStep::Unwrap { line: last_line } => {
                let unwrapped = self.unwrap_opt_call(&format!("({cur_mut}).as_mut()"), *last_line);
                self.line(&format!("*{unwrapped} = {new_temp};"));
            }
        }
        for (parent, field_or_name, tmp, is_setter) in writebacks.into_iter().rev() {
            if is_setter {
                self.line(&format!("({parent}).set_{field_or_name}({tmp});"));
            } else {
                self.line(&format!("({parent}).{field_or_name} = {tmp};"));
            }
        }
    }

    /// Записывает значение `code` в цель присваивания: имя, элемент контейнера или кортеж имён.
    fn store(&mut self, target: &Expr, code: Code) {
        match &target.kind {
            ExprKind::Name(n) if n == "_" => {
                self.emit(&code);
                if code.ty != Type::Unit && code.deferred_effect {
                    self.line(&format!("let _ = {};", code.value()));
                }
            }
            ExprKind::Name(_) => {
                let key = self.name_key(target);
                let owner = self.owner_of(&key);
                self.emit(&code);
                let target_ty = self.value_hint(&owner, &key);
                let stored = self.stored(&target_ty, &code);
                let place = if owner == Scope::Common && self.captured_common.contains(&key) {
                    rust_ident(&key)
                } else {
                    self.owned_place(&owner, &key)
                };
                let active: Vec<_> = self
                    .loop_sources
                    .iter()
                    .filter(|(source, _, _)| source == &key)
                    .cloned()
                    .collect();
                if active.is_empty() {
                    self.line(&format!("{place} = {stored};"));
                } else {
                    // Правая часть может сначала изменить старый контейнер.
                    let new = self.fresh();
                    self.line(&format!("let {new} = {stored};"));
                    for (_, original, saved) in active {
                        self.line(&format!(
                            "{saved}.get_or_insert_with(|| ({original}).clone());"
                        ));
                    }
                    self.line(&format!("{place} = {new};"));
                }
            }
            ExprKind::Index { recv, index } => {
                self.store_index(recv, index, code);
            }
            ExprKind::Tuple(parts) => {
                self.emit(&code);
                self.unpack_parts(parts, code, target.line);
            }
            ExprKind::Attr { recv, name } => {
                let (base_expr, chain) = self.split_packed_attr_chain(recv);
                let recv_ty = self.ty(recv);
                let r = self.expr_mut(base_expr);
                self.emit(&r);
                self.emit(&code);
                if r.ty == Type::Never || code.ty == Type::Never {
                    return;
                }
                let base_place = r.place();
                let chain_suffix = if chain.is_empty() {
                    String::new()
                } else {
                    format!(".{}", chain.join("."))
                };
                let place = format!("{base_place}{chain_suffix}");
                let ident = rust_item_ident(name);
                if let Type::Struct { id, args } = &recv_ty {
                    let sdef = self.analysis.struct_defs.get(id);
                    if sdef.is_some_and(|sd| self.analysis.host_modules.contains(&sd.module_id)) {
                        self.line(&format!("{place}.set_{name}({});", code.value()));
                        return;
                    }
                    let gmap: HashMap<String, Type> = sdef
                        .map(|sd| {
                            sd.generics
                                .iter()
                                .zip(args)
                                .map(|(g, a)| (g.name.clone(), a.clone()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let field_ty = sdef
                        .and_then(|sd| sd.fields.iter().find(|(n, _, _)| n == name))
                        .map(|(_, _, t)| subst_generic_type(t, &gmap));
                    let val_expr = field_ty
                        .as_ref()
                        .map_or_else(|| code.value(), |ft| self.stored(ft, &code));
                    if sdef.is_some_and(|sd| sd.is_bitfield) {
                        if chain.is_empty() {
                            self.line(&format!("{place}.set_{name}({val_expr});"));
                        } else {
                            let ptr_tmp = self.fresh();
                            let bf_tmp = self.fresh();
                            self.line(&format!("let {ptr_tmp} = &mut ({base_place});"));
                            self.line(&format!("let mut {bf_tmp} = {ptr_tmp}{chain_suffix};"));
                            self.line(&format!("{bf_tmp}.set_{name}({val_expr});"));
                            self.line(&format!("{ptr_tmp}{chain_suffix} = {bf_tmp};"));
                        }
                        return;
                    }
                    if sdef.is_some_and(|sd| sd.is_union)
                        && field_ty.as_ref().is_some_and(|ft| !self.is_copy_val(ft))
                    {
                        self.line(&format!(
                            "{place}.{ident} = core::mem::ManuallyDrop::new({val_expr});"
                        ));
                        return;
                    }
                    self.line(&format!("{place}.{ident} = {val_expr};"));
                    return;
                }
                self.line(&format!("{place}.{ident} = {};", code.value()));
            }
            _ => unreachable!("слева от «=» — имя или элемент контейнера"),
        }
    }

    /// `xs[i] = v`, `m[k] = v`, в том числе по цепочке индексов.
    fn store_index(&mut self, recv: &Expr, index: &Expr, code: Code) {
        // как в Python: сначала значение, затем индекс, затем контейнер
        let index_code = self.expr(index);
        let recv_ty = self.ty(recv);
        let packed_attr = if let Type::Array { len, .. } = &recv_ty
            && let ExprKind::Attr {
                recv: struct_recv,
                name: field_name,
            } = &recv.kind
            && let Type::Struct { id, .. } = self.ty(struct_recv)
            && self.is_packed_non_union_struct(id)
        {
            let (base_expr, chain) = self.split_packed_attr_chain(struct_recv);
            Some((base_expr, chain, field_name.as_str(), *len))
        } else {
            None
        };
        let recv_code = if let Some((base_expr, _, _, _)) = &packed_attr {
            self.expr_mut(base_expr)
        } else {
            self.expr_mut(recv)
        };
        let (pre, mut parts) =
            self.materialize_except(vec![code, index_code, recv_code], &[false, false, true]);
        let recv_code = parts.pop().expect("контейнер");
        let index_code = parts.pop().expect("индекс");
        let code = parts.pop().expect("значение");
        for Line(rel, statement) in &pre {
            self.line_at(self.indent + rel, statement);
        }
        if code.ty == Type::Never || index_code.ty == Type::Never || recv_code.ty == Type::Never {
            for c in [&code, &index_code, &recv_code] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let line = index.line;
        // ключ и значение — во временные переменные: они могут читать тот же контейнер, который теперь меняется
        let key = self.fresh();
        let stored_key = match &recv_ty {
            Type::Dict(k, _) => self.stored(k, &index_code),
            _ => index_code.value(),
        };
        self.line(&format!("let mut {key} = {stored_key};"));
        let value = self.fresh();
        let stored_val = match &recv_ty {
            Type::List(item) => self.stored(item, &code),
            Type::Dict(_, item) => self.stored(item, &code),
            Type::Array { elem, .. } | Type::Slice { elem, .. } => self.stored(elem, &code),
            _ => code.value(),
        };
        self.line(&format!("let mut {value} = {stored_val};"));
        match recv_ty {
            Type::Grid => {
                let place = match &recv_code.val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => recv_code.place(),
                };
                self.line(&format!("{place}.set({key}.0, {key}.1, {value}, {line});"));
            }
            Type::List(_) => {
                let target_mut =
                    self.call_rt_at_mut(&format!("&mut {}", recv_code.place()), &key, line);
                self.line(&format!("*{target_mut} = {value};"));
            }
            Type::Dict(..) => {
                self.line(&format!(
                    "{}::dict_insert(&mut {}, {key}, {value});",
                    self.alloc_rt_mod(),
                    recv_code.place()
                ));
            }
            Type::Bytes | Type::Array { .. } | Type::Slice { .. } => {
                let oob = self.index_oob_fail(line);
                let conv = if index_code.ty == Type::Usize {
                    key.clone()
                } else {
                    format!("usize::try_from({key}).unwrap_or_else(|_| {oob})")
                };
                let cidx = self.fresh();
                self.line(&format!("let {cidx}: usize = {conv};"));
                if let Some((_, chain, field_name, len)) = packed_attr {
                    let ident = rust_item_ident(field_name);
                    let chain_suffix = if chain.is_empty() {
                        String::new()
                    } else {
                        format!(".{}", chain.join("."))
                    };
                    self.line(&format!("if {cidx} >= {len}usize {{ {oob} }}"));
                    let ptr_tmp = self.fresh();
                    let arr_tmp = self.fresh();
                    self.line(&format!("let {ptr_tmp} = &mut ({});", recv_code.place()));
                    self.line(&format!(
                        "let mut {arr_tmp} = {ptr_tmp}{chain_suffix}.{ident};"
                    ));
                    self.line(&format!("{arr_tmp}[{cidx}] = {value};"));
                    self.line(&format!("{ptr_tmp}{chain_suffix}.{ident} = {arr_tmp};"));
                } else {
                    self.line(&format!(
                        "if {cidx} >= ({}).len() {{ {oob} }}",
                        recv_code.place()
                    ));
                    self.line(&format!("({})[{cidx}] = {value};", recv_code.place()));
                }
            }
            _ => unreachable!("запись по индексу — в список или словарь"),
        }
    }

    /// Присваивание одному целевому выражению.
    fn assign_to(&mut self, target: &Expr, value: &Expr) {
        if matches!(&target.kind, ExprKind::Name(n) if n == "_") {
            let code = self.expr(value);
            self.emit(&code);
            if code.ty != Type::Unit {
                self.line(&format!("let _ = {};", code.value()));
            }
            return;
        }
        // `q = p`, где обе переменные — `Type::Null` с одинаковым копируемым внутренним типом:
        // присваивание напрямую без обёртки `{ let _ = ...; None }`.
        if matches!(target.kind, ExprKind::Name(_))
            && matches!(value.kind, ExprKind::Name(_))
            && !self.analysis.unwrapped.contains(&value.id)
        {
            let t_key = self.name_key(target);
            let t_owner = self.owner_of(&t_key);
            let v_key = self.name_key(value);
            let v_owner = self.owner_of(&v_key);
            if *self.var_type(&t_owner, &t_key) == Type::Null
                && *self.var_type(&v_owner, &v_key) == Type::Null
            {
                let t_inner = self
                    .analysis
                    .null_inner
                    .get(&(t_owner.clone(), t_key.clone()));
                let v_inner = self.analysis.null_inner.get(&(v_owner, v_key));
                if t_inner == v_inner && t_inner.is_none_or(is_copy) {
                    let code = self.expr(value);
                    self.emit(&code);
                    let place = if t_owner == Scope::Common && self.captured_common.contains(&t_key)
                    {
                        rust_ident(&t_key)
                    } else {
                        self.owned_place(&t_owner, &t_key)
                    };
                    self.line(&format!("{place} = {};", code.value()));
                    return;
                }
            }
        }
        let hint = match &target.kind {
            ExprKind::Name(_) => {
                let key = self.name_key(target);
                let owner = self.owner_of(&key);
                Some(self.value_hint(&owner, &key))
            }
            _ => None,
        };
        let code = self.expr_as(value, hint.as_ref());
        self.store(target, code);
    }

    /// Тип значения переменной с учётом «чего не оказалось»: подсказка для литерала `null`.
    fn value_hint(&self, owner: &Scope, key: &str) -> Type {
        let ty = self.var_type(owner, key).clone();
        match (ty == Type::Null)
            .then(|| {
                self.analysis
                    .null_inner
                    .get(&(owner.clone(), key.to_string()))
            })
            .flatten()
        {
            Some(inner) => Type::Opt(Box::new(inner.clone())),
            None => ty,
        }
    }

    /// `x, y = …`: части кортежа или списка.
    fn unpack(&mut self, parts: &[Expr], value: &Expr, line: u32) {
        // `cost, _ = astar(...)!` / `cost, _ = dijkstra_path(...)!` — путь отбрасывается,
        // поэтому сразу понижаем в безаллокационный cost-only поиск.
        if parts.len() == 2
            && matches!(&parts[1].kind, ExprKind::Name(n) if n == "_")
            && let Some(cost_code) = self.try_weighted_search_unwrap_cost(value)
        {
            if cost_code.ty == Type::Never {
                self.emit(&cost_code);
                if !matches!(&cost_code.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", cost_code.value()));
                }
                return;
            }
            if !matches!(&parts[0].kind, ExprKind::Name(n) if n == "_") {
                self.store(&parts[0], cost_code);
            } else {
                self.emit(&cost_code);
                self.line(&format!("let _ = {};", cost_code.value()));
            }
            return;
        }
        let code = self.expr(value);
        self.emit(&code);
        self.unpack_parts(parts, code, line);
    }

    fn unpack_parts(&mut self, parts: &[Expr], code: Code, line: u32) {
        if code.ty == Type::Never {
            if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", code.value()));
            }
            return;
        }
        let temp = self.fresh();
        self.line(&format!("let mut {temp} = {};", code.value()));
        if matches!(code.ty, Type::List(_)) {
            let check = self.call_rt_check_unpack_len(&format!("{temp}.len()"), parts.len(), line);
            self.line(&check);
        }
        for (position, part) in parts.iter().enumerate() {
            if matches!(&part.kind, ExprKind::Name(n) if n == "_") {
                continue;
            }
            let item_ty = match &code.ty {
                Type::Tuple(items) => items[position].clone(),
                Type::List(item) => (**item).clone(),
                _ => unreachable!("распаковка кортежа или списка"),
            };
            let val = match code.ty {
                Type::Tuple(_) => Val::Ref(format!("&{temp}.{position}")),
                _ => {
                    Val::Ref(self.call_rt_at(&format!("&{temp}"), &format!("{position}i64"), line))
                }
            };
            let item = Code {
                pre: Vec::new(),
                val,
                ty: item_ty,
                deferred_effect: false,
            };
            self.store(part, item);
        }
    }

    fn opt_cond_code(&mut self, value: &Expr, payload_ty: &Type) -> (Vec<Line>, String) {
        let opt_hint = Type::Opt(Box::new(payload_ty.clone()));
        let inner_code = self.expr_as(value, Some(&opt_hint));
        let mut pre = inner_code.pre.clone();
        let opt_val = if inner_code.ty == Type::Never {
            if !matches!(&inner_code.val, Val::Owned(s) if is_temp_ident(s)) {
                pre.push(stmt_line(format!("let _ = {};", inner_code.value())));
            }
            format!("None::<{}>", self.rust_type(payload_ty))
        } else if inner_code.ty == Type::Null {
            self.stored(&opt_hint, &inner_code)
        } else {
            inner_code.value()
        };
        (pre, opt_val)
    }

    fn emit_cond_pattern_assign(
        &mut self,
        pattern: &Pattern,
        payload_ty: &Type,
        val_expr: String,
        vars: &mut &[String],
        line: u32,
    ) {
        match pattern {
            Pattern::Wild => {
                let _ = (&vars[0], val_expr);
                *vars = &vars[1..];
            }
            Pattern::Name(_) => {
                let internal = &vars[0];
                *vars = &vars[1..];
                let stored = self.wrap_optional(internal, payload_ty, val_expr);
                self.line(&format!("{} = {stored};", rust_ident(internal)));
            }
            Pattern::Tuple { parts, .. } => {
                let temp = self.fresh();
                self.line(&format!("let {temp} = {val_expr};"));
                match payload_ty {
                    Type::Tuple(elem_tys) => {
                        for (idx, (part, item_ty)) in parts.iter().zip(elem_tys).enumerate() {
                            self.emit_cond_pattern_assign(
                                part,
                                item_ty,
                                format!("{temp}.{idx}"),
                                vars,
                                line,
                            );
                        }
                    }
                    Type::List(item_ty) => {
                        let check = self.call_rt_check_unpack_len(
                            &format!("{temp}.len()"),
                            parts.len(),
                            line,
                        );
                        self.line(&check);
                        let iter_tmp = self.fresh();
                        self.line(&format!("let mut {iter_tmp} = {temp}.into_iter();"));
                        for part in parts {
                            self.emit_cond_pattern_assign(
                                part,
                                item_ty,
                                format!("{iter_tmp}.next().unwrap()"),
                                vars,
                                line,
                            );
                        }
                    }
                    Type::Never => {
                        for _ in 0..parts.len() {
                            if !vars.is_empty() {
                                *vars = &vars[1..];
                            }
                        }
                    }
                    _ => unreachable!("распаковка Cond::Let проверена выводом типов"),
                }
            }
        }
    }

    fn if_statement(
        &mut self,
        stmt_id: usize,
        arms: &[(Cond, Vec<Stmt>)],
        otherwise: Option<&[Stmt]>,
        all_exit: &mut bool,
    ) {
        let base = self.indent;
        if arms.len() > 32 {
            // Длинные цепочки `elif`: плоские независимые `if !matched` без вложенных `else if`
            // и без помеченных блоков, чтобы не мешать `break`/`continue` внешнего цикла.
            let matched = self.fresh();
            self.line(&format!("let mut {matched} = false;"));
            for (index, (cond, body)) in arms.iter().enumerate() {
                if index > 0 {
                    self.indent = base;
                    self.line(&format!("if !{matched} {{"));
                    self.indent = base + 1;
                } else {
                    self.indent = base;
                }
                let inner = self.indent;
                match cond {
                    Cond::Expr(expr) => {
                        let condition = self.truth(expr);
                        self.emit(&condition);
                        self.line(&format!("if {} {{", condition.place()));
                        self.indent = inner + 1;
                        self.line(&format!("{matched} = true;"));
                        *all_exit &= self.stmts(body);
                        self.indent = inner;
                        self.line("}");
                    }
                    Cond::Let { pattern, value } => {
                        let payload_ty = self.analysis.cond_payloads[&(stmt_id, index)].clone();
                        let vars = self.analysis.cond_vars[&(stmt_id, index)].clone();
                        let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                        let tmp = self.fresh();
                        for Line(rel, statement) in pre {
                            self.line_at(inner + rel, &statement);
                        }
                        self.line(&format!("if let Some({tmp}) = {opt_val} {{"));
                        self.indent = inner + 1;
                        self.line(&format!("{matched} = true;"));
                        let mut slice = vars.as_slice();
                        self.emit_cond_pattern_assign(
                            pattern,
                            &payload_ty,
                            tmp,
                            &mut slice,
                            value.line,
                        );
                        *all_exit &= self.stmts(body);
                        self.indent = inner;
                        self.line("}");
                    }
                }
                if index > 0 {
                    self.indent = base;
                    self.line("}");
                }
            }
            if let Some(body) = otherwise {
                self.indent = base;
                self.line(&format!("if !{matched} {{"));
                self.indent = base + 1;
                *all_exit &= self.stmts(body);
                self.indent = base;
                self.line("}");
            }
            self.indent = base;
            return;
        }
        for (index, (cond, body)) in arms.iter().enumerate() {
            match cond {
                Cond::Expr(expr) => {
                    // подготовка условия первой ветки — перед if; условие ветки elif вычисляется лениво,
                    // поэтому его подготовка уходит в блок `else if { …; условие }`
                    let condition = self.truth(expr);
                    let keyword = if index == 0 {
                        self.emit(&condition);
                        "if"
                    } else {
                        "} else if"
                    };
                    let text = if index == 0 || condition.pre.is_empty() {
                        condition.place()
                    } else {
                        condition.block(base)
                    };
                    self.line(&format!("{keyword} {text} {{"));
                    self.indent = base + 1;
                    *all_exit &= self.stmts(body);
                    self.indent = base;
                }
                Cond::Let { pattern, value } => {
                    let payload_ty = self.analysis.cond_payloads[&(stmt_id, index)].clone();
                    let vars = self.analysis.cond_vars[&(stmt_id, index)].clone();
                    let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                    let tmp = self.fresh();
                    if index == 0 {
                        for Line(rel, statement) in pre {
                            self.line_at(base + rel, &statement);
                        }
                        self.line(&format!("if let Some({tmp}) = {opt_val} {{"));
                    } else if pre.is_empty() {
                        self.line(&format!("}} else if let Some({tmp}) = {opt_val} {{"));
                    } else {
                        self.line(&format!("}} else if let Some({tmp}) = {{"));
                        for Line(rel, statement) in pre {
                            self.line_at(base + 1 + rel, &statement);
                        }
                        self.line_at(base + 1, &opt_val);
                        self.line("} {");
                    }
                    self.indent = base + 1;
                    let mut slice = vars.as_slice();
                    self.emit_cond_pattern_assign(
                        pattern,
                        &payload_ty,
                        tmp,
                        &mut slice,
                        value.line,
                    );
                    *all_exit &= self.stmts(body);
                    self.indent = base;
                }
            }
        }
        self.indent = base;
        if let Some(body) = otherwise {
            self.line("} else {");
            self.indent = base + 1;
            *all_exit &= self.stmts(body);
            self.indent = base;
        }
        self.line("}");
    }

    fn while_statement(&mut self, stmt_id: usize, cond: &Cond, body: &[Stmt]) {
        // `while true:` — только выход по break; так же считает и вывод типов
        if crate::infer::always_true(cond) {
            self.line("loop {");
            self.indent += 1;
            self.stmts(body);
            self.indent -= 1;
            self.line("}");
            return;
        }
        match cond {
            Cond::Expr(expr) => {
                let condition = self.truth(expr);
                let text = if condition.pre.is_empty() {
                    condition.place()
                } else {
                    condition.block(self.indent)
                };
                self.line(&format!("while {text} {{"));
                self.indent += 1;
                self.stmts(body);
                self.indent -= 1;
                self.line("}");
            }
            Cond::Let { pattern, value } => {
                let base = self.indent;
                let payload_ty = self.analysis.cond_payloads[&(stmt_id, 0)].clone();
                let vars = self.analysis.cond_vars[&(stmt_id, 0)].clone();
                let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                let tmp = self.fresh();
                if pre.is_empty() {
                    self.line(&format!("while let Some({tmp}) = {opt_val} {{"));
                } else {
                    self.line(&format!("while let Some({tmp}) = {{"));
                    for Line(rel, statement) in pre {
                        self.line_at(base + 1 + rel, &statement);
                    }
                    self.line_at(base + 1, &opt_val);
                    self.line("} {");
                }
                self.indent = base + 1;
                let mut slice = vars.as_slice();
                self.emit_cond_pattern_assign(pattern, &payload_ty, tmp, &mut slice, value.line);
                self.stmts(body);
                self.indent = base;
                self.line("}");
            }
        }
    }

    fn return_statement(&mut self, value: Option<&Expr>, line: u32) {
        let in_function = matches!(self.scope(), Scope::Fn { .. } | Scope::ModFn { .. })
            && !is_lambda(&self.scope());
        let Some(expr) = value else {
            if in_function && (self.ret != Type::Unit || self.may_return_null) {
                let name = match self.scope() {
                    Scope::Fn { name, .. } | Scope::ModFn { name, .. } => name,
                    _ => unreachable!(),
                };
                let call = self.no_return_call(&name, line);
                self.line(&format!("{call};"));
            } else {
                self.line("return;");
            }
            return;
        };
        let hint = if self.may_return_null {
            Type::Opt(Box::new(self.ret.clone()))
        } else {
            self.ret.clone()
        };
        let code = self.expr_as(expr, Some(&hint));
        self.emit(&code);
        if code.ty == Type::Never {
            if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", code.value()));
            }
            if self.ret == Type::Unit && !self.may_return_null {
                self.line("return;");
            } else {
                self.line("return unreachable!();");
            }
            return;
        }
        let value = match (&code.ty, self.may_return_null) {
            (Type::Null, _) if !code.deferred_effect => "None".to_string(),
            (Type::Null, _) => format!("{{ let _ = {}; None }}", code.refer()),
            (_, true) if !is_optional(&code.ty) => {
                format!("Some({})", self.stored(&self.ret, &code))
            }
            _ => self.stored(&hint, &code),
        };
        self.line(&format!("return {value};"));
    }

    fn assert(&mut self, expr: &Expr, line: u32) {
        let comparison = match &expr.kind {
            ExprKind::Compare { first, rest } if rest.len() == 1 => Some((first, &rest[0])),
            _ => None,
        };
        let Some((first, (op, rhs))) = comparison else {
            let condition = self.truth(expr);
            self.emit(&condition);
            self.line(&format!("if !({}) {{", condition.place()));
            self.indent += 1;
            self.line(&format!(
                "{};",
                self.assert_failed_call(line, "|| String::new()")
            ));
            self.indent -= 1;
            self.line("}");
            return;
        };
        if matches!(op, CmpOp::In | CmpOp::NotIn) {
            self.assert_membership(first, rhs, *op == CmpOp::NotIn, line);
            return;
        }
        // операнды нужны дважды: в условии и в тексте сообщения
        let left = self.expr(first);
        let right = self.expr(rhs);
        let (mut pre, [left, right]) = self.materialize_pair(left, right);
        if left.ty == Type::Never || right.ty == Type::Never {
            for Line(rel, statement) in pre {
                self.line_at(self.indent + rel, &statement);
            }
            for c in [&left, &right] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let copy = is_copy(&left.ty) && is_copy(&right.ty);
        let mut operand = |code: &Code| {
            if copy && (matches!(code.val, Val::Place(_)) || is_frozen(code)) {
                return code.place();
            }
            let name = self.fresh();
            pre.push(stmt_line(format!("let {name} = {};", code.value())));
            name
        };
        let (a, b) = (operand(&left), operand(&right));
        for Line(rel, statement) in pre {
            self.line_at(self.indent + rel, &statement);
        }
        let (left_text, right_text) = if copy {
            (a.clone(), b.clone())
        } else {
            (format!("{a}.clone()"), format!("{b}.clone()"))
        };
        let operator = cmp_operator(*op);
        let condition = if matches!(op, CmpOp::Eq | CmpOp::Ne)
            && (left.ty == Type::Null || right.ty == Type::Null)
        {
            let (other, ty) = if left.ty == Type::Null {
                (&b, &right.ty)
            } else {
                (&a, &left.ty)
            };
            match (ty, op) {
                (Type::Opt(_) | Type::Null, CmpOp::Eq) => format!("({other}).is_none()"),
                (Type::Opt(_) | Type::Null, _) => format!("({other}).is_some()"),
                (_, CmpOp::Eq) => "false".to_string(),
                _ => "true".to_string(),
            }
        } else {
            format!("{left_text} {operator} {right_text}")
        };
        self.line(&format!("if !({condition}) {{"));
        self.indent += 1;
        let io = self.io_mod();
        let assert_call = self.assert_failed_call(
            line,
            &format!(
                "|| format!(\"{{}} {operator} {{}}\", {io}::to_str(&{a}), {io}::to_str(&{b}))"
            ),
        );
        self.line(&format!("{assert_call};"));
        self.indent -= 1;
        self.line("}");
    }

    fn assert_membership(&mut self, item: &Expr, container: &Expr, negated: bool, line: u32) {
        let op = if negated { "not in" } else { "in" };
        let item = self.expr(item);
        let (pre, condition, message) = if let ExprKind::Range {
            start,
            stop,
            inclusive,
        } = &container.kind
        {
            let start = self.expr(start);
            let stop = self.expr(stop);
            let (mut pre, values) = self.materialize(vec![item, start, stop]);
            if values.iter().any(|v| v.ty == Type::Never) {
                for Line(level, text) in pre {
                    self.line_at(self.indent + level, &text);
                }
                for v in &values {
                    if v.ty == Type::Never && !matches!(&v.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", v.value()));
                    }
                }
                return;
            }
            let is_char = values[1].ty == Type::Char;
            let mut names = Vec::new();
            for value in values {
                let name = self.fresh();
                pre.push(stmt_line(format!("let {name} = {};", value.value())));
                names.push(name);
            }
            let (x, a, b) = (&names[0], &names[1], &names[2]);
            let dots = if *inclusive { "..=" } else { ".." };
            let in_range_expr = if self.is_standalone_core() || is_char {
                if *inclusive {
                    format!("({a}..={b}).contains(&{x})")
                } else {
                    format!("({a}..{b}).contains(&{x})")
                }
            } else {
                format!("aoclang::rt::in_range({x}, {a}, {b}, {inclusive})")
            };
            (
                pre,
                in_range_expr,
                format!("format!(\"{{{x}}} {op} {{{a}}}{dots}{{{b}}}\")"),
            )
        } else {
            let container = self.expr(container);
            let (mut pre, [mut item, mut container]) = self.materialize_pair(item, container);
            if item.ty == Type::Never || container.ty == Type::Never {
                for Line(level, text) in pre {
                    self.line_at(self.indent + level, &text);
                }
                for v in [&item, &container] {
                    if v.ty == Type::Never && !matches!(&v.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", v.value()));
                    }
                }
                return;
            }
            for code in [&mut item, &mut container] {
                let name = self.fresh();
                pre.push(stmt_line(format!("let {name} = {};", code.refer())));
                code.val = Val::Ref(name);
            }
            let io = self.io_mod();
            (
                pre,
                self.membership_text(&item, &container),
                format!(
                    "format!(\"{{}} {op} {{}}\", {io}::to_str({}), {io}::to_str({}))",
                    item.refer(),
                    container.refer()
                ),
            )
        };
        for Line(level, text) in pre {
            self.line_at(self.indent + level, &text);
        }
        let failed = if negated {
            condition
        } else {
            format!("!({condition})")
        };
        let assert_call = self.assert_failed_call(line, &format!("|| {message}"));
        self.line(&format!("if {failed} {{ {assert_call}; }}"));
    }

    // ---------------------------------------------------------------- выражения

    fn expr(&mut self, expr: &Expr) -> Code {
        self.expr_with(expr, None, false)
    }

    /// Значение для чтения; `hint` — ожидаемый тип (нужен только литералу `null`).
    fn expr_as(&mut self, expr: &Expr, hint: Option<&Type>) -> Code {
        self.expr_with(expr, hint, false)
    }

    /// Значение в роли изменяемого места (запись по индексу, изменяющий метод, параметр `&mut`).
    fn expr_mut(&mut self, expr: &Expr) -> Code {
        self.expr_with(expr, None, true)
    }

    fn expr_with(&mut self, expr: &Expr, hint: Option<&Type>, mutate: bool) -> Code {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            return self.expr_with(low, hint, mutate);
        }
        let ty = self.ty(expr);
        // тип литерала никогда не «может отсутствовать»: `p = 5; p = null` делает необязательной
        // переменную p, а не само число
        let ty = match &ty {
            Type::Opt(inner) if is_scalar_literal_expr(expr) => (**inner).clone(),
            _ => ty,
        };
        match &expr.kind {
            ExprKind::Int { neg, mag } => {
                let text = format_int_literal(*neg, *mag, &ty);
                Code::owned(text, ty)
            }
            ExprKind::Float(value) => {
                let text = format_float_literal(*value, &ty);
                Code::owned(text, ty)
            }
            ExprKind::TemplateArg { literal, .. } => {
                if let ExprKind::Str(text) = &literal.kind {
                    let s = if ty == Type::StrSlice {
                        format!("{text:?}")
                    } else {
                        format!("String::from({text:?})")
                    };
                    Code::owned(s, ty)
                } else {
                    self.expr_with(literal, hint, mutate)
                }
            }
            ExprKind::Str(text) => {
                let literal = if ty == Type::Char {
                    format!("{:?}", text.chars().next().expect("в символе один знак"))
                } else if ty == Type::StrSlice {
                    format!("{text:?}")
                } else {
                    format!("String::from({text:?})")
                };
                Code::owned(literal, ty)
            }
            ExprKind::Bool(value) => Code::owned(value.to_string(), ty),
            ExprKind::Null => {
                let inner = match hint {
                    Some(Type::Opt(inner)) => self.rust_type(inner),
                    _ => "()".to_string(),
                };
                Code::owned(format!("None::<{inner}>"), Type::Null)
            }
            ExprKind::Name(_) => self.name(expr, ty, mutate, true),
            ExprKind::Path(_) => self.path_code(expr, ty),
            ExprKind::StructLit { path: _, fields } => self.emit_struct_lit(expr, fields, ty),
            ExprKind::Unary { op, operand } => {
                if *op == UnOp::Neg
                    && let ExprKind::Int { neg, mag } = &operand.kind
                    && (!*neg || positive_int_fits(*mag, &ty))
                {
                    let folded_neg = !*neg;
                    let text = format_int_literal(folded_neg, *mag, &ty);
                    return Code::owned(text, ty);
                }
                let inner = self.expr(operand);
                if inner.ty == Type::Never || ty == Type::Never {
                    let pre = inner.pre.clone();
                    return self.never_code_from(pre, &[inner], ty);
                }
                let text = match &ty {
                    Type::Tuple(items) if items.len() == 2 || items.len() == 3 => {
                        let tmp = self.fresh();
                        let neg_elem = |field: &str, ety: &Type| {
                            if ety.is_int() && self.opts.overflow != OverflowPolicy::CargoDefault {
                                let sfx = rust_int_suffix(ety).unwrap_or("i64");
                                match self.opts.overflow {
                                    OverflowPolicy::Checked => {
                                        self.call_rt_core_neg(sfx, field, expr.line)
                                    }
                                    OverflowPolicy::Wrapping => format!("({field}).wrapping_neg()"),
                                    OverflowPolicy::Saturating => {
                                        format!("({field}).saturating_neg()")
                                    }
                                    OverflowPolicy::CargoDefault => format!("(-{field})"),
                                }
                            } else {
                                format!("(-{field})")
                            }
                        };
                        if items.len() == 2 {
                            format!(
                                "{{ let {tmp} = {}; ({}, {}) }}",
                                inner.value(),
                                neg_elem(&format!("{tmp}.0"), &items[0]),
                                neg_elem(&format!("{tmp}.1"), &items[1]),
                            )
                        } else {
                            format!(
                                "{{ let {tmp} = {}; ({}, {}, {}) }}",
                                inner.value(),
                                neg_elem(&format!("{tmp}.0"), &items[0]),
                                neg_elem(&format!("{tmp}.1"), &items[1]),
                                neg_elem(&format!("{tmp}.2"), &items[2]),
                            )
                        }
                    }
                    t if t.is_int() && self.opts.overflow != OverflowPolicy::CargoDefault => {
                        let sfx = rust_int_suffix(t).unwrap_or("i64");
                        match self.opts.overflow {
                            OverflowPolicy::Checked => {
                                self.call_rt_core_neg(sfx, &inner.value(), expr.line)
                            }
                            OverflowPolicy::Wrapping => {
                                format!("({}).wrapping_neg()", inner.value())
                            }
                            OverflowPolicy::Saturating => {
                                format!("({}).saturating_neg()", inner.value())
                            }
                            OverflowPolicy::CargoDefault => format!("(-{})", inner.value()),
                        }
                    }
                    _ => format!("(-{})", inner.value()),
                };
                Code {
                    pre: inner.pre,
                    val: Val::Owned(text),
                    ty,
                    deferred_effect: inner.deferred_effect,
                }
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(expr, *op, lhs, rhs),
            ExprKind::Compare { first, rest } => self.compare(expr, first, rest),
            ExprKind::Boolean { op, operands } => self.boolean(*op, operands),
            ExprKind::Not(operand) => {
                let inner = self.truth(operand);
                let text = format!("(!{})", inner.place());
                Code {
                    pre: inner.pre,
                    val: Val::Owned(text),
                    ty,
                    deferred_effect: inner.deferred_effect,
                }
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                let level = self.indent;
                let condition = self.truth(cond);
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let branch_hint = Some(&effective_ty);
                let left = self.expr_as(then, branch_hint);
                let right = self.expr_as(otherwise, branch_hint);
                let deferred_effect =
                    condition.deferred_effect || left.has_effect() || right.has_effect();
                let text = format!(
                    "if {} {} else {}",
                    condition.place(),
                    self.braced_as(&left, &effective_ty, level),
                    self.braced_as(&right, &effective_ty, level)
                );
                Code {
                    pre: condition.pre,
                    val: Val::Owned(text),
                    ty: effective_ty,
                    deferred_effect,
                }
            }
            ExprKind::Call { func, args } => self.call(expr, func, args, hint),
            ExprKind::Index { recv, index } => {
                if mutate {
                    self.index_mut(expr, recv, index)
                } else {
                    self.index(expr, recv, index)
                }
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.index_default(expr, recv, index, default),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                let recv_ty = self.ty(recv);
                let is_zero_copy_slice = step.is_none()
                    && (matches!(
                        recv_ty,
                        Type::Bytes | Type::Slice { .. } | Type::Array { .. }
                    ) || matches!(
                        &recv_ty,
                        Type::ForeignRust { path, .. } if path == "bytes::Bytes"
                    ));
                if is_zero_copy_slice {
                    let mut raw = vec![self.expr(recv)];
                    let mut start_ty = None;
                    let mut stop_ty = None;
                    if let Some(s) = start {
                        start_ty = Some(self.ty(s));
                        raw.push(self.expr(s));
                    }
                    if let Some(e) = stop {
                        stop_ty = Some(self.ty(e));
                        raw.push(self.expr(e));
                    }
                    let (mut pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let mut it = codes.into_iter();
                    let r = it.next().expect("slice recv");
                    let deferred_effect = r.deferred_effect;
                    let r_place = match &r.val {
                        Val::Place(_) | Val::Ref(_) => r.place(),
                        Val::Owned(s) if is_temp_ident(s) => s.clone(),
                        Val::Owned(_) => {
                            let tmp = self.fresh();
                            pre.push(stmt_line(format!("let {tmp} = {};", r.value())));
                            tmp
                        }
                    };
                    let oob = self.index_oob_fail(expr.line);
                    let lo = match start_ty {
                        Some(sty) => {
                            let sc = it.next().expect("start");
                            if sty == Type::Usize {
                                sc.value()
                            } else {
                                let lo_tmp = self.fresh();
                                pre.push(stmt_line(format!(
                                    "let {lo_tmp}: usize = usize::try_from({}).unwrap_or_else(|_| {oob});",
                                    sc.value()
                                )));
                                lo_tmp
                            }
                        }
                        None => "0usize".to_string(),
                    };
                    let hi = match stop_ty {
                        Some(ety) => {
                            let ec = it.next().expect("stop");
                            if ety == Type::Usize {
                                ec.value()
                            } else {
                                let hi_tmp = self.fresh();
                                pre.push(stmt_line(format!(
                                    "let {hi_tmp}: usize = usize::try_from({}).unwrap_or_else(|_| {oob});",
                                    ec.value()
                                )));
                                hi_tmp
                            }
                        }
                        None => format!("({r_place}).len()"),
                    };
                    if start.is_some() || stop.is_some() {
                        pre.push(stmt_line(format!(
                            "if {lo} > {hi} || {hi} > ({r_place}).len() {{ {oob} }}"
                        )));
                    }
                    Code {
                        pre,
                        val: Val::Owned(format!("(&({r_place})[{lo}..{hi}])")),
                        ty,
                        deferred_effect,
                    }
                } else {
                    self.slice_of(
                        expr,
                        recv,
                        start.as_deref(),
                        stop.as_deref(),
                        step.as_deref(),
                    )
                }
            }
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => self.range_expr(expr, start, stop, *inclusive),
            ExprKind::Unwrap(inner)
                if mutate && !matches!(self.ty(inner), Type::Null | Type::Never) =>
            {
                let opt = self.expr_mut(inner);
                let place = opt.place();
                let unwrapped = self.unwrap_opt_call(&format!("({place}).as_mut()"), expr.line);
                Code {
                    pre: opt.pre,
                    val: Val::Ref(unwrapped),
                    ty,
                    deferred_effect: true,
                }
            }
            ExprKind::Unwrap(inner) => self.unwrap_expr(expr, inner),
            ExprKind::Try(inner) => {
                let inner_code = self.expr(inner);
                if inner_code.ty == Type::Never {
                    return self.never_code_from(inner_code.pre.clone(), &[inner_code], ty);
                }
                let text = format!("({})?", inner_code.value());
                self.result(text, ty, inner_code.pre)
            }
            ExprKind::Coalesce { lhs, rhs } => self.coalesce_expr(expr, lhs, rhs, hint),
            ExprKind::Match { subject, arms } => self.match_expr(expr, subject, arms, hint),
            ExprKind::List(items) if matches!(self.ty(expr), Type::Array { .. }) => {
                let arr_ty = self.ty(expr);
                let Type::Array { elem, .. } = &arr_ty else {
                    unreachable!()
                };
                let mut raw = Vec::with_capacity(items.len());
                for item in items {
                    raw.push(self.expr_as(item, Some(elem)));
                }
                let (pre, codes) = self.materialize(raw);
                if codes.iter().any(|c| c.ty == Type::Never) {
                    return self.never_code_from(pre, &codes, arr_ty);
                }
                let parts: Vec<String> = codes.iter().map(|c| self.stored(elem, c)).collect();
                self.result(format!("[{}]", parts.join(", ")), arr_ty, pre)
            }
            ExprKind::List(items) => self.list_literal(expr, items),
            ExprKind::Dict(pairs) => self.dict_literal(expr, pairs),
            ExprKind::Set(items) => self.set_literal(expr, items),
            ExprKind::Tuple(items) => self.tuple_literal(expr, items),
            ExprKind::Method { recv, name, args } => {
                let recv_ty = self.analysis.expr_types.get(&recv.id).cloned();
                match (recv_ty.as_ref(), name.as_str()) {
                    (Some(Type::Str | Type::StrSlice), "as_bytes") if args.is_empty() => {
                        if let ExprKind::Str(lit) = &recv.kind {
                            self.result(format!("{lit:?}.as_bytes()"), ty, Vec::new())
                        } else {
                            let r = self.expr(recv);
                            let pre = r.pre.clone();
                            self.result(format!("({}.as_bytes())", r.place()), ty, pre)
                        }
                    }
                    (Some(Type::Bytes), "as_bytes" | "as_slice") if args.is_empty() => {
                        let r = self.expr(recv);
                        let pre = r.pre.clone();
                        self.result(format!("({}.as_slice())", r.place()), ty, pre)
                    }
                    (Some(Type::Str), "as_str") if args.is_empty() => {
                        if let ExprKind::Str(lit) = &recv.kind {
                            self.result(format!("{lit:?}"), ty, Vec::new())
                        } else {
                            let r = self.expr(recv);
                            let pre = r.pre.clone();
                            self.result(format!("({}.as_str())", r.place()), ty, pre)
                        }
                    }
                    (Some(Type::StrSlice), "as_str") if args.is_empty() => {
                        if let ExprKind::Str(lit) = &recv.kind {
                            self.result(format!("{lit:?}"), ty, Vec::new())
                        } else {
                            let r = self.expr(recv);
                            let pre = r.pre.clone();
                            self.result(r.value(), ty, pre)
                        }
                    }
                    (Some(Type::Bytes | Type::Slice { .. } | Type::Array { .. }), "len")
                        if args.is_empty() =>
                    {
                        let r = self.expr(recv);
                        let pre = r.pre.clone();
                        self.result(format!("({}.len())", r.place()), ty, pre)
                    }
                    (Some(Type::Bytes | Type::Slice { .. } | Type::Array { .. }), "get")
                        if args.len() == 1 =>
                    {
                        let r = self.expr(recv);
                        let idx = self.expr(&args[0].value);
                        let (pre, codes) = self.materialize(vec![r, idx]);
                        if codes.iter().any(|c| c.ty == Type::Never) {
                            return self.never_code_from(pre, &codes, ty);
                        }
                        let elem_copy = match recv_ty.as_ref() {
                            Some(Type::Bytes) => true,
                            Some(Type::Slice { elem, .. } | Type::Array { elem, .. }) => {
                                self.is_copy_val(elem)
                            }
                            _ => false,
                        };
                        let conv = if elem_copy { "copied()" } else { "cloned()" };
                        let expr_text = if codes[1].ty == Type::Usize {
                            format!("({}).get({}).{conv}", codes[0].place(), codes[1].value())
                        } else {
                            format!(
                                "usize::try_from({}).ok().and_then(|__i| ({}).get(__i).{conv})",
                                codes[1].value(),
                                codes[0].place()
                            )
                        };
                        self.result(expr_text, ty, pre)
                    }
                    (
                        Some(Type::Bytes | Type::Slice { .. } | Type::Array { .. }),
                        "split_at_checked",
                    ) if args.len() == 1 => {
                        let r = self.expr(recv);
                        let idx = self.expr(&args[0].value);
                        let (pre, codes) = self.materialize(vec![r, idx]);
                        if codes.iter().any(|c| c.ty == Type::Never) {
                            return self.never_code_from(pre, &codes, ty);
                        }
                        let expr_text = if codes[1].ty == Type::Usize {
                            format!(
                                "({}).split_at_checked({})",
                                codes[0].place(),
                                codes[1].value()
                            )
                        } else {
                            format!(
                                "usize::try_from({}).ok().and_then(|__i| ({}).split_at_checked(__i))",
                                codes[1].value(),
                                codes[0].place()
                            )
                        };
                        self.result(expr_text, ty, pre)
                    }
                    (Some(rty), "checked_div" | "checked_rem")
                        if rty.is_int() && args.len() == 1 =>
                    {
                        let r = self.expr(recv);
                        let d = self.expr(&args[0].value);
                        let (pre, codes) = self.materialize(vec![r, d]);
                        if codes.iter().any(|c| c.ty == Type::Never) {
                            return self.never_code_from(pre, &codes, ty);
                        }
                        self.result(
                            format!("({}).{name}({})", codes[0].value(), codes[1].value()),
                            ty,
                            pre,
                        )
                    }
                    (Some(Type::ForeignRust { path, .. }), mname)
                        if path == "aoclang_rt_core::mmio::MmioReg" =>
                    {
                        let r = self.expr(recv);
                        match mname {
                            "read" if args.is_empty() => {
                                let pre = r.pre.clone();
                                self.result(format!("unsafe {{ ({}).read() }}", r.place()), ty, pre)
                            }
                            "write" if args.len() == 1 => {
                                let v = self.expr(&args[0].value);
                                let (pre, codes) = self.materialize(vec![r, v]);
                                if codes.iter().any(|c| c.ty == Type::Never) {
                                    return self.never_code_from(pre, &codes, ty);
                                }
                                self.result(
                                    format!(
                                        "unsafe {{ ({}).write({}) }}",
                                        codes[0].place(),
                                        codes[1].value()
                                    ),
                                    ty,
                                    pre,
                                )
                            }
                            "as_ptr" if args.is_empty() => {
                                let pre = r.pre.clone();
                                self.result(format!("({}).as_ptr()", r.place()), ty, pre)
                            }
                            _ => self.method(expr, recv, name, args),
                        }
                    }
                    (Some(Type::ForeignRust { path, .. }), "get")
                        if is_nonzero_rust_path(path) && args.is_empty() =>
                    {
                        let r = self.expr(recv);
                        let pre = r.pre.clone();
                        self.result(format!("({}).get()", r.place()), ty, pre)
                    }
                    (Some(Type::ForeignRust { path, .. }), mname)
                        if path == "bytes::Bytes"
                            && matches!(
                                mname,
                                "len" | "is_empty" | "as_bytes" | "as_slice" | "as_ref"
                            ) =>
                    {
                        let r = self.expr(recv);
                        let pre = r.pre.clone();
                        let call = match mname {
                            "len" => format!("({}.len())", r.place()),
                            "is_empty" => format!("({}.is_empty())", r.place()),
                            _ => format!("(&*{})", r.place()),
                        };
                        self.result(call, ty, pre)
                    }
                    (Some(Type::Var(_)), _) => {
                        let recv_c = self.expr(recv);
                        let mut raw = Vec::with_capacity(args.len() + 1);
                        raw.push(recv_c);
                        for a in args {
                            raw.push(self.expr(&a.value));
                        }
                        let (pre, codes) = self.materialize(raw);
                        if codes.iter().any(|c| c.ty == Type::Never) {
                            return self.never_code_from(pre, &codes, ty);
                        }
                        let r_val = codes[0].value();
                        let a_vals: Vec<String> = codes[1..].iter().map(Code::value).collect();
                        self.result(format!("({r_val}).{name}({})", a_vals.join(", ")), ty, pre)
                    }
                    _ => self.method(expr, recv, name, args),
                }
            }
            ExprKind::Attr { recv, name }
                if name == "await" && self.opts.profile != CompileProfile::Aoc =>
            {
                let c = self.expr(recv);
                if c.ty == Type::Never {
                    return self.never_code_from(c.pre.clone(), &[c], ty);
                }
                self.result(format!("({}).await", c.value()), ty, c.pre)
            }
            ExprKind::Attr { recv, name } => self.attr(expr, recv, name, mutate),
            ExprKind::Lambda { params, body } => self.lambda(expr, params, body, hint),
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => self.comprehension(expr, item, clauses),
            ExprKind::SetComp {
                expr: item,
                clauses,
            } => self.set_comp(expr, item, clauses),
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => self.dict_comp(expr, key, value, clauses),
            ExprKind::DoBlock { stmts, result } => {
                self.do_block(expr, stmts, result.as_deref(), hint)
            }
            ExprKind::UnsafeBlock { stmts, result } => {
                self.prefixed_brace_block("unsafe", expr, stmts, result.as_deref(), hint)
            }
            ExprKind::AsyncBlock {
                is_move,
                stmts,
                result,
            } => {
                let prefix = if *is_move { "async move" } else { "async" };
                self.prefixed_brace_block(prefix, expr, stmts, result.as_deref(), hint)
            }
            ExprKind::Await(inner) => {
                let c = self.expr(inner);
                if c.ty == Type::Never {
                    return self.never_code_from(c.pre.clone(), &[c], ty);
                }
                self.result(format!("({}).await", c.value()), ty, c.pre)
            }
            ExprKind::Cast {
                expr: inner,
                ty: target_te,
            } => {
                let c = self.expr(inner);
                if c.ty == Type::Never {
                    return self.never_code_from(c.pre.clone(), &[c], ty);
                }
                let mod_id = match self.scopes.last() {
                    Some(Scope::Module(id)) | Some(Scope::ModFn { module_id: id, .. }) => *id,
                    _ => ROOT_MODULE_ID,
                };
                let rty = self.rust_type_expr(mod_id, target_te);
                self.result(format!("(({}) as {rty})", c.value()), ty, c.pre)
            }
            ExprKind::MacroCall { path, raw_args } => {
                self.result(format!("{}!{raw_args}", path.join("::")), ty, Vec::new())
            }
            ExprKind::PipeBind(pb) if !pb.optional => {
                let input = &pb.input;
                let internal = &pb.internal;
                let body = &pb.body;
                let owner = self.owner_of(internal);
                let var_ty = {
                    let raw = self.var_type(&owner, internal).clone();
                    if raw == Type::Null {
                        match self
                            .analysis
                            .null_inner
                            .get(&(owner.clone(), internal.clone()))
                        {
                            Some(inner) => Type::Opt(Box::new(inner.clone())),
                            None => Type::Null,
                        }
                    } else {
                        raw
                    }
                };
                let in_code = self.expr_as(input, Some(&var_ty));
                let stored_in = self.stored(&var_ty, &in_code);
                let mut pre = in_code.pre;
                pre.push(stmt_line(format!(
                    "{} = {stored_in};",
                    rust_ident(internal)
                )));
                let body_code = self.expr_with(body, hint, mutate);
                pre.extend(body_code.pre);
                Code {
                    pre,
                    val: body_code.val,
                    ty: body_code.ty,
                    deferred_effect: in_code.deferred_effect || body_code.deferred_effect,
                }
            }
            ExprKind::PipeBind(pb) => {
                let input = &pb.input;
                let internal = &pb.internal;
                let body = &pb.body;
                let level = self.indent;
                let owner = self.owner_of(internal);
                let bound_ty = {
                    let raw = self.var_type(&owner, internal).clone();
                    if raw == Type::Null {
                        match self
                            .analysis
                            .null_inner
                            .get(&(owner.clone(), internal.clone()))
                        {
                            Some(inner) => Type::Opt(Box::new(inner.clone())),
                            None => Type::Null,
                        }
                    } else {
                        raw
                    }
                };
                let lhs_opt_ty = Type::Opt(Box::new(bound_ty.clone()));
                let left = self.expr_as(input, Some(&lhs_opt_ty));
                if left.ty == Type::Never {
                    let pre = left.pre.clone();
                    return self.never_code_from(pre, &[left], ty);
                }
                let left_is_null = left.ty == Type::Null;
                if ty == Type::Unit {
                    let saved_indent = self.indent;
                    self.indent = level + 1;
                    let right = self.expr(body);
                    self.indent = saved_indent;
                    let left_ref = left.refer();
                    let left_val = left.value();
                    let right_val = right.value();
                    let right_is_unit = right.ty == Type::Unit;
                    let mut pre = left.pre;
                    if left_is_null {
                        pre.push(stmt_line(format!("let _ = {left_ref};")));
                        return Code::unit(pre);
                    }
                    let tmp = self.fresh();
                    let stored_tmp = self.wrap_optional(internal, &bound_ty, tmp.clone());
                    pre.push(Line(0, format!("if let Some({tmp}) = {left_val} {{")));
                    pre.push(Line(1, format!("{} = {stored_tmp};", rust_ident(internal))));
                    for Line(rel, st) in right.pre {
                        pre.push(Line(1 + rel, st));
                    }
                    if !right_is_unit {
                        pre.push(Line(1, format!("let _ = {right_val};")));
                    }
                    pre.push(Line(0, "}".to_string()));
                    return Code::unit(pre);
                }
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let none_rs = match &effective_ty {
                    Type::Opt(inner) => format!("None::<{}>", self.rust_type(inner)),
                    _ => "None::<()>".to_string(),
                };
                let saved_indent = self.indent;
                self.indent = level + 2;
                let right = self.expr_as(body, Some(&effective_ty));
                self.indent = saved_indent;
                let deferred_effect = left.deferred_effect || right.has_effect();
                let text = if left_is_null {
                    format!("{{ let _ = {}; {none_rs} }}", left.refer())
                } else {
                    let tmp = self.fresh();
                    let stored_tmp = self.wrap_optional(internal, &bound_ty, tmp.clone());
                    let right_val = self.stored(&effective_ty, &right);
                    let pad1 = INDENT.repeat(level + 1);
                    let pad2 = INDENT.repeat(level + 2);
                    let mut some_arm = String::from("{\n");
                    let _ = writeln!(some_arm, "{pad2}{} = {stored_tmp};", rust_ident(internal));
                    for Line(rel, st) in &right.pre {
                        let _ = writeln!(some_arm, "{}{st}", INDENT.repeat(level + 2 + rel));
                    }
                    let _ = writeln!(some_arm, "{pad2}{right_val}");
                    let _ = write!(some_arm, "{pad1}}}");
                    format!(
                        "match {} {{\n{pad1}Some({tmp}) => {some_arm},\n{pad1}None => {none_rs},\n{}}}",
                        left.value(),
                        INDENT.repeat(level)
                    )
                };
                Code {
                    pre: left.pre,
                    val: Val::Owned(text),
                    ty: effective_ty,
                    deferred_effect,
                }
            }
            ExprKind::It => {
                if self.analysis.names.contains_key(&expr.id) {
                    self.name(expr, ty, mutate, true)
                } else {
                    unreachable!("непониженный it без привязки")
                }
            }
            ExprKind::Pipe { .. } => {
                unreachable!("конвейер и it должны быть понижены при проверке типов")
            }
        }
    }

    fn is_builtin_const(&self, key: &str) -> bool {
        !self.common.iter().any(|c| c == key)
            && self.scopes.iter().all(|s| {
                !self
                    .analysis
                    .vars
                    .contains_key(&(s.clone(), key.to_string()))
            })
    }

    fn builtin_const_code(&self, name: &str, ty: Type) -> Option<Code> {
        let seq = self.alloc_seq_mod();
        match name {
            "LEFT" | "FORWARD" => Some(Code::owned(format!("{seq}::DIR_LEFT"), ty)),
            "RIGHT" | "BACK" => Some(Code::owned(format!("{seq}::DIR_RIGHT"), ty)),
            "DIRS4" => Some(Code::owned("aoclang::grid::dirs4()".to_string(), ty)),
            "DIRS8" => Some(Code::owned("aoclang::grid::dirs8()".to_string(), ty)),
            "NORTH" => Some(Code::owned("aoclang::grid::north()".to_string(), ty)),
            "EAST" => Some(Code::owned("aoclang::grid::east()".to_string(), ty)),
            "SOUTH" => Some(Code::owned("aoclang::grid::south()".to_string(), ty)),
            "WEST" => Some(Code::owned("aoclang::grid::west()".to_string(), ty)),
            _ => None,
        }
    }

    fn emit_struct_lit(&mut self, expr: &Expr, fields: &[(String, Expr)], ty: Type) -> Code {
        let ctor_prefix = match self.analysis.resolved_refs.get(&expr.id) {
            Some(ResolvedRef::StructCtor { type_id }) => {
                if self
                    .analysis
                    .struct_defs
                    .get(type_id)
                    .is_some_and(|sd| sd.is_bitfield)
                {
                    let path = self.nominal_rust_path(*type_id);
                    let mut raw = Vec::with_capacity(fields.len());
                    for (_, fexpr) in fields {
                        raw.push(self.expr(fexpr));
                    }
                    let (mut pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let tmp = self.fresh();
                    pre.push(stmt_line(format!("let mut {tmp} = {path}::new(0);")));
                    for ((fname, _), c) in fields.iter().zip(codes) {
                        pre.push(stmt_line(format!("{tmp}.set_{fname}({});", c.value())));
                    }
                    return Code {
                        pre,
                        val: Val::Owned(tmp),
                        ty,
                        deferred_effect: false,
                    };
                }
                self.nominal_rust_path(*type_id)
            }
            Some(ResolvedRef::EnumVariant { type_id, variant }) => {
                format!(
                    "{}::{}",
                    self.nominal_rust_path(*type_id),
                    rust_item_ident(variant)
                )
            }
            _ => unreachable!("конструктор структуры разрешён при проверке типов"),
        };
        let field_types: HashMap<String, Type> = match &ty {
            Type::Struct { id, args } => self
                .analysis
                .struct_defs
                .get(id)
                .map(|sd| {
                    let gmap: HashMap<String, Type> = sd
                        .generics
                        .iter()
                        .zip(args)
                        .map(|(g, a)| (g.name.clone(), a.clone()))
                        .collect();
                    sd.fields
                        .iter()
                        .map(|(n, _, t)| (n.clone(), subst_generic_type(t, &gmap)))
                        .collect()
                })
                .unwrap_or_default(),
            Type::Enum { id, args } => {
                let vname = match self.analysis.resolved_refs.get(&expr.id) {
                    Some(ResolvedRef::EnumVariant { variant, .. }) => variant.as_str(),
                    _ => "",
                };
                self.analysis
                    .enum_defs
                    .get(id)
                    .and_then(|ed| {
                        let gmap: HashMap<String, Type> = ed
                            .generics
                            .iter()
                            .zip(args)
                            .map(|(g, a)| (g.name.clone(), a.clone()))
                            .collect();
                        ed.variants.iter().find(|(vn, _)| vn == vname).and_then(
                            |(_, vk)| match vk {
                                EnumVariantInfo::Struct(fs) => Some(
                                    fs.iter()
                                        .map(|(n, _, t)| (n.clone(), subst_generic_type(t, &gmap)))
                                        .collect(),
                                ),
                                _ => None,
                            },
                        )
                    })
                    .unwrap_or_default()
            }
            _ => HashMap::new(),
        };
        let mut raw = Vec::with_capacity(fields.len());
        for (fname, fexpr) in fields {
            let fhint = field_types.get(fname);
            raw.push(self.expr_as(fexpr, fhint));
        }
        let (pre, codes) = self.materialize(raw);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let is_union = matches!(
            &ty,
            Type::Struct { id, .. }
                if self.analysis.struct_defs.get(id).is_some_and(|sd| sd.is_union)
        );
        let mut field_strs = Vec::with_capacity(fields.len());
        for ((fname, _), code) in fields.iter().zip(codes) {
            let fty = field_types.get(fname).unwrap_or(&code.ty);
            let stored = self.stored(fty, &code);
            let val = if is_union && !self.is_copy_val(fty) {
                format!("core::mem::ManuallyDrop::new({stored})")
            } else {
                stored
            };
            field_strs.push(format!("{}: {val}", rust_item_ident(fname)));
        }
        let text = format!("{ctor_prefix} {{ {} }}", field_strs.join(", "));
        self.result(text, ty, pre)
    }

    fn path_code(&self, expr: &Expr, ty: Type) -> Code {
        match self.analysis.resolved_refs.get(&expr.id) {
            Some(ResolvedRef::AxisConst(v)) => Code::owned(v.to_string(), ty),
            Some(ResolvedRef::Builtin(bname)) => self
                .builtin_const_code(bname, ty)
                .expect("известная встроенная константа"),
            Some(ResolvedRef::ModConst { module_id, name }) => {
                self.mod_const_code(*module_id, name, ty)
            }
            Some(ResolvedRef::EnumVariant { type_id, variant }) => Code::owned(
                format!(
                    "{}::{}",
                    self.nominal_rust_path(*type_id),
                    rust_item_ident(variant)
                ),
                ty,
            ),
            Some(ResolvedRef::ExternalPath(full)) => Code::owned(full.clone(), ty),
            Some(ResolvedRef::CFfiFn(name)) => Code::owned(format!("__aoc_c_ffi::{name}"), ty),
            Some(ResolvedRef::CppFfiFn(name)) => Code::owned(format!("__aoc_cpp_ffi::{name}"), ty),
            _ => unreachable!("путь должен быть разрешён при проверке типов"),
        }
    }

    /// Имя переменной: по ссылке — параметр-контейнер; после проверки на null — само значение.
    fn name(&mut self, expr: &Expr, ty: Type, mutate: bool, unwrap: bool) -> Code {
        if let Some(resolved) = self.analysis.resolved_refs.get(&expr.id) {
            match resolved {
                ResolvedRef::AxisConst(v) => return Code::owned(v.to_string(), ty),
                ResolvedRef::Builtin(bname) => {
                    if let Some(code) = self.builtin_const_code(bname, ty.clone()) {
                        return code;
                    }
                }
                ResolvedRef::ModConst { module_id, name } => {
                    return self.mod_const_code(*module_id, name, ty);
                }
                ResolvedRef::EnumVariant { type_id, variant } => {
                    return Code::owned(
                        format!(
                            "{}::{}",
                            self.nominal_rust_path(*type_id),
                            rust_item_ident(variant)
                        ),
                        ty,
                    );
                }
                ResolvedRef::ModFn { .. }
                | ResolvedRef::StructCtor { .. }
                | ResolvedRef::TypeMethod { .. }
                | ResolvedRef::ExternalPath(_)
                | ResolvedRef::CFfiFn(_)
                | ResolvedRef::CppFfiFn(_) => {}
            }
        }
        let key = self.name_key(expr);
        if self.is_builtin_const(&key)
            && let Some(code) = self.builtin_const_code(&key, ty.clone())
        {
            return code;
        }
        let owner = self.owner_of(&key);
        let ident = rust_ident(&key);
        let captured = owner == Scope::Common && self.captured_common.contains(&key);
        let place = if owner == Scope::Common && !captured {
            self.owned_place(&owner, &key)
        } else if self.by_ref.contains(&key) {
            // параметр-контейнер передан по ссылке: разыменовываем — чтение, запись и клонирование
            format!("(*{ident})")
        } else {
            ident.clone()
        };
        let val = if unwrap && self.analysis.unwrapped.contains(&expr.id) {
            // изменяемое место — только у владеющих переменных и параметров `&mut`
            let read_only = self.by_ref.contains(&key) && !self.by_mut.contains(&key);
            let projection = if mutate && !read_only {
                "as_mut"
            } else {
                "as_ref"
            };
            // общая переменная — поле структуры, параметр-контейнер — по ссылке
            let base = if owner == Scope::Common && !captured {
                self.owned_place(&owner, &key)
            } else {
                ident.clone()
            };
            Val::Ref(format!("{base}.{projection}().unwrap()"))
        } else {
            Val::Place(place)
        };
        Code {
            pre: Vec::new(),
            val,
            ty,
            deferred_effect: false,
        }
    }

    /// Проверяет, что выражение гарантированно чистое (не может изменять локальные
    /// или `common`-переменные и не имеет наблюдаемых побочных эффектов), чтобы
    /// слияние `((b & m) << s) | (b -- m)` не нарушило порядок вычислений.
    fn expr_is_pure_for_fusion(&self, expr: &Expr) -> bool {
        let e = self.analysis.lowered.get(&expr.id).unwrap_or(expr);
        match &e.kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Null
            | ExprKind::Name(_)
            | ExprKind::Path(_)
            | ExprKind::It => true,
            ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Cast { expr: operand, .. }
            | ExprKind::Attr { recv: operand, .. } => self.expr_is_pure_for_fusion(operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr_is_pure_for_fusion(lhs) && self.expr_is_pure_for_fusion(rhs)
            }
            _ => false,
        }
    }

    /// Приводит величину сдвига битборда (`Bits << s` / `Bits >> s`) к `i64` без
    /// молчаливого сужения или переворота знака (синхронно с WASM-интерпретатором).
    fn bits_shift_to_i64_expr(rhs_val: &str, rhs_ty: &Type) -> String {
        match rhs_ty {
            Type::Int => rhs_val.to_string(),
            Type::I8 | Type::I16 | Type::I32 | Type::U8 | Type::U16 | Type::U32 => {
                format!("i64::from({rhs_val})")
            }
            Type::U64 | Type::U128 | Type::Usize => {
                format!("i64::try_from({rhs_val}).unwrap_or(i64::MAX)")
            }
            Type::I128 => {
                format!("i128::clamp({rhs_val}, i128::from(i64::MIN), i128::from(i64::MAX)) as i64")
            }
            Type::Isize => {
                format!(
                    "{{ let __s: isize = {rhs_val}; i64::try_from(__s).unwrap_or(if __s < 0 {{ i64::MIN }} else {{ i64::MAX }}) }}"
                )
            }
            _ => format!("({rhs_val}) as i64"),
        }
    }

    /// Приводит величину сдвига `Int << s` / `Int >> s` к `i64` так, чтобы значения
    /// за пределами `0..64` гарантированно попадали в проверку диапазона `ishl`/`ishr`.
    fn int_shift_to_i64_expr(rhs_val: &str, rhs_ty: &Type) -> String {
        match rhs_ty {
            Type::Int => rhs_val.to_string(),
            Type::I8 | Type::I16 | Type::I32 | Type::U8 | Type::U16 | Type::U32 => {
                format!("i64::from({rhs_val})")
            }
            Type::U64 | Type::U128 | Type::Usize => {
                format!("i64::try_from({rhs_val}).unwrap_or(64i64)")
            }
            Type::I128 | Type::Isize => {
                format!("i64::try_from({rhs_val}).unwrap_or(-1i64)")
            }
            _ => format!("({rhs_val}) as i64"),
        }
    }

    /// Генерирует битовый сдвиг фиксированного целого (`u8..u128`, `i8..i128`, `usize`, `isize`)
    /// с учётом `OverflowPolicy` (единая семантика в debug, `--release` и WASM).
    fn sized_int_shift_expr(
        &self,
        is_left: bool,
        a: &str,
        b: &str,
        right_ty: &Type,
        line: u32,
    ) -> String {
        let wrap_m = if is_left {
            "wrapping_shl"
        } else {
            "wrapping_shr"
        };
        let chk_m = if is_left {
            "checked_shl"
        } else {
            "checked_shr"
        };
        match self.opts.overflow {
            OverflowPolicy::Wrapping => match right_ty {
                Type::U32 => format!("({a}).{wrap_m}({b})"),
                Type::U8 | Type::U16 => format!("({a}).{wrap_m}(u32::from({b}))"),
                _ => format!("({a}).{wrap_m}(({b}) as u32)"),
            },
            OverflowPolicy::Checked | OverflowPolicy::CargoDefault | OverflowPolicy::Saturating => {
                let fail = self.checked_overflow_fail(line, "сдвиг вне допустимого диапазона");
                match right_ty {
                    Type::U32 => format!("({a}).{chk_m}({b}).unwrap_or_else(|| {fail})"),
                    Type::U8 | Type::U16 => {
                        format!("({a}).{chk_m}(u32::from({b})).unwrap_or_else(|| {fail})")
                    }
                    _ => format!(
                        "u32::try_from({b}).ok().and_then(|__s| ({a}).{chk_m}(__s)).unwrap_or_else(|| {fail})"
                    ),
                }
            }
        }
    }

    /// Распознаёт чистую идиому условного сдвига битборда:
    /// `((b & m) << s) | (b -- m)` / `(b -- m) | ((b & m) << s)` (и аналогично для `>>`),
    /// где `b` и `m` — чистые локальные идентификаторы `Bits`, а `s` — чистое выражение.
    fn try_bits_masked_shift<'b>(&mut self, lhs: &'b Expr, rhs: &'b Expr, line: u32) -> Option<Code>
    where
        'a: 'b,
    {
        let unwrap = |e: &'b Expr| self.analysis.lowered.get(&e.id).unwrap_or(e);
        let ident_name = |e: &'b Expr| -> Option<&'b str> {
            match &unwrap(e).kind {
                ExprKind::Name(n) => Some(n.as_str()),
                _ => None,
            }
        };
        let match_pair = |shifted_side: &'b Expr,
                          stay_side: &'b Expr|
         -> Option<(bool, &'b Expr, &'b Expr, &'b Expr)> {
            let ExprKind::Binary {
                op: BinOp::Exclude,
                lhs: stay_b,
                rhs: stay_m,
            } = &unwrap(stay_side).kind
            else {
                return None;
            };
            let b_name = ident_name(stay_b)?;
            let m_name = ident_name(stay_m)?;
            let ExprKind::Binary {
                op: sh_op @ (BinOp::Shl | BinOp::Shr),
                lhs: sh_lhs,
                rhs: sh_amt,
            } = &unwrap(shifted_side).kind
            else {
                return None;
            };
            let ExprKind::Binary {
                op: BinOp::Intersect,
                lhs: and_l,
                rhs: and_r,
            } = &unwrap(sh_lhs).kind
            else {
                return None;
            };
            let (al, ar) = (ident_name(and_l)?, ident_name(and_r)?);
            if !((al == b_name && ar == m_name) || (al == m_name && ar == b_name)) {
                return None;
            }
            if self.ty(stay_b) != Type::Bits || self.ty(stay_m) != Type::Bits {
                return None;
            }
            Some((*sh_op == BinOp::Shl, stay_b, stay_m, sh_amt))
        };

        let (is_left, b_expr, m_expr, s_expr) =
            match_pair(lhs, rhs).or_else(|| match_pair(rhs, lhs))?;
        if !self.expr_is_pure_for_fusion(s_expr) {
            return None;
        }
        let b_code = self.expr(b_expr);
        let m_code = self.expr(m_expr);
        let s_code = self.expr(s_expr);
        let (pre, codes) = self.materialize(vec![b_code, m_code, s_code]);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return Some(self.never_code_from(pre, &codes, Type::Bits));
        }
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let method = if is_left {
            "shift_masked_left"
        } else {
            "shift_masked_right"
        };
        let shift_arg = Self::bits_shift_to_i64_expr(&codes[2].value(), &codes[2].ty);
        let text = format!(
            "({}).{method}({}, {shift_arg}, {line})",
            codes[0].refer(),
            codes[1].refer(),
        );
        Some(Code {
            pre,
            val: Val::Owned(text),
            ty: Type::Bits,
            deferred_effect,
        })
    }

    fn binary(&mut self, expr: &Expr, op: BinOp, lhs: &Expr, rhs: &Expr) -> Code {
        let line = expr.line;
        let result = self.ty(expr);
        if op == BinOp::Union
            && matches!(result, Type::Bits)
            && let Some(fused) = self.try_bits_masked_shift(lhs, rhs, line)
        {
            return fused;
        }
        let left_ty = self.ty(lhs);
        let right_ty = self.ty(rhs);
        let left = self.expr(lhs);
        let right = self.expr(rhs);
        let (pre, [left, right]) = self.materialize_pair(left, right);
        if left.ty == Type::Never || right.ty == Type::Never || result == Type::Never {
            return self.never_code_from(pre, &[left, right], result);
        }
        let deferred_effect = left.deferred_effect || right.deferred_effect;
        let text = self.binary_text(op, &left, &left_ty, &right, &right_ty, &result, line);
        Code {
            pre,
            val: Val::Owned(text),
            ty: result,
            deferred_effect,
        }
    }

    /// `x == null` и `x != null`; значение без «может отсутствовать» никогда не равно `null`.
    fn null_comparison(&mut self, op: CmpOp, other: &Expr) -> Option<Code> {
        if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            return None;
        }
        // сравнение с null смотрит на саму переменную, даже если она уже проверена
        let code = match &other.kind {
            ExprKind::Name(_) | ExprKind::It => {
                let ty = self.ty(other);
                self.name(other, ty, false, false)
            }
            _ => self.expr(other),
        };
        if code.ty == Type::Never {
            let pre = code.pre.clone();
            return Some(self.never_code_from(pre, &[code], Type::Never));
        }
        let probe = code.place();
        let text = match (&code.ty, op) {
            (Type::Opt(_) | Type::Null, CmpOp::Eq) => format!("{probe}.is_none()"),
            (Type::Opt(_) | Type::Null, CmpOp::Ne) => format!("{probe}.is_some()"),
            _ => format!("{{ let _ = {}; {} }}", code.refer(), op == CmpOp::Ne),
        };
        Some(Code {
            pre: code.pre,
            val: Val::Owned(text),
            ty: Type::Bool,
            deferred_effect: code.deferred_effect,
        })
    }

    fn compare(&mut self, expr: &Expr, first: &Expr, rest: &[(CmpOp, Expr)]) -> Code {
        if let [(op, rhs)] = rest {
            if matches!(op, CmpOp::In | CmpOp::NotIn) {
                return self.contains(expr, first, rhs, *op == CmpOp::NotIn);
            }
            if self.ty(first) == Type::Never || self.ty(rhs) == Type::Never {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                return self.never_code_from(pre, &[left, right], self.ty(expr));
            }
            let other = match (&first.kind, &rhs.kind) {
                (ExprKind::Null, _) => Some(rhs),
                (_, ExprKind::Null) => Some(first),
                _ => None,
            };
            if let Some(other) = other {
                return self
                    .null_comparison(*op, other)
                    .unwrap_or_else(|| Code::owned("false", Type::Bool));
            }
            // Сравнение с переменной типа `Type::Null` (`n = null; xs != n`) проверяем ДО
            // `dataset::is_dataset`, иначе сравнение списка с `n` ошибочно пойдёт в маску.
            if matches!(op, CmpOp::Eq | CmpOp::Ne)
                && (self.ty(first) == Type::Null || self.ty(rhs) == Type::Null)
            {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                let deferred_effect = left.deferred_effect || right.deferred_effect;
                let eq = matches!(op, CmpOp::Eq);
                let text = match (&left.ty, &right.ty) {
                    (Type::Null, Type::Null) => {
                        format!(
                            "{{ let _ = {}; let _ = {}; {eq} }}",
                            left.refer(),
                            right.refer()
                        )
                    }
                    (Type::Null, Type::Opt(_)) => {
                        let check = if eq { "is_none" } else { "is_some" };
                        format!(
                            "{{ let _ = {}; {}.{}() }}",
                            left.refer(),
                            right.place(),
                            check
                        )
                    }
                    (Type::Opt(_), Type::Null) => {
                        let check = if eq { "is_none" } else { "is_some" };
                        format!(
                            "{{ let _ = {}; {}.{}() }}",
                            right.refer(),
                            left.place(),
                            check
                        )
                    }
                    _ => {
                        format!(
                            "{{ let _ = {}; let _ = {}; {} }}",
                            left.refer(),
                            right.refer(),
                            !eq
                        )
                    }
                };
                return Code {
                    pre,
                    val: Val::Owned(text),
                    ty: Type::Bool,
                    deferred_effect,
                };
            }
            // сравнение со списком даёт маску
            let lhs_ty = self.ty(first);
            let rhs_ty = self.ty(rhs);
            let is_set_eq = matches!((&lhs_ty, &rhs_ty), (Type::Set(_), Type::Set(_)))
                && matches!(op, CmpOp::Eq | CmpOp::Ne);
            if !is_set_eq && (dataset::is_dataset(&lhs_ty) || dataset::is_dataset(&rhs_ty)) {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                let deferred_effect = left.deferred_effect || right.deferred_effect;
                let text = dataset::mask_text(
                    self,
                    *op,
                    &left,
                    &left.ty.clone(),
                    &right,
                    &right.ty.clone(),
                    expr.line,
                );
                return Code {
                    pre,
                    val: Val::Owned(text),
                    ty: Type::List(Box::new(Type::Bool)),
                    deferred_effect,
                };
            }
            let left = self.expr(first);
            let right = self.expr(rhs);
            let (pre, [left, right]) = self.materialize_pair(left, right);
            let deferred_effect = left.deferred_effect || right.deferred_effect;
            let text = format!("({} {} {})", left.place(), cmp_operator(*op), right.place());
            return Code {
                pre,
                val: Val::Owned(text),
                ty: Type::Bool,
                deferred_effect,
            };
        }
        // цепочка сравнений длины >= 2: плоский помеченный блок с коротким замыканием,
        // каждый операнд вычисляется не более раза и без рекурсивного роста вложенности
        self.temp += 1;
        let label = format!("'__cmp{}", self.temp);
        let base_level = self.indent;
        let saved_indent = self.indent;
        let mut any_effect = false;
        self.indent = base_level + 1;
        let pad = INDENT.repeat(base_level + 1);
        let mut text = format!("{label}: {{\n");
        let e0 = self.expr(first);
        any_effect |= e0.has_effect();
        for Line(rel, statement) in &e0.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(base_level + 1 + rel));
        }
        if e0.ty == Type::Never {
            if !matches!(&e0.val, Val::Owned(s) if is_temp_ident(s)) {
                let _ = writeln!(text, "{pad}let _ = {};", e0.value());
            }
            let _ = writeln!(text, "{pad}break {label} false;");
        } else {
            let mut prev_var = self.fresh();
            let _ = writeln!(text, "{pad}let {prev_var} = {};", e0.value());
            for (idx, (op, rhs)) in rest.iter().enumerate() {
                let code = self.expr(rhs);
                any_effect |= code.has_effect();
                for Line(rel, statement) in &code.pre {
                    let _ = writeln!(text, "{}{statement}", INDENT.repeat(base_level + 1 + rel));
                }
                if code.ty == Type::Never {
                    if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                        let _ = writeln!(text, "{pad}let _ = {};", code.value());
                    }
                    let _ = writeln!(text, "{pad}break {label} false;");
                    break;
                }
                let next_var = self.fresh();
                let _ = writeln!(text, "{pad}let {next_var} = {};", code.value());
                let op_str = cmp_operator(*op);
                if idx + 1 == rest.len() {
                    let _ = writeln!(text, "{pad}((&{prev_var}) {op_str} (&{next_var}))");
                } else {
                    let _ = writeln!(
                        text,
                        "{pad}if !((&{prev_var}) {op_str} (&{next_var})) {{ break {label} false; }}"
                    );
                    prev_var = next_var;
                }
            }
        }
        self.indent = saved_indent;
        let _ = write!(text, "{}}}", INDENT.repeat(base_level));
        let res_ty = if self.ty(expr) == Type::Never {
            Type::Never
        } else {
            Type::Bool
        };
        Code {
            pre: Vec::new(),
            val: Val::Owned(text),
            ty: res_ty,
            deferred_effect: any_effect,
        }
    }

    /// `a and b` — правая часть вычисляется только при нужде: её подготовка уходит в блок.
    fn boolean(&mut self, op: BoolOp, operands: &[Expr]) -> Code {
        let level = self.indent;
        let mut pre = Vec::new();
        let mut parts = Vec::new();
        let mut deferred_effect = false;
        for (index, operand) in operands.iter().enumerate() {
            let code = self.truth(operand);
            if index == 0 {
                deferred_effect |= code.deferred_effect;
                pre.extend(code.pre.iter().cloned());
                parts.push(code.place());
            } else {
                deferred_effect |= code.has_effect();
                parts.push(code.block(level));
            }
        }
        let joiner = match op {
            BoolOp::And => " && ",
            BoolOp::Or => " || ",
        };
        Code {
            pre,
            val: Val::Owned(format!("({})", parts.join(joiner))),
            ty: Type::Bool,
            deferred_effect,
        }
    }

    /// Условие: значение приводится к логическому по правилам истинности (`null` всегда ложен,
    /// присутствующее значение в `Option<T>` проверяется по тем же правилам, что и `T`).
    fn truth(&mut self, expr: &Expr) -> Code {
        let code = self.expr(expr);
        let probe = code.place();
        let text = match &code.ty {
            Type::Bool => probe,
            t if t.is_int() => format!("({probe} != 0)"),
            t if t.is_float() => format!("({probe} != 0.0)"),
            Type::Str
            | Type::Bytes
            | Type::StrSlice
            | Type::Slice { .. }
            | Type::Array { .. }
            | Type::List(_)
            | Type::Dict(..)
            | Type::Set(_)
            | Type::Grid
            | Type::RectIndex
            | Type::Bits
            | Type::AABox(_) => {
                format!("(!{probe}.is_empty())")
            }
            Type::Null => format!("({probe}.is_some())"),
            Type::Never => {
                if matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                    "false".to_string()
                } else {
                    format!("{{ let _ = {}; false }}", code.value())
                }
            }
            Type::Opt(inner) => match inner.as_ref() {
                Type::Bool => format!("(({probe}) == Some(true))"),
                t if t.is_int() => format!("(({probe}).is_some_and(|__v| __v != 0))"),
                t if t.is_float() => format!("(({probe}).is_some_and(|__v| __v != 0.0))"),
                Type::Str
                | Type::Bytes
                | Type::StrSlice
                | Type::Slice { .. }
                | Type::Array { .. }
                | Type::List(_)
                | Type::Dict(..)
                | Type::Set(_)
                | Type::Grid
                | Type::RectIndex
                | Type::Bits
                | Type::AABox(_) => {
                    format!("(({probe}).as_ref().is_some_and(|__v| !__v.is_empty()))")
                }
                _ => format!("({probe}.is_some())"),
            },
            Type::Ptr { .. } => format!("(!({probe}).is_null())"),
            Type::ForeignRust { .. } => probe.to_string(),
            other => unreachable!("вывод типов не пропускает {other:?} в условии"),
        };
        Code {
            pre: code.pre,
            val: Val::Owned(text),
            ty: Type::Bool,
            deferred_effect: code.deferred_effect,
        }
    }

    fn call(&mut self, expr: &Expr, func: &Expr, args: &[Arg], hint: Option<&Type>) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        if let Some(key) = self.analysis.resolved_call_targets.get(&func.id).cloned() {
            return self.call_function(expr, &key, args);
        }
        if let Some(ResolvedRef::EnumVariant { type_id, variant }) =
            self.analysis.resolved_refs.get(&func.id).cloned()
        {
            let enum_args: &[Type] = match &ty {
                Type::Enum { id, args } if *id == type_id => args.as_slice(),
                _ => match hint {
                    Some(Type::Enum { id, args }) if *id == type_id => args.as_slice(),
                    _ => &[],
                },
            };
            let v_tys: Vec<Type> = self
                .analysis
                .enum_defs
                .get(&type_id)
                .and_then(|ed| {
                    let gmap: HashMap<String, Type> = ed
                        .generics
                        .iter()
                        .zip(enum_args)
                        .map(|(g, a)| (g.name.clone(), a.clone()))
                        .collect();
                    ed.variants
                        .iter()
                        .find(|(vn, _)| *vn == variant)
                        .and_then(|(_, vk)| match vk {
                            EnumVariantInfo::Tuple(ts) => {
                                Some(ts.iter().map(|t| subst_generic_type(t, &gmap)).collect())
                            }
                            _ => None,
                        })
                })
                .unwrap_or_default();
            let raw: Vec<Code> = args
                .iter()
                .enumerate()
                .map(|(i, a)| self.expr_as(&a.value, v_tys.get(i)))
                .collect();
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let call_args: Vec<String> = codes
                .iter()
                .enumerate()
                .map(|(i, c)| self.stored(v_tys.get(i).unwrap_or(&c.ty), c))
                .collect();
            let path = self.nominal_rust_path(type_id);
            let text = format!(
                "{path}::{}({})",
                rust_item_ident(&variant),
                call_args.join(", ")
            );
            return self.result(text, ty, pre);
        }
        if let Some(ResolvedRef::ExternalPath(full)) =
            self.analysis.resolved_refs.get(&func.id).cloned()
        {
            if full == "bytes::Bytes::from_static"
                && args.len() == 1
                && let ExprKind::Str(lit) = &args[0].value.kind
            {
                return self.result(
                    format!("bytes::Bytes::from_static({lit:?}.as_bytes())"),
                    ty,
                    Vec::new(),
                );
            }
            let fn_meta_params: Vec<String> = self
                .find_extern_fn_meta(&full)
                .map(|fm| fm.params.clone())
                .unwrap_or_default();
            let mut raw = Vec::with_capacity(args.len());
            let mut keep_place = Vec::with_capacity(args.len());
            let mut ref_kinds: Vec<Option<bool>> = Vec::with_capacity(args.len());
            for (i, a) in args.iter().enumerate() {
                let kind = fn_meta_params
                    .get(i)
                    .and_then(|p| parse_extern_ref_param(p));
                ref_kinds.push(kind);
                if kind == Some(true) {
                    raw.push(self.expr_mut(&a.value));
                    keep_place.push(true);
                } else {
                    raw.push(self.expr(&a.value));
                    keep_place.push(false);
                }
            }
            let (pre, codes) = self.materialize_except(raw, &keep_place);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let call_args: Vec<String> = codes
                .iter()
                .zip(&ref_kinds)
                .map(|(c, rk)| match rk {
                    Some(true) => {
                        if matches!(c.ty, Type::Slice { mutable: true, .. }) {
                            c.value()
                        } else {
                            c.mut_ref()
                        }
                    }
                    Some(false) => {
                        if matches!(c.ty, Type::StrSlice | Type::CStr | Type::Slice { .. }) {
                            c.value()
                        } else {
                            c.refer()
                        }
                    }
                    None => c.value(),
                })
                .collect();
            let text = if matches!(
                full.as_str(),
                "aoclang_rt_core::mmio::MmioReg::from_raw"
                    | "aoclang_rt_core::mmio::MmioReg::from_addr"
            ) {
                format!("unsafe {{ {full}({}) }}", call_args.join(", "))
            } else {
                format!("{full}({})", call_args.join(", "))
            };
            return self.result(text, ty, pre);
        }
        if let Some(ResolvedRef::CFfiFn(name)) = self.analysis.resolved_refs.get(&func.id).cloned()
        {
            let raw: Vec<Code> = args.iter().map(|a| self.expr(&a.value)).collect();
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let call_args: Vec<String> = codes.iter().map(Code::value).collect();
            let text = format!("__aoc_c_ffi::{name}({})", call_args.join(", "));
            return self.result(text, ty, pre);
        }
        if let Some(ResolvedRef::CppFfiFn(name)) =
            self.analysis.resolved_refs.get(&func.id).cloned()
        {
            let raw: Vec<Code> = args.iter().map(|a| self.expr(&a.value)).collect();
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let call_args: Vec<String> = codes.iter().map(Code::value).collect();
            let text = format!("__aoc_cpp_ffi::{name}({})", call_args.join(", "));
            return self.result(text, ty, pre);
        }
        let builtin_name = match self.analysis.resolved_refs.get(&func.id) {
            Some(ResolvedRef::Builtin(bname)) => Some(bname.as_str()),
            _ => match &func.kind {
                ExprKind::Name(n) => {
                    if self.analysis.names.contains_key(&func.id)
                        && matches!(self.ty(func), Type::Func { .. })
                    {
                        return self.call_value(expr, func, args);
                    }
                    if let Some(key) = self.function_key(n) {
                        return self.call_function(expr, &key, args);
                    }
                    Some(n.as_str())
                }
                _ => return self.call_value(expr, func, args),
            },
        };
        let Some(name) = builtin_name else {
            return self.call_value(expr, func, args);
        };
        if let Some(vis_op) = crate::infer::vis::strip_vis_builtin(name) {
            return self.codegen_vis_call(expr, vis_op, None, args);
        }
        match name {
            "print" => {
                let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                let (mut pre, codes) = self.materialize(raw);
                let shown: Vec<String> = codes.iter().map(Code::refer).collect();
                pre.push(stmt_line(format!(
                    "{}::print(&[{}]);",
                    self.io_mod(),
                    shown.join(", ")
                )));
                Code::unit(pre)
            }
            "dbg" => {
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                if args.len() == 1 {
                    let v = self.expr_as(&args[0].value, Some(&effective_ty));
                    if v.ty == Type::Never {
                        return self.never_code_from(v.pre.clone(), &[v], effective_ty);
                    }
                    let mut pre = v.pre.clone();
                    let tmp = self.fresh();
                    let stored_v = self.stored(&effective_ty, &v);
                    pre.push(stmt_line(format!(
                        "let mut {tmp}: {} = {stored_v};",
                        self.rust_type(&effective_ty)
                    )));
                    pre.push(stmt_line(format!("{}::dbg_write(&{tmp});", self.io_mod())));
                    Code {
                        pre,
                        val: Val::Owned(tmp),
                        ty: effective_ty,
                        deferred_effect: false,
                    }
                } else {
                    let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                    let (mut pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, Type::Str);
                    }
                    let shown: Vec<String> = codes.iter().map(Code::refer).collect();
                    let tmp = self.fresh();
                    let concat_stmt = if self.is_standalone_core() {
                        format!(
                            "let mut {tmp}: String = aoclang_rt_std::dbg_concat_policy(&[{}], {}, {});",
                            shown.join(", "),
                            expr.line,
                            self.runtime_policy_expr()
                        )
                    } else {
                        format!(
                            "let mut {tmp}: String = {}::dbg_concat(&[{}], {});",
                            self.io_mod(),
                            shown.join(", "),
                            expr.line
                        )
                    };
                    pre.push(stmt_line(concat_stmt));
                    Code {
                        pre,
                        val: Val::Owned(tmp),
                        ty: Type::Str,
                        deferred_effect: false,
                    }
                }
            }
            "tap" => {
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let v = self.expr_as(&args[0].value, Some(&effective_ty));
                let cb_code = self.expr(&args[1].value);
                if v.ty == Type::Never || cb_code.ty == Type::Never {
                    let (pre, [v, cb_code]) = self.materialize_pair(v, cb_code);
                    return self.never_code_from(pre, &[v, cb_code], effective_ty);
                }
                let val_param_ty = match &cb_code.ty {
                    Type::Func { params: ps, .. } if ps.len() == 1 => ps[0].clone(),
                    _ => effective_ty.clone(),
                };
                let mut pre = v.pre.clone();
                let tmp = self.fresh();
                let stored_v = self.stored(&effective_ty, &v);
                pre.push(stmt_line(format!(
                    "let mut {tmp}: {} = {stored_v};",
                    self.rust_type(&effective_ty)
                )));
                pre.extend(cb_code.pre.iter().cloned());
                let cb = self.callback_code(&cb_code);
                let arg_ref = if effective_ty == val_param_ty {
                    format!("&{tmp}")
                } else if val_param_ty == Type::Null {
                    "&None::<()>".to_string()
                } else {
                    let arg_tmp = Code {
                        pre: Vec::new(),
                        val: Val::Place(tmp.clone()),
                        ty: effective_ty.clone(),
                        deferred_effect: false,
                    };
                    format!("&({})", self.stored(&val_param_ty, &arg_tmp))
                };
                pre.push(stmt_line(format!("let _ = ({cb})({arg_ref});")));
                Code {
                    pre,
                    val: Val::Owned(tmp),
                    ty: effective_ty,
                    deferred_effect: false,
                }
            }
            "Ok" => {
                let ty_ok = match &ty {
                    Type::Result(ok, _) => Some(ok.as_ref()),
                    _ => None,
                };
                let hint_ok = match hint {
                    Some(Type::Result(ok, _))
                        if !matches!(ok.as_ref(), Type::Null | Type::Var(_) | Type::Error) =>
                    {
                        Some(ok.as_ref())
                    }
                    _ => None,
                };
                let ok_hint = hint_ok.or(ty_ok);
                let code = self.expr_as(&args[0].value, ok_hint);
                let pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], ty);
                }
                let val = ok_hint.map_or_else(|| code.value(), |h| self.stored(h, &code));
                let out_ty = match hint {
                    Some(Type::Result(..)) => hint.unwrap().clone(),
                    _ => ty,
                };
                self.result(format!("Ok({val})"), out_ty, pre)
            }
            "Err" => {
                let ty_err = match &ty {
                    Type::Result(_, err) => Some(err.as_ref()),
                    _ => None,
                };
                let hint_err = match hint {
                    Some(Type::Result(_, err))
                        if !matches!(err.as_ref(), Type::Null | Type::Var(_) | Type::Error) =>
                    {
                        Some(err.as_ref())
                    }
                    _ => None,
                };
                let err_hint = hint_err.or(ty_err);
                let code = self.expr_as(&args[0].value, err_hint);
                let pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], ty);
                }
                let val = err_hint.map_or_else(|| code.value(), |h| self.stored(h, &code));
                let out_ty = match hint {
                    Some(Type::Result(..)) => hint.unwrap().clone(),
                    _ => ty,
                };
                self.result(format!("Err({val})"), out_ty, pre)
            }
            "Bytes" => {
                if args.is_empty() {
                    self.result("Vec::<u8>::new()".to_string(), ty, Vec::new())
                } else {
                    let code = self.expr(&args[0].value);
                    let pre = code.pre.clone();
                    if code.ty == Type::Never {
                        return self.never_code_from(pre, &[code], ty);
                    }
                    let text = match &code.ty {
                        Type::Str => format!("{}.into_bytes()", code.value()),
                        Type::StrSlice => format!("{}.as_bytes().to_vec()", code.value()),
                        Type::Slice { .. } => format!("{}.to_vec()", code.value()),
                        Type::List(elem) if **elem == Type::U8 => code.value(),
                        Type::List(_) => format!(
                            "{}.into_iter().map(|x| x as u8).collect::<Vec<u8>>()",
                            code.value()
                        ),
                        _ => format!("vec![{} as u8]", code.value()),
                    };
                    self.result(text, ty, pre)
                }
            }
            "Bytes_from" => {
                let code = self.expr(&args[0].value);
                let pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], ty);
                }
                let text = match &code.ty {
                    Type::Str => format!("{}.into_bytes()", code.value()),
                    Type::StrSlice => format!("{}.as_bytes().to_vec()", code.value()),
                    Type::Slice { .. } => format!("{}.to_vec()", code.value()),
                    Type::List(elem) if **elem == Type::U8 => code.value(),
                    Type::List(_) => format!(
                        "{}.into_iter().map(|x| x as u8).collect::<Vec<u8>>()",
                        code.value()
                    ),
                    _ => format!("{}.as_bytes().to_vec()", code.refer()),
                };
                self.result(text, ty, pre)
            }
            "Bytes_from_static" => {
                if let ExprKind::Str(lit) = &args[0].value.kind {
                    return self.result(format!("{lit:?}.as_bytes().to_vec()"), ty, Vec::new());
                }
                let code = self.expr(&args[0].value);
                let pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], ty);
                }
                let text = match &code.ty {
                    Type::Str => format!("{}.into_bytes()", code.value()),
                    Type::StrSlice => format!("{}.as_bytes().to_vec()", code.value()),
                    Type::Slice { .. } | Type::Array { .. } => format!("{}.to_vec()", code.value()),
                    Type::List(elem) if **elem == Type::U8 => code.value(),
                    _ => format!("{}.as_bytes().to_vec()", code.refer()),
                };
                self.result(text, ty, pre)
            }
            "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
            | "u128" | "usize" | "f32" | "f64" => {
                let [arg] = args else {
                    unreachable!("у «{name}» один аргумент")
                };
                let code = self.expr(&arg.value);
                let pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], ty);
                }
                let text = match &code.ty {
                    Type::Str | Type::StrSlice => {
                        let fail_parse = self.fail_expr_call("UserFail", line, "\"parse error\"");
                        format!(
                            "{}.parse::<{name}>().unwrap_or_else(|_| {fail_parse})",
                            code.place()
                        )
                    }
                    _ => format!("({} as {name})", code.value()),
                };
                self.result(text, ty, pre)
            }
            "input" => match args.len() {
                0 => self.result(
                    format!("aoclang::input::read(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), {line})"),
                    ty,
                    Vec::new(),
                ),
                1 => {
                    let raw = vec![self.expr(&args[0].value)];
                    let (pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let call = match &codes[0].ty {
                        Type::Int => format!(
                            "aoclang::input::read_year(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), {}, {line})",
                            codes[0].value()
                        ),
                        _ => format!(
                            "aoclang::input::read_file(env!(\"CARGO_MANIFEST_DIR\"), {}, {line})",
                            codes[0].refer()
                        ),
                    };
                    self.result(call, ty, pre)
                }
                2 => {
                    let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                    let (pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let call = format!(
                        "aoclang::input::read_year_file(env!(\"CARGO_MANIFEST_DIR\"), {}, {}, {line})",
                        codes[0].value(),
                        codes[1].refer()
                    );
                    self.result(call, ty, pre)
                }
                _ => unreachable!("число аргументов input проверено выводом типов"),
            },
            "fail" => {
                let [arg] = args else {
                    unreachable!("у «fail» один аргумент: проверяет вывод типов")
                };
                let code = self.expr(&arg.value);
                let mut pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], Type::Never);
                }
                let temp = self.fresh();
                let fail_call = self.fail_expr_call("UserFail", line, &code.refer());
                pre.push(stmt_line(format!("let mut {temp}: () = {fail_call};")));
                Code {
                    pre,
                    val: Val::Owned(temp),
                    ty: Type::Never,
                    deferred_effect: false,
                }
            }
            "abs" | "str" | "int" | "float" => {
                let [arg] = args else {
                    unreachable!("у «{name}» один аргумент: проверяет вывод типов")
                };
                let code = self.expr(&arg.value);
                let arg_ty = code.ty.clone();
                let pre = code.pre.clone();
                if arg_ty == Type::Never && name == "abs" {
                    return self.never_code_from(pre, &[code], ty);
                }
                let text = match name {
                    "abs" => self.abs_text(&code, &arg_ty, line),
                    "str" => format!("{}::to_str({})", self.io_mod(), code.refer()),
                    "int" => match arg_ty {
                        t if t.is_int() => format!("({} as i64)", code.value()),
                        t if t.is_float() => format!("({} as i64)", code.value()),
                        Type::Str => {
                            self.call_rt_policy("parse_int", &format!("{}, {line}", code.refer()))
                        }
                        // символ и другое — через текстовое представление
                        _ => self.call_rt_policy(
                            "parse_int",
                            &format!("&{}::to_str({}), {line}", self.io_mod(), code.refer()),
                        ),
                    },
                    _ => match arg_ty {
                        Type::Float => code.value(),
                        Type::F32 => format!("({} as f64)", code.value()),
                        t if t.is_int() => format!("({} as f64)", code.value()),
                        Type::Str => {
                            self.call_rt_policy("parse_float", &format!("{}, {line}", code.refer()))
                        }
                        _ => self.call_rt_policy(
                            "parse_float",
                            &format!("&{}::to_str({}), {line}", self.io_mod(), code.refer()),
                        ),
                    },
                };
                self.result(text, ty, pre)
            }
            "min" | "max" => {
                let cb_mut_ctx = self.inline_args_need_mut_ctx(args);
                let raw: Vec<Code> = args
                    .iter()
                    .map(|arg| {
                        let code = self.expr(&arg.value);
                        if !self.is_inline_lambda(&arg.value)
                            && ((cb_mut_ctx && self.touches_common_place(&code))
                                || self.inline_args_mutate_var(args, &arg.value))
                        {
                            self.snapshot(code)
                        } else {
                            code
                        }
                    })
                    .collect();
                let (mut pre, codes) = self.materialize(raw);
                if codes.iter().any(|c| c.ty == Type::Never) {
                    return self.never_code_from(pre, &codes, ty);
                }
                let mut values = Vec::new();
                let mut key: Option<Code> = None;
                for (arg, code) in args.iter().zip(codes) {
                    match arg.name.as_deref() {
                        None => values.push(code),
                        Some("key") => key = Some(code),
                        _ => {}
                    }
                }
                // min(xs, key=f) / min(xs): элемент с наименьшим или наибольшим значением/ключом
                if let [code] = values.as_slice()
                    && let Type::List(item) | Type::Set(item) = &code.ty
                {
                    let seq = self.alloc_seq_mod();
                    let is_set = matches!(&code.ty, Type::Set(_));
                    if let Some(key_code) = key {
                        let pick = if name == "min" { "min_by" } else { "max_by" };
                        let slice_arg = if is_set {
                            format!("&{seq}::set_to_vec({})", code.refer())
                        } else {
                            code.refer()
                        };
                        let text = self.call_seq_policy(
                            pick,
                            &format!("{slice_arg}, {line}, {}", self.callback(&key_code)),
                        );
                        return self.result(text, (**item).clone(), pre);
                    }
                    let pick = match (is_set, name == "min") {
                        (true, true) => "min_of_set",
                        (true, false) => "max_of_set",
                        (false, true) => "min_of",
                        (false, false) => "max_of",
                    };
                    let text = self.call_seq_policy(pick, &format!("{}, {line}", code.refer()));
                    return self.result(text, (**item).clone(), pre);
                }
                // список/множество и число: ограничение каждого элемента
                if let [left, right] = values.as_slice()
                    && (matches!(left.ty, Type::List(_) | Type::Set(_))
                        || matches!(right.ty, Type::List(_) | Type::Set(_)))
                {
                    let (container, scalar, item, is_set) = match (&left.ty, &right.ty) {
                        (Type::List(item), _) => (left, right, item, false),
                        (_, Type::List(item)) => (right, left, item, false),
                        (Type::Set(item), _) => (left, right, item, true),
                        (_, Type::Set(item)) => (right, left, item, true),
                        _ => unreachable!("два аргумента min/max — список/множество и число"),
                    };
                    let item_ty = self.rust_type(item);
                    let alloc_rt = self.alloc_rt_mod();
                    let seq = self.alloc_seq_mod();
                    let pick = if name == "min" { "min_val" } else { "max_val" };
                    let s_expr = if is_frozen(scalar) && !scalar.deferred_effect {
                        scalar.value()
                    } else {
                        let tmp = self.fresh();
                        pre.push(stmt_line(format!("let {tmp} = {};", scalar.value())));
                        tmp
                    };
                    let text = if is_set {
                        format!(
                            "({}).iter().copied().map(|v_x: {item_ty}| {alloc_rt}::{pick}(v_x, {s_expr})).collect::<{}::BTreeSet<_>>()",
                            container.place(),
                            self.collections_mod()
                        )
                    } else {
                        format!(
                            "{seq}::map({}, |v_x: &{item_ty}| {alloc_rt}::{pick}(*v_x, {s_expr}))",
                            container.refer()
                        )
                    };
                    return self.result(text, ty, pre);
                }
                let pick = if name == "min" { "min_val" } else { "max_val" };
                let mut text = values[0].value();
                if self.is_standalone_core() && !self.opts.alloc {
                    for value in &values[1..] {
                        let cmp = if name == "min" { "<" } else { ">" };
                        text = format!(
                            "{{ let __a = {text}; let __b = {}; if __a {cmp} __b {{ __a }} else {{ __b }} }}",
                            value.value()
                        );
                    }
                } else {
                    let alloc_rt = self.alloc_rt_mod();
                    for value in &values[1..] {
                        text = format!("{alloc_rt}::{pick}({text}, {})", value.value());
                    }
                }
                self.result(text, ty, pre)
            }
            other => {
                if let Some(code) = self.collection_builtin(expr, other, args) {
                    return code;
                }
                unreachable!("неизвестная встроенная функция «{other}»")
            }
        }
    }

    pub(super) fn callback_code(&self, code: &Code) -> String {
        if let Val::Owned(s) = &code.val
            && s.starts_with('|')
        {
            return s.clone();
        }
        let Type::Func { tier, params, .. } = &code.ty else {
            return code.value();
        };
        let sig: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(i, p)| format!("__a{i}: &{}", self.rust_type(p)))
            .collect();
        let pass: Vec<String> = (0..params.len()).map(|i| format!("__a{i}")).collect();
        let is_fn_ptr = matches!(tier, FuncTier::FnPtr | FuncTier::ExternC);
        match &code.val {
            Val::Place(s) => {
                if is_fn_ptr {
                    format!("|{}| ({s})({})", sig.join(", "), pass.join(", "))
                } else {
                    format!("|{}| ({s}).call({})", sig.join(", "), pass.join(", "))
                }
            }
            Val::Ref(s) if s.ends_with(".as_ref().unwrap()") => {
                if is_fn_ptr {
                    format!("|{}| (*({s}))({})", sig.join(", "), pass.join(", "))
                } else {
                    format!("|{}| (*({s})).call({})", sig.join(", "), pass.join(", "))
                }
            }
            Val::Ref(s) => {
                if is_fn_ptr {
                    format!(
                        "{{ let __cb = (*({s})); move |{}| (__cb)({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                } else {
                    format!(
                        "{{ let __cb = (*({s})).clone(); move |{}| (__cb).call({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                }
            }
            Val::Owned(s) => {
                if is_fn_ptr {
                    format!(
                        "{{ let __cb = {s}; move |{}| (__cb)({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                } else {
                    format!(
                        "{{ let __cb = {s}; move |{}| (__cb).call({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                }
            }
        }
    }

    fn abs_text(&self, code: &Code, arg_ty: &Type, line: u32) -> String {
        let abs = |value: &str, ty: &Type| {
            if ty.is_unsigned_int() {
                value.to_string()
            } else if self.opts.forbid_implicit_panics && ty.is_signed_int() {
                format!("({value}).wrapping_abs()")
            } else if *ty == Type::Int {
                if self.is_standalone_core() {
                    format!(
                        "aoclang_rt_core::int_abs_policy({value}, {line}, {})",
                        self.runtime_policy_expr()
                    )
                } else {
                    format!("aoclang::rt::int_abs({value}, {line})")
                }
            } else if ty.is_signed_int() {
                format!(
                    "({value}).checked_abs().unwrap_or_else(|| {})",
                    self.checked_overflow_fail(line, "переполнение при взятии модуля")
                )
            } else {
                format!("({value}).abs()")
            }
        };
        match arg_ty {
            Type::List(item) => format!(
                "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                code.place(),
                abs("x", item)
            ),
            Type::Set(item) => format!(
                "({}).iter().copied().map(|x| {}).collect::<{}::BTreeSet<_>>()",
                code.place(),
                abs("x", item),
                self.collections_mod()
            ),
            _ => abs(&code.value(), arg_ty),
        }
    }

    /// Вызов функции пользователя: аргументы вычисляются слева направо во временные переменные;
    /// контейнеры передаются по ссылке в зависимости от того, меняет ли их функция.
    fn call_function(&mut self, expr: &Expr, key: &(Scope, String), args: &[Arg]) -> Code {
        let ty = self.ty(expr);
        let info = self.analysis.functions[key].clone();
        let modes = self
            .analysis
            .param_modes
            .get(key)
            .cloned()
            .unwrap_or_default();
        // функция видит общую структуру (читает или меняет): её поля нельзя заимствовать в том же вызове
        let common_prefix = if self.building_common {
            "c.c_"
        } else {
            "__ctx.c_"
        };
        let const_prefix = if self.building_common {
            "c.__const.c_"
        } else {
            "__ctx.__const.c_"
        };
        let sees_common = self.ctx_parameter(key).is_some() && !self.building_common
            || self.building_common && self.fn_reads_common(&self.scope_of_key(key));
        let mut raw_codes = Vec::with_capacity(args.len());
        let mut keep_place = Vec::with_capacity(args.len());
        for (position, (arg, param)) in args.iter().zip(&info.params).enumerate() {
            // изменяемому параметру нужно изменяемое место (`ys[0]`, а не ссылка для чтения)
            let mutable = matches!(modes.get(position), Some(ParamMode::Mutate));
            let mut code = self.expr_with(&arg.value, Some(param), mutable);
            // Скалярный или не-именованный читаемый аргумент может обращаться к передаваемому
            // изменяемому контейнеру: `add(xs, xs[0])`, `f(xs, ys[xs[0]])`.
            // Замораживаем его до выдачи изменяемых ссылок и перемещения контейнера в `Some`.
            let arg_expr = self
                .analysis
                .lowered
                .get(&arg.value.id)
                .unwrap_or(&arg.value);
            if modes.contains(&ParamMode::Mutate)
                && (modes.get(position) == Some(&ParamMode::Value)
                    || (modes.get(position) == Some(&ParamMode::Read)
                        && !matches!(arg_expr.kind, ExprKind::Name(_))))
            {
                code = self.snapshot(code);
            }
            raw_codes.push(code);
            keep_place.push(mutable);
        }
        for arg in args.iter().skip(info.params.len()) {
            raw_codes.push(self.expr(&arg.value));
            keep_place.push(false);
        }
        let (mut pre, codes) = self.materialize_except(raw_codes, &keep_place);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let mut call_args = Vec::new();
        // общие поля, временно изъятые из структуры: поле и его временная копия
        let mut taken: Vec<(String, String)> = Vec::new();
        let mut optional_places = Vec::new();
        for (position, code) in codes.into_iter().enumerate() {
            if position >= info.params.len() {
                call_args.push(code.value());
                continue;
            }
            let param_ty = &info.params[position];
            let needs_opt_coerce = matches!(param_ty, Type::Opt(_))
                && (code.ty == Type::Null || !is_optional(&code.ty));
            let needs_tier_coerce = Self::needs_func_tier_coerce(param_ty, &code.ty);
            let touches_common =
                code.place().contains(common_prefix) || code.place().contains(const_prefix);
            let value = match modes.get(position) {
                Some(ParamMode::Read) => {
                    if needs_opt_coerce || needs_tier_coerce {
                        format!("&({})", self.stored(param_ty, &code))
                    } else if sees_common && touches_common {
                        // читающему параметру достаточно копии (заимствование общей структуры конфликтовало бы)
                        format!("&({})", code.value())
                    } else {
                        code.refer()
                    }
                }
                Some(ParamMode::Mutate)
                    if needs_opt_coerce
                        && (code.ty == Type::Null || matches!(code.val, Val::Owned(_))) =>
                {
                    format!("&mut ({})", self.stored(param_ty, &code))
                }
                Some(ParamMode::Mutate) => {
                    let mut place = code.mut_ref();
                    if sees_common && touches_common {
                        let (lines, local) = self.take_common(&place, common_prefix, &mut taken);
                        pre.extend(lines);
                        place = local;
                    }
                    if needs_opt_coerce {
                        // Аргумент T для &mut Option<T>: сохраняем адрес места (индекс вычисляется
                        // один раз) и возвращаем изменённый контейнер после вызова.
                        let address = self.fresh();
                        let opt = self.fresh();
                        let def_val = self.default_value(&code.ty);
                        pre.push(stmt_line(format!("let {address} = {place};")));
                        pre.push(stmt_line(format!(
                            "let mut {opt} = Some(core::mem::replace({address}, {def_val}));"
                        )));
                        optional_places.push((address, opt.clone()));
                        format!("&mut {opt}")
                    } else {
                        place
                    }
                }
                _ if needs_opt_coerce || needs_tier_coerce => self.stored(param_ty, &code),
                _ => code.value(),
            };
            call_args.push(value);
        }
        if let Some(ctx) = self.ctx_argument(key) {
            call_args.push(ctx);
        }
        let call = format!("{}({})", self.call_fn_target(key), call_args.join(", "));
        if taken.is_empty() && optional_places.is_empty() {
            return self.result(call, ty, pre);
        }
        // { let результат = вызов(…); поле = изъятое; результат }
        let returns_value = ty != Type::Unit;
        let mut block = String::from("{\n");
        let inner = INDENT.repeat(self.indent + 1);
        if returns_value {
            let _ = writeln!(block, "{inner}let result = {call};");
        } else {
            let _ = writeln!(block, "{inner}{call};");
        }
        for (address, opt) in &optional_places {
            let _ = writeln!(
                block,
                "{inner}if let Some(__v) = {opt} {{ *{address} = __v; }}"
            );
        }
        for (field, copy) in &taken {
            let _ = writeln!(block, "{inner}{field} = {copy};");
        }
        if returns_value {
            let _ = writeln!(block, "{inner}result");
        }
        let _ = write!(block, "{}}}", INDENT.repeat(self.indent));
        self.result(block, ty, pre)
    }

    /// Общее поле, на которое ссылается `place`, изымается из структуры во временную переменную
    /// (если ещё не изъято); возвращает строку подготовки и `place` с заменённым полем.
    fn take_common(
        &mut self,
        place: &str,
        prefix: &str,
        taken: &mut Vec<(String, String)>,
    ) -> (Vec<Line>, String) {
        let Some(at) = place.find(prefix) else {
            return (Vec::new(), place.to_string());
        };
        let rest = &place[at + prefix.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let field = format!("{}{}", prefix, &rest[..end]);
        let mut lines = Vec::new();
        let copy = match taken.iter().find(|(f, _)| *f == field) {
            Some((_, copy)) => copy.clone(),
            None => {
                let copy = self.fresh();
                let key = &rest[..end];
                let field_ty = self.var_type(&Scope::Common, key).clone();
                let def_val = self.default_value(&field_ty);
                lines.push(stmt_line(format!(
                    "let mut {copy} = core::mem::replace(&mut {field}, {def_val});"
                )));
                taken.push((field, copy.clone()));
                copy
            }
        };
        (lines, format!("{}{}{}", &place[..at], copy, &rest[end..]))
    }

    /// Вызов функции-значения: стрелочной функции или переменной, в которой она сохранена.
    fn call_value(&mut self, expr: &Expr, func: &Expr, args: &[Arg]) -> Code {
        let ty = self.ty(expr);
        let func_ty = self.ty(func);
        if func_ty == Type::Never {
            let mut raw = Vec::with_capacity(args.len() + 1);
            raw.push(self.expr(func));
            for arg in args {
                raw.push(self.expr(&arg.value));
            }
            let (pre, codes) = self.materialize(raw);
            return self.never_code_from(pre, &codes, ty);
        }
        let Type::Func { tier, params, .. } = func_ty else {
            unreachable!("тип функции-значения выведен")
        };
        let direct_lambda = matches!(func.kind, ExprKind::Lambda { .. })
            && !self.analysis.stored_lambdas.contains(&func.id);
        let arg_hints: Vec<Type> = if self.analysis.tuple_lambdas.contains(&func.id) {
            vec![Type::Tuple(params.clone())]
        } else {
            params.clone()
        };
        if direct_lambda {
            let needs_mut_ctx = self.expr_calls_ctx_mut(func);
            let mut raw = Vec::with_capacity(args.len());
            for (arg, param) in args.iter().zip(&arg_hints) {
                let c = self.expr_as(&arg.value, Some(param));
                let c = if !matches!(c.val, Val::Place(_))
                    || is_copy(&c.ty)
                    || (needs_mut_ctx && self.touches_common_place(&c))
                    || self.lambda_mutates_var(func, &arg.value)
                {
                    self.snapshot(c)
                } else {
                    c
                };
                raw.push(c);
            }
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let func_code = self.expr(func);
            let call_args: Vec<String> = codes
                .iter()
                .zip(&arg_hints)
                .map(|(code, param_ty)| {
                    if (matches!(param_ty, Type::Opt(_))
                        && (code.ty == Type::Null || !is_optional(&code.ty)))
                        || Self::needs_func_tier_coerce(param_ty, &code.ty)
                    {
                        format!("&({})", self.stored(param_ty, code))
                    } else {
                        code.refer()
                    }
                })
                .collect();
            let text = format!("({})({})", func_code.place(), call_args.join(", "));
            return self.result(text, ty, pre);
        }
        let mut raw = Vec::with_capacity(args.len() + 1);
        let func_code = self.expr(func);
        let keep_func_place = matches!(func.kind, ExprKind::Name(_))
            || (matches!(func_code.val, Val::Place(_) | Val::Ref(_))
                && !matches!(tier, FuncTier::FnPtr | FuncTier::ExternC)
                && !self.inline_args_mutate_var(args, func));
        raw.push(func_code);
        for (arg, param) in args.iter().zip(&arg_hints) {
            raw.push(self.expr_as(&arg.value, Some(param)));
        }
        let mut keep_place = vec![false; raw.len()];
        keep_place[0] = keep_func_place;
        let (pre, mut codes) = self.materialize_except(raw, &keep_place);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let func_code = codes.remove(0);
        // параметры стрелочной функции — всегда по ссылке
        let call_args: Vec<String> = codes
            .iter()
            .zip(&arg_hints)
            .map(|(code, param_ty)| {
                if (matches!(param_ty, Type::Opt(_))
                    && (code.ty == Type::Null || !is_optional(&code.ty)))
                    || Self::needs_func_tier_coerce(param_ty, &code.ty)
                {
                    format!("&({})", self.stored(param_ty, code))
                } else {
                    code.refer()
                }
            })
            .collect();
        let text = if matches!(tier, FuncTier::FnPtr | FuncTier::ExternC) {
            let pass: Vec<String> = if tier == FuncTier::ExternC {
                codes.iter().map(Code::value).collect()
            } else {
                call_args
            };
            format!("({})({})", func_code.place(), pass.join(", "))
        } else {
            format!("({}).call({})", func_code.place(), call_args.join(", "))
        };
        self.result(text, ty, pre)
    }

    // ---------------------------------------------------------------- диапазоны, !, ??, match

    fn range_expr(&mut self, expr: &Expr, start: &Expr, stop: &Expr, inclusive: bool) -> Code {
        let ty = self.ty(expr);
        let s = self.expr(start);
        let e = self.expr(stop);
        let (pre, [s, e]) = self.materialize_pair(s, e);
        if s.ty == Type::Never || e.ty == Type::Never {
            return self.never_code_from(pre, &[s, e], ty);
        }
        let deferred_effect = s.deferred_effect || e.deferred_effect;
        let line = expr.line;
        if s.ty == Type::Char {
            return Code {
                pre,
                val: Val::Owned(self.call_rt_policy(
                    "char_range_vec_at",
                    &format!("{}, {}, {inclusive}, {line}", s.value(), e.value()),
                )),
                ty,
                deferred_effect,
            };
        }
        Code {
            pre,
            val: Val::Owned(self.call_rt_policy(
                "range_vec_at",
                &format!("{}, {}, {inclusive}, {line}", s.value(), e.value()),
            )),
            ty,
            deferred_effect,
        }
    }

    fn unwrap_expr(&mut self, expr: &Expr, inner: &Expr) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        let opt_hint = Type::Opt(Box::new(ty.clone()));
        let inner_code = self.expr_as(inner, Some(&opt_hint));
        let pre = inner_code.pre.clone();
        if inner_code.ty == Type::Never {
            return self.never_code_from(pre, &[inner_code], ty);
        }
        let opt_val = if inner_code.ty == Type::Null {
            self.stored(&opt_hint, &inner_code)
        } else {
            inner_code.value()
        };
        let text = self.unwrap_opt_call(&opt_val, line);
        self.result(text, ty, pre)
    }

    fn coalesce_expr(&mut self, expr: &Expr, lhs: &Expr, rhs: &Expr, hint: Option<&Type>) -> Code {
        let ty = self.ty(expr);
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else {
            ty.clone()
        };
        let level = self.indent;
        let lhs_hint = match &effective_ty {
            Type::Opt(_) => Some(effective_ty.clone()),
            Type::Null => None,
            other => Some(Type::Opt(Box::new(other.clone()))),
        };
        let left = self.expr_as(lhs, lhs_hint.as_ref());
        if left.ty == Type::Never {
            let pre = left.pre.clone();
            return self.never_code_from(pre, &[left], effective_ty);
        }
        let left_is_null = left.ty == Type::Null;
        let right = self.expr_as(rhs, Some(&effective_ty));
        let deferred_effect = left.deferred_effect || right.has_effect();
        let none_arm = self.braced_as(&right, &effective_ty, level);
        let text = if left_is_null {
            format!(
                "match {} {{ Some(_) => unreachable!(), None => {none_arm} }}",
                left.refer()
            )
        } else {
            let v = self.fresh();
            let some_arm = if is_optional(&effective_ty) {
                format!("Some({v})")
            } else {
                v.clone()
            };
            format!(
                "match {} {{ Some({v}) => {some_arm}, None => {none_arm} }}",
                left.value()
            )
        };
        Code {
            pre: left.pre,
            val: Val::Owned(text),
            ty: effective_ty,
            deferred_effect,
        }
    }

    fn subject_type(&self, subject: &Expr) -> Type {
        let ty = self.ty(subject);
        match &ty {
            Type::Opt(inner) if is_scalar_literal_expr(subject) => (**inner).clone(),
            _ => ty,
        }
    }

    fn subject_value(code: &Code) -> String {
        if code.ty == Type::Null {
            match &code.val {
                Val::Place(s) => format!("({s}).clone()"),
                Val::Ref(s) => format!("(*({s})).clone()"),
                Val::Owned(s) => s.clone(),
            }
        } else {
            code.value()
        }
    }

    fn match_target(&mut self, subject: &Expr, has_guards: bool) -> (Vec<Line>, String) {
        let code = self.expr(subject);
        // Когда у ветвей нет условий, только выбранное тело может изменить имя.
        // К этому моменту все его образцы и локальные привязки уже вычислены.
        if !has_guards
            && matches!(subject.kind, ExprKind::Name(_))
            && !is_copy(&code.ty)
            && !matches!(code.val, Val::Owned(_))
        {
            let target = code.refer();
            return (code.pre, target);
        }
        let temp = self.fresh();
        let value = Self::subject_value(&code);
        let mut pre = code.pre;
        pre.push(stmt_line(format!("let {temp} = {value};")));
        (pre, format!("&{temp}"))
    }

    fn match_stmt(&mut self, stmt: &Stmt, subject: &Expr, arms: &[MatchStmtArm]) -> bool {
        let subj_ty = self.subject_type(subject);
        let (pre, target_ref) =
            self.match_target(subject, arms.iter().any(|arm| arm.guard.is_some()));
        for Line(level, text) in pre {
            self.line_at(self.indent + level, &text);
        }
        if subj_ty == Type::Never {
            return true;
        }
        let matched = self.fresh();
        self.line(&format!("let mut {matched} = false;"));
        let mut all_exit = true;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let arm_vars = self
                .analysis
                .match_stmt_vars
                .get(&(stmt.id, arm_idx))
                .cloned()
                .unwrap_or_default();
            let mut arm_diverges = false;
            let matched_ref = &matched;
            self.line(&format!("if !{matched} {{"));
            self.indent += 1;
            self.emit_match_pat(
                &arm.pat,
                &target_ref,
                &subj_ty,
                &arm_vars,
                Box::new(|this| {
                    if let Some(guard) = &arm.guard {
                        let cond = this.truth(guard);
                        this.emit(&cond);
                        this.line(&format!("if {} {{", cond.place()));
                        this.indent += 1;
                        this.line(&format!("{matched_ref} = true;"));
                        arm_diverges = this.stmts(&arm.body);
                        this.indent -= 1;
                        this.line("}");
                    } else {
                        this.line(&format!("{matched_ref} = true;"));
                        arm_diverges = this.stmts(&arm.body);
                    }
                }),
            );
            self.indent -= 1;
            self.line("}");
            all_exit &= arm_diverges;
        }
        if !(self.opts.forbid_implicit_panics
            && self.match_stmt_is_exhaustive(stmt, &subj_ty, arms))
        {
            let mf = self.match_failed_call(stmt.line);
            self.line(&format!("if !{matched} {{ {mf}; }}"));
        }
        all_exit
    }

    fn match_expr(
        &mut self,
        expr: &Expr,
        subject: &Expr,
        arms: &[MatchExprArm],
        hint: Option<&Type>,
    ) -> Code {
        let ty = self.ty(expr);
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else {
            ty.clone()
        };
        let subj_ty = self.subject_type(subject);
        let (mut pre, target_ref) =
            self.match_target(subject, arms.iter().any(|arm| arm.guard.is_some()));
        if subj_ty == Type::Never {
            return self.never_code(pre, effective_ty);
        }
        self.temp += 1;
        let label = format!("'__m{}", self.temp);
        let arm_hint = Some(&effective_ty);

        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 1;
        let exhaustive_last_catchall = self.opts.forbid_implicit_panics
            && !arms.is_empty()
            && arms.last().is_some_and(|arm| {
                if arm.guard.is_some() {
                    return false;
                }
                let arm_vars = self
                    .analysis
                    .match_expr_vars
                    .get(&(expr.id, arms.len() - 1))
                    .cloned()
                    .unwrap_or_default();
                is_catchall_pat(&arm.pat, &subj_ty, &arm_vars)
            });
        let exhaustive_two_arm = self.opts.forbid_implicit_panics
            && self.emit_exhaustive_two_arm_match_expr(
                expr,
                &target_ref,
                &subj_ty,
                arms,
                &label,
                &effective_ty,
            );
        if !exhaustive_two_arm {
            for (arm_idx, arm) in arms.iter().enumerate() {
                let arm_vars = self
                    .analysis
                    .match_expr_vars
                    .get(&(expr.id, arm_idx))
                    .cloned()
                    .unwrap_or_default();
                let label_ref = &label;
                let ty_ref = &effective_ty;
                self.emit_match_pat(
                    &arm.pat,
                    &target_ref,
                    &subj_ty,
                    &arm_vars,
                    Box::new(move |this| {
                        let emit_body = |this: &mut Self| {
                            let body_code = this.expr_as(&arm.body, arm_hint);
                            this.emit(&body_code);
                            if *ty_ref == Type::Unit {
                                if body_code.ty != Type::Unit {
                                    this.line(&format!("let _ = {};", body_code.value()));
                                }
                                this.line(&format!("break {label_ref};"));
                            } else {
                                let val = this.stored(ty_ref, &body_code);
                                this.line(&format!("break {label_ref} ({val});"));
                            }
                        };
                        if let Some(guard) = &arm.guard {
                            let cond = this.truth(guard);
                            this.emit(&cond);
                            this.line(&format!("if {} {{", cond.place()));
                            this.indent += 1;
                            emit_body(this);
                            this.indent -= 1;
                            this.line("}");
                        } else {
                            emit_body(this);
                        }
                    }),
                );
            }
            if !exhaustive_last_catchall {
                let mf = self.match_failed_call(expr.line);
                self.line(&format!("{mf};"));
            }
        }
        self.indent = saved_indent;
        let body_buf = std::mem::replace(&mut self.out, saved_out);
        let body_lines = lines_from_buffer(&body_buf);

        if effective_ty == Type::Unit {
            pre.push(stmt_line(format!("{label}: {{")));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            Code::unit(pre)
        } else {
            let res = self.fresh();
            pre.push(stmt_line(format!("let mut {res} = {label}: {{")));
            pre.extend(body_lines);
            pre.push(stmt_line("};"));
            Code {
                pre,
                val: Val::Owned(res),
                ty: effective_ty,
                deferred_effect: false,
            }
        }
    }

    fn do_block(
        &mut self,
        expr: &Expr,
        stmts: &[Stmt],
        result: Option<&Expr>,
        hint: Option<&Type>,
    ) -> Code {
        self.prefixed_brace_block("", expr, stmts, result, hint)
    }

    fn prefixed_brace_block(
        &mut self,
        prefix: &str,
        expr: &Expr,
        stmts: &[Stmt],
        result: Option<&Expr>,
        hint: Option<&Type>,
    ) -> Code {
        let ty = self.ty(expr);
        let is_async_block = prefix.starts_with("async");
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else if is_async_block {
            match &ty {
                Type::Future(inner) => (**inner).clone(),
                other => other.clone(),
            }
        } else {
            ty.clone()
        };
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        let saved_rs_line = self.rs_line;
        self.in_temp_buf += 1;
        self.indent = 1;
        let diverged = self.stmts(stmts);
        let mut tail_never = false;
        if !diverged && let Some(res_expr) = result {
            let res_code = self.expr_as(res_expr, Some(&effective_ty));
            self.emit(&res_code);
            if res_code.ty == Type::Never {
                if !matches!(&res_code.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", res_code.value()));
                }
                tail_never = true;
            } else if effective_ty == Type::Unit {
                if res_code.ty != Type::Unit {
                    self.line(&format!("let _ = {};", res_code.value()));
                }
            } else {
                let val = self.stored(&effective_ty, &res_code);
                self.line(&val);
            }
        }
        self.indent = saved_indent;
        self.rs_line = saved_rs_line;
        self.in_temp_buf -= 1;
        let body_buf = std::mem::replace(&mut self.out, saved_out);
        let body_lines = lines_from_buffer(&body_buf);

        let open = if prefix.is_empty() {
            "{".to_string()
        } else {
            format!("{prefix} {{")
        };
        let mut pre = Vec::new();
        if is_async_block {
            let res = self.fresh();
            pre.push(stmt_line(format!("let {res} = {open}")));
            pre.extend(body_lines);
            pre.push(stmt_line("};"));
            return Code {
                pre,
                val: Val::Owned(res),
                ty,
                deferred_effect: false,
            };
        }
        if diverged || tail_never || effective_ty == Type::Never {
            pre.push(stmt_line(&open));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            self.never_code(pre, effective_ty)
        } else if effective_ty == Type::Unit || result.is_none() {
            pre.push(stmt_line(&open));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            Code::unit(pre)
        } else {
            let res = self.fresh();
            pre.push(stmt_line(format!("let mut {res} = {open}")));
            pre.extend(body_lines);
            pre.push(stmt_line("};"));
            Code {
                pre,
                val: Val::Owned(res),
                ty: effective_ty,
                deferred_effect: false,
            }
        }
    }

    /// Логический предикат для образца без связываний имён (литералы, диапазоны, `|`, кортежи/списки/шаблоны без имён).
    fn match_pat_pred(&mut self, pat: &MatchPat, target_expr: &str, target_ty: &Type) -> String {
        match target_ty {
            Type::Opt(inner) => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => format!("({target_expr}).is_none()"),
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                _ => {
                    let v = self.fresh();
                    let sub = self.match_pat_pred(pat, &v, inner);
                    format!(
                        "(if let Some({v}) = ({target_expr}).as_ref() {{ {sub} }} else {{ false }})"
                    )
                }
            },
            Type::Null => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => format!("({target_expr}).is_none()"),
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                _ => "false".to_string(),
            },
            _ => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => "false".to_string(),
                MatchPat::Int(k) => {
                    if *target_ty == Type::Float || *target_ty == Type::F32 {
                        format!(
                            "(*({target_expr}) == {})",
                            format_int_literal(*k < 0, u128::from(k.unsigned_abs()), target_ty)
                        )
                    } else {
                        let sfx = rust_int_suffix(target_ty).unwrap_or("i64");
                        format!("(*({target_expr}) == {k}{sfx})")
                    }
                }
                MatchPat::Float(f) => {
                    format!(
                        "(*({target_expr}) == {})",
                        format_float_literal(*f, target_ty)
                    )
                }
                MatchPat::Bool(b) => format!("(*({target_expr}) == {b})"),
                MatchPat::Str(s) => {
                    if *target_ty == Type::Char {
                        let ch = s.chars().next().expect("в символе один знак");
                        format!("(*({target_expr}) == {ch:?})")
                    } else if *target_ty == Type::StrSlice {
                        format!("(*({target_expr}) == {s:?})")
                    } else {
                        format!("(({target_expr}).as_str() == {s:?})")
                    }
                }
                MatchPat::Range { lo, hi, inclusive } => {
                    if self.is_standalone_core() || *target_ty != Type::Int {
                        let sfx = rust_int_suffix(target_ty).unwrap_or("i64");
                        if *inclusive {
                            format!("({lo}{sfx}..={hi}{sfx}).contains({target_expr})")
                        } else {
                            format!("({lo}{sfx}..{hi}{sfx}).contains({target_expr})")
                        }
                    } else {
                        format!(
                            "aoclang::rt::in_range(*({target_expr}), {lo}i64, {hi}i64, {inclusive})"
                        )
                    }
                }
                MatchPat::Tuple(ps) => {
                    let Type::Tuple(elem_tys) = target_ty else {
                        unreachable!("образец кортежа для кортежа")
                    };
                    if ps.is_empty() {
                        "true".to_string()
                    } else {
                        let parts: Vec<String> = ps
                            .iter()
                            .zip(elem_tys)
                            .enumerate()
                            .map(|(j, (p, ety))| {
                                self.match_pat_pred(p, &format!("&({target_expr}).{j}"), ety)
                            })
                            .collect();
                        format!("({})", parts.join(" && "))
                    }
                }
                MatchPat::List { prefix, rest } => {
                    let Type::List(elem_ty) = target_ty else {
                        unreachable!("образец списка для списка")
                    };
                    let mut checks = Vec::with_capacity(prefix.len() + 1);
                    if rest.is_none() {
                        checks.push(format!("({target_expr}).len() == {}", prefix.len()));
                    } else if !prefix.is_empty() {
                        checks.push(format!("({target_expr}).len() >= {}", prefix.len()));
                    }
                    for (j, p) in prefix.iter().enumerate() {
                        checks.push(self.match_pat_pred(
                            p,
                            &format!("&({target_expr})[{j}]"),
                            elem_ty,
                        ));
                    }
                    if checks.is_empty() {
                        "true".to_string()
                    } else {
                        format!("({})", checks.join(" && "))
                    }
                }
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                MatchPat::Parse { parts, inner, .. } => {
                    let matched = data::template_call(parts, target_expr, false);
                    match inner {
                        None => format!("{matched}.is_some()"),
                        Some(inner_pat) => {
                            let cap_ty = data::template_capture_type(parts)
                                .expect("шаблон с внутренним образцом имеет захваты");
                            let pv = self.fresh();
                            let sub = self.match_pat_pred(inner_pat, &format!("&{pv}"), &cap_ty);
                            format!("(if let Some({pv}) = {matched} {{ {sub} }} else {{ false }})")
                        }
                    }
                }
                MatchPat::Name(n) => {
                    if let Type::Enum { id, .. } = target_ty {
                        let path = self.nominal_rust_path(*id);
                        format!("matches!(*({target_expr}), {path}::{})", rust_item_ident(n))
                    } else {
                        unreachable!("имя в предикате образца без связываний")
                    }
                }
                MatchPat::Variant { path, args } => {
                    if path.len() == 1 && matches!(path[0].as_str(), "Ok" | "Err") {
                        let Type::Result(ok_t, err_t) = target_ty else {
                            return "false".to_string();
                        };
                        let pv = self.fresh();
                        let inner_ty = if path[0] == "Ok" { ok_t } else { err_t };
                        let sub = self.match_pat_pred(&args[0], &pv, inner_ty);
                        format!(
                            "(if let {}(ref {pv}) = *({target_expr}) {{ {sub} }} else {{ false }})",
                            path[0]
                        )
                    } else if let Type::Enum { id, args: eargs } = target_ty {
                        let vname = path.last().map(String::as_str).unwrap_or("");
                        let epath = self.nominal_rust_path(*id);
                        let vident = rust_item_ident(vname);
                        let v_tys = self
                            .analysis
                            .enum_defs
                            .get(id)
                            .and_then(|ed| {
                                let gmap: HashMap<String, Type> = ed
                                    .generics
                                    .iter()
                                    .zip(eargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                ed.variants.iter().find(|(vn, _)| vn == vname).and_then(
                                    |(_, vk)| match vk {
                                        EnumVariantInfo::Tuple(ts) => Some(
                                            ts.iter()
                                                .map(|t| subst_generic_type(t, &gmap))
                                                .collect::<Vec<_>>(),
                                        ),
                                        EnumVariantInfo::Unit => Some(Vec::new()),
                                        EnumVariantInfo::Struct(_) => None,
                                    },
                                )
                            })
                            .unwrap_or_default();
                        if args.is_empty() {
                            format!("matches!(*({target_expr}), {epath}::{vident})")
                        } else {
                            let pvs: Vec<String> = (0..args.len()).map(|_| self.fresh()).collect();
                            let bind_pats: Vec<String> =
                                pvs.iter().map(|v| format!("ref {v}")).collect();
                            let subs: Vec<String> = args
                                .iter()
                                .zip(&pvs)
                                .zip(&v_tys)
                                .map(|((p, pv), ft)| self.match_pat_pred(p, pv, ft))
                                .collect();
                            format!(
                                "(if let {epath}::{vident}({}) = *({target_expr}) {{ {} }} else {{ false }})",
                                bind_pats.join(", "),
                                subs.join(" && ")
                            )
                        }
                    } else {
                        "false".to_string()
                    }
                }
                MatchPat::Struct { path, fields } => match target_ty {
                    Type::Struct { id, args: sargs } => {
                        let ftypes: HashMap<String, Type> = self
                            .analysis
                            .struct_defs
                            .get(id)
                            .map(|sd| {
                                let gmap: HashMap<String, Type> = sd
                                    .generics
                                    .iter()
                                    .zip(sargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                sd.fields
                                    .iter()
                                    .map(|(n, _, t)| (n.clone(), subst_generic_type(t, &gmap)))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let packed = self.is_packed_non_union_struct(*id);
                        let checks: Vec<String> = fields
                            .iter()
                            .filter_map(|(fname, fpat)| {
                                ftypes.get(fname).map(|ft| {
                                    let field_ref = if packed {
                                        format!(
                                            "&({{ ({target_expr}).{} }})",
                                            rust_item_ident(fname)
                                        )
                                    } else {
                                        format!("&({target_expr}).{}", rust_item_ident(fname))
                                    };
                                    self.match_pat_pred(fpat, &field_ref, ft)
                                })
                            })
                            .collect();
                        if checks.is_empty() {
                            "true".to_string()
                        } else {
                            format!("({})", checks.join(" && "))
                        }
                    }
                    Type::Enum { id, args: eargs } => {
                        let vname = path.last().map(String::as_str).unwrap_or("");
                        let epath = self.nominal_rust_path(*id);
                        let vident = rust_item_ident(vname);
                        let ftypes: HashMap<String, Type> = self
                            .analysis
                            .enum_defs
                            .get(id)
                            .and_then(|ed| {
                                let gmap: HashMap<String, Type> = ed
                                    .generics
                                    .iter()
                                    .zip(eargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                ed.variants.iter().find(|(vn, _)| vn == vname).and_then(
                                    |(_, vk)| match vk {
                                        EnumVariantInfo::Struct(fs) => Some(
                                            fs.iter()
                                                .map(|(n, _, t)| {
                                                    (n.clone(), subst_generic_type(t, &gmap))
                                                })
                                                .collect(),
                                        ),
                                        _ => None,
                                    },
                                )
                            })
                            .unwrap_or_default();
                        let pvs: Vec<String> = (0..fields.len()).map(|_| self.fresh()).collect();
                        let bind_fields: Vec<String> = fields
                            .iter()
                            .zip(&pvs)
                            .map(|((fnm, _), pv)| format!("{}: ref {pv}", rust_item_ident(fnm)))
                            .collect();
                        let subs: Vec<String> = fields
                            .iter()
                            .zip(&pvs)
                            .filter_map(|((fnm, fp), pv)| {
                                ftypes.get(fnm).map(|ft| self.match_pat_pred(fp, pv, ft))
                            })
                            .collect();
                        let cond = if subs.is_empty() {
                            "true".to_string()
                        } else {
                            subs.join(" && ")
                        };
                        format!(
                            "(if let {epath}::{vident} {{ {}, .. }} = *({target_expr}) {{ {cond} }} else {{ false }})",
                            bind_fields.join(", ")
                        )
                    }
                    _ => "false".to_string(),
                },
            },
        }
    }

    /// Рекурсивная генерация сопоставления образца `pat` с выражением `target_expr: &TargetTy`.
    fn emit_match_pat<'p>(
        &mut self,
        pat: &'p MatchPat,
        target_expr: &str,
        target_ty: &Type,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        match target_ty {
            Type::Opt(inner) => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Null => {
                    self.line(&format!("if ({target_expr}).is_none() {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                _ => {
                    let inner_var = self.fresh();
                    self.line(&format!(
                        "if let Some({inner_var}) = ({target_expr}).as_ref() {{"
                    ));
                    self.indent += 1;
                    self.emit_match_pat(pat, &inner_var, inner, arm_vars, on_match);
                    self.indent -= 1;
                    self.line("}");
                }
            },
            Type::Null => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Null => {
                    self.line(&format!("if ({target_expr}).is_none() {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                _ => {
                    self.line("if false {");
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
            },
            _ => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Name(n) => {
                    if let Type::Enum { id, .. } = target_ty
                        && !arm_vars.contains_key(n)
                    {
                        let epath = self.nominal_rust_path(*id);
                        self.line(&format!(
                            "if matches!(*({target_expr}), {epath}::{}) {{",
                            rust_item_ident(n)
                        ));
                        self.indent += 1;
                        on_match(self);
                        self.indent -= 1;
                        self.line("}");
                    } else {
                        let internal = &arm_vars[n];
                        let val = if self.is_copy_val(target_ty) {
                            format!("(*({target_expr}))")
                        } else {
                            format!("(*({target_expr})).clone()")
                        };
                        let val = self.wrap_optional(internal, target_ty, val);
                        self.line(&format!("{} = {val};", rust_ident(internal)));
                        on_match(self);
                    }
                }
                MatchPat::Null
                | MatchPat::Int(_)
                | MatchPat::Float(_)
                | MatchPat::Bool(_)
                | MatchPat::Str(_)
                | MatchPat::Range { .. }
                | MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Tuple(ps) => {
                    let Type::Tuple(elem_tys) = target_ty else {
                        unreachable!("образец кортежа для кортежа")
                    };
                    self.emit_match_tuple_elems(ps, elem_tys, target_expr, 0, arm_vars, on_match);
                }
                MatchPat::List { prefix, rest } => {
                    let Type::List(elem_ty) = target_ty else {
                        unreachable!("образец списка для списка")
                    };
                    if rest.is_none() {
                        self.line(&format!("if ({target_expr}).len() == {} {{", prefix.len()));
                        self.indent += 1;
                        self.emit_match_list_elems(
                            prefix,
                            None,
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                        self.indent -= 1;
                        self.line("}");
                    } else if !prefix.is_empty() {
                        self.line(&format!("if ({target_expr}).len() >= {} {{", prefix.len()));
                        self.indent += 1;
                        self.emit_match_list_elems(
                            prefix,
                            rest.as_deref(),
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                        self.indent -= 1;
                        self.line("}");
                    } else {
                        self.emit_match_list_elems(
                            prefix,
                            rest.as_deref(),
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                    }
                }
                MatchPat::Parse { parts, inner, .. } => {
                    let matched = data::template_call(parts, target_expr, false);
                    match inner {
                        None => {
                            self.line(&format!("if {matched}.is_some() {{"));
                            self.indent += 1;
                            on_match(self);
                            self.indent -= 1;
                            self.line("}");
                        }
                        Some(inner_pat) => {
                            let cap_ty = data::template_capture_type(parts)
                                .expect("шаблон с внутренним образцом имеет захваты");
                            let pv = self.fresh();
                            self.line(&format!("if let Some({pv}) = {matched} {{"));
                            self.indent += 1;
                            self.emit_match_pat(
                                inner_pat,
                                &format!("&{pv}"),
                                &cap_ty,
                                arm_vars,
                                on_match,
                            );
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
                MatchPat::Variant { path, args } => {
                    if path.len() == 1 && matches!(path[0].as_str(), "Ok" | "Err") {
                        let Type::Result(ok_t, err_t) = target_ty else {
                            return;
                        };
                        let pv = self.fresh();
                        let inner_ty = if path[0] == "Ok" { ok_t } else { err_t };
                        self.line(&format!(
                            "if let {}(ref {pv}) = *({target_expr}) {{",
                            path[0]
                        ));
                        self.indent += 1;
                        self.emit_match_pat(&args[0], &pv, inner_ty, arm_vars, on_match);
                        self.indent -= 1;
                        self.line("}");
                    } else if let Type::Enum { id, args: eargs } = target_ty {
                        let vname = path.last().map(String::as_str).unwrap_or("");
                        let epath = self.nominal_rust_path(*id);
                        let vident = rust_item_ident(vname);
                        let v_tys = self
                            .analysis
                            .enum_defs
                            .get(id)
                            .and_then(|ed| {
                                let gmap: HashMap<String, Type> = ed
                                    .generics
                                    .iter()
                                    .zip(eargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                ed.variants.iter().find(|(vn, _)| vn == vname).and_then(
                                    |(_, vk)| match vk {
                                        EnumVariantInfo::Tuple(ts) => Some(
                                            ts.iter()
                                                .map(|t| subst_generic_type(t, &gmap))
                                                .collect::<Vec<_>>(),
                                        ),
                                        _ => None,
                                    },
                                )
                            })
                            .unwrap_or_default();
                        if args.is_empty() {
                            self.line(&format!(
                                "if matches!(*({target_expr}), {epath}::{vident}) {{"
                            ));
                            self.indent += 1;
                            on_match(self);
                            self.indent -= 1;
                            self.line("}");
                        } else {
                            let pvs: Vec<String> = (0..args.len()).map(|_| self.fresh()).collect();
                            let bind_pats: Vec<String> =
                                pvs.iter().map(|v| format!("ref {v}")).collect();
                            self.line(&format!(
                                "if let {epath}::{vident}({}) = *({target_expr}) {{",
                                bind_pats.join(", ")
                            ));
                            self.indent += 1;
                            let items: Vec<(String, Type)> = pvs.into_iter().zip(v_tys).collect();
                            self.emit_match_slice_pats(args, items, 0, arm_vars, on_match);
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
                MatchPat::Struct { path, fields } => match target_ty {
                    Type::Struct { id, args: sargs } => {
                        let ftypes: HashMap<String, Type> = self
                            .analysis
                            .struct_defs
                            .get(id)
                            .map(|sd| {
                                let gmap: HashMap<String, Type> = sd
                                    .generics
                                    .iter()
                                    .zip(sargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                sd.fields
                                    .iter()
                                    .map(|(n, _, t)| (n.clone(), subst_generic_type(t, &gmap)))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let packed = self.is_packed_non_union_struct(*id);
                        let pats: Vec<&'p MatchPat> = fields.iter().map(|(_, p)| p).collect();
                        let items: Vec<(String, Type)> = fields
                            .iter()
                            .map(|(fnm, _)| {
                                let field_ref = if packed {
                                    let tmp = self.fresh();
                                    self.line(&format!(
                                        "let {tmp} = ({target_expr}).{};",
                                        rust_item_ident(fnm)
                                    ));
                                    format!("&{tmp}")
                                } else {
                                    format!("&({target_expr}).{}", rust_item_ident(fnm))
                                };
                                (field_ref, ftypes.get(fnm).cloned().unwrap_or(Type::Error))
                            })
                            .collect();
                        self.emit_match_ref_pats(pats, items, 0, arm_vars, on_match);
                    }
                    Type::Enum { id, args: eargs } => {
                        let vname = path.last().map(String::as_str).unwrap_or("");
                        let epath = self.nominal_rust_path(*id);
                        let vident = rust_item_ident(vname);
                        let ftypes: HashMap<String, Type> = self
                            .analysis
                            .enum_defs
                            .get(id)
                            .and_then(|ed| {
                                let gmap: HashMap<String, Type> = ed
                                    .generics
                                    .iter()
                                    .zip(eargs)
                                    .map(|(g, a)| (g.name.clone(), a.clone()))
                                    .collect();
                                ed.variants.iter().find(|(vn, _)| vn == vname).and_then(
                                    |(_, vk)| match vk {
                                        EnumVariantInfo::Struct(fs) => Some(
                                            fs.iter()
                                                .map(|(n, _, t)| {
                                                    (n.clone(), subst_generic_type(t, &gmap))
                                                })
                                                .collect(),
                                        ),
                                        _ => None,
                                    },
                                )
                            })
                            .unwrap_or_default();
                        let pvs: Vec<String> = (0..fields.len()).map(|_| self.fresh()).collect();
                        let bind_fields: Vec<String> = fields
                            .iter()
                            .zip(&pvs)
                            .map(|((fnm, _), pv)| format!("{}: ref {pv}", rust_item_ident(fnm)))
                            .collect();
                        self.line(&format!(
                            "if let {epath}::{vident} {{ {}, .. }} = *({target_expr}) {{",
                            bind_fields.join(", ")
                        ));
                        self.indent += 1;
                        let pats: Vec<&'p MatchPat> = fields.iter().map(|(_, p)| p).collect();
                        let items: Vec<(String, Type)> = fields
                            .iter()
                            .zip(pvs)
                            .map(|((fnm, _), pv)| {
                                (pv, ftypes.get(fnm).cloned().unwrap_or(Type::Error))
                            })
                            .collect();
                        self.emit_match_ref_pats(pats, items, 0, arm_vars, on_match);
                        self.indent -= 1;
                        self.line("}");
                    }
                    _ => {}
                },
            },
        }
    }

    fn emit_match_slice_pats<'p>(
        &mut self,
        pats: &'p [MatchPat],
        items: Vec<(String, Type)>,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx >= pats.len() {
            on_match(self);
            return;
        }
        let (target_expr, ty) = items[idx].clone();
        self.emit_match_pat(
            &pats[idx],
            &target_expr,
            &ty,
            arm_vars,
            Box::new(move |this| {
                this.emit_match_slice_pats(pats, items, idx + 1, arm_vars, on_match);
            }),
        );
    }

    fn emit_match_ref_pats<'p>(
        &mut self,
        pats: Vec<&'p MatchPat>,
        items: Vec<(String, Type)>,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx >= pats.len() {
            on_match(self);
            return;
        }
        let pat = pats[idx];
        let (target_expr, ty) = items[idx].clone();
        self.emit_match_pat(
            pat,
            &target_expr,
            &ty,
            arm_vars,
            Box::new(move |this| {
                this.emit_match_ref_pats(pats, items, idx + 1, arm_vars, on_match);
            }),
        );
    }

    fn emit_match_tuple_elems<'p>(
        &mut self,
        pats: &'p [MatchPat],
        tys: &'p [Type],
        target_expr: &str,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx == pats.len() {
            on_match(self);
            return;
        }
        let elem_expr = format!("&({target_expr}).{idx}");
        let target_owned = target_expr.to_string();
        self.emit_match_pat(
            &pats[idx],
            &elem_expr,
            &tys[idx],
            arm_vars,
            Box::new(move |this| {
                this.emit_match_tuple_elems(pats, tys, &target_owned, idx + 1, arm_vars, on_match);
            }),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_match_list_elems<'p>(
        &mut self,
        prefix: &'p [MatchPat],
        rest: Option<&'p MatchPat>,
        elem_ty: &'p Type,
        list_ty: &'p Type,
        target_expr: &str,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx == prefix.len() {
            match rest {
                None | Some(MatchPat::Wild) => on_match(self),
                Some(MatchPat::Name(n)) => {
                    let internal = &arm_vars[n];
                    let slice_val = format!("({target_expr})[{}..].to_vec()", prefix.len());
                    let val = self.wrap_optional(internal, list_ty, slice_val);
                    self.line(&format!("{} = {val};", rust_ident(internal)));
                    on_match(self);
                }
                Some(other_rest) => {
                    let rv = self.fresh();
                    self.line(&format!(
                        "let {rv} = ({target_expr})[{}..].to_vec();",
                        prefix.len()
                    ));
                    self.emit_match_pat(other_rest, &format!("&{rv}"), list_ty, arm_vars, on_match);
                }
            }
            return;
        }
        let elem_expr = format!("&({target_expr})[{idx}]");
        let target_owned = target_expr.to_string();
        self.emit_match_pat(
            &prefix[idx],
            &elem_expr,
            elem_ty,
            arm_vars,
            Box::new(move |this| {
                this.emit_match_list_elems(
                    prefix,
                    rest,
                    elem_ty,
                    list_ty,
                    &target_owned,
                    idx + 1,
                    arm_vars,
                    on_match,
                );
            }),
        );
    }
}

fn lines_from_buffer(buf: &str) -> Vec<Line> {
    buf.lines()
        .map(|l| {
            let mut rest = l;
            let mut level = 0;
            while let Some(stripped) = rest.strip_prefix(INDENT) {
                level += 1;
                rest = stripped;
            }
            Line(level, rest.to_string())
        })
        .collect()
}

impl<'a> Gen<'a> {
    #[allow(clippy::too_many_arguments)]
    fn binary_text(
        &self,
        op: BinOp,
        left: &Code,
        left_ty: &Type,
        right: &Code,
        right_ty: &Type,
        result: &Type,
        line: u32,
    ) -> String {
        if dataset::is_dataset(left_ty) || dataset::is_dataset(right_ty) {
            return dataset::dataset_text(self, op, left, left_ty, right, right_ty, result, line);
        }
        if matches!(left_ty, Type::Bits) || matches!(right_ty, Type::Bits) {
            let lr = left.refer();
            return match op {
                BinOp::Intersect => format!("({lr}).and({})", right.refer()),
                BinOp::Union => format!("({lr}).or({})", right.refer()),
                BinOp::SymDiff => format!("({lr}).xor({})", right.refer()),
                BinOp::Exclude => format!("({lr}).and_not({})", right.refer()),
                BinOp::Shl => format!(
                    "({lr}).shl({}, {line})",
                    Self::bits_shift_to_i64_expr(&right.value(), right_ty)
                ),
                BinOp::Shr => format!(
                    "({lr}).shr({}, {line})",
                    Self::bits_shift_to_i64_expr(&right.value(), right_ty)
                ),
                _ => unreachable!("операции над Bits: &, |, ^, --, <<, >>"),
            };
        }
        if matches!(left_ty, Type::AABox(_)) || matches!(right_ty, Type::AABox(_)) {
            return geom::aabox_binary_text(op, left, left_ty, right, right_ty, line);
        }
        if matches!(left_ty, Type::Tuple(_)) || matches!(right_ty, Type::Tuple(_)) {
            let res_items = match result {
                Type::Tuple(items) => items.as_slice(),
                _ => &[],
            };
            let elem_res = |idx: usize, fallback: &Type| -> Type {
                res_items
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| fallback.clone())
            };
            return match (op, left_ty, right_ty) {
                (BinOp::Add | BinOp::Sub, Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => {
                    let lv = left.value();
                    let rv = right.value();
                    let mut elems = Vec::with_capacity(a.len());
                    for i in 0..a.len() {
                        let lc = Code::owned(format!("__a.{i}"), a[i].clone());
                        let rc = Code::owned(format!("__b.{i}"), b[i].clone());
                        let rt = elem_res(i, &a[i]);
                        elems.push(self.numeric_text(op, &lc, &a[i], &rc, &b[i], &rt, line));
                    }
                    format!(
                        "{{ let __a = {lv}; let __b = {rv}; ({}) }}",
                        elems.join(", ")
                    )
                }
                (BinOp::Mul | BinOp::Div, Type::Tuple(a), t) if t.is_int() || t.is_float() => {
                    let pv = left.value();
                    let kv = right.value();
                    let mut elems = Vec::with_capacity(a.len());
                    for (i, aty) in a.iter().enumerate() {
                        let lc = Code::owned(format!("__p.{i}"), aty.clone());
                        let rc = Code::owned("__k".to_string(), t.clone());
                        let rt = elem_res(i, aty);
                        elems.push(self.numeric_text(op, &lc, aty, &rc, t, &rt, line));
                    }
                    format!(
                        "{{ let __p = {pv}; let __k = {kv}; ({}) }}",
                        elems.join(", ")
                    )
                }
                (BinOp::Mul, t, Type::Tuple(b)) if t.is_int() || t.is_float() => {
                    let kv = left.value();
                    let pv = right.value();
                    let mut elems = Vec::with_capacity(b.len());
                    for (i, bty) in b.iter().enumerate() {
                        let lc = Code::owned(format!("__p.{i}"), bty.clone());
                        let rc = Code::owned("__k".to_string(), t.clone());
                        let rt = elem_res(i, bty);
                        elems.push(self.numeric_text(op, &lc, bty, &rc, t, &rt, line));
                    }
                    format!(
                        "{{ let __k = {kv}; let __p = {pv}; ({}) }}",
                        elems.join(", ")
                    )
                }
                _ => unreachable!("кортежная арифметика"),
            };
        }
        let text = matches!(left_ty, Type::Str | Type::Char | Type::StrSlice)
            || matches!(right_ty, Type::Str | Type::Char | Type::StrSlice);
        if text {
            return match op {
                BinOp::Add | BinOp::Concat => {
                    let a = if *left_ty == Type::Char {
                        format!("{}.to_string()", left.value())
                    } else if *left_ty == Type::StrSlice {
                        format!("String::from({})", left.value())
                    } else {
                        left.value()
                    };
                    let b = if *right_ty == Type::Char {
                        format!("&({}.to_string())", right.value())
                    } else {
                        right.refer()
                    };
                    if self.is_standalone_core() {
                        format!("{{ let mut __s = {a}; __s.push_str({b}); __s }}")
                    } else {
                        format!("aoclang::rt::str_add({a}, {b})")
                    }
                }
                BinOp::Mul => {
                    let (text, text_ty, count, count_ty) =
                        if matches!(left_ty, Type::Str | Type::Char | Type::StrSlice) {
                            (left.value(), left_ty, right.value(), right_ty)
                        } else {
                            (right.value(), right_ty, left.value(), left_ty)
                        };
                    let repeated = if *text_ty == Type::Char {
                        format!("({text}).to_string()")
                    } else {
                        text
                    };
                    let count_i64 = match count_ty {
                        Type::Int => count,
                        Type::U64 | Type::U128 | Type::Usize => {
                            format!("i64::try_from({count}).unwrap_or(i64::MAX)")
                        }
                        Type::I128 => {
                            format!(
                                "({count}).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64"
                            )
                        }
                        _ => format!("({count}) as i64"),
                    };
                    self.call_rt_policy(
                        "repeat_str_at",
                        &format!("&({repeated}), {count_i64}, {line}"),
                    )
                }
                _ => unreachable!("для строк вывод типов допускает только +, ++ и *"),
            };
        }
        self.numeric_text(op, left, left_ty, right, right_ty, result, line)
    }

    #[allow(clippy::too_many_arguments)]
    fn numeric_text(
        &self,
        op: BinOp,
        left: &Code,
        left_ty: &Type,
        right: &Code,
        right_ty: &Type,
        result: &Type,
        line: u32,
    ) -> String {
        let float = result.is_float();
        let operand = |code: &Code, ty: &Type| {
            let value = code.value();
            if float && ty.is_int() {
                let fty = if *result == Type::F32 { "f32" } else { "f64" };
                format!("({value} as {fty})")
            } else {
                value
            }
        };
        let (a, b) = (operand(left, left_ty), operand(right, right_ty));
        let sfx = rust_int_suffix(result).unwrap_or("i64");
        match op {
            BinOp::Add => {
                if !float && result.is_int() {
                    match self.opts.overflow {
                        OverflowPolicy::CargoDefault => format!("({a} + {b})"),
                        OverflowPolicy::Checked => {
                            self.call_rt_core_bin(&format!("checked_add_{sfx}"), &a, &b, line)
                        }
                        OverflowPolicy::Wrapping => format!("({a}).wrapping_add({b})"),
                        OverflowPolicy::Saturating => format!("({a}).saturating_add({b})"),
                    }
                } else {
                    format!("({a} + {b})")
                }
            }
            BinOp::Sub => {
                if !float && result.is_int() {
                    match self.opts.overflow {
                        OverflowPolicy::CargoDefault => format!("({a} - {b})"),
                        OverflowPolicy::Checked => {
                            self.call_rt_core_bin(&format!("checked_sub_{sfx}"), &a, &b, line)
                        }
                        OverflowPolicy::Wrapping => format!("({a}).wrapping_sub({b})"),
                        OverflowPolicy::Saturating => format!("({a}).saturating_sub({b})"),
                    }
                } else {
                    format!("({a} - {b})")
                }
            }
            BinOp::Mul => {
                if !float && result.is_int() {
                    match self.opts.overflow {
                        OverflowPolicy::CargoDefault => format!("({a} * {b})"),
                        OverflowPolicy::Checked => {
                            self.call_rt_core_bin(&format!("checked_mul_{sfx}"), &a, &b, line)
                        }
                        OverflowPolicy::Wrapping => format!("({a}).wrapping_mul({b})"),
                        OverflowPolicy::Saturating => format!("({a}).saturating_mul({b})"),
                    }
                } else {
                    format!("({a} * {b})")
                }
            }
            BinOp::Div => {
                let rhs_unsigned_nonzero = matches!(
                    right_ty,
                    Type::ForeignRust { path, .. } if is_unsigned_nonzero_rust_path(path)
                );
                let rhs_signed_nonzero = !rhs_unsigned_nonzero
                    && matches!(
                        right_ty,
                        Type::ForeignRust { path, .. } if is_nonzero_rust_path(path)
                    );
                if float {
                    if *result == Type::F32 {
                        format!("({a} / {b})")
                    } else if self.is_standalone_core() {
                        if self.opts.profile == CompileProfile::Core {
                            self.call_std_policy("fdiv", &format!("{a}, {b}"), line)
                        } else {
                            format!("({a} / {b})")
                        }
                    } else {
                        format!("aoclang::rt::fdiv({a}, {b}, {line})")
                    }
                } else if rhs_unsigned_nonzero {
                    format!("({a} / ({b}).get())")
                } else {
                    let b_val = if rhs_signed_nonzero {
                        format!("({b}).get()")
                    } else {
                        b.clone()
                    };
                    if result.is_unsigned_int() {
                        self.call_rt_core_bin(&format!("udiv_{sfx}"), &a, &b_val, line)
                    } else if sfx == "i64" {
                        self.call_rt_core_bin("idiv", &a, &b_val, line)
                    } else {
                        self.call_rt_core_bin(&format!("idiv_{sfx}"), &a, &b_val, line)
                    }
                }
            }
            BinOp::Mod => {
                let rhs_unsigned_nonzero = matches!(
                    right_ty,
                    Type::ForeignRust { path, .. } if is_unsigned_nonzero_rust_path(path)
                );
                let rhs_signed_nonzero = !rhs_unsigned_nonzero
                    && matches!(
                        right_ty,
                        Type::ForeignRust { path, .. } if is_nonzero_rust_path(path)
                    );
                if float {
                    if *result == Type::F32 {
                        format!("({a} % {b})")
                    } else if self.is_standalone_core() {
                        if self.opts.profile == CompileProfile::Core {
                            self.call_std_policy("fmod", &format!("{a}, {b}"), line)
                        } else {
                            format!("({a} % {b})")
                        }
                    } else {
                        format!("aoclang::rt::fmod({a}, {b}, {line})")
                    }
                } else if rhs_unsigned_nonzero {
                    format!("({a} % ({b}).get())")
                } else {
                    let b_val = if rhs_signed_nonzero {
                        format!("({b}).get()")
                    } else {
                        b.clone()
                    };
                    if result.is_unsigned_int() {
                        self.call_rt_core_bin(&format!("urem_{sfx}"), &a, &b_val, line)
                    } else if sfx == "i64" {
                        self.call_rt_core_bin("imod", &a, &b_val, line)
                    } else {
                        self.call_rt_core_bin(&format!("imod_{sfx}"), &a, &b_val, line)
                    }
                }
            }
            BinOp::Pow => {
                if float {
                    if *result == Type::F32 {
                        format!("({a}).powf({b})")
                    } else if self.is_standalone_core() {
                        if self.opts.profile == CompileProfile::Core {
                            format!("aoclang_rt_std::fpow({a}, {b})")
                        } else {
                            format!("({a}).powf({b})")
                        }
                    } else {
                        format!("aoclang::rt::fpow({a}, {b})")
                    }
                } else if sfx == "i64" && self.is_standalone_core() {
                    self.call_rt_core_bin("ipow", &a, &b, line)
                } else if sfx != "i64" {
                    let fail =
                        self.checked_overflow_fail(line, "переполнение при возведении в степень");
                    let exp_checked = match right_ty {
                        Type::U32 => b.clone(),
                        Type::U8 | Type::U16 => format!("u32::from({b})"),
                        _ => format!("u32::try_from({b}).unwrap_or_else(|_| {fail})"),
                    };
                    match self.opts.overflow {
                        OverflowPolicy::Checked => match right_ty {
                            Type::U32 => {
                                format!("({a}).checked_pow({b}).unwrap_or_else(|| {fail})")
                            }
                            Type::U8 | Type::U16 => {
                                format!(
                                    "({a}).checked_pow(u32::from({b})).unwrap_or_else(|| {fail})"
                                )
                            }
                            _ => format!(
                                "u32::try_from({b}).ok().and_then(|__e| ({a}).checked_pow(__e)).unwrap_or_else(|| {fail})"
                            ),
                        },
                        OverflowPolicy::Wrapping => {
                            format!("({a}).wrapping_pow({exp_checked})")
                        }
                        OverflowPolicy::Saturating => {
                            format!("({a}).saturating_pow({exp_checked})")
                        }
                        OverflowPolicy::CargoDefault => format!("({a}).pow({exp_checked})"),
                    }
                } else {
                    format!("aoclang::rt::ipow({a}, {b}, {line})")
                }
            }
            BinOp::Shl => {
                if sfx == "i64" {
                    let sb = Self::int_shift_to_i64_expr(&b, right_ty);
                    self.call_rt_core_bin("ishl", &a, &sb, line)
                } else {
                    self.sized_int_shift_expr(true, &a, &b, right_ty, line)
                }
            }
            BinOp::Shr => {
                if sfx == "i64" {
                    let sb = Self::int_shift_to_i64_expr(&b, right_ty);
                    self.call_rt_core_bin("ishr", &a, &sb, line)
                } else {
                    self.sized_int_shift_expr(false, &a, &b, right_ty, line)
                }
            }
            BinOp::Intersect => format!("({a} & {b})"),
            BinOp::Union => format!("({a} | {b})"),
            BinOp::SymDiff => format!("({a} ^ {b})"),
            _ => unreachable!("операции над наборами — в data"),
        }
    }

    fn for_slice_or_array_stmt(
        &mut self,
        pattern: &Pattern,
        iter: &Expr,
        iter_ty: &Type,
        names: &[String],
        body: &[Stmt],
    ) {
        let elem_ty = match iter_ty {
            Type::Array { elem, .. } | Type::Slice { elem, .. } => (**elem).clone(),
            Type::Bytes => Type::U8,
            _ => return,
        };
        let iter_code = self.expr(iter);
        self.emit(&iter_code);
        if iter_code.ty == Type::Never {
            if !matches!(&iter_code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", iter_code.value()));
            }
            return;
        }
        let place = match &iter_code.val {
            Val::Owned(s) if !is_temp_ident(s) => {
                let src_tmp = self.fresh();
                self.line(&format!("let mut {src_tmp} = {s};"));
                src_tmp
            }
            _ => iter_code.place(),
        };
        let scope = self.scope();
        let is_copy = self.is_copy_val(&elem_ty);
        let idx_var = self.fresh();
        self.line(&format!("let mut {idx_var}: usize = 0;"));
        self.line(&format!("while {idx_var} < ({place}).len() {{"));
        self.indent += 1;
        let elem_expr = if is_copy {
            format!("({place})[{idx_var}]")
        } else {
            format!("({place})[{idx_var}].clone()")
        };
        let elem_code = Code::owned(elem_expr, elem_ty.clone());
        let val_key = if matches!(pattern, Pattern::Tuple { parts, .. } if parts.len() == 2)
            && names.len() == 2
        {
            let idx_key = &names[0];
            if idx_key != "_" {
                let idx_ident = rust_ident(idx_key);
                self.line(&format!("{idx_ident} = {idx_var};"));
            }
            names[1].as_str()
        } else {
            names.first().map(String::as_str).unwrap_or("_")
        };
        if val_key != "_" {
            let val_ident = rust_ident(val_key);
            let target_ty = self.var_type(&scope, val_key).clone();
            let rhs = self.stored(&target_ty, &elem_code);
            self.line(&format!("{val_ident} = {rhs};"));
        }
        self.line(&format!("{idx_var} += 1;"));
        self.stmts(body);
        self.indent -= 1;
        self.line("}");
    }

    fn match_stmt_is_exhaustive(
        &self,
        stmt: &Stmt,
        subj_ty: &Type,
        arms: &[crate::ast::MatchStmtArm],
    ) -> bool {
        let empty = HashMap::new();
        if arms.is_empty() {
            return false;
        }
        if arms.last().is_some_and(|arm| {
            arm.guard.is_none()
                && is_catchall_pat(
                    &arm.pat,
                    subj_ty,
                    self.analysis
                        .match_stmt_vars
                        .get(&(stmt.id, arms.len() - 1))
                        .unwrap_or(&empty),
                )
        }) {
            return true;
        }
        if arms.len() == 2 && arms.iter().all(|a| a.guard.is_none()) {
            let v0 = self
                .analysis
                .match_stmt_vars
                .get(&(stmt.id, 0))
                .unwrap_or(&empty);
            let v1 = self
                .analysis
                .match_stmt_vars
                .get(&(stmt.id, 1))
                .unwrap_or(&empty);
            return two_arms_exhaustive(subj_ty, (&arms[0].pat, v0), (&arms[1].pat, v1));
        }
        false
    }

    fn emit_exhaustive_two_arm_match_expr(
        &mut self,
        expr: &Expr,
        target_ref: &str,
        subj_ty: &Type,
        arms: &[MatchExprArm],
        label: &str,
        effective_ty: &Type,
    ) -> bool {
        if arms.len() != 2 || arms.iter().any(|a| a.guard.is_some()) {
            return false;
        }
        let v0 = self
            .analysis
            .match_expr_vars
            .get(&(expr.id, 0))
            .cloned()
            .unwrap_or_default();
        let v1 = self
            .analysis
            .match_expr_vars
            .get(&(expr.id, 1))
            .cloned()
            .unwrap_or_default();
        if !two_arms_exhaustive(subj_ty, (&arms[0].pat, &v0), (&arms[1].pat, &v1)) {
            return false;
        }
        let emit_break = |this: &mut Self, body: &Expr| {
            let body_code = this.expr_as(body, Some(effective_ty));
            this.emit(&body_code);
            if *effective_ty == Type::Unit {
                if body_code.ty != Type::Unit {
                    this.line(&format!("let _ = {};", body_code.value()));
                }
                this.line(&format!("break {label};"));
            } else {
                let val = this.stored(effective_ty, &body_code);
                this.line(&format!("break {label} ({val});"));
            }
        };
        match subj_ty {
            Type::Opt(inner) => {
                let (null_arm, some_arm, some_vars) = if matches!(arms[0].pat, MatchPat::Null) {
                    (&arms[0], &arms[1], v1)
                } else {
                    (&arms[1], &arms[0], v0)
                };
                self.line(&format!("match ({target_ref}).as_ref() {{"));
                self.indent += 1;
                self.line("None => {");
                self.indent += 1;
                emit_break(self, &null_arm.body);
                self.indent -= 1;
                self.line("}");
                let pv = self.fresh();
                self.line(&format!("Some({pv}) => {{"));
                self.indent += 1;
                self.emit_match_pat(
                    &some_arm.pat,
                    &pv,
                    inner,
                    &some_vars,
                    Box::new(|this| emit_break(this, &some_arm.body)),
                );
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                true
            }
            Type::Bool => {
                let (MatchPat::Bool(b0), MatchPat::Bool(b1)) = (&arms[0].pat, &arms[1].pat) else {
                    return false;
                };
                self.line(&format!("match *({target_ref}) {{"));
                self.indent += 1;
                self.line(&format!("{b0} => {{"));
                self.indent += 1;
                emit_break(self, &arms[0].body);
                self.indent -= 1;
                self.line("}");
                self.line(&format!("{b1} => {{"));
                self.indent += 1;
                emit_break(self, &arms[1].body);
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                true
            }
            Type::Result(ok_t, err_t) => {
                let (
                    MatchPat::Variant { path: p0, args: a0 },
                    MatchPat::Variant { path: p1, args: a1 },
                ) = (&arms[0].pat, &arms[1].pat)
                else {
                    return false;
                };
                let ((ok_pat, ok_arm, ok_vars), (err_pat, err_arm, err_vars)) =
                    if p0.last().map(String::as_str) == Some("Ok") {
                        ((&a0[0], &arms[0], v0), (&a1[0], &arms[1], v1))
                    } else {
                        let _ = p1;
                        ((&a1[0], &arms[1], v1), (&a0[0], &arms[0], v0))
                    };
                self.line(&format!("match &*({target_ref}) {{"));
                self.indent += 1;
                let ok_pv = self.fresh();
                self.line(&format!("Ok(ref {ok_pv}) => {{"));
                self.indent += 1;
                self.emit_match_pat(
                    ok_pat,
                    &ok_pv,
                    ok_t,
                    &ok_vars,
                    Box::new(|this| emit_break(this, &ok_arm.body)),
                );
                self.indent -= 1;
                self.line("}");
                let err_pv = self.fresh();
                self.line(&format!("Err(ref {err_pv}) => {{"));
                self.indent += 1;
                self.emit_match_pat(
                    err_pat,
                    &err_pv,
                    err_t,
                    &err_vars,
                    Box::new(|this| emit_break(this, &err_arm.body)),
                );
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
                true
            }
            _ => false,
        }
    }
}

fn is_unsigned_nonzero_rust_path(path: &str) -> bool {
    let tail = path.rsplit("::").next().unwrap_or(path);
    matches!(
        tail,
        "NonZeroU8" | "NonZeroU16" | "NonZeroU32" | "NonZeroU64" | "NonZeroU128" | "NonZeroUsize"
    ) || (tail.starts_with("NonZero<")
        && (tail.contains("u8")
            || tail.contains("u16")
            || tail.contains("u32")
            || tail.contains("u64")
            || tail.contains("u128")
            || tail.contains("usize")))
}

fn is_nonzero_rust_path(path: &str) -> bool {
    let tail = path.rsplit("::").next().unwrap_or(path);
    is_unsigned_nonzero_rust_path(path)
        || matches!(
            tail,
            "NonZeroI8"
                | "NonZeroI16"
                | "NonZeroI32"
                | "NonZeroI64"
                | "NonZeroI128"
                | "NonZeroIsize"
        )
        || (tail.starts_with("NonZero<")
            && (tail.contains("i8")
                || tail.contains("i16")
                || tail.contains("i32")
                || tail.contains("i64")
                || tail.contains("i128")
                || tail.contains("isize")))
}

pub(crate) fn is_catchall_pat(
    pat: &MatchPat,
    target_ty: &Type,
    arm_vars: &HashMap<String, String>,
) -> bool {
    match pat {
        MatchPat::Wild => true,
        MatchPat::Name(n) => !matches!(target_ty, Type::Enum { .. }) || arm_vars.contains_key(n),
        MatchPat::Tuple(ps) => match target_ty {
            Type::Tuple(elem_tys) if ps.len() == elem_tys.len() => ps
                .iter()
                .zip(elem_tys)
                .all(|(p, et)| is_catchall_pat(p, et, arm_vars)),
            _ => false,
        },
        _ => false,
    }
}

pub(crate) fn two_arms_exhaustive(
    subj_ty: &Type,
    arm0: (&MatchPat, &HashMap<String, String>),
    arm1: (&MatchPat, &HashMap<String, String>),
) -> bool {
    match subj_ty {
        Type::Opt(inner) => {
            (matches!(arm0.0, MatchPat::Null) && is_catchall_pat(arm1.0, inner, arm1.1))
                || (matches!(arm1.0, MatchPat::Null) && is_catchall_pat(arm0.0, inner, arm0.1))
        }
        Type::Bool => {
            matches!(
                (arm0.0, arm1.0),
                (MatchPat::Bool(true), MatchPat::Bool(false))
                    | (MatchPat::Bool(false), MatchPat::Bool(true))
            )
        }
        Type::Result(ok_t, err_t) => match (arm0.0, arm1.0) {
            (
                MatchPat::Variant { path: p0, args: a0 },
                MatchPat::Variant { path: p1, args: a1 },
            ) if a0.len() == 1 && a1.len() == 1 => {
                let ok_err = p0.last().map(String::as_str) == Some("Ok")
                    && p1.last().map(String::as_str) == Some("Err")
                    && is_catchall_pat(&a0[0], ok_t, arm0.1)
                    && is_catchall_pat(&a1[0], err_t, arm1.1);
                let err_ok = p0.last().map(String::as_str) == Some("Err")
                    && p1.last().map(String::as_str) == Some("Ok")
                    && is_catchall_pat(&a0[0], err_t, arm0.1)
                    && is_catchall_pat(&a1[0], ok_t, arm1.1);
                ok_err || err_ok
            }
            _ => false,
        },
        _ => false,
    }
}

fn stmt_list_always_returns(stmts: &[Stmt]) -> bool {
    let Some(last) = stmts.last() else {
        return false;
    };
    match &last.kind {
        StmtKind::Return(_) => true,
        StmtKind::If {
            arms,
            otherwise: Some(else_b),
        } => {
            arms.len() <= 32
                && arms.iter().all(|(_, b)| stmt_list_always_returns(b))
                && stmt_list_always_returns(else_b)
        }
        StmtKind::Match { .. } => false,
        _ => false,
    }
}

/// Возвращает `Some(true)` для `&mut ...`, `Some(false)` для `&...` и `None` для передачи по значению.
fn parse_extern_ref_param(param: &str) -> Option<bool> {
    let rest = param.trim().strip_prefix('&')?.trim_start();
    let after_lt = if rest.starts_with('\'') {
        rest.split_once(char::is_whitespace)
            .map_or("", |(_, tail)| tail.trim_start())
    } else {
        rest
    };
    Some(after_lt.starts_with("mut ") || after_lt == "mut")
}

fn parse_user_rust_ident(tok: &str) -> Option<(String, String)> {
    if let Some(base) = tok.strip_prefix("v_")
        && !base.is_empty()
    {
        return Some((base.to_string(), base.to_string()));
    }
    if let Some(rest) = tok.strip_prefix("scoped_")
        && let Some((num, base)) = rest.split_once('_')
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
        && !base.is_empty()
    {
        return Some((format!("{base}#{num}"), base.to_string()));
    }
    None
}

fn scan_rust_idents(text: &str, mut on_ident: impl FnMut(usize, usize, &str)) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        // Line comment
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        }
        // String literal
        if b[i] == b'"' {
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // Char literal (vs lifetime like `'static` / `'a`)
        if b[i] == b'\'' {
            if b.get(i + 1) == Some(&b'\\') {
                i += 2;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i] == b'\'' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            } else if i + 2 < b.len() && b[i + 2] == b'\'' && b[i + 1] != b'\'' {
                i += 3;
                continue;
            }
            i += 1;
            continue;
        }
        // Identifier token
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let start = i;
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            if text.is_char_boundary(start) && text.is_char_boundary(i) {
                on_ident(start, i, &text[start..i]);
            }
            continue;
        }
        if b[i].is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
}
