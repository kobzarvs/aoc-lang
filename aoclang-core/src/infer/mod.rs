use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::CompileError;
use crate::module_graph::{LoadedModule, ModuleGraph};
use crate::types::{Flex, Type, TypeTable, name};
use crate::{CompileOptions, CompileProfile};

mod bounds;
mod collections;
mod dataset;
pub mod driver;
mod geom;
mod pipe;
#[cfg(test)]
mod tests_collections;
pub mod vis;
pub mod web_taint;

pub const ROOT_MODULE_ID: usize = usize::MAX;

/// Область видимости: секция, функция, модуль или тест.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Common,
    Part(SectionKind),
    /// Тело функции: секция, в которой функция определена, и её имя.
    Fn {
        section: SectionKind,
        name: String,
    },
    /// Модуль (`ROOT_MODULE_ID` для корневого `Core`/`NoStd` файла, `0..N` для импортированных).
    Module(usize),
    /// Функция или лямбда внутри модуля `module_id`.
    ModFn {
        module_id: usize,
        name: String,
    },
    /// Тело блока `test "desc":` по `TestDecl::id`.
    Test(usize),
}

impl Scope {
    fn from_section(kind: SectionKind) -> Scope {
        match kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedRef {
    ModFn {
        module_id: usize,
        name: String,
    },
    ModConst {
        module_id: usize,
        name: String,
    },
    Builtin(String),
    AxisConst(i64),
    EnumVariant {
        type_id: crate::types::TypeId,
        variant: String,
    },
    StructCtor {
        type_id: crate::types::TypeId,
    },
    TypeMethod {
        type_id: crate::types::TypeId,
        name: String,
    },
    ExternalPath(String),
    CFfiFn(String),
    CppFfiFn(String),
}

#[derive(Clone, Debug)]
pub struct StructDefInfo {
    pub id: crate::types::TypeId,
    pub module_id: usize,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<(String, bool, Type)>,
    pub repr: Option<String>,
    pub derives: Vec<String>,
    pub is_union: bool,
    pub is_bitfield: bool,
    pub bitfield_backing: Option<Type>,
    pub bitfield_fields: Vec<(String, u8, Type)>,
    pub attrs_pinned: bool,
}

#[derive(Clone, Debug)]
pub enum EnumVariantInfo {
    Unit,
    Tuple(Vec<Type>),
    Struct(Vec<(String, bool, Type)>),
}

#[derive(Clone, Debug)]
pub struct EnumDefInfo {
    pub id: crate::types::TypeId,
    pub module_id: usize,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<(String, EnumVariantInfo)>,
    pub repr: Option<String>,
    pub derives: Vec<String>,
}

pub(crate) fn struct_is_packed(s: &StructDefInfo) -> bool {
    crate::meta::ReprAlignment::from_repr(s.repr.as_deref())
        .packed
        .is_some()
}

pub(crate) fn struct_all_fields_copy(
    s: &StructDefInfo,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    let mut visited = HashSet::new();
    visited.insert(s.id);
    s.fields.iter().all(|(_, _, t)| {
        is_copy_rec(
            t,
            &s.generics,
            structs,
            enums,
            &mut visited,
            PredicateMode::AutoDerive,
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PredicateMode {
    AutoDerive,
    BoundCheck,
}

fn is_copy_rec(
    ty: &Type,
    generics: &[GenericParam],
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float
        | Type::F32
        | Type::Bool
        | Type::Char
        | Type::StrSlice
        | Type::CStr
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::Slice { mutable: false, .. }
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::VisScene
        | Type::Func {
            tier: crate::types::FuncTier::FnPtr | crate::types::FuncTier::ExternC,
            ..
        } => true,
        Type::Var(_) => mode == PredicateMode::BoundCheck,
        Type::Generic(name) => generics
            .iter()
            .any(|g| g.name == *name && g.bounds.iter().any(|b| b == "Copy")),
        Type::ForeignRust { copy, .. } => *copy,
        Type::Array { elem, .. } | Type::Opt(elem) => {
            is_copy_rec(elem, generics, structs, enums, visited, mode)
        }
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| is_copy_rec(t, generics, structs, enums, visited, mode)),
        Type::Result(ok, err) => {
            is_copy_rec(ok, generics, structs, enums, visited, mode)
                && is_copy_rec(err, generics, structs, enums, visited, mode)
        }
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|arg| is_copy_rec(arg, generics, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return false;
            }
            let ok = structs.get(id).is_some_and(|s| {
                s.is_bitfield
                    || ((s.is_union || (struct_is_packed(s) && !s.attrs_pinned))
                        && s.fields.iter().all(|(_, _, t)| {
                            is_copy_rec(t, &s.generics, structs, enums, visited, mode)
                        }))
                    || s.derives.iter().any(|d| d == "Copy")
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            enums
                .get(id)
                .is_some_and(|e| e.derives.iter().any(|d| d == "Copy"))
                && args
                    .iter()
                    .all(|arg| is_copy_rec(arg, generics, structs, enums, visited, mode))
        }
        _ => false,
    }
}

fn enum_variant_types(v: &EnumVariantInfo) -> Vec<&Type> {
    match v {
        EnumVariantInfo::Unit => Vec::new(),
        EnumVariantInfo::Tuple(ts) => ts.iter().collect(),
        EnumVariantInfo::Struct(fs) => fs.iter().map(|(_, _, t)| t).collect(),
    }
}

pub(crate) fn type_can_clone(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    type_can_clone_with_mode(ty, structs, enums, PredicateMode::AutoDerive)
}

fn type_can_clone_with_mode(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    mode: PredicateMode,
) -> bool {
    let mut visited = HashSet::new();
    type_can_clone_rec(ty, structs, enums, &mut visited, mode)
}

fn type_can_clone_rec(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float
        | Type::F32
        | Type::Bool
        | Type::Char
        | Type::Str
        | Type::StrSlice
        | Type::Bytes
        | Type::Grid
        | Type::RectIndex
        | Type::Bits
        | Type::VisScene
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::CStr
        | Type::CString
        | Type::Func { .. }
        | Type::Generic(_) => true,
        Type::ForeignRust { copy, .. } => *copy || mode == PredicateMode::BoundCheck,
        Type::Var(_) => mode == PredicateMode::BoundCheck,
        Type::Opaque(_) | Type::Future(_) => false,
        Type::Slice { mutable, .. } => !*mutable,
        Type::List(t) | Type::Set(t) | Type::Opt(t) | Type::Array { elem: t, .. } => {
            type_can_clone_rec(t, structs, enums, visited, mode)
        }
        Type::Dict(k, v) | Type::Result(k, v) => {
            type_can_clone_rec(k, structs, enums, visited, mode)
                && type_can_clone_rec(v, structs, enums, visited, mode)
        }
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| type_can_clone_rec(t, structs, enums, visited, mode)),
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_clone_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.attrs_pinned {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                if mode == PredicateMode::BoundCheck
                    && s.derives.iter().any(|d| d == "Clone" || d == "Copy")
                {
                    return true;
                }
                if s.is_union || struct_is_packed(s) {
                    return struct_all_fields_copy(s, structs, enums);
                }
                s.fields
                    .iter()
                    .all(|(_, _, t)| type_can_clone_rec(t, structs, enums, visited, mode))
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_clone_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                if mode == PredicateMode::BoundCheck
                    && e.derives.iter().any(|d| d == "Clone" || d == "Copy")
                {
                    return true;
                }
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v)
                        .into_iter()
                        .all(|t| type_can_clone_rec(t, structs, enums, visited, mode))
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

pub(crate) fn type_can_debug(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    type_can_debug_with_mode(ty, structs, enums, PredicateMode::AutoDerive)
}

fn type_can_debug_with_mode(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    mode: PredicateMode,
) -> bool {
    let mut visited = HashSet::new();
    type_can_debug_rec(ty, structs, enums, &mut visited, mode)
}

fn type_can_debug_rec(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float
        | Type::F32
        | Type::Bool
        | Type::Char
        | Type::Str
        | Type::StrSlice
        | Type::Bytes
        | Type::Grid
        | Type::RectIndex
        | Type::Bits
        | Type::VisScene
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::CStr
        | Type::CString
        | Type::Func { .. }
        | Type::Generic(_) => true,
        Type::ForeignRust { copy, .. } => *copy || mode == PredicateMode::BoundCheck,
        Type::Var(_) => mode == PredicateMode::BoundCheck,
        Type::Opaque(_) | Type::Future(_) => false,
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Array { elem: t, .. }
        | Type::Slice { elem: t, .. } => type_can_debug_rec(t, structs, enums, visited, mode),
        Type::Dict(k, v) | Type::Result(k, v) => {
            type_can_debug_rec(k, structs, enums, visited, mode)
                && type_can_debug_rec(v, structs, enums, visited, mode)
        }
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| type_can_debug_rec(t, structs, enums, visited, mode)),
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_debug_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_union {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                if mode == PredicateMode::BoundCheck && s.derives.iter().any(|d| d == "Debug") {
                    return true;
                }
                if struct_is_packed(s) && !struct_all_fields_copy(s, structs, enums) {
                    return false;
                }
                s.fields
                    .iter()
                    .all(|(_, _, t)| type_can_debug_rec(t, structs, enums, visited, mode))
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_debug_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                if mode == PredicateMode::BoundCheck && e.derives.iter().any(|d| d == "Debug") {
                    return true;
                }
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v)
                        .into_iter()
                        .all(|t| type_can_debug_rec(t, structs, enums, visited, mode))
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComparisonTrait {
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
}

fn derives_satisfy_comparison(derives: &[String], required: ComparisonTrait) -> bool {
    match required {
        ComparisonTrait::PartialEq => derives.iter().any(|d| d == "PartialEq" || d == "Eq"),
        ComparisonTrait::Eq => derives.iter().any(|d| d == "Eq"),
        ComparisonTrait::PartialOrd => derives.iter().any(|d| d == "PartialOrd" || d == "Ord"),
        ComparisonTrait::Ord => derives.iter().any(|d| d == "Ord"),
        ComparisonTrait::Hash => derives.iter().any(|d| d == "Hash"),
    }
}

pub(crate) fn type_can_derive_comparison(
    ty: &Type,
    required: ComparisonTrait,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    can_derive_comparison_with_mode(ty, required, structs, enums, PredicateMode::AutoDerive)
}

fn can_derive_comparison_with_mode(
    ty: &Type,
    required: ComparisonTrait,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    mode: PredicateMode,
) -> bool {
    let mut visited = HashSet::new();
    can_derive_comparison_rec(ty, required, structs, enums, &mut visited, mode)
}

fn can_derive_comparison_rec(
    ty: &Type,
    required: ComparisonTrait,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float | Type::F32 => {
            matches!(
                required,
                ComparisonTrait::PartialEq | ComparisonTrait::PartialOrd
            )
        }
        Type::RectIndex | Type::Segment(_) | Type::Ray(_) | Type::Line(_) | Type::Ball(_) => {
            required != ComparisonTrait::Hash
        }
        Type::Bool
        | Type::Char
        | Type::Str
        | Type::StrSlice
        | Type::Bytes
        | Type::Grid
        | Type::Bits
        | Type::VisScene
        | Type::AABox(_)
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::CStr
        | Type::CString
        | Type::Generic(_) => true,
        Type::Var(_) | Type::ForeignRust { .. } => mode == PredicateMode::BoundCheck,
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Array { elem: t, .. }
        | Type::Slice { elem: t, .. } => {
            can_derive_comparison_rec(t, required, structs, enums, visited, mode)
        }
        Type::Dict(k, v) | Type::Result(k, v) => {
            can_derive_comparison_rec(k, required, structs, enums, visited, mode)
                && can_derive_comparison_rec(v, required, structs, enums, visited, mode)
        }
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| can_derive_comparison_rec(t, required, structs, enums, visited, mode)),
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| can_derive_comparison_rec(a, required, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_union {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                if mode == PredicateMode::BoundCheck
                    && derives_satisfy_comparison(&s.derives, required)
                {
                    return true;
                }
                if struct_is_packed(s) && !struct_all_fields_copy(s, structs, enums) {
                    return false;
                }
                s.fields.iter().all(|(_, _, t)| {
                    can_derive_comparison_rec(t, required, structs, enums, visited, mode)
                })
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| can_derive_comparison_rec(a, required, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                if mode == PredicateMode::BoundCheck
                    && derives_satisfy_comparison(&e.derives, required)
                {
                    return true;
                }
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v).into_iter().all(|t| {
                        can_derive_comparison_rec(t, required, structs, enums, visited, mode)
                    })
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

pub(crate) fn type_can_aoc_cmp(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    type_can_aoc_cmp_with_mode(ty, structs, enums, PredicateMode::AutoDerive)
}

fn type_can_aoc_cmp_with_mode(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    mode: PredicateMode,
) -> bool {
    let mut visited = HashSet::new();
    type_can_aoc_cmp_rec(ty, structs, enums, &mut visited, mode)
}

fn type_can_aoc_cmp_rec(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float
        | Type::F32
        | Type::Bool
        | Type::Char
        | Type::Str
        | Type::StrSlice
        | Type::Bytes
        | Type::Grid
        | Type::RectIndex
        | Type::Bits
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::VisScene
        | Type::AABox(_)
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::CStr
        | Type::CString
        | Type::Generic(_) => true,
        Type::Var(_) => mode == PredicateMode::BoundCheck,
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Array { elem: t, .. }
        | Type::Slice { elem: t, .. } => type_can_aoc_cmp_rec(t, structs, enums, visited, mode),
        Type::Dict(k, v) | Type::Result(k, v) => {
            type_can_aoc_cmp_rec(k, structs, enums, visited, mode)
                && type_can_aoc_cmp_rec(v, structs, enums, visited, mode)
        }
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| type_can_aoc_cmp_rec(t, structs, enums, visited, mode)),
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_aoc_cmp_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_union || (struct_is_packed(s) && !struct_all_fields_copy(s, structs, enums))
                {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                s.fields
                    .iter()
                    .all(|(_, _, t)| type_can_aoc_cmp_rec(t, structs, enums, visited, mode))
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| type_can_aoc_cmp_rec(a, structs, enums, visited, mode))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v)
                        .into_iter()
                        .all(|t| type_can_aoc_cmp_rec(t, structs, enums, visited, mode))
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

fn type_is_send_sync_rec(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
) -> bool {
    match ty {
        Type::Func { tier, .. } => *tier != crate::types::FuncTier::Local,
        Type::Ptr { .. } | Type::NonNull(_) => false,
        Type::ForeignRust { send_sync, .. } => *send_sync,
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Future(t)
        | Type::Slice { elem: t, .. }
        | Type::Array { elem: t, .. } => type_is_send_sync_rec(t, structs, enums, visited),
        Type::Tuple(ts) => ts
            .iter()
            .all(|t| type_is_send_sync_rec(t, structs, enums, visited)),
        Type::Dict(k, v) | Type::Result(k, v) => {
            type_is_send_sync_rec(k, structs, enums, visited)
                && type_is_send_sync_rec(v, structs, enums, visited)
        }
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| type_is_send_sync_rec(a, structs, enums, visited))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_bitfield {
                    return true;
                }
                s.fields
                    .iter()
                    .all(|(_, _, t)| type_is_send_sync_rec(t, structs, enums, visited))
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| type_is_send_sync_rec(a, structs, enums, visited))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v)
                        .into_iter()
                        .all(|t| type_is_send_sync_rec(t, structs, enums, visited))
                })
            });
            visited.remove(id);
            ok
        }
        _ => true,
    }
}

pub fn find_custom_show_method(
    type_id: crate::types::TypeId,
    alloc: bool,
    functions: &HashMap<(Scope, String), FnInfo>,
    impl_methods: &HashMap<(crate::types::TypeId, String), (Scope, String)>,
    fn_sigs: &HashMap<(Scope, String), ResolvedFnSig>,
    mut resolve: impl FnMut(&Type) -> Type,
) -> Option<(String, (Scope, String), Type)> {
    for mname in ["to_str", "show"] {
        let Some(fn_key) = impl_methods.get(&(type_id, mname.to_string())) else {
            continue;
        };
        let Some(info) = functions.get(fn_key) else {
            continue;
        };
        if info.params.len() != 1 || info.may_return_null {
            continue;
        }
        if let Some(sig) = fn_sigs.get(fn_key)
            && (sig.sig.is_async
                || sig.sig.is_unsafe
                || sig.sig.extern_abi.is_some()
                || !sig.sig.generics.is_empty())
        {
            continue;
        }
        let p0 = resolve(&info.params[0]);
        let (pid, args) = match &p0 {
            Type::Struct { id, args } | Type::Enum { id, args } => (*id, args),
            _ => continue,
        };
        if pid != type_id {
            continue;
        }
        let mut seen_gens = HashSet::new();
        let all_distinct_generics = args
            .iter()
            .all(|a| matches!(a, Type::Generic(name) if seen_gens.insert(name.as_str())));
        if !all_distinct_generics {
            continue;
        }
        let ret = resolve(&info.ret);
        let ret_ok = match ret {
            Type::StrSlice => true,
            Type::Str => alloc,
            _ => false,
        };
        if ret_ok {
            return Some((mname.to_string(), fn_key.clone(), ret));
        }
    }
    None
}

pub(crate) fn type_can_show_with_custom(
    ty: &Type,
    core_only: bool,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    custom_show: &HashSet<crate::types::TypeId>,
) -> bool {
    type_can_show_with_mode(
        ty,
        core_only,
        structs,
        enums,
        custom_show,
        PredicateMode::AutoDerive,
        false,
    )
}

fn type_can_show_with_mode(
    ty: &Type,
    core_only: bool,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    custom_show: &HashSet<crate::types::TypeId>,
    mode: PredicateMode,
    is_display: bool,
) -> bool {
    let mut visited = HashSet::new();
    type_can_show_rec(
        ty,
        core_only,
        structs,
        enums,
        custom_show,
        &mut visited,
        mode,
        is_display,
    )
}

#[allow(clippy::too_many_arguments)]
fn type_can_show_rec(
    ty: &Type,
    core_only: bool,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    custom_show: &HashSet<crate::types::TypeId>,
    visited: &mut HashSet<crate::types::TypeId>,
    mode: PredicateMode,
    is_display: bool,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Float
        | Type::F32
        | Type::Bool
        | Type::Char
        | Type::StrSlice
        | Type::Unit
        | Type::Never
        | Type::Null
        | Type::Error
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::Generic(_) => true,
        Type::Var(_) => mode == PredicateMode::BoundCheck,
        Type::ForeignRust { .. } => mode == PredicateMode::BoundCheck && is_display,
        Type::Str
        | Type::Bytes
        | Type::Grid
        | Type::RectIndex
        | Type::Bits
        | Type::VisScene
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_) => !core_only,
        Type::Func {
            tier: crate::types::FuncTier::FnPtr | crate::types::FuncTier::ExternC,
            ..
        } => true,
        Type::Func {
            tier: crate::types::FuncTier::Local | crate::types::FuncTier::Sync,
            ..
        } => !core_only,
        Type::Array { elem: t, .. } | Type::Slice { elem: t, .. } | Type::Opt(t) => {
            type_can_show_rec(
                t,
                core_only,
                structs,
                enums,
                custom_show,
                visited,
                mode,
                is_display,
            )
        }
        Type::List(t) | Type::Set(t) => {
            !core_only
                && type_can_show_rec(
                    t,
                    core_only,
                    structs,
                    enums,
                    custom_show,
                    visited,
                    mode,
                    is_display,
                )
        }
        Type::Dict(k, v) => {
            !core_only
                && type_can_show_rec(
                    k,
                    core_only,
                    structs,
                    enums,
                    custom_show,
                    visited,
                    mode,
                    is_display,
                )
                && type_can_show_rec(
                    v,
                    core_only,
                    structs,
                    enums,
                    custom_show,
                    visited,
                    mode,
                    is_display,
                )
        }
        Type::Result(ok, err) => {
            type_can_show_rec(
                ok,
                core_only,
                structs,
                enums,
                custom_show,
                visited,
                mode,
                is_display,
            ) && type_can_show_rec(
                err,
                core_only,
                structs,
                enums,
                custom_show,
                visited,
                mode,
                is_display,
            )
        }
        Type::Tuple(ts) => ts.iter().all(|t| {
            type_can_show_rec(
                t,
                core_only,
                structs,
                enums,
                custom_show,
                visited,
                mode,
                is_display,
            )
        }),
        Type::Struct { id, args } => {
            if !args.iter().all(|a| {
                type_can_show_rec(
                    a,
                    core_only,
                    structs,
                    enums,
                    custom_show,
                    visited,
                    mode,
                    is_display,
                )
            }) {
                return false;
            }
            if custom_show.contains(id) {
                return true;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_union {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                if struct_is_packed(s) && !struct_all_fields_copy(s, structs, enums) {
                    return false;
                }
                s.fields.iter().all(|(_, _, t)| {
                    type_can_show_rec(
                        t,
                        core_only,
                        structs,
                        enums,
                        custom_show,
                        visited,
                        mode,
                        is_display,
                    )
                })
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args.iter().all(|a| {
                type_can_show_rec(
                    a,
                    core_only,
                    structs,
                    enums,
                    custom_show,
                    visited,
                    mode,
                    is_display,
                )
            }) {
                return false;
            }
            if custom_show.contains(id) {
                return true;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v).into_iter().all(|t| {
                        type_can_show_rec(
                            t,
                            core_only,
                            structs,
                            enums,
                            custom_show,
                            visited,
                            mode,
                            is_display,
                        )
                    })
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

pub(crate) fn is_key_type_with_defs(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
) -> bool {
    let mut visited = HashSet::new();
    is_key_type_with_defs_rec(ty, structs, enums, &mut visited)
}

fn is_key_type_with_defs_rec(
    ty: &Type,
    structs: &HashMap<crate::types::TypeId, StructDefInfo>,
    enums: &HashMap<crate::types::TypeId, EnumDefInfo>,
    visited: &mut HashSet<crate::types::TypeId>,
) -> bool {
    match ty {
        t if t.is_int() => true,
        Type::Bool
        | Type::Str
        | Type::StrSlice
        | Type::Char
        | Type::Bytes
        | Type::CStr
        | Type::CString
        | Type::Ptr { .. }
        | Type::NonNull(_)
        | Type::AABox(_)
        | Type::Bits
        | Type::VisScene
        | Type::Never
        | Type::Generic(_) => true,
        Type::Tuple(items) => items
            .iter()
            .all(|t| is_key_type_with_defs_rec(t, structs, enums, visited)),
        Type::Slice {
            elem,
            mutable: false,
        }
        | Type::Array { elem, .. } => is_key_type_with_defs_rec(elem, structs, enums, visited),
        Type::Result(ok, err) => {
            is_key_type_with_defs_rec(ok, structs, enums, visited)
                && is_key_type_with_defs_rec(err, structs, enums, visited)
        }
        Type::Struct { id, args } => {
            if !args
                .iter()
                .all(|a| is_key_type_with_defs_rec(a, structs, enums, visited))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = structs.get(id).is_some_and(|s| {
                if s.is_union {
                    return false;
                }
                if s.is_bitfield {
                    return true;
                }
                if struct_is_packed(s) && !struct_all_fields_copy(s, structs, enums) {
                    return false;
                }
                s.fields
                    .iter()
                    .all(|(_, _, t)| is_key_type_with_defs_rec(t, structs, enums, visited))
            });
            visited.remove(id);
            ok
        }
        Type::Enum { id, args } => {
            if !args
                .iter()
                .all(|a| is_key_type_with_defs_rec(a, structs, enums, visited))
            {
                return false;
            }
            if !visited.insert(*id) {
                return true;
            }
            let ok = enums.get(id).is_some_and(|e| {
                e.variants.iter().all(|(_, v)| {
                    enum_variant_types(v)
                        .into_iter()
                        .all(|t| is_key_type_with_defs_rec(t, structs, enums, visited))
                })
            });
            visited.remove(id);
            ok
        }
        _ => false,
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedFnSig {
    pub is_pub: bool,
    pub sig: FnSig,
    pub is_method_of: Option<(crate::types::TypeId, String)>,
}

/// Состояние потока выполнения в текущей точке.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowState {
    pub defined: HashSet<String>,
    pub nonnull: HashSet<String>,
    /// Поля common, уже инициализированные на этом пути, независимо от затеняющих имён.
    initialized_common: HashSet<String>,
    /// Факты `nonnull`, установленные внутри текущего выражения (`if..else`, `match`, `and`/`or`, включение).
    pub(super) local_nonnull: HashSet<String>,
}

impl FlowState {
    /// Состояние после ветвления, когда обе ветки ведут дальше: верно только то, что верно в обеих.
    fn merge(a: &FlowState, b: &FlowState) -> FlowState {
        FlowState {
            defined: a.defined.intersection(&b.defined).cloned().collect(),
            nonnull: a.nonnull.intersection(&b.nonnull).cloned().collect(),
            initialized_common: a
                .initialized_common
                .intersection(&b.initialized_common)
                .cloned()
                .collect(),
            local_nonnull: a
                .local_nonnull
                .intersection(&b.local_nonnull)
                .cloned()
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FnInfo {
    pub params: Vec<Type>,
    pub ret: Type,
    /// В функции есть `return null`: вызов даёт «может отсутствовать».
    pub may_return_null: bool,
}

/// Результат анализа программы; все типы в нём уже решены.
#[derive(Debug)]
pub struct Analysis {
    pub(crate) needs_aoc_runtime: bool,
    deferred_collection: Option<u32>,
    /// Локальные имена пространства vis и типа VisScene, нужные в аннотациях Rust.
    pub(crate) vis_type_imports: HashMap<usize, Vec<(String, &'static str)>>,
    pub table: TypeTable,
    /// Тип выражения по номеру `Expr::id`.
    pub expr_types: HashMap<usize, Type>,
    /// Тип переменной по области видимости и имени.
    pub vars: HashMap<(Scope, String), Type>,
    /// Ключ — секция, в которой функция определена, и имя.
    pub functions: HashMap<(Scope, String), FnInfo>,
    /// Номера выражений-имён, стоящих после проверки на `null`.
    pub unwrapped: HashSet<usize>,
    /// Общие переменные, которые читает функция: по области видимости функции.
    pub common_reads: HashMap<Scope, BTreeSet<String>>,
    /// Тип значения после проверки на `null` у переменных, которым присваивали только `null`:
    /// по области видимости и имени. Без этого генерация не знала бы, чего не оказалось.
    pub null_inner: HashMap<(Scope, String), Type>,
    /// Внутреннее имя переменной по номеру выражения-имени: переменные цикла, включения и
    /// параметров стрелочной функции затеняют внешние и получают собственное внутреннее имя (`x#3`).
    pub names: HashMap<usize, String>,
    /// Постоянные циклы без достижимого break, по идентификатору оператора.
    pub diverging_loops: HashSet<usize>,
    /// Внутренние имена переменных цикла в порядке образца.
    pub loop_vars: HashMap<usize, Vec<String>>,
    /// Тип элемента перебора в цикле `for` по идентификатору оператора (для словаря — пара «ключ, значение»).
    pub loop_elements: HashMap<usize, Type>,
    /// По номеру выражения включения (`Comprehension`, `SetComp`, `DictComp`):
    /// для каждого предложения `(внутренние_имена_образца, тип_элемента)`.
    pub comp_clauses: HashMap<usize, Vec<(Vec<String>, Type)>>,
    /// Для привязок `if pat = expr` / `elif pat = expr` / `while pat = expr` по `(stmt.id, arm_index)`:
    /// внутренние имена листьев образца (для `_` — `"_"`).
    pub cond_vars: HashMap<(usize, usize), Vec<String>>,
    /// Распакованный тип значения правой части `Cond::Let` по `(stmt.id, arm_index)`.
    pub cond_payloads: HashMap<(usize, usize), Type>,
    /// Для оператора `match` по `(stmt.id, arm_index)`: отображение имени переменной образца во внутреннее имя (`x#N`).
    pub match_stmt_vars: HashMap<(usize, usize), HashMap<String, String>>,
    /// Для выражения `match` по `(expr.id, arm_index)`: отображение имени переменной образца во внутреннее имя (`x#N`).
    pub match_expr_vars: HashMap<(usize, usize), HashMap<String, String>>,
    /// Разобранные шаблоны для вызовов `s.parse("...")`, `s.scan("...")`, `s.matches("...")` по `expr.id`.
    pub parsed_templates: HashMap<usize, Vec<crate::template::TemplatePart>>,
    /// Переменные, которые меняются на месте (по области видимости и внутреннему имени).
    pub mutated: HashSet<(Scope, String)>,
    /// Выражения-имена, непосредственно подвергаемые мутации на месте (`expr.id` → внутреннее имя).
    pub mutated_exprs: HashMap<usize, String>,
    /// Где меняют переменную: область, в которой стоит изменение (в том числе стрелочная функция).
    pub mutated_where: HashMap<Scope, BTreeSet<String>>,
    /// Общие переменные, изменяемые на месте внутри какой-либо пользовательской функции.
    pub common_modified_by_fns: HashSet<String>,
    /// Общие переменные, переприсваиваемые (`+=` и т. п.) внутри какой-либо пользовательской функции.
    pub common_rebound_by_fns: HashSet<String>,
    /// Область, в которой записана стрелочная функция (без других стрелочных функций между ними).
    pub lambda_roots: HashMap<Scope, Scope>,
    /// Сохранённые стрелочные функции — по номеру выражения.
    pub stored_lambdas: std::collections::HashSet<usize>,
    /// Способ передачи параметров функции пользователя: по области определения и имени.
    pub param_modes: HashMap<(Scope, String), Vec<ParamMode>>,
    /// Имена констант, объявленных в секции `const`.
    pub constants: BTreeSet<String>,
    /// Пониженные выражения для конвейеров (`Pipe`) и UFCS-коллбэков — по исходному `Expr::id`.
    pub lowered: HashMap<usize, Expr>,
    /// Номера `ExprKind::Lambda`, принимающих один кортеж и автоматически распаковывающих его в параметры.
    pub tuple_lambdas: HashSet<usize>,
    /// Исходные имена блочно-локальных переменных внутри каждого `ExprKind::DoBlock` по `expr.id`.
    pub do_local_names: HashMap<usize, Vec<String>>,
    /// Параметры стрелочных функций, которым присваивается новое значение внутри `do { ... }`.
    pub mutated_lambda_params: HashSet<(Scope, String)>,
    /// Нефатальные предупреждения компилятора (например, неявное дробное деление переменной из целого литерала).
    pub warnings: Vec<CompileError>,
    /// Профиль компиляции, для которого выполнен анализ.
    pub profile: CompileProfile,
    /// Разрешённые пути и импортированные символы по `Expr::id`.
    pub resolved_refs: HashMap<usize, ResolvedRef>,
    /// Цели вызовов пользовательских/модульных функций по `func.id` (`ExprKind::Call::func`).
    pub resolved_call_targets: HashMap<usize, (Scope, String)>,
    /// Строки объявления переменных `(Scope, internal_name) -> line`.
    pub var_lines: HashMap<(Scope, String), u32>,
    /// Внутреннее имя переменной для каждого `StmtKind::TypedAssign` по `stmt.id`.
    pub typed_assign_vars: HashMap<usize, String>,
    /// Константы модулей (`(module_id, name)`).
    pub module_constants: HashSet<(usize, String)>,
    /// Modules whose reference objects and implementations come from the embedding host.
    pub host_modules: HashSet<usize>,
    /// Номинальные структуры по `TypeId`.
    pub struct_defs: HashMap<crate::types::TypeId, StructDefInfo>,
    /// Номинальные перечисления по `TypeId`.
    pub enum_defs: HashMap<crate::types::TypeId, EnumDefInfo>,
    /// Человекочитаемые имена номинальных типов по `TypeId`.
    pub type_names: HashMap<crate::types::TypeId, String>,
    /// Имена модулей и полные сигнатуры `pub fn` / `impl` методов.
    pub fn_sigs: HashMap<(Scope, String), ResolvedFnSig>,
    /// Методы `impl`, сопоставленные `(TypeId, method_name) -> (Scope, internal_fn_name)`.
    pub impl_methods: HashMap<(crate::types::TypeId, String), (Scope, String)>,
    /// Уровень каждой стрелочной функции (`FnPtr`, `Local`, `Sync`).
    pub lambda_tiers: HashMap<Scope, crate::types::FuncTier>,
    /// Метаданные модуля `.aocmeta` (формируются для корня компиляции).
    pub aocmeta: Option<crate::meta::AocMeta>,
    /// Идентификаторы выражений-вызовов `unsafe` или `extern "C"`.
    pub unsafe_calls: HashSet<usize>,
    /// Функции, объявленные с `unsafe` или `extern "C"`.
    pub unsafe_fns: HashSet<(Scope, String)>,
    /// Внешние блоки `extern "C": ...` корневого модуля.
    pub extern_blocks: Vec<ExternBlock>,
    /// Выведенные ограничения обобщённых параметров для функций и методов (`Scope -> param_name -> bounds`).
    pub inferred_fn_bounds: HashMap<Scope, HashMap<String, Vec<String>>>,
}

/// Как функция пользователя получает параметр.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    /// По значению: копируемые типы, а также контейнеры, которым функция присваивает новое значение.
    Value,
    /// По неизменяемой ссылке: контейнер только читается.
    Read,
    /// По изменяемой ссылке: функция меняет контейнер на месте.
    Mutate,
}

/// Анализ идёт в три прохода. Первый выводит типы, но ещё не знает, какие значения «могут
/// отсутствовать», и из-за этого связывает их типы с типами других переменных. Второй проход знает
/// это из первого и уже не связывает непроверенные значения — его типы чисты. Третий перепроверяет
/// поток по чистым типам; возвращаются его ошибки.
pub fn analyze(program: &Program) -> Result<Analysis, Vec<CompileError>> {
    analyze_with_options(
        program,
        &CompileOptions::aoc_default(),
        &ModuleGraph::default(),
    )
}

pub fn analyze_with_options(
    program: &Program,
    opts: &CompileOptions,
    module_graph: &ModuleGraph,
) -> Result<Analysis, Vec<CompileError>> {
    analyze_with_host_properties(program, opts, module_graph, &[])
}

/// An embedding may opt specific fields into reference semantics. Ordinary
/// structs (including same-named types in another module) retain value semantics.
pub struct HostProperty {
    pub module_id: usize,
    pub object: &'static str,
    pub field: &'static str,
    pub scalar: bool,
}

pub fn analyze_with_host_properties(
    program: &Program,
    opts: &CompileOptions,
    module_graph: &ModuleGraph,
    properties: &[HostProperty],
) -> Result<Analysis, Vec<CompileError>> {
    let (first, _) = run(program, opts, module_graph, None, properties);
    let (second, _) = run(program, opts, module_graph, Some(&first), properties);
    let (mut third, mut errors) = run(program, opts, module_graph, Some(&second), properties);
    // Nested collection types can propagate through more than three function calls.
    // Never lower an unanalysed loop body or an unresolved indexing operation.
    for _ in 0..8 {
        if third.deferred_collection.is_none() {
            break;
        }
        (third, errors) = run(program, opts, module_graph, Some(&third), properties);
    }
    if errors.is_empty()
        && let Some(line) = third.deferred_collection
    {
        errors.push(CompileError::new(
            line,
            "не удалось вывести тип коллекции, укажите его явно",
        ));
    }
    let taint_errors = web_taint::check_cross_boundary_leaks(
        program,
        &module_graph.modules,
        opts,
        &module_graph.root_imports,
        &third,
    );
    errors.extend(taint_errors);
    let driver_errors = driver::verify_driver(program, &module_graph.modules, opts, &third);
    errors.extend(driver_errors);
    if errors.is_empty() {
        Ok(third)
    } else {
        Err(errors)
    }
}

fn run(
    program: &Program,
    opts: &CompileOptions,
    module_graph: &ModuleGraph,
    previous: Option<&Analysis>,
    properties: &[HostProperty],
) -> (Analysis, Vec<CompileError>) {
    let synth_base = pipe::max_expr_id_in_modules(program, &module_graph.modules) + 16;
    let mut table = TypeTable::new();
    table.pointer_width_64 = false;
    Infer {
        host_properties: properties,
        needs_aoc_runtime: false,
        deferred_collection: None,
        program,
        opts,
        modules: &module_graph.modules,
        root_local_imports: &module_graph.root_imports,
        module_envs: HashMap::new(),
        module_constants: HashSet::new(),
        resolved_refs: HashMap::new(),
        resolved_call_targets: HashMap::new(),
        impl_targets: HashMap::new(),
        typed_assign_vars: HashMap::new(),
        lambda_has_capture: HashMap::new(),
        lambda_rets: HashMap::new(),
        let_scopes: Vec::new(),
        struct_defs: HashMap::new(),
        enum_defs: HashMap::new(),
        type_names: HashMap::new(),
        type_aliases: HashMap::new(),
        fn_sigs: HashMap::new(),
        impl_methods: HashMap::new(),
        next_type_id: 0,
        unsafe_calls: HashSet::new(),
        unsafe_fns: HashSet::new(),
        extern_blocks: Vec::new(),
        int_lit_exprs: Vec::new(),
        table,
        previous,
        errors: Vec::new(),
        expr_types: HashMap::new(),
        vars: HashMap::new(),
        var_lines: HashMap::new(),
        functions: HashMap::new(),
        fn_lines: HashMap::new(),
        fn_locals: HashMap::new(),
        fn_params: HashMap::new(),
        constants: BTreeSet::new(),
        const_declarations: HashMap::new(),
        building_const: false,
        unwrapped: Vec::new(),
        common_reads: HashMap::new(),
        call_edges: HashSet::new(),
        common_calls: HashMap::new(),
        null_inner: HashMap::new(),
        names: HashMap::new(),
        diverging_loops: HashSet::new(),
        loop_vars: HashMap::new(),
        loop_elements: HashMap::new(),
        comp_clauses: HashMap::new(),
        cond_vars: HashMap::new(),
        cond_payloads: HashMap::new(),
        match_stmt_vars: HashMap::new(),
        match_expr_vars: HashMap::new(),
        parsed_templates: HashMap::new(),
        mutated: HashSet::new(),
        mutated_exprs: HashMap::new(),
        mutated_where: HashMap::new(),
        common_rebound_by_fns: HashSet::new(),
        lambda_roots: HashMap::new(),
        shadow_counter: 0,
        element_uses: Vec::new(),
        loop_bindings: Vec::new(),
        pending_args: Vec::new(),
        break_states: Vec::new(),
        continue_states: Vec::new(),
        lambda_captures: HashMap::new(),
        lambda_of_var: HashMap::new(),
        stored_lambdas: std::collections::HashSet::new(),
        null_handled_uses: HashSet::new(),
        bindings: HashMap::new(),
        lambda_parents: HashMap::new(),
        key_sites: Vec::new(),
        cmp_sites: Vec::new(),
        join_sites: Vec::new(),
        value_returns: HashSet::new(),
        pending_strip: Vec::new(),
        loop_depth: 0,
        block_depth: 0,
        synth_base,
        pre_inferred: HashMap::new(),
        value_pipe_lhs_ids: HashSet::new(),
        value_pipe_active_bind: Vec::new(),
        lowered: HashMap::new(),
        tuple_lambdas: HashSet::new(),
        do_local_names: HashMap::new(),
        lambda_params: HashMap::new(),
        mutated_lambda_params: HashSet::new(),
        int_lit_vars: HashSet::new(),
        div_var_uses: Vec::new(),
        vis_constraints: Vec::new(),
        skipped_dup_type_item_ids: HashSet::new(),
        skipped_dup_fn_stmt_ids: HashSet::new(),
        deferred_generic_bounds: Vec::new(),
        eq_sites: Vec::new(),
        ord_sites: Vec::new(),
        fn_tier_checks: Vec::new(),
        explicit_var_types: HashMap::new(),
        inferred_fn_bounds: HashMap::new(),
        impl_method_generics: HashMap::new(),
        generic_call_edges: Vec::new(),
    }
    .whole_program()
}

pub const CORE_PRELUDE_ALWAYS: &[&str] = &[
    "int", "abs", "min", "max", "sign", "isqrt", "divmod", "gcd", "lcm", "clamp", "len", "fail",
];

pub const CORE_PRELUDE_FPU: &[&str] = &["float", "sqrt", "floor", "ceil", "round"];

pub const CORE_PRELUDE_ALLOC: &[&str] = &["str", "list", "set", "range", "repeat"];

pub const STD_PRELUDE: &[&str] = &[
    "print",
    "dbg",
    "tap",
    "sum",
    "prod",
    "sorted",
    "sorted!",
    "reversed",
    "zip",
    "pairs",
    "triples",
    "count_by",
    "group_by",
    "unique",
    "transpose",
    "flatten",
    "find",
    "all",
    "any",
    "mean",
    "median",
    "cumsum",
    "diff",
    "bsearch",
    "windows",
    "chunks",
    "take",
    "drop",
    "enumerate",
    "rle",
    "count",
    "most_common",
    "least_common",
];

pub const AOC_PRELUDE: &[&str] = &[
    "input",
    "Grid",
    "RectIndex",
    "Bits",
    "in_rect",
    "count_in_rect",
    "dot",
    "cross",
    "ccw",
    "perp",
    "is_parallel",
    "is_perp",
    "unit_step",
    "dist",
    "dist2",
    "Rectangle",
    "Rect",
    "Box",
    "bbox",
    "Segment",
    "Ray",
    "ray_through",
    "Line",
    "Circle",
    "Sphere",
    "intersects",
    "intersect",
    "bfs",
    "dfs",
    "path",
    "dijkstra",
    "components",
    "toposort",
    "fixpoint",
    "cycle",
    "crt",
    "solve",
    "extrapolate",
    "DIRS4",
    "DIRS8",
    "NORTH",
    "EAST",
    "SOUTH",
    "WEST",
    "LEFT",
    "RIGHT",
    "FORWARD",
    "BACK",
    "rotate",
    "roll",
    "rotate!",
    "roll!",
    "rotate_to",
    "roll_to",
    "rotate_to!",
    "roll_to!",
    "repeat_to",
    "period",
    "period_len",
    "divisors",
    "permutations",
    "combinations",
    "comb_rep",
    "product",
    "choices",
    "subsets",
    "all_pairs",
    "choose",
    "factorial",
    "bfs_multi",
    "dijkstra_path",
    "dijkstra_best",
    "astar",
    "graph",
    "digraph",
    "wgraph",
    "wdigraph",
    "count_paths",
    "max_clique",
    "merge_intervals",
    "subtract_intervals",
    "covered_len",
    "turn_left",
    "turn_right",
    "turn_back",
    "manhattan",
    "mod_pow",
    "mod_inv",
    "digits",
    "from_digits",
    "shoelace",
    "shoelace2",
];

#[derive(Clone, Debug)]
enum PathTarget {
    ModFn(Scope, String),
    Builtin(String),
}

fn axis_value(name: &str) -> Option<i64> {
    match name {
        "X" => Some(0),
        "Y" => Some(1),
        "Z" => Some(2),
        _ => None,
    }
}

#[derive(Clone, Debug)]
enum ImportedNamespace {
    LocalModule(usize),
    StdRoot,
    StdAoc,
    StdAocAxes,
    StdVis,
    StdFfi,
    CorePtr,
    CoreMmio,
    CoreSyncAtomic,
    CoreNum,
    StdSync,
    RustCrate { root: String, path: Vec<String> },
    CFfi(Vec<String>),
    CppFfi(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TypeOrigin {
    Local(u32),
    Imported(u32),
}

#[derive(Clone, Debug, Default)]
struct ModuleEnv {
    active_builtins: HashSet<String>,
    vis_glob: bool,
    imported_builtins: HashMap<String, String>,
    imported_axes: HashMap<String, i64>,
    imported_fns: HashMap<String, (Scope, String)>,
    imported_consts: HashMap<String, (usize, String)>,
    imported_modules: HashMap<String, ImportedNamespace>,
    imported_types: HashMap<String, TypeEntry>,
    type_origins: HashMap<String, TypeOrigin>,
    exported_fns: HashMap<String, (Scope, String)>,
    exported_consts: HashMap<String, (usize, String)>,
    exported_types: HashMap<String, TypeEntry>,
}

#[derive(Clone, Debug)]
enum TypeEntry {
    VisScene,
    Struct(crate::types::TypeId),
    Enum(crate::types::TypeId),
    Opaque(crate::types::TypeId),
    Alias {
        module_id: usize,
        name: String,
        generics: Vec<String>,
    },
}

struct DeferredGenericBound {
    line: u32,
    callee_scope: Option<Scope>,
    param_name: String,
    concrete: Type,
    explicit_bounds: Vec<String>,
}

#[derive(Clone)]
struct LetBinding {
    scope: Scope,
    name: String,
    prev_defined: bool,
    prev_nonnull: bool,
    break_mark: usize,
    continue_mark: usize,
}

struct Infer<'a> {
    host_properties: &'a [HostProperty],
    needs_aoc_runtime: bool,
    deferred_collection: Option<u32>,
    program: &'a Program,
    opts: &'a CompileOptions,
    modules: &'a [LoadedModule],
    root_local_imports: &'a HashMap<usize, usize>,
    module_envs: HashMap<usize, ModuleEnv>,
    module_constants: HashSet<(usize, String)>,
    resolved_refs: HashMap<usize, ResolvedRef>,
    resolved_call_targets: HashMap<usize, (Scope, String)>,
    struct_defs: HashMap<crate::types::TypeId, StructDefInfo>,
    enum_defs: HashMap<crate::types::TypeId, EnumDefInfo>,
    type_names: HashMap<crate::types::TypeId, String>,
    type_aliases: HashMap<(usize, String), (Vec<String>, Type)>,
    fn_sigs: HashMap<(Scope, String), ResolvedFnSig>,
    impl_methods: HashMap<(crate::types::TypeId, String), (Scope, String)>,
    impl_targets: HashMap<usize, crate::types::TypeId>,
    next_type_id: crate::types::TypeId,
    unsafe_calls: HashSet<usize>,
    unsafe_fns: HashSet<(Scope, String)>,
    extern_blocks: Vec<ExternBlock>,
    int_lit_exprs: Vec<(u32, Option<u32>, Type, bool, u128, bool)>,
    typed_assign_vars: HashMap<usize, String>,
    lambda_has_capture: HashMap<Scope, bool>,
    lambda_rets: HashMap<Scope, Type>,
    let_scopes: Vec<Vec<LetBinding>>,
    table: TypeTable,
    /// Результат предыдущего прохода: в первом проходе его нет.
    previous: Option<&'a Analysis>,
    errors: Vec<CompileError>,
    expr_types: HashMap<usize, Type>,
    vars: HashMap<(Scope, String), Type>,
    var_lines: HashMap<(Scope, String), u32>,
    functions: HashMap<(Scope, String), FnInfo>,
    fn_lines: HashMap<(Scope, String), u32>,
    /// Имена, которым функция присваивает: они локальны, даже если есть такая общая переменная.
    fn_locals: HashMap<Scope, HashSet<String>>,
    /// Параметры функций пользователя (для проверки затенения констант).
    fn_params: HashMap<Scope, HashSet<String>>,
    /// Константы, объявленные в секции `const`.
    pub(super) constants: BTreeSet<String>,
    /// Первое объявление каждой константы, включая повторные посещения при анализе циклов.
    const_declarations: HashMap<String, usize>,
    /// Идёт разбор тела секции `const`.
    pub(super) building_const: bool,
    unwrapped: Vec<usize>,
    common_reads: HashMap<Scope, BTreeSet<String>>,
    call_edges: HashSet<(Scope, Scope)>,
    common_calls: HashMap<usize, (u32, Scope, HashSet<String>)>,
    null_inner: HashMap<(Scope, String), Type>,
    names: HashMap<usize, String>,
    diverging_loops: HashSet<usize>,
    loop_vars: HashMap<usize, Vec<String>>,
    loop_elements: HashMap<usize, Type>,
    comp_clauses: HashMap<usize, Vec<(Vec<String>, Type)>>,
    cond_vars: HashMap<(usize, usize), Vec<String>>,
    cond_payloads: HashMap<(usize, usize), Type>,
    match_stmt_vars: HashMap<(usize, usize), HashMap<String, String>>,
    match_expr_vars: HashMap<(usize, usize), HashMap<String, String>>,
    parsed_templates: HashMap<usize, Vec<crate::template::TemplatePart>>,
    mutated: HashSet<(Scope, String)>,
    mutated_exprs: HashMap<usize, String>,
    mutated_where: HashMap<Scope, BTreeSet<String>>,
    common_rebound_by_fns: HashSet<String>,
    lambda_roots: HashMap<Scope, Scope>,
    /// Счётчик затеняющих связываний.
    shadow_counter: usize,
    /// Использования типа элемента списка встроенной функцией: строка, тип элемента, имя функции.
    element_uses: Vec<(u32, Type, String)>,
    /// Первый проход: аргумент-имя связывается с параметром в конце прохода, когда его тип решён
    /// (и «может отсутствовать» снято: проверку уточнят следующие проходы).
    pending_args: Vec<(Type, Type, u32, Option<u32>, bool)>,
    /// Переменные цикла `for`: тип переменной и тип элемента связываются в конце прохода,
    /// причём присваивание внутри тела (`x = f(x)`) делает необязательной переменную, а не элемент.
    loop_bindings: Vec<(Type, Type, u32)>,
    /// Состояния на входе в `break` для каждого вложенного цикла.
    break_states: Vec<Vec<FlowState>>,
    /// Состояния на входе в `continue` для каждого вложенного цикла.
    continue_states: Vec<Vec<FlowState>>,
    /// Захваченные «может отсутствовать» имена стрелочной функции — по номеру выражения.
    lambda_captures: HashMap<usize, BTreeSet<String>>,
    /// Стрелочные функции, присвоенные переменной: по области и имени.
    lambda_of_var: HashMap<(Scope, String), BTreeSet<usize>>,
    /// Сохранённые стрелочные функции (по номеру выражения): захватывают копии внешних переменных.
    stored_lambdas: std::collections::HashSet<usize>,
    /// Номера выражений-имён, где опциональное значение обрабатывается как `Option` (`!`, `??`, `match`).
    null_handled_uses: HashSet<usize>,
    /// Действующие затеняющие связывания: по области видимости и имени источника — стек внутренних имён.
    bindings: HashMap<(Scope, String), Vec<String>>,
    /// Область, в которой записана стрелочная функция: по её собственной области.
    lambda_parents: HashMap<Scope, Scope>,
    /// Места, где тип должен подходить на роль ключа словаря или элемента множества.
    key_sites: Vec<(u32, Type)>,
    /// Места, где значения типа сравниваются на равенство или порядок.
    pub(super) cmp_sites: Vec<(u32, Type)>,
    /// Элементы списков в вызовах `join`: при `strict = true` (`sep.join(xs)`) допустимы только `Str` и `Char`,
    /// при `strict = false` (`xs.join([sep])`) допустимы любые отображаемые типы (кроме функций); пустой список по умолчанию `Str`.
    pub(super) join_sites: Vec<(u32, Type, bool)>,
    /// Функции, в которых есть `return` со значением: остальные возвращают «отсутствие значения».
    value_returns: HashSet<(Scope, String)>,
    /// Отложенные ограничения «тип использования равен типу без „может отсутствовать"».
    pending_strip: Vec<(Type, Type, u32)>,
    loop_depth: usize,
    /// Вложенность блоков: функция определяется только при вложенности 0.
    block_depth: usize,
    /// База для детерминированных синтетических `Expr::id` (выше всех исходных узлов AST).
    synth_base: usize,
    /// Уже выведенные типы левых операндов `Pipe`, чтобы избежать повторного обхода при понижении.
    pre_inferred: HashMap<usize, Type>,
    /// `Expr::id` левых операндов активных шагов `|>` (для подсказки заменить `|>` на `|>>`).
    pub(super) value_pipe_lhs_ids: HashSet<usize>,
    /// Стек флагов «активная привязка `it` происходит из обычного `|>` (не `|?>`)».
    pub(super) value_pipe_active_bind: Vec<bool>,
    /// Пониженные выражения конвейеров и UFCS-коллбэков.
    pub(super) lowered: HashMap<usize, Expr>,
    /// Номера лямбд с автораспаковкой кортежа в одноаргументном слоте.
    pub(super) tuple_lambdas: HashSet<usize>,
    /// Переменные, которым хотя бы раз присваивался чистый целый литерал (`Flex::IntLit`).
    int_lit_vars: HashSet<(Scope, String)>,
    /// Использование переменных в `/` или `%` без явного дробного операнда (для предупреждения Б7).
    pub(super) div_var_uses: Vec<DivVarUse>,
    pub(super) do_local_names: HashMap<usize, Vec<String>>,
    pub(super) lambda_params: HashMap<Scope, HashSet<String>>,
    pub(super) mutated_lambda_params: HashSet<(Scope, String)>,
    pub(super) vis_constraints: Vec<vis::VisConstraint>,
    skipped_dup_type_item_ids: HashSet<usize>,
    skipped_dup_fn_stmt_ids: HashSet<usize>,
    /// Отложенные проверки ограничений обобщённых вызовов.
    deferred_generic_bounds: Vec<DeferredGenericBound>,
    /// Места, где значения сравниваются на равенство (`==`, `!=`, `in list`, `index`, `find`, `remove`, `count`).
    pub(super) eq_sites: Vec<(u32, Type)>,
    /// Места, где значения сравниваются на порядок (`<`, `<=`, `>`, `>=`).
    pub(super) ord_sites: Vec<(u32, Type)>,
    /// Отложенные направленные проверки приведения уровней функций `(line, expected, actual, is_literal_lambda)`.
    pub(super) fn_tier_checks: Vec<(u32, Type, Type, bool)>,
    /// Явные аннотации типов переменных из `TypedAssign` (`x: T = ...`), чтобы не терять фиксированный `FuncTier`.
    explicit_var_types: HashMap<(Scope, String), Type>,
    /// Выведенные ограничения обобщённых параметров по телу функции/метода.
    inferred_fn_bounds: HashMap<Scope, HashMap<String, Vec<String>>>,
    /// Параметры дженериков блока `impl <...>` для каждого метода.
    impl_method_generics: HashMap<(Scope, String), Vec<GenericParam>>,
    /// Обобщённые рёбра вызовов `(caller_body_scope, callee_body_scope, callee_param, arg_ty)`.
    generic_call_edges: Vec<(Scope, Scope, String, Type)>,
}

pub(super) struct DivVarUse {
    key: (Scope, String),
    shown: String,
    op: BinOp,
    line: u32,
    col: Option<u32>,
}

fn is_pure_int_lit(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Int { .. } => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Int { .. }),
        _ => false,
    }
}

fn is_explicit_float_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Float(_) => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Float(_)),
        ExprKind::Call { func, .. } => {
            matches!(&func.kind, ExprKind::Name(n) if n == "float")
        }
        _ => false,
    }
}

/// Переменная, упомянутая в сообщении о типах.
struct Variable {
    name: String,
    /// Строка, где переменная получила тип.
    defined: u32,
    ty: String,
    /// Параметр функции пользователя или стрелочной функции: имя владельца.
    parameter: Option<String>,
}

/// Условие всегда истинно: `while true:` или `while 1:` — выход только по `break`.
pub(crate) fn always_true(cond: &Cond) -> bool {
    match cond {
        Cond::Expr(expr) => match &expr.kind {
            ExprKind::Bool(true) => true,
            ExprKind::Int { mag, .. } => *mag != 0,
            _ => false,
        },
        Cond::Let { .. } => false,
    }
}

/// Имя переменной для сообщений: без суффикса затеняющего связывания.
fn shown_name(internal: &str) -> &str {
    internal.split('#').next().unwrap_or(internal)
}

/// Внутреннее имя в Rust: затенённое `x#3` становится `scoped_3_x`.
pub fn rust_ident(internal: &str) -> String {
    match internal.split_once('#') {
        Some((base, number)) => format!("scoped_{number}_{base}"),
        None => format!("v_{internal}"),
    }
}

/// Область стрелочной функции: имя начинается с «λ», такое имя пользователь дать не может.
pub fn is_lambda(scope: &Scope) -> bool {
    matches!(
        scope,
        Scope::Fn { name, .. } | Scope::ModFn { name, .. } if name.starts_with('λ')
    )
}

fn scope_fn_name(scope: &Scope) -> Option<&str> {
    match scope {
        Scope::Fn { name, .. } | Scope::ModFn { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

fn ty_hint_to_type(hint: &str) -> Option<Type> {
    match hint.trim() {
        "int" | "i64" => Some(Type::Int),
        "i8" => Some(Type::I8),
        "i16" => Some(Type::I16),
        "i32" => Some(Type::I32),
        "i128" => Some(Type::I128),
        "isize" => Some(Type::Isize),
        "u8" => Some(Type::U8),
        "u16" => Some(Type::U16),
        "u32" => Some(Type::U32),
        "u64" => Some(Type::U64),
        "u128" => Some(Type::U128),
        "usize" => Some(Type::Usize),
        "float" | "f64" => Some(Type::Float),
        "f32" => Some(Type::F32),
        "bool" => Some(Type::Bool),
        "char" => Some(Type::Char),
        "str" => Some(Type::Str),
        "Bytes" => Some(Type::Bytes),
        "&str" => Some(Type::StrSlice),
        "VisScene" => Some(Type::VisScene),
        "()" => Some(Type::Unit),
        _ => None,
    }
}

fn nonzero_inner_type(path: &str) -> Option<Type> {
    let tail = path.rsplit("::").next().unwrap_or(path);
    match tail {
        "NonZeroU8" => Some(Type::U8),
        "NonZeroU16" => Some(Type::U16),
        "NonZeroU32" => Some(Type::U32),
        "NonZeroU64" => Some(Type::U64),
        "NonZeroU128" => Some(Type::U128),
        "NonZeroUsize" => Some(Type::Usize),
        "NonZeroI8" => Some(Type::I8),
        "NonZeroI16" => Some(Type::I16),
        "NonZeroI32" => Some(Type::I32),
        "NonZeroI64" => Some(Type::Int),
        "NonZeroI128" => Some(Type::I128),
        "NonZeroIsize" => Some(Type::Isize),
        _ => None,
    }
}

fn section_name(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::Const => "const",
        SectionKind::Common => "common",
        SectionKind::Part1 => "part1",
        SectionKind::Part2 => "part2",
    }
}

fn check_sections(program: &Program) -> Result<(), String> {
    let mut seen = HashSet::new();
    for section in &program.sections {
        if !seen.insert(section.kind) {
            return Err(format!("секция {} повторяется", section_name(section.kind)));
        }
    }
    let has_const = program.section(SectionKind::Const).is_some();
    let const_first = program.sections.first().map(|s| s.kind) == Some(SectionKind::Const);
    if has_const && !const_first {
        return Err("секция const должна стоять первой".to_string());
    }
    if let Some(common_pos) = program
        .sections
        .iter()
        .position(|s| s.kind == SectionKind::Common)
    {
        let expected = usize::from(has_const);
        if common_pos != expected {
            return Err(if has_const {
                "секция common должна стоять сразу после const".to_string()
            } else {
                "секция common должна стоять первой".to_string()
            });
        }
    }
    if program.section(SectionKind::Part1).is_none()
        && program.section(SectionKind::Part2).is_none()
    {
        return Err("нужна хотя бы одна секция part1 или part2".to_string());
    }
    Ok(())
}

/// Имена, которым присваивается внутри тела (включая `+=` и т. п.).
pub(crate) fn assigned_names(stmts: &[Stmt]) -> HashSet<String> {
    collect_assigned_names(stmts, true, false)
}

/// Имена, которым непосредственно присваивается (`=` или `x: T =`) внутри тела:
/// для функции это её локальные переменные; составное присваивание (`c += 1`) само по себе
/// не создаёт локальную переменную, чтобы можно было обновлять общие переменные `common`.
pub(crate) fn direct_assigned_names(stmts: &[Stmt]) -> HashSet<String> {
    collect_assigned_names(stmts, false, false)
}

/// Имена параметров/внешних переменных, которым присваивается в теле без предшествующего `let`-затенения.
pub(crate) fn reassigned_param_names(stmts: &[Stmt]) -> HashSet<String> {
    collect_assigned_names(stmts, true, true)
}

/// Имена локальных переменных функции (без `let`-объявлений и без `+=`).
pub(crate) fn direct_non_let_assigned_names(stmts: &[Stmt]) -> HashSet<String> {
    collect_assigned_names(stmts, false, true)
}

fn collect_assigned_names(stmts: &[Stmt], include_aug: bool, exclude_let: bool) -> HashSet<String> {
    fn pattern_names(pattern: &Pattern, out: &mut HashSet<String>) {
        match pattern {
            Pattern::Wild => {}
            Pattern::Name(n) => {
                out.insert(n.clone());
            }
            Pattern::Tuple { parts, .. } => parts.iter().for_each(|p| pattern_names(p, out)),
        }
    }
    fn match_pat_names(pat: &MatchPat, out: &mut HashSet<String>) {
        match pat {
            MatchPat::Name(n) => {
                out.insert(n.clone());
            }
            MatchPat::Tuple(ps) | MatchPat::Or(ps) => {
                ps.iter().for_each(|p| match_pat_names(p, out))
            }
            MatchPat::List { prefix, rest } => {
                prefix.iter().for_each(|p| match_pat_names(p, out));
                if let Some(r) = rest {
                    match_pat_names(r, out);
                }
            }
            MatchPat::Parse { inner, .. } => {
                if let Some(p) = inner {
                    match_pat_names(p, out);
                }
            }
            MatchPat::Variant { args, .. } => {
                for a in args {
                    match_pat_names(a, out);
                }
            }
            MatchPat::Struct { fields, .. } => {
                for (_, p) in fields {
                    match_pat_names(p, out);
                }
            }
            MatchPat::Wild
            | MatchPat::Int(_)
            | MatchPat::Float(_)
            | MatchPat::Bool(_)
            | MatchPat::Str(_)
            | MatchPat::Null
            | MatchPat::Range { .. } => {}
        }
    }
    fn target_names(expr: &Expr, out: &mut HashSet<String>) {
        match &expr.kind {
            ExprKind::Name(n) if n != "_" => {
                out.insert(n.clone());
            }
            ExprKind::Tuple(parts) => parts.iter().for_each(|p| target_names(p, out)),
            _ => {}
        }
    }
    fn walk(
        stmts: &[Stmt],
        include_aug: bool,
        exclude_let: bool,
        inherited_let: &HashSet<String>,
        out: &mut HashSet<String>,
    ) {
        let mut let_bound = inherited_let.clone();
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Unsafe { body } => {
                    walk(body, include_aug, exclude_let, &let_bound, out);
                }
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    walk(body, include_aug, exclude_let, &let_bound, out);
                    if let Some(alt) = otherwise {
                        walk(alt, include_aug, exclude_let, &let_bound, out);
                    }
                }
                StmtKind::Assign { targets, .. } => {
                    let mut tnames = HashSet::new();
                    targets.iter().for_each(|t| target_names(t, &mut tnames));
                    for name in tnames {
                        if !let_bound.contains(&name) {
                            out.insert(name);
                        }
                    }
                }
                StmtKind::TypedAssign { name, is_let, .. } if name != "_" => {
                    if exclude_let && *is_let {
                        let_bound.insert(name.clone());
                    } else if !let_bound.contains(name) {
                        out.insert(name.clone());
                    }
                }
                StmtKind::AugAssign { target, .. } if include_aug => {
                    let mut tnames = HashSet::new();
                    target_names(target, &mut tnames);
                    for name in tnames {
                        if !let_bound.contains(&name) {
                            out.insert(name);
                        }
                    }
                }
                StmtKind::For { pattern, body, .. } => {
                    let mut bound = HashSet::new();
                    pattern_names(pattern, &mut bound);
                    let mut assigned = HashSet::new();
                    walk(body, include_aug, exclude_let, &let_bound, &mut assigned);
                    out.extend(assigned.difference(&bound).cloned());
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        match cond {
                            Cond::Expr(_) => {
                                walk(body, include_aug, exclude_let, &let_bound, out);
                            }
                            Cond::Let { pattern, .. } => {
                                let mut bound = HashSet::new();
                                pattern_names(pattern, &mut bound);
                                let mut assigned = HashSet::new();
                                walk(body, include_aug, exclude_let, &let_bound, &mut assigned);
                                out.extend(assigned.difference(&bound).cloned());
                            }
                        }
                    }
                    otherwise
                        .iter()
                        .for_each(|body| walk(body, include_aug, exclude_let, &let_bound, out));
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        let mut pat_bound = HashSet::new();
                        match_pat_names(&arm.pat, &mut pat_bound);
                        let mut arm_assigned = HashSet::new();
                        walk(
                            &arm.body,
                            include_aug,
                            exclude_let,
                            &let_bound,
                            &mut arm_assigned,
                        );
                        for name in arm_assigned {
                            if !pat_bound.contains(&name) {
                                out.insert(name);
                            }
                        }
                    }
                }
                StmtKind::While { cond, body } => match cond {
                    Cond::Expr(_) => walk(body, include_aug, exclude_let, &let_bound, out),
                    Cond::Let { pattern, .. } => {
                        let mut bound = HashSet::new();
                        pattern_names(pattern, &mut bound);
                        let mut assigned = HashSet::new();
                        walk(body, include_aug, exclude_let, &let_bound, &mut assigned);
                        out.extend(assigned.difference(&bound).cloned());
                    }
                },
                StmtKind::FnDef { body, .. } => {
                    walk(body, include_aug, exclude_let, &let_bound, out);
                }
                _ => {}
            }
        }
    }
    let mut names = HashSet::new();
    let empty_let = HashSet::new();
    walk(stmts, include_aug, exclude_let, &empty_let, &mut names);
    names
}

/// Присваивания вида `x = y` (одно имя другому): область видимости, куда и откуда.
fn alias_assignments(program: &Program) -> Vec<(Scope, String, String)> {
    fn walk(scope: &Scope, stmts: &[Stmt], out: &mut Vec<(Scope, String, String)>) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, value } => {
                    if let [target] = targets.as_slice()
                        && let (ExprKind::Name(to), ExprKind::Name(from)) =
                            (&target.kind, &value.kind)
                        && to != "_"
                    {
                        out.push((scope.clone(), to.clone(), from.clone()));
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (_, body) in arms {
                        walk(scope, body, out);
                    }
                    otherwise.iter().for_each(|body| walk(scope, body, out));
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        walk(scope, &arm.body, out);
                    }
                }
                StmtKind::While { body, .. } | StmtKind::For { body, .. } => walk(scope, body, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for section in &program.sections {
        let scope = Scope::from_section(section.kind);
        walk(&scope, &section.body, &mut out);
        for stmt in &section.body {
            if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                walk(
                    &Scope::Fn {
                        section: section.kind,
                        name: name.clone(),
                    },
                    body,
                    &mut out,
                );
            }
        }
    }
    out
}

/// Расстояние между словами — для подсказки «может, …?».
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let replace = previous[j] + usize::from(ca != *cb);
            current.push(replace.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}

/// Переводит внутреннее сообщение унификации в подсказку для решающего.
/// Встречается ли функция-значение внутри типа.
pub(super) fn contains_func(ty: &Type) -> bool {
    match ty {
        Type::Func { .. } => true,
        Type::List(item)
        | Type::Set(item)
        | Type::Opt(item)
        | Type::Slice { elem: item, .. }
        | Type::Array { elem: item, .. }
        | Type::Ptr { inner: item, .. }
        | Type::NonNull(item)
        | Type::Future(item) => contains_func(item),
        Type::Dict(key, value) | Type::Result(key, value) => {
            contains_func(key) || contains_func(value)
        }
        Type::Tuple(items) => items.iter().any(contains_func),
        Type::Struct { args, .. } | Type::Enum { args, .. } | Type::ForeignRust { args, .. } => {
            args.iter().any(contains_func)
        }
        _ => false,
    }
}

fn collect_free_tvars(ty: &Type, out: &mut HashSet<crate::types::TVar>) {
    match ty {
        Type::Var(v) => {
            out.insert(*v);
        }
        Type::List(item)
        | Type::Set(item)
        | Type::Opt(item)
        | Type::Slice { elem: item, .. }
        | Type::Array { elem: item, .. }
        | Type::Ptr { inner: item, .. }
        | Type::NonNull(item)
        | Type::Future(item) => {
            collect_free_tvars(item, out);
        }
        Type::Dict(k, v) | Type::Result(k, v) => {
            collect_free_tvars(k, out);
            collect_free_tvars(v, out);
        }
        Type::Tuple(items)
        | Type::Struct { args: items, .. }
        | Type::Enum { args: items, .. }
        | Type::ForeignRust { args: items, .. } => {
            for item in items {
                collect_free_tvars(item, out);
            }
        }
        Type::Func {
            params: ps, ret: r, ..
        } => {
            for p in ps {
                collect_free_tvars(p, out);
            }
            collect_free_tvars(r, out);
        }
        _ => {}
    }
}

fn unresolved_func_sig(ty: &Type) -> bool {
    let mut vars = HashSet::new();
    collect_free_tvars(ty, &mut vars);
    !vars.is_empty()
}

fn friendly(message: &str) -> String {
    if message.contains(" или null") {
        "значение может оказаться null: проверьте его на null до использования".to_string()
    } else {
        message.to_string()
    }
}

impl<'a> Infer<'a> {
    // ---------------------------------------------------------------- программа

    fn whole_program(mut self) -> (Analysis, Vec<CompileError>) {
        // 1. Формирование окружений импортов и регистрация номинальных типов (модули уже в топологическом порядке)
        for m in self.modules {
            let local_map: HashMap<usize, usize> = m
                .local_imports
                .iter()
                .map(|r| (r.decl_index, r.target_module_id))
                .collect();
            let mut env = self.build_module_env(m.id, m.profile, &m.program, &local_map);
            self.register_module_types(m.id, &m.program, &mut env);
            self.module_envs.insert(m.id, env);
        }
        let mut root_env = self.build_module_env(
            ROOT_MODULE_ID,
            self.opts.profile,
            self.program,
            self.root_local_imports,
        );
        self.register_module_types(ROOT_MODULE_ID, self.program, &mut root_env);
        self.module_envs.insert(ROOT_MODULE_ID, root_env);

        // 2. Разрешение полей структур/вариантов enum и псевдонимов типов после регистрации всех имён
        for m in self.modules {
            self.resolve_module_type_bodies(m.id, &m.program);
        }
        self.resolve_module_type_bodies(ROOT_MODULE_ID, self.program);

        // 2б. Проверка рекурсивных типов бесконечного размера (прямая и взаимная рекурсия по значению)
        for m in self.modules {
            self.check_recursive_value_types(m.id, &m.program);
        }
        self.check_recursive_value_types(ROOT_MODULE_ID, self.program);

        // 3. Регистрация функций и методов impl импортированных модулей
        for m in self.modules {
            self.register_module_functions(m.id, &m.program);
        }

        // 4. Типизация импортированных модулей в изолированных пространствах Scope::Module(m.id)
        for m in self.modules {
            self.analyze_module_program(m.id, &m.program);
        }

        // 5. Типизация корневого модуля / секций AoC
        match self.opts.profile {
            CompileProfile::Aoc => {
                self.register_module_functions(ROOT_MODULE_ID, self.program);
                self.analyze_module_items_only(ROOT_MODULE_ID, self.program);
                if let Err(message) = check_sections(self.program) {
                    self.errors.push(CompileError::new(1, message));
                    return self.finish();
                }
                for section in &self.program.sections {
                    for stmt in &section.body {
                        if let StmtKind::FnDef { name, params, .. } = &stmt.kind {
                            if section.kind == SectionKind::Const {
                                self.errors.push(CompileError::new(
                                    stmt.line,
                                    "функции нельзя объявлять в секции const: перенесите в common, part1 или part2",
                                ));
                                continue;
                            }
                            let key = (Scope::from_section(section.kind), name.clone());
                            if self.functions.contains_key(&key) {
                                let where_ = section_name(section.kind);
                                let msg = match self.fn_lines.get(&key).copied() {
                                    Some(first) => format!(
                                        "функция «{name}» уже определена в секции {where_} (строка {first})"
                                    ),
                                    None => {
                                        format!("функция «{name}» уже определена в секции {where_}")
                                    }
                                };
                                self.errors.push(CompileError::new(stmt.line, msg));
                                self.skipped_dup_fn_stmt_ids.insert(stmt.id);
                                continue;
                            }
                            let (types, ret, may_return_null) = self.init_fn_signature(
                                ROOT_MODULE_ID,
                                self.program,
                                false,
                                name,
                                stmt.id,
                                stmt.line,
                                params,
                                None,
                            );
                            let info = FnInfo {
                                params: types,
                                ret,
                                may_return_null,
                            };
                            self.functions.insert(key.clone(), info);
                            self.fn_lines.insert(key, stmt.line);
                        }
                    }
                }
                let mut common_state = FlowState::default();
                if let Some(consts) = self.program.section(SectionKind::Const) {
                    self.building_const = true;
                    self.block_inner(&Scope::Common, &consts.body, &mut common_state);
                    self.building_const = false;
                }
                if let Some(common) = self.program.section(SectionKind::Common) {
                    self.block_inner(&Scope::Common, &common.body, &mut common_state);
                }
                for (owner, index) in self.function_defs() {
                    self.function_body(&owner, index, &common_state);
                }
                for kind in [SectionKind::Part1, SectionKind::Part2] {
                    if let Some(part) = self.program.section(kind) {
                        let scope = Scope::Part(kind);
                        let mut state = FlowState::default();
                        for common in self.common_names() {
                            if !common_state.defined.contains(&common) {
                                continue;
                            }
                            if !self.common_is_optional(&common)
                                || common_state.nonnull.contains(&common)
                            {
                                state.nonnull.insert(common.clone());
                            }
                            state.defined.insert(common);
                        }
                        self.block_inner(&scope, &part.body, &mut state);
                    }
                }
            }
            CompileProfile::Core | CompileProfile::NoStd => {
                self.register_module_functions(ROOT_MODULE_ID, self.program);
                self.analyze_module_program(ROOT_MODULE_ID, self.program);
            }
        }
        self.finish()
    }

    fn build_module_env(
        &mut self,
        module_id: usize,
        profile: CompileProfile,
        program: &Program,
        local_imports: &HashMap<usize, usize>,
    ) -> ModuleEnv {
        let mut env = ModuleEnv::default();
        for &b in CORE_PRELUDE_ALWAYS {
            env.active_builtins.insert(b.to_string());
        }
        if !self.opts.fpu_forbid {
            for &b in CORE_PRELUDE_FPU {
                env.active_builtins.insert(b.to_string());
            }
        }
        if self.opts.alloc {
            for &b in CORE_PRELUDE_ALLOC {
                env.active_builtins.insert(b.to_string());
            }
        }
        if profile != CompileProfile::NoStd {
            if !self.opts.fpu_forbid {
                env.active_builtins
                    .extend(crate::math::NAMES.iter().map(|s| s.to_string()));
            }
            for &b in STD_PRELUDE {
                env.active_builtins.insert(b.to_string());
            }
        }
        if profile == CompileProfile::Aoc {
            for &b in AOC_PRELUDE {
                env.active_builtins.insert(b.to_string());
            }
        }

        // Собственные определения модуля (для экспорта)
        for item in &program.items {
            match item {
                TopItem::Const(c) if c.is_pub => {
                    env.exported_consts
                        .insert(c.name.clone(), (module_id, c.name.clone()));
                }
                TopItem::Fn { is_pub, stmt } if *is_pub => {
                    if let StmtKind::FnDef { name, .. } = &stmt.kind {
                        env.exported_fns
                            .insert(name.clone(), (Scope::Module(module_id), name.clone()));
                    }
                }
                TopItem::Const(_)
                | TopItem::Fn { .. }
                | TopItem::Struct(_)
                | TopItem::Union(_)
                | TopItem::Bitfield(_)
                | TopItem::Enum(_)
                | TopItem::Impl(_)
                | TopItem::TypeAlias(_)
                | TopItem::Extern(_)
                | TopItem::When(_)
                | TopItem::Test(_) => {}
            }
        }

        for (idx, decl) in program.imports.iter().enumerate() {
            match &decl.root {
                ImportRoot::Local(rel) => {
                    let Some(&target_id) = local_imports.get(&idx) else {
                        self.errors.push(CompileError::with_col(
                            decl.line,
                            decl.col,
                            format!("локальный модуль «{rel}» не был загружен"),
                        ));
                        continue;
                    };
                    let target_env = self
                        .module_envs
                        .get(&target_id)
                        .cloned()
                        .unwrap_or_default();
                    let default_alias = || -> String {
                        let base = rel.trim_end_matches('/').trim_end_matches(".aoc");
                        base.rsplit('/').next().unwrap_or("mod").to_string()
                    };
                    match &decl.spec {
                        ImportSpec::Module { alias } => {
                            let name = alias.clone().unwrap_or_else(default_alias);
                            env.imported_modules
                                .insert(name, ImportedNamespace::LocalModule(target_id));
                        }
                        ImportSpec::Glob => {
                            for (k, v) in &target_env.exported_fns {
                                env.imported_fns.insert(k.clone(), v.clone());
                                if decl.is_pub {
                                    env.exported_fns.insert(k.clone(), v.clone());
                                }
                            }
                            for (k, v) in &target_env.exported_consts {
                                env.imported_consts.insert(k.clone(), v.clone());
                                if decl.is_pub {
                                    env.exported_consts.insert(k.clone(), v.clone());
                                }
                            }
                            for (k, v) in &target_env.exported_types {
                                env.imported_types.insert(k.clone(), v.clone());
                                env.type_origins
                                    .entry(k.clone())
                                    .or_insert(TypeOrigin::Imported(decl.line));
                                if decl.is_pub {
                                    env.exported_types.insert(k.clone(), v.clone());
                                }
                            }
                        }
                        ImportSpec::Items(items) => {
                            for item in items {
                                let Some(orig) = item.path.last() else {
                                    continue;
                                };
                                let bind_as = item.alias.as_deref().unwrap_or(orig).to_string();
                                if let Some(fn_ref) = target_env.exported_fns.get(orig) {
                                    env.imported_fns.insert(bind_as.clone(), fn_ref.clone());
                                    if decl.is_pub {
                                        env.exported_fns.insert(bind_as, fn_ref.clone());
                                    }
                                } else if let Some(c_ref) = target_env.exported_consts.get(orig) {
                                    env.imported_consts.insert(bind_as.clone(), c_ref.clone());
                                    if decl.is_pub {
                                        env.exported_consts.insert(bind_as, c_ref.clone());
                                    }
                                } else if let Some(t_ref) = target_env.exported_types.get(orig) {
                                    env.imported_types.insert(bind_as.clone(), t_ref.clone());
                                    env.type_origins
                                        .entry(bind_as.clone())
                                        .or_insert(TypeOrigin::Imported(decl.line));
                                    if decl.is_pub {
                                        env.exported_types.insert(bind_as, t_ref.clone());
                                    }
                                } else {
                                    self.errors.push(CompileError::with_col(
                                        decl.line,
                                        decl.col,
                                        format!("в модуле «{rel}» не найдено имя «{orig}»"),
                                    ));
                                }
                            }
                        }
                    }
                }
                ImportRoot::Package(pkg) => {
                    self.resolve_package_import(decl, profile, pkg, &mut env);
                }
            }
        }
        env
    }

    fn resolve_package_import(
        &mut self,
        decl: &ImportDecl,
        profile: CompileProfile,
        pkg: &str,
        env: &mut ModuleEnv,
    ) {
        if pkg == "vis" {
            let segs: Vec<&str> = decl.sub_path.iter().map(String::as_str).collect();
            self.resolve_vis_import(decl, profile, &segs, env);
            return;
        }
        if pkg == "rust" || pkg == "c" || pkg == "cpp" {
            let ns_for = |root: &str, path: Vec<String>| match pkg {
                "rust" => ImportedNamespace::RustCrate {
                    root: root.to_string(),
                    path,
                },
                "c" => ImportedNamespace::CFfi(path),
                "cpp" => ImportedNamespace::CppFfi(path),
                _ => unreachable!(),
            };
            let root = decl
                .sub_path
                .first()
                .cloned()
                .unwrap_or_else(|| pkg.to_string());
            let tail = if decl.sub_path.len() > 1 {
                decl.sub_path[1..].to_vec()
            } else {
                Vec::new()
            };
            match &decl.spec {
                ImportSpec::Module { alias } => {
                    let bind = alias.clone().unwrap_or_else(|| {
                        decl.sub_path
                            .last()
                            .cloned()
                            .unwrap_or_else(|| pkg.to_string())
                    });
                    env.imported_modules.insert(bind, ns_for(&root, tail));
                }
                ImportSpec::Glob => {
                    env.imported_modules
                        .insert(root.clone(), ns_for(&root, tail));
                }
                ImportSpec::Items(items) => {
                    for it in items {
                        let Some(orig) = it.path.last() else {
                            continue;
                        };
                        let bind = it.alias.as_deref().unwrap_or(orig).to_string();
                        let mut full = tail.clone();
                        full.extend(it.path.iter().cloned());
                        env.imported_modules.insert(bind, ns_for(&root, full));
                    }
                }
            }
            return;
        }
        if pkg != "std" && pkg != "core" {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                format!("внешний пакет «{pkg}» не поддерживается"),
            ));
            return;
        }
        let segs: Vec<&str> = decl.sub_path.iter().map(String::as_str).collect();
        if pkg == "std" && segs.first() == Some(&"aoc") {
            if self.opts.profile == CompileProfile::NoStd {
                self.error(decl.line, "модуль std::aoc недоступен в профиле no_std");
                return;
            }
            self.needs_aoc_runtime = true;
        }
        match (pkg, segs.as_slice(), &decl.spec) {
            ("std" | "core", ["ffi"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "ffi".to_string());
                env.imported_modules.insert(name, ImportedNamespace::StdFfi);
            }
            ("std" | "core", ["ffi"], ImportSpec::Glob | ImportSpec::Items(_)) => {
                env.imported_modules
                    .insert("ffi".to_string(), ImportedNamespace::StdFfi);
            }
            ("std" | "core", ["ptr"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "ptr".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::CorePtr);
            }
            ("std" | "core", ["ptr"], ImportSpec::Glob | ImportSpec::Items(_)) => {
                env.imported_modules
                    .insert("ptr".to_string(), ImportedNamespace::CorePtr);
            }
            ("std" | "core", ["mmio"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "mmio".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::CoreMmio);
            }
            ("std" | "core", ["mmio"], ImportSpec::Glob) => {
                env.imported_modules
                    .insert("mmio".to_string(), ImportedNamespace::CoreMmio);
                for item in [
                    "MmioReg",
                    "ReadOnly",
                    "WriteOnly",
                    "ReadWrite",
                    "Ordering",
                    "fence",
                    "compiler_fence",
                    "kernel_fpu_begin",
                    "kernel_fpu_end",
                ] {
                    env.imported_modules.insert(
                        item.to_string(),
                        ImportedNamespace::RustCrate {
                            root: "aoclang_rt_core".to_string(),
                            path: vec!["mmio".to_string(), item.to_string()],
                        },
                    );
                }
            }
            ("std" | "core", ["mmio"], ImportSpec::Items(items)) => {
                for item in items {
                    let Some(orig) = item.path.last() else {
                        continue;
                    };
                    let bind = item.alias.as_deref().unwrap_or(orig).to_string();
                    let mut path = vec!["mmio".to_string()];
                    path.extend(item.path.iter().cloned());
                    env.imported_modules.insert(
                        bind,
                        ImportedNamespace::RustCrate {
                            root: "aoclang_rt_core".to_string(),
                            path,
                        },
                    );
                }
            }
            ("std" | "core", ["mmio", item], ImportSpec::Module { alias }) => {
                let bind = alias.clone().unwrap_or_else(|| (*item).to_string());
                env.imported_modules.insert(
                    bind,
                    ImportedNamespace::RustCrate {
                        root: "aoclang_rt_core".to_string(),
                        path: vec!["mmio".to_string(), (*item).to_string()],
                    },
                );
            }
            ("std" | "core", ["sync", "atomic"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "atomic".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::CoreSyncAtomic);
            }
            ("std" | "core", ["sync", "atomic"], ImportSpec::Glob) => {
                env.imported_modules
                    .insert("atomic".to_string(), ImportedNamespace::CoreSyncAtomic);
                for item in [
                    "Ordering",
                    "fence",
                    "compiler_fence",
                    "AtomicBool",
                    "AtomicU8",
                    "AtomicU16",
                    "AtomicU32",
                    "AtomicU64",
                    "AtomicUsize",
                    "AtomicI8",
                    "AtomicI16",
                    "AtomicI32",
                    "AtomicI64",
                    "AtomicIsize",
                ] {
                    env.imported_modules.insert(
                        item.to_string(),
                        ImportedNamespace::RustCrate {
                            root: "core".to_string(),
                            path: vec!["sync".to_string(), "atomic".to_string(), item.to_string()],
                        },
                    );
                }
            }
            ("std" | "core", ["sync", "atomic"], ImportSpec::Items(items)) => {
                for item in items {
                    let Some(orig) = item.path.last() else {
                        continue;
                    };
                    let bind = item.alias.as_deref().unwrap_or(orig).to_string();
                    let mut path = vec!["sync".to_string(), "atomic".to_string()];
                    path.extend(item.path.iter().cloned());
                    env.imported_modules.insert(
                        bind,
                        ImportedNamespace::RustCrate {
                            root: "core".to_string(),
                            path,
                        },
                    );
                }
            }
            ("std" | "core", ["sync", "atomic", item], ImportSpec::Module { alias }) => {
                let bind = alias.clone().unwrap_or_else(|| (*item).to_string());
                env.imported_modules.insert(
                    bind,
                    ImportedNamespace::RustCrate {
                        root: "core".to_string(),
                        path: vec![
                            "sync".to_string(),
                            "atomic".to_string(),
                            (*item).to_string(),
                        ],
                    },
                );
            }
            ("std" | "core", ["num"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "num".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::CoreNum);
            }
            ("std" | "core", ["num"], ImportSpec::Glob) => {
                env.imported_modules
                    .insert("num".to_string(), ImportedNamespace::CoreNum);
                for item in [
                    "NonZero",
                    "NonZeroU8",
                    "NonZeroU16",
                    "NonZeroU32",
                    "NonZeroU64",
                    "NonZeroU128",
                    "NonZeroUsize",
                    "NonZeroI8",
                    "NonZeroI16",
                    "NonZeroI32",
                    "NonZeroI64",
                    "NonZeroI128",
                    "NonZeroIsize",
                ] {
                    env.imported_modules.insert(
                        item.to_string(),
                        ImportedNamespace::RustCrate {
                            root: "core".to_string(),
                            path: vec!["num".to_string(), item.to_string()],
                        },
                    );
                }
            }
            ("std" | "core", ["num"], ImportSpec::Items(items)) => {
                for item in items {
                    let Some(orig) = item.path.last() else {
                        continue;
                    };
                    let bind = item.alias.as_deref().unwrap_or(orig).to_string();
                    let mut path = vec!["num".to_string()];
                    path.extend(item.path.iter().cloned());
                    env.imported_modules.insert(
                        bind,
                        ImportedNamespace::RustCrate {
                            root: "core".to_string(),
                            path,
                        },
                    );
                }
            }
            ("std" | "core", ["num", item], ImportSpec::Module { alias }) => {
                let bind = alias.clone().unwrap_or_else(|| (*item).to_string());
                env.imported_modules.insert(
                    bind,
                    ImportedNamespace::RustCrate {
                        root: "core".to_string(),
                        path: vec!["num".to_string(), (*item).to_string()],
                    },
                );
            }
            ("std", ["sync"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "sync".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::StdSync);
            }
            ("std", ["sync"], ImportSpec::Glob | ImportSpec::Items(_)) => {
                env.imported_modules
                    .insert("sync".to_string(), ImportedNamespace::StdSync);
            }
            ("std", [], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "std".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::StdRoot);
            }
            ("std", ["vis", rest @ ..], _) => {
                self.resolve_vis_import(decl, profile, rest, env);
            }
            ("std", ["aoc"], ImportSpec::Glob) => {
                for &b in AOC_PRELUDE {
                    if self.builtin_allowed_by_policy(b) {
                        env.active_builtins.insert(b.to_string());
                    }
                }
            }
            ("std", ["aoc"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "aoc".to_string());
                env.imported_modules.insert(name, ImportedNamespace::StdAoc);
            }
            ("std", ["aoc"], ImportSpec::Items(items)) => {
                for item in items {
                    let p: Vec<&str> = item.path.iter().map(String::as_str).collect();
                    match p.as_slice() {
                        ["axes", ax] => {
                            self.import_axis(decl, ax, item.alias.as_deref(), env);
                        }
                        [name] => {
                            self.import_builtin_item(decl, name, item.alias.as_deref(), env);
                        }
                        _ => {
                            self.errors.push(CompileError::with_col(
                                decl.line,
                                decl.col,
                                format!(
                                    "неизвестный элемент импорта std::aoc::{}",
                                    item.path.join("::")
                                ),
                            ));
                        }
                    }
                }
            }
            ("std", ["aoc", "axes"], ImportSpec::Glob) => {
                for ax in ["X", "Y", "Z"] {
                    self.import_axis(decl, ax, None, env);
                }
            }
            ("std", ["aoc", "axes"], ImportSpec::Module { alias }) => {
                let name = alias.clone().unwrap_or_else(|| "axes".to_string());
                env.imported_modules
                    .insert(name, ImportedNamespace::StdAocAxes);
            }
            ("std", ["aoc", "axes"], ImportSpec::Items(items)) => {
                for item in items {
                    if item.path.len() == 1 {
                        self.import_axis(decl, &item.path[0], item.alias.as_deref(), env);
                    } else {
                        self.errors.push(CompileError::with_col(
                            decl.line,
                            decl.col,
                            format!("неизвестная ось std::aoc::axes::{}", item.path.join("::")),
                        ));
                    }
                }
            }
            ("std", ["aoc", "axes", ax], ImportSpec::Module { alias }) => {
                self.import_axis(decl, ax, alias.as_deref(), env);
            }
            ("std", ["aoc", name], ImportSpec::Module { alias }) => {
                self.import_builtin_item(decl, name, alias.as_deref(), env);
            }
            ("std", ["prelude"], ImportSpec::Glob)
                if self.opts.profile != CompileProfile::NoStd =>
            {
                for &b in STD_PRELUDE {
                    env.active_builtins.insert(b.to_string());
                }
            }
            ("core", ["prelude"], ImportSpec::Glob) => {
                for &b in CORE_PRELUDE_ALWAYS {
                    env.active_builtins.insert(b.to_string());
                }
            }
            _ => {
                self.errors.push(CompileError::with_col(
                    decl.line,
                    decl.col,
                    format!(
                        "неизвестный путь импорта {}::{}",
                        pkg,
                        decl.sub_path.join("::")
                    ),
                ));
            }
        }
    }

    fn import_axis(
        &mut self,
        decl: &ImportDecl,
        ax: &str,
        alias: Option<&str>,
        env: &mut ModuleEnv,
    ) {
        let val = match ax {
            "X" => Some(0),
            "Y" => Some(1),
            "Z" => Some(2),
            _ => None,
        };
        if let Some(v) = val {
            let bind_as = alias.unwrap_or(ax).to_string();
            env.imported_axes.insert(bind_as, v);
        } else {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                format!("неизвестная ось «{ax}» в std::aoc::axes (доступны X, Y, Z)"),
            ));
        }
    }

    fn import_builtin_item(
        &mut self,
        decl: &ImportDecl,
        name: &str,
        alias: Option<&str>,
        env: &mut ModuleEnv,
    ) {
        if !AOC_PRELUDE.contains(&name)
            && !STD_PRELUDE.contains(&name)
            && !CORE_PRELUDE_ALWAYS.contains(&name)
            && !CORE_PRELUDE_FPU.contains(&name)
            && !CORE_PRELUDE_ALLOC.contains(&name)
        {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                format!("в std::aoc нет встроенного имени «{name}»"),
            ));
            return;
        }
        if !self.builtin_allowed_by_policy(name) {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                format!("функция «{name}» запрещена текущими ограничениями профиля"),
            ));
            return;
        }
        let bind_as = alias.unwrap_or(name).to_string();
        if bind_as == name {
            env.active_builtins.insert(bind_as);
        } else {
            env.imported_builtins.insert(bind_as, name.to_string());
        }
    }

    fn builtin_allowed_by_policy(&self, name: &str) -> bool {
        if self.opts.profile == CompileProfile::NoStd && AOC_PRELUDE.contains(&name) {
            return false;
        }
        if self.opts.fpu_forbid && CORE_PRELUDE_FPU.contains(&name) {
            return false;
        }
        if !self.opts.alloc && CORE_PRELUDE_ALLOC.contains(&name) {
            return false;
        }
        true
    }

    fn extract_repr_and_derives(attrs: &[Attr]) -> (Option<String>, Vec<String>) {
        let mut repr_parts = Vec::new();
        let mut derives = Vec::new();
        for attr in attrs {
            if attr.name == "repr" && !attr.args.is_empty() {
                repr_parts.extend(attr.args.iter().cloned());
            } else if attr.name == "derive" {
                derives.extend(attr.args.iter().cloned());
            }
        }
        let repr = (!repr_parts.is_empty()).then(|| repr_parts.join(", "));
        (repr, derives)
    }

    fn duplicate_type_error(&mut self, env: &ModuleEnv, name: &str, line: u32) {
        let msg = match env.type_origins.get(name) {
            Some(TypeOrigin::Imported(first)) => {
                format!("имя типа «{name}» уже импортировано в этом модуле (строка {first})")
            }
            Some(TypeOrigin::Local(first)) => {
                format!("имя типа «{name}» уже объявлено в этом модуле (строка {first})")
            }
            None => format!("имя типа «{name}» уже объявлено в этом модуле"),
        };
        self.error(line, msg);
    }

    fn validate_item_repr(&mut self, kind: crate::meta::ReprTargetKind, attrs: &[Attr]) {
        if let Err(errs) = crate::meta::validate_repr(kind, attrs) {
            for (line, msg) in errs {
                self.error(line, msg);
            }
        }
    }

    fn register_module_types(&mut self, module_id: usize, program: &Program, env: &mut ModuleEnv) {
        for item in &program.items {
            let declared = match item {
                TopItem::Struct(s) => Some((s.id, &s.name, s.line)),
                TopItem::Union(u) => Some((u.id, &u.name, u.line)),
                TopItem::Bitfield(b) => Some((b.id, &b.name, b.line)),
                TopItem::Enum(e) => Some((e.id, &e.name, e.line)),
                TopItem::TypeAlias(a) => Some((a.id, &a.name, a.line)),
                _ => None,
            };
            if let Some((item_id, name, line)) = declared
                && env.imported_types.contains_key(name)
            {
                self.duplicate_type_error(env, name, line);
                self.skipped_dup_type_item_ids.insert(item_id);
                continue;
            }
            match item {
                TopItem::Struct(s) => {
                    self.validate_item_repr(crate::meta::ReprTargetKind::Struct, &s.attrs);
                    let id = self.next_type_id;
                    self.next_type_id += 1;
                    let (repr, derives) = Self::extract_repr_and_derives(&s.attrs);
                    let attrs_pinned = s.attrs.iter().any(|a| a.name == "pinned");
                    self.struct_defs.insert(
                        id,
                        StructDefInfo {
                            id,
                            module_id,
                            is_pub: s.is_pub,
                            name: s.name.clone(),
                            generics: s.generics.clone(),
                            fields: Vec::new(),
                            repr,
                            derives,
                            is_union: false,
                            is_bitfield: false,
                            bitfield_backing: None,
                            bitfield_fields: Vec::new(),
                            attrs_pinned,
                        },
                    );
                    self.type_names.insert(id, s.name.clone());
                    let entry = TypeEntry::Struct(id);
                    env.imported_types.insert(s.name.clone(), entry.clone());
                    env.type_origins
                        .insert(s.name.clone(), TypeOrigin::Local(s.line));
                    if s.is_pub {
                        env.exported_types.insert(s.name.clone(), entry);
                    }
                }
                TopItem::Union(u) => {
                    self.validate_item_repr(crate::meta::ReprTargetKind::Union, &u.attrs);
                    let id = self.next_type_id;
                    self.next_type_id += 1;
                    let (repr, derives) = Self::extract_repr_and_derives(&u.attrs);
                    self.struct_defs.insert(
                        id,
                        StructDefInfo {
                            id,
                            module_id,
                            is_pub: u.is_pub,
                            name: u.name.clone(),
                            generics: u.generics.clone(),
                            fields: Vec::new(),
                            repr: repr.or_else(|| Some("C".to_string())),
                            derives,
                            is_union: true,
                            is_bitfield: false,
                            bitfield_backing: None,
                            bitfield_fields: Vec::new(),
                            attrs_pinned: false,
                        },
                    );
                    self.type_names.insert(id, u.name.clone());
                    let entry = TypeEntry::Struct(id);
                    env.imported_types.insert(u.name.clone(), entry.clone());
                    env.type_origins
                        .insert(u.name.clone(), TypeOrigin::Local(u.line));
                    if u.is_pub {
                        env.exported_types.insert(u.name.clone(), entry);
                    }
                }
                TopItem::Bitfield(bf) => {
                    self.validate_item_repr(crate::meta::ReprTargetKind::Bitfield, &bf.attrs);
                    let id = self.next_type_id;
                    self.next_type_id += 1;
                    let (repr, derives) = Self::extract_repr_and_derives(&bf.attrs);
                    self.struct_defs.insert(
                        id,
                        StructDefInfo {
                            id,
                            module_id,
                            is_pub: bf.is_pub,
                            name: bf.name.clone(),
                            generics: Vec::new(),
                            fields: Vec::new(),
                            repr: repr.or_else(|| Some("C".to_string())),
                            derives,
                            is_union: false,
                            is_bitfield: true,
                            bitfield_backing: None,
                            bitfield_fields: Vec::new(),
                            attrs_pinned: false,
                        },
                    );
                    self.type_names.insert(id, bf.name.clone());
                    let entry = TypeEntry::Struct(id);
                    env.imported_types.insert(bf.name.clone(), entry.clone());
                    env.type_origins
                        .insert(bf.name.clone(), TypeOrigin::Local(bf.line));
                    if bf.is_pub {
                        env.exported_types.insert(bf.name.clone(), entry);
                    }
                }
                TopItem::Extern(eb) => {
                    for ex in &eb.items {
                        if let ExternItem::Type { name, line, .. } = ex {
                            if env.imported_types.contains_key(name) {
                                self.duplicate_type_error(env, name, *line);
                                continue;
                            }
                            let id = self.next_type_id;
                            self.next_type_id += 1;
                            self.type_names.insert(id, name.clone());
                            let entry = TypeEntry::Opaque(id);
                            env.imported_types.insert(name.clone(), entry.clone());
                            env.type_origins
                                .insert(name.clone(), TypeOrigin::Local(*line));
                            env.exported_types.insert(name.clone(), entry);
                        }
                    }
                }
                TopItem::Enum(e) => {
                    let repr_kind = if e
                        .variants
                        .iter()
                        .all(|v| matches!(v.kind, EnumVariantKind::Unit))
                    {
                        crate::meta::ReprTargetKind::UnitEnum
                    } else {
                        crate::meta::ReprTargetKind::Enum
                    };
                    self.validate_item_repr(repr_kind, &e.attrs);
                    let id = self.next_type_id;
                    self.next_type_id += 1;
                    let (repr, derives) = Self::extract_repr_and_derives(&e.attrs);
                    self.enum_defs.insert(
                        id,
                        EnumDefInfo {
                            id,
                            module_id,
                            is_pub: e.is_pub,
                            name: e.name.clone(),
                            generics: e.generics.clone(),
                            variants: Vec::new(),
                            repr,
                            derives,
                        },
                    );
                    self.type_names.insert(id, e.name.clone());
                    let entry = TypeEntry::Enum(id);
                    env.imported_types.insert(e.name.clone(), entry.clone());
                    env.type_origins
                        .insert(e.name.clone(), TypeOrigin::Local(e.line));
                    if e.is_pub {
                        env.exported_types.insert(e.name.clone(), entry);
                    }
                }
                TopItem::TypeAlias(ta) => {
                    let generics: Vec<String> =
                        ta.generics.iter().map(|g| g.name.clone()).collect();
                    let entry = TypeEntry::Alias {
                        module_id,
                        name: ta.name.clone(),
                        generics,
                    };
                    env.imported_types.insert(ta.name.clone(), entry.clone());
                    env.type_origins
                        .insert(ta.name.clone(), TypeOrigin::Local(ta.line));
                    if ta.is_pub {
                        env.exported_types.insert(ta.name.clone(), entry);
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_type_expr_alias_refs(te: &TypeExpr, out: &mut Vec<String>) {
        match te {
            TypeExpr::Unit | TypeExpr::StrSlice => {}
            TypeExpr::Ptr { inner, .. }
            | TypeExpr::Opt(inner)
            | TypeExpr::Slice { elem: inner, .. }
            | TypeExpr::Array { elem: inner, .. } => {
                Self::collect_type_expr_alias_refs(inner, out);
            }
            TypeExpr::Tuple(items) => {
                for it in items {
                    Self::collect_type_expr_alias_refs(it, out);
                }
            }
            TypeExpr::FnPtr { params, ret, .. } => {
                for p in params {
                    Self::collect_type_expr_alias_refs(p, out);
                }
                if let Some(r) = ret {
                    Self::collect_type_expr_alias_refs(r, out);
                }
            }
            TypeExpr::Named { path, args } => {
                if path.len() == 1 {
                    out.push(path[0].clone());
                }
                for a in args {
                    Self::collect_type_expr_alias_refs(a, out);
                }
            }
        }
    }

    fn resolve_local_type_alias(
        &mut self,
        module_id: usize,
        name: &str,
        local_aliases: &HashMap<String, &TypeAliasDecl>,
        visiting: &mut HashSet<String>,
        cycle_reported: &mut HashSet<String>,
    ) {
        if self
            .type_aliases
            .contains_key(&(module_id, name.to_string()))
        {
            return;
        }
        let Some(&ta) = local_aliases.get(name) else {
            return;
        };
        if !visiting.insert(name.to_string()) {
            if cycle_reported.insert(name.to_string()) {
                self.error(ta.line, format!("циклический псевдоним типа «{name}»"));
            }
            let gnames = ta.generics.iter().map(|g| g.name.clone()).collect();
            self.type_aliases
                .insert((module_id, ta.name.clone()), (gnames, Type::Error));
            return;
        }
        let mut refs = Vec::new();
        Self::collect_type_expr_alias_refs(&ta.target, &mut refs);
        let generic_names: HashSet<&str> = ta.generics.iter().map(|g| g.name.as_str()).collect();
        for dep in refs {
            if !generic_names.contains(dep.as_str()) && local_aliases.contains_key(&dep) {
                self.resolve_local_type_alias(
                    module_id,
                    &dep,
                    local_aliases,
                    visiting,
                    cycle_reported,
                );
            }
        }
        visiting.remove(name);
        if self
            .type_aliases
            .contains_key(&(module_id, ta.name.clone()))
        {
            return;
        }
        let mut gmap = HashMap::new();
        for g in &ta.generics {
            gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
        }
        let target = self.resolve_type_expr(module_id, &ta.target, &gmap, ta.line);
        let gnames = ta.generics.iter().map(|g| g.name.clone()).collect();
        self.type_aliases
            .insert((module_id, ta.name.clone()), (gnames, target));
    }

    fn resolve_module_type_bodies(&mut self, module_id: usize, program: &Program) {
        let env_types = self
            .module_envs
            .get(&module_id)
            .map(|e| e.imported_types.clone())
            .unwrap_or_default();

        // Сначала разрешаем все недублированные псевдонимы типов с защитой от циклов.
        let mut local_aliases: HashMap<String, &TypeAliasDecl> = HashMap::new();
        let mut alias_order: Vec<String> = Vec::new();
        for item in &program.items {
            if let TopItem::TypeAlias(ta) = item
                && !self.skipped_dup_type_item_ids.contains(&ta.id)
            {
                alias_order.push(ta.name.clone());
                local_aliases.insert(ta.name.clone(), ta);
            }
        }
        let mut visiting_aliases = HashSet::new();
        let mut cycle_reported = HashSet::new();
        for aname in alias_order {
            self.resolve_local_type_alias(
                module_id,
                &aname,
                &local_aliases,
                &mut visiting_aliases,
                &mut cycle_reported,
            );
        }

        for item in &program.items {
            match item {
                TopItem::TypeAlias(_) => {}
                TopItem::Struct(s) => {
                    if self.skipped_dup_type_item_ids.contains(&s.id) {
                        continue;
                    }
                    let Some(TypeEntry::Struct(id)) = env_types.get(&s.name).cloned() else {
                        continue;
                    };
                    if !self.struct_defs.get(&id).is_some_and(|info| {
                        info.module_id == module_id && !info.is_union && !info.is_bitfield
                    }) {
                        continue;
                    }
                    let mut gmap = HashMap::new();
                    for g in &s.generics {
                        gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
                    }
                    let mut fields = Vec::new();
                    for f in &s.fields {
                        let fty = self.resolve_type_expr(module_id, &f.ty, &gmap, f.line);
                        fields.push((f.name.clone(), f.is_pub, fty));
                    }
                    if let Some(info) = self.struct_defs.get_mut(&id) {
                        info.fields = fields;
                    }
                }
                TopItem::Union(u) => {
                    if self.skipped_dup_type_item_ids.contains(&u.id) {
                        continue;
                    }
                    let Some(TypeEntry::Struct(id)) = env_types.get(&u.name).cloned() else {
                        continue;
                    };
                    if !self
                        .struct_defs
                        .get(&id)
                        .is_some_and(|info| info.module_id == module_id && info.is_union)
                    {
                        continue;
                    }
                    let mut gmap = HashMap::new();
                    for g in &u.generics {
                        gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
                    }
                    let mut fields = Vec::new();
                    for f in &u.fields {
                        let fty = self.resolve_type_expr(module_id, &f.ty, &gmap, f.line);
                        fields.push((f.name.clone(), f.is_pub, fty));
                    }
                    if let Some(info) = self.struct_defs.get_mut(&id) {
                        info.fields = fields;
                    }
                }
                TopItem::Bitfield(bf) => {
                    if self.skipped_dup_type_item_ids.contains(&bf.id) {
                        continue;
                    }
                    let Some(TypeEntry::Struct(id)) = env_types.get(&bf.name).cloned() else {
                        continue;
                    };
                    if !self
                        .struct_defs
                        .get(&id)
                        .is_some_and(|info| info.module_id == module_id && info.is_bitfield)
                    {
                        continue;
                    }
                    let backing =
                        self.resolve_type_expr(module_id, &bf.backing, &HashMap::new(), bf.line);
                    let pointer_bits = usize::from(self.opts.target.pointer_width);
                    let ptr_bytes = usize::from(self.opts.target.pointer_width / 8).max(1);
                    let width = |ty: &Type| match ty {
                        Type::Usize | Type::Isize => Some(pointer_bits),
                        _ if ty.is_int() => {
                            crate::meta::estimated_primitive_layout_for_pointer_width(ty, ptr_bytes)
                                .map(|(bytes, _)| bytes * 8)
                        }
                        _ => None,
                    };
                    let backing_bits = width(&backing);
                    if !backing.is_unsigned_int() {
                        self.error(bf.line, "основа bitfield должна быть целым без знака");
                    }
                    let mut used_bits = 0;
                    let mut fields = Vec::new();
                    let mut bf_fields = Vec::new();
                    for f in &bf.fields {
                        let fty = self.resolve_type_expr(module_id, &f.ty, &HashMap::new(), f.line);
                        let bits = usize::from(f.bits);
                        let field_bits = if fty == Type::Bool {
                            Some(1)
                        } else {
                            width(&fty)
                        };
                        match field_bits {
                            None => {
                                self.error(f.line, "поле bitfield должно иметь тип bool или целое");
                            }
                            Some(n) if bits == 0 || bits > n => {
                                self.error(
                                    f.line,
                                    format!("ширина поля «{}» должна быть от 1 до {n} бит", f.name),
                                );
                            }
                            _ => {}
                        }
                        used_bits += bits;
                        if let Some(n) = backing_bits
                            && used_bits > n
                        {
                            self.error(
                                f.line,
                                format!(
                                    "поля bitfield занимают {used_bits} бит при ширине основы {n}"
                                ),
                            );
                        }
                        fields.push((f.name.clone(), true, fty.clone()));
                        bf_fields.push((f.name.clone(), f.bits, fty));
                    }
                    if let Some(info) = self.struct_defs.get_mut(&id) {
                        info.fields = fields;
                        info.bitfield_backing = Some(backing);
                        info.bitfield_fields = bf_fields;
                    }
                }
                TopItem::Enum(e) => {
                    if self.skipped_dup_type_item_ids.contains(&e.id) {
                        continue;
                    }
                    let Some(TypeEntry::Enum(id)) = env_types.get(&e.name).cloned() else {
                        continue;
                    };
                    if !self
                        .enum_defs
                        .get(&id)
                        .is_some_and(|info| info.module_id == module_id)
                    {
                        continue;
                    }
                    let mut gmap = HashMap::new();
                    for g in &e.generics {
                        gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
                    }
                    let mut variants = Vec::new();
                    for v in &e.variants {
                        let vinfo = match &v.kind {
                            crate::ast::EnumVariantKind::Unit => EnumVariantInfo::Unit,
                            crate::ast::EnumVariantKind::Tuple(ts) => {
                                let tys = ts
                                    .iter()
                                    .map(|te| self.resolve_type_expr(module_id, te, &gmap, v.line))
                                    .collect();
                                EnumVariantInfo::Tuple(tys)
                            }
                            crate::ast::EnumVariantKind::Struct(fs) => {
                                let flds = fs
                                    .iter()
                                    .map(|f| {
                                        let fty =
                                            self.resolve_type_expr(module_id, &f.ty, &gmap, f.line);
                                        (f.name.clone(), f.is_pub, fty)
                                    })
                                    .collect();
                                EnumVariantInfo::Struct(flds)
                            }
                        };
                        variants.push((v.name.clone(), vinfo));
                    }
                    if let Some(info) = self.enum_defs.get_mut(&id) {
                        info.variants = variants;
                    }
                }
                _ => {}
            }
        }

        // Типы полей уже разрешены у всех объявлений этого модуля, включая объявленные ниже.
        for item in &program.items {
            let (item_id, name, line) = match item {
                TopItem::Struct(s) => (s.id, &s.name, s.line),
                TopItem::Union(u) => (u.id, &u.name, u.line),
                _ => continue,
            };
            if self.skipped_dup_type_item_ids.contains(&item_id) {
                continue;
            }
            if let Some(TypeEntry::Struct(id)) = env_types.get(name)
                && let Some(s) = self.struct_defs.get(id)
                && s.module_id == module_id
                && struct_is_packed(s)
                && !struct_all_fields_copy(s, &self.struct_defs, &self.enum_defs)
            {
                self.error(line, format!("поля упакованного типа «{name}» должны поддерживать Copy для невыровненного доступа"));
            }
        }
    }

    fn has_inline_cycle_to(
        &self,
        ty: &Type,
        target_id: crate::types::TypeId,
        visiting: &mut Vec<crate::types::TypeId>,
        checked_nongeneric: &mut HashSet<crate::types::TypeId>,
        depth: usize,
    ) -> bool {
        if depth > 64 {
            return true;
        }
        match ty {
            // Контейнеры на куче и указатели разрывают цикл бесконечного размера.
            Type::List(_)
            | Type::Dict(_, _)
            | Type::Set(_)
            | Type::Ptr { .. }
            | Type::NonNull(_)
            | Type::Slice { .. }
            | Type::Func { .. }
            | Type::Future(_)
            | Type::ForeignRust { .. } => false,
            Type::Opt(inner) | Type::Array { elem: inner, .. } => {
                self.has_inline_cycle_to(inner, target_id, visiting, checked_nongeneric, depth + 1)
            }
            Type::Result(ok, err) => {
                self.has_inline_cycle_to(ok, target_id, visiting, checked_nongeneric, depth + 1)
                    || self.has_inline_cycle_to(
                        err,
                        target_id,
                        visiting,
                        checked_nongeneric,
                        depth + 1,
                    )
            }
            Type::Tuple(ts) => ts.iter().any(|t| {
                self.has_inline_cycle_to(t, target_id, visiting, checked_nongeneric, depth + 1)
            }),
            Type::Struct { id, args } => {
                if *id == target_id {
                    return true;
                }
                if visiting.contains(id) {
                    return false;
                }
                if args.is_empty() && checked_nongeneric.contains(id) {
                    return false;
                }
                let Some(s) = self.struct_defs.get(id) else {
                    return false;
                };
                if s.is_bitfield {
                    return false;
                }
                let gmap: HashMap<String, Type> = s
                    .generics
                    .iter()
                    .map(|g| g.name.clone())
                    .zip(args.iter().cloned())
                    .collect();
                visiting.push(*id);
                let found = s.fields.iter().any(|(_, _, fty)| {
                    let sub = Self::substitute_type(fty, &gmap);
                    self.has_inline_cycle_to(
                        &sub,
                        target_id,
                        visiting,
                        checked_nongeneric,
                        depth + 1,
                    )
                });
                visiting.pop();
                if !found && args.is_empty() {
                    checked_nongeneric.insert(*id);
                }
                found
            }
            Type::Enum { id, args } => {
                if *id == target_id {
                    return true;
                }
                if visiting.contains(id) {
                    return false;
                }
                if args.is_empty() && checked_nongeneric.contains(id) {
                    return false;
                }
                let Some(e) = self.enum_defs.get(id) else {
                    return false;
                };
                let gmap: HashMap<String, Type> = e
                    .generics
                    .iter()
                    .map(|g| g.name.clone())
                    .zip(args.iter().cloned())
                    .collect();
                visiting.push(*id);
                let found = e.variants.iter().any(|(_, v)| {
                    enum_variant_types(v).into_iter().any(|fty| {
                        let sub = Self::substitute_type(fty, &gmap);
                        self.has_inline_cycle_to(
                            &sub,
                            target_id,
                            visiting,
                            checked_nongeneric,
                            depth + 1,
                        )
                    })
                });
                visiting.pop();
                if !found && args.is_empty() {
                    checked_nongeneric.insert(*id);
                }
                found
            }
            _ => false,
        }
    }

    fn check_recursive_value_types(&mut self, module_id: usize, program: &Program) {
        let env_types = self
            .module_envs
            .get(&module_id)
            .map(|e| e.imported_types.clone())
            .unwrap_or_default();
        for item in &program.items {
            match item {
                TopItem::Struct(s) => {
                    if self.skipped_dup_type_item_ids.contains(&s.id) {
                        continue;
                    }
                    let Some(TypeEntry::Struct(id)) = env_types.get(&s.name).cloned() else {
                        continue;
                    };
                    let Some(def) = self.struct_defs.get(&id).cloned() else {
                        continue;
                    };
                    if def.module_id != module_id || def.is_bitfield {
                        continue;
                    }
                    let mut visiting = vec![id];
                    let mut checked_ng = HashSet::new();
                    if def.fields.iter().any(|(_, _, fty)| {
                        self.has_inline_cycle_to(fty, id, &mut visiting, &mut checked_ng, 0)
                    }) {
                        self.error(
                            s.line,
                            format!(
                                "рекурсивный тип «{}» имеет бесконечный размер (используйте List<…> или другой контейнер с косвенностью)",
                                s.name
                            ),
                        );
                    }
                }
                TopItem::Union(u) => {
                    if self.skipped_dup_type_item_ids.contains(&u.id) {
                        continue;
                    }
                    let Some(TypeEntry::Struct(id)) = env_types.get(&u.name).cloned() else {
                        continue;
                    };
                    let Some(def) = self.struct_defs.get(&id).cloned() else {
                        continue;
                    };
                    if def.module_id != module_id {
                        continue;
                    }
                    let mut visiting = vec![id];
                    let mut checked_ng = HashSet::new();
                    if def.fields.iter().any(|(_, _, fty)| {
                        self.has_inline_cycle_to(fty, id, &mut visiting, &mut checked_ng, 0)
                    }) {
                        self.error(
                            u.line,
                            format!(
                                "рекурсивный тип «{}» имеет бесконечный размер (используйте List<…> или другой контейнер с косвенностью)",
                                u.name
                            ),
                        );
                    }
                }
                TopItem::Enum(e) => {
                    if self.skipped_dup_type_item_ids.contains(&e.id) {
                        continue;
                    }
                    let Some(TypeEntry::Enum(id)) = env_types.get(&e.name).cloned() else {
                        continue;
                    };
                    let Some(def) = self.enum_defs.get(&id).cloned() else {
                        continue;
                    };
                    if def.module_id != module_id {
                        continue;
                    }
                    let mut visiting = vec![id];
                    let mut checked_ng = HashSet::new();
                    let cyclic = def.variants.iter().any(|(_, v)| {
                        enum_variant_types(v).into_iter().any(|fty| {
                            self.has_inline_cycle_to(fty, id, &mut visiting, &mut checked_ng, 0)
                        })
                    });
                    if cyclic {
                        self.error(
                            e.line,
                            format!(
                                "рекурсивный тип «{}» имеет бесконечный размер (используйте List<…> или другой контейнер с косвенностью)",
                                e.name
                            ),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn resolve_type_expr(
        &mut self,
        module_id: usize,
        te: &TypeExpr,
        generics: &HashMap<String, Type>,
        line: u32,
    ) -> Type {
        match te {
            TypeExpr::Unit => Type::Unit,
            TypeExpr::StrSlice => Type::StrSlice,
            TypeExpr::Ptr { mutable, inner } => Type::Ptr {
                mutable: *mutable,
                inner: Box::new(self.resolve_type_expr(module_id, inner, generics, line)),
            },
            TypeExpr::Opt(inner) => Type::Opt(Box::new(
                self.resolve_type_expr(module_id, inner, generics, line),
            )),
            TypeExpr::Tuple(items) => Type::Tuple(
                items
                    .iter()
                    .map(|it| self.resolve_type_expr(module_id, it, generics, line))
                    .collect(),
            ),
            TypeExpr::Slice { elem, mutable } => Type::Slice {
                elem: Box::new(self.resolve_type_expr(module_id, elem, generics, line)),
                mutable: *mutable,
            },
            TypeExpr::Array { elem, len } => Type::Array {
                elem: Box::new(self.resolve_type_expr(module_id, elem, generics, line)),
                len: *len,
            },
            TypeExpr::FnPtr { tier, params, ret } => {
                let ps = params
                    .iter()
                    .map(|p| self.resolve_type_expr(module_id, p, generics, line))
                    .collect();
                let r = match ret {
                    Some(rt) => self.resolve_type_expr(module_id, rt, generics, line),
                    None => Type::Unit,
                };
                Type::Func {
                    tier: *tier,
                    params: ps,
                    ret: Box::new(r),
                }
            }
            TypeExpr::Named { path, args } => {
                let resolved_args: Vec<Type> = args
                    .iter()
                    .map(|a| self.resolve_type_expr(module_id, a, generics, line))
                    .collect();
                if path.len() == 1 {
                    let name = path[0].as_str();
                    if let Some(g) = generics.get(name) {
                        if !resolved_args.is_empty() {
                            return self.error(
                                line,
                                format!("типовой параметр «{name}» не принимает аргументы типа"),
                            );
                        }
                        return g.clone();
                    }
                    if matches!(name, "Grid" | "RectIndex" | "Bits" | "AABox") {
                        if self.opts.profile == CompileProfile::NoStd {
                            return self
                                .error(line, format!("тип «{name}» недоступен в профиле no_std"));
                        }
                        self.needs_aoc_runtime = true;
                    }
                    if matches!(name, "float" | "f64" | "f32") && self.opts.fpu_forbid {
                        return self.error(
                            line,
                            format!(
                                "E_KERNEL_FPU_FORBIDDEN: тип «{name}» запрещён политикой fpu_forbid"
                            ),
                        );
                    }
                    if matches!(name, "str" | "Bytes" | "List" | "Set" | "Dict") && !self.opts.alloc
                    {
                        return self.error(
                            line,
                            format!("E_NO_ALLOC_TYPE: тип «{name}» требует alloc (запрещено при alloc = false)"),
                        );
                    }
                    let arity_ok = |expected: usize, got: usize, this: &mut Self| -> bool {
                        if expected == got {
                            true
                        } else {
                            this.error(
                                line,
                                format!(
                                    "тип «{name}» ожидает {expected} аргумент(а) типа, получено {got}"
                                ),
                            );
                            false
                        }
                    };
                    match name {
                        "int" | "i64" if resolved_args.is_empty() => return Type::Int,
                        "i8" if resolved_args.is_empty() => return Type::I8,
                        "i16" if resolved_args.is_empty() => return Type::I16,
                        "i32" if resolved_args.is_empty() => return Type::I32,
                        "i128" if resolved_args.is_empty() => return Type::I128,
                        "isize" if resolved_args.is_empty() => return Type::Isize,
                        "u8" if resolved_args.is_empty() => return Type::U8,
                        "u16" if resolved_args.is_empty() => return Type::U16,
                        "u32" if resolved_args.is_empty() => return Type::U32,
                        "u64" if resolved_args.is_empty() => return Type::U64,
                        "u128" if resolved_args.is_empty() => return Type::U128,
                        "usize" if resolved_args.is_empty() => return Type::Usize,
                        "float" | "f64" if resolved_args.is_empty() => return Type::Float,
                        "f32" if resolved_args.is_empty() => return Type::F32,
                        "bool" if resolved_args.is_empty() => return Type::Bool,
                        "char" if resolved_args.is_empty() => return Type::Char,
                        "str" if resolved_args.is_empty() => return Type::Str,
                        "Bytes" if resolved_args.is_empty() => {
                            if let Some(ImportedNamespace::RustCrate { root, path }) = self
                                .module_envs
                                .get(&module_id)
                                .and_then(|e| e.imported_modules.get("Bytes"))
                            {
                                let mut full = vec![root.clone()];
                                full.extend(path.iter().cloned());
                                return Type::ForeignRust {
                                    path: full.join("::"),
                                    args: Vec::new(),
                                    copy: false,
                                    send_sync: true,
                                };
                            }
                            return Type::Bytes;
                        }
                        "Grid" if resolved_args.is_empty() => return Type::Grid,
                        "RectIndex" if resolved_args.is_empty() => return Type::RectIndex,
                        "Bits" if resolved_args.is_empty() => return Type::Bits,
                        "VisScene" if resolved_args.is_empty() => {
                            if self.opts.profile == CompileProfile::NoStd {
                                return self
                                    .error(line, "тип «VisScene» недоступен в профиле no_std");
                            }
                            return Type::VisScene;
                        }
                        "List" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::List(Box::new(resolved_args.into_iter().next().unwrap()));
                        }
                        "Set" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::Set(Box::new(resolved_args.into_iter().next().unwrap()));
                        }
                        "Opt" | "Option" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::Opt(Box::new(resolved_args.into_iter().next().unwrap()));
                        }
                        "AABox" => {
                            if !resolved_args.is_empty() {
                                return self.error(line, "тип «AABox» не принимает аргументы типа");
                            }
                            return Type::AABox(2);
                        }
                        "Dict" => {
                            if !arity_ok(2, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            let mut it = resolved_args.into_iter();
                            return Type::Dict(
                                Box::new(it.next().unwrap()),
                                Box::new(it.next().unwrap()),
                            );
                        }
                        "Result" => {
                            if !arity_ok(2, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            let mut it = resolved_args.into_iter();
                            return Type::Result(
                                Box::new(it.next().unwrap()),
                                Box::new(it.next().unwrap()),
                            );
                        }
                        "NonNull" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::NonNull(Box::new(
                                resolved_args.into_iter().next().unwrap(),
                            ));
                        }
                        "CStr" if resolved_args.is_empty() => return Type::CStr,
                        "CString" if resolved_args.is_empty() => {
                            if !self.opts.alloc {
                                return self.error(
                                    line,
                                    "тип «CString» требует alloc (запрещено при alloc = false)",
                                );
                            }
                            return Type::CString;
                        }
                        "c_char" if resolved_args.is_empty() => {
                            return if self.opts.target.os == "linux"
                                && matches!(self.opts.target.arch.as_str(), "aarch64" | "arm")
                            {
                                Type::U8
                            } else {
                                Type::I8
                            };
                        }
                        "c_int" if resolved_args.is_empty() => return Type::I32,
                        "c_uint" if resolved_args.is_empty() => return Type::U32,
                        "c_long" if resolved_args.is_empty() => {
                            return if self.opts.target.os == "windows" {
                                Type::I32
                            } else {
                                Type::Int
                            };
                        }
                        "c_ulong" if resolved_args.is_empty() => {
                            return if self.opts.target.os == "windows" {
                                Type::U32
                            } else {
                                Type::U64
                            };
                        }
                        "c_size_t" if resolved_args.is_empty() => return Type::Usize,
                        "c_void" if resolved_args.is_empty() => {
                            return Type::ForeignRust {
                                path: "core::ffi::c_void".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            };
                        }
                        "CAllocated" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::ForeignRust {
                                path: "CAllocated".to_string(),
                                args: resolved_args,
                                copy: false,
                                send_sync: false,
                            };
                        }
                        "RustBoxed" => {
                            if !self.opts.alloc {
                                return self.error(
                                    line,
                                    "тип «RustBoxed» требует alloc (запрещено при alloc = false)",
                                );
                            }
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::ForeignRust {
                                path: "RustBoxed".to_string(),
                                args: resolved_args,
                                copy: false,
                                send_sync: false,
                            };
                        }
                        "CallbackGuard" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::ForeignRust {
                                path: "CallbackGuard".to_string(),
                                args: resolved_args,
                                copy: false,
                                send_sync: false,
                            };
                        }
                        "NonZeroU8" | "NonZeroU16" | "NonZeroU32" | "NonZeroU64"
                        | "NonZeroU128" | "NonZeroUsize" | "NonZeroI8" | "NonZeroI16"
                        | "NonZeroI32" | "NonZeroI64" | "NonZeroI128" | "NonZeroIsize"
                            if resolved_args.is_empty() =>
                        {
                            return Type::ForeignRust {
                                path: format!("core::num::{name}"),
                                args: Vec::new(),
                                copy: true,
                                send_sync: true,
                            };
                        }
                        "NonZero" => {
                            if !arity_ok(1, resolved_args.len(), self) {
                                return Type::Error;
                            }
                            return Type::ForeignRust {
                                path: "core::num::NonZero".to_string(),
                                args: resolved_args,
                                copy: true,
                                send_sync: true,
                            };
                        }
                        "ReadOnly" | "WriteOnly" | "ReadWrite" if resolved_args.is_empty() => {
                            return Type::ForeignRust {
                                path: format!("aoclang_rt_core::mmio::{name}"),
                                args: Vec::new(),
                                copy: true,
                                send_sync: true,
                            };
                        }
                        "MmioReg" => {
                            if resolved_args.is_empty() || resolved_args.len() > 2 {
                                self.error(
                                    line,
                                    "тип «MmioReg» ожидает 1 или 2 аргумента (MmioReg<T, Mode>)",
                                );
                                return Type::Error;
                            }
                            let mut args = resolved_args;
                            if args.len() == 1 {
                                args.push(Type::ForeignRust {
                                    path: "aoclang_rt_core::mmio::ReadWrite".to_string(),
                                    args: Vec::new(),
                                    copy: true,
                                    send_sync: true,
                                });
                            }
                            return Type::ForeignRust {
                                path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                                args,
                                copy: false,
                                send_sync: false,
                            };
                        }
                        _ => {}
                    }
                    let entry = self
                        .module_envs
                        .get(&module_id)
                        .and_then(|env| env.imported_types.get(name))
                        .cloned();
                    if let Some(entry) = entry {
                        return self.instantiate_type_entry(entry, resolved_args, line, name);
                    }
                    if let Some(ImportedNamespace::RustCrate { root, mut path }) = self
                        .module_envs
                        .get(&module_id)
                        .and_then(|env| env.imported_modules.get(name))
                        .cloned()
                    {
                        let full = if path.is_empty() {
                            root
                        } else {
                            path.insert(0, root);
                            path.join("::")
                        };
                        return Type::ForeignRust {
                            path: full,
                            args: resolved_args,
                            copy: false,
                            send_sync: true,
                        };
                    }
                } else if path.len() >= 2 {
                    let mod_alias = &path[0];
                    if path.len() == 2 {
                        let tname = &path[1];
                        if tname == "VisScene"
                            && resolved_args.is_empty()
                            && self
                                .module_envs
                                .get(&module_id)
                                .and_then(|env| env.imported_modules.get(mod_alias))
                                .is_some_and(|ns| matches!(ns, ImportedNamespace::StdVis))
                        {
                            return Type::VisScene;
                        }
                        let target_id = self
                            .module_envs
                            .get(&module_id)
                            .and_then(|env| env.imported_modules.get(mod_alias))
                            .and_then(|ns| match ns {
                                ImportedNamespace::LocalModule(id) => Some(*id),
                                _ => None,
                            });
                        if let Some(tid) = target_id
                            && let Some(entry) = self
                                .module_envs
                                .get(&tid)
                                .and_then(|env| env.exported_types.get(tname))
                                .cloned()
                        {
                            return self.instantiate_type_entry(
                                entry,
                                resolved_args,
                                line,
                                &path.join("::"),
                            );
                        }
                    }
                    if let Some(ns) = self
                        .module_envs
                        .get(&module_id)
                        .and_then(|env| env.imported_modules.get(mod_alias))
                        .cloned()
                    {
                        let full = match ns {
                            ImportedNamespace::RustCrate {
                                root,
                                path: mut base,
                            } => {
                                let mut segs = vec![root];
                                segs.append(&mut base);
                                segs.extend(path[1..].iter().cloned());
                                Some(segs.join("::"))
                            }
                            ImportedNamespace::CFfi(_) | ImportedNamespace::CppFfi(_) => {
                                Some(path[1..].join("::"))
                            }
                            ImportedNamespace::StdFfi => {
                                Some(format!("std::ffi::{}", path[1..].join("::")))
                            }
                            ImportedNamespace::CorePtr => {
                                Some(format!("core::ptr::{}", path[1..].join("::")))
                            }
                            ImportedNamespace::CoreMmio => {
                                let tail = path[1..].join("::");
                                if tail == "MmioReg" {
                                    let mut args = resolved_args.clone();
                                    if args.len() == 1 {
                                        args.push(Type::ForeignRust {
                                            path: "aoclang_rt_core::mmio::ReadWrite".to_string(),
                                            args: Vec::new(),
                                            copy: true,
                                            send_sync: true,
                                        });
                                    }
                                    return Type::ForeignRust {
                                        path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                                        args,
                                        copy: false,
                                        send_sync: false,
                                    };
                                }
                                Some(format!("aoclang_rt_core::mmio::{tail}"))
                            }
                            ImportedNamespace::CoreSyncAtomic => {
                                Some(format!("core::sync::atomic::{}", path[1..].join("::")))
                            }
                            ImportedNamespace::CoreNum => {
                                Some(format!("core::num::{}", path[1..].join("::")))
                            }
                            ImportedNamespace::StdSync => {
                                Some(format!("std::sync::{}", path[1..].join("::")))
                            }
                            _ => None,
                        };
                        if let Some(full) = full {
                            return Type::ForeignRust {
                                path: full,
                                args: resolved_args,
                                copy: false,
                                send_sync: true,
                            };
                        }
                    }
                    let joined = path.join("::");
                    if joined.starts_with("core::mmio::") {
                        let tail = joined.strip_prefix("core::mmio::").unwrap();
                        let mut args = resolved_args;
                        if tail == "MmioReg" && args.len() == 1 {
                            args.push(Type::ForeignRust {
                                path: "aoclang_rt_core::mmio::ReadWrite".to_string(),
                                args: Vec::new(),
                                copy: true,
                                send_sync: true,
                            });
                        }
                        return Type::ForeignRust {
                            path: format!("aoclang_rt_core::mmio::{tail}"),
                            args,
                            copy: matches!(
                                tail,
                                "ReadOnly" | "WriteOnly" | "ReadWrite" | "Ordering"
                            ),
                            send_sync: tail != "MmioReg",
                        };
                    }
                    if joined.starts_with("core::num::NonZero")
                        || joined.starts_with("core::sync::atomic::")
                    {
                        return Type::ForeignRust {
                            path: joined,
                            args: resolved_args,
                            copy: true,
                            send_sync: true,
                        };
                    }
                }
                self.error(line, format!("неизвестный тип «{}»", path.join("::")))
            }
        }
    }

    fn instantiate_type_entry(
        &mut self,
        entry: TypeEntry,
        args: Vec<Type>,
        line: u32,
        display: &str,
    ) -> Type {
        match entry {
            TypeEntry::VisScene => {
                if !args.is_empty() {
                    return self
                        .error(line, format!("тип «{display}» не принимает аргументы типа"));
                }
                Type::VisScene
            }
            TypeEntry::Struct(id) => {
                let expected = self.struct_defs.get(&id).map_or(0, |s| s.generics.len());
                if args.len() != expected {
                    return self.error(
                        line,
                        format!(
                            "тип «{display}» ожидает {expected} аргумент(а) типа, получено {}",
                            args.len()
                        ),
                    );
                }
                Type::Struct { id, args }
            }
            TypeEntry::Enum(id) => {
                let expected = self.enum_defs.get(&id).map_or(0, |e| e.generics.len());
                if args.len() != expected {
                    return self.error(
                        line,
                        format!(
                            "тип «{display}» ожидает {expected} аргумент(а) типа, получено {}",
                            args.len()
                        ),
                    );
                }
                Type::Enum { id, args }
            }
            TypeEntry::Opaque(id) => {
                if !args.is_empty() {
                    return self.error(
                        line,
                        format!("непрозрачный тип «{display}» не принимает аргументы типа"),
                    );
                }
                Type::Opaque(id)
            }
            TypeEntry::Alias {
                module_id,
                name,
                generics,
            } => {
                if args.len() != generics.len() {
                    return self.error(
                        line,
                        format!(
                            "псевдоним «{display}» ожидает {} аргумент(а) типа, получено {}",
                            generics.len(),
                            args.len()
                        ),
                    );
                }
                let Some((gnames, target)) = self.type_aliases.get(&(module_id, name)).cloned()
                else {
                    return Type::Error;
                };
                let map: HashMap<String, Type> = gnames.into_iter().zip(args).collect();
                Self::substitute_type(&target, &map)
            }
        }
    }

    fn substitute_type(ty: &Type, map: &HashMap<String, Type>) -> Type {
        if map.is_empty() {
            return ty.clone();
        }
        match ty {
            Type::Generic(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
            Type::List(t) => Type::List(Box::new(Self::substitute_type(t, map))),
            Type::Set(t) => Type::Set(Box::new(Self::substitute_type(t, map))),
            Type::Opt(t) => Type::Opt(Box::new(Self::substitute_type(t, map))),
            Type::Slice { elem, mutable } => Type::Slice {
                elem: Box::new(Self::substitute_type(elem, map)),
                mutable: *mutable,
            },
            Type::Array { elem, len } => Type::Array {
                elem: Box::new(Self::substitute_type(elem, map)),
                len: *len,
            },
            Type::Tuple(ts) => {
                Type::Tuple(ts.iter().map(|t| Self::substitute_type(t, map)).collect())
            }
            Type::Dict(k, v) => Type::Dict(
                Box::new(Self::substitute_type(k, map)),
                Box::new(Self::substitute_type(v, map)),
            ),
            Type::Result(ok, err) => Type::Result(
                Box::new(Self::substitute_type(ok, map)),
                Box::new(Self::substitute_type(err, map)),
            ),
            Type::Struct { id, args } => Type::Struct {
                id: *id,
                args: args.iter().map(|a| Self::substitute_type(a, map)).collect(),
            },
            Type::Enum { id, args } => Type::Enum {
                id: *id,
                args: args.iter().map(|a| Self::substitute_type(a, map)).collect(),
            },
            Type::Func { tier, params, ret } => Type::Func {
                tier: *tier,
                params: params
                    .iter()
                    .map(|p| Self::substitute_type(p, map))
                    .collect(),
                ret: Box::new(Self::substitute_type(ret, map)),
            },
            Type::Ptr { mutable, inner } => Type::Ptr {
                mutable: *mutable,
                inner: Box::new(Self::substitute_type(inner, map)),
            },
            Type::NonNull(inner) => Type::NonNull(Box::new(Self::substitute_type(inner, map))),
            Type::Future(inner) => Type::Future(Box::new(Self::substitute_type(inner, map))),
            Type::ForeignRust {
                path,
                args,
                copy,
                send_sync,
            } => Type::ForeignRust {
                path: path.clone(),
                args: args.iter().map(|a| Self::substitute_type(a, map)).collect(),
                copy: *copy,
                send_sync: *send_sync,
            },
            _ => ty.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn init_fn_signature(
        &mut self,
        module_id: usize,
        program: &Program,
        is_pub: bool,
        name: &str,
        stmt_id: usize,
        line: u32,
        params: &[String],
        impl_self: Option<(crate::types::TypeId, &Type, &HashMap<String, Type>, &str)>,
    ) -> (Vec<Type>, Type, bool) {
        let sig_opt = program.fn_sigs.get(&stmt_id).cloned();
        let mut gmap = if let Some((_, _, outer_g, _)) = impl_self {
            outer_g.clone()
        } else {
            HashMap::new()
        };
        if let Some(sig) = &sig_opt {
            for g in &sig.generics {
                gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
            }
        }
        let mut param_types = Vec::with_capacity(params.len());
        for (idx, p) in params.iter().enumerate() {
            if idx == 0
                && p == "self"
                && let Some((_, self_ty, _, _)) = impl_self
            {
                param_types.push(self_ty.clone());
                continue;
            }
            let annot_ty = sig_opt
                .as_ref()
                .and_then(|s| s.params.iter().find(|pa| pa.name == *p))
                .and_then(|pa| pa.ty.as_ref());
            if let Some(te) = annot_ty {
                param_types.push(self.resolve_type_expr(module_id, te, &gmap, line));
            } else if is_pub {
                self.errors.push(CompileError::new(
                    line,
                    format!("параметр «{p}» публичной функции «{name}» должен иметь явный тип"),
                ));
                param_types.push(Type::Error);
            } else {
                param_types.push(self.table.fresh());
            }
        }
        let ret_ty = if let Some(sig) = &sig_opt {
            if let Some(ret_te) = &sig.ret {
                self.resolve_type_expr(module_id, ret_te, &gmap, line)
            } else if is_pub {
                Type::Unit
            } else {
                self.table.fresh()
            }
        } else if is_pub {
            Type::Unit
        } else {
            self.table.fresh()
        };
        let key = if let Some((id, _, _, mname)) = impl_self {
            (Scope::Module(module_id), format!("__impl_{id}_{mname}"))
        } else if self.opts.profile == CompileProfile::Aoc && module_id == ROOT_MODULE_ID {
            let in_top_items = program.items.iter().any(|it| match it {
                TopItem::Fn { stmt, .. } => stmt.id == stmt_id,
                _ => false,
            });
            if in_top_items {
                (Scope::Module(module_id), name.to_string())
            } else {
                let sec = program
                    .sections
                    .iter()
                    .find(|s| s.body.iter().any(|st| st.id == stmt_id))
                    .map(|s| Scope::from_section(s.kind))
                    .unwrap_or(Scope::Common);
                (sec, name.to_string())
            }
        } else {
            (Scope::Module(module_id), name.to_string())
        };
        if let Some(sig) = sig_opt {
            if sig.is_unsafe || sig.extern_abi.is_some() {
                self.unsafe_fns.insert(key.clone());
            }
            if sig.attrs.iter().any(|a| a.name == "tokio::main") && !sig.is_async {
                self.errors.push(CompileError::new(
                    line,
                    "атрибут @tokio::main требует `async fn main()`",
                ));
            }
            self.fn_sigs.insert(
                key,
                ResolvedFnSig {
                    is_pub,
                    sig,
                    is_method_of: impl_self.map(|(id, _, _, mn)| (id, mn.to_string())),
                },
            );
        } else if is_pub || impl_self.is_some() {
            self.fn_sigs.insert(
                key,
                ResolvedFnSig {
                    is_pub,
                    sig: FnSig::default(),
                    is_method_of: impl_self.map(|(id, _, _, mn)| (id, mn.to_string())),
                },
            );
        }
        (param_types, ret_ty, false)
    }

    fn register_module_functions(&mut self, module_id: usize, program: &Program) {
        let env_types = self
            .module_envs
            .get(&module_id)
            .map(|e| e.imported_types.clone())
            .unwrap_or_default();
        for item in &program.items {
            match item {
                TopItem::Fn { is_pub, stmt } => {
                    if let StmtKind::FnDef { name, params, .. } = &stmt.kind {
                        let key = (Scope::Module(module_id), name.clone());
                        if self.functions.contains_key(&key) {
                            let msg = match self.fn_lines.get(&key).copied() {
                                Some(first) => format!(
                                    "функция «{name}» уже определена в модуле (строка {first})"
                                ),
                                None => format!("функция «{name}» уже определена в модуле"),
                            };
                            self.errors.push(CompileError::new(stmt.line, msg));
                            self.skipped_dup_fn_stmt_ids.insert(stmt.id);
                            continue;
                        }
                        let (types, ret, may_return_null) = self.init_fn_signature(
                            module_id, program, *is_pub, name, stmt.id, stmt.line, params, None,
                        );
                        let info = FnInfo {
                            params: types,
                            ret,
                            may_return_null,
                        };
                        self.functions.insert(key.clone(), info);
                        self.fn_lines.insert(key, stmt.line);
                    }
                }
                TopItem::Extern(eb) => {
                    if module_id == ROOT_MODULE_ID {
                        self.extern_blocks.push(eb.clone());
                    }
                    for ex in &eb.items {
                        match ex {
                            ExternItem::Fn(ef) => {
                                let key = (Scope::Module(module_id), ef.name.clone());
                                if self.functions.contains_key(&key) {
                                    let msg = match self.fn_lines.get(&key).copied() {
                                        Some(first) => format!(
                                            "функция «{}» уже определена в модуле (строка {first})",
                                            ef.name
                                        ),
                                        None => {
                                            format!("функция «{}» уже определена в модуле", ef.name)
                                        }
                                    };
                                    self.errors.push(CompileError::new(ef.line, msg));
                                    continue;
                                }
                                let ptypes: Vec<Type> = ef
                                    .sig
                                    .params
                                    .iter()
                                    .map(|pa| match &pa.ty {
                                        Some(te) => self.resolve_type_expr(
                                            module_id,
                                            te,
                                            &HashMap::new(),
                                            ef.line,
                                        ),
                                        None => self.table.fresh(),
                                    })
                                    .collect();
                                let ret = match &ef.sig.ret {
                                    Some(te) => self.resolve_type_expr(
                                        module_id,
                                        te,
                                        &HashMap::new(),
                                        ef.line,
                                    ),
                                    None => Type::Unit,
                                };
                                self.unsafe_fns.insert(key.clone());
                                self.functions.insert(
                                    key.clone(),
                                    FnInfo {
                                        params: ptypes,
                                        ret,
                                        may_return_null: false,
                                    },
                                );
                                self.fn_sigs.insert(
                                    key.clone(),
                                    ResolvedFnSig {
                                        is_pub: false,
                                        sig: ef.sig.clone(),
                                        is_method_of: None,
                                    },
                                );
                                self.fn_lines.insert(key, ef.line);
                            }
                            ExternItem::Static { line, name, ty, .. } => {
                                let sty =
                                    self.resolve_type_expr(module_id, ty, &HashMap::new(), *line);
                                let key = (Scope::Module(module_id), name.clone());
                                self.vars.insert(key.clone(), sty);
                                self.var_lines.insert(key, *line);
                                self.module_constants.insert((module_id, name.clone()));
                            }
                            ExternItem::Type { .. } => {}
                        }
                    }
                }
                TopItem::Impl(imp) => {
                    let target_entry = env_types.get(&imp.target).cloned();
                    let (id, is_enum) = match target_entry {
                        Some(TypeEntry::Struct(id)) => (id, false),
                        Some(TypeEntry::Enum(id)) => (id, true),
                        _ => {
                            self.errors.push(CompileError::new(
                                imp.line,
                                format!("неизвестный тип «{}» в блоке impl", imp.target),
                            ));
                            continue;
                        }
                    };
                    self.impl_targets.insert(imp.id, id);
                    let mut gmap = HashMap::new();
                    for g in &imp.generics {
                        gmap.insert(g.name.clone(), Type::Generic(g.name.clone()));
                    }
                    let target_gens: Vec<GenericParam> = if is_enum {
                        self.enum_defs
                            .get(&id)
                            .map_or(vec![], |e| e.generics.clone())
                    } else {
                        self.struct_defs
                            .get(&id)
                            .map_or(vec![], |s| s.generics.clone())
                    };
                    let type_args: Vec<Type> = if imp.type_args.is_empty() {
                        target_gens
                            .iter()
                            .map(|g| {
                                gmap.entry(g.name.clone())
                                    .or_insert_with(|| Type::Generic(g.name.clone()))
                                    .clone()
                            })
                            .collect()
                    } else {
                        let target_gen_names: HashSet<&str> =
                            target_gens.iter().map(|g| g.name.as_str()).collect();
                        let mut undeclared_gens: Vec<String> = Vec::new();
                        if imp.generics.is_empty() {
                            for te in &imp.type_args {
                                if let TypeExpr::Named { path, args } = te
                                    && path.len() == 1
                                    && args.is_empty()
                                {
                                    let tname = path[0].as_str();
                                    if target_gen_names.contains(tname)
                                        && !env_types.contains_key(tname)
                                        && ty_hint_to_type(tname).is_none()
                                        && !undeclared_gens.iter().any(|x| x == tname)
                                    {
                                        undeclared_gens.push(tname.to_string());
                                    }
                                }
                            }
                            if !undeclared_gens.is_empty() {
                                let params_str = undeclared_gens.join(", ");
                                let args_str: Vec<String> = imp
                                    .type_args
                                    .iter()
                                    .map(crate::parser::format_type_expr)
                                    .collect();
                                let first = &undeclared_gens[0];
                                self.errors.push(CompileError::new(
                                    imp.line,
                                    format!(
                                        "параметр типа «{first}» не объявлен в заголовке impl: напишите «impl <{params_str}> {}<{}>:»",
                                        imp.target,
                                        args_str.join(", ")
                                    ),
                                ));
                                for ug in &undeclared_gens {
                                    gmap.insert(ug.clone(), Type::Generic(ug.clone()));
                                }
                            }
                        }
                        imp.type_args
                            .iter()
                            .map(|te| self.resolve_type_expr(module_id, te, &gmap, imp.line))
                            .collect()
                    };
                    let self_ty = if is_enum {
                        Type::Enum {
                            id,
                            args: type_args,
                        }
                    } else {
                        Type::Struct {
                            id,
                            args: type_args,
                        }
                    };
                    for (m_pub, m_stmt) in &imp.methods {
                        if let StmtKind::FnDef {
                            name: mname,
                            params,
                            ..
                        } = &m_stmt.kind
                        {
                            let internal = format!("__impl_{id}_{mname}");
                            let key = (Scope::Module(module_id), internal.clone());
                            if let Some(prev_key) = self.impl_methods.get(&(id, mname.clone())) {
                                let msg = match self.fn_lines.get(prev_key).copied() {
                                    Some(first) => format!(
                                        "метод «{mname}» уже определён для «{}» (строка {first})",
                                        imp.target
                                    ),
                                    None => {
                                        format!(
                                            "метод «{mname}» уже определён для «{}»",
                                            imp.target
                                        )
                                    }
                                };
                                self.errors.push(CompileError::new(m_stmt.line, msg));
                                self.skipped_dup_fn_stmt_ids.insert(m_stmt.id);
                                continue;
                            }
                            let (types, ret, may_return_null) = self.init_fn_signature(
                                module_id,
                                program,
                                *m_pub,
                                mname,
                                m_stmt.id,
                                m_stmt.line,
                                params,
                                Some((id, &self_ty, &gmap, mname)),
                            );
                            self.impl_methods.insert((id, mname.clone()), key.clone());
                            if !imp.generics.is_empty() {
                                self.impl_method_generics
                                    .insert(key.clone(), imp.generics.clone());
                            }
                            self.functions.insert(
                                key.clone(),
                                FnInfo {
                                    params: types,
                                    ret,
                                    may_return_null,
                                },
                            );
                            self.fn_lines.insert(key, m_stmt.line);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn analyze_module_items_only(&mut self, module_id: usize, program: &Program) {
        let mod_scope = Scope::Module(module_id);
        let mut const_state = FlowState::default();
        self.building_const = true;
        for item in &program.items {
            if let TopItem::Const(c) = item {
                let saved_ptr64 = self.table.pointer_width_64;
                if self.is_ptr64_node(&mod_scope, c.value.id) {
                    self.table.pointer_width_64 = true;
                }
                let val_ty = self.expr(&mod_scope, &c.value, &const_state);
                self.table.pointer_width_64 = saved_ptr64;
                let final_ty = if let Some(te) = &c.ty_expr {
                    let hint_ty = self.resolve_type_expr(module_id, te, &HashMap::new(), c.line);
                    self.record_fn_tier_check(c.line, &hint_ty, &val_ty, &c.value);
                    self.unify(c.line, &hint_ty, &val_ty);
                    hint_ty
                } else if let Some(hint) = &c.ty_hint
                    && let Some(hint_ty) = ty_hint_to_type(hint)
                {
                    self.record_fn_tier_check(c.line, &hint_ty, &val_ty, &c.value);
                    self.unify(c.line, &hint_ty, &val_ty);
                    hint_ty
                } else {
                    val_ty
                };
                self.expr_types.insert(c.value.id, final_ty.clone());
                let key = (mod_scope.clone(), c.name.clone());
                if self.vars.contains_key(&key) {
                    let msg = match self.var_lines.get(&key).copied() {
                        Some(first) => {
                            format!("константа «{}» уже определена (строка {first})", c.name)
                        }
                        None => format!("константа «{}» уже определена", c.name),
                    };
                    self.errors.push(CompileError::new(c.line, msg));
                    continue;
                }
                self.vars.insert(key.clone(), final_ty);
                self.var_lines.insert(key, c.line);
                self.module_constants.insert((module_id, c.name.clone()));
                const_state.defined.insert(c.name.clone());
                const_state.nonnull.insert(c.name.clone());
            }
        }
        self.building_const = false;

        for item in &program.items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if !self.skipped_dup_fn_stmt_ids.contains(&stmt.id)
                        && let StmtKind::FnDef { name, params, body } = &stmt.kind
                    {
                        self.analyze_mod_fn_body(module_id, name, params, body, stmt.line);
                    }
                }
                TopItem::Impl(imp) => {
                    let env_types = self
                        .module_envs
                        .get(&module_id)
                        .map(|e| e.imported_types.clone())
                        .unwrap_or_default();
                    let id = match env_types.get(&imp.target) {
                        Some(TypeEntry::Struct(id)) | Some(TypeEntry::Enum(id)) => *id,
                        _ => continue,
                    };
                    for (_, m_stmt) in &imp.methods {
                        if !self.skipped_dup_fn_stmt_ids.contains(&m_stmt.id)
                            && let StmtKind::FnDef {
                                name: mname,
                                params,
                                body,
                            } = &m_stmt.kind
                        {
                            let internal = format!("__impl_{id}_{mname}");
                            self.analyze_mod_fn_body(
                                module_id,
                                &internal,
                                params,
                                body,
                                m_stmt.line,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn analyze_mod_fn_body(
        &mut self,
        module_id: usize,
        name: &str,
        params: &[String],
        body: &[Stmt],
        line: u32,
    ) {
        let mod_scope = Scope::Module(module_id);
        let fn_scope = Scope::ModFn {
            module_id,
            name: name.to_string(),
        };
        let key = (mod_scope, name.to_string());
        let mut state = FlowState::default();
        let known = self.previous.and_then(|p| p.functions.get(&key).cloned());
        let fn_params = self.functions[&key].params.clone();
        for (position, (param, ty)) in params.iter().cloned().zip(fn_params).enumerate() {
            self.var_lines
                .insert((fn_scope.clone(), param.clone()), line);
            self.vars.insert((fn_scope.clone(), param.clone()), ty);
            state.defined.insert(param.clone());
            let nonnull = known.as_ref().is_none_or(|info| {
                !matches!(info.params.get(position), Some(Type::Opt(_) | Type::Null))
            });
            if nonnull {
                state.nonnull.insert(param);
            }
        }
        let param_set: HashSet<String> = params.iter().cloned().collect();
        self.fn_params.insert(fn_scope.clone(), param_set.clone());
        let mut locals = direct_assigned_names(body);
        for (m_id, cname) in &self.module_constants {
            if *m_id == module_id && !param_set.contains(cname) {
                locals.remove(cname);
            }
        }
        self.fn_locals.insert(fn_scope.clone(), locals);
        self.block_inner(&fn_scope, body, &mut state);
    }

    fn analyze_module_program(&mut self, module_id: usize, program: &Program) {
        self.analyze_module_items_only(module_id, program);
        if module_id == ROOT_MODULE_ID {
            for item in &program.items {
                if let TopItem::Test(t) = item {
                    let test_scope = Scope::Test(t.id);
                    let mut state = FlowState::default();
                    self.block_inner(&test_scope, &t.body, &mut state);
                }
            }
        }
    }

    pub(super) fn is_unit_enum_variant_in_target(
        &self,
        scope: &Scope,
        name: &str,
        target: &Type,
    ) -> bool {
        let resolved = self.table.resolve(target);
        if let Type::Enum { id, .. } = resolved
            && let Some(edef) = self.enum_defs.get(&id)
        {
            return edef
                .variants
                .iter()
                .any(|(vn, vk)| vn == name && matches!(vk, EnumVariantInfo::Unit));
        }
        let _ = scope;
        false
    }

    fn resolve_enum_variant_for_pat(
        &mut self,
        scope: &Scope,
        line: u32,
        path: &[String],
        target: &Type,
    ) -> Option<(crate::types::TypeId, Vec<Type>, EnumVariantInfo, String)> {
        let resolved_target = self.table.resolve(target);
        match path {
            [vname] => {
                if let Type::Enum { id, args } = resolved_target {
                    let edef = self.enum_defs.get(&id)?.clone();
                    if let Some((_, vk)) = edef.variants.iter().find(|(vn, _)| vn == vname) {
                        return Some((id, args, vk.clone(), edef.name));
                    }
                    self.error(
                        line,
                        format!("у перечисления «{}» нет варианта «{vname}»", edef.name),
                    );
                    return None;
                }
                self.error(
                    line,
                    format!(
                        "вариант «{vname}» требует тип перечисления (используйте Enum::{vname})"
                    ),
                );
                None
            }
            [ename, vname] => {
                let env_id = Self::env_id_for_scope(scope);
                let entry = self
                    .module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_types.get(ename))
                    .cloned();
                let Some(TypeEntry::Enum(id)) = entry else {
                    self.error(line, format!("неизвестное перечисление «{ename}»"));
                    return None;
                };
                let edef = self.enum_defs.get(&id)?.clone();
                let args: Vec<Type> = edef.generics.iter().map(|_| self.table.fresh()).collect();
                let enum_ty = Type::Enum {
                    id,
                    args: args.clone(),
                };
                self.unify(line, target, &enum_ty);
                let resolved_args: Vec<Type> =
                    args.into_iter().map(|a| self.table.resolve(&a)).collect();
                if let Some((_, vk)) = edef.variants.iter().find(|(vn, _)| vn == vname) {
                    Some((id, resolved_args, vk.clone(), edef.name))
                } else {
                    self.error(
                        line,
                        format!("у перечисления «{}» нет варианта «{vname}»", edef.name),
                    );
                    None
                }
            }
            [mod_alias, ename, vname] => {
                let env_id = Self::env_id_for_scope(scope);
                let target_mod = self
                    .module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_modules.get(mod_alias))
                    .and_then(|ns| match ns {
                        ImportedNamespace::LocalModule(mid) => Some(*mid),
                        _ => None,
                    });
                let Some(tid) = target_mod else {
                    self.error(line, format!("неизвестный модуль «{mod_alias}»"));
                    return None;
                };
                let entry = self
                    .module_envs
                    .get(&tid)
                    .and_then(|e| e.exported_types.get(ename))
                    .cloned();
                let Some(TypeEntry::Enum(id)) = entry else {
                    self.error(
                        line,
                        format!("в модуле «{mod_alias}» нет публичного перечисления «{ename}»"),
                    );
                    return None;
                };
                let edef = self.enum_defs.get(&id)?.clone();
                let args: Vec<Type> = edef.generics.iter().map(|_| self.table.fresh()).collect();
                let enum_ty = Type::Enum {
                    id,
                    args: args.clone(),
                };
                self.unify(line, target, &enum_ty);
                let resolved_args: Vec<Type> =
                    args.into_iter().map(|a| self.table.resolve(&a)).collect();
                if let Some((_, vk)) = edef.variants.iter().find(|(vn, _)| vn == vname) {
                    Some((id, resolved_args, vk.clone(), edef.name))
                } else {
                    self.error(
                        line,
                        format!("у перечисления «{}» нет варианта «{vname}»", edef.name),
                    );
                    None
                }
            }
            _ => {
                self.error(
                    line,
                    format!("некорректный путь варианта «{}»", path.join("::")),
                );
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_variant_pat(
        &mut self,
        scope: &Scope,
        line: u32,
        path: &[String],
        args: &[MatchPat],
        target: &Type,
        arm_vars: &mut HashMap<String, String>,
        bound: &mut Vec<(String, String, Type)>,
    ) {
        if path.len() == 1 && matches!(path[0].as_str(), "Ok" | "Err") {
            let ok_ty = self.table.fresh();
            let err_ty = self.table.fresh();
            self.unify(
                line,
                target,
                &Type::Result(Box::new(ok_ty.clone()), Box::new(err_ty.clone())),
            );
            if args.len() != 1 {
                self.error(
                    line,
                    format!("вариант «{}» принимает ровно 1 аргумент", path[0]),
                );
                return;
            }
            let payload = if path[0] == "Ok" { ok_ty } else { err_ty };
            self.bind_match_pat(
                scope, line, &args[0], &payload, false, None, arm_vars, bound,
            );
            return;
        }
        let Some((id, type_args, vkind, ename)) =
            self.resolve_enum_variant_for_pat(scope, line, path, target)
        else {
            return;
        };
        let Some(edef) = self.enum_defs.get(&id).cloned() else {
            return;
        };
        let gmap: HashMap<String, Type> = edef
            .generics
            .iter()
            .map(|g| g.name.clone())
            .zip(type_args)
            .collect();
        match vkind {
            EnumVariantInfo::Unit => {
                if !args.is_empty() {
                    self.error(
                        line,
                        format!(
                            "вариант «{ename}::{}» не принимает аргументов",
                            path.last().map(String::as_str).unwrap_or("")
                        ),
                    );
                }
            }
            EnumVariantInfo::Tuple(tys) => {
                if tys.len() != args.len() {
                    self.error(
                        line,
                        format!(
                            "вариант «{ename}::{}» ожидает {} аргумент(а), получено {}",
                            path.last().map(String::as_str).unwrap_or(""),
                            tys.len(),
                            args.len()
                        ),
                    );
                    return;
                }
                for (pat, fty) in args.iter().zip(tys) {
                    let sub = Self::substitute_type(&fty, &gmap);
                    self.bind_match_pat(scope, line, pat, &sub, false, None, arm_vars, bound);
                }
            }
            EnumVariantInfo::Struct(_) => {
                self.error(
                    line,
                    format!(
                        "структурный вариант «{ename}::{}» требует синтаксиса «{{ ... }}»",
                        path.last().map(String::as_str).unwrap_or("")
                    ),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_struct_pat(
        &mut self,
        scope: &Scope,
        line: u32,
        path: &[String],
        fields: &[(String, MatchPat)],
        target: &Type,
        arm_vars: &mut HashMap<String, String>,
        bound: &mut Vec<(String, String, Type)>,
    ) {
        let env_id = Self::env_id_for_scope(scope);
        // Попробуем вариант enum (Enum::Variant { ... } или mod::Enum::Variant { ... })
        if path.len() >= 2 {
            let as_enum = if path.len() == 2 {
                self.module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_types.get(&path[0]))
                    .and_then(|te| match te {
                        TypeEntry::Enum(id) => Some(*id),
                        _ => None,
                    })
            } else if path.len() == 3 {
                self.module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_modules.get(&path[0]))
                    .and_then(|ns| match ns {
                        ImportedNamespace::LocalModule(mid) => Some(*mid),
                        _ => None,
                    })
                    .and_then(|tid| self.module_envs.get(&tid))
                    .and_then(|te| te.exported_types.get(&path[1]))
                    .and_then(|entry| match entry {
                        TypeEntry::Enum(id) => Some(*id),
                        _ => None,
                    })
            } else {
                None
            };
            if let Some(eid) = as_enum
                && let Some(edef) = self.enum_defs.get(&eid).cloned()
            {
                let args: Vec<Type> = edef.generics.iter().map(|_| self.table.fresh()).collect();
                self.unify(
                    line,
                    target,
                    &Type::Enum {
                        id: eid,
                        args: args.clone(),
                    },
                );
                let gmap: HashMap<String, Type> = edef
                    .generics
                    .iter()
                    .map(|g| g.name.clone())
                    .zip(args.into_iter().map(|a| self.table.resolve(&a)))
                    .collect();
                let vname = path.last().unwrap();
                let Some((_, EnumVariantInfo::Struct(vfields))) =
                    edef.variants.iter().find(|(n, _)| n == vname)
                else {
                    self.error(
                        line,
                        format!("у «{}» нет структурного варианта «{vname}»", edef.name),
                    );
                    return;
                };
                for (fname, fpat) in fields {
                    let Some((_, _, fty)) = vfields.iter().find(|(n, _, _)| n == fname) else {
                        self.error(
                            line,
                            format!("у варианта «{}::{vname}» нет поля «{fname}»", edef.name),
                        );
                        continue;
                    };
                    let sub = Self::substitute_type(fty, &gmap);
                    self.bind_match_pat(scope, line, fpat, &sub, false, None, arm_vars, bound);
                }
                return;
            }
        }
        // Структура: Point { x, y } или mod::Point { x, y }
        let s_id = if path.len() == 1 {
            self.module_envs
                .get(&env_id)
                .and_then(|e| e.imported_types.get(&path[0]))
                .and_then(|te| match te {
                    TypeEntry::Struct(id) => Some(*id),
                    _ => None,
                })
        } else if path.len() == 2 {
            self.module_envs
                .get(&env_id)
                .and_then(|e| e.imported_modules.get(&path[0]))
                .and_then(|ns| match ns {
                    ImportedNamespace::LocalModule(mid) => Some(*mid),
                    _ => None,
                })
                .and_then(|tid| self.module_envs.get(&tid))
                .and_then(|te| te.exported_types.get(&path[1]))
                .and_then(|entry| match entry {
                    TypeEntry::Struct(id) => Some(*id),
                    _ => None,
                })
        } else {
            None
        };
        let Some(sid) = s_id else {
            self.error(line, format!("неизвестная структура «{}»", path.join("::")));
            return;
        };
        let Some(sdef) = self.struct_defs.get(&sid).cloned() else {
            return;
        };
        let args: Vec<Type> = sdef.generics.iter().map(|_| self.table.fresh()).collect();
        self.unify(
            line,
            target,
            &Type::Struct {
                id: sid,
                args: args.clone(),
            },
        );
        let gmap: HashMap<String, Type> = sdef
            .generics
            .iter()
            .map(|g| g.name.clone())
            .zip(args.into_iter().map(|a| self.table.resolve(&a)))
            .collect();
        for (fname, fpat) in fields {
            let Some((_, fpub, fty)) = sdef.fields.iter().find(|(n, _, _)| n == fname) else {
                self.error(
                    line,
                    format!("у структуры «{}» нет поля «{fname}»", sdef.name),
                );
                continue;
            };
            if !*fpub && sdef.module_id != env_id {
                self.error(
                    line,
                    format!("поле «{fname}» структуры «{}» закрыто (не pub)", sdef.name),
                );
                continue;
            }
            let sub = Self::substitute_type(fty, &gmap);
            self.bind_match_pat(scope, line, fpat, &sub, false, None, arm_vars, bound);
        }
    }

    pub(super) fn struct_attr(
        &mut self,
        scope: &Scope,
        line: u32,
        id: crate::types::TypeId,
        type_args: &[Type],
        field_name: &str,
    ) -> Type {
        let Some(sdef) = self.struct_defs.get(&id).cloned() else {
            return self.error(line, "неизвестная структура");
        };
        let Some((_, fpub, fty)) = sdef.fields.iter().find(|(n, _, _)| n == field_name) else {
            return self.error(
                line,
                format!("у структуры «{}» нет поля «{field_name}»", sdef.name),
            );
        };
        let env_id = Self::env_id_for_scope(scope);
        if !*fpub && sdef.module_id != env_id {
            return self.error(
                line,
                format!(
                    "поле «{field_name}» структуры «{}» закрыто (не pub)",
                    sdef.name
                ),
            );
        }
        let gmap: HashMap<String, Type> = sdef
            .generics
            .iter()
            .map(|g| g.name.clone())
            .zip(type_args.iter().cloned())
            .collect();
        Self::substitute_type(fty, &gmap)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn call_impl_method(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        id: crate::types::TypeId,
        type_args: &[Type],
        mname: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        let Some(key) = self.impl_methods.get(&(id, mname.to_string())).cloned() else {
            let tname = self
                .type_names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| format!("Type#{id}"));
            return self.error_expr(expr, format!("у типа «{tname}» нет метода «{mname}»"));
        };
        if let Some(arg) = args.iter().find(|a| a.name.is_some()) {
            return self.error_expr(
                &arg.value,
                "именованные аргументы допустимы только у методов стандартной библиотеки",
            );
        }
        let env_id = Self::env_id_for_scope(scope);
        if let Scope::Module(target_mod) = key.0
            && target_mod != env_id
            && let Some(sig) = self.fn_sigs.get(&key)
            && !sig.is_pub
        {
            return self.error_expr(expr, format!("метод «{mname}» закрыт (не pub)"));
        }
        self.resolved_call_targets.insert(expr.id, key.clone());
        if self.unsafe_fns.contains(&key) {
            self.unsafe_calls.insert(expr.id);
        }
        let info = self.functions[&key].clone();
        let sig_opt = self.fn_sigs.get(&key).cloned();
        let has_self = sig_opt
            .as_ref()
            .and_then(|s| s.sig.params.first())
            .is_some_and(|p| p.name == "self")
            || info.params.len() == args.len() + 1;
        let expected_args = if has_self {
            info.params.len().saturating_sub(1)
        } else {
            info.params.len()
        };
        if args.len() != expected_args {
            return self.error_expr(
                expr,
                format!(
                    "метод «{mname}» принимает {expected_args} аргумент(а), передано {}",
                    args.len()
                ),
            );
        }
        // Инстанцируем дженерики impl-блока / метода
        let mut gmap: HashMap<String, Type> = HashMap::new();
        let type_generics: Vec<GenericParam> = self
            .struct_defs
            .get(&id)
            .map(|s| s.generics.clone())
            .or_else(|| self.enum_defs.get(&id).map(|e| e.generics.clone()))
            .unwrap_or_default();
        let mut bound_checks: Vec<(String, Type, Vec<String>, bool)> = Vec::new();
        if let Some(imp_gens) = self.impl_method_generics.get(&key).cloned() {
            for (g, targ) in type_generics.iter().zip(type_args) {
                if !g.bounds.is_empty() {
                    bound_checks.push((g.name.clone(), targ.clone(), g.bounds.clone(), false));
                }
            }
            for g in &imp_gens {
                let tv = self.table.fresh();
                gmap.insert(g.name.clone(), tv.clone());
                bound_checks.push((g.name.clone(), tv, g.bounds.clone(), true));
            }
        } else {
            for (g, targ) in type_generics.iter().zip(type_args) {
                gmap.insert(g.name.clone(), targ.clone());
                bound_checks.push((g.name.clone(), targ.clone(), g.bounds.clone(), true));
            }
        }
        if let Some(sig) = &sig_opt {
            for g in &sig.sig.generics {
                let tv = self.table.fresh();
                gmap.insert(g.name.clone(), tv.clone());
                bound_checks.push((g.name.clone(), tv, g.bounds.clone(), true));
            }
        }
        let mut offset = 0usize;
        if has_self {
            if let Some(p0) = sig_opt.as_ref().and_then(|s| s.sig.params.first())
                && p0.ownership == crate::ast::OwnershipMode::Mut
            {
                self.mark_mutated(scope, recv);
            }
            if let Some(self_param_ty) = info.params.first() {
                let sub = Self::substitute_type(self_param_ty, &gmap);
                let recv_ty = if self.struct_defs.contains_key(&id) {
                    Type::Struct {
                        id,
                        args: type_args.to_vec(),
                    }
                } else {
                    Type::Enum {
                        id,
                        args: type_args.to_vec(),
                    }
                };
                self.unify_expr(recv, &sub, &recv_ty);
            }
            offset = 1;
        }
        for (idx, (arg, param_ty)) in args.iter().zip(info.params.iter().skip(offset)).enumerate() {
            if sig_opt
                .as_ref()
                .and_then(|s| s.sig.params.get(offset + idx))
                .is_some_and(|p| p.ownership == crate::ast::OwnershipMode::Mut)
            {
                self.mark_mutated(scope, &arg.value);
            }
            let ty = self.expr(scope, &arg.value, state);
            if let ExprKind::Name(arg_name) = &arg.value.kind {
                self.check_stored_lambda_use(arg.value.line, scope, arg_name, state);
            }
            let sub = Self::substitute_type(param_ty, &gmap);
            self.unify_arg_to_param(&arg.value, &sub, &ty);
        }
        let callee_scope = Self::body_scope_for_fn_key(&key);
        let caller_root = self.lambda_root(scope);
        let caller_is_fn = matches!(caller_root, Scope::Fn { .. } | Scope::ModFn { .. });
        for (gname, bound_ty, bounds, attach_callee) in bound_checks {
            if attach_callee && caller_is_fn {
                self.generic_call_edges.push((
                    caller_root.clone(),
                    callee_scope.clone(),
                    gname.clone(),
                    bound_ty.clone(),
                ));
            }
            self.deferred_generic_bounds.push(DeferredGenericBound {
                line: expr.line,
                callee_scope: attach_callee.then(|| callee_scope.clone()),
                param_name: gname,
                concrete: bound_ty,
                explicit_bounds: bounds,
            });
        }
        let ret = match self.table.resolve(&info.ret) {
            Type::Var(_) => self
                .previous
                .and_then(|p| p.functions.get(&key))
                .map(|f| f.ret.clone())
                .filter(|ret| !matches!(ret, Type::Var(_) | Type::Error))
                .unwrap_or(info.ret.clone()),
            known => known,
        };
        let sub_ret = Self::substitute_type(&ret, &gmap);
        let may_return_null = info.may_return_null
            || self
                .previous
                .is_some_and(|p| p.functions.get(&key).is_some_and(|f| f.may_return_null));
        if may_return_null && !matches!(sub_ret, Type::Opt(_)) {
            return Type::Opt(Box::new(sub_ret));
        }
        sub_ret
    }

    fn check_deferred_generic_bounds(&mut self) {
        let checks = std::mem::take(&mut self.deferred_generic_bounds);
        for check in checks {
            let mut all_bounds: Vec<String> = check.explicit_bounds;
            if let Some(cscope) = &check.callee_scope
                && let Some(inf_map) = self.inferred_fn_bounds.get(cscope)
                && let Some(inf_bounds) = inf_map.get(&check.param_name)
            {
                for b in inf_bounds {
                    if !all_bounds.iter().any(|x| x == b) {
                        all_bounds.push(b.clone());
                    }
                }
            }
            self.check_generic_bounds(check.line, &check.concrete, &all_bounds);
        }
    }

    fn check_generic_bounds(&mut self, line: u32, concrete: &Type, bounds: &[String]) {
        if bounds.is_empty() {
            return;
        }
        let resolved = self.table.resolve(concrete);
        if matches!(
            resolved,
            Type::Var(_) | Type::Error | Type::Never | Type::Generic(_)
        ) {
            return;
        }
        for b in bounds {
            if !self.type_implements_bound(&resolved, b) {
                let what = self.type_name(&resolved);
                self.error(
                    line,
                    format!("тип {what} не удовлетворяет ограничению «{b}»"),
                );
            }
        }
    }

    fn type_implements_bound(&self, ty: &Type, bound: &str) -> bool {
        match bound {
            "Send" | "Sync" => {
                type_is_send_sync_rec(ty, &self.struct_defs, &self.enum_defs, &mut HashSet::new())
            }
            "Clone" => type_can_clone_with_mode(
                ty,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Copy" => is_copy_rec(
                ty,
                &[],
                &self.struct_defs,
                &self.enum_defs,
                &mut HashSet::new(),
                PredicateMode::BoundCheck,
            ),
            "PartialEq" => can_derive_comparison_with_mode(
                ty,
                ComparisonTrait::PartialEq,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Eq" => can_derive_comparison_with_mode(
                ty,
                ComparisonTrait::Eq,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "PartialOrd" => can_derive_comparison_with_mode(
                ty,
                ComparisonTrait::PartialOrd,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Ord" => can_derive_comparison_with_mode(
                ty,
                ComparisonTrait::Ord,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Hash" => can_derive_comparison_with_mode(
                ty,
                ComparisonTrait::Hash,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Debug" => type_can_debug_with_mode(
                ty,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            "Show" => {
                let custom = self.custom_show_type_ids(!self.opts.alloc);
                type_can_show_with_mode(
                    ty,
                    !self.opts.alloc,
                    &self.struct_defs,
                    &self.enum_defs,
                    &custom,
                    PredicateMode::BoundCheck,
                    false,
                )
            }
            "Display" => {
                let custom = self.custom_show_type_ids(!self.opts.alloc);
                type_can_show_with_mode(
                    ty,
                    !self.opts.alloc,
                    &self.struct_defs,
                    &self.enum_defs,
                    &custom,
                    PredicateMode::BoundCheck,
                    true,
                )
            }
            "AocCmp" => type_can_aoc_cmp_with_mode(
                ty,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ),
            _ => true,
        }
    }

    fn custom_show_type_ids(&self, core_only: bool) -> HashSet<crate::types::TypeId> {
        let alloc = !core_only;
        let mut out = HashSet::new();
        for &id in self.struct_defs.keys().chain(self.enum_defs.keys()) {
            if find_custom_show_method(
                id,
                alloc,
                &self.functions,
                &self.impl_methods,
                &self.fn_sigs,
                |t| self.table.resolve(t),
            )
            .is_some()
            {
                out.insert(id);
            }
        }
        out
    }

    /// Определения функций в порядке следования: в какой секции и с каким номером оператора.
    fn function_defs(&self) -> Vec<(Scope, usize)> {
        let mut defs = Vec::new();
        for section in &self.program.sections {
            if section.kind == SectionKind::Const {
                continue;
            }
            for (index, stmt) in section.body.iter().enumerate() {
                if matches!(stmt.kind, StmtKind::FnDef { .. })
                    && !self.skipped_dup_fn_stmt_ids.contains(&stmt.id)
                {
                    defs.push((Scope::from_section(section.kind), index));
                }
            }
        }
        defs
    }

    fn function_body(&mut self, owner: &Scope, index: usize, common_state: &FlowState) {
        let section = self
            .program
            .sections
            .iter()
            .find(|s| s.kind != SectionKind::Const && Scope::from_section(s.kind) == *owner)
            .expect("секция функции существует");
        let StmtKind::FnDef {
            name, params, body, ..
        } = &section.body[index].kind
        else {
            unreachable!("индекс указывает на определение функции");
        };
        let scope = Scope::Fn {
            section: section.kind,
            name: name.clone(),
        };
        let fn_line = section.body[index].line;
        let key = (owner.clone(), name.clone());
        let mut state = FlowState::default();
        // типы параметров известны только из предыдущего прохода: параметр «может отсутствовать»
        // не считается проверенным
        let known = self.previous.and_then(|p| p.functions.get(&key).cloned());
        let params_with_types = params
            .iter()
            .cloned()
            .zip(self.functions[&key].params.clone());
        for (position, (param, ty)) in params_with_types.enumerate() {
            self.var_lines
                .insert((scope.clone(), param.clone()), fn_line);
            self.vars.insert((scope.clone(), param.clone()), ty);
            state.defined.insert(param.clone());
            let nonnull = known.as_ref().is_none_or(|info| {
                !matches!(info.params.get(position), Some(Type::Opt(_) | Type::Null))
            });
            if nonnull {
                state.nonnull.insert(param.clone());
            }
        }
        for common in self.common_names() {
            if params.contains(&common) || !common_state.defined.contains(&common) {
                continue;
            }
            if !self.common_is_optional(&common) {
                state.nonnull.insert(common.clone());
            }
            state.defined.insert(common);
        }
        let param_set: HashSet<String> = params.iter().cloned().collect();
        self.fn_params.insert(scope.clone(), param_set.clone());
        let mut locals = direct_assigned_names(body);
        for c in &self.constants {
            if !param_set.contains(c) {
                locals.remove(c);
            }
        }
        self.fn_locals.insert(scope.clone(), locals);
        self.block_inner(&scope, body, &mut state);
    }

    /// Общие переменные в алфавитном порядке: результат не зависит от порядка хэш-таблицы.
    fn common_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .vars
            .keys()
            .filter(|(scope, _)| *scope == Scope::Common)
            .map(|(_, name)| name.clone())
            .collect();
        names.sort();
        names
    }

    /// Тип общей переменной «может отсутствовать»? Во время первого прохода неизвестно — считаем, что нет.
    fn common_is_optional(&self, name: &str) -> bool {
        self.previous.is_some_and(|p| {
            matches!(
                p.vars.get(&(Scope::Common, name.to_string())),
                Some(Type::Opt(_) | Type::Null)
            )
        })
    }

    fn finish(mut self) -> (Analysis, Vec<CompileError>) {
        let program = self.program;
        // тип проверенного значения может выясниться позже (например, best = i в конце тела цикла):
        // доводим отложенные ограничения до неподвижной точки, пока есть прогресс
        let mut pending = std::mem::take(&mut self.pending_strip);
        loop {
            let mut stuck = Vec::new();
            let mut progress = false;
            for (inner, source, line) in pending.drain(..) {
                match self.table.resolve(&source) {
                    // тип неизвестен или переменная бывает только null: внутреннему типу ничего
                    // не известно — он возьмёт тип из контекста, как пустой список
                    Type::Var(_) | Type::Null => stuck.push((inner, source, line)),
                    Type::Opt(x) => {
                        self.unify(line, &inner, &x);
                        progress = true;
                    }
                    other => {
                        self.unify(line, &inner, &other);
                        progress = true;
                    }
                }
            }
            if !progress {
                break;
            }
            pending = stuck;
        }
        // переменная цикла получает элементы последовательности: её тип совместим с типом элемента
        for (var, element, line) in std::mem::take(&mut self.loop_bindings) {
            match self.table.resolve(&var) {
                Type::Opt(inner) => self.unify(line, &inner, &element),
                Type::Null => {
                    // x = null внутри тела: элемент последовательности — всё равно числа
                    let index = self.table.fresh_index();
                    self.table.rebind_optional(&var, index);
                    let Type::Opt(inner) = self.table.resolve(&var) else {
                        unreachable!("только что сделали «может отсутствовать»")
                    };
                    self.unify(line, &inner, &element);
                }
                _ => self.unify(line, &var, &element),
            }
        }
        for (param, arg, line, col, ptr64) in std::mem::take(&mut self.pending_args) {
            let arg_clean = match self.table.resolve(&arg) {
                Type::Opt(inner) => *inner,
                Type::Null | Type::Error => continue,
                other => other,
            };
            let saved_ptr64 = self.table.pointer_width_64;
            if ptr64 {
                self.table.pointer_width_64 = true;
            }
            match self.table.resolve(&param) {
                Type::Opt(p_inner) => self.unify_at(line, col, &p_inner, &arg_clean),
                Type::Null => {
                    let idx = self.table.fresh_index();
                    self.table.rebind_optional(&param, idx);
                    self.unify_at(line, col, &Type::Var(idx), &arg_clean);
                }
                _ => self.unify_at(line, col, &param, &arg_clean),
            }
            self.table.pointer_width_64 = saved_ptr64;
        }
        for (line, col, lit_ty, neg, mag, ptr64) in std::mem::take(&mut self.int_lit_exprs) {
            if self.table.flex_of(&lit_ty).is_some()
                && !crate::types::fits_int_literal(neg, mag, &Type::Int, ptr64)
            {
                let msg = "целый литерал выходит за пределы типа int (i64): укажите явный тип (например, u64 или u128)".to_string();
                match col {
                    Some(c) => self.errors.push(CompileError::with_col(line, c, msg)),
                    None => self.errors.push(CompileError::new(line, msg)),
                }
            }
        }
        self.table.realize_defaults();
        self.resolve_vis_constraints();
        self.infer_generic_fn_bounds();
        self.check_deferred_generic_bounds();
        self.check_fn_tier_coercions();
        let mut join_errors = Vec::new();
        for (line, item, strict) in std::mem::take(&mut self.join_sites) {
            if strict {
                match self.table.resolve(&item) {
                    Type::Var(_) => {
                        let _ = self.table.unify(&item, &Type::Str);
                    }
                    Type::Str | Type::Char | Type::Never | Type::Error => {}
                    other => {
                        join_errors.push(CompileError::new(
                            line,
                            format!(
                                "в join(…) ожидается список строк или символов, а здесь список {}",
                                name(&other)
                            ),
                        ));
                    }
                }
            } else {
                let resolved = self.table.resolve_default(&item);
                if matches!(resolved, Type::Var(_)) {
                    let _ = self.table.unify(&item, &Type::Str);
                } else if contains_func(&resolved) {
                    join_errors.push(CompileError::new(
                        line,
                        "функцию-значение нельзя преобразовать в строку в join",
                    ));
                }
            }
        }
        let mut null_inner = HashMap::new();
        for (key, inner) in &self.null_inner {
            null_inner.insert(key.clone(), self.table.resolve(inner));
        }
        // x = y переносит и «чего не оказалось»: тип значения y подходит и для x
        let aliases = alias_assignments(self.program);
        loop {
            let mut progress = false;
            for (scope, target, source) in &aliases {
                let from = (scope.clone(), source.clone());
                if let Some(inner) = null_inner.get(&from).cloned() {
                    let to = (scope.clone(), target.clone());
                    if let Entry::Vacant(slot) = null_inner.entry(to) {
                        slot.insert(inner);
                        progress = true;
                    }
                }
            }
            if !progress {
                break;
            }
        }
        // «не удалось вывести тип» почти всегда следствие другой ошибки: такие сообщения
        // показываются, только когда больше ничего не найдено
        let mut unresolved = Vec::new();
        let mut vars = HashMap::new();
        let mut reported_lambda_tvars = HashSet::new();
        for (key, ty) in &self.vars {
            let resolved = self.table.resolve(ty);
            let line = *self.var_lines.get(key).unwrap_or(&1);
            if let Some(owner) = scope_fn_name(&key.0)
                && owner.starts_with('λ')
                && !key.1.contains('#')
                && unresolved_func_sig(&resolved)
            {
                collect_free_tvars(&resolved, &mut reported_lambda_tvars);
                let message = if key.1 == crate::parser::IMPLICIT_MATCH_ARG {
                    "не удалось вывести тип аргумента выражения match".to_string()
                } else if key.1.starts_with("__pipe_el_λ") || key.1.starts_with("__ufcs_λ") {
                    "не удалось вывести тип элемента".to_string()
                } else {
                    format!(
                        "не удалось вывести тип параметра «{}» стрелочной функции",
                        shown_name(&key.1)
                    )
                };
                unresolved.push(CompileError::new(line, message));
            }
            vars.insert(key.clone(), resolved);
        }
        for (key, resolved) in &vars {
            let line = *self.var_lines.get(key).unwrap_or(&1);
            if let Some(owner) = scope_fn_name(&key.0) {
                if owner.starts_with('λ')
                    && key.1.contains('#')
                    && let Type::Var(v) = resolved
                    && !reported_lambda_tvars.contains(v)
                {
                    let message = if key.1.starts_with(pipe::PIPE_VAR_SOURCE) {
                        "не удалось вывести тип значения в конвейере".to_string()
                    } else {
                        format!("не удалось вывести тип переменной «{}»", shown_name(&key.1))
                    };
                    unresolved.push(CompileError::new(line, message));
                }
            } else if matches!(resolved, Type::Var(_)) {
                let message = if key.1.starts_with(pipe::PIPE_VAR_SOURCE) {
                    "не удалось вывести тип значения в конвейере".to_string()
                } else {
                    format!("не удалось вывести тип переменной «{}»", shown_name(&key.1))
                };
                unresolved.push(CompileError::new(line, message));
            }
        }
        let mut expr_types = HashMap::new();
        for (id, ty) in &self.expr_types {
            expr_types.insert(*id, self.table.resolve(ty));
        }
        // элемент списка понадобился встроенной функции, а тип его так и не выяснился (список пуст)
        let mut element_errors = Vec::new();
        for (line, item, function) in std::mem::take(&mut self.element_uses) {
            if matches!(self.table.resolve(&item), Type::Var(_)) {
                element_errors.push(CompileError::new(
                    line,
                    format!("не удалось вывести тип элемента списка в {function}: список пуст или элементы не заданы"),
                ));
            }
        }
        let mut key_errors = Vec::new();
        for (line, key) in &self.key_sites {
            let resolved = self.table.resolve(key);
            if !matches!(resolved, Type::Var(_) | Type::Error)
                && !is_key_type_with_defs(&resolved, &self.struct_defs, &self.enum_defs)
            {
                key_errors.push(CompileError::new(*line, format!("ключом словаря и элементом множества может быть число, строка, символ, логическое значение или кортеж из них, а здесь {resolved}", resolved = name(&resolved))));
            }
        }
        let mut cmp_errors = Vec::new();
        for (line, item) in &self.eq_sites {
            let resolved = self.table.resolve(item);
            if matches!(
                resolved,
                Type::Var(_) | Type::Error | Type::Never | Type::Null | Type::Generic(_)
            ) {
                continue;
            }
            if contains_func(&resolved) {
                cmp_errors.push(CompileError::new(
                    *line,
                    "функцию-значение нельзя сравнивать",
                ));
            } else if !can_derive_comparison_with_mode(
                &resolved,
                ComparisonTrait::PartialEq,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ) {
                cmp_errors.push(CompileError::new(
                    *line,
                    format!(
                        "значения типа {} нельзя сравнивать на равенство (==, !=, in)",
                        self.type_name(&resolved)
                    ),
                ));
            }
        }
        for (line, item) in &self.ord_sites {
            let resolved = self.table.resolve(item);
            if matches!(
                resolved,
                Type::Var(_) | Type::Error | Type::Never | Type::Null | Type::Generic(_)
            ) {
                continue;
            }
            if contains_func(&resolved) {
                cmp_errors.push(CompileError::new(
                    *line,
                    "функцию-значение нельзя сравнивать",
                ));
            } else if !can_derive_comparison_with_mode(
                &resolved,
                ComparisonTrait::PartialOrd,
                &self.struct_defs,
                &self.enum_defs,
                PredicateMode::BoundCheck,
            ) {
                cmp_errors.push(CompileError::new(
                    *line,
                    format!(
                        "значения типа {} нельзя сравнивать на порядок (<, <=, >, >=)",
                        self.type_name(&resolved)
                    ),
                ));
            }
        }
        for (line, item) in &self.cmp_sites {
            let resolved = self.table.resolve(item);
            if matches!(
                resolved,
                Type::Var(_) | Type::Error | Type::Never | Type::Null | Type::Generic(_)
            ) {
                continue;
            }
            if contains_func(&resolved) {
                cmp_errors.push(CompileError::new(
                    *line,
                    "функцию-значение нельзя сравнивать",
                ));
            } else if !matches!(resolved, Type::ForeignRust { .. })
                && !type_can_aoc_cmp_with_mode(
                    &resolved,
                    &self.struct_defs,
                    &self.enum_defs,
                    PredicateMode::BoundCheck,
                )
            {
                cmp_errors.push(CompileError::new(
                    *line,
                    format!(
                        "значения типа {} нельзя упорядочивать и сортировать",
                        self.type_name(&resolved)
                    ),
                ));
            }
        }
        let mut functions = HashMap::new();
        for (key, info) in &self.functions {
            let name = &key.1;
            let params: Vec<Type> = info.params.iter().map(|p| self.table.resolve(p)).collect();
            let mut ret = self.table.resolve(&info.ret);
            let line = *self.fn_lines.get(key).unwrap_or(&1);
            let has_unreported = params.iter().any(|p| {
                let mut p_vars = HashSet::new();
                collect_free_tvars(p, &mut p_vars);
                matches!(p, Type::Var(_))
                    || p_vars.iter().any(|v| !reported_lambda_tvars.contains(v))
            });
            let has_explicit_sig = self.fn_sigs.get(key).is_some_and(|s| {
                s.sig.params.len() == params.len()
                    && (s.is_pub
                        || s.sig
                            .params
                            .iter()
                            .all(|p| p.ty.is_some() || p.name == "self"))
            });
            if has_unreported && !has_explicit_sig {
                let message = format!(
                    "не удалось вывести типы аргументов функции «{name}»: она ни разу не вызвана"
                );
                unresolved.push(CompileError::new(line, message));
            } else if matches!(ret, Type::Var(_)) {
                if self.value_returns.contains(key) {
                    // что именно не удалось вывести — аргументы или результат — решающий должен понять из текста
                    let message = if info.may_return_null {
                        format!(
                            "не удалось вывести тип результата функции «{name}»: она возвращает только null"
                        )
                    } else {
                        format!("не удалось вывести тип результата функции «{name}»")
                    };
                    unresolved.push(CompileError::new(line, message));
                } else {
                    // процедура: без return со значением возвращается отсутствие значения
                    ret = Type::Unit;
                }
            }
            let may_return_null = info.may_return_null;
            functions.insert(
                key.clone(),
                FnInfo {
                    params,
                    ret,
                    may_return_null,
                },
            );
        }
        crate::params::propagate_access(&mut self.common_reads, &self.call_edges);
        for (line, callee, initialized) in self.common_calls.values() {
            if let Scope::Fn { name, .. } = callee
                && let Some(reads) = self.common_reads.get(callee)
            {
                for field in reads.iter().filter(|n| !initialized.contains(*n)) {
                    self.errors.push(CompileError::new(*line, format!(
                        "функция «{name}» использует общую переменную «{field}» до её присваивания"
                    )));
                }
            }
        }
        let mut errors = std::mem::take(&mut self.errors);
        errors.append(&mut key_errors);
        errors.append(&mut element_errors);
        errors.append(&mut cmp_errors);
        errors.append(&mut join_errors);
        // одно нарушение типа может проявиться в нескольких ограничениях: оставляем одно сообщение
        // (при совпадении строки и текста предпочитаем запись с точной колонкой)
        errors.sort_by_key(|e| (e.line, e.message.clone(), e.col.is_none()));
        errors.dedup_by(|a, b| a.line == b.line && a.message == b.message);
        if errors.is_empty() {
            unresolved.sort_by_key(|e| (e.line, e.message.clone(), e.col.is_none()));
            unresolved.dedup_by(|a, b| a.line == b.line && a.message == b.message);
            errors = unresolved;
        }
        // способ передачи параметров зависит от всех функций сразу — считается отдельно
        let root_mod_opt = Some(ROOT_MODULE_ID);
        let mut explicit_ownerships: HashMap<(Scope, String), Vec<crate::ast::OwnershipMode>> =
            HashMap::new();
        for (key, resolved_sig) in &self.fn_sigs {
            explicit_ownerships.insert(
                key.clone(),
                resolved_sig
                    .sig
                    .params
                    .iter()
                    .map(|p| p.ownership)
                    .collect(),
            );
        }
        let mut param_modes = if errors.is_empty() {
            crate::params::analyze_with_modules_and_sigs(
                program,
                self.modules,
                root_mod_opt,
                &functions,
                &self.mutated,
                &self.names,
                &self.lowered,
                &self.resolved_call_targets,
                &self.impl_targets,
                &explicit_ownerships,
                &self.typed_assign_vars,
            )
        } else {
            HashMap::new()
        };
        for (key, resolved_sig) in &self.fn_sigs {
            if let Some(modes) = param_modes.get_mut(key) {
                let force_value = resolved_sig.sig.extern_abi.is_some()
                    || resolved_sig
                        .sig
                        .attrs
                        .iter()
                        .any(|a| a.name == "wasm_bindgen");
                for (idx, p) in resolved_sig.sig.params.iter().enumerate() {
                    if let Some(slot) = modes.get_mut(idx) {
                        match p.ownership {
                            crate::ast::OwnershipMode::Mut => *slot = ParamMode::Mutate,
                            crate::ast::OwnershipMode::Own => *slot = ParamMode::Value,
                            crate::ast::OwnershipMode::Default => {
                                if force_value {
                                    *slot = ParamMode::Value;
                                }
                            }
                        }
                    }
                }
            }
        }
        // косвенные изменения общих переменных (через передачу в изменяющий параметр)
        if errors.is_empty() {
            crate::params::record_indirect_common_mutations_with_modules(
                program,
                self.modules,
                root_mod_opt,
                &functions,
                &param_modes,
                &vars,
                &self.names,
                &self.lowered,
                &self.resolved_call_targets,
                &mut self.mutated_where,
            );
            let imported_consts_by_mod: HashMap<usize, HashMap<String, (usize, String)>> = self
                .module_envs
                .iter()
                .map(|(mid, env)| (*mid, env.imported_consts.clone()))
                .collect();
            // одному контейнеру нельзя занимать два аргумента вызова по ссылке
            // либо передаваться параметром функции, которая сама обращается к той же общей переменной
            errors = crate::params::aliasing_errors_full(
                program,
                self.modules,
                root_mod_opt,
                &functions,
                &param_modes,
                &vars,
                &expr_types,
                &self.names,
                &self.lowered,
                &self.resolved_call_targets,
                &self.impl_targets,
                &self.common_reads,
                &self.mutated_where,
                &self.lambda_roots,
                &self.constants,
                &self.stored_lambdas,
                &self.module_constants,
                &imported_consts_by_mod,
                &self.resolved_refs,
                &self.typed_assign_vars,
            );
        }
        let aocmeta = Some(self.build_aocmeta(&vars, &functions, &param_modes));
        let loop_elements = self
            .loop_elements
            .into_iter()
            .map(|(id, ty)| (id, self.table.resolve(&ty)))
            .collect();
        let comp_clauses = self
            .comp_clauses
            .into_iter()
            .map(|(id, clauses)| {
                let resolved = clauses
                    .into_iter()
                    .map(|(vars, ty)| (vars, self.table.resolve(&ty)))
                    .collect();
                (id, resolved)
            })
            .collect();
        let cond_payloads = self
            .cond_payloads
            .into_iter()
            .map(|(k, ty)| (k, self.table.resolve(&ty)))
            .collect();
        let common_modified_by_fns: HashSet<String> = self
            .mutated_where
            .iter()
            .filter(|(scope, _)| matches!(scope, Scope::Fn { .. }))
            .flat_map(|(_, names)| names.iter().cloned())
            .collect();
        let mut warnings = Vec::new();
        if errors.is_empty() {
            for DivVarUse {
                key,
                shown,
                op,
                line,
                col,
            } in std::mem::take(&mut self.div_var_uses)
            {
                if self.int_lit_vars.contains(&key) && vars.get(&key) == Some(&Type::Float) {
                    let op_str = if op == BinOp::Div { "/" } else { "%" };
                    let message = format!(
                        "переменная «{shown}» выведена как Float во всей секции, поэтому «{op_str}» здесь выполняет дробное деление; чтобы сохранить целое «{shown}», используйте float({shown}) в дробном выражении"
                    );
                    let warn = match col.filter(|&c| c > 0) {
                        Some(c) => CompileError::with_col(line, c, message),
                        None => CompileError::new(line, message),
                    };
                    warnings.push(warn);
                }
            }
            warnings.sort_by_key(|w| (w.line, w.message.clone(), w.col.is_none()));
            warnings.dedup_by(|a, b| a.line == b.line && a.message == b.message);
        }
        // Вычисляем уровень замыкания каждой лямбды (`FnPtr`, `Local`, `Sync`).
        let mut lambda_tiers = HashMap::new();
        for scope in self.lambda_roots.keys() {
            if !is_lambda(scope) {
                continue;
            }
            let expr_id = match scope {
                Scope::Fn { name, .. } | Scope::ModFn { name, .. } => {
                    name.strip_prefix('λ').and_then(|s| s.parse::<usize>().ok())
                }
                _ => None,
            };
            let is_sync = expr_id.and_then(|id| expr_types.get(&id)).is_some_and(|t| {
                matches!(
                    t,
                    Type::Func {
                        tier: crate::types::FuncTier::Sync,
                        ..
                    }
                )
            });
            let has_capture = self.lambda_has_capture.get(scope).copied().unwrap_or(false);
            let tier = if is_sync {
                crate::types::FuncTier::Sync
            } else if has_capture {
                crate::types::FuncTier::Local
            } else {
                crate::types::FuncTier::FnPtr
            };
            lambda_tiers.insert(scope.clone(), tier);
        }
        let vis_type_imports = self
            .module_envs
            .iter()
            .map(|(id, env)| {
                let modules = env.imported_modules.iter().filter_map(|(name, ns)| {
                    (name != "vis" && matches!(ns, ImportedNamespace::StdVis))
                        .then_some((name.clone(), "vis"))
                });
                let types = env.imported_types.iter().filter_map(|(name, entry)| {
                    matches!(entry, TypeEntry::VisScene).then_some((name.clone(), "vis::VisScene"))
                });
                let mut imports = modules.chain(types).collect::<Vec<_>>();
                imports.sort();
                (*id, imports)
            })
            .collect();
        let needs_aoc_runtime = self.needs_aoc_runtime
            // String pattern methods emit calls to aoclang::text even in Core.
            || !self.parsed_templates.is_empty()
            || self.resolved_refs.values().any(
                |r| matches!(r, ResolvedRef::Builtin(name) if AOC_PRELUDE.contains(&name.as_str())),
            );
        let analysis = Analysis {
            deferred_collection: self.deferred_collection,
            needs_aoc_runtime,
            vis_type_imports,
            table: self.table,
            expr_types,
            vars,
            functions,
            unwrapped: self.unwrapped.iter().copied().collect(),
            common_reads: self.common_reads,
            null_inner,
            names: self.names,
            diverging_loops: self.diverging_loops,
            loop_vars: self.loop_vars,
            loop_elements,
            comp_clauses,
            cond_vars: self.cond_vars,
            cond_payloads,
            match_stmt_vars: self.match_stmt_vars,
            match_expr_vars: self.match_expr_vars,
            parsed_templates: self.parsed_templates,
            mutated: self.mutated,
            mutated_exprs: self.mutated_exprs,
            mutated_where: self.mutated_where,
            common_modified_by_fns,
            common_rebound_by_fns: self.common_rebound_by_fns,
            lambda_roots: self.lambda_roots,
            stored_lambdas: self.stored_lambdas,
            param_modes,
            constants: self.constants,
            lowered: self.lowered,
            tuple_lambdas: self.tuple_lambdas,
            do_local_names: self.do_local_names,
            mutated_lambda_params: self.mutated_lambda_params,
            warnings,
            profile: self.opts.profile,
            resolved_refs: self.resolved_refs,
            resolved_call_targets: self.resolved_call_targets,
            var_lines: self.var_lines,
            typed_assign_vars: self.typed_assign_vars,
            module_constants: self.module_constants,
            host_modules: self.host_properties.iter().map(|p| p.module_id).collect(),
            struct_defs: self.struct_defs,
            enum_defs: self.enum_defs,
            type_names: self.type_names,
            fn_sigs: self.fn_sigs,
            impl_methods: self.impl_methods,
            lambda_tiers,
            aocmeta,
            unsafe_calls: self.unsafe_calls,
            unsafe_fns: self.unsafe_fns,
            extern_blocks: self.extern_blocks,
            inferred_fn_bounds: self.inferred_fn_bounds,
        };
        (analysis, errors)
    }

    fn build_aocmeta(
        &self,
        vars: &HashMap<(Scope, String), Type>,
        functions: &HashMap<(Scope, String), FnInfo>,
        param_modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    ) -> crate::meta::AocMeta {
        use crate::meta::*;
        let mut consts = Vec::new();
        for item in &self.program.items {
            if let TopItem::Const(c) = item
                && c.is_pub
            {
                let ty = vars
                    .get(&(Scope::Module(ROOT_MODULE_ID), c.name.clone()))
                    .cloned()
                    .unwrap_or(Type::Int);
                consts.push(PubConstMeta {
                    name: c.name.clone(),
                    canonical_type: canonical_type_str(&ty, &self.type_names),
                });
            }
        }
        let mut fns = Vec::new();
        for (key, rsig) in &self.fn_sigs {
            if key.0 != Scope::Module(ROOT_MODULE_ID) || !rsig.is_pub {
                continue;
            }
            let Some(finfo) = functions.get(key) else {
                continue;
            };
            let modes = param_modes.get(key);
            let mut params_meta = Vec::new();
            for (idx, pty) in finfo.params.iter().enumerate() {
                let pa = rsig.sig.params.get(idx);
                let pname = pa.map_or_else(|| format!("arg{idx}"), |p| p.name.clone());
                let own = match pa.map(|p| p.ownership) {
                    Some(crate::ast::OwnershipMode::Mut) => "mut",
                    Some(crate::ast::OwnershipMode::Own) => "own",
                    _ => "default",
                };
                let pmode = match modes.and_then(|m| m.get(idx)) {
                    Some(ParamMode::Value) => "value",
                    Some(ParamMode::Read) => "read",
                    Some(ParamMode::Mutate) => "mutate",
                    None => "value",
                };
                params_meta.push(PubParamMeta {
                    name: pname,
                    canonical_type: canonical_type_str(pty, &self.type_names),
                    ownership: own.to_string(),
                    param_mode: pmode.to_string(),
                });
            }
            let display_name = rsig
                .is_method_of
                .as_ref()
                .map_or_else(|| key.1.clone(), |(_, m)| m.clone());
            let method_of = rsig
                .is_method_of
                .as_ref()
                .and_then(|(id, _)| self.type_names.get(id).cloned());
            fns.push(PubFnMeta {
                name: display_name,
                generics: rsig
                    .sig
                    .generics
                    .iter()
                    .map(|g| GenericParamMeta {
                        name: g.name.clone(),
                        bounds: g.bounds.clone(),
                    })
                    .collect(),
                params: params_meta,
                ret: canonical_type_str(&finfo.ret, &self.type_names),
                is_method_of: method_of,
            });
        }
        let mut structs = Vec::new();
        let mut layouts = Vec::new();
        for sdef in self.struct_defs.values() {
            if sdef.module_id != ROOT_MODULE_ID || !sdef.is_pub {
                continue;
            }
            let layout = crate::meta::ReprAlignment::from_repr(sdef.repr.as_deref());
            let pack_align = layout.packed;
            let explicit_align = layout.aligned;
            let ptr_bytes = usize::from(self.opts.target.pointer_width / 8).max(1);
            let (final_size, final_align) = if sdef.is_bitfield {
                // A bitfield has repr(transparent) over its unsigned backing.
                let layout = sdef.bitfield_backing.as_ref().and_then(|ty| {
                    if *ty == Type::Usize {
                        let bytes = usize::from(self.opts.target.pointer_width) / 8;
                        Some((bytes, bytes))
                    } else {
                        crate::meta::estimated_primitive_layout_for_pointer_width(ty, ptr_bytes)
                    }
                });
                layout.unzip()
            } else if sdef.is_union {
                let mut max_size = Some(0usize);
                let mut max_align = 1usize;
                for (_, _, fty) in &sdef.fields {
                    if let Some((sz, al)) =
                        crate::meta::estimated_primitive_layout_for_pointer_width(fty, ptr_bytes)
                    {
                        let eff_al = pack_align.map_or(al, |p| al.min(p)).max(1);
                        max_align = max_align.max(eff_al);
                        if let Some(cur) = max_size {
                            max_size = Some(cur.max(sz));
                        }
                    } else {
                        max_size = None;
                    }
                }
                if pack_align.is_none()
                    && let Some(a) = explicit_align
                {
                    max_align = max_align.max(a);
                }
                let final_size = max_size.map(|sz| sz.div_ceil(max_align) * max_align);
                let final_align = final_size.map(|_| max_align);
                (final_size, final_align)
            } else {
                let mut total_size = Some(0usize);
                let mut max_align = 1usize;
                for (_, _, fty) in &sdef.fields {
                    if let Some((sz, al)) =
                        crate::meta::estimated_primitive_layout_for_pointer_width(fty, ptr_bytes)
                    {
                        let eff_al = pack_align.map_or(al, |p| al.min(p)).max(1);
                        max_align = max_align.max(eff_al);
                        if let Some(cur) = total_size {
                            let aligned = cur.div_ceil(eff_al) * eff_al;
                            total_size = Some(aligned + sz);
                        }
                    } else {
                        total_size = None;
                    }
                }
                if pack_align.is_none()
                    && let Some(a) = explicit_align
                {
                    max_align = max_align.max(a);
                }
                let final_size = total_size.map(|sz| sz.div_ceil(max_align) * max_align);
                let final_align = final_size.map(|_| max_align);
                (final_size, final_align)
            };
            let repr_str = sdef.repr.clone().unwrap_or_else(|| "rust".to_string());
            layouts.push(TypeLayoutMeta {
                name: sdef.name.clone(),
                size: final_size,
                align: final_align,
                repr: repr_str,
            });
            structs.push(PubStructMeta {
                name: sdef.name.clone(),
                generics: sdef.generics.iter().map(|g| g.name.clone()).collect(),
                fields: sdef
                    .fields
                    .iter()
                    .map(|(fnm, fpub, fty)| PubFieldMeta {
                        name: fnm.clone(),
                        is_pub: *fpub,
                        canonical_type: canonical_type_str(fty, &self.type_names),
                    })
                    .collect(),
                repr: sdef.repr.clone(),
                derives: sdef.derives.clone(),
                size: final_size,
                align: final_align,
                is_union: sdef.is_union,
                bitfield_backing: sdef
                    .bitfield_backing
                    .as_ref()
                    .map(|t| canonical_type_str(t, &self.type_names)),
            });
        }
        let mut enums = Vec::new();
        for edef in self.enum_defs.values() {
            if edef.module_id != ROOT_MODULE_ID || !edef.is_pub {
                continue;
            }
            enums.push(PubEnumMeta {
                name: edef.name.clone(),
                generics: edef.generics.iter().map(|g| g.name.clone()).collect(),
                variants: edef
                    .variants
                    .iter()
                    .map(|(vname, vk)| match vk {
                        EnumVariantInfo::Unit => PubVariantMeta {
                            name: vname.clone(),
                            kind: "unit".to_string(),
                            payload_types: Vec::new(),
                            field_names: Vec::new(),
                        },
                        EnumVariantInfo::Tuple(ts) => PubVariantMeta {
                            name: vname.clone(),
                            kind: "tuple".to_string(),
                            payload_types: ts
                                .iter()
                                .map(|t| canonical_type_str(t, &self.type_names))
                                .collect(),
                            field_names: Vec::new(),
                        },
                        EnumVariantInfo::Struct(fs) => PubVariantMeta {
                            name: vname.clone(),
                            kind: "struct".to_string(),
                            payload_types: fs
                                .iter()
                                .map(|(_, _, t)| canonical_type_str(t, &self.type_names))
                                .collect(),
                            field_names: fs.iter().map(|(n, _, _)| n.clone()).collect(),
                        },
                    })
                    .collect(),
                repr: edef.repr.clone(),
                derives: edef.derives.clone(),
            });
        }
        let mut type_aliases = Vec::new();
        for ((mid, aname), (gens, target)) in &self.type_aliases {
            if *mid != ROOT_MODULE_ID {
                continue;
            }
            let is_pub = self.program.items.iter().any(|it| match it {
                TopItem::TypeAlias(ta) => ta.name == *aname && ta.is_pub,
                _ => false,
            });
            if is_pub {
                type_aliases.push(PubTypeAliasMeta {
                    name: aname.clone(),
                    generics: gens.clone(),
                    target: canonical_type_str(target, &self.type_names),
                });
            }
        }
        consts.sort_by(|a, b| a.name.cmp(&b.name));
        fns.sort_by(|a, b| a.name.cmp(&b.name));
        structs.sort_by(|a, b| a.name.cmp(&b.name));
        enums.sort_by(|a, b| a.name.cmp(&b.name));
        type_aliases.sort_by(|a, b| a.name.cmp(&b.name));
        layouts.sort_by(|a, b| a.name.cmp(&b.name));
        let uses_float = !self.opts.fpu_forbid
            && (vars.values().any(|t| t.is_float())
                || functions.values().any(|f| f.ret.is_float()));
        let is_unsafe = !self.unsafe_fns.is_empty() || !self.unsafe_calls.is_empty();
        let is_async = self.fn_sigs.values().any(|s| s.sig.is_async);
        let server_only = web_taint::compute_server_only(
            self.program,
            self.modules,
            self.opts,
            self.root_local_imports,
            &self.resolved_refs,
            &self.resolved_call_targets,
            &self.lowered,
            &self.struct_defs,
            &self.enum_defs,
        );
        AocMeta {
            schema_version: 2,
            module_name: "module".to_string(),
            profile: match self.opts.profile {
                CompileProfile::Core => "core",
                CompileProfile::NoStd => "no_std",
                CompileProfile::Aoc => "aoc",
            }
            .to_string(),
            effects: ModuleEffects {
                is_no_std: self.opts.profile == CompileProfile::NoStd,
                uses_alloc: self.opts.alloc,
                uses_float,
                can_panic: !self.opts.forbid_implicit_panics,
                is_unsafe,
                is_async,
                server_only,
            },
            consts,
            fns,
            structs,
            enums,
            type_aliases,
            layouts,
        }
    }

    // ---------------------------------------------------------------- служебное

    /// Сообщает об ошибке и возвращает тип-заглушку, который сочетается с чем угодно.
    fn error(&mut self, line: u32, message: impl Into<String>) -> Type {
        self.error_at(line, None, message)
    }

    pub(super) fn error_at(
        &mut self,
        line: u32,
        col: Option<u32>,
        message: impl Into<String>,
    ) -> Type {
        let err = match col.filter(|&c| c > 0) {
            Some(c) => CompileError::with_col(line, c, message.into()),
            None => CompileError::new(line, message.into()),
        };
        self.errors.push(err);
        Type::Error
    }

    pub(super) fn error_expr(&mut self, expr: &Expr, message: impl Into<String>) -> Type {
        self.error_at(expr.line, (expr.col > 0).then_some(expr.col), message)
    }

    /// Аргумент `print` или `str`: у функции-значения нет текста.
    fn text_argument(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        let ty = self.expr(scope, expr, state);
        if contains_func(&self.resolved(&ty, Some(expr))) {
            self.error_expr(expr, "функцию-значение нельзя напечатать");
        }
        ty
    }

    fn unify(&mut self, line: u32, a: &Type, b: &Type) {
        self.unify_at(line, None, a, b);
    }

    fn is_raw_type_pair_error(raw: &str) -> bool {
        raw.contains(" и ")
            && !raw.contains(" или null")
            && !raw.contains("литерал")
            && !raw.contains("бесконечный")
            && !raw.contains("диапазон")
    }

    pub(super) fn is_value_pipe_expr(&self, expr: &Expr) -> bool {
        self.value_pipe_lhs_ids.contains(&expr.id)
            || (matches!(&expr.kind, ExprKind::Name(n) if n == pipe::PIPE_VAR_SOURCE)
                && self.value_pipe_active_bind.last().copied().unwrap_or(false))
    }

    pub(super) fn unify_at(&mut self, line: u32, col: Option<u32>, a: &Type, b: &Type) {
        if let Err(e) = self.table.unify(a, b) {
            let raw = e.0;
            let mut message = self.mismatch_message(line, a, b, raw.clone());
            if message == raw && Self::is_raw_type_pair_error(&raw) {
                let da = self.display_type(a);
                let db = self.display_type(b);
                if da != "_" && db != "_" && da != db {
                    message = format!("несовместимые типы: {da} и {db}");
                } else {
                    message = format!("несовместимые типы: {raw}");
                }
            }
            self.error_at(line, col, friendly(&message));
        }
    }

    /// Снимает внешнюю обёртку `Type::Var` с функционального типа уровня `FnPtr`,
    /// чтобы восходящее приведение `FnPtr -> Local/Sync/ExternC` при унификации с целью
    /// не перепривязывало переменную типа источника (например `f: fn(int) -> int`).
    pub(super) fn unwrap_fnptr_source(&self, ty: &Type) -> Type {
        match self.table.resolve(ty) {
            r @ Type::Func {
                tier: crate::types::FuncTier::FnPtr,
                ..
            } => r,
            _ => ty.clone(),
        }
    }

    pub(super) fn record_fn_tier_check(
        &mut self,
        line: u32,
        expected: &Type,
        actual: &Type,
        value_expr: &Expr,
    ) {
        let is_lit_lambda = matches!(value_expr.kind, ExprKind::Lambda { .. });
        self.fn_tier_checks
            .push((line, expected.clone(), actual.clone(), is_lit_lambda));
    }

    fn check_fn_tier_coercions(&mut self) {
        let checks = std::mem::take(&mut self.fn_tier_checks);
        for (line, expected, actual, is_lit_lambda) in checks {
            let exp = self.table.resolve(&expected);
            let act = self.table.resolve(&actual);
            self.check_fn_tier_pair(line, &exp, &act, is_lit_lambda);
        }
    }

    fn check_fn_tier_pair(
        &mut self,
        line: u32,
        expected: &Type,
        actual: &Type,
        is_lit_lambda: bool,
    ) {
        use crate::types::FuncTier;
        match (expected, actual) {
            (Type::Error | Type::Var(_) | Type::Never, _)
            | (_, Type::Error | Type::Var(_) | Type::Never | Type::Null) => {}
            (
                Type::Func {
                    tier: exp_t,
                    params: ep,
                    ret: er,
                },
                Type::Func {
                    tier: act_t,
                    params: ap,
                    ret: ar,
                },
            ) if ep.len() == ap.len() => {
                let ok = match (*exp_t, *act_t) {
                    (a, b) if a == b => true,
                    (FuncTier::Local | FuncTier::Sync, FuncTier::FnPtr) => true,
                    (FuncTier::ExternC, FuncTier::FnPtr) => is_lit_lambda,
                    _ => false,
                };
                if !ok {
                    let msg = match (*exp_t, *act_t) {
                        (FuncTier::FnPtr, FuncTier::Local | FuncTier::Sync) => {
                            "замыкание с захватом переменных или состоянием нельзя привести к указателю на функцию «fn(…)»"
                        }
                        (FuncTier::ExternC, FuncTier::Local | FuncTier::Sync) => {
                            "замыкание с захватом переменных или состоянием нельзя привести к «extern \"C\" fn(…)»"
                        }
                        (FuncTier::ExternC, FuncTier::FnPtr) => {
                            "указатель «fn(…)» нельзя привести к «extern \"C\" fn(…)» (используйте лямбду без захвата напрямую)"
                        }
                        (FuncTier::Sync, FuncTier::Local) => {
                            "локальное замыкание нельзя привести к потокобезопасному «@sync»"
                        }
                        _ => "несовместимые уровни функциональных типов",
                    };
                    self.error(line, msg);
                }
                for (e, a) in ep.iter().zip(ap.iter()) {
                    self.check_fn_tier_pair(line, a, e, false);
                }
                self.check_fn_tier_pair(line, er, ar, false);
            }
            (Type::Opt(e), Type::Opt(a)) => self.check_fn_tier_pair(line, e, a, false),
            (Type::Opt(e), a) => self.check_fn_tier_pair(line, e, a, is_lit_lambda),
            (Type::List(e), Type::List(a))
            | (Type::Set(e), Type::Set(a))
            | (Type::Array { elem: e, .. }, Type::Array { elem: a, .. })
            | (Type::Slice { elem: e, .. }, Type::Slice { elem: a, .. }) => {
                self.check_fn_tier_pair(line, e, a, false);
            }
            (Type::Dict(ek, ev), Type::Dict(ak, av))
            | (Type::Result(ek, ev), Type::Result(ak, av)) => {
                self.check_fn_tier_pair(line, ek, ak, false);
                self.check_fn_tier_pair(line, ev, av, false);
            }
            (Type::Tuple(es), Type::Tuple(as_)) if es.len() == as_.len() => {
                for (e, a) in es.iter().zip(as_.iter()) {
                    self.check_fn_tier_pair(line, e, a, false);
                }
            }
            (Type::Struct { id: i1, args: a1 }, Type::Struct { id: i2, args: a2 })
            | (Type::Enum { id: i1, args: a1 }, Type::Enum { id: i2, args: a2 })
                if i1 == i2 && a1.len() == a2.len() =>
            {
                for (e, a) in a1.iter().zip(a2.iter()) {
                    self.check_fn_tier_pair(line, e, a, false);
                }
            }
            _ => {}
        }
    }

    pub(super) fn unify_expr(&mut self, expr: &Expr, expected: &Type, actual: &Type) {
        self.unify_at_expr(expr.line, expr, expected, actual);
    }

    pub(super) fn unify_at_expr(&mut self, line: u32, expr: &Expr, expected: &Type, actual: &Type) {
        let col = (line == expr.line && expr.col > 0).then_some(expr.col);
        if let Err(e) = self.table.unify(expected, actual) {
            let raw = e.0;
            let mut message = self.mismatch_message(line, expected, actual, raw.clone());
            if message == raw && Self::is_raw_type_pair_error(&raw) {
                let exp = self.display_type(expected);
                let act = self.display_type(actual);
                if exp != "_" && act != "_" && exp != act {
                    message = format!("ожидался тип {exp}, а получен {act}");
                } else {
                    message = format!("несовместимые типы: {raw}");
                }
            }
            if self.is_value_pipe_expr(expr)
                && let Some(coll_kind) = self.collection_of_expected(expected, actual)
            {
                message.push_str(&format!(
                    " (слева от «|>» {coll_kind}: для обработки каждого элемента используйте «|>>»)"
                ));
            }
            self.error_at(line, col, friendly(&message));
        }
    }

    /// Первый проход: операнд — ещё неизвестный параметр функции, а второй — подвижный литерал.
    /// Такое ограничение откладывается: пусть тип параметра определит вызов (`xs * 2` может быть
    /// и числом, и списком), иначе параметр связывался бы с числом навсегда.
    fn defer_unknown(&self, left: &Type, right: &Type) -> bool {
        if self.previous.is_some() {
            return false;
        }
        let unknown = |t: &Type| self.table.is_free(t) && !self.table.is_flex_literal(t);
        (unknown(left) && self.table.is_flex_literal(right))
            || (unknown(right) && self.table.is_flex_literal(left))
    }

    /// Сообщение о несовпадении типов называет переменную и место, где она получила тип:
    /// `«xs» здесь используется как строка, но в строке 5 это список чисел`.
    fn mismatch_message(&self, line: u32, a: &Type, b: &Type, fallback: String) -> String {
        let use_display = self.prefers_display_type(a) || self.prefers_display_type(b);
        let fmt_ty = |t: &Type| {
            if use_display {
                self.display_type(t)
            } else {
                self.type_name(t)
            }
        };
        // переменная с именем, чей тип участвует в несовпадении
        let variable = |t: &Type| -> Option<Variable> {
            let Type::Var(index) = t else {
                return None;
            };
            let mut found: Vec<_> = self
                .vars
                .iter()
                .filter(|((_, name), ty)| {
                    !name.starts_with("__pipe")
                        && !name.starts_with("__ufcs")
                        && matches!(ty, Type::Var(other) if self.table.same_variable(*other, *index))
                })
                .collect();
            // место, где переменная получила тип: не строка самой ошибки, сначала — общая секция
            let line_of = |entry: &(&(Scope, String), &Type)| {
                *self
                    .var_lines
                    .get(&((entry.0).0.clone(), (entry.0).1.clone()))
                    .unwrap_or(&line)
            };
            found.sort_by_key(|entry| {
                let defined = line_of(entry);
                (
                    defined == line,
                    !matches!((entry.0).0, Scope::Common),
                    defined,
                    (entry.0).1.clone(),
                )
            });
            let ((scope, name), _) = found.first()?;
            let defined = line_of(&found[0]);
            let shown = shown_name(name).to_string();
            let ty = fmt_ty(t);
            // параметр функции пользователя или стрелочной функции
            let parameter = match scope {
                Scope::Fn { name: owner, .. } if owner.starts_with('λ') => Some(owner.clone()),
                Scope::Fn {
                    section,
                    name: owner,
                } => {
                    let key = (Scope::from_section(*section), owner.clone());
                    (self.fn_lines.get(&key) == Some(&defined)).then(|| owner.clone())
                }
                _ => None,
            };
            Some(Variable {
                name: shown,
                defined,
                ty,
                parameter,
            })
        };
        let left = variable(a);
        let right = variable(b);
        let kind = |t: &Type| fmt_ty(t);
        let known = |text: &String| !text.contains("не удалось") && text != "_";
        match (&left, &right) {
            // параметр нужен с разными типами: функции пользователя имеют один набор типов
            (Some(var), None) | (None, Some(var)) if var.parameter.is_some() => {
                let (var_ty, other_ty) = if left.is_some() { (a, b) } else { (b, a) };
                let other = kind(other_ty);
                let owner = var.parameter.clone().expect("проверено");
                if matches!(self.table.resolve_default(var_ty), Type::Func { .. })
                    && !matches!(self.table.resolve_default(other_ty), Type::Func { .. })
                    && known(&other)
                {
                    return if owner.starts_with('λ') {
                        format!(
                            "параметр «{}» стрелочной функции ожидает функцию, а передано {other}",
                            var.name
                        )
                    } else {
                        format!(
                            "параметр «{}» функции «{owner}» ожидает функцию, а передано {other}",
                            var.name
                        )
                    };
                }
                if !known(&other) || !known(&var.ty) {
                    return fallback;
                }
                if owner.starts_with('λ') {
                    let is_stored = owner
                        .strip_prefix('λ')
                        .and_then(|s| s.parse::<usize>().ok())
                        .is_some_and(|id| self.stored_lambdas.contains(&id));
                    if !is_stored {
                        return fallback;
                    }
                    format!(
                        "параметр «{}» стрелочной функции нужен с разными типами: {} и {other}: \
                         стрелочные функции имеют один набор типов, сохраните её под другим именем",
                        var.name, var.ty
                    )
                } else {
                    format!(
                        "параметр «{}» функции «{owner}» нужен с разными типами: {} и {other}: \
                         функция имеет один набор типов, дайте функции с другими типами второе имя",
                        var.name, var.ty
                    )
                }
            }
            (Some(var), None) | (None, Some(var))
                if matches!(
                    (self.table.resolve_default(a), self.table.resolve_default(b)),
                    (Type::Func { params: p1, .. }, Type::Func { params: p2, .. }) if p1.len() != p2.len()
                ) =>
            {
                let (var_ty, other_ty) = if left.is_some() { (a, b) } else { (b, a) };
                if let (Type::Func { params: p1, .. }, Type::Func { params: p2, .. }) = (
                    self.table.resolve_default(var_ty),
                    self.table.resolve_default(other_ty),
                ) {
                    format!(
                        "«{}» в строке {} принимает {}, а здесь — {}",
                        var.name,
                        var.defined,
                        crate::infer::collections::plural(
                            p1.len(),
                            "аргумент",
                            "аргумента",
                            "аргументов"
                        ),
                        crate::infer::collections::plural(
                            p2.len(),
                            "аргумент",
                            "аргумента",
                            "аргументов"
                        ),
                    )
                } else {
                    fallback
                }
            }
            (Some(var), None) if known(&kind(b)) && known(&var.ty) => {
                let other = kind(b);
                format!(
                    "«{}» здесь используется как {other}, но в строке {} это {}",
                    var.name, var.defined, var.ty
                )
            }
            (None, Some(var)) if known(&kind(a)) && known(&var.ty) => {
                let other = kind(a);
                format!(
                    "«{}» здесь используется как {other}, но в строке {} это {}",
                    var.name, var.defined, var.ty
                )
            }
            // две переменные: сообщение не зависит от порядка операндов
            (Some(x), Some(y)) if known(&x.ty) && known(&y.ty) => {
                let (first, second) = if x.defined <= y.defined {
                    (x, y)
                } else {
                    (y, x)
                };
                format!(
                    "«{}» (строка {}) — {}, а «{}» (строка {}) — {}",
                    first.name, first.defined, first.ty, second.name, second.defined, second.ty
                )
            }
            _ => fallback,
        }
    }

    /// Решённый тип выражения: во втором проходе берётся из первого, где типы уже известны.
    fn resolved(&self, ty: &Type, expr: Option<&Expr>) -> Type {
        let current = self.table.resolve(ty);
        if !matches!(current, Type::Var(_)) {
            return current;
        }
        // имя после проверки на null обозначает само значение: его тип станет известен позже,
        // а в первом проходе эта проверка ещё не делалась
        if expr.is_some_and(|e| self.unwrapped.contains(&e.id)) {
            return current;
        }
        // тип-заглушка ошибки прошлого прохода ничего не говорит о типе: он не переносится
        // подвижный литерал, взявший в прошлом проходе тип по умолчанию, остаётся подвижным:
        // `"."` рядом с символом сетки должен стать символом, а не держаться за строку
        let literal =
            expr.is_some_and(|e| matches!(e.kind, ExprKind::Int { .. } | ExprKind::Str(_)));
        if literal
            && let Some(flex) = self.table.flex_of(ty)
            && let Some(known) = self
                .previous
                .filter(|_| expr.is_some())
                .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
        {
            let default = match flex {
                Flex::IntLit { .. } => Type::Int,
                _ => Type::Str,
            };
            if *known == default {
                return current;
            }
        }
        // тип-заглушка ошибки прошлого прохода ничего не говорит о типе: он не переносится;
        // «может отсутствовать» для выражения, не являющегося именем, — следствие того, что в
        // прошлом проходе его операнд стал необязательным позже: здесь важен только тип значения
        if let Some(known) = self
            .previous
            .filter(|_| expr.is_some())
            .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
            && !matches!(known, Type::Error)
        {
            let is_name = expr.is_some_and(|e| matches!(e.kind, ExprKind::Name(_)));
            return match (&known, is_name) {
                (Type::Opt(inner), false) => (**inner).clone(),
                _ => known.clone(),
            };
        }
        current
    }

    /// Как `resolved`, но не снимает `Opt` у не-имён из предыдущего прохода — нужно для `!`, `??` и `match`.
    pub(super) fn resolved_preserving_opt(&self, ty: &Type, expr: Option<&Expr>) -> Type {
        let current = self.table.resolve(ty);
        if !matches!(current, Type::Var(_)) {
            return current;
        }
        if expr.is_some_and(|e| self.unwrapped.contains(&e.id)) {
            return current;
        }
        if let Some(known) = self
            .previous
            .filter(|_| expr.is_some())
            .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
            && !matches!(known, Type::Error)
        {
            return known.clone();
        }
        current
    }

    /// Является ли выражение вызовом встроенной функции `fail(...)` (всегда завершает выполнение).
    fn is_fail_call(&self, scope: &Scope, expr: &Expr) -> bool {
        matches!(
            &expr.kind,
            ExprKind::Call { func, .. }
                if matches!(&func.kind, ExprKind::Name(n) if n == "fail")
                    && self.function_key(scope, "fail").is_none()
                    && self.find_var(scope, "fail").is_none()
        )
    }

    fn is_optional(&self, ty: &Type, expr: Option<&Expr>) -> bool {
        // литерал не бывает null, даже если его переменная типа связана с необязательной переменной
        if expr.is_some_and(|e| {
            matches!(
                e.kind,
                ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
            )
        }) {
            return false;
        }
        matches!(self.resolved(ty, expr), Type::Opt(_) | Type::Null)
    }

    /// Проверяет, что операнд — проверенное число. `false` — ошибка уже записана.
    fn numeric(&mut self, expr: &Expr, ty: &Type) -> bool {
        if self.is_optional(ty, Some(expr)) {
            self.error_expr(expr, friendly(" или null"));
            return false;
        }
        let res = self.resolved(ty, Some(expr));
        if res.is_int() || res.is_float() || matches!(res, Type::Var(_) | Type::Never | Type::Error)
        {
            true
        } else {
            let message = format!("ожидалось число, а получено {}", name(&res));
            self.error_expr(expr, message);
            false
        }
    }

    /// Операнд `not`, `and`, `or`: логическое значение или то, что приводится к нему по истинности.
    fn require_bool(&mut self, expr: &Expr, ty: &Type) {
        match self.resolved(ty, Some(expr)) {
            Type::List(item) if matches!(*item, Type::Bool) => {
                self.error_expr(
                    expr,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Opt(inner) if matches!(&*inner, Type::List(item) if matches!(**item, Type::Bool)) =>
            {
                self.error_expr(
                    expr,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            t if t.is_int() || t.is_float() => {}
            Type::Bool
            | Type::Str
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
            | Type::AABox(_)
            | Type::Opt(_)
            | Type::Null
            | Type::Never
            | Type::Var(_)
            | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                let message = format!("ожидалось логическое значение, а получено {what}");
                self.error_expr(expr, message);
            }
        }
    }

    fn env_id_for_scope(scope: &Scope) -> usize {
        Self::module_of(scope).unwrap_or(ROOT_MODULE_ID)
    }

    fn is_ptr64_node(&self, scope: &Scope, id: usize) -> bool {
        if self.opts.target.pointer_width != 64 {
            return false;
        }
        let mod_id = Self::env_id_for_scope(scope);
        if mod_id == ROOT_MODULE_ID {
            self.program.ptr64_ids.contains(&id)
        } else {
            self.modules
                .iter()
                .find(|m| m.id == mod_id)
                .is_some_and(|m| m.program.ptr64_ids.contains(&id))
        }
    }

    pub(super) fn is_module_const(&self, module_id: usize, name: &str) -> bool {
        self.module_constants
            .contains(&(module_id, name.to_string()))
    }

    pub(super) fn is_imported_module_const(&self, module_id: usize, name: &str) -> bool {
        self.module_envs
            .get(&module_id)
            .and_then(|e| e.imported_consts.get(name))
            .is_some_and(|(target_id, orig_name)| {
                self.module_constants
                    .contains(&(*target_id, orig_name.clone()))
            })
    }

    pub(super) fn resolve_builtin_name(&self, scope: &Scope, name: &str) -> Option<String> {
        let env = self.module_envs.get(&Self::env_id_for_scope(scope))?;
        if let Some(mapped) = env.imported_builtins.get(name) {
            return Some(mapped.clone());
        }
        if env.active_builtins.contains(name) {
            return Some(name.to_string());
        }
        (env.vis_glob && vis::is_vis_module_op(name))
            .then(|| format!("{}{name}", vis::VIS_BUILTIN_PREFIX))
    }

    pub(super) fn is_builtin_active(&self, scope: &Scope, name: &str) -> bool {
        self.resolve_builtin_name(scope, name).is_some()
    }

    pub(super) fn is_path_callable(&self, scope: &Scope, segs: &[String]) -> bool {
        self.resolve_path_callable(scope, segs).is_some()
    }

    fn resolve_path_callable(&self, scope: &Scope, segs: &[String]) -> Option<PathTarget> {
        let env = self.module_envs.get(&Self::env_id_for_scope(scope))?;
        if segs.len() == 2 {
            let ns = env.imported_modules.get(&segs[0])?;
            let item = &segs[1];
            match ns {
                ImportedNamespace::LocalModule(target_id) => {
                    let target_env = self.module_envs.get(target_id)?;
                    if let Some((fn_owner, fn_name)) = target_env.exported_fns.get(item) {
                        return Some(PathTarget::ModFn(fn_owner.clone(), fn_name.clone()));
                    }
                }
                ImportedNamespace::StdAoc
                    if AOC_PRELUDE.contains(&item.as_str())
                        && self.builtin_allowed_by_policy(item) =>
                {
                    return Some(PathTarget::Builtin(item.clone()));
                }
                ImportedNamespace::StdVis if vis::is_vis_module_op(item) => {
                    return Some(PathTarget::Builtin(format!(
                        "{}{item}",
                        vis::VIS_BUILTIN_PREFIX
                    )));
                }
                _ => {}
            }
        } else if segs.len() == 3
            && env
                .imported_modules
                .get(&segs[0])
                .is_some_and(|ns| matches!(ns, ImportedNamespace::StdRoot))
            && segs[1] == "vis"
        {
            let item = &segs[2];
            if vis::is_vis_module_op(item) {
                return Some(PathTarget::Builtin(format!(
                    "{}{item}",
                    vis::VIS_BUILTIN_PREFIX
                )));
            }
        } else if segs.len() == 3 && segs[0] == "std" && segs[1] == "aoc" {
            let item = &segs[2];
            if AOC_PRELUDE.contains(&item.as_str()) && self.builtin_allowed_by_policy(item) {
                return Some(PathTarget::Builtin(item.clone()));
            }
        }
        None
    }

    fn unknown_name(&mut self, expr: &Expr, scope: &Scope, name: &str) -> Type {
        // встроенная функция без скобок: `print(bfs)` вместо `print(bfs(…))`
        if let Some(canonical) = self.resolve_builtin_name(scope, name) {
            return self.error_expr(
                expr,
                format!("«{canonical}» — встроенная функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        let message = match self.closest_name(scope, name) {
            Some(candidate) => format!("неизвестное имя «{name}»; может, «{candidate}»?"),
            None => format!("неизвестное имя «{name}»"),
        };
        self.error_expr(expr, message)
    }

    /// Ближайшее по написанию имя среди встроенных функций, видимых функций пользователя
    /// и переменных области.
    fn closest_name(&self, scope: &Scope, name: &str) -> Option<String> {
        let mut candidates: Vec<(String, bool)> = self
            .module_envs
            .get(&Self::env_id_for_scope(scope))
            .map(|env| {
                let mut v: Vec<(String, bool)> = env
                    .active_builtins
                    .iter()
                    .map(|s| (s.clone(), true))
                    .collect();
                if env.vis_glob {
                    v.extend(vis::VIS_MODULE_OPS.iter().map(|&s| (s.to_string(), true)));
                }
                v.extend(env.imported_builtins.keys().map(|s| (s.clone(), true)));
                v.extend(env.imported_fns.keys().map(|s| (s.clone(), false)));
                v.extend(env.imported_consts.keys().map(|s| (s.clone(), false)));
                v.extend(env.imported_axes.keys().map(|s| (s.clone(), false)));
                v
            })
            .unwrap_or_default();
        let own = Self::section_scope(scope);
        candidates.extend(
            self.functions
                .keys()
                .filter(|(s, _)| {
                    *s == own || (Self::module_of(scope).is_none() && *s == Scope::Common)
                })
                .map(|(_, n)| (n.clone(), false)),
        );
        candidates.extend(
            self.vars
                .iter()
                .filter(|((s, _), _)| s == scope)
                .map(|((_, n), _)| (n.clone(), false)),
        );
        if Self::module_of(scope).is_none() {
            candidates.extend(self.common_names().into_iter().map(|n| (n, false)));
        }
        candidates.retain(|(c, _)| c != name);
        let first = name.chars().next();
        candidates
            .iter()
            .filter(|(c, _)| {
                let distance = edit_distance(c, name);
                distance <= 1
                    || (distance <= 2
                        && c.chars().next() == first
                        && first.is_some()
                        && c.chars().count() >= 4)
            })
            .min_by_key(|(c, builtin)| {
                (c.chars().next() != first, *builtin, edit_distance(c, name))
            })
            .map(|(c, _)| c.clone())
    }

    fn try_unify_array_literal(
        &mut self,
        line: u32,
        expected: &Type,
        val_expr: &Expr,
        val_ty: &Type,
    ) -> bool {
        let resolved_exp = self.table.resolve(expected);
        let Type::Array { elem, len } = resolved_exp else {
            return false;
        };
        let ExprKind::List(items) = &val_expr.kind else {
            return false;
        };
        let resolved_val = self.table.resolve(val_ty);
        let Type::List(list_elem) = resolved_val else {
            return false;
        };
        if items.len() != len {
            self.error_expr(
                val_expr,
                format!(
                    "неверная длина массива: ожидалось {len} элементов, получено {}",
                    items.len()
                ),
            );
            return true;
        }
        self.unify_at_expr(line, val_expr, &elem, &list_elem);
        self.expr_types.insert(val_expr.id, expected.clone());
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn for_slice_or_array(
        &mut self,
        scope: &Scope,
        stmt: &Stmt,
        pattern: &Pattern,
        iter: &Expr,
        elem_ty: &Type,
        body: &[Stmt],
        state: &mut FlowState,
    ) {
        let mut raw_names: Vec<(Option<String>, Type)> = Vec::new();
        let elem = elem_ty.clone();
        match pattern {
            Pattern::Wild => raw_names.push((None, elem_ty.clone())),
            Pattern::Name(n) => raw_names.push((Some(n.clone()), elem_ty.clone())),
            Pattern::Tuple { parts, .. } if parts.len() == 2 => {
                for (p, t) in parts.iter().zip([Type::Usize, elem_ty.clone()]) {
                    match p {
                        Pattern::Wild => raw_names.push((None, t)),
                        Pattern::Name(n) => raw_names.push((Some(n.clone()), t)),
                        _ => {
                            self.error(
                                stmt.line,
                                "сложный образец цикла не поддерживается для среза/массива",
                            );
                            return;
                        }
                    }
                }
            }
            _ => {
                self.error(
                    stmt.line,
                    "образец цикла не поддерживается для среза/массива",
                );
                return;
            }
        }
        let names: Vec<(String, String, Type)> = raw_names
            .into_iter()
            .map(|(opt_name, ty)| match opt_name {
                None => ("_".to_string(), "_".to_string(), ty),
                Some(n) => {
                    let internal = self.push_binding(scope, &n);
                    (n, internal, ty)
                }
            })
            .collect();
        self.loop_vars.insert(
            stmt.id,
            names
                .iter()
                .map(|(_, internal, _)| internal.clone())
                .collect(),
        );
        self.loop_elements.insert(stmt.id, elem);
        let saved: Vec<(String, bool, bool)> = names
            .iter()
            .filter(|(_, internal, _)| internal != "_")
            .map(|(source, _, _)| {
                (
                    source.clone(),
                    state.defined.contains(source),
                    state.nonnull.contains(source),
                )
            })
            .collect();
        let entry = state.clone();
        self.loop_depth += 1;
        self.break_states.push(Vec::new());
        let mut current = entry.clone();
        loop {
            let mark = self.errors.len();
            let marks = (
                self.unwrapped.len(),
                self.pending_strip.len(),
                self.element_uses.len(),
                self.join_sites.len(),
                self.div_var_uses.len(),
                self.pending_args.len(),
            );
            let mut probe = current.clone();
            for (source, internal, ty) in &names {
                if internal != "_" {
                    self.define_loop_var(scope, source, internal, ty, iter, &mut probe);
                }
            }
            self.continue_states.push(Vec::new());
            let diverged = self.block(scope, body, &mut probe);
            let continues = self.continue_states.pop().unwrap_or_default();
            if let Some(exits) = self.break_states.last_mut() {
                exits.clear();
            }
            self.errors.truncate(mark);
            self.unwrapped.truncate(marks.0);
            self.pending_strip.truncate(marks.1);
            self.element_uses.truncate(marks.2);
            self.join_sites.truncate(marks.3);
            self.div_var_uses.truncate(marks.4);
            self.pending_args.truncate(marks.5);
            let iter_end = (!diverged)
                .then_some(probe)
                .into_iter()
                .chain(continues)
                .reduce(|a, b| FlowState::merge(&a, &b));
            let next = match iter_end {
                Some(end) => FlowState::merge(&entry, &end),
                None => entry.clone(),
            };
            if next == current {
                break;
            }
            current = next;
        }
        let mut body_state = current.clone();
        for (source, internal, ty) in &names {
            if internal != "_" {
                self.define_loop_var(scope, source, internal, ty, iter, &mut body_state);
            }
        }
        self.continue_states.push(Vec::new());
        let final_diverged = self.block(scope, body, &mut body_state);
        let final_continues = self.continue_states.pop().unwrap_or_default();
        self.loop_depth -= 1;
        let breaks = self.break_states.pop().unwrap_or_default();
        let mut after = entry;
        for exit in (!final_diverged)
            .then_some(body_state)
            .into_iter()
            .chain(final_continues)
            .chain(breaks)
        {
            after = FlowState::merge(&after, &exit);
        }
        *state = after;
        for (source, was_defined, was_nonnull) in saved {
            if was_defined {
                state.defined.insert(source.clone());
            } else {
                state.defined.remove(&source);
            }
            if was_nonnull {
                state.nonnull.insert(source);
            } else {
                state.nonnull.remove(&source);
            }
        }
        for (source, internal, _) in names.iter().rev() {
            if internal != "_" {
                self.pop_binding(scope, source);
            }
        }
    }

    // ---------------------------------------------------------------- операторы

    /// Выводит типы в блоке; `true` — блок заканчивается выходом (`return`, `break`, `continue`).
    fn block(&mut self, scope: &Scope, stmts: &[Stmt], state: &mut FlowState) -> bool {
        self.block_depth += 1;
        let result = self.block_inner(scope, stmts, state);
        self.block_depth -= 1;
        result
    }

    fn restore_let_binding(&mut self, binding: LetBinding, state: &mut FlowState) {
        if let Some(exits) = self.break_states.last_mut() {
            for exit in &mut exits[binding.break_mark..] {
                if binding.prev_defined {
                    exit.defined.insert(binding.name.clone());
                } else {
                    exit.defined.remove(&binding.name);
                }
                if binding.prev_nonnull {
                    exit.nonnull.insert(binding.name.clone());
                } else {
                    exit.nonnull.remove(&binding.name);
                }
            }
        }
        if let Some(continues) = self.continue_states.last_mut() {
            for cont in &mut continues[binding.continue_mark..] {
                if binding.prev_defined {
                    cont.defined.insert(binding.name.clone());
                } else {
                    cont.defined.remove(&binding.name);
                }
                if binding.prev_nonnull {
                    cont.nonnull.insert(binding.name.clone());
                } else {
                    cont.nonnull.remove(&binding.name);
                }
            }
        }
        if binding.prev_defined {
            state.defined.insert(binding.name.clone());
        } else {
            state.defined.remove(&binding.name);
        }
        if binding.prev_nonnull {
            state.nonnull.insert(binding.name.clone());
        } else {
            state.nonnull.remove(&binding.name);
        }
        self.pop_binding(&binding.scope, &binding.name);
    }

    fn block_inner(&mut self, scope: &Scope, stmts: &[Stmt], state: &mut FlowState) -> bool {
        self.let_scopes.push(Vec::new());
        let mut diverges = false;
        for stmt in stmts {
            if diverges {
                break; // после выхода код недостижим
            }
            diverges = self.stmt(scope, stmt, state);
        }
        if let Some(frame) = self.let_scopes.pop() {
            for binding in frame.into_iter().rev() {
                self.restore_let_binding(binding, state);
            }
        }
        diverges
    }

    fn stmt(&mut self, scope: &Scope, stmt: &Stmt, state: &mut FlowState) -> bool {
        let saved_ptr64 = self.table.pointer_width_64;
        if !saved_ptr64 && self.is_ptr64_node(scope, stmt.id) {
            self.table.pointer_width_64 = true;
        }
        let res = self.stmt_inner(scope, stmt, state);
        self.table.pointer_width_64 = saved_ptr64;
        res
    }

    fn stmt_inner(&mut self, scope: &Scope, stmt: &Stmt, state: &mut FlowState) -> bool {
        match &stmt.kind {
            StmtKind::Pass => false,
            StmtKind::Unsafe { body } => self.block(scope, body, state),
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => {
                let active = if crate::module_graph::eval_when_cond(cond, self.opts) {
                    Some((
                        body.as_slice(),
                        crate::module_graph::cond_implies_ptr64(cond),
                    ))
                } else {
                    otherwise.as_deref().map(|alt| (alt, false))
                };
                if let Some((branch, ptr64)) = active {
                    let saved_ptr64 = self.table.pointer_width_64;
                    if ptr64 && self.opts.target.pointer_width == 64 {
                        self.table.pointer_width_64 = true;
                    }
                    let res = self.block(scope, branch, state);
                    self.table.pointer_width_64 = saved_ptr64;
                    res
                } else {
                    false
                }
            }
            StmtKind::Expr(expr) => {
                let ty = self.expr(scope, expr, state);
                self.is_fail_call(scope, expr) || self.table.resolve(&ty) == Type::Never
            }
            StmtKind::Assert(expr) => {
                self.condition(scope, expr, state);
                false
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        stmt.line,
                        format!("«{word}» может стоять только внутри цикла"),
                    );
                } else {
                    match stmt.kind {
                        StmtKind::Break => {
                            if let Some(exits) = self.break_states.last_mut() {
                                // после цикла верно и то, что было верно на входе в break
                                exits.push(state.clone());
                            }
                        }
                        StmtKind::Continue => {
                            if let Some(continues) = self.continue_states.last_mut() {
                                // на следующей итерации верно только то, что верно и на входе в continue
                                continues.push(state.clone());
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                true
            }
            StmtKind::Return(value) => {
                if is_lambda(scope) {
                    self.error(
                        stmt.line,
                        "return недопустим внутри стрелочной функции: укажите результат последним выражением блока «do { ... }»",
                    );
                    return true;
                }
                if matches!(scope, Scope::Common | Scope::Module(_)) {
                    self.error(
                        stmt.line,
                        "return допустим только внутри функции или части задачи (part1, part2)",
                    );
                    return true;
                }
                let fn_key = match scope {
                    Scope::Fn { section, name } => {
                        Some((Scope::from_section(*section), name.clone()))
                    }
                    Scope::ModFn { module_id, name } => {
                        Some((Scope::Module(*module_id), name.clone()))
                    }
                    _ => None,
                };
                let explicit_sig = fn_key
                    .as_ref()
                    .and_then(|k| self.fn_sigs.get(k))
                    .is_some_and(|rsig| rsig.is_pub || rsig.sig.ret.is_some());
                match (value, fn_key) {
                    (None, Some(key)) if explicit_sig => {
                        let ret = self.functions[&key].ret.clone();
                        self.unify(stmt.line, &ret, &Type::Unit);
                    }
                    (None, _) => {}
                    (Some(expr), Some(key)) => {
                        let ty = self.expr(scope, expr, state);
                        if let ExprKind::Name(ret_name) = &expr.kind {
                            self.check_stored_lambda_use(stmt.line, scope, ret_name, state);
                        }
                        let resolved = self.resolved(&ty, Some(expr));
                        if resolved == Type::Never {
                            return true;
                        }
                        if explicit_sig {
                            self.value_returns.insert(key.clone());
                            let ret = self.functions[&key].ret.clone();
                            let ret_resolved = self.resolved(&ret, None);
                            if self.check_explicit_optional(
                                expr,
                                Some(expr),
                                &ret_resolved,
                                &ty,
                                true,
                            ) {
                                return true;
                            }
                            if !self.try_unify_array_literal(stmt.line, &ret_resolved, expr, &ty) {
                                self.record_fn_tier_check(expr.line, &ret, &ty, expr);
                                self.unify_to_expected(expr.line, expr, &ret, &ty);
                            }
                            return true;
                        }
                        if resolved == Type::Unit {
                            self.error_expr(
                                expr,
                                "вызов не возвращает значения: используйте отдельный вызов и пустой return",
                            );
                            return true;
                        }
                        self.value_returns.insert(key.clone());
                        let may_return_null = if matches!(expr.kind, ExprKind::Null) {
                            true
                        } else if let Type::Opt(inner) = resolved {
                            let ret = self.functions[&key].ret.clone();
                            self.unify_to_expected(expr.line, expr, &ret, &inner);
                            true
                        } else {
                            let ret = self.functions[&key].ret.clone();
                            self.unify_to_expected(expr.line, expr, &ret, &ty);
                            false
                        };
                        if may_return_null {
                            self.functions
                                .get_mut(&key)
                                .expect("функция зарегистрирована")
                                .may_return_null = true;
                        }
                    }
                    (Some(_), None) => {
                        self.error(
                            stmt.line,
                            "return со значением допустим только внутри функции",
                        );
                    }
                }
                true
            }
            StmtKind::Assign { targets, value } => {
                let ty = self.expr(scope, value, state);
                match targets.as_slice() {
                    [target] => self.bind_target(scope, target, &ty, value, state),
                    // несколько имён: распаковка `x, y = …`
                    parts => self.unpack(scope, stmt.line, parts, &ty, value, state),
                }
                false
            }
            StmtKind::TypedAssign {
                name,
                is_let,
                ty: ty_ann,
                value,
            } => {
                let val_ty = self.expr(scope, value, state);
                let resolved_name = if name == "_" {
                    "_".to_string()
                } else {
                    if *is_let && (self.block_depth > 0 || self.find_var(scope, name).is_some()) {
                        let prev_defined = state.defined.contains(name);
                        let prev_nonnull = state.nonnull.contains(name);
                        let break_mark = self.break_states.last().map_or(0, Vec::len);
                        let continue_mark = self.continue_states.last().map_or(0, Vec::len);
                        self.push_binding(scope, name);
                        if let Some(frame) = self.let_scopes.last_mut() {
                            frame.push(LetBinding {
                                scope: scope.clone(),
                                name: name.clone(),
                                prev_defined,
                                prev_nonnull,
                                break_mark,
                                continue_mark,
                            });
                        }
                    }
                    let key = self.bind_key(scope, name);
                    self.typed_assign_vars.insert(stmt.id, key.clone());
                    key
                };
                let target_id = self.synth_base;
                self.synth_base += 1;
                let target = Expr {
                    id: target_id,
                    line: stmt.line,
                    col: 0,
                    kind: ExprKind::Name(name.clone()),
                };
                if let Some(te) = ty_ann {
                    let mod_id = Self::env_id_for_scope(scope);
                    let scope_gens = self.scope_generics_map(scope);
                    let ann_ty = self.resolve_type_expr(mod_id, te, &scope_gens, stmt.line);
                    if name != "_" {
                        self.explicit_var_types
                            .insert((scope.clone(), resolved_name.clone()), ann_ty.clone());
                    }
                    self.record_fn_tier_check(stmt.line, &ann_ty, &val_ty, value);
                    if !self.check_explicit_optional(value, Some(value), &ann_ty, &val_ty, false)
                        && !self.try_unify_array_literal(stmt.line, &ann_ty, value, &val_ty)
                    {
                        self.unify_to_expected(stmt.line, value, &ann_ty, &val_ty);
                    }
                    self.bind_target(scope, &target, &ann_ty, value, state);
                } else {
                    self.bind_target(scope, &target, &val_ty, value, state);
                }
                if name != "_" {
                    self.var_lines
                        .insert((scope.clone(), resolved_name), stmt.line);
                }
                false
            }
            StmtKind::AugAssign { target, op, value } => {
                let current = self.expr(scope, target, state);
                let rhs = self.expr(scope, value, state);
                self.record_div_var_use(scope, *op, target.line, target.col, target, value);
                let ty = self.binary_type(target.line, *op, &current, target, &rhs, value);
                if let ExprKind::IndexDefault { recv, .. } = &target.kind {
                    self.unify(target.line, &current, &ty);
                    self.mark_mutated(scope, recv);
                } else {
                    self.bind_target_mode(scope, target, &ty, target, state, true);
                }
                false
            }
            StmtKind::Match { subject, arms } => self.match_stmt(scope, stmt, subject, arms, state),
            StmtKind::If { arms, otherwise } => {
                let entry = state.clone();
                let mut outcomes = Vec::new();
                let mut on_false = entry.clone(); // состояние при условии, что все прошлые условия ложны
                for (arm_idx, (cond, body)) in arms.iter().enumerate() {
                    match cond {
                        Cond::Expr(expr) => {
                            let (then_facts, else_facts) = self.condition(scope, expr, &on_false);
                            let mut then_state = on_false.clone();
                            for n in then_facts {
                                then_state.nonnull.insert(n);
                            }
                            if !self.block(scope, body, &mut then_state) {
                                outcomes.push(then_state);
                            }
                            for n in else_facts {
                                on_false.nonnull.insert(n);
                            }
                        }
                        Cond::Let { pattern, value } => {
                            let mut leaves = Vec::new();
                            self.alloc_cond_pattern_names(pattern, &mut leaves);
                            self.cond_vars.insert(
                                (stmt.id, arm_idx),
                                leaves
                                    .iter()
                                    .map(|(_, internal)| internal.clone())
                                    .collect(),
                            );
                            let payload_ty = self.unwrap_cond_let(scope, value, &on_false);
                            self.cond_payloads
                                .insert((stmt.id, arm_idx), payload_ty.clone());
                            let mut then_state = on_false.clone();
                            let diverged = self.run_cond_let_body(
                                scope,
                                pattern,
                                value,
                                &payload_ty,
                                &leaves,
                                body,
                                &mut then_state,
                            );
                            if !diverged {
                                outcomes.push(then_state);
                            }
                        }
                    }
                }
                let mut else_state = on_false;
                let else_closed = match otherwise {
                    Some(body) => self.block(scope, body, &mut else_state),
                    None => false,
                };
                if !else_closed {
                    outcomes.push(else_state);
                }
                if outcomes.is_empty() {
                    return true;
                }
                *state = outcomes
                    .into_iter()
                    .reduce(|a, b| FlowState::merge(&a, &b))
                    .expect("исходов не меньше одного");
                false
            }
            StmtKind::While { cond, body } => {
                let entry = state.clone();
                self.loop_depth += 1;
                self.break_states.push(Vec::new());
                let let_leaves = match cond {
                    Cond::Expr(_) => Vec::new(),
                    Cond::Let { pattern, .. } => {
                        let mut leaves = Vec::new();
                        self.alloc_cond_pattern_names(pattern, &mut leaves);
                        self.cond_vars.insert(
                            (stmt.id, 0),
                            leaves
                                .iter()
                                .map(|(_, internal)| internal.clone())
                                .collect(),
                        );
                        leaves
                    }
                };
                // условие и тело выполняются много раз: на входе в очередную итерацию верно только
                // то, что верно и до цикла, и в конце предыдущей итерации. Анализ идёт до
                // неподвижной точки, иначе `p = null` в конце тела не мешало бы использовать p
                // в условии и в начале следующей итерации
                let mut current = entry.clone();
                loop {
                    let mark = self.errors.len();
                    let marks = (
                        self.unwrapped.len(),
                        self.pending_strip.len(),
                        self.element_uses.len(),
                        self.join_sites.len(),
                        self.div_var_uses.len(),
                        self.pending_args.len(),
                    );
                    let mut probe = current.clone();
                    self.continue_states.push(Vec::new());
                    let diverged = match cond {
                        Cond::Expr(expr) => {
                            let (then, _) = self.condition(scope, expr, &current);
                            for n in then {
                                probe.nonnull.insert(n);
                            }
                            self.block(scope, body, &mut probe)
                        }
                        Cond::Let { pattern, value } => {
                            let payload_ty = self.unwrap_cond_let(scope, value, &current);
                            self.run_cond_let_body(
                                scope,
                                pattern,
                                value,
                                &payload_ty,
                                &let_leaves,
                                body,
                                &mut probe,
                            )
                        }
                    };
                    let continues = self.continue_states.pop().unwrap_or_default();
                    if let Some(exits) = self.break_states.last_mut() {
                        exits.clear();
                    }
                    // пробы не оставляют следов: пометки проверки и отложенные ограничения тоже
                    self.errors.truncate(mark);
                    self.unwrapped.truncate(marks.0);
                    self.pending_strip.truncate(marks.1);
                    self.element_uses.truncate(marks.2);
                    self.join_sites.truncate(marks.3);
                    self.div_var_uses.truncate(marks.4);
                    self.pending_args.truncate(marks.5);
                    let iter_end = (!diverged)
                        .then_some(probe)
                        .into_iter()
                        .chain(continues)
                        .reduce(|a, b| FlowState::merge(&a, &b));
                    let next = match iter_end {
                        Some(end) => FlowState::merge(&entry, &end),
                        None => entry.clone(),
                    };
                    if next == current {
                        break;
                    }
                    current = next;
                }
                // последний проход — с сообщениями
                let mut body_state = current.clone();
                let else_facts = match cond {
                    Cond::Expr(expr) => {
                        let (then_facts, else_facts) = self.condition(scope, expr, &current);
                        for n in &then_facts {
                            body_state.nonnull.insert(n.clone());
                        }
                        self.continue_states.push(Vec::new());
                        let _ = self.block(scope, body, &mut body_state);
                        let _ = self.continue_states.pop();
                        else_facts
                    }
                    Cond::Let { pattern, value } => {
                        let payload_ty = self.unwrap_cond_let(scope, value, &current);
                        self.cond_payloads.insert((stmt.id, 0), payload_ty.clone());
                        self.continue_states.push(Vec::new());
                        let _ = self.run_cond_let_body(
                            scope,
                            pattern,
                            value,
                            &payload_ty,
                            &let_leaves,
                            body,
                            &mut body_state,
                        );
                        let _ = self.continue_states.pop();
                        Vec::new()
                    }
                };
                self.loop_depth -= 1;
                let exits = self.break_states.pop().unwrap_or_default();
                let endless = always_true(cond);
                if endless && exits.is_empty() {
                    self.diverging_loops.insert(stmt.id);
                    return true;
                }
                self.diverging_loops.remove(&stmt.id);
                // `while true` выходит только по break; для обычного while факты ложности
                // условия верны только на нормальном выходе, но не на путях через break
                let mut after = if endless {
                    exits[0].clone()
                } else {
                    let mut normal = current.clone();
                    for n in &else_facts {
                        normal.nonnull.insert(n.clone());
                    }
                    normal
                };
                for exit in &exits[if endless { 1 } else { 0 }..] {
                    after = FlowState::merge(&after, exit);
                }
                *state = after;
                false
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                let saved_errs = self.errors.len();
                self.for_statement(scope, stmt, pattern, iter, body, state);
                if self.errors.len() > saved_errs
                    && let Some(iter_ty) = self.expr_types.get(&iter.id).cloned()
                {
                    let resolved = self.table.resolve(&iter_ty);
                    let elem_opt = match resolved {
                        Type::Array { elem, .. } | Type::Slice { elem, .. } => Some(*elem),
                        Type::Bytes => Some(Type::U8),
                        _ => None,
                    };
                    if let Some(elem_ty) = elem_opt {
                        self.errors.truncate(saved_errs);
                        self.for_slice_or_array(scope, stmt, pattern, iter, &elem_ty, body, state);
                    }
                }
                false // имена цикла видны только внутри тела
            }
            StmtKind::FnDef { .. } => {
                // функции определяются только на верхнем уровне секции/модуля: не в функции и не в ветке
                if self.block_depth > 0 || matches!(scope, Scope::Fn { .. } | Scope::ModFn { .. }) {
                    self.error(
                        stmt.line,
                        "функция определяется только на верхнем уровне секции",
                    );
                }
                false
            }
        }
    }

    fn bind_target(
        &mut self,
        scope: &Scope,
        target: &Expr,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        self.bind_target_mode(scope, target, value, value_expr, state, false);
    }

    fn bind_target_mode(
        &mut self,
        scope: &Scope,
        target: &Expr,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
        is_aug: bool,
    ) {
        match &target.kind {
            ExprKind::Name(name) if name == "_" => {
                // пропуск значения: не создаём переменную «_» и не пишем её в FlowState
                let discard = self.table.fresh();
                self.unify(target.line, &discard, value);
            }
            ExprKind::Name(name) => {
                // генерации нужно внутреннее имя и для цели присваивания
                let internal = self.bind_key(scope, name);
                let env_id = Self::env_id_for_scope(scope);
                let is_mod_const = self.is_module_const(env_id, name)
                    || (is_aug && self.is_imported_module_const(env_id, name));
                if self.building_const && *scope == Scope::Common && internal == *name {
                    let declaration = self
                        .const_declarations
                        .entry(name.clone())
                        .or_insert(target.id);
                    if *declaration != target.id {
                        let msg = match self.var_lines.get(&(Scope::Common, name.clone())).copied()
                        {
                            Some(first) => {
                                format!("константа «{name}» уже определена (строка {first})")
                            }
                            None => format!("константа «{name}» уже определена"),
                        };
                        self.error(target.line, msg);
                        return;
                    } else {
                        self.constants.insert(name.to_string());
                    }
                } else if internal == *name
                    && (self.constants.contains(name) || is_mod_const)
                    && !self
                        .fn_params
                        .get(&self.lambda_root(scope))
                        .is_some_and(|ps| ps.contains(name))
                    && !self
                        .lambda_params
                        .get(scope)
                        .is_some_and(|ps| ps.contains(name))
                {
                    self.error(
                        target.line,
                        format!(
                            "константу «{name}» нельзя изменять — скопируйте её в другую переменную"
                        ),
                    );
                }
                // Внутри стрелочной функции присваивание уже существующей внешней переменной
                // меняет именно её (а не создаёт скрытую локальную копию с тем же именем);
                // внутри `fn` составное присваивание (`c += 1` без локального `c = ...`)
                // также обновляет общую переменную из `common`.
                let allow_outer_bind = if is_lambda(scope) {
                    true
                } else {
                    is_aug && matches!(scope, Scope::Fn { .. })
                };
                if allow_outer_bind
                    && internal == *name
                    && !self.vars.contains_key(&(scope.clone(), internal.clone()))
                    && let Some((owner, owner_internal, _)) = self.find_var(scope, name)
                    && (owner != Scope::Common
                        || is_aug
                        || !matches!(self.lambda_root(scope), Scope::Fn { .. }))
                {
                    if owner == Scope::Common {
                        self.mutated.insert((Scope::Common, owner_internal.clone()));
                        self.mutated_where
                            .entry(scope.clone())
                            .or_default()
                            .insert(owner_internal.clone());
                        if matches!(self.lambda_root(scope), Scope::Fn { .. }) {
                            self.common_rebound_by_fns.insert(owner_internal.clone());
                        }
                    }
                    self.names.insert(target.id, owner_internal.clone());
                    return self.define_internal(
                        &owner,
                        name,
                        &owner_internal,
                        value,
                        value_expr,
                        state,
                    );
                }
                if is_lambda(scope)
                    && internal == *name
                    && self
                        .lambda_params
                        .get(scope)
                        .is_some_and(|ps| ps.contains(name))
                {
                    self.mutated_lambda_params
                        .insert((scope.clone(), name.to_string()));
                }
                self.names.insert(target.id, internal);
                self.define(scope, name, value, value_expr, state)
            }
            ExprKind::Index { recv, index } => {
                self.assign_index(scope, target, recv, index, value, value_expr, state)
            }
            ExprKind::Tuple(parts) => {
                self.unpack(scope, target.line, parts, value, value_expr, state)
            }
            ExprKind::Attr { recv, name } => {
                self.assign_attr(scope, target, recv, name, value, value_expr, state);
            }
            ExprKind::Path(segs) => {
                let env_id = Self::env_id_for_scope(scope);
                let is_mod_const_path = matches!(
                    self.resolved_refs.get(&target.id),
                    Some(ResolvedRef::ModConst { .. })
                ) || (segs.len() == 2
                    && self
                        .module_envs
                        .get(&env_id)
                        .and_then(|e| e.imported_modules.get(&segs[0]))
                        .and_then(|ns| match ns {
                            ImportedNamespace::LocalModule(mid) => Some(*mid),
                            _ => None,
                        })
                        .is_some_and(|mid| self.is_module_const(mid, &segs[1])));
                if is_mod_const_path {
                    self.error(
                        target.line,
                        format!(
                            "константу «{}» нельзя изменять — скопируйте её в другую переменную",
                            segs.join("::")
                        ),
                    );
                } else {
                    self.error(
                        target.line,
                        "слева от «=» может стоять только имя или элемент контейнера",
                    );
                }
            }
            _ => {
                self.error(
                    target.line,
                    "слева от «=» может стоять только имя или элемент контейнера",
                );
            }
        }
    }

    /// Переменная получает или сверяет тип и считается заданной; запоминает, точно ли она не `null`.
    /// Переменная цикла `for`: свежая переменная типа, совместимая с элементом последовательности;
    /// связывание откладывается до конца прохода.
    fn define_loop_var(
        &mut self,
        scope: &Scope,
        name: &str,
        internal: &str,
        element: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        let key = (scope.clone(), internal.to_string());
        if !self.vars.contains_key(&key) {
            let var = self.table.fresh();
            self.vars.insert(key.clone(), var.clone());
            self.var_lines.insert(key, value_expr.line);
            self.loop_bindings
                .push((var, element.clone(), value_expr.line));
        }
        state.defined.insert(name.to_string());
        if matches!(self.table.resolve(element), Type::Opt(_) | Type::Null) {
            state.nonnull.remove(name);
        } else {
            state.nonnull.insert(name.to_string());
        }
    }

    // ---------------------------------------------------------------- выражения

    fn define(
        &mut self,
        scope: &Scope,
        name: &str,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        let internal = self.bind_key(scope, name);
        self.define_internal(scope, name, &internal, value, value_expr, state);
    }

    /// Внутреннее имя переменной с учётом действующего затенения.
    fn bind_key(&self, scope: &Scope, name: &str) -> String {
        self.bindings
            .get(&(scope.clone(), name.to_string()))
            .and_then(|stack| stack.last())
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    /// Имя цикла, включения или параметр стрелочной функции затеняет внешнее имя до конца тела.
    fn push_binding(&mut self, scope: &Scope, name: &str) -> String {
        self.shadow_counter += 1;
        let internal = format!("{name}#{}", self.shadow_counter);
        self.bindings
            .entry((scope.clone(), name.to_string()))
            .or_default()
            .push(internal.clone());
        internal
    }

    fn pop_binding(&mut self, scope: &Scope, name: &str) {
        self.bindings
            .get_mut(&(scope.clone(), name.to_string()))
            .and_then(|stack| stack.pop());
    }

    fn alloc_cond_pattern_names(&mut self, pattern: &Pattern, out: &mut Vec<(String, String)>) {
        match pattern {
            Pattern::Wild => out.push(("_".to_string(), "_".to_string())),
            Pattern::Name(n) => {
                self.shadow_counter += 1;
                out.push((n.clone(), format!("{n}#{}", self.shadow_counter)));
            }
            Pattern::Tuple { parts, .. } => {
                for part in parts {
                    self.alloc_cond_pattern_names(part, out);
                }
            }
        }
    }

    pub(super) fn freshen_opt_inner(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        inner: &Type,
        line: u32,
    ) {
        if !matches!(self.table.resolve(inner), Type::Var(_)) {
            return;
        }
        let known = self
            .previous
            .and_then(|p| p.expr_types.get(&expr.id))
            .cloned()
            .or_else(|| {
                if let ExprKind::Name(n) = &expr.kind {
                    self.previous_var(scope, n)
                } else {
                    None
                }
            });
        if let Some(Type::Opt(known_inner)) = known
            && !matches!(&*known_inner, Type::Var(_) | Type::Error | Type::Null)
        {
            let shape = self.freshen_shape(&known_inner);
            self.unify(line, inner, &shape);
        }
    }

    fn unwrap_cond_let(&mut self, scope: &Scope, value: &Expr, state: &FlowState) -> Type {
        self.null_handled_uses.insert(value.id);
        let raw_ty = if let ExprKind::Name(n) = &value.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, value, &raw_state)
        } else {
            self.expr(scope, value, state)
        };
        let is_literal = matches!(
            value.kind,
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            let what = self.type_name(&raw_ty);
            return self.error(
                value.line,
                format!(
                    "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                ),
            );
        }
        match self.table.resolve(&raw_ty) {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, value, &x, value.line);
                *x
            }
            Type::Null => {
                let res = self.inner_type(&raw_ty, value.line);
                if let ExprKind::Name(n) = &value.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), res.clone());
                }
                res
            }
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&raw_ty, Some(value)) {
                Type::Opt(known) => {
                    let inner = self.inner_type(&raw_ty, value.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(value.line, &inner, &shape);
                    }
                    inner
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&raw_ty, value.line),
                Type::Never => Type::Never,
                other => {
                    let what = self.type_name(&other);
                    self.error(
                        value.line,
                        format!(
                            "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                        ),
                    )
                }
            },
            other => {
                let what = self.type_name(&other);
                self.error(
                    value.line,
                    format!(
                        "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                    ),
                )
            }
        }
    }

    fn bind_cond_pattern(
        &mut self,
        line: u32,
        pattern: &Pattern,
        payload_ty: &Type,
        leaves: &mut &[(String, String)],
        bound: &mut Vec<(String, String, Type)>,
    ) {
        match pattern {
            Pattern::Wild | Pattern::Name(_) => {
                let (src, internal) = leaves[0].clone();
                *leaves = &leaves[1..];
                bound.push((src, internal, payload_ty.clone()));
            }
            Pattern::Tuple { parts, .. } => {
                let resolved = self.table.resolve(payload_ty);
                match resolved {
                    Type::Tuple(items) if items.len() == parts.len() => {
                        for (p, item_ty) in parts.iter().zip(&items) {
                            self.bind_cond_pattern(line, p, item_ty, leaves, bound);
                        }
                    }
                    Type::Tuple(items) => {
                        self.error(
                            line,
                            format!(
                                "кортеж из {} нельзя разобрать на {}",
                                items.len(),
                                parts.len()
                            ),
                        );
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                    Type::List(item) => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &item, leaves, bound);
                        }
                    }
                    Type::Var(_) => {
                        let elem_tys: Vec<Type> =
                            (0..parts.len()).map(|_| self.table.fresh()).collect();
                        if self.previous.is_some() {
                            self.unify(line, payload_ty, &Type::Tuple(elem_tys.clone()));
                        }
                        for (p, e_ty) in parts.iter().zip(&elem_tys) {
                            self.bind_cond_pattern(line, p, e_ty, leaves, bound);
                        }
                    }
                    Type::Never => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Never, leaves, bound);
                        }
                    }
                    Type::Error => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                    other => {
                        let what = self.type_name(&other);
                        self.error(
                            line,
                            format!(
                                "значение типа {what} нельзя разобрать на {} части",
                                parts.len()
                            ),
                        );
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_cond_let_body(
        &mut self,
        scope: &Scope,
        pattern: &Pattern,
        value: &Expr,
        payload_ty: &Type,
        leaves: &[(String, String)],
        body: &[Stmt],
        body_state: &mut FlowState,
    ) -> bool {
        let mut cursor = leaves;
        let mut bound = Vec::new();
        self.bind_cond_pattern(value.line, pattern, payload_ty, &mut cursor, &mut bound);
        let saved: Vec<(String, bool, bool)> = bound
            .iter()
            .filter(|(_, internal, _)| internal != "_")
            .map(|(source, _, _)| {
                (
                    source.clone(),
                    body_state.defined.contains(source),
                    body_state.nonnull.contains(source),
                )
            })
            .collect();
        if let ExprKind::Name(src_name) = &value.kind
            && !bound.iter().any(|(s, _, _)| s == src_name)
        {
            body_state.nonnull.insert(src_name.clone());
        }
        for (source, internal, ty) in &bound {
            if internal != "_" {
                self.bindings
                    .entry((scope.clone(), source.clone()))
                    .or_default()
                    .push(internal.clone());
                self.define_loop_var(scope, source, internal, ty, value, body_state);
            }
        }
        let break_mark = self.break_states.last().map_or(0, Vec::len);
        let cont_mark = self.continue_states.last().map_or(0, Vec::len);
        let diverged = self.block(scope, body, body_state);
        if let Some(exits) = self.break_states.last_mut() {
            for exit in &mut exits[break_mark..] {
                for (source, defined, nonnull) in &saved {
                    if *defined {
                        exit.defined.insert(source.clone());
                    } else {
                        exit.defined.remove(source);
                    }
                    if *nonnull {
                        exit.nonnull.insert(source.clone());
                    } else {
                        exit.nonnull.remove(source);
                    }
                }
            }
        }
        if let Some(continues) = self.continue_states.last_mut() {
            for cont in &mut continues[cont_mark..] {
                for (source, defined, nonnull) in &saved {
                    if *defined {
                        cont.defined.insert(source.clone());
                    } else {
                        cont.defined.remove(source);
                    }
                    if *nonnull {
                        cont.nonnull.insert(source.clone());
                    } else {
                        cont.nonnull.remove(source);
                    }
                }
            }
        }
        for (source, defined, nonnull) in saved {
            if defined {
                body_state.defined.insert(source.clone());
            } else {
                body_state.defined.remove(&source);
            }
            if nonnull {
                body_state.nonnull.insert(source);
            } else {
                body_state.nonnull.remove(&source);
            }
        }
        for (source, internal, _) in bound.into_iter().rev() {
            if internal != "_" {
                self.pop_binding(scope, &source);
            }
        }
        diverged
    }

    /// Область, которой принадлежит стрелочная функция (сама функция пользователя или секция).
    fn lambda_root(&self, scope: &Scope) -> Scope {
        let mut current = scope.clone();
        while let Some(parent) = self.lambda_parents.get(&current) {
            current = parent.clone();
        }
        current
    }

    /// Переменная `name`, видимая из области `scope`: где найдена, внутреннее имя и тип.
    /// Стрелочная функция видит переменные объемлющей области; функция пользователя и секция `Aoc` — общие;
    /// модуль `Core`/`NoStd` изолирован от `Scope::Common` и видит только свои константы и импорты.
    fn find_var(&self, scope: &Scope, name: &str) -> Option<(Scope, String, Type)> {
        let mut current = scope.clone();
        loop {
            let internal = self.bind_key(&current, name);
            if let Some(ty) = self.vars.get(&(current.clone(), internal.clone())) {
                return Some((current, internal, ty.clone()));
            }
            // имя, которому функция присваивает, локально и не может обозначать общую переменную
            let assigned_here = matches!(current, Scope::Fn { .. } | Scope::ModFn { .. })
                && !is_lambda(&current)
                && self
                    .fn_locals
                    .get(&current)
                    .is_some_and(|l| l.contains(name));
            if !is_lambda(&current) {
                if assigned_here {
                    return None;
                }
                if let Some(mod_id) = Self::module_of(&current) {
                    if let Some(ty) = self.vars.get(&(Scope::Module(mod_id), name.to_string())) {
                        return Some((Scope::Module(mod_id), name.to_string(), ty.clone()));
                    }
                    if let Some((target_id, orig_name)) = self
                        .module_envs
                        .get(&mod_id)
                        .and_then(|e| e.imported_consts.get(name))
                        && let Some(ty) = self
                            .vars
                            .get(&(Scope::Module(*target_id), orig_name.clone()))
                    {
                        return Some((Scope::Module(*target_id), orig_name.clone(), ty.clone()));
                    }
                    return None;
                }
                if let Some(ty) = self.vars.get(&(Scope::Common, name.to_string())) {
                    return Some((Scope::Common, name.to_string(), ty.clone()));
                }
                if let Some((target_id, orig_name)) = self
                    .module_envs
                    .get(&ROOT_MODULE_ID)
                    .and_then(|e| e.imported_consts.get(name))
                    && let Some(ty) = self
                        .vars
                        .get(&(Scope::Module(*target_id), orig_name.clone()))
                {
                    return Some((Scope::Module(*target_id), orig_name.clone(), ty.clone()));
                }
                return None;
            }
            current = self.lambda_parents.get(&current)?.clone();
        }
    }

    /// То же по результату предыдущего прохода.
    fn previous_var(&self, scope: &Scope, name: &str) -> Option<Type> {
        let previous = self.previous?;
        let mut current = scope.clone();
        loop {
            let internal = self.bind_key(&current, name);
            if let Some(ty) = previous.vars.get(&(current.clone(), internal)) {
                return Some(ty.clone());
            }
            if !is_lambda(&current) {
                if let Some(mod_id) = Self::module_of(&current) {
                    if let Some(ty) = previous
                        .vars
                        .get(&(Scope::Module(mod_id), name.to_string()))
                    {
                        return Some(ty.clone());
                    }
                    if let Some((target_id, orig_name)) = self
                        .module_envs
                        .get(&mod_id)
                        .and_then(|e| e.imported_consts.get(name))
                    {
                        return previous
                            .vars
                            .get(&(Scope::Module(*target_id), orig_name.clone()))
                            .cloned();
                    }
                    return None;
                }
                if let Some(ty) = previous.vars.get(&(Scope::Common, name.to_string())) {
                    return Some(ty.clone());
                }
                if let Some((target_id, orig_name)) = self
                    .module_envs
                    .get(&ROOT_MODULE_ID)
                    .and_then(|e| e.imported_consts.get(name))
                {
                    return previous
                        .vars
                        .get(&(Scope::Module(*target_id), orig_name.clone()))
                        .cloned();
                }
                return None;
            }
            current = self.lambda_parents.get(&current)?.clone();
        }
    }

    fn define_internal(
        &mut self,
        scope: &Scope,
        name: &str,
        internal: &str,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        if let ExprKind::Lambda { .. } = &value_expr.kind {
            self.stored_lambdas.insert(value_expr.id);
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .insert(value_expr.id);
        } else if let ExprKind::Name(src) = &value_expr.kind
            && let Some((owner, src_internal, _)) = self.find_var(scope, src)
            && let Some(ids) = self.lambda_of_var.get(&(owner, src_internal)).cloned()
        {
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .extend(ids);
        } else if let ExprKind::Call { func, .. } = &value_expr.kind
            && let ExprKind::Name(src) = &func.kind
            && let Some((owner, src_internal, _)) = self.find_var(scope, src)
            && let Some(ids) = self.lambda_of_var.get(&(owner, src_internal)).cloned()
        {
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .extend(ids);
        }
        let key = (scope.clone(), internal.to_string());
        if let Some(fixed_ty) = self.explicit_var_types.get(&key).cloned() {
            self.record_fn_tier_check(value_expr.line, &fixed_ty, value, value_expr);
        }
        let var = match self.vars.get(&key) {
            Some(ty) => ty.clone(),
            None => {
                // в секции-части незатенённое имя общей переменной обозначает её копию — тип тот же
                let inherited = match scope {
                    Scope::Part(_) if internal == name => {
                        self.vars.get(&(Scope::Common, name.to_string())).cloned()
                    }
                    _ => None,
                };
                let var = inherited.unwrap_or_else(|| self.table.fresh());
                self.vars.insert(key.clone(), var.clone());
                self.var_lines.insert(key.clone(), value_expr.line);
                var
            }
        };
        if is_pure_int_lit(value_expr)
            || (matches!(scope, Scope::Part(_))
                && internal == name
                && self
                    .int_lit_vars
                    .contains(&(Scope::Common, name.to_string())))
        {
            self.int_lit_vars.insert(key);
        }
        // присваивание имени другого имени направлено: подстраивается цель, а не источник.
        // Иначе `best = null; best = i` (или `p = q` с необязательным p) сделало бы необязательной
        // переменную i (q) и всё, что с ней связано
        let from_name = matches!(value_expr.kind, ExprKind::Name(_));
        if from_name && self.table.is_null_bound(&var) {
            let Type::Var(index) = self.table.fresh() else {
                unreachable!("fresh создаёт переменную")
            };
            self.table.rebind_optional(&var, index);
            self.pending_strip
                .push((Type::Var(index), value.clone(), value_expr.line));
        } else if self.table.resolve(value) == Type::Null {
            let rhs = self.unwrap_fnptr_source(value);
            self.unify(value_expr.line, &var, &rhs);
        } else {
            self.unify_to_expected(value_expr.line, value_expr, &var, value);
        }
        state.defined.insert(name.to_string());
        if *scope == Scope::Common && name == internal {
            state.initialized_common.insert(name.to_string());
        }
        if self.is_optional(value, Some(value_expr)) {
            state.nonnull.remove(name);
        } else {
            state.nonnull.insert(name.to_string());
        }
    }

    // ---------------------------------------------------------------- выражения

    fn expr(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        if let Some(ty) = self.pre_inferred.remove(&expr.id) {
            return ty;
        }
        let saved_ptr64 = self.table.pointer_width_64;
        if !saved_ptr64 && self.is_ptr64_node(scope, expr.id) {
            self.table.pointer_width_64 = true;
        }
        let ty = self.expr_inner(scope, expr, state);
        self.table.pointer_width_64 = saved_ptr64;
        self.expr_types.insert(expr.id, ty.clone());
        ty
    }

    fn expr_inner(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        match &expr.kind {
            ExprKind::Int { neg, mag } => {
                let ty = self.table.fresh_flex(Flex::IntLit {
                    neg: *neg,
                    mag: *mag,
                });
                let ptr64 = self.is_ptr64_node(scope, expr.id);
                self.int_lit_exprs.push((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    ty.clone(),
                    *neg,
                    *mag,
                    ptr64,
                ));
                ty
            }
            ExprKind::Float(_) => {
                if self.opts.fpu_forbid {
                    self.error(
                        expr.line,
                        "[E_KERNEL_FPU_FORBIDDEN] вещественные литералы запрещены политикой fpu_forbid",
                    );
                    Type::Error
                } else {
                    Type::Float
                }
            }
            ExprKind::TemplateArg {
                ordinary, error, ..
            } => {
                if let Some(err) = error {
                    self.errors.push((**err).clone());
                    return Type::Error;
                }
                self.lowered.insert(expr.id, (**ordinary).clone());
                self.expr(scope, ordinary, state)
            }
            ExprKind::Str(text) => {
                if text.chars().count() == 1 {
                    self.table.fresh_flex(Flex::CharLit)
                } else {
                    Type::Str
                }
            }
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Null => Type::Null,
            ExprKind::Name(_) => self.name_use(scope, expr, state),
            ExprKind::Path(segs) => self.path_use(scope, expr, segs),
            ExprKind::StructLit { path, fields } => {
                self.struct_lit_expr(scope, expr, path, fields, state)
            }
            ExprKind::Unary { op, operand } => {
                if *op == UnOp::Neg
                    && let ExprKind::Int { neg, mag } = &operand.kind
                {
                    let folded = self.table.fresh_flex(Flex::IntLit {
                        neg: !*neg,
                        mag: *mag,
                    });
                    self.expr_types.insert(operand.id, folded.clone());
                    let ptr64 = self.is_ptr64_node(scope, expr.id);
                    self.int_lit_exprs.push((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        folded.clone(),
                        !*neg,
                        *mag,
                        ptr64,
                    ));
                    return folded;
                }
                let ty = self.expr(scope, operand, state);
                if self.unchecked(operand, &ty) {
                    Type::Error
                } else {
                    match self.resolved_fresh(expr.line, &ty, Some(operand)) {
                        Type::Never => Type::Never,
                        Type::Tuple(items) if items.len() == 2 || items.len() == 3 => {
                            let elem = self.table.fresh();
                            let mut ok = true;
                            for item in &items {
                                if !self.numeric_element(operand.line, item) {
                                    ok = false;
                                } else {
                                    self.unify(operand.line, &elem, item);
                                }
                            }
                            if ok {
                                Type::Tuple(vec![elem; items.len()])
                            } else {
                                Type::Error
                            }
                        }
                        _ if self.numeric(operand, &ty) => ty,
                        _ => Type::Error,
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let left = self.expr(scope, lhs, state);
                let right = self.expr(scope, rhs, state);
                self.record_div_var_use(scope, *op, expr.line, expr.col, lhs, rhs);
                self.binary_type(expr.line, *op, &left, lhs, &right, rhs)
            }
            ExprKind::Compare { first, rest } => self.compare(scope, expr, first, rest, state),
            ExprKind::Boolean { op, operands } => {
                // в `p != null and f(p)` и `p and f(p)` правая часть знает, что p проверено;
                // в `p == null or f(p)` правая часть выполняется, только когда p не null
                let mut current = state.clone();
                for operand in operands {
                    if matches!(operand.kind, ExprKind::Name(_)) {
                        self.null_handled_uses.insert(operand.id);
                    }
                    let ty = self.expr(scope, operand, &current);
                    self.require_bool(operand, &ty);
                    let (then, otherwise) = self.null_facts(scope, operand, &current);
                    let facts = if matches!(op, BoolOp::Or) {
                        otherwise
                    } else {
                        then
                    };
                    for name in facts {
                        current.nonnull.insert(name.clone());
                        current.local_nonnull.insert(name);
                    }
                }
                Type::Bool
            }
            ExprKind::Not(operand) => {
                if matches!(operand.kind, ExprKind::Name(_)) {
                    self.null_handled_uses.insert(operand.id);
                }
                let ty = self.expr(scope, operand, state);
                self.require_bool(operand, &ty);
                Type::Bool
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                // факты условия действуют в соответствующей ветке: `0 if p == null else p + 1`
                let (then_facts, else_facts) = self.condition(scope, cond, state);
                let mut left_state = state.clone();
                for n in then_facts {
                    left_state.nonnull.insert(n.clone());
                    left_state.local_nonnull.insert(n);
                }
                let mut right_state = state.clone();
                for n in else_facts {
                    right_state.nonnull.insert(n.clone());
                    right_state.local_nonnull.insert(n);
                }
                let left = self.expr(scope, then, &left_state);
                let right = self.expr(scope, otherwise, &right_state);
                let left_null = matches!(then.kind, ExprKind::Null);
                let right_null = matches!(otherwise.kind, ExprKind::Null);
                let left_opt = self.is_optional(&left, Some(then));
                let right_opt = self.is_optional(&right, Some(otherwise));
                let rebind_null = |this: &mut Self, ty: &Type, inner: &Type| {
                    if this.table.is_null_bound(ty) {
                        let Type::Var(index) = this.table.fresh() else {
                            unreachable!("fresh создаёт переменную")
                        };
                        this.table.rebind_optional(ty, index);
                        this.unify(expr.line, &Type::Var(index), inner);
                    }
                };
                match (left_null, right_null, left_opt, right_opt) {
                    (true, true, _, _) => Type::Null,
                    (true, false, _, false) => {
                        if self.resolved(&right, Some(otherwise)) == Type::Never {
                            Type::Null
                        } else {
                            Type::Opt(Box::new(right))
                        }
                    }
                    (false, true, false, _) => {
                        if self.resolved(&left, Some(then)) == Type::Never {
                            Type::Null
                        } else {
                            Type::Opt(Box::new(left))
                        }
                    }
                    (true, false, _, true) => {
                        if self.resolved(&right, Some(otherwise)) == Type::Null {
                            Type::Null
                        } else {
                            let inner = self.inner_type(&right, expr.line);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, true, true, _) => {
                        if self.resolved(&left, Some(then)) == Type::Null {
                            Type::Null
                        } else {
                            let inner = self.inner_type(&left, expr.line);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, false, true, false) => {
                        let inner = self.inner_type(&left, expr.line);
                        self.unify(expr.line, &inner, &right);
                        rebind_null(self, &left, &inner);
                        Type::Opt(Box::new(inner))
                    }
                    (false, false, false, true) => {
                        let inner = self.inner_type(&right, expr.line);
                        self.unify(expr.line, &left, &inner);
                        rebind_null(self, &right, &inner);
                        Type::Opt(Box::new(inner))
                    }
                    (false, false, true, true) => {
                        if self.resolved(&left, Some(then)) == Type::Null
                            && self.resolved(&right, Some(otherwise)) == Type::Null
                        {
                            Type::Null
                        } else {
                            let inner = self.table.fresh();
                            let l_inner = self.inner_type(&left, expr.line);
                            let r_inner = self.inner_type(&right, expr.line);
                            self.unify(expr.line, &inner, &l_inner);
                            self.unify(expr.line, &inner, &r_inner);
                            rebind_null(self, &left, &inner);
                            rebind_null(self, &right, &inner);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, false, false, false) => {
                        let result = self.table.fresh();
                        let left_src = self.unwrap_fnptr_source(&left);
                        let right_src = self.unwrap_fnptr_source(&right);
                        self.unify(expr.line, &result, &left_src);
                        self.unify(expr.line, &result, &right_src);
                        result
                    }
                }
            }
            ExprKind::Call { func, args } => self.call(scope, expr, func, args, state),
            ExprKind::List(items) => self.list_literal(scope, expr, items, state),
            ExprKind::Dict(pairs) => self.dict_literal(scope, expr, pairs, state),
            ExprKind::Set(items) => self.set_literal(scope, expr, items, state),
            ExprKind::Tuple(items) => self.tuple_literal(scope, expr, items, state),
            ExprKind::Index { recv, index } => {
                let ty = self.index(scope, expr, recv, index, state);
                if let Some(rty) = self.expr_types.get(&recv.id).cloned()
                    && let Type::ForeignRust { path, .. } = self.table.resolve(&rty)
                    && path == "bytes::Bytes"
                {
                    return Type::U8;
                }
                ty
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.index_default(scope, expr, recv, index, default, state),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                let saved_errs = self.errors.len();
                let ty = self.slice_of(
                    scope,
                    expr,
                    recv,
                    start.as_deref(),
                    stop.as_deref(),
                    step.as_deref(),
                    state,
                );
                if ty == Type::Error
                    && step.is_none()
                    && self.errors.len() > saved_errs
                    && let Some(rty) = self.expr_types.get(&recv.id).cloned()
                {
                    let resolved = self.table.resolve(&rty);
                    match resolved {
                        Type::Bytes => {
                            self.errors.truncate(saved_errs);
                            return Type::Slice {
                                elem: Box::new(Type::U8),
                                mutable: false,
                            };
                        }
                        Type::Slice { elem, .. } | Type::Array { elem, .. } => {
                            self.errors.truncate(saved_errs);
                            return Type::Slice {
                                elem,
                                mutable: false,
                            };
                        }
                        Type::ForeignRust { path, .. } if path == "bytes::Bytes" => {
                            self.errors.truncate(saved_errs);
                            return Type::Slice {
                                elem: Box::new(Type::U8),
                                mutable: false,
                            };
                        }
                        _ => {}
                    }
                }
                ty
            }
            ExprKind::Range { start, stop, .. } => {
                Type::List(Box::new(self.range_element(scope, start, stop, state)))
            }
            ExprKind::Unwrap(inner) => self.unwrap_expr(scope, expr, inner, state),
            ExprKind::Try(inner) => self.try_expr(scope, expr, inner, state),
            ExprKind::Coalesce { lhs, rhs } => self.coalesce_expr(scope, expr, lhs, rhs, state),
            ExprKind::It => {
                if self.find_var(scope, "it").is_some() {
                    self.name_use_named(scope, expr, "it", state)
                } else {
                    self.error_expr(
                        expr,
                        "«it» можно использовать только в правой части конвейера «|>»",
                    )
                }
            }
            ExprKind::Pipe {
                op,
                lhs,
                rhs,
                rhs_paren,
            } => self.pipe_expr(scope, expr, *op, lhs, rhs, *rhs_paren, state),
            ExprKind::PipeBind(pb) => self.pipe_bind(
                scope,
                expr,
                &pb.input,
                pb.optional,
                &pb.var,
                &pb.internal,
                &pb.body,
                state,
            ),
            ExprKind::Match { subject, arms } => self.match_expr(scope, expr, subject, arms, state),
            ExprKind::Method { recv, name, args } => {
                let saved_errs = self.errors.len();
                let ty = self.method(scope, expr, recv, name, args, state);
                for a in args {
                    if !self.expr_types.contains_key(&a.value.id) {
                        self.expr(scope, &a.value, state);
                    }
                }
                if let Some(rty) = self.expr_types.get(&recv.id).cloned() {
                    let resolved = self.table.resolve(&rty);
                    match (&resolved, name.as_str()) {
                        (
                            Type::Slice { elem, .. } | Type::Array { elem, .. },
                            "split_at_checked",
                        ) => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            if self.arity(expr.line, name, args, 1..=1, &[]) {
                                let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                                let idx_res = self.table.resolve(&a_ty);
                                if idx_res.is_float() {
                                    self.error(
                                        a_expr.line,
                                        "индекс — целое число, а здесь дробное",
                                    );
                                } else if !idx_res.is_int() {
                                    self.unify_at_expr(a_expr.line, &a_expr, &Type::Int, &a_ty);
                                }
                            }
                            let half = Type::Slice {
                                elem: elem.clone(),
                                mutable: false,
                            };
                            return Type::Opt(Box::new(Type::Tuple(vec![half.clone(), half])));
                        }
                        (Type::Bytes, "split_at_checked") => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            if self.arity(expr.line, name, args, 1..=1, &[]) {
                                let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                                let idx_res = self.table.resolve(&a_ty);
                                if idx_res.is_float() {
                                    self.error(
                                        a_expr.line,
                                        "индекс — целое число, а здесь дробное",
                                    );
                                } else if !idx_res.is_int() {
                                    self.unify_at_expr(a_expr.line, &a_expr, &Type::Int, &a_ty);
                                }
                            }
                            let half = Type::Slice {
                                elem: Box::new(Type::U8),
                                mutable: false,
                            };
                            return Type::Opt(Box::new(Type::Tuple(vec![half.clone(), half])));
                        }
                        (int_ty, "checked_div" | "checked_rem") if int_ty.is_int() => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            if self.arity(expr.line, name, args, 1..=1, &[]) {
                                let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                                self.unify_at_expr(expr.line, &a_expr, int_ty, &a_ty);
                            }
                            return Type::Opt(Box::new(int_ty.clone()));
                        }
                        (
                            Type::ForeignRust {
                                path, args: targs, ..
                            },
                            mname,
                        ) if path == "aoclang_rt_core::mmio::MmioReg" => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            let reg_ty = targs.first().cloned().unwrap_or(Type::U32);
                            let mode_path = targs
                                .get(1)
                                .and_then(|m| match m {
                                    Type::ForeignRust { path, .. } => Some(path.as_str()),
                                    _ => None,
                                })
                                .unwrap_or("aoclang_rt_core::mmio::ReadWrite");
                            match mname {
                                "read" => {
                                    self.arity(expr.line, name, args, 0..=0, &[]);
                                    if mode_path.ends_with("WriteOnly") {
                                        return self.error_expr(
                                            expr,
                                            "MmioReg<T, WriteOnly> не поддерживает чтение `read()`",
                                        );
                                    }
                                    self.unsafe_calls.insert(expr.id);
                                    return reg_ty;
                                }
                                "write" => {
                                    if mode_path.ends_with("ReadOnly") {
                                        return self.error_expr(
                                            expr,
                                            "MmioReg<T, ReadOnly> не поддерживает запись `write()`",
                                        );
                                    }
                                    self.unsafe_calls.insert(expr.id);
                                    if self.arity(expr.line, name, args, 1..=1, &[]) {
                                        let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                                        self.unify_at_expr(expr.line, &a_expr, &reg_ty, &a_ty);
                                    }
                                    return Type::Unit;
                                }
                                "as_ptr" => {
                                    self.arity(expr.line, name, args, 0..=0, &[]);
                                    return Type::Ptr {
                                        mutable: true,
                                        inner: Box::new(reg_ty),
                                    };
                                }
                                _ => {}
                            }
                        }
                        (Type::ForeignRust { path, .. }, "get")
                            if nonzero_inner_type(path).is_some() =>
                        {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            self.arity(expr.line, name, args, 0..=0, &[]);
                            return nonzero_inner_type(path).unwrap();
                        }
                        (Type::Str | Type::StrSlice | Type::Bytes, "as_bytes") => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            if self.arity(expr.line, name, args, 0..=0, &[]) {
                                return Type::Slice {
                                    elem: Box::new(Type::U8),
                                    mutable: false,
                                };
                            }
                            return Type::Error;
                        }
                        (Type::Str | Type::StrSlice, "as_str") => {
                            if self.errors.len() > saved_errs {
                                self.errors.truncate(saved_errs);
                            }
                            if self.arity(expr.line, name, args, 0..=0, &[]) {
                                return Type::StrSlice;
                            }
                            return Type::Error;
                        }
                        (Type::ForeignRust { path, .. }, mname) if path == "bytes::Bytes" => {
                            match mname {
                                "len" => return Type::Usize,
                                "is_empty" => return Type::Bool,
                                "as_bytes" | "as_slice" | "as_ref" => {
                                    return Type::Slice {
                                        elem: Box::new(Type::U8),
                                        mutable: false,
                                    };
                                }
                                "slice" | "clone" => {
                                    return Type::ForeignRust {
                                        path: "bytes::Bytes".to_string(),
                                        args: Vec::new(),
                                        copy: false,
                                        send_sync: true,
                                    };
                                }
                                _ => {}
                            }
                        }
                        (Type::ForeignRust { path, .. }, mname)
                            if matches!(self.table.resolve(&ty), Type::Var(_)) =>
                        {
                            if mname == "changed" {
                                return Type::Future(Box::new(Type::Result(
                                    Box::new(Type::Unit),
                                    Box::new(Type::ForeignRust {
                                        path: "tokio::sync::watch::error::RecvError".to_string(),
                                        args: Vec::new(),
                                        copy: false,
                                        send_sync: true,
                                    }),
                                )));
                            }
                            if mname == "notified" {
                                return Type::Future(Box::new(Type::Unit));
                            }
                            if path != "serde_json::Value" {
                                return Type::ForeignRust {
                                    path: path.clone(),
                                    args: Vec::new(),
                                    copy: false,
                                    send_sync: true,
                                };
                            }
                        }
                        _ => {}
                    }
                }
                ty
            }
            ExprKind::Attr { recv, name }
                if name == "await" && self.opts.profile != CompileProfile::Aoc =>
            {
                let inner_ty = self.expr(scope, recv, state);
                match self.table.resolve(&inner_ty) {
                    Type::Future(ret) => *ret,
                    Type::ForeignRust { path, args, .. } => {
                        if path.contains("JoinHandle") {
                            let ok = args
                                .into_iter()
                                .next()
                                .unwrap_or_else(|| self.table.fresh());
                            let err = Type::ForeignRust {
                                path: "tokio::task::JoinError".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            };
                            Type::Result(Box::new(ok), Box::new(err))
                        } else {
                            self.table.fresh()
                        }
                    }
                    Type::Var(_) => self.table.fresh(),
                    Type::Never => Type::Never,
                    Type::Error => Type::Error,
                    other => self.error_expr(
                        expr,
                        format!(
                            "«.await» ожидает Future, а получено {}",
                            self.type_name(&other)
                        ),
                    ),
                }
            }
            ExprKind::Attr { recv, name } => self.attr(scope, expr, recv, name, state),
            ExprKind::Lambda { params, body } => self.lambda(scope, expr, params, body, state),
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => self.comprehension(scope, expr, item, clauses, state),
            ExprKind::SetComp {
                expr: item,
                clauses,
            } => self.set_comp(scope, expr, item, clauses, state),
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => self.dict_comp(scope, expr, key, value, clauses, state),
            ExprKind::DoBlock { stmts, result } | ExprKind::UnsafeBlock { stmts, result } => {
                self.do_block(scope, expr, stmts, result.as_deref(), state)
            }
            ExprKind::AsyncBlock { stmts, result, .. } => {
                let inner = self.do_block(scope, expr, stmts, result.as_deref(), state);
                Type::Future(Box::new(inner))
            }
            ExprKind::Await(inner) => {
                let inner_ty = self.expr(scope, inner, state);
                match self.table.resolve(&inner_ty) {
                    Type::Future(ret) => *ret,
                    Type::ForeignRust { path, args, .. } => {
                        if path.contains("JoinHandle") {
                            let ok = args
                                .into_iter()
                                .next()
                                .unwrap_or_else(|| self.table.fresh());
                            let err = Type::ForeignRust {
                                path: "tokio::task::JoinError".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            };
                            Type::Result(Box::new(ok), Box::new(err))
                        } else {
                            self.table.fresh()
                        }
                    }
                    Type::Var(_) => self.table.fresh(),
                    Type::Never => Type::Never,
                    Type::Error => Type::Error,
                    other => self.error_expr(
                        expr,
                        format!(
                            "«.await» ожидает Future, а получено {}",
                            self.type_name(&other)
                        ),
                    ),
                }
            }
            ExprKind::Cast { expr: inner, ty } => {
                let _src_ty = self.expr(scope, inner, state);
                let mod_id = Self::env_id_for_scope(scope);
                let scope_gens = self.scope_generics_map(scope);
                let target_ty = self.resolve_type_expr(mod_id, ty, &scope_gens, expr.line);
                if matches!(target_ty, Type::Float | Type::F32) && self.opts.fpu_forbid {
                    return self.error_expr(
                        expr,
                        "E_KERNEL_FPU_FORBIDDEN: приведение «as» к типу с плавающей точкой запрещено при fpu_forbid",
                    );
                }
                target_ty
            }
            ExprKind::MacroCall { path, raw_args: _ } => {
                let joined = path.join("::");
                match joined.as_str() {
                    "serde_json::json" | "json" => Type::ForeignRust {
                        path: "serde_json::Value".to_string(),
                        args: Vec::new(),
                        copy: false,
                        send_sync: true,
                    },
                    "println" | "eprintln" | "print" | "eprint" | "write" | "writeln" => Type::Unit,
                    "format" | "concat" | "stringify" => Type::Str,
                    "matches" => Type::Bool,
                    "vec" => Type::List(Box::new(self.table.fresh())),
                    _ => self.table.fresh(),
                }
            }
        }
    }

    fn scope_generics_map(&self, scope: &Scope) -> HashMap<String, Type> {
        let mut map = HashMap::new();
        let root = self.lambda_root(scope);
        let key = match root {
            Scope::Fn { section, name } => Some((Scope::from_section(section), name)),
            Scope::ModFn { module_id, name } => Some((Scope::Module(module_id), name)),
            _ => None,
        };
        if let Some(key) = key {
            if let Some(imp_gens) = self.impl_method_generics.get(&key) {
                for g in imp_gens {
                    map.insert(g.name.clone(), Type::Generic(g.name.clone()));
                }
            } else if let Some(rsig) = self.fn_sigs.get(&key)
                && rsig.is_method_of.is_some()
                && let Some(info) = self.functions.get(&key)
                && let Some(Type::Struct { args, .. } | Type::Enum { args, .. }) =
                    info.params.first()
            {
                for arg in args {
                    if let Type::Generic(gname) = arg {
                        map.insert(gname.clone(), Type::Generic(gname.clone()));
                    }
                }
            }
            if let Some(rsig) = self.fn_sigs.get(&key) {
                for g in &rsig.sig.generics {
                    map.insert(g.name.clone(), Type::Generic(g.name.clone()));
                }
            }
        }
        map
    }

    fn do_block(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        stmts: &[Stmt],
        result: Option<&Expr>,
        state: &FlowState,
    ) -> Type {
        let mut candidates: Vec<String> = reassigned_param_names(stmts).into_iter().collect();
        let direct_local_assigns = direct_non_let_assigned_names(stmts);
        candidates.sort();
        let mut local_names = Vec::new();
        let in_user_fn = matches!(
            self.lambda_root(scope),
            Scope::Fn { .. } | Scope::ModFn { .. }
        );
        let env_id = Self::env_id_for_scope(scope);
        for name in candidates {
            let has_writable_outer = self.find_var(scope, &name).is_some_and(|(owner, _, _)| {
                !matches!(owner, Scope::Common | Scope::Module(_)) || !in_user_fn
            });
            let is_mod_const = self.is_module_const(env_id, &name)
                || (!direct_local_assigns.contains(&name)
                    && self.is_imported_module_const(env_id, &name));
            if !state.defined.contains(&name)
                && !has_writable_outer
                && !self.constants.contains(&name)
                && !is_mod_const
            {
                self.push_binding(scope, &name);
                local_names.push(name);
            }
        }
        if !local_names.is_empty() {
            self.do_local_names.insert(expr.id, local_names.clone());
        }
        let mut body_state = state.clone();
        self.block_depth += 1;
        self.let_scopes.push(Vec::new());
        let mut diverged = false;
        for s in stmts {
            if diverged {
                break;
            }
            diverged = self.stmt(scope, s, &mut body_state);
        }
        let res_ty = match result {
            Some(tail) => self.expr(scope, tail, &body_state),
            None => Type::Unit,
        };
        if let Some(frame) = self.let_scopes.pop() {
            for binding in frame.into_iter().rev() {
                self.restore_let_binding(binding, &mut body_state);
            }
        }
        self.block_depth -= 1;
        for outer in &state.nonnull {
            if !local_names.contains(outer) && !body_state.nonnull.contains(outer) {
                self.error(
                    expr.line,
                    format!(
                        "нельзя присваивать null проверенной внешней переменной «{outer}» внутри выражения «do {{ ... }}»"
                    ),
                );
            }
        }
        for name in local_names.iter().rev() {
            self.pop_binding(scope, name);
        }
        if diverged { Type::Never } else { res_ty }
    }

    fn struct_lit_expr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        path: &[String],
        fields: &[(String, Expr)],
        state: &FlowState,
    ) -> Type {
        let env_id = Self::env_id_for_scope(scope);
        // Проверяем структурный вариант перечисления (`Enum::Variant { ... }` или `m::Enum::Variant { ... }`)
        if path.len() >= 2 {
            let enum_id = if path.len() == 2 {
                self.module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_types.get(&path[0]))
                    .and_then(|te| match te {
                        TypeEntry::Enum(id) => Some(*id),
                        _ => None,
                    })
            } else if path.len() == 3 {
                self.module_envs
                    .get(&env_id)
                    .and_then(|e| e.imported_modules.get(&path[0]))
                    .and_then(|ns| match ns {
                        ImportedNamespace::LocalModule(mid) => Some(*mid),
                        _ => None,
                    })
                    .and_then(|tid| self.module_envs.get(&tid))
                    .and_then(|te| te.exported_types.get(&path[1]))
                    .and_then(|entry| match entry {
                        TypeEntry::Enum(id) => Some(*id),
                        _ => None,
                    })
            } else {
                None
            };
            if let Some(eid) = enum_id
                && let Some(edef) = self.enum_defs.get(&eid).cloned()
            {
                let vname = path.last().unwrap().clone();
                let Some((_, vkind)) = edef.variants.iter().find(|(n, _)| *n == vname).cloned()
                else {
                    return self.error_expr(
                        expr,
                        format!("у перечисления «{}» нет варианта «{vname}»", edef.name),
                    );
                };
                let EnumVariantInfo::Struct(vfields) = vkind else {
                    return self.error_expr(
                        expr,
                        format!("вариант «{}::{vname}» не является структурным", edef.name),
                    );
                };
                self.resolved_refs.insert(
                    expr.id,
                    ResolvedRef::EnumVariant {
                        type_id: eid,
                        variant: vname,
                    },
                );
                let type_args: Vec<Type> =
                    edef.generics.iter().map(|_| self.table.fresh()).collect();
                let gmap: HashMap<String, Type> = edef
                    .generics
                    .iter()
                    .map(|g| g.name.clone())
                    .zip(type_args.iter().cloned())
                    .collect();
                let mut seen = HashSet::new();
                for (fname, val_expr) in fields {
                    seen.insert(fname.clone());
                    let val_ty = self.expr(scope, val_expr, state);
                    if let Some((_, _, fty)) = vfields.iter().find(|(n, _, _)| n == fname) {
                        let sub = Self::substitute_type(fty, &gmap);
                        self.record_fn_tier_check(val_expr.line, &sub, &val_ty, val_expr);
                        if !self.check_explicit_optional(
                            val_expr,
                            Some(val_expr),
                            &sub,
                            &val_ty,
                            false,
                        ) && !self.try_unify_array_literal(
                            val_expr.line,
                            &sub,
                            val_expr,
                            &val_ty,
                        ) {
                            self.unify_to_expected(val_expr.line, val_expr, &sub, &val_ty);
                        }
                    } else {
                        self.error_expr(
                            val_expr,
                            format!("неизвестное поле «{fname}» в варианте «{}»", edef.name),
                        );
                    }
                }
                for (fname, _, _) in &vfields {
                    if !seen.contains(fname) {
                        self.error_expr(expr, format!("пропущено обязательное поле «{fname}»"));
                    }
                }
                return Type::Enum {
                    id: eid,
                    args: type_args,
                };
            }
        }
        // Литерал структуры: `Point { x: 1, y: 2 }` или `m::Point { x: 1, y: 2 }`
        let sid = if path.len() == 1 {
            self.module_envs
                .get(&env_id)
                .and_then(|e| e.imported_types.get(&path[0]))
                .and_then(|te| match te {
                    TypeEntry::Struct(id) => Some(*id),
                    _ => None,
                })
        } else if path.len() == 2 {
            self.module_envs
                .get(&env_id)
                .and_then(|e| e.imported_modules.get(&path[0]))
                .and_then(|ns| match ns {
                    ImportedNamespace::LocalModule(mid) => Some(*mid),
                    _ => None,
                })
                .and_then(|tid| self.module_envs.get(&tid))
                .and_then(|te| te.exported_types.get(&path[1]))
                .and_then(|entry| match entry {
                    TypeEntry::Struct(id) => Some(*id),
                    _ => None,
                })
        } else {
            None
        };
        let Some(sid) = sid else {
            return self.error_expr(expr, format!("неизвестная структура «{}»", path.join("::")));
        };
        self.resolved_refs
            .insert(expr.id, ResolvedRef::StructCtor { type_id: sid });
        let Some(sdef) = self.struct_defs.get(&sid).cloned() else {
            return Type::Error;
        };
        let type_args: Vec<Type> = sdef.generics.iter().map(|_| self.table.fresh()).collect();
        let gmap: HashMap<String, Type> = sdef
            .generics
            .iter()
            .map(|g| g.name.clone())
            .zip(type_args.iter().cloned())
            .collect();
        let mut seen = HashSet::new();
        for (fname, val_expr) in fields {
            seen.insert(fname.clone());
            let val_ty = self.expr(scope, val_expr, state);
            if let Some((_, fpub, fty)) = sdef.fields.iter().find(|(n, _, _)| n == fname) {
                if !*fpub && sdef.module_id != env_id {
                    self.error_expr(
                        val_expr,
                        format!("поле «{fname}» структуры «{}» закрыто (не pub)", sdef.name),
                    );
                } else {
                    let sub = Self::substitute_type(fty, &gmap);
                    self.record_fn_tier_check(val_expr.line, &sub, &val_ty, val_expr);
                    if !self.check_explicit_optional(val_expr, Some(val_expr), &sub, &val_ty, false)
                        && !self.try_unify_array_literal(val_expr.line, &sub, val_expr, &val_ty)
                    {
                        self.unify_to_expected(val_expr.line, val_expr, &sub, &val_ty);
                    }
                }
            } else {
                self.error_expr(
                    val_expr,
                    format!("у структуры «{}» нет поля «{fname}»", sdef.name),
                );
            }
        }
        if sdef.is_union {
            if fields.len() != 1 {
                self.error_expr(
                    expr,
                    format!(
                        "инициализация union «{}» должна задавать ровно одно поле",
                        sdef.name
                    ),
                );
            }
        } else {
            for (fname, _, _) in &sdef.fields {
                if !seen.contains(fname) {
                    self.error_expr(
                        expr,
                        format!(
                            "пропущено поле «{fname}» при создании структуры «{}»",
                            sdef.name
                        ),
                    );
                }
            }
        }
        Type::Struct {
            id: sid,
            args: type_args,
        }
    }

    fn try_expr(&mut self, scope: &Scope, expr: &Expr, inner: &Expr, state: &FlowState) -> Type {
        self.null_handled_uses.insert(inner.id);
        let inner_ty = if let ExprKind::Name(n) = &inner.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, inner, &raw_state)
        } else {
            self.expr(scope, inner, state)
        };
        if is_lambda(scope) {
            let fret = self
                .lambda_rets
                .get(scope)
                .cloned()
                .unwrap_or_else(|| self.table.fresh());
            return match self.table.resolve(&inner_ty) {
                Type::Never => Type::Never,
                Type::Error => Type::Error,
                Type::Result(ok_ty, err_ty) => {
                    let res_ok = self.table.fresh();
                    self.unify_expr(expr, &fret, &Type::Result(Box::new(res_ok), err_ty));
                    *ok_ty
                }
                Type::Opt(inner_ok) => {
                    let res_ok = self.table.fresh();
                    self.unify_expr(expr, &fret, &Type::Opt(Box::new(res_ok)));
                    *inner_ok
                }
                Type::Null => {
                    let res_ok = self.table.fresh();
                    self.unify_expr(expr, &fret, &Type::Opt(Box::new(res_ok)));
                    self.inner_type(&inner_ty, expr.line)
                }
                Type::Var(_) => {
                    let fret_res = self.table.resolve(&fret);
                    if matches!(fret_res, Type::Opt(_)) {
                        let inner_ok = self.table.fresh();
                        self.unify_expr(expr, &inner_ty, &Type::Opt(Box::new(inner_ok.clone())));
                        inner_ok
                    } else {
                        let ok_ty = self.table.fresh();
                        let err_ty = self.table.fresh();
                        self.unify_expr(
                            expr,
                            &inner_ty,
                            &Type::Result(Box::new(ok_ty.clone()), Box::new(err_ty.clone())),
                        );
                        let fret_ok = self.table.fresh();
                        self.unify_expr(
                            expr,
                            &fret,
                            &Type::Result(Box::new(fret_ok), Box::new(err_ty)),
                        );
                        ok_ty
                    }
                }
                other => self.error_expr(
                    expr,
                    format!(
                        "оператор «?» применяется к Result<T, E> или Opt<T>, а получено {}",
                        self.type_name(&other)
                    ),
                ),
            };
        }
        let fn_key = match scope {
            Scope::Fn { section, name } => Some((Scope::from_section(*section), name.clone())),
            Scope::ModFn { module_id, name } => Some((Scope::Module(*module_id), name.clone())),
            _ => None,
        };
        let Some(key) = fn_key else {
            return self.error_expr(expr, "оператор «?» допустим только внутри функции");
        };
        let Some(fret) = self.functions.get(&key).map(|f| f.ret.clone()) else {
            return self.error_expr(expr, "оператор «?» допустим только внутри функции");
        };
        match self.table.resolve(&inner_ty) {
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            Type::Result(ok_ty, err_ty) => {
                self.value_returns.insert(key.clone());
                let res_ok = self.table.fresh();
                self.unify_expr(expr, &fret, &Type::Result(Box::new(res_ok), err_ty));
                *ok_ty
            }
            Type::Opt(inner_ok) => {
                let explicit = self
                    .fn_sigs
                    .get(&key)
                    .is_some_and(|s| s.is_pub || s.sig.ret.is_some());
                self.value_returns.insert(key.clone());
                if explicit {
                    let res_ok = self.table.fresh();
                    self.unify_expr(expr, &fret, &Type::Opt(Box::new(res_ok)));
                } else if let Some(info) = self.functions.get_mut(&key) {
                    info.may_return_null = true;
                }
                *inner_ok
            }
            Type::Null => {
                let explicit = self
                    .fn_sigs
                    .get(&key)
                    .is_some_and(|s| s.is_pub || s.sig.ret.is_some());
                self.value_returns.insert(key.clone());
                if explicit {
                    let res_ok = self.table.fresh();
                    self.unify_expr(expr, &fret, &Type::Opt(Box::new(res_ok)));
                } else if let Some(info) = self.functions.get_mut(&key) {
                    info.may_return_null = true;
                }
                self.inner_type(&inner_ty, expr.line)
            }
            Type::Var(_) => {
                let fret_res = self.table.resolve(&fret);
                if matches!(fret_res, Type::Opt(_)) {
                    let inner_ok = self.table.fresh();
                    self.unify_expr(expr, &inner_ty, &Type::Opt(Box::new(inner_ok.clone())));
                    self.value_returns.insert(key);
                    inner_ok
                } else {
                    let ok_ty = self.table.fresh();
                    let err_ty = self.table.fresh();
                    self.unify_expr(
                        expr,
                        &inner_ty,
                        &Type::Result(Box::new(ok_ty.clone()), Box::new(err_ty.clone())),
                    );
                    self.value_returns.insert(key);
                    let fret_ok = self.table.fresh();
                    self.unify_expr(
                        expr,
                        &fret,
                        &Type::Result(Box::new(fret_ok), Box::new(err_ty)),
                    );
                    ok_ty
                }
            }
            other => self.error_expr(
                expr,
                format!(
                    "оператор «?» применяется к Result<T, E> или Opt<T>, а получено {}",
                    self.type_name(&other)
                ),
            ),
        }
    }

    fn unwrap_expr(&mut self, scope: &Scope, expr: &Expr, inner: &Expr, state: &FlowState) -> Type {
        self.null_handled_uses.insert(inner.id);
        let inner_ty = if let ExprKind::Name(n) = &inner.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, inner, &raw_state)
        } else {
            self.expr(scope, inner, state)
        };
        let is_literal = matches!(
            inner.kind,
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            return self.error(
                expr.line,
                "«!» применяется к значению, которое может быть null",
            );
        }
        match self.table.resolve(&inner_ty) {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, inner, &x, expr.line);
                *x
            }
            Type::Null => {
                let res = self.inner_type(&inner_ty, expr.line);
                if let ExprKind::Name(n) = &inner.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), res.clone());
                }
                res
            }
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&inner_ty, Some(inner)) {
                Type::Opt(known) => {
                    let res = self.inner_type(&inner_ty, expr.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &res, &shape);
                    }
                    res
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&inner_ty, expr.line),
                Type::Never => Type::Never,
                _ => self.error(
                    expr.line,
                    "«!» применяется к значению, которое может быть null",
                ),
            },
            _ => self.error(
                expr.line,
                "«!» применяется к значению, которое может быть null",
            ),
        }
    }

    fn coalesce_expr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        lhs: &Expr,
        rhs: &Expr,
        state: &FlowState,
    ) -> Type {
        self.null_handled_uses.insert(lhs.id);
        let lhs_ty = if let ExprKind::Name(n) = &lhs.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, lhs, &raw_state)
        } else {
            self.expr(scope, lhs, state)
        };
        // rhs вычисляется только когда lhs == null: lhs внутри rhs не считается не-null
        let rhs_ty = self.expr(scope, rhs, state);

        let is_literal = matches!(
            lhs.kind,
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            return self.error(
                expr.line,
                "«??» применяется к значению, которое может быть null",
            );
        }
        let lhs_resolved = self.table.resolve(&lhs_ty);
        let lhs_inner = match lhs_resolved {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, lhs, &x, lhs.line);
                *x
            }
            Type::Null => {
                let inner = self.inner_type(&lhs_ty, lhs.line);
                if let ExprKind::Name(n) = &lhs.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), inner.clone());
                }
                inner
            }
            Type::Never => return Type::Never,
            Type::Error => return Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&lhs_ty, Some(lhs)) {
                Type::Opt(known) => {
                    let inner = self.inner_type(&lhs_ty, lhs.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(lhs.line, &inner, &shape);
                    }
                    inner
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&lhs_ty, lhs.line),
                Type::Never => return Type::Never,
                _ => {
                    return self.error(
                        expr.line,
                        "«??» применяется к значению, которое может быть null",
                    );
                }
            },
            _ => {
                return self.error(
                    expr.line,
                    "«??» применяется к значению, которое может быть null",
                );
            }
        };

        let lhs_only_null = matches!(lhs.kind, ExprKind::Null)
            || self.resolved_preserving_opt(&lhs_ty, Some(lhs)) == Type::Null;
        let rhs_null = matches!(rhs.kind, ExprKind::Null);
        let rhs_opt = !rhs_null && self.is_optional(&rhs_ty, Some(rhs));

        if rhs_null {
            if lhs_only_null {
                Type::Null
            } else {
                Type::Opt(Box::new(lhs_inner))
            }
        } else if rhs_opt {
            if self.resolved_preserving_opt(&rhs_ty, Some(rhs)) == Type::Null {
                if lhs_only_null {
                    Type::Null
                } else {
                    if self.table.is_null_bound(&rhs_ty) {
                        let Type::Var(index) = self.table.fresh() else {
                            unreachable!("fresh создаёт переменную")
                        };
                        self.table.rebind_optional(&rhs_ty, index);
                        self.unify(expr.line, &Type::Var(index), &lhs_inner);
                    }
                    Type::Opt(Box::new(lhs_inner))
                }
            } else {
                let rhs_inner = self.inner_type(&rhs_ty, rhs.line);
                self.unify(expr.line, &lhs_inner, &rhs_inner);
                Type::Opt(Box::new(lhs_inner))
            }
        } else {
            self.unify(expr.line, &lhs_inner, &rhs_ty);
            lhs_inner
        }
    }

    fn binary_type(
        &mut self,
        line: u32,
        op: BinOp,
        left: &Type,
        lhs: &Expr,
        right: &Type,
        rhs: &Expr,
    ) -> Type {
        // непроверенное значение нельзя связывать с другим операндом: его тип «может отсутствовать»
        // не должен перейти на чужую переменную
        if self.is_optional(left, Some(lhs)) || self.is_optional(right, Some(rhs)) {
            let expr = if self.is_optional(left, Some(lhs)) {
                lhs
            } else {
                rhs
            };
            return self.error_expr(expr, friendly(" или null"));
        }
        // подвижный литерал показывается типом по умолчанию, пока не связан: `"a" * 3` — текст
        let left_kind = self.resolved_fresh(line, left, Some(lhs));
        let right_kind = self.resolved_fresh(line, right, Some(rhs));
        if left_kind == Type::Never || right_kind == Type::Never {
            return Type::Never;
        }
        // битовые сдвиги: целые числа и Bits
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            if matches!(left_kind, Type::Bits) {
                if !right_kind.is_int()
                    && !matches!(right_kind, Type::Var(_) | Type::Never | Type::Error)
                {
                    self.unify_expr(rhs, &Type::Int, right);
                    return Type::Error;
                }
                return Type::Bits;
            }
            if !left_kind.is_int() && !matches!(left_kind, Type::Var(_) | Type::Never | Type::Error)
            {
                self.unify_expr(lhs, &Type::Int, left);
                return Type::Error;
            }
            if !right_kind.is_int()
                && !matches!(right_kind, Type::Var(_) | Type::Never | Type::Error)
            {
                let target = if left_kind.is_int() {
                    left_kind.clone()
                } else {
                    Type::Int
                };
                self.unify_expr(rhs, &target, right);
                return Type::Error;
            }
            if self.previous.is_none()
                && ((self.table.is_free(left) && !self.table.is_flex_literal(left))
                    || (self.table.is_free(right) && !self.table.is_flex_literal(right)))
            {
                return self.silent();
            }
            return left.clone();
        }
        // битовые операции над битбордом Bits (&, |, ^, --)
        if matches!(left_kind, Type::Bits) || matches!(right_kind, Type::Bits) {
            if matches!(
                op,
                BinOp::Intersect | BinOp::Union | BinOp::SymDiff | BinOp::Exclude
            ) {
                self.unify(line, left, &Type::Bits);
                self.unify(line, right, &Type::Bits);
                return Type::Bits;
            }
            return self.error(line, "для Bits определены операции &, |, ^, --, << и >>");
        }
        let text = matches!(left_kind, Type::Str | Type::Char)
            || matches!(right_kind, Type::Str | Type::Char);
        if text {
            return self.text_type(line, op, left, lhs, right, rhs);
        }
        // наборы данных: список или множество хотя бы с одной стороны
        if matches!(left_kind, Type::List(_) | Type::Set(_))
            || matches!(right_kind, Type::List(_) | Type::Set(_))
        {
            let left_kind = self.resolved_fresh(line, left, Some(lhs));
            let right_kind = self.resolved_fresh(line, right, Some(rhs));
            return self.dataset_binary(line, op, &left_kind, &right_kind, left, right);
        }
        // операции над прямоугольниками и параллелепипедами (+, -, &)
        if matches!(left_kind, Type::AABox(_)) || matches!(right_kind, Type::AABox(_)) {
            return self.aabox_binary(line, op, &left_kind, &right_kind, left, lhs, right, rhs);
        }
        // координатная арифметика для пар и троек чисел (Int и Float)
        if matches!(left_kind, Type::Tuple(_)) || matches!(right_kind, Type::Tuple(_)) {
            return self.tuple_binary(line, op, &left_kind, &right_kind, left, lhs, right, rhs);
        }
        // побитовые операции над целыми числами (списки и множества уже обработаны выше)
        if matches!(op, BinOp::Intersect | BinOp::Union | BinOp::SymDiff) {
            return match (&left_kind, &right_kind) {
                (l, r) if l.is_int() && r.is_int() => {
                    self.unify(line, left, right);
                    left.clone()
                }
                (l, Type::Var(_)) if l.is_int() => {
                    self.unify_expr(rhs, left, right);
                    left.clone()
                }
                (Type::Var(_), r) if r.is_int() => {
                    self.unify_expr(lhs, right, left);
                    right.clone()
                }
                (Type::Var(_), Type::Var(_)) => self.silent(),
                _ => self.error(
                    line,
                    "операции & | ^ определены для целых чисел, списков и множеств",
                ),
            };
        }
        if matches!(op, BinOp::Concat | BinOp::Exclude) {
            if matches!(left_kind, Type::Var(_)) && matches!(right_kind, Type::Var(_)) {
                return self.silent();
            }
            return self.error(
                line,
                "операции ++ -- & | ^ определены для списков, множеств и строк",
            );
        }
        if matches!(op, BinOp::Div | BinOp::Mod)
            && left_kind.is_int()
            && let Type::ForeignRust { path, .. } = &right_kind
            && let Some(nz_inner) = nonzero_inner_type(path)
        {
            self.unify(line, left, &nz_inner);
            return left.clone();
        }
        if !(self.numeric(lhs, left) & self.numeric(rhs, right)) {
            return Type::Error;
        }
        if !self.defer_unknown(left, right) {
            self.unify(line, left, right);
        }
        left.clone()
    }

    /// Координатная арифметика для кортежей: 2D и 3D кортежи чисел (`Int` или `Float`) с `+`, `-`, `*`, `/`.
    #[allow(clippy::too_many_arguments)]
    fn tuple_binary(
        &mut self,
        line: u32,
        op: BinOp,
        left_kind: &Type,
        right_kind: &Type,
        raw_left: &Type,
        lhs: &Expr,
        raw_right: &Type,
        rhs: &Expr,
    ) -> Type {
        match op {
            BinOp::Add | BinOp::Sub => match (left_kind, right_kind) {
                (Type::Tuple(a), Type::Tuple(b))
                    if a.len() == b.len() && (a.len() == 2 || a.len() == 3) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if ok {
                        Type::Tuple(vec![scalar; a.len()])
                    } else {
                        Type::Error
                    }
                }
                (Type::Tuple(a), Type::Var(_)) if a.len() == 2 || a.len() == 3 => {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    let pt = Type::Tuple(vec![scalar; a.len()]);
                    self.unify(rhs.line, raw_right, &pt);
                    pt
                }
                (Type::Var(_), Type::Tuple(b)) if b.len() == 2 || b.len() == 3 => {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    let pt = Type::Tuple(vec![scalar; b.len()]);
                    self.unify(lhs.line, raw_left, &pt);
                    pt
                }
                _ => self.error(
                    line,
                    "сложение и вычитание кортежей определены для пар и троек чисел одинаковой длины",
                ),
            },
            BinOp::Mul => match (left_kind, right_kind) {
                (Type::Tuple(a), other)
                    if (a.len() == 2 || a.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(rhs, raw_right);
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(rhs.line, &scalar, raw_right);
                    Type::Tuple(vec![scalar; a.len()])
                }
                (other, Type::Tuple(b))
                    if (b.len() == 2 || b.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(lhs, raw_left);
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(lhs.line, &scalar, raw_left);
                    Type::Tuple(vec![scalar; b.len()])
                }
                _ => self.error(
                    line,
                    "умножение кортежа определено для пары или тройки чисел и скаляра",
                ),
            },
            BinOp::Div => match (left_kind, right_kind) {
                (Type::Tuple(a), other)
                    if (a.len() == 2 || a.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(rhs, raw_right);
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(rhs.line, &scalar, raw_right);
                    Type::Tuple(vec![scalar; a.len()])
                }
                _ => self.error(
                    line,
                    "деление кортежа определено для пары или тройки чисел и скаляра (v / k)",
                ),
            },
            _ => self.error(
                line,
                "для кортежей определены сложение (+), вычитание (-), умножение (*) и деление (/) на число",
            ),
        }
    }

    /// Переменная цикла `for`, чей элемент последовательности уже известен как `Char`.
    fn is_char_loop_var(&self, ty: &Type) -> bool {
        let Type::Var(v) = ty else {
            return false;
        };
        self.loop_bindings.iter().any(|(lv, elem, _)| {
            matches!(lv, Type::Var(l) if self.table.same_variable(*l, *v))
                && matches!(self.table.resolve(elem), Type::Char)
        })
    }

    /// Тип строковой операции: сложение и сцепка соединяют, умножение на целое повторяет.
    /// Символ со строкой даёт строку; символ с символом не складывается.
    fn text_type(
        &mut self,
        line: u32,
        op: BinOp,
        left: &Type,
        lhs: &Expr,
        right: &Type,
        rhs: &Expr,
    ) -> Type {
        let left_kind = if self.is_char_loop_var(left) {
            Type::Char
        } else {
            self.resolved(left, Some(lhs))
        };
        let right_kind = if self.is_char_loop_var(right) {
            Type::Char
        } else {
            self.resolved(right, Some(rhs))
        };
        let left_char_lit = self.table.flex_of(left) == Some(Flex::CharLit);
        let right_char_lit = self.table.flex_of(right) == Some(Flex::CharLit);
        let text_like = |ty: &Type| matches!(ty, Type::Str | Type::Char | Type::Var(_));
        match op {
            BinOp::Add | BinOp::Concat => match (left_kind, right_kind) {
                (Type::Char, _) if right_char_lit => {
                    self.unify(rhs.line, right, &Type::Str);
                    Type::Str
                }
                (_, Type::Char) if left_char_lit => {
                    self.unify(lhs.line, left, &Type::Str);
                    Type::Str
                }
                (Type::Char, Type::Char) => self.error(
                    line,
                    "сложение двух символов не определено: сделайте один из них строкой — str(…)",
                ),
                (Type::Char, Type::Str) | (Type::Str, Type::Char) => Type::Str,
                (Type::Str, Type::Var(_))
                    if !matches!(self.table.flex_of(right), Some(Flex::IntLit { .. })) =>
                {
                    Type::Str
                }
                (Type::Var(_), Type::Str)
                    if !matches!(self.table.flex_of(left), Some(Flex::IntLit { .. })) =>
                {
                    Type::Str
                }
                _ => {
                    self.unify(line, left, right);
                    self.resolved(left, Some(lhs))
                }
            },
            BinOp::Mul => {
                let valid = (text_like(&left_kind)
                    && (right_kind.is_int() || matches!(right_kind, Type::Var(_))))
                    || (text_like(&right_kind)
                        && (left_kind.is_int() || matches!(left_kind, Type::Var(_))));
                if !valid {
                    return self
                        .error(line, "строку можно умножить только на целое число повторов");
                }
                Type::Str
            }
            _ => self.error(
                line,
                "для строк определены сложение, сцепка (++), повтор (* n) и сравнение",
            ),
        }
    }

    /// Условие ветвления или цикла: проверяет тип и возвращает факты о `null` для веток «истина» и «ложь».
    fn condition(
        &mut self,
        scope: &Scope,
        cond: &Expr,
        state: &FlowState,
    ) -> (Vec<String>, Vec<String>) {
        if matches!(cond.kind, ExprKind::Name(_)) {
            self.null_handled_uses.insert(cond.id);
        }
        let ty = self.expr(scope, cond, state);
        // null в роли условия законен: он ложен
        match self.resolved(&ty, Some(cond)) {
            // маска — не логическое значение (раздел 9)
            Type::List(item) if matches!(*item, Type::Bool) => {
                self.error_expr(
                    cond,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Opt(inner) if matches!(&*inner, Type::List(item) if matches!(**item, Type::Bool)) =>
            {
                self.error_expr(
                    cond,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            t if t.is_int() || t.is_float() => {}
            Type::Bool
            | Type::Str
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
            | Type::AABox(_)
            | Type::Opt(_)
            | Type::Null
            | Type::Never
            | Type::Var(_)
            | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                let message = format!("в условии ожидалось логическое значение, а получено {what}");
                self.error_expr(cond, message);
            }
        }
        self.null_facts(scope, cond, state)
    }

    /// Из условия: имена, которые в ветке «истина» точно не `null`, и имена, которые не `null` в ветке «ложь».
    fn null_facts(
        &self,
        scope: &Scope,
        cond: &Expr,
        state: &FlowState,
    ) -> (Vec<String>, Vec<String>) {
        // имя «может отсутствовать» в роли условия: в ветке «истина» оно точно не null
        let checked_name = |expr: &Expr| -> Option<String> {
            match &expr.kind {
                ExprKind::Name(name) if self.name_is_optional(scope, name, state) => {
                    Some(name.clone())
                }
                _ => None,
            }
        };
        match &cond.kind {
            ExprKind::Compare { first, rest } if rest.len() == 1 => {
                let (op, rhs) = &rest[0];
                let name = match (&first.kind, &rhs.kind) {
                    (ExprKind::Name(name), ExprKind::Null) => Some(name.clone()),
                    (ExprKind::Null, ExprKind::Name(name)) => Some(name.clone()),
                    _ => None,
                };
                match (op, name) {
                    (CmpOp::Ne, Some(name)) => (vec![name], Vec::new()),
                    (CmpOp::Eq, Some(name)) => (Vec::new(), vec![name]),
                    _ => (Vec::new(), Vec::new()),
                }
            }
            ExprKind::Boolean {
                op: BoolOp::And,
                operands,
            } => {
                let mut facts = Vec::new();
                for operand in operands {
                    facts.extend(self.null_facts(scope, operand, state).0);
                }
                (facts, Vec::new())
            }
            ExprKind::Boolean {
                op: BoolOp::Or,
                operands,
            } => {
                let mut facts = Vec::new();
                for operand in operands {
                    facts.extend(self.null_facts(scope, operand, state).1);
                }
                (Vec::new(), facts)
            }
            ExprKind::Not(operand) => {
                let (then, otherwise) = self.null_facts(scope, operand, state);
                (otherwise, then)
            }
            _ => (checked_name(cond).into_iter().collect(), Vec::new()),
        }
    }

    /// Тип имени «может отсутствовать»? Во втором проходе — по решённым типам первого.
    fn name_is_optional(&self, scope: &Scope, name: &str, _state: &FlowState) -> bool {
        matches!(
            self.previous_var(scope, name),
            Some(Type::Opt(_) | Type::Null)
        )
    }

    /// Секция или модуль, к которой относится область видимости.
    fn section_scope(scope: &Scope) -> Scope {
        match scope {
            Scope::Fn { section, .. } => Scope::from_section(*section),
            Scope::ModFn { module_id, .. } | Scope::Module(module_id) => Scope::Module(*module_id),
            Scope::Test(_) => Scope::Module(ROOT_MODULE_ID),
            other => other.clone(),
        }
    }

    /// Ключ функции, видимой из области видимости:
    /// - внутри модуля (`Core`/`NoStd`/импортированный модуль): только функции этого модуля и его импорты (никакого `Scope::Common`!);
    /// - внутри AoC: своя секция -> `Scope::Common` -> импорты корневого файла.
    pub(super) fn function_key(&self, scope: &Scope, name: &str) -> Option<(Scope, String)> {
        if let Some(mod_id) = Self::module_of(scope) {
            let own = (Scope::Module(mod_id), name.to_string());
            if self.functions.contains_key(&own) {
                return Some(own);
            }
            return self
                .module_envs
                .get(&mod_id)
                .and_then(|env| env.imported_fns.get(name))
                .cloned();
        }
        let own = (Self::section_scope(scope), name.to_string());
        if self.functions.contains_key(&own) {
            return Some(own);
        }
        if own.0 != Scope::Common {
            let shared = (Scope::Common, name.to_string());
            if self.functions.contains_key(&shared) {
                return Some(shared);
            }
        }
        let root_mod = (Scope::Module(ROOT_MODULE_ID), name.to_string());
        if self.functions.contains_key(&root_mod) {
            return Some(root_mod);
        }
        self.module_envs
            .get(&ROOT_MODULE_ID)
            .and_then(|env| env.imported_fns.get(name))
            .cloned()
    }

    /// Тип значения без «может отсутствовать». Если внутренний тип ещё не известен,
    /// ограничение откладывается и разрешается в конце прохода.
    fn inner_type(&mut self, ty: &Type, line: u32) -> Type {
        let inner = self.table.fresh();
        match self.table.resolve(ty) {
            Type::Opt(x) => self.unify(line, &inner, &x),
            Type::Var(_) | Type::Null => self.pending_strip.push((inner.clone(), ty.clone(), line)),
            _ => {}
        }
        inner
    }

    fn path_use(&mut self, scope: &Scope, expr: &Expr, segs: &[String]) -> Type {
        let env_id = Self::env_id_for_scope(scope);
        let env = self.module_envs.get(&env_id).cloned().unwrap_or_default();
        if segs.len() == 2 {
            // Перечисление в текущей области: `Color::Red`
            if let Some(TypeEntry::Enum(eid)) = env.imported_types.get(&segs[0]) {
                let eid = *eid;
                if let Some(edef) = self.enum_defs.get(&eid).cloned() {
                    let vname = &segs[1];
                    if let Some((_, vk)) = edef.variants.iter().find(|(vn, _)| vn == vname) {
                        if matches!(vk, EnumVariantInfo::Unit) {
                            self.resolved_refs.insert(
                                expr.id,
                                ResolvedRef::EnumVariant {
                                    type_id: eid,
                                    variant: vname.clone(),
                                },
                            );
                            let args: Vec<Type> =
                                edef.generics.iter().map(|_| self.table.fresh()).collect();
                            return Type::Enum { id: eid, args };
                        }
                        return self.error_expr(
                            expr,
                            format!("вариант «{}» требует аргументов", segs.join("::")),
                        );
                    }
                    return self.error_expr(
                        expr,
                        format!("у перечисления «{}» нет варианта «{vname}»", edef.name),
                    );
                }
            }
            if let Some(ns) = env.imported_modules.get(&segs[0]) {
                let item = &segs[1];
                match ns {
                    ImportedNamespace::LocalModule(target_id) => {
                        let target_env =
                            self.module_envs.get(target_id).cloned().unwrap_or_default();
                        if let Some((c_mod, c_name)) = target_env.exported_consts.get(item)
                            && let Some(ty) = self
                                .vars
                                .get(&(Scope::Module(*c_mod), c_name.clone()))
                                .cloned()
                        {
                            self.resolved_refs.insert(
                                expr.id,
                                ResolvedRef::ModConst {
                                    module_id: *c_mod,
                                    name: c_name.clone(),
                                },
                            );
                            return ty;
                        }
                        if target_env.exported_fns.contains_key(item) {
                            return self.error_expr(
                                expr,
                                format!(
                                    "«{}» — функция: для вызова нужны скобки, {}(…)",
                                    segs.join("::"),
                                    segs.join("::")
                                ),
                            );
                        }
                    }
                    ImportedNamespace::StdAocAxes => {
                        if let Some(val) = axis_value(item) {
                            self.resolved_refs
                                .insert(expr.id, ResolvedRef::AxisConst(val));
                            return Type::Int;
                        }
                    }
                    ImportedNamespace::StdAoc => {
                        if let Some(ty) = self.direction_const_type(item) {
                            self.resolved_refs
                                .insert(expr.id, ResolvedRef::Builtin(item.clone()));
                            return ty;
                        }
                    }
                    ImportedNamespace::StdVis => {
                        if vis::is_vis_module_op(item) {
                            return self.error_expr(
                                expr,
                                format!(
                                    "«{}» — функция модуля vis: для вызова нужны скобки, {}(…)",
                                    segs.join("::"),
                                    segs.join("::")
                                ),
                            );
                        }
                        return self
                            .error_expr(expr, format!("в модуле «vis» нет элемента «{item}»"));
                    }
                    ImportedNamespace::StdRoot => {}
                    ImportedNamespace::RustCrate { root, path } => {
                        let mut full = vec![root.clone()];
                        full.extend(path.iter().cloned());
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CFfi(base) => {
                        let mut full = base.clone();
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::CFfiFn(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CppFfi(base) => {
                        let mut full = base.clone();
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::CppFfiFn(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::StdFfi => {
                        let joined = format!("std::ffi::{}", segs[1..].join("::"));
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CorePtr => {
                        let joined = format!("core::ptr::{}", segs[1..].join("::"));
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CoreMmio => {
                        let tail = segs[1..].join("::");
                        let joined = format!("aoclang_rt_core::mmio::{tail}");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CoreSyncAtomic => {
                        let joined = format!("core::sync::atomic::{}", segs[1..].join("::"));
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CoreNum => {
                        let joined = format!("core::num::{}", segs[1..].join("::"));
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::StdSync => {
                        let joined = format!("std::sync::{}", segs[1..].join("::"));
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: false,
                            send_sync: true,
                        };
                    }
                }
            }
        } else if segs.len() >= 3 {
            if let Some(ns) = env.imported_modules.get(&segs[0]) {
                match ns {
                    ImportedNamespace::RustCrate { root, path } => {
                        let mut full = vec![root.clone()];
                        full.extend(path.iter().cloned());
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::ExternalPath(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CFfi(base) => {
                        let mut full = base.clone();
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::CFfiFn(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    ImportedNamespace::CppFfi(base) => {
                        let mut full = base.clone();
                        full.extend(segs[1..].iter().cloned());
                        let joined = full.join("::");
                        self.resolved_refs
                            .insert(expr.id, ResolvedRef::CppFfiFn(joined.clone()));
                        return Type::ForeignRust {
                            path: joined,
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        };
                    }
                    _ => {}
                }
            }
            // Импортированное перечисление: `mod::Color::Red`
            if segs.len() == 3
                && let Some(ImportedNamespace::LocalModule(tid)) =
                    env.imported_modules.get(&segs[0])
                && let Some(TypeEntry::Enum(eid)) = self
                    .module_envs
                    .get(tid)
                    .and_then(|te| te.exported_types.get(&segs[1]))
                    .cloned()
                && let Some(edef) = self.enum_defs.get(&eid).cloned()
            {
                let vname = &segs[2];
                if let Some((_, vk)) = edef.variants.iter().find(|(vn, _)| vn == vname) {
                    if matches!(vk, EnumVariantInfo::Unit) {
                        self.resolved_refs.insert(
                            expr.id,
                            ResolvedRef::EnumVariant {
                                type_id: eid,
                                variant: vname.clone(),
                            },
                        );
                        let args: Vec<Type> =
                            edef.generics.iter().map(|_| self.table.fresh()).collect();
                        return Type::Enum { id: eid, args };
                    }
                    return self.error_expr(
                        expr,
                        format!("вариант «{}» требует аргументов", segs.join("::")),
                    );
                }
            }
        }
        if segs.len() == 4
            && segs[0] == "std"
            && segs[1] == "aoc"
            && segs[2] == "axes"
            && let Some(val) = axis_value(&segs[3])
        {
            self.resolved_refs
                .insert(expr.id, ResolvedRef::AxisConst(val));
            return Type::Int;
        } else if segs.len() == 3
            && segs[0] == "std"
            && segs[1] == "aoc"
            && let Some(ty) = self.direction_const_type(&segs[2])
        {
            self.resolved_refs
                .insert(expr.id, ResolvedRef::Builtin(segs[2].clone()));
            return ty;
        }
        self.error_expr(expr, format!("неизвестный путь «{}»", segs.join("::")))
    }

    fn direction_const_type(&self, name: &str) -> Option<Type> {
        match name {
            "DIRS4" | "DIRS8" => Some(Type::List(Box::new(Type::Tuple(vec![
                Type::Int,
                Type::Int,
            ])))),
            "NORTH" | "EAST" | "SOUTH" | "WEST" => Some(Type::Tuple(vec![Type::Int, Type::Int])),
            "LEFT" | "RIGHT" | "FORWARD" | "BACK" => Some(Type::Int),
            _ => None,
        }
    }

    fn name_use(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        let ExprKind::Name(name) = &expr.kind else {
            unreachable!("name_use вызывается только для имени");
        };
        let name = name.clone();
        self.name_use_named(scope, expr, &name, state)
    }

    fn name_use_named(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        name: &str,
        state: &FlowState,
    ) -> Type {
        let Some((owner, internal, ty)) = self.find_var(scope, name) else {
            if let Some(&axis_val) = self
                .module_envs
                .get(&Self::env_id_for_scope(scope))
                .and_then(|env| env.imported_axes.get(name))
            {
                self.resolved_refs
                    .insert(expr.id, ResolvedRef::AxisConst(axis_val));
                return Type::Int;
            }
            return self.unknown_var(scope, expr, name);
        };
        if let Scope::Module(mod_id) = owner
            && self.is_module_const(mod_id, &internal)
        {
            self.resolved_refs.insert(
                expr.id,
                ResolvedRef::ModConst {
                    module_id: mod_id,
                    name: internal.clone(),
                },
            );
            self.names.insert(expr.id, internal);
            return ty;
        }
        if owner == Scope::Common && internal == *name {
            // функция, читающая общую переменную, получает скрытый параметр — запоминаем это
            // для генерации (стрелочная функция — и для той функции, в которой она записана)
            self.common_reads
                .entry(scope.clone())
                .or_default()
                .insert(name.to_string());
            let root = self.lambda_root(scope);
            if root != *scope {
                self.common_reads
                    .entry(root)
                    .or_default()
                    .insert(name.to_string());
            }
        }
        self.names.insert(expr.id, internal.clone());
        if !state.defined.contains(name) {
            let message = format!("переменная «{name}» может быть не задана в этом месте");
            return self.error_expr(expr, message);
        }
        let key = (owner, internal);
        if self.name_is_optional(scope, name, state) {
            if !state.nonnull.contains(name) {
                return ty; // тип «может отсутствовать» уходит дальше: его проверят на месте использования
            }
            // после проверки на null имя обозначает само значение
            if state.local_nonnull.contains(name) {
                self.null_handled_uses.insert(expr.id);
            }
            if !self.unwrapped.contains(&expr.id) {
                self.unwrapped.push(expr.id);
            }
            let inner = self.table.fresh();
            match self.table.resolve(&ty) {
                Type::Opt(x) => {
                    if matches!(self.table.resolve(&x), Type::Var(_))
                        && let Some(Type::Opt(known)) = self.previous_var(scope, name)
                        && !matches!(&*known, Type::Var(_) | Type::Error | Type::Null)
                    {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &x, &shape);
                    }
                    self.unify(expr.line, &inner, &x);
                }
                // тип переменной ещё не известен или известен только как null: вспомним в конце прохода
                Type::Var(_) | Type::Null => {
                    if self.table.resolve(&ty) == Type::Null {
                        // переменная бывает только null: её тип значения подскажет это использование
                        self.null_inner.insert(key.clone(), inner.clone());
                    }
                    if let Some(Type::Opt(known)) = self.previous_var(scope, name) {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &inner, &shape);
                    }
                    self.pending_strip.push((inner.clone(), ty, expr.line))
                }
                concrete => self.unify(expr.line, &inner, &concrete),
            }
            return inner;
        }
        ty
    }

    fn record_div_var_use(
        &mut self,
        scope: &Scope,
        op: BinOp,
        line: u32,
        col: u32,
        lhs: &Expr,
        rhs: &Expr,
    ) {
        if !matches!(op, BinOp::Div | BinOp::Mod) {
            return;
        }
        if is_explicit_float_expr(lhs) || is_explicit_float_expr(rhs) {
            return;
        }
        let col = (col > 0).then_some(col);
        for side in [lhs, rhs] {
            if let ExprKind::Name(vname) = &side.kind
                && let Some((owner, internal, _)) = self.find_var(scope, vname)
            {
                self.div_var_uses.push(DivVarUse {
                    key: (owner, internal),
                    shown: vname.clone(),
                    op,
                    line,
                    col: col.or_else(|| (side.col > 0).then_some(side.col)),
                });
            }
        }
    }

    pub(super) fn check_explicit_optional(
        &mut self,
        anchor: &Expr,
        expr: Option<&Expr>,
        expected: &Type,
        actual: &Type,
        return_msg: bool,
    ) -> bool {
        let expected_res = self.table.resolve(expected);
        let actual_res = match expr {
            Some(e) => self.resolved(actual, Some(e)),
            None => self.table.resolve(actual),
        };
        if matches!(actual_res, Type::Error | Type::Never) {
            return false;
        }
        if let Type::Opt(exp_inner) = expected_res {
            if actual_res == Type::Null {
                return false;
            }
            if let Type::Opt(act_inner) = actual_res {
                return self.check_explicit_optional(anchor, None, &exp_inner, &act_inner, false);
            }
            return self.check_explicit_optional(anchor, expr, &exp_inner, actual, false);
        }
        if matches!(
            expected_res,
            Type::Null | Type::Var(_) | Type::Error | Type::Never
        ) {
            return false;
        }
        let is_opt = match expr {
            Some(e) => self.is_optional(actual, Some(e)),
            None => matches!(actual_res, Type::Null | Type::Opt(_)),
        };
        if is_opt {
            let err_expr = expr.unwrap_or(anchor);
            let msg = if return_msg {
                format!(
                    "нельзя вернуть {} из функции с явным типом возврата {}",
                    crate::types::name(&actual_res),
                    crate::types::name(&expected_res)
                )
            } else {
                format!(
                    "значение типа {} несовместимо с типом {}",
                    crate::types::name(&actual_res),
                    crate::types::name(&expected_res)
                )
            };
            self.error_expr(err_expr, msg);
            return true;
        }
        match (expected_res, actual_res) {
            (Type::Tuple(es), Type::Tuple(as_)) if es.len() == as_.len() => {
                let item_exprs = expr.and_then(|e| match &e.kind {
                    ExprKind::Tuple(items) if items.len() == es.len() => Some(items.as_slice()),
                    _ => None,
                });
                let mut rejected = false;
                for (i, (e_ty, a_ty)) in es.iter().zip(as_.iter()).enumerate() {
                    let sub_expr = item_exprs.map(|items| &items[i]);
                    if self.check_explicit_optional(anchor, sub_expr, e_ty, a_ty, false) {
                        rejected = true;
                    }
                }
                rejected
            }
            (Type::Result(e_ok, e_err), Type::Result(a_ok, a_err)) => {
                let (ok_expr, err_expr) = match expr.map(|e| &e.kind) {
                    Some(ExprKind::Call { func, args })
                        if args.len() == 1 && args[0].name.is_none() =>
                    {
                        match &func.kind {
                            ExprKind::Name(n) if n == "Ok" => (Some(&args[0].value), None),
                            ExprKind::Name(n) if n == "Err" => (None, Some(&args[0].value)),
                            _ => (None, None),
                        }
                    }
                    _ => (None, None),
                };
                let ok_bad = self.check_explicit_optional(anchor, ok_expr, &e_ok, &a_ok, false);
                let err_bad = self.check_explicit_optional(anchor, err_expr, &e_err, &a_err, false);
                ok_bad || err_bad
            }
            (Type::List(e), Type::List(a))
            | (Type::Set(e), Type::Set(a))
            | (Type::Array { elem: e, .. }, Type::Array { elem: a, .. })
            | (Type::Slice { elem: e, .. }, Type::Slice { elem: a, .. })
            | (Type::Future(e), Type::Future(a))
            | (Type::NonNull(e), Type::NonNull(a))
            | (Type::Ptr { inner: e, .. }, Type::Ptr { inner: a, .. }) => {
                self.check_explicit_optional(anchor, None, &e, &a, false)
            }
            (Type::Dict(ek, ev), Type::Dict(ak, av)) => {
                let k_bad = self.check_explicit_optional(anchor, None, &ek, &ak, false);
                let v_bad = self.check_explicit_optional(anchor, None, &ev, &av, false);
                k_bad || v_bad
            }
            (Type::Struct { id: id1, args: a1 }, Type::Struct { id: id2, args: a2 })
            | (Type::Enum { id: id1, args: a1 }, Type::Enum { id: id2, args: a2 })
                if id1 == id2 && a1.len() == a2.len() =>
            {
                let mut rejected = false;
                for (ea, aa) in a1.iter().zip(a2.iter()) {
                    if self.check_explicit_optional(anchor, None, ea, aa, false) {
                        rejected = true;
                    }
                }
                rejected
            }
            (
                Type::ForeignRust {
                    path: p1, args: a1, ..
                },
                Type::ForeignRust {
                    path: p2, args: a2, ..
                },
            ) if p1 == p2 && a1.len() == a2.len() => {
                let mut rejected = false;
                for (ea, aa) in a1.iter().zip(a2.iter()) {
                    if self.check_explicit_optional(anchor, None, ea, aa, false) {
                        rejected = true;
                    }
                }
                rejected
            }
            _ => false,
        }
    }

    pub(super) fn unify_arg_to_param(&mut self, arg_expr: &Expr, param: &Type, arg_ty: &Type) {
        self.record_fn_tier_check(arg_expr.line, param, arg_ty, arg_expr);
        if !matches!(param, Type::Var(_))
            && self.check_explicit_optional(arg_expr, Some(arg_expr), param, arg_ty, false)
        {
            return;
        }
        if self.is_optional(arg_ty, Some(arg_expr)) {
            let inner = self.inner_type(arg_ty, arg_expr.line);
            self.unify_expr(arg_expr, param, &Type::Opt(Box::new(inner)));
            return;
        }
        let arg_src = self.unwrap_fnptr_source(arg_ty);
        match self.table.resolve(param) {
            Type::Opt(p_inner) => self.unify_expr(arg_expr, &p_inner, &arg_src),
            Type::Null => {
                let idx = self.table.fresh_index();
                self.table.rebind_optional(param, idx);
                self.unify_expr(arg_expr, &Type::Var(idx), &arg_src);
            }
            Type::Var(_)
                if self.previous.is_none()
                    || matches!(self.table.resolve(arg_ty), Type::Var(_)) =>
            {
                self.pending_args.push((
                    param.clone(),
                    arg_ty.clone(),
                    arg_expr.line,
                    (arg_expr.col > 0).then_some(arg_expr.col),
                    self.table.pointer_width_64,
                ));
            }
            _ => self.unify_expr(arg_expr, param, &arg_src),
        }
    }

    pub(super) fn unify_to_expected(
        &mut self,
        line: u32,
        expr: &Expr,
        expected: &Type,
        actual: &Type,
    ) {
        if self.is_optional(actual, Some(expr)) {
            let inner = self.inner_type(actual, expr.line);
            self.unify_at_expr(line, expr, expected, &Type::Opt(Box::new(inner)));
            return;
        }
        let actual_src = self.unwrap_fnptr_source(actual);
        match self.table.resolve(expected) {
            Type::Opt(exp_inner) => self.unify_at_expr(line, expr, &exp_inner, &actual_src),
            Type::Null => {
                let idx = self.table.fresh_index();
                self.table.rebind_optional(expected, idx);
                self.unify_at_expr(line, expr, &Type::Var(idx), &actual_src);
            }
            _ => self.unify_at_expr(line, expr, expected, &actual_src),
        }
    }

    /// Имя не обозначает переменную: объясняем, почему.
    fn unknown_var(&mut self, scope: &Scope, expr: &Expr, name: &str) -> Type {
        if name == "_" {
            return self.error_expr(
                expr,
                "«_» нельзя использовать как значение: оно служит только для пропуска",
            );
        }
        if self.function_key(scope, name).is_some()
            && matches!(
                name,
                "DIRS4"
                    | "DIRS8"
                    | "NORTH"
                    | "EAST"
                    | "SOUTH"
                    | "WEST"
                    | "LEFT"
                    | "RIGHT"
                    | "FORWARD"
                    | "BACK"
            )
        {
            return self.error_expr(
                expr,
                format!("«{name}» — функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        // встроенные константы-смещения активны только если включён aoc::prelude или импорт из std::aoc
        if matches!(name, "DIRS4" | "DIRS8") && self.is_builtin_active(scope, name) {
            let canonical = self
                .resolve_builtin_name(scope, name)
                .unwrap_or_else(|| name.to_string());
            if canonical != name {
                self.resolved_refs
                    .insert(expr.id, ResolvedRef::Builtin(canonical));
            }
            self.names.insert(expr.id, name.to_string());
            return Type::List(Box::new(Type::Tuple(vec![Type::Int, Type::Int])));
        }
        if matches!(name, "NORTH" | "EAST" | "SOUTH" | "WEST")
            && self.is_builtin_active(scope, name)
        {
            let canonical = self
                .resolve_builtin_name(scope, name)
                .unwrap_or_else(|| name.to_string());
            if canonical != name {
                self.resolved_refs
                    .insert(expr.id, ResolvedRef::Builtin(canonical));
            }
            self.names.insert(expr.id, name.to_string());
            return Type::Tuple(vec![Type::Int, Type::Int]);
        }
        if matches!(name, "LEFT" | "RIGHT" | "FORWARD" | "BACK")
            && self.is_builtin_active(scope, name)
        {
            let canonical = self
                .resolve_builtin_name(scope, name)
                .unwrap_or_else(|| name.to_string());
            if canonical != name {
                self.resolved_refs
                    .insert(expr.id, ResolvedRef::Builtin(canonical));
            }
            self.names.insert(expr.id, name.to_string());
            return Type::Int;
        }
        // имя ветви match, условия if/while, включения или цикла видно только внутри тела
        let scoped = self.previous.and_then(|p| {
            p.vars
                .keys()
                .find(|(s, n)| s == scope && n.contains('#') && n.split('#').next() == Some(name))
                .map(|(_, n)| (p, n.as_str()))
        });
        if let Some((p, internal)) = scoped {
            let origin = if p
                .match_stmt_vars
                .values()
                .any(|m| m.values().any(|v| v == internal))
                || p.match_expr_vars
                    .values()
                    .any(|m| m.values().any(|v| v == internal))
            {
                "ветви match"
            } else if p
                .cond_vars
                .values()
                .any(|vs| vs.iter().any(|v| v == internal))
            {
                "условию if/while"
            } else if p
                .comp_clauses
                .values()
                .any(|cs| cs.iter().any(|(vs, _)| vs.iter().any(|v| v == internal)))
            {
                "включению"
            } else if !p
                .loop_vars
                .values()
                .any(|vs| vs.iter().any(|v| v == internal))
                && p.do_local_names
                    .values()
                    .any(|vs| vs.iter().any(|v| v == name))
            {
                "блоку «do { ... }»"
            } else {
                "циклу for"
            };
            let message = format!("имя «{name}» принадлежит {origin}: снаружи оно не видно");
            return self.error_expr(expr, message);
        }
        let key = (scope.clone(), self.bind_key(scope, name));
        // переменная появится ниже по тексту: говорим «до присваивания», а не «неизвестное имя»
        let assigned_later = self.previous.is_some_and(|p| {
            p.vars.contains_key(&key)
                || p.vars.contains_key(&(Scope::Common, name.to_string()))
                    && matches!(scope, Scope::Part(_))
        });
        let assigned_in_function = matches!(scope, Scope::Fn { .. } | Scope::ModFn { .. })
            && !is_lambda(scope)
            && self.fn_locals.get(scope).is_some_and(|l| l.contains(name));
        if assigned_in_function || assigned_later {
            let message = format!("переменная «{name}» используется до присваивания");
            return self.error_expr(expr, message);
        }
        if self.function_key(scope, name).is_some() {
            return self.error_expr(
                expr,
                format!("«{name}» — функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        if let Scope::Fn { name: owner, .. } = scope
            && !is_lambda(scope)
        {
            // части задачи выводятся после функций: во втором проходе имена берутся из первого
            let in_part_now = self
                .vars
                .keys()
                .any(|(s, n)| matches!(s, Scope::Part(_)) && n == name);
            let in_part_before = self.previous.is_some_and(|p| {
                p.vars
                    .keys()
                    .any(|(s, n)| matches!(s, Scope::Part(_)) && n == name)
            });
            if in_part_now || in_part_before {
                let message = format!(
                    "функция «{owner}» не видит переменную «{name}» из части задачи: передайте её параметром"
                );
                return self.error_expr(expr, message);
            }
        }
        self.unknown_name(expr, scope, name)
    }

    fn call(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        if let ExprKind::Path(segs) = &func.kind {
            match self.resolve_path_callable(scope, segs) {
                Some(PathTarget::ModFn(owner, fn_name)) => {
                    if let Scope::Module(module_id) = owner {
                        self.resolved_refs.insert(
                            func.id,
                            ResolvedRef::ModFn {
                                module_id,
                                name: fn_name.clone(),
                            },
                        );
                    }
                    if let Some(arg) = args.iter().find(|arg| arg.name.is_some()) {
                        return self.error_expr(
                            &arg.value,
                            "именованные аргументы допустимы только у встроенных функций",
                        );
                    }
                    let key = (owner, fn_name);
                    let display = segs.join("::");
                    return self.call_user_fn(scope, expr, func, &key, &display, args, state);
                }
                Some(PathTarget::Builtin(canonical)) => {
                    self.resolved_refs
                        .insert(func.id, ResolvedRef::Builtin(canonical.clone()));
                    return self.call_builtin(scope, expr, func, &canonical, args, state);
                }
                None => {
                    if segs.len() == 2 && self.is_std_vis_namespace(scope, &segs[0]) {
                        return self
                            .error_expr(func, format!("в модуле «vis» нет функции «{}»", segs[1]));
                    }
                    if let Some(ty) = self.call_type_path(scope, expr, func, segs, args, state) {
                        return ty;
                    }
                    if let Some(ty) = self.call_external_path(scope, expr, func, segs, args, state)
                    {
                        return ty;
                    }
                    return self
                        .error_expr(func, format!("неизвестная функция «{}»", segs.join("::")));
                }
            }
        }
        let ExprKind::Name(fname) = &func.kind else {
            // (x => x * 2)(3), p |> (a, b) => a + b, f(2)(3), fs[0](1): вызов выражения-функции
            let ty = if matches!(func.kind, ExprKind::Lambda { .. })
                && args.len() == 1
                && args[0].name.is_none()
                && let Some(in_ty) = self.pre_inferred.get(&args[0].value.id).cloned()
            {
                self.eval_func_arg_expr(scope, func, &[in_ty], state)
            } else {
                self.expr(scope, func, state)
            };
            if matches!(func.kind, ExprKind::Lambda { .. }) {
                self.stored_lambdas.remove(&func.id);
            }
            if self.unchecked(func, &ty) {
                return Type::Error;
            }
            return self.call_value(expr, func, &ty, args, scope, state);
        };
        if fname == crate::ast::INTERPOLATION_STR {
            self.resolved_refs
                .insert(func.id, ResolvedRef::Builtin("str".into()));
            return self.call_builtin(scope, expr, func, "str", args, state);
        }
        let key = self.function_key(scope, fname);
        // переменная или параметр, в котором хранится функция-значение: f = x => x * 2; f(3)
        let stored = match self.find_var(scope, fname) {
            Some((_, _, ty)) => {
                if self.name_is_optional(scope, fname, state) && !state.nonnull.contains(fname) {
                    return self.error_expr(func, friendly(" или null"));
                }
                let resolved = match self.table.resolve_default(&ty) {
                    Type::Opt(inner) if state.nonnull.contains(fname) => *inner,
                    other => other,
                };
                match resolved {
                    Type::Func { .. } | Type::Var(_) => true,
                    Type::Never => {
                        for arg in args {
                            self.expr(scope, &arg.value, state);
                        }
                        return Type::Never;
                    }
                    Type::Error => return Type::Error,
                    other => {
                        let what = name(&other);
                        return self.error_expr(
                            func,
                            format!("«{fname}» — это {what}, а не функция: вызвать его нельзя"),
                        );
                    }
                }
            }
            None => false,
        };
        if (key.is_some() || stored)
            && let Some(arg) = args.iter().find(|arg| arg.name.is_some())
        {
            return self.error_expr(
                &arg.value,
                "именованные аргументы допустимы только у встроенных функций",
            );
        }
        if stored {
            // сохранённая стрелочная функция видит внешние переменные: захваченные значения
            // «может отсутствовать» должны быть проверены в месте вызова
            self.check_stored_lambda_use(func.line, scope, fname, state);
            let ty = self.expr(scope, func, state);
            return self.call_value(expr, func, &ty, args, scope, state);
        }
        if let Some(key) = key {
            return self.call_user_fn(scope, expr, func, &key, fname, args, state);
        }
        if matches!(
            fname.as_str(),
            "Ok" | "Err"
                | "Bytes"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "f32"
                | "f64"
        ) {
            return self.call_builtin(scope, expr, func, fname, args, state);
        }
        let Some(canonical) = self.resolve_builtin_name(scope, fname) else {
            if let Some(ty) =
                self.call_external_path(scope, expr, func, std::slice::from_ref(fname), args, state)
            {
                return ty;
            }
            return self.unknown_fn_error(scope, func, fname);
        };
        if canonical != *fname {
            self.resolved_refs
                .insert(func.id, ResolvedRef::Builtin(canonical.clone()));
        }
        self.call_builtin(scope, expr, func, &canonical, args, state)
    }

    fn call_type_path(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        segs: &[String],
        args: &[Arg],
        state: &FlowState,
    ) -> Option<Type> {
        let env_id = Self::env_id_for_scope(scope);
        let env = self.module_envs.get(&env_id).cloned().unwrap_or_default();
        let bytes_is_external = matches!(
            env.imported_modules.get("Bytes"),
            Some(ImportedNamespace::RustCrate { .. })
        );
        if segs.len() == 2 && segs[0] == "Bytes" && !bytes_is_external {
            match segs[1].as_str() {
                "new" => {
                    if !self.opts.alloc {
                        return Some(self.error_expr(
                            expr,
                            "Bytes::new() требует alloc (запрещено при alloc = false)",
                        ));
                    }
                    if !args.is_empty() {
                        return Some(self.error_expr(expr, "Bytes::new() не принимает аргументов"));
                    }
                    self.resolved_refs
                        .insert(func.id, ResolvedRef::Builtin("Bytes".to_string()));
                    return Some(Type::Bytes);
                }
                "from" => {
                    if !self.opts.alloc {
                        return Some(self.error_expr(
                            expr,
                            "Bytes::from() требует alloc (запрещено при alloc = false)",
                        ));
                    }
                    if args.len() != 1 {
                        return Some(
                            self.error_expr(expr, "Bytes::from(...) принимает один аргумент"),
                        );
                    }
                    let _ = self.expr(scope, &args[0].value, state);
                    self.resolved_refs
                        .insert(func.id, ResolvedRef::Builtin("Bytes_from".to_string()));
                    return Some(Type::Bytes);
                }
                "from_static" => {
                    if !self.opts.alloc {
                        return Some(self.error_expr(
                            expr,
                            "Bytes::from_static() требует alloc (запрещено при alloc = false)",
                        ));
                    }
                    if args.len() != 1 {
                        return Some(
                            self.error_expr(
                                expr,
                                "Bytes::from_static(...) принимает один аргумент",
                            ),
                        );
                    }
                    let _ = self.expr(scope, &args[0].value, state);
                    self.resolved_refs.insert(
                        func.id,
                        ResolvedRef::Builtin("Bytes_from_static".to_string()),
                    );
                    return Some(Type::Bytes);
                }
                _ => {}
            }
        }
        let (target_entry, member) = if segs.len() == 2 {
            (env.imported_types.get(&segs[0]).cloned(), &segs[1])
        } else if segs.len() == 3 {
            let tid = match env.imported_modules.get(&segs[0]) {
                Some(ImportedNamespace::LocalModule(id)) => *id,
                _ => return None,
            };
            let entry = self
                .module_envs
                .get(&tid)
                .and_then(|e| e.exported_types.get(&segs[1]))
                .cloned();
            (entry, &segs[2])
        } else {
            return None;
        };
        let type_id = match target_entry? {
            TypeEntry::Struct(id) | TypeEntry::Enum(id) => id,
            TypeEntry::Opaque(_) | TypeEntry::VisScene | TypeEntry::Alias { .. } => return None,
        };
        // Проверяем ассоциированную функцию `Type::method(...)` из `impl`
        if let Some(mkey) = self.impl_methods.get(&(type_id, member.clone())).cloned() {
            if let Scope::Module(target_mod) = mkey.0
                && target_mod != env_id
                && let Some(rsig) = self.fn_sigs.get(&mkey)
                && !rsig.is_pub
            {
                return Some(self.error_expr(expr, format!("метод «{}» закрыт (не pub)", member)));
            }
            if let Some(arg) = args.iter().find(|a| a.name.is_some()) {
                return Some(self.error_expr(
                    &arg.value,
                    "именованные аргументы допустимы только у встроенных функций",
                ));
            }
            let display = segs.join("::");
            return Some(self.call_user_fn(scope, expr, func, &mkey, &display, args, state));
        }
        // Вариант enum: `Enum::Tuple(...)`
        if let Some(edef) = self.enum_defs.get(&type_id).cloned() {
            let Some((_, vkind)) = edef.variants.iter().find(|(vn, _)| vn == member).cloned()
            else {
                return Some(self.error_expr(
                    expr,
                    format!("у перечисления «{}» нет варианта «{member}»", edef.name),
                ));
            };
            let EnumVariantInfo::Tuple(ptys) = vkind else {
                return Some(self.error_expr(
                    expr,
                    format!("вариант «{}::{member}» не является кортежным", edef.name),
                ));
            };
            if ptys.len() != args.len() {
                return Some(self.error_expr(
                    expr,
                    format!(
                        "вариант «{}::{member}» ожидает {} аргумент(а), передано {}",
                        edef.name,
                        ptys.len(),
                        args.len()
                    ),
                ));
            }
            self.resolved_refs.insert(
                func.id,
                ResolvedRef::EnumVariant {
                    type_id,
                    variant: member.clone(),
                },
            );
            let targs: Vec<Type> = edef.generics.iter().map(|_| self.table.fresh()).collect();
            let gmap: HashMap<String, Type> = edef
                .generics
                .iter()
                .map(|g| g.name.clone())
                .zip(targs.iter().cloned())
                .collect();
            for (arg, pty) in args.iter().zip(ptys) {
                let val_ty = self.expr(scope, &arg.value, state);
                let sub = Self::substitute_type(&pty, &gmap);
                if !self.check_explicit_optional(&arg.value, Some(&arg.value), &sub, &val_ty, false)
                {
                    self.record_fn_tier_check(arg.value.line, &sub, &val_ty, &arg.value);
                    let val_src = self.unwrap_fnptr_source(&val_ty);
                    self.unify_expr(&arg.value, &sub, &val_src);
                }
            }
            return Some(Type::Enum {
                id: type_id,
                args: targs,
            });
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn call_user_fn(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        key: &(Scope, String),
        display_name: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        if self.building_const {
            return self.error_expr(
                expr,
                format!("в секции const нельзя вызывать пользовательскую функцию «{display_name}»"),
            );
        }
        self.resolved_call_targets.insert(func.id, key.clone());
        let callee = match &key.0 {
            Scope::Module(m) => Scope::ModFn {
                module_id: *m,
                name: key.1.clone(),
            },
            owner => Scope::Fn {
                section: Self::owner_section(owner),
                name: key.1.clone(),
            },
        };
        let caller = self.lambda_root(scope);
        if caller == Scope::Common {
            if matches!(callee, Scope::Fn { .. }) {
                self.common_calls.insert(
                    expr.id,
                    (expr.line, callee, state.initialized_common.clone()),
                );
            }
        } else if matches!(caller, Scope::Fn { .. }) && matches!(callee, Scope::Fn { .. }) {
            self.call_edges.insert((caller, callee));
        }
        let info = self.functions[key].clone();
        let sig_opt = self.fn_sigs.get(key).cloned();
        if self.unsafe_fns.contains(key) {
            self.unsafe_calls.insert(expr.id);
        }
        let is_variadic = self.extern_blocks.iter().any(|eb| {
            eb.items
                .iter()
                .any(|it| matches!(it, ExternItem::Fn(ef) if ef.is_variadic && ef.name == key.1))
        });
        if (is_variadic && args.len() < info.params.len())
            || (!is_variadic && args.len() != info.params.len())
        {
            let word = match info.params.len() {
                1 => "аргумент",
                2..=4 => "аргумента",
                _ => "аргументов",
            };
            return self.error_expr(
                expr,
                format!(
                    "функция «{display_name}» принимает {} {word}, а передано {}",
                    info.params.len(),
                    args.len()
                ),
            );
        }
        let mut gmap: HashMap<String, Type> = HashMap::new();
        let mut bound_checks: Vec<(String, Type, Vec<String>)> = Vec::new();
        if let Some(imp_gens) = self.impl_method_generics.get(key) {
            for g in imp_gens {
                let tv = self.table.fresh();
                gmap.insert(g.name.clone(), tv.clone());
                bound_checks.push((g.name.clone(), tv, g.bounds.clone()));
            }
        }
        if let Some(sig) = &sig_opt {
            for g in &sig.sig.generics {
                let tv = self.table.fresh();
                gmap.insert(g.name.clone(), tv.clone());
                bound_checks.push((g.name.clone(), tv, g.bounds.clone()));
            }
        }
        for (idx, (arg, param)) in args.iter().zip(&info.params).enumerate() {
            if sig_opt
                .as_ref()
                .and_then(|s| s.sig.params.get(idx))
                .is_some_and(|p| p.ownership == crate::ast::OwnershipMode::Mut)
            {
                self.mark_mutated(scope, &arg.value);
            }
            let ty = self.expr(scope, &arg.value, state);
            if let ExprKind::Name(arg_name) = &arg.value.kind {
                self.check_stored_lambda_use(arg.value.line, scope, arg_name, state);
            }
            let inst_param = Self::substitute_type(param, &gmap);
            self.unify_arg_to_param(&arg.value, &inst_param, &ty);
        }
        if is_variadic && args.len() > info.params.len() {
            for arg in &args[info.params.len()..] {
                let _ = self.expr(scope, &arg.value, state);
            }
        }
        let callee_scope = Self::body_scope_for_fn_key(key);
        let caller_root = self.lambda_root(scope);
        let caller_is_fn = matches!(caller_root, Scope::Fn { .. } | Scope::ModFn { .. });
        for (gname, bound_ty, bounds) in bound_checks {
            if caller_is_fn {
                self.generic_call_edges.push((
                    caller_root.clone(),
                    callee_scope.clone(),
                    gname.clone(),
                    bound_ty.clone(),
                ));
            }
            self.deferred_generic_bounds.push(DeferredGenericBound {
                line: expr.line,
                callee_scope: Some(callee_scope.clone()),
                param_name: gname,
                concrete: bound_ty,
                explicit_bounds: bounds,
            });
        }
        // тип результата мог стать известен только в первом проходе (функция определена позже);
        // процедура (без return со значением) возвращает отсутствие значения
        let ret = match self.table.resolve(&info.ret) {
            Type::Var(_) => self
                .previous
                .and_then(|p| p.functions.get(key))
                .map(|f| f.ret.clone())
                // тип-заглушка ошибки первого прохода не переносится
                .filter(|ret| !matches!(ret, Type::Var(_) | Type::Error))
                .unwrap_or(info.ret.clone()),
            known => known,
        };
        let sub_ret = Self::substitute_type(&ret, &gmap);
        let may_return_null = info.may_return_null
            || self
                .previous
                .is_some_and(|p| p.functions.get(key).is_some_and(|f| f.may_return_null));
        let out_ret = if may_return_null && !matches!(sub_ret, Type::Opt(_)) {
            Type::Opt(Box::new(sub_ret))
        } else {
            sub_ret
        };
        if sig_opt.as_ref().is_some_and(|s| s.sig.is_async) {
            Type::Future(Box::new(out_ret))
        } else {
            out_ret
        }
    }

    fn call_external_path(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        segs: &[String],
        args: &[Arg],
        state: &FlowState,
    ) -> Option<Type> {
        let joined = segs.join("::");
        // Встроенные FFI-конструкторы без явного префикса модуля
        match joined.as_str() {
            "NonNull::new" | "core::ptr::NonNull::new" => {
                let ptr_ty = if let Some(a0) = args.first() {
                    self.expr(scope, &a0.value, state)
                } else {
                    self.table.fresh()
                };
                let inner = match self.table.resolve(&ptr_ty) {
                    Type::Ptr { inner, .. } => *inner,
                    _ => self.table.fresh(),
                };
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath("core::ptr::NonNull::new".to_string()),
                );
                return Some(Type::Opt(Box::new(Type::NonNull(Box::new(inner)))));
            }
            "NonNull::dangling" | "core::ptr::NonNull::dangling" => {
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath("core::ptr::NonNull::dangling".to_string()),
                );
                return Some(Type::NonNull(Box::new(self.table.fresh())));
            }
            "CStr::from_ptr" | "std::ffi::CStr::from_ptr" | "core::ffi::CStr::from_ptr" => {
                self.unsafe_calls.insert(expr.id);
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath("core::ffi::CStr::from_ptr".to_string()),
                );
                return Some(Type::CStr);
            }
            "CString::new" | "std::ffi::CString::new" => {
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath("std::ffi::CString::new".to_string()),
                );
                let err = Type::ForeignRust {
                    path: "std::ffi::NulError".to_string(),
                    args: Vec::new(),
                    copy: false,
                    send_sync: true,
                };
                return Some(Type::Result(Box::new(Type::CString), Box::new(err)));
            }
            "MmioReg::from_raw"
            | "core::mmio::MmioReg::from_raw"
            | "aoclang_rt_core::mmio::MmioReg::from_raw" => {
                self.unsafe_calls.insert(expr.id);
                let val_ty = if let Some(a0) = args.first() {
                    let arg_ty = self.expr(scope, &a0.value, state);
                    match self.table.resolve(&arg_ty) {
                        Type::Ptr { inner, .. } => *inner,
                        _ => self.table.fresh(),
                    }
                } else {
                    self.table.fresh()
                };
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath(
                        "aoclang_rt_core::mmio::MmioReg::from_raw".to_string(),
                    ),
                );
                return Some(Type::ForeignRust {
                    path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                    args: vec![val_ty, self.table.fresh()],
                    copy: false,
                    send_sync: false,
                });
            }
            "MmioReg::from_addr"
            | "core::mmio::MmioReg::from_addr"
            | "aoclang_rt_core::mmio::MmioReg::from_addr" => {
                self.unsafe_calls.insert(expr.id);
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath(
                        "aoclang_rt_core::mmio::MmioReg::from_addr".to_string(),
                    ),
                );
                return Some(Type::ForeignRust {
                    path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                    args: vec![self.table.fresh(), self.table.fresh()],
                    copy: false,
                    send_sync: false,
                });
            }
            "core::sync::atomic::fence" | "core::sync::atomic::compiler_fence" => {
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(joined));
                return Some(Type::Unit);
            }
            "core::mmio::fence"
            | "core::mmio::compiler_fence"
            | "core::mmio::kernel_fpu_begin"
            | "core::mmio::kernel_fpu_end" => {
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                let tail = joined.strip_prefix("core::mmio::").unwrap();
                self.resolved_refs.insert(
                    func.id,
                    ResolvedRef::ExternalPath(format!("aoclang_rt_core::mmio::{tail}")),
                );
                return Some(Type::Unit);
            }
            _ => {
                if let Some((ty_part, method)) = joined.rsplit_once("::")
                    && method == "new"
                    && let Some(inner_ty) = nonzero_inner_type(ty_part)
                {
                    if let Some(a0) = args.first() {
                        let a_ty = self.expr(scope, &a0.value, state);
                        self.unify_at_expr(expr.line, &a0.value, &inner_ty, &a_ty);
                    }
                    let tail = ty_part.rsplit("::").next().unwrap_or(ty_part);
                    self.resolved_refs.insert(
                        func.id,
                        ResolvedRef::ExternalPath(format!("core::num::{tail}::new")),
                    );
                    return Some(Type::Opt(Box::new(Type::ForeignRust {
                        path: format!("core::num::{tail}"),
                        args: Vec::new(),
                        copy: true,
                        send_sync: true,
                    })));
                }
            }
        }

        let env_id = Self::env_id_for_scope(scope);
        let ns = self
            .module_envs
            .get(&env_id)
            .and_then(|env| env.imported_modules.get(&segs[0]))
            .cloned()?;

        for a in args {
            self.expr(scope, &a.value, state);
        }

        match ns {
            ImportedNamespace::RustCrate { root, path } => {
                let mut parts = vec![root.clone()];
                parts.extend(path);
                parts.extend(segs[1..].iter().cloned());
                let full = parts.join("::");
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full.clone()));

                // Поиск в метаданных из compile_options.extern_crates
                let mut exact_matches: Vec<&crate::meta::ExternFnMeta> = Vec::new();
                let mut fallback_fn: Option<&crate::meta::ExternFnMeta> = None;
                let mut cfg_out_hit = false;
                for ec in &self.opts.extern_crates {
                    if ec.crate_name != root {
                        continue;
                    }
                    for fm in &ec.fns {
                        if fm.path == full {
                            exact_matches.push(fm);
                        }
                    }
                    if exact_matches.is_empty() && fallback_fn.is_none() {
                        fallback_fn = ec
                            .fns
                            .iter()
                            .find(|f| f.path.ends_with(&format!("::{full}")))
                            .or_else(|| {
                                ec.fns.iter().find(|f| {
                                    f.path.split("::").last() == parts.last().map(String::as_str)
                                })
                            });
                    }
                    if ec.cfg_out_fns.contains(&full) {
                        cfg_out_hit = true;
                    }
                }
                if exact_matches.is_empty() && cfg_out_hit {
                    return Some(self.error_expr(
                        expr,
                        format!(
                            "функция «{full}» исключена атрибутом #[cfg(...)] для текущей целевой платформы или набора фич"
                        ),
                    ));
                }
                if exact_matches.len() == 1 {
                    let fm = exact_matches[0];
                    let is_variadic = fm
                        .params
                        .iter()
                        .any(|p| p.trim() == "..." || p.contains("..."));
                    if !is_variadic && args.len() != fm.params.len() {
                        let word = match fm.params.len() {
                            1 => "аргумент",
                            2..=4 => "аргумента",
                            _ => "аргументов",
                        };
                        self.error_expr(
                            expr,
                            format!(
                                "функция «{full}» принимает {} {word}, а передано {}",
                                fm.params.len(),
                                args.len()
                            ),
                        );
                    }
                }
                let found_fn: Option<(bool, bool, String, Vec<String>)> = exact_matches
                    .first()
                    .copied()
                    .or(fallback_fn)
                    .map(|fm| (fm.is_unsafe, fm.is_async, fm.ret.clone(), fm.params.clone()));
                if let Some((is_unsafe, is_async, ret_hint, fn_params)) = found_fn {
                    for (arg, p_hint) in args.iter().zip(&fn_params) {
                        let trimmed = p_hint.trim();
                        if let Some(rest) = trimmed.strip_prefix('&') {
                            let rest = rest.trim_start();
                            let after_lt = if rest.starts_with('\'') {
                                rest.split_once(char::is_whitespace)
                                    .map_or("", |(_, t)| t.trim_start())
                            } else {
                                rest
                            };
                            if after_lt.starts_with("mut ") || after_lt == "mut" {
                                self.mark_mutated(scope, &arg.value);
                            }
                        }
                    }
                    if is_unsafe {
                        self.unsafe_calls.insert(expr.id);
                    }
                    let base = if full.starts_with("bytes::")
                        && (ret_hint == "Bytes" || ret_hint == "Self" || ret_hint == "bytes::Bytes")
                    {
                        Type::ForeignRust {
                            path: "bytes::Bytes".to_string(),
                            args: Vec::new(),
                            copy: false,
                            send_sync: true,
                        }
                    } else {
                        ty_hint_to_type(&ret_hint).unwrap_or_else(|| {
                            if full == "serde_json::to_string"
                                || full == "serde_json::to_string_pretty"
                            {
                                Type::Result(
                                    Box::new(Type::Str),
                                    Box::new(Type::ForeignRust {
                                        path: "serde_json::Error".to_string(),
                                        args: Vec::new(),
                                        copy: false,
                                        send_sync: true,
                                    }),
                                )
                            } else if ret_hint.starts_with("Result<") {
                                Type::Result(
                                    Box::new(self.table.fresh()),
                                    Box::new(Type::ForeignRust {
                                        path: "anyhow::Error".to_string(),
                                        args: Vec::new(),
                                        copy: false,
                                        send_sync: true,
                                    }),
                                )
                            } else if ret_hint == "Value" || ret_hint.ends_with("::Value") {
                                Type::ForeignRust {
                                    path: "serde_json::Value".to_string(),
                                    args: Vec::new(),
                                    copy: false,
                                    send_sync: true,
                                }
                            } else if ret_hint == "Self" && parts.len() >= 2 {
                                Type::ForeignRust {
                                    path: parts[..parts.len() - 1].join("::"),
                                    args: Vec::new(),
                                    copy: false,
                                    send_sync: true,
                                }
                            } else if ret_hint
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_ascii_uppercase())
                                && !ret_hint.contains('<')
                                && !ret_hint.starts_with('(')
                            {
                                Type::ForeignRust {
                                    path: ret_hint.clone(),
                                    args: Vec::new(),
                                    copy: false,
                                    send_sync: true,
                                }
                            } else {
                                self.table.fresh()
                            }
                        })
                    };
                    return Some(if is_async {
                        Type::Future(Box::new(base))
                    } else {
                        base
                    });
                }

                // Встроенные эвристики для стандартных крейтов (`serde_json`, `tokio`, `std`)
                if full.starts_with("serde_json::") {
                    let last = parts.last().map(String::as_str).unwrap_or("");
                    return Some(match last {
                        "to_string" | "to_string_pretty" => Type::Result(
                            Box::new(Type::Str),
                            Box::new(Type::ForeignRust {
                                path: "serde_json::Error".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            }),
                        ),
                        "from_str" | "from_slice" | "from_value" => Type::Result(
                            Box::new(self.table.fresh()),
                            Box::new(Type::ForeignRust {
                                path: "serde_json::Error".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            }),
                        ),
                        _ => Type::ForeignRust {
                            path: "serde_json::Value".to_string(),
                            args: Vec::new(),
                            copy: false,
                            send_sync: true,
                        },
                    });
                }
                if full.starts_with("bytes::Bytes::") {
                    return Some(Type::ForeignRust {
                        path: "bytes::Bytes".to_string(),
                        args: Vec::new(),
                        copy: false,
                        send_sync: true,
                    });
                }
                if full.starts_with("tokio::") {
                    if full.ends_with("::sleep") || full.ends_with("::yield_now") {
                        return Some(Type::Future(Box::new(Type::Unit)));
                    }
                    if full.ends_with("::spawn") {
                        return Some(Type::ForeignRust {
                            path: "tokio::task::JoinHandle".to_string(),
                            args: vec![self.table.fresh()],
                            copy: false,
                            send_sync: true,
                        });
                    }
                    if full.ends_with("::watch::channel") {
                        return Some(Type::Tuple(vec![
                            Type::ForeignRust {
                                path: "tokio::sync::watch::Sender".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            },
                            Type::ForeignRust {
                                path: "tokio::sync::watch::Receiver".to_string(),
                                args: Vec::new(),
                                copy: false,
                                send_sync: true,
                            },
                        ]));
                    }
                }
                if full == "aoclang_rt_core::mmio::MmioReg::from_raw" {
                    self.unsafe_calls.insert(expr.id);
                    let val_ty = args
                        .first()
                        .and_then(|a0| self.expr_types.get(&a0.value.id).cloned())
                        .and_then(|ty| match self.table.resolve(&ty) {
                            Type::Ptr { inner, .. } => Some(*inner),
                            _ => None,
                        })
                        .unwrap_or_else(|| self.table.fresh());
                    return Some(Type::ForeignRust {
                        path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                        args: vec![val_ty, self.table.fresh()],
                        copy: false,
                        send_sync: false,
                    });
                }
                if full == "aoclang_rt_core::mmio::MmioReg::from_addr" {
                    self.unsafe_calls.insert(expr.id);
                    return Some(Type::ForeignRust {
                        path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                        args: vec![self.table.fresh(), self.table.fresh()],
                        copy: false,
                        send_sync: false,
                    });
                }
                if matches!(
                    full.as_str(),
                    "aoclang_rt_core::mmio::fence"
                        | "aoclang_rt_core::mmio::compiler_fence"
                        | "aoclang_rt_core::mmio::kernel_fpu_begin"
                        | "aoclang_rt_core::mmio::kernel_fpu_end"
                ) {
                    return Some(Type::Unit);
                }
                if parts.len() >= 2
                    && parts[parts.len() - 2]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase())
                {
                    return Some(Type::ForeignRust {
                        path: parts[..parts.len() - 1].join("::"),
                        args: Vec::new(),
                        copy: false,
                        send_sync: true,
                    });
                }
                Some(self.table.fresh())
            }
            ImportedNamespace::CFfi(mut path) => {
                path.extend(segs[1..].iter().cloned());
                let fn_name = path.join("::");
                self.unsafe_calls.insert(expr.id);
                self.resolved_refs
                    .insert(func.id, ResolvedRef::CFfiFn(fn_name));
                Some(self.table.fresh())
            }
            ImportedNamespace::CppFfi(mut path) => {
                path.extend(segs[1..].iter().cloned());
                let fn_name = path.join("::");
                self.resolved_refs
                    .insert(func.id, ResolvedRef::CppFfiFn(fn_name));
                Some(self.table.fresh())
            }
            ImportedNamespace::StdFfi => {
                let full = format!("std::ffi::{}", segs[1..].join("::"));
                if segs.last().map(String::as_str) == Some("from_ptr") {
                    self.unsafe_calls.insert(expr.id);
                    self.resolved_refs
                        .insert(func.id, ResolvedRef::ExternalPath(full));
                    return Some(Type::CStr);
                }
                if segs.get(1).map(String::as_str) == Some("CString")
                    && segs.get(2).map(String::as_str) == Some("new")
                {
                    self.resolved_refs
                        .insert(func.id, ResolvedRef::ExternalPath(full));
                    return Some(Type::Result(
                        Box::new(Type::CString),
                        Box::new(Type::ForeignRust {
                            path: "std::ffi::NulError".to_string(),
                            args: Vec::new(),
                            copy: false,
                            send_sync: true,
                        }),
                    ));
                }
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full));
                Some(self.table.fresh())
            }
            ImportedNamespace::CorePtr => {
                let tail = segs[1..].join("::");
                let full = format!("core::ptr::{tail}");
                let fn_name = segs.last().map(String::as_str);
                if matches!(
                    fn_name,
                    Some(
                        "read"
                            | "read_unaligned"
                            | "read_volatile"
                            | "write"
                            | "write_unaligned"
                            | "write_volatile"
                            | "write_bytes"
                            | "copy"
                            | "copy_nonoverlapping"
                            | "replace"
                            | "swap"
                            | "drop_in_place"
                    )
                ) {
                    self.unsafe_calls.insert(expr.id);
                }
                let mut_ptr_arg_idx = match fn_name {
                    Some(
                        "write" | "write_unaligned" | "write_volatile" | "write_bytes" | "replace"
                        | "drop_in_place",
                    ) => vec![0usize],
                    Some("copy" | "copy_nonoverlapping") => vec![1usize],
                    Some("swap") => vec![0usize, 1usize],
                    _ => Vec::new(),
                };
                for idx in mut_ptr_arg_idx {
                    if let Some(a) = args.get(idx)
                        && let Some(ty) = self.expr_types.get(&a.value.id).cloned()
                        && matches!(self.table.resolve(&ty), Type::Ptr { mutable: false, .. })
                    {
                        let name_shown = fn_name.unwrap_or("write");
                        self.error_expr(
                            &a.value,
                            format!(
                                "нельзя записывать через константный указатель «*const T» в `core::ptr::{name_shown}`"
                            ),
                        );
                    }
                }
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full));
                Some(self.table.fresh())
            }
            ImportedNamespace::CoreMmio => {
                let tail = segs[1..].join("::");
                let full = format!("aoclang_rt_core::mmio::{tail}");
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full.clone()));
                if tail == "MmioReg::from_raw" {
                    self.unsafe_calls.insert(expr.id);
                    let val_ty = args
                        .first()
                        .and_then(|a0| self.expr_types.get(&a0.value.id).cloned())
                        .and_then(|ty| match self.table.resolve(&ty) {
                            Type::Ptr { inner, .. } => Some(*inner),
                            _ => None,
                        })
                        .unwrap_or_else(|| self.table.fresh());
                    return Some(Type::ForeignRust {
                        path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                        args: vec![val_ty, self.table.fresh()],
                        copy: false,
                        send_sync: false,
                    });
                }
                if tail == "MmioReg::from_addr" {
                    self.unsafe_calls.insert(expr.id);
                    return Some(Type::ForeignRust {
                        path: "aoclang_rt_core::mmio::MmioReg".to_string(),
                        args: vec![self.table.fresh(), self.table.fresh()],
                        copy: false,
                        send_sync: false,
                    });
                }
                if matches!(
                    tail.as_str(),
                    "fence" | "compiler_fence" | "kernel_fpu_begin" | "kernel_fpu_end"
                ) {
                    return Some(Type::Unit);
                }
                Some(self.table.fresh())
            }
            ImportedNamespace::CoreSyncAtomic => {
                let tail = segs[1..].join("::");
                let full = format!("core::sync::atomic::{tail}");
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full));
                if matches!(tail.as_str(), "fence" | "compiler_fence") {
                    return Some(Type::Unit);
                }
                Some(self.table.fresh())
            }
            ImportedNamespace::CoreNum => {
                let tail = segs[1..].join("::");
                let full = format!("core::num::{tail}");
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full.clone()));
                if let Some((ty_part, method)) = full.rsplit_once("::")
                    && method == "new"
                    && let Some(inner_ty) = nonzero_inner_type(ty_part)
                {
                    if let Some(a0) = args.first()
                        && let Some(a_ty) = self.expr_types.get(&a0.value.id).cloned()
                    {
                        self.unify_at_expr(expr.line, &a0.value, &inner_ty, &a_ty);
                    }
                    return Some(Type::Opt(Box::new(Type::ForeignRust {
                        path: ty_part.to_string(),
                        args: Vec::new(),
                        copy: true,
                        send_sync: true,
                    })));
                }
                Some(self.table.fresh())
            }
            ImportedNamespace::StdSync => {
                let full = format!("std::sync::{}", segs[1..].join("::"));
                self.resolved_refs
                    .insert(func.id, ResolvedRef::ExternalPath(full.clone()));
                Some(Type::ForeignRust {
                    path: full,
                    args: Vec::new(),
                    copy: false,
                    send_sync: true,
                })
            }
            _ => None,
        }
    }

    fn unknown_fn_error(&mut self, scope: &Scope, func: &Expr, other: &str) -> Type {
        // функция есть, но в другой части задачи
        let caller = Self::section_scope(scope);
        if Self::module_of(scope).is_none() {
            let elsewhere = self
                .functions
                .keys()
                .find(|(s, n)| *n == other && matches!(s, Scope::Part(_)) && *s != caller);
            if let Some((Scope::Part(where_), _)) = elsewhere {
                let here = match caller {
                    Scope::Part(kind) => section_name(kind),
                    _ => "common",
                };
                let message = format!(
                    "функция «{other}» определена в {} и не видна в {here}",
                    section_name(*where_)
                );
                return self.error_expr(func, message);
            }
        }
        if AOC_PRELUDE.contains(&other) && !self.is_builtin_active(scope, other) {
            return self.error_expr(
                func,
                format!(
                    "неизвестная функция «{other}» (для std::aoc добавьте «import std::aoc::{other}» или «import std::aoc::*»)"
                ),
            );
        }
        if STD_PRELUDE.contains(&other) && !self.is_builtin_active(scope, other) {
            return self.error_expr(
                func,
                format!("функция «{other}» недоступна в профиле no_std"),
            );
        }
        if CORE_PRELUDE_FPU.contains(&other) && self.opts.fpu_forbid {
            return self.error_expr(
                func,
                format!(
                    "[E_KERNEL_FPU_FORBIDDEN] функция «{other}» запрещена ограничениями профиля"
                ),
            );
        }
        if CORE_PRELUDE_ALLOC.contains(&other) && !self.opts.alloc {
            return self.error_expr(
                func,
                format!("[E_NO_ALLOC_TYPE] функция «{other}» запрещена без аллокатора"),
            );
        }
        let hint = self
            .closest_name(scope, other)
            .map(|candidate| format!("; может, «{candidate}»?"))
            .unwrap_or_default();
        self.error_expr(func, format!("неизвестная функция «{other}»{hint}"))
    }

    fn call_builtin(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        fname: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        if let Some(vis_op) = vis::strip_vis_builtin(fname) {
            return self.check_vis_op(scope, expr, vis_op, false, args, state);
        }
        if matches!(
            fname,
            "print" | "dbg" | "str" | "int" | "float" | "abs" | "fail" | "len" | "reversed"
        ) && !self.check_named(fname, args, &[])
        {
            return Type::Error;
        }
        let one = |this: &mut Self| -> Type {
            match args.len() {
                1 => this.expr(scope, &args[0].value, state),
                _ => this.error_expr(expr, format!("«{fname}» принимает один аргумент")),
            }
        };
        // аргумент, который превращается в текст
        let one_text = |this: &mut Self| -> Type {
            match args.len() {
                1 => this.text_argument(scope, &args[0].value, state),
                _ => this.error_expr(expr, format!("«{fname}» принимает один аргумент")),
            }
        };
        match fname {
            "print" => {
                for arg in args {
                    self.text_argument(scope, &arg.value, state);
                }
                Type::Unit
            }
            "dbg" => {
                if args.is_empty() {
                    return self.error_expr(expr, "«dbg» требует хотя бы один аргумент");
                }
                if args.len() == 1 {
                    let val_ty = self.text_argument(scope, &args[0].value, state);
                    if self.resolved(&val_ty, Some(&args[0].value)) == Type::Unit {
                        return self.error_expr(
                            &args[0].value,
                            "нельзя передать отсутствие значения в dbg",
                        );
                    }
                    val_ty
                } else {
                    let mut any_never = false;
                    for arg in args {
                        let arg_ty = self.text_argument(scope, &arg.value, state);
                        let res = self.resolved(&arg_ty, Some(&arg.value));
                        if res == Type::Unit {
                            return self.error_expr(
                                &arg.value,
                                "нельзя передать отсутствие значения в dbg",
                            );
                        }
                        if res == Type::Never {
                            any_never = true;
                        }
                    }
                    if any_never { Type::Never } else { Type::Str }
                }
            }
            "tap" => {
                if !self.arity(expr.line, "tap", args, 2..=2, &[]) {
                    return Type::Error;
                }
                let (val_expr, val_ty) = self.arg(scope, args, 0, state);
                if self.resolved(&val_ty, Some(&val_expr)) == Type::Unit {
                    return self.error_expr(&val_expr, "нельзя передать отсутствие значения в tap");
                }
                let cb_ret = self.table.fresh();
                self.func_arg(scope, &args[1].value, vec![val_ty.clone()], cb_ret, state);
                val_ty
            }
            "input" => {
                if self.arity(expr.line, "input", args, 0..=2, &[]) {
                    match args.len() {
                        0 => {}
                        1 => {
                            let (arg_expr, arg_ty) = self.arg(scope, args, 0, state);
                            if !self.unchecked(&arg_expr, &arg_ty) {
                                match self.resolved_fresh(arg_expr.line, &arg_ty, Some(&arg_expr)) {
                                    Type::Int => self.expect_int(arg_expr.line, &arg_expr, &arg_ty),
                                    Type::Str => self.expect_str(arg_expr.line, &arg_expr, &arg_ty),
                                    Type::Var(_) | Type::Never | Type::Error => {}
                                    other => {
                                        self.error(
                                            arg_expr.line,
                                            format!(
                                                "input(…) ожидает год (целое число) или путь к файлу (строку), а это {}",
                                                self.type_name(&other)
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                        2 => {
                            let (year_expr, year_ty) = self.arg(scope, args, 0, state);
                            self.expect_int(year_expr.line, &year_expr, &year_ty);
                            let (file_expr, file_ty) = self.arg(scope, args, 1, state);
                            self.expect_str(file_expr.line, &file_expr, &file_ty);
                        }
                        _ => unreachable!(),
                    }
                }
                Type::Str
            }
            "abs" => {
                let ty = one(self);
                match args.first() {
                    // список: модуль каждого элемента
                    Some(arg) => {
                        if self.unchecked(&arg.value, &ty) {
                            Type::Error
                        } else {
                            match self.resolved_fresh(expr.line, &ty, Some(&arg.value)) {
                                Type::Never => Type::Never,
                                Type::List(item) | Type::Set(item) => {
                                    if self.numeric_element(arg.value.line, &item) {
                                        self.need_element(expr.line, &item, fname);
                                        ty
                                    } else {
                                        Type::Error
                                    }
                                }
                                _ if !self.numeric(&arg.value, &ty) => Type::Error,
                                _ => ty,
                            }
                        }
                    }
                    None => ty,
                }
            }
            "min" | "max" => {
                if !self.check_named(fname, args, &["key"]) {
                    return Type::Error;
                }
                if args.is_empty() {
                    return self.error(
                        expr.line,
                        format!("«{fname}» нуждается хотя бы в одном аргументе"),
                    );
                }
                // min(xs, key=f): элемент с наименьшим ключом
                if let Some(key_arg) = args.iter().find(|arg| arg.name.as_deref() == Some("key")) {
                    if !self.arity(expr.line, fname, args, 1..=1, &["key"]) {
                        return Type::Error;
                    }
                    let (list_expr, ty) = self.arg(scope, args, 0, state);
                    let item = self.seq_element(expr.line, fname, &list_expr, &ty);
                    let key_type = self.table.fresh();
                    if let Some(item) = item {
                        self.func_arg(
                            scope,
                            &key_arg.value,
                            vec![item.clone()],
                            key_type.clone(),
                            state,
                        );
                        self.cmp_sites.push((key_arg.value.line, key_type));
                        return item;
                    }
                    return Type::Error;
                }
                let kinds: Vec<Type> = args
                    .iter()
                    .map(|arg| self.expr(scope, &arg.value, state))
                    .collect();
                // один аргумент — список или множество: минимум или максимум его элементов
                if let ([arg], [ty]) = (args, kinds.as_slice()) {
                    if self.unchecked(&arg.value, ty) {
                        return Type::Error;
                    }
                    match self.resolved_fresh(expr.line, ty, Some(&arg.value)) {
                        Type::Never => return Type::Never,
                        Type::List(item) | Type::Set(item) => {
                            self.need_element(expr.line, &item, fname);
                            self.cmp_sites.push((expr.line, (*item).clone()));
                            return *item;
                        }
                        Type::Error => return Type::Error,
                        _ => {}
                    }
                }
                // список/множество и число: минимум или максимум каждого элемента с числом
                if let [left, right] = kinds.as_slice() {
                    let left_kind = self.resolved_fresh(expr.line, left, Some(&args[0].value));
                    let right_kind = self.resolved_fresh(expr.line, right, Some(&args[1].value));
                    if left_kind == Type::Never || right_kind == Type::Never {
                        return Type::Never;
                    }
                    let numeric =
                        |t: &Type| t.is_int() || t.is_float() || matches!(t, Type::Var(_));
                    let pair = match (&left_kind, &right_kind) {
                        (Type::List(item), other) if numeric(other) => {
                            Some((item.clone(), 0, false))
                        }
                        (other, Type::List(item)) if numeric(other) => {
                            Some((item.clone(), 1, false))
                        }
                        (Type::Set(item), other) if numeric(other) => Some((item.clone(), 0, true)),
                        (other, Type::Set(item)) if numeric(other) => Some((item.clone(), 1, true)),
                        _ => None,
                    };
                    if pair.is_none()
                        && !matches!(left_kind, Type::Error)
                        && !matches!(right_kind, Type::Error)
                        && (matches!(left_kind, Type::List(_) | Type::Set(_))
                            || matches!(right_kind, Type::List(_) | Type::Set(_)))
                    {
                        let what =
                            self.type_name(if matches!(left_kind, Type::List(_) | Type::Set(_)) {
                                right
                            } else {
                                left
                            });
                        return self.error(
                            expr.line,
                            format!(
                                "«{fname}» со списком принимает вторым аргументом число, а здесь {what}"
                            ),
                        );
                    }
                    if let Some((item, list_at, is_set)) = pair {
                        if self.unchecked(&args[0].value, left)
                            || self.unchecked(&args[1].value, right)
                        {
                            return Type::Error;
                        }
                        let line = args[list_at].value.line;
                        if !self.numeric_element(line, &item) {
                            return Type::Error;
                        }
                        let scalar = if list_at == 0 { right } else { left };
                        self.unify(line, &item, scalar);
                        if is_set {
                            self.key_sites.push((line, (*item).clone()));
                            return Type::Set(item);
                        }
                        return Type::List(item);
                    }
                }
                let mut first = None;
                for (arg, ty) in args.iter().zip(&kinds) {
                    if !self.numeric(&arg.value, ty) {
                        continue;
                    }
                    if let Some(previous) = &first {
                        self.unify(arg.value.line, previous, ty);
                    } else {
                        first = Some(ty.clone());
                    }
                }
                first.unwrap_or_else(|| self.table.fresh())
            }
            "str" => {
                one_text(self);
                Type::Str
            }
            "Ok" => {
                if !self.arity(expr.line, "Ok", args, 1..=1, &[]) {
                    return Type::Error;
                }
                let (_, val_ty) = self.arg(scope, args, 0, state);
                Type::Result(Box::new(val_ty), Box::new(self.table.fresh()))
            }
            "Err" => {
                if !self.arity(expr.line, "Err", args, 1..=1, &[]) {
                    return Type::Error;
                }
                let (_, err_ty) = self.arg(scope, args, 0, state);
                Type::Result(Box::new(self.table.fresh()), Box::new(err_ty))
            }
            "Bytes" => {
                if !self.opts.alloc {
                    return self.error_expr(
                        expr,
                        "Bytes(...) требует alloc (запрещено при alloc = false)",
                    );
                }
                if !self.arity(expr.line, "Bytes", args, 0..=1, &[]) {
                    return Type::Error;
                }
                if let Some(arg) = args.first() {
                    let _ = self.expr(scope, &arg.value, state);
                }
                Type::Bytes
            }
            "i8" => {
                one(self);
                Type::I8
            }
            "i16" => {
                one(self);
                Type::I16
            }
            "i32" => {
                one(self);
                Type::I32
            }
            "i64" => {
                one(self);
                Type::Int
            }
            "i128" => {
                one(self);
                Type::I128
            }
            "isize" => {
                one(self);
                Type::Isize
            }
            "u8" => {
                one(self);
                Type::U8
            }
            "u16" => {
                one(self);
                Type::U16
            }
            "u32" => {
                one(self);
                Type::U32
            }
            "u64" => {
                one(self);
                Type::U64
            }
            "u128" => {
                one(self);
                Type::U128
            }
            "usize" => {
                one(self);
                Type::Usize
            }
            "f32" => {
                if self.opts.fpu_forbid {
                    return self.error_expr(
                        expr,
                        "[E_KERNEL_FPU_FORBIDDEN] тип f32 запрещён политикой fpu_forbid",
                    );
                }
                one(self);
                Type::F32
            }
            "f64" => {
                if self.opts.fpu_forbid {
                    return self.error_expr(
                        expr,
                        "[E_KERNEL_FPU_FORBIDDEN] тип f64 запрещён политикой fpu_forbid",
                    );
                }
                one(self);
                Type::Float
            }
            "int" => {
                one(self);
                Type::Int
            }
            "float" => {
                if self.opts.fpu_forbid {
                    return self.error_expr(
                        expr,
                        "[E_KERNEL_FPU_FORBIDDEN] тип float запрещён политикой fpu_forbid",
                    );
                }
                one(self);
                Type::Float
            }
            "fail" => {
                if self.opts.forbid_implicit_panics {
                    return self.error_expr(
                        expr,
                        "[E_PANIC_FREE_UNWRAP] функция «fail» запрещена политикой forbid_implicit_panics",
                    );
                }
                if self.arity(expr.line, "fail", args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_str(arg_expr.line, &arg_expr, &ty);
                }
                Type::Never
            }
            "range" => self.error_expr(expr, "range используется только в заголовке цикла for"),
            "len" => {
                let saved_errs = self.errors.len();
                let ty = self
                    .collection_builtin(scope, expr, "len", args, state)
                    .unwrap_or(Type::Error);
                if ty == Type::Error
                    && args.len() == 1
                    && self.errors.len() > saved_errs
                    && let Some(arg_ty) = self.expr_types.get(&args[0].value.id).cloned()
                {
                    let resolved = self.table.resolve(&arg_ty);
                    if matches!(
                        resolved,
                        Type::Bytes | Type::StrSlice | Type::Slice { .. } | Type::Array { .. }
                    ) || matches!(
                        &resolved,
                        Type::ForeignRust { path, .. } if path == "bytes::Bytes"
                    ) {
                        self.errors.truncate(saved_errs);
                        return Type::Int;
                    }
                }
                ty
            }
            other => {
                if let Some(ty) = self.collection_builtin(scope, expr, other, args, state) {
                    return ty;
                }
                self.unknown_fn_error(scope, func, other)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;

    fn analyze_src(text: &str) -> Result<Analysis, Vec<CompileError>> {
        let tokens = lex(text).expect("лексика без ошибок");
        let program = parse(&tokens).expect("разбор без синтаксических ошибок");
        analyze(&program)
    }

    /// Строки и тексты сообщений — в порядке следования.
    fn messages(text: &str) -> Vec<(u32, String)> {
        analyze_src(text)
            .expect_err("ожидалась ошибка компиляции")
            .into_iter()
            .map(|e| (e.line, e.message))
            .collect()
    }

    /// Функция, определённая в part1.
    fn f<'a>(analysis: &'a Analysis, name: &str) -> &'a FnInfo {
        &analysis.functions[&(Scope::Part(SectionKind::Part1), name.to_string())]
    }

    fn var(analysis: &Analysis, scope: Scope, name: &str) -> Type {
        analysis.vars[&(scope, name.to_string())].clone()
    }

    fn opt(ty: Type) -> Type {
        Type::Opt(Box::new(ty))
    }

    #[test]
    fn scalars_are_inferred() {
        let text = "part1:\n    n = 5\n    x = n * 2 + 1\n    name = \"ab\" + \"c\"\n    flag = n > 3 and not (x == 0)\n    text = str(x) + name\n    print(text)\n    print(flag)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "n"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "x"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "name"), Type::Str);
        assert_eq!(var(&analysis, scope.clone(), "flag"), Type::Bool);
        assert_eq!(var(&analysis, scope, "text"), Type::Str);
    }

    #[test]
    fn integer_literal_becomes_float() {
        let text = "part1:\n    n = 5\n    y = n * 1.5\n    print(y)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "n"), Type::Float);
        assert_eq!(var(&analysis, scope, "y"), Type::Float);
    }

    #[test]
    fn mismatched_types() {
        assert_eq!(
            messages("part1:\n    x = 1\n    x = \"a\"\n"),
            // сообщение называет переменную и место, где она получила тип
            vec![(
                3,
                "«x» здесь используется как строка, но в строке 2 это целое число".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    x = \"abc\"\n    y = x + 1\n"),
            vec![(
                3,
                "«x» здесь используется как целое число, но в строке 2 это строка".to_string()
            )]
        );
    }

    #[test]
    fn condition_types() {
        assert_eq!(
            messages("part1:\n    if print(1):\n        pass\n"),
            vec![(
                2,
                "в условии ожидалось логическое значение, а получено отсутствие значения"
                    .to_string()
            )]
        );
        // истинность числа и строки разрешена
        assert!(
            analyze_src("part1:\n    if \"abc\":\n        pass\n    if 5:\n        pass\n").is_ok()
        );
    }

    #[test]
    fn a_variable_must_be_assigned_before_use() {
        assert_eq!(
            messages("part1:\n    print(a)\n    a = 1\n"),
            vec![(2, "переменная «a» используется до присваивания".to_string())]
        );
        assert_eq!(
            messages("part1:\n    total = 0\n    print(tota1)\n"),
            vec![(3, "неизвестное имя «tota1»; может, «total»?".to_string())]
        );
        assert_eq!(
            messages("part1:\n    print(zzz)\n"),
            vec![(2, "неизвестное имя «zzz»".to_string())]
        );
        assert_eq!(
            messages("part1:\n    x = 1\n    if x > 0:\n        best = 1\n    print(best)\n"),
            vec![(
                5,
                "переменная «best» может быть не задана в этом месте".to_string()
            )]
        );
        let both = "part1:\n    x = 1\n    if x > 0:\n        best = 1\n    else:\n        best = 2\n    print(best)\n";
        assert!(analyze_src(both).is_ok());
        assert_eq!(
            messages("part1:\n    for i in range(3):\n        best = i\n    print(best)\n"),
            vec![(
                4,
                "переменная «best» может быть не задана в этом месте".to_string()
            )]
        );
        assert!(
            analyze_src(
                "part1:\n    best = 0\n    for i in range(3):\n        best = i\n    print(best)\n"
            )
            .is_ok()
        );
        assert_eq!(
            messages("part1:\n    for i in range(3):\n        pass\n    print(i)\n"),
            vec![(
                4,
                "имя «i» принадлежит циклу for: снаружи оно не видно".to_string()
            )]
        );
    }

    const MAYBE_NULL: &str =
        "значение может оказаться null: проверьте его на null до использования";

    #[test]
    fn null_is_checked_by_flow() {
        let scope = Scope::Part(SectionKind::Part1);
        let assigned_in_branch =
            "part1:\n    x = null\n    if x == null:\n        x = 0\n    print(x + 1)\n";
        let analysis = analyze_src(assigned_in_branch).expect("без ошибок");
        assert_eq!(var(&analysis, scope.clone(), "x"), opt(Type::Int));

        assert_eq!(
            messages("part1:\n    x = null\n    print(x + 1)\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
        assert!(
            analyze_src("part1:\n    x = null\n    if x != null:\n        print(x + 1)\n").is_ok()
        );
        assert!(analyze_src("part1:\n    x = null\n    if x:\n        print(x + 1)\n").is_ok());
    }

    /// Функция, определённая ниже по тексту, возвращает null: первый проход об этом ещё не знает.
    const FIND_LATER: &str = "part1:\n    x = find(5)\n    print(x * 2)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";

    #[test]
    fn a_later_function_may_return_null() {
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(messages(FIND_LATER), vec![(3, MAYBE_NULL.to_string())]);

        let checked = "part1:\n    x = find(5)\n    if x == null:\n        print(\"нет\")\n    else:\n        print(x * 2)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        let analysis = analyze_src(checked).expect("без ошибок");
        assert_eq!(var(&analysis, scope, "x"), opt(Type::Int));
        // тип результата — тип возвращаемого значения, а признак «может вернуть null» хранится рядом
        assert_eq!(f(&analysis, "find").ret, Type::Int);
        assert!(f(&analysis, "find").may_return_null);
    }

    #[test]
    fn a_loop_condition_checks_null_for_its_body() {
        let text = "part1:\n    q = find(3)\n    while q != null:\n        print(q + 1)\n        q = find(q - 1)\n    print(q)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));

        // после цикла q снова может быть null: только печать
        let text = "part1:\n    q = find(3)\n    while q != null:\n        q = find(q - 1)\n    print(q + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(text), vec![(5, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn an_unchecked_value_does_not_pollute_other_types() {
        // непроверенное значение уходит в функцию: её параметр не должен стать «может отсутствовать»
        let text = "part1:\n    q = find(3)\n    print(find(q - 1))\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        let errors = analyze_src(text).expect_err("есть ошибки");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].line, 3);
        assert_eq!(errors[0].message, MAYBE_NULL);
        let analysis = analyze_src("part1:\n    q = find(3)\n    if q != null:\n        print(find(q - 1))\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n").expect("без ошибок");
        assert_eq!(f(&analysis, "find").params, vec![Type::Int]);
    }

    #[test]
    fn comparing_an_unchecked_value_is_an_error() {
        let text = "part1:\n    q = null\n    if q == null:\n        q = 3\n    if q > 0:\n        print(q)\n    r = null\n    while r > 0:\n        r = r - 1\n";
        assert_eq!(
            messages(text),
            vec![(8, MAYBE_NULL.to_string()), (9, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn a_recursive_search_that_returns_null() {
        let text = "part1:\n    x = f(3)\n    if x != null:\n        print(x)\n    fn f(v):\n        if v <= 0:\n            return null\n        if v == 2:\n            return v * 10\n        return f(v - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(
            var(&analysis, Scope::Part(SectionKind::Part1), "x"),
            opt(Type::Int)
        );
        assert_eq!(f(&analysis, "f").ret, Type::Int);
        assert!(f(&analysis, "f").may_return_null);
    }

    #[test]
    fn mutually_recursive_search_with_null() {
        let text = "part1:\n    print(a(4))\n    fn a(v):\n        if v <= 0:\n            return null\n        if v == 2:\n            return v\n        return b(v - 1)\n    fn b(v):\n        return a(v - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(f(&analysis, "a").ret, Type::Int);
        assert!(f(&analysis, "a").may_return_null);
        assert!(f(&analysis, "b").may_return_null);
    }

    #[test]
    fn a_function_that_only_returns_null_gets_a_clear_message() {
        let text = "part1:\n    print(f(3))\n    fn f(v):\n        if v <= 0:\n            return null\n        return f(v - 1)\n";
        assert_eq!(
            messages(text),
            vec![(
                3,
                "не удалось вывести тип результата функции «f»: она возвращает только null"
                    .to_string()
            )]
        );
    }

    #[test]
    fn a_checked_value_gets_its_type_later() {
        // тип best выясняется только в конце тела цикла (best = i), а используется после проверки раньше
        let text = "part1:\n    best = null\n    for i in range(3):\n        if best != null:\n            prev = best\n            d = prev\n            print(d)\n        best = i\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "best"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "prev"), Type::Int);
        assert_eq!(var(&analysis, scope, "d"), Type::Int);
    }

    #[test]
    fn string_operations() {
        let message = "для строк определены сложение, сцепка (++), повтор (* n) и сравнение";
        assert_eq!(
            messages("part1:\n    a = \"ab\" - \"cd\"\n"),
            vec![(2, message.to_string())]
        );
        assert_eq!(
            messages("part1:\n    a = \"ab\" % 2\n"),
            vec![(2, message.to_string())]
        );
        assert_eq!(
            messages("part1:\n    a = \"ab\" * \"cd\"\n"),
            vec![(
                2,
                "строку можно умножить только на целое число повторов".to_string()
            )]
        );
        // повтор и сцепка дают строку
        let text = "part1:\n    a = \"ab\" * 2\n    b = \"ab\" ++ \"cd\"\n    c = (\"a\" * 3) + b\n    print(a + c)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        for name in ["a", "b", "c"] {
            assert_eq!(var(&analysis, scope.clone(), name), Type::Str);
        }
    }

    #[test]
    fn early_return_removes_the_need_to_check() {
        let text = "part1:\n    x = null\n    if x == null:\n        print(\"нет\")\n        return\n    print(x + 1)\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    }

    #[test]
    fn functions() {
        let text = "part1:\n    print(twice(21))\n    print(fact(5))\n    fn twice(x):\n        return x * 2\n    fn fact(n):\n        if n <= 1:\n            return 1\n        return n * fact(n - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(f(&analysis, "twice").params, vec![Type::Int]);
        assert_eq!(f(&analysis, "twice").ret, Type::Int);
        assert_eq!(f(&analysis, "fact").ret, Type::Int);

        assert_eq!(
            messages("part1:\n    fn add(a, b):\n        return a + b\n    print(add(1))\n"),
            vec![(
                4,
                "функция «add» принимает 2 аргумента, а передано 1".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    print(f())\n    fn f(x):\n        return x\n"),
            vec![(
                2,
                "функция «f» принимает 1 аргумент, а передано 0".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    fn f(x):\n        return x\n    pass\n"),
            vec![(
                2,
                "не удалось вывести типы аргументов функции «f»: она ни разу не вызвана"
                    .to_string()
            )]
        );
        // процедура возвращает отсутствие значения: в арифметике его использовать нельзя
        assert_eq!(
            messages("part1:\n    x = f(1) + 1\n    fn f(x):\n        print(x)\n"),
            vec![(
                2,
                "ожидалось число, а получено отсутствие значения".to_string()
            )]
        );
        assert!(analyze_src("part1:\n    f(1)\n    fn f(x):\n        print(x)\n").is_ok());
        assert_eq!(
            messages("part1:\n    fn f():\n        return 1\n    print(f)\n"),
            vec![(
                4,
                "«f» — функция: для вызова нужны скобки, f(…)".to_string()
            )]
        );
        assert_eq!(
            messages(
                "part1:\n    fn f():\n        fn g():\n            return 1\n        return 2\n"
            ),
            vec![(
                3,
                "функция определяется только на верхнем уровне секции".to_string()
            )]
        );
    }

    #[test]
    fn function_sees_common_but_not_part_variables() {
        let text =
            "common:\n    k = 3\n\npart1:\n    print(f(1))\n    fn f(x):\n        return x + k\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));

        // присваивание внутри функции делает имя локальным, общая переменная не меняется
        let local = "common:\n    k = 3\n\npart1:\n    print(f())\n    fn f():\n        k = 5\n        return k\n";
        assert!(analyze_src(local).is_ok(), "{:?}", messages(local));

        let text = "common:\n    k = 3\n\npart1:\n    fn g():\n        print(k)\n        k = 5\n        return k\n    print(g())\n";
        assert_eq!(
            messages(text),
            vec![(6, "переменная «k» используется до присваивания".to_string())]
        );

        let text = "part1:\n    n = 1\n    print(f())\n    fn f():\n        return n\n";
        assert_eq!(
            messages(text),
            vec![(
                5,
                "функция «f» не видит переменную «n» из части задачи: передайте её параметром"
                    .to_string()
            )]
        );
    }

    #[test]
    fn an_unchecked_argument_makes_the_parameter_optional() {
        // спецификация, раздел 6: передачу в другую функцию разрешает без проверки;
        // параметр становится «может отсутствовать», и использовать его без проверки уже нельзя
        let text = "part1:\n    x = null\n    if x == null:\n        pass\n    print(twice(x))\n    fn twice(v):\n        return v * 2\n";
        assert_eq!(messages(text), vec![(7, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn functions_are_visible_in_their_section_and_from_common() {
        // функция из part1 не видна в part2
        assert_eq!(
            messages(
                "part1:\n    fn helper(x):\n        return x * 2\n\npart2:\n    print(helper(3))\n"
            ),
            vec![(
                6,
                "функция «helper» определена в part1 и не видна в part2".to_string()
            )]
        );
        // одноимённые функции в разных секциях — разные функции
        let text = "part1:\n    print(f(1))\n    fn f(x):\n        return x + 1\n\npart2:\n    print(f(1))\n    fn f(x):\n        return x + 2\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(analysis.functions.len(), 2);
        // функция из common видна из части и из другой функции части
        assert!(analyze_src("common:\n    fn twice(x):\n        return x * 2\n\npart1:\n    print(triple(2))\n    fn triple(x):\n        return twice(x) + twice(x) / 2\n").is_ok());
        // функция из part не видна из common
        assert_eq!(
            messages("common:\n    print(g(1))\n\npart1:\n    fn g(x):\n        return x\n"),
            vec![(
                2,
                "функция «g» определена в part1 и не видна в common".to_string()
            )]
        );
    }

    #[test]
    fn sections_are_validated() {
        assert_eq!(
            messages("common:\n    pass\n"),
            vec![(1, "нужна хотя бы одна секция part1 или part2".to_string())]
        );
        assert_eq!(
            messages("part1:\n    pass\npart2:\n    pass\ncommon:\n    pass\n"),
            vec![(1, "секция common должна стоять первой".to_string())]
        );
        assert_eq!(
            messages("part1:\n    pass\npart1:\n    pass\n"),
            vec![(1, "секция part1 повторяется".to_string())]
        );
    }

    #[test]
    fn parts_get_copies_of_common_variables() {
        let text =
            "common:\n    n = 1\n\npart1:\n    n = 2\n    print(n)\n\npart2:\n    print(n)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(
            var(&analysis, Scope::Part(SectionKind::Part1), "n"),
            Type::Int
        );
        assert_eq!(var(&analysis, Scope::Common, "n"), Type::Int);
        assert_eq!(
            messages("common:\n    n = 1\n\npart2:\n    n = \"a\"\n"),
            vec![(
                5,
                "«n» здесь используется как строка, но в строке 2 это целое число".to_string()
            )]
        );
    }

    #[test]
    fn small_rules() {
        assert_eq!(
            messages("part1:\n    break\n"),
            vec![(2, "«break» может стоять только внутри цикла".to_string())]
        );
        assert_eq!(
            messages("part1:\n    return 1\n"),
            vec![(
                2,
                "return со значением допустим только внутри функции".to_string()
            )]
        );
    }

    #[test]
    fn common_section_flow_and_return() {
        // переменная, заданная только в условной ветке common, может быть не задана в части и функции
        assert_eq!(
            messages("common:\n    if false:\n        answer = 42\n\npart1:\n    print(answer)\n"),
            vec![(
                6,
                "переменная «answer» может быть не задана в этом месте".to_string()
            )]
        );
        assert_eq!(
            messages(
                "common:\n    if false:\n        answer = 42\n\npart1:\n    fn f():\n        return answer\n    print(f())\n"
            ),
            vec![(
                7,
                "переменная «answer» может быть не задана в этом месте".to_string()
            )]
        );
        // проверенная к концу common опциональная переменная проверена на входе в part1,
        // но не внутри функции (часть могла записать null до вызова)
        let ok_in_part =
            "common:\n    x = null\n    if x == null:\n        x = 1\n\npart1:\n    print(x + 1)\n";
        assert!(
            analyze_src(ok_in_part).is_ok(),
            "{:?}",
            messages(ok_in_part)
        );
        assert_eq!(
            messages(
                "common:\n    x = null\n    if x == null:\n        x = 1\n\npart1:\n    fn f():\n        return x + 1\n    print(f())\n"
            ),
            vec![(8, MAYBE_NULL.to_string())]
        );
        // return (в том числе без значения) запрещён в самой секции common, но разрешён в её функциях
        let common_return = "return допустим только внутри функции или части задачи (part1, part2)";
        assert_eq!(
            messages("common:\n    return\n\npart1:\n    pass\n"),
            vec![(2, common_return.to_string())]
        );
        assert_eq!(
            messages("common:\n    return 1\n\npart1:\n    pass\n"),
            vec![(2, common_return.to_string())]
        );
        assert!(
            analyze_src("common:\n    fn f():\n        return 1\n\npart1:\n    print(f())\n")
                .is_ok()
        );
    }

    #[test]
    fn while_break_does_not_apply_else_facts() {
        // выход по break из `while p == null` не доказывает, что p != null
        let text = "part1:\n    p = find(0)\n    while p == null:\n        break\n    print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(text), vec![(5, MAYBE_NULL.to_string())]);

        let grid_text = "part1:\n    g = Grid(\"ab\")\n    p = g.find(\"Z\")\n    while p == null:\n        break\n    print(p[0])\n";
        assert_eq!(messages(grid_text), vec![(6, MAYBE_NULL.to_string())]);

        // нормальный выход из `while p == null` (без break) по-прежнему доказывает p != null
        let normal = "part1:\n    p = null\n    i = 0\n    while p == null:\n        p = find(i)\n        i += 1\n    print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(normal).is_ok(), "{:?}", messages(normal));

        // `while true` с break по-прежнему передаёт факты из break
        let endless = "part1:\n    while true:\n        q = find(1)\n        if q != null:\n            break\n    print(q + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(endless).is_ok(), "{:?}", messages(endless));

        // `while` с обнулением перед break: внутри тела до break p проверено, после цикла — нет
        let break_null = "part1:\n    p = find(1)\n    if p != null:\n        while p > 0:\n            print(p + 1)\n            p = null\n            break\n        print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(break_null), vec![(8, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn continue_updates_loop_fixed_point() {
        // `for` с `p = null; continue` теряет проверку p на следующей итерации
        let for_cont = "part1:\n    p = find(1)\n    if p != null:\n        for i in range(2):\n            print(p + 1)\n            if i == 0:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(for_cont), vec![(5, MAYBE_NULL.to_string())]);

        // и после цикла `for` p тоже может оказаться null
        let for_cont_after = "part1:\n    p = find(1)\n    if p != null:\n        for i in range(2):\n            if i == 0:\n                p = null\n                continue\n        print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(for_cont_after), vec![(8, MAYBE_NULL.to_string())]);

        // `while` с `p = null; continue` теряет проверку p на следующей итерации и в условии
        let while_cont = "part1:\n    p = find(1)\n    i = 0\n    if p != null:\n        while i < 2:\n            print(p + 1)\n            i += 1\n            if i == 1:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(while_cont), vec![(6, MAYBE_NULL.to_string())]);

        let while_cont_cond = "part1:\n    p = find(1)\n    if p != null:\n        while p > 0:\n            if p == 1:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(
            messages(while_cont_cond),
            vec![(4, MAYBE_NULL.to_string()), (5, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn if_exp_with_null_and_optional_branches() {
        let scope = Scope::Part(SectionKind::Part1);
        let text = concat!(
            "part1:\n",
            "    x = 10\n",
            "    p = 1 if true else null\n",
            "    q = null if false else \"ok\"\n",
            "    r = \"ok\" if true else null\n",
            "    s = x if true else null\n",
            "    t = find(1) if true else 0\n",
            "    u = find(1) if true else null\n",
            "    print(x + 1, p, q, r, s, t, u)\n",
            "    fn find(i):\n",
            "        if i > 0:\n",
            "            return i\n",
            "        return null\n",
        );
        let analysis = analyze_src(text).expect("без ошибок");
        // исходная переменная `x` не становится опциональной от `x if true else null`
        assert_eq!(var(&analysis, scope.clone(), "x"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "p"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "q"), opt(Type::Str));
        assert_eq!(var(&analysis, scope.clone(), "r"), opt(Type::Str));
        assert_eq!(var(&analysis, scope.clone(), "s"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "t"), opt(Type::Int));
        assert_eq!(var(&analysis, scope, "u"), opt(Type::Int));

        // результат условного выражения с null требует проверки перед использованием
        assert_eq!(
            messages("part1:\n    p = 1 if true else null\n    print(p + 1)\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
        assert_eq!(
            messages("part1:\n    q = null if false else \"ok\"\n    print(q + \"!\")\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn b7_warns_when_int_lit_var_becomes_float_and_is_divided() {
        // n из целого литерала становится Float из-за `n * 0.5`, поэтому `n / 2` выполняет дробное деление.
        let src = "part1:\n    n = 7\n    print(n / 2)\n    print(n * 0.5)\n";
        let analysis = analyze_src(src).expect("предупреждение Б7 нефатально");
        assert_eq!(
            analysis.warnings.len(),
            1,
            "warnings: {:?}",
            analysis.warnings
        );
        assert_eq!(analysis.warnings[0].line, 3);
        assert!(
            analysis.warnings[0]
                .message
                .contains("переменная «n» выведена как Float во всей секции")
                && analysis.warnings[0].message.contains("float(n)"),
            "текст предупреждения: {}",
            analysis.warnings[0].message
        );

        // С `%` тоже выдаётся предупреждение.
        let mod_src = "part1:\n    n = 7\n    print(n % 2)\n    print(n * 0.5)\n";
        let mod_analysis = analyze_src(mod_src).expect("нефатально");
        assert_eq!(mod_analysis.warnings.len(), 1);
        assert!(mod_analysis.warnings[0].message.contains("«%»"));

        // Идиома `float(n) * 0.5` оставляет `n` целым — предупреждений нет.
        let clean = "part1:\n    n = 7\n    print(n / 2)\n    print(float(n) * 0.5)\n";
        assert!(analyze_src(clean).unwrap().warnings.is_empty());

        // Явный дробный литерал или явный дробный делитель — предупреждений нет.
        let explicit_var = "part1:\n    n = 7.0\n    print(n / 2)\n";
        assert!(analyze_src(explicit_var).unwrap().warnings.is_empty());

        let explicit_div = "part1:\n    n = 7\n    print(n / 2.0)\n    print(n * 0.5)\n";
        assert!(analyze_src(explicit_div).unwrap().warnings.is_empty());

        // Общая переменная из common также предупреждается.
        let common_src = "common:\n    n = 7\npart1:\n    print(n / 2)\n    print(n * 0.5)\n";
        let common_analysis = analyze_src(common_src).expect("нефатально");
        assert_eq!(common_analysis.warnings.len(), 1);
        assert_eq!(common_analysis.warnings[0].line, 4);
    }

    #[test]
    fn p3_diagnostics_single_error_col_and_no_duplicate_unresolved() {
        // NEW-C8: abs(["a"]) выдаёт ровно одну ошибку, а не дубль.
        let abs_errs = analyze_src("part1:\n    print(abs([\"a\"]))\n").unwrap_err();
        assert_eq!(abs_errs.len(), 1, "ошибки: {abs_errs:?}");

        // P3: неизвестная функция сохраняет колонку вызова.
        let unk_errs = analyze_src("part1:\n    print(sroted([1, 2]))\n").unwrap_err();
        assert_eq!(unk_errs.len(), 1);
        assert_eq!(unk_errs[0].line, 2);
        assert_eq!(unk_errs[0].col, Some(11));

        // P3: невыведенный параметр лямбды не дублируется.
        let lam_errs = analyze_src("part1:\n    f = x => x\n").unwrap_err();
        assert_eq!(lam_errs.len(), 1, "ошибки: {lam_errs:?}");
    }

    #[test]
    fn m1_builtins_exact_three_way_split_22_33_92_equals_147() {
        let core_count =
            CORE_PRELUDE_ALWAYS.len() + CORE_PRELUDE_FPU.len() + CORE_PRELUDE_ALLOC.len();
        assert_eq!(core_count, 22, "core::prelude must have 22 items");
        assert_eq!(STD_PRELUDE.len(), 33, "std::prelude must have 33 items");
        assert_eq!(AOC_PRELUDE.len(), 92, "aoc::prelude must have 92 items");
        assert_eq!(core_count + STD_PRELUDE.len() + AOC_PRELUDE.len(), 147);

        let mut all = HashSet::new();
        for &name in CORE_PRELUDE_ALWAYS
            .iter()
            .chain(CORE_PRELUDE_FPU)
            .chain(CORE_PRELUDE_ALLOC)
            .chain(STD_PRELUDE)
            .chain(AOC_PRELUDE)
        {
            assert!(all.insert(name), "duplicate builtin name: {name}");
        }
        assert_eq!(all.len(), 147);
    }

    #[test]
    fn m1_core_profile_frees_aoc_and_std_names_and_enforces_gates() {
        let core_src = r#"
const LIMIT: int = 10

fn path(grid):
    return grid + 1

fn main():
    input = 1
    cycle = 2
    grid = 3
    solve = 4
    X = 5
    Y = 6
    Z = 7
    common = 8
    part1 = 9
    part2 = 10
    target = 11
    print(input + path(grid) + cycle + solve + X + Y + Z + common + part1 + part2 + target + LIMIT)

test "pipe it and lexical shadowing in core":
    a = 10 |> it + 5
    assert a == 15
    b = 10 |> (it => it * 3)
    assert b == 30
    c = [1, 2] |> [it + 100 for it in it]
    assert all(c == [101, 102])
    d = 7 |> match it { it => it + 1 }
    assert d == 8
"#;
        let mut core_opts = CompileOptions::aoc_default();
        core_opts.profile = CompileProfile::Core;
        core_opts.entry_mode = crate::EntryMode::Bin;
        let tokens = crate::lexer::lex_with_profile(core_src, core_opts.profile).unwrap();
        let prog = crate::parser::parse_with_profile(&tokens, core_opts.profile).unwrap();
        let analysis = analyze_with_options(&prog, &core_opts, &ModuleGraph::default()).unwrap();
        assert_eq!(analysis.profile, CompileProfile::Core);

        // `bfs` is not in Core prelude unless imported via `std::aoc`
        let bad_core = "fn main():\n    x = bfs(0, n => [n + 1])\n";
        let t = crate::lexer::lex_with_profile(bad_core, CompileProfile::Core).unwrap();
        let p = crate::parser::parse_with_profile(&t, CompileProfile::Core).unwrap();
        let errs = analyze_with_options(&p, &core_opts, &ModuleGraph::default()).unwrap_err();
        assert!(errs[0].message.contains("неизвестн"), "{errs:?}");

        // With `import std::aoc::*` and `import std::aoc::axes::{X, Y, Z}`
        let with_aoc = "import std::aoc::*\nimport std::aoc::axes::{X, Y, Z}\nfn main():\n    d = bfs(0, n => [n + 1])\n    print(d, X, Y, Z)\n";
        let t2 = crate::lexer::lex_with_profile(with_aoc, CompileProfile::Core).unwrap();
        let p2 = crate::parser::parse_with_profile(&t2, CompileProfile::Core).unwrap();
        assert!(analyze_with_options(&p2, &core_opts, &ModuleGraph::default()).is_ok());

        // `NoStd` disables `print` (`std::prelude`), `!alloc` disables `list`, `fpu_forbid` disables `sqrt`, `forbid_implicit_panics` forbids `fail`
        let mut nostd_opts = core_opts.clone();
        nostd_opts.profile = CompileProfile::NoStd;
        nostd_opts.alloc = false;
        let t3 =
            crate::lexer::lex_with_profile("fn main():\n    print(1)\n", CompileProfile::NoStd)
                .unwrap();
        let p3 = crate::parser::parse_with_profile(&t3, CompileProfile::NoStd).unwrap();
        assert!(analyze_with_options(&p3, &nostd_opts, &ModuleGraph::default()).is_err());
        let t3b = crate::lexer::lex_with_profile(
            "fn main():\n    x = list(1..3)\n",
            CompileProfile::NoStd,
        )
        .unwrap();
        let p3b = crate::parser::parse_with_profile(&t3b, CompileProfile::NoStd).unwrap();
        assert!(analyze_with_options(&p3b, &nostd_opts, &ModuleGraph::default()).is_err());

        let mut fpu_opts = core_opts.clone();
        fpu_opts.fpu_forbid = true;
        let t4 = crate::lexer::lex_with_profile(
            "fn main():\n    print(sqrt(4.0))\n",
            CompileProfile::Core,
        )
        .unwrap();
        let p4 = crate::parser::parse_with_profile(&t4, CompileProfile::Core).unwrap();
        assert!(analyze_with_options(&p4, &fpu_opts, &ModuleGraph::default()).is_err());

        let mut no_panic_opts = core_opts;
        no_panic_opts.forbid_implicit_panics = true;
        let t5 = crate::lexer::lex_with_profile(
            "fn main():\n    fail(\"boom\")\n",
            CompileProfile::Core,
        )
        .unwrap();
        let p5 = crate::parser::parse_with_profile(&t5, CompileProfile::Core).unwrap();
        assert!(analyze_with_options(&p5, &no_panic_opts, &ModuleGraph::default()).is_err());
    }

    fn analyze_core(src: &str) -> Result<Analysis, Vec<CompileError>> {
        let mut opts = CompileOptions::core_default();
        opts.entry_mode = crate::EntryMode::Bin;
        let tokens = crate::lexer::lex_with_profile(src, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&tokens, CompileProfile::Core).unwrap();
        analyze_with_options(&prog, &opts, &ModuleGraph::default())
    }

    #[test]
    fn k01_deferred_generic_bounds_literals_foreign_and_send_sync() {
        // Литеральные кортежи, списки, множества, словари, опции и пустой список проходят ограничения.
        let ok_src = r#"
common:
    fn same<T: PartialEq>(a: T, b: T) -> bool:
        return a == b
    fn dup<T: Clone + Debug>(a: T) -> T:
        return a
part1:
    print(same((1, 2), (1, 2)))
    print(same(["a"], ["a"]))
    print(same({1, 2}, {1, 2}))
    print(same({"a": 1}, {"a": 1}))
    print(same([], []))
    print(dup((1, "a")))
"#;
        analyze_src(ok_src).expect("literal compound types must satisfy generic bounds");

        // Отложенная проверка ловит несовместимый элемент, добавленный в пустой список позже.
        let deferred_bad = r#"
union U:
    a: u32
    b: u8

fn same<T: PartialEq>(a: T, b: T) -> bool:
    return a == b

fn main():
    xs = []
    _ = same(xs, xs)
    xs.append(U { a: 1 })
"#;
        let errs = analyze_core(deferred_bad).unwrap_err();
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("не удовлетворяет ограничению «PartialEq»")),
            "{errs:?}"
        );

        // Send/Sync рекурсивно проверяет поля структуры (*const u8 не Send).
        let non_send = r#"
struct RawBox:
    p: *const u8

fn need_send<T: Send>(x: T) -> int:
    return 1

fn main():
    r = RawBox { p: 0 as *const u8 }
    print(need_send(r))
"#;
        let errs = analyze_core(non_send).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("не удовлетворяет ограничению «Send»")),
            "{errs:?}"
        );

        // ForeignRust в ограничениях: Clone/Debug/PartialEq/Ord/Hash/Display проходят, Show — нет.
        let mut opts = CompileOptions::core_default();
        opts.extern_crates.push(crate::meta::ExternCrateMeta {
            crate_name: "demo".to_string(),
            fns: vec![crate::meta::ExternFnMeta {
                path: "demo::make".to_string(),
                params: vec![],
                ret: "demo::Thing".to_string(),
                is_unsafe: false,
                is_async: false,
            }],
            structs: vec![crate::meta::ExternStructMeta {
                path: "demo::Thing".to_string(),
                is_copy: false,
                is_send_sync: true,
                fields: vec![],
            }],
            ..Default::default()
        });
        let foreign_ok = r#"
import rust::demo
fn check_bounds<T: Clone + Debug + PartialEq + Eq + Ord + Hash + Display + Send>(x: T) -> int:
    return 1
fn main():
    t: demo::Thing = demo::make()
    print(check_bounds(t))
"#;
        let toks = crate::lexer::lex_with_profile(foreign_ok, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&toks, CompileProfile::Core).unwrap();
        analyze_with_options(&prog, &opts, &ModuleGraph::default())
            .expect("ForeignRust should satisfy Rust trait bounds");

        let foreign_bad_show = r#"
import rust::demo
fn need_show<T: Show>(x: T) -> int:
    return 1
fn main():
    t: demo::Thing = demo::make()
    print(need_show(t))
"#;
        let toks = crate::lexer::lex_with_profile(foreign_bad_show, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&toks, CompileProfile::Core).unwrap();
        let errs = analyze_with_options(&prog, &opts, &ModuleGraph::default()).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("не удовлетворяет ограничению «Show»")),
            "{errs:?}"
        );

        // Вложенная packed-структура с @derive(PartialEq) в списке проходит, а Box<Union> — нет.
        let nested_derive = r#"
@repr(C, packed)
@derive(PartialEq)
struct P:
    a: u8
    b: f64

union U:
    a: u32
    b: u8

@derive(PartialEq)
struct Boxed<T>:
    v: T

fn same<T: PartialEq>(a: T, b: T) -> bool:
    return a == b

fn main():
    p = P { a: 1, b: 2.0 }
    print(same([p], [p]))
    b = Boxed { v: U { a: 1 } }
    print(same(b, b))
"#;
        let errs = analyze_core(nested_derive).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.line == 23 && e.message.contains("PartialEq")),
            "Boxed<U> must fail PartialEq while [P] passes: {errs:?}"
        );
        assert!(
            !errs.iter().any(|e| e.line == 21),
            "[P] must pass PartialEq: {errs:?}"
        );
    }

    #[test]
    fn k05_inferred_fn_bounds_propagation_and_impl_hint() {
        let src = r#"
struct Pair<T>:
    a: T
    b: T
impl <T> Pair<T>:
    fn fst(self) -> T:
        return self.a
common:
    fn ident<T>(x: T) -> T:
        return x
    fn wrap<U>(x: U) -> U:
        return ident(x)
    fn total<T>(xs: List<T>) -> int:
        return len(xs)
    fn show_it<T: PartialEq>(a: T):
        print(a)
    fn key_it<T: Hash>(a: T) -> int:
        d = {a: 1}
        return d[a]
    fn sort_it<T>(xs: List<T>) -> List<T>:
        return sorted(xs)
part1:
    print(wrap(1), total([1, 2]), key_it(5), sort_it([2, 1]))
    show_it(1)
    p = Pair { a: 1, b: 2 }
    print(p.fst())
"#;
        let analysis = analyze_src(src).expect("generic functions infer bounds cleanly");
        let ident_bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
            section: SectionKind::Common,
            name: "ident".to_string(),
        }]["T"];
        assert!(
            ident_bounds.iter().any(|b| b == "Clone"),
            "{ident_bounds:?}"
        );

        let wrap_bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
            section: SectionKind::Common,
            name: "wrap".to_string(),
        }]["U"];
        assert!(wrap_bounds.iter().any(|b| b == "Clone"), "{wrap_bounds:?}");

        assert!(
            !analysis.inferred_fn_bounds.contains_key(&Scope::Fn {
                section: SectionKind::Common,
                name: "total".to_string(),
            }),
            "total(xs: List<T>) -> len(xs) should not infer Clone"
        );

        let show_bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
            section: SectionKind::Common,
            name: "show_it".to_string(),
        }]["T"];
        assert!(show_bounds.iter().any(|b| b == "Show"), "{show_bounds:?}");

        let key_bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
            section: SectionKind::Common,
            name: "key_it".to_string(),
        }]["T"];
        assert!(
            key_bounds.iter().any(|b| b == "Clone")
                && key_bounds.iter().any(|b| b == "Ord")
                && key_bounds.iter().any(|b| b == "Debug"),
            "{key_bounds:?}"
        );

        let sort_bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
            section: SectionKind::Common,
            name: "sort_it".to_string(),
        }]["T"];
        assert!(
            sort_bounds.iter().any(|b| b == "AocCmp") && sort_bounds.iter().any(|b| b == "Clone"),
            "{sort_bounds:?}"
        );

        let pair_fst_scope = Scope::ModFn {
            module_id: ROOT_MODULE_ID,
            name: "__impl_0_fst".to_string(),
        };
        assert!(
            analysis.inferred_fn_bounds[&pair_fst_scope]["T"]
                .iter()
                .any(|b| b == "Clone")
        );

        // Вызов с типом, нарушающим выведенное ограничение (float не Ord для key_it).
        let bad_call = r#"
common:
    fn key_it<T>(a: T) -> int:
        d = {a: 1}
        return d[a]
part1:
    print(key_it(1.5))
"#;
        let errs = analyze_src(bad_call).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("не удовлетворяет ограничению «Ord»")),
            "{errs:?}"
        );

        // Подсказка для `impl W<T>:` вместо `impl <T> W<T>:`.
        let bad_impl = r#"
struct W<T>:
    v: T
impl W<T>:
    fn get(self) -> T:
        return self.v
part1:
    pass
"#;
        let errs = analyze_src(bad_impl).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("impl <T> W<T>:")),
            "{errs:?}"
        );
    }

    #[test]
    fn k20_duplicate_decls_report_first_line_and_do_not_overwrite() {
        // Дубликат структуры не затирает поля первой и не даёт ложных ошибок по полю `x`.
        let dup_struct = r#"
struct S:
    x: int

struct S:
    y: str

part1:
    s = S { x: 1 }
    print(s)
"#;
        let errs = analyze_src(dup_struct).unwrap_err();
        assert_eq!(
            errs.len(),
            1,
            "expected exactly 1 error without cascades: {errs:?}"
        );
        assert!(errs[0].message.contains("строка 2"), "{errs:?}");

        // Коллизия с импортированным типом указывает «импортировано».
        let imported_collision = r#"
use vis::{VisScene as Scene}
struct Scene:
    x: int
part1:
    pass
"#;
        let errs = analyze_src(imported_collision).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("уже импортировано") && e.message.contains("строка 2")),
            "{errs:?}"
        );

        // Дубликат функции в AoC не перезаписывает сигнатуру первой (вызов с 1 арг не даёт каскад).
        let dup_fn = r#"
common:
    fn f(x):
        return x + 1
    fn f(x, y):
        return x + y
part1:
    print(f(1))
"#;
        let errs = analyze_src(dup_fn).unwrap_err();
        assert_eq!(errs.len(), 1, "expected only duplicate fn error: {errs:?}");
        assert!(errs[0].message.contains("строка 3"), "{errs:?}");

        // Дубликат метода и константы в Core не перезаписывает первые определения.
        let dup_core = r#"
const K = 1
const K = "oops"
struct A:
    v: int
impl A:
    fn m(self) -> int:
        return self.v
    fn m(self, x: int) -> int:
        return self.v + x
fn main():
    a = A { v: K }
    print(a.m())
"#;
        let errs = analyze_core(dup_core).unwrap_err();
        assert_eq!(
            errs.len(),
            2,
            "expected only dup const + dup method: {errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.message.contains("константа «K»") && e.message.contains("строка 2"))
        );
        assert!(
            errs.iter()
                .any(|e| e.message.contains("метод «m»") && e.message.contains("строка 7"))
        );
    }

    #[test]
    fn k21_path_and_graph_arity_distinguish_prelude_and_vis() {
        let prelude_path = "use vis::*\npart1:\n    path([(0, 0), (1, 1)])\n";
        let errs = analyze_src(prelude_path).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("path (прелюдия AoC)")),
            "{errs:?}"
        );

        let prelude_graph = "use vis::*\npart1:\n    graph({1: [2]}, directed=true)\n";
        let errs = analyze_src(prelude_graph).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("graph (прелюдия AoC)")),
            "{errs:?}"
        );

        let vis_path = "use vis\npart1:\n    vis.path(1, 2, 3)\n";
        let errs = analyze_src(vis_path).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("«vis.path»")),
            "{errs:?}"
        );

        let scene_graph = "use vis\npart1:\n    sc = vis.scene(\"g\")\n    sc.graph(1, 2)\n";
        let errs = analyze_src(scene_graph).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("«VisScene.graph»")),
            "{errs:?}"
        );
    }

    #[test]
    fn s01_packed_structs_allowed_and_unions_rejected_in_comparisons() {
        let packed_ok = r#"
@repr(C, packed)
struct P:
    a: u8
    b: u32

fn main():
    p = P { a: 1, b: 2 }
    q = P { a: 1, b: 2 }
    print(p == q, p < q, p in [q])
    print(sorted([q, p]))
    m = {p: 1}
    print(m[q])
"#;
        analyze_core(packed_ok)
            .expect("packed Copy struct should support ==, <, in, sorted, dict key");

        for bad in [
            "union U:\n    a: u32\n    b: u8\nfn main():\n    u = U { a: 1 }\n    v = U { a: 1 }\n    print(u == v)\n",
            "union U:\n    a: u32\n    b: u8\nfn main():\n    u = U { a: 1 }\n    v = U { a: 1 }\n    print(u < v)\n",
            "union U:\n    a: u32\n    b: u8\nfn main():\n    u = U { a: 1 }\n    print(u in [u])\n",
            "union U:\n    a: u32\n    b: u8\nfn main():\n    u = U { a: 1 }\n    print(sorted([u]))\n",
            "union U:\n    a: u32\n    b: u8\nstruct S:\n    u: U\n    n: int\nfn main():\n    s = S { u: U { a: 1 }, n: 1 }\n    print(s == s)\n",
        ] {
            assert!(analyze_core(bad).is_err(), "expected error for:\n{bad}");
        }
    }

    #[test]
    fn s04_invalid_repr_rejected_at_check() {
        let bad = r#"
@repr(C, packed(3))
pub struct P3:
    a: u8
    b: u32

@repr(C, align(3))
pub struct A3:
    a: u8

fn main():
    pass
"#;
        let errs = analyze_core(bad).unwrap_err();
        assert!(errs.len() >= 2, "{errs:?}");
        assert!(errs.iter().any(|e| e.message.contains("packed(3)")));
        assert!(errs.iter().any(|e| e.message.contains("align(3)")));
    }

    #[test]
    fn s06_recursive_value_types_and_cyclic_aliases() {
        for bad in [
            "struct N:\n    v: N?\npart1:\n    pass\n",
            "struct A:\n    b: B\nstruct B:\n    a: A\npart1:\n    pass\n",
            "enum E:\n    Cons(int, E)\n    Nil\npart1:\n    pass\n",
            "struct Wrap<T>:\n    v: T\nstruct N:\n    w: Wrap<N>\npart1:\n    pass\n",
            "type A = B\ntype B = A\npart1:\n    pass\n",
        ] {
            let errs = analyze_src(bad).expect_err(bad);
            assert!(
                errs.iter().any(|e| {
                    e.message.contains("бесконечный размер")
                        || e.message.contains("циклический псевдоним")
                }),
                "unexpected error for {bad}: {errs:?}"
            );
        }

        // Косвенность через кучу/указатели и прямые ссылки на псевдонимы валидны.
        let ok = r#"
type A = B
type B = int
struct Boxed<T>:
    xs: List<T>
struct Tree:
    val: A
    kids: List<Tree>
    boxed: Boxed<Tree>
part1:
    t = Tree { val: 1, kids: [], boxed: Boxed { xs: [] } }
    print(t)
"#;
        analyze_src(ok).expect("heap-indirected recursive types must be allowed");
    }

    #[test]
    fn s06a_fnptr_coercion_rejects_capturing_and_allows_captureless() {
        // Захват и мутация состояния запрещены для fn(...) во всех позициях приведения.
        for bad in [
            "common:\n    fn apply(g: fn(int) -> int, x: int) -> int:\n        return g(x)\npart1:\n    c = 5\n    print(apply(x => do { c += x; c }, 2))\n",
            "common:\n    fn apply(g: fn(int) -> int, x: int) -> int:\n        return g(x)\npart1:\n    c = 5\n    print(apply(x => x + c, 2))\n",
            "struct H:\n    cb: fn(int) -> int\npart1:\n    c = 5\n    h = H { cb: x => x + c }\n    print(h)\n",
            "part1:\n    c = 5\n    f: fn(int) -> int = x => x + c\n    print(f(1))\n",
            "part1:\n    c = 5\n    f: fn(int) -> int = x => x + 1\n    f = x => x + c\n    print(f(1))\n",
            "part1:\n    c = 5\n    xs: List<fn(int) -> int> = []\n    xs.append(x => x + c)\n",
        ] {
            let errs = analyze_src(bad).expect_err(bad);
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("нельзя привести к указателю на функцию")),
                "expected fnptr coercion error for `{bad}`, got: {errs:?}"
            );
        }

        // Лямбда без захвата (включая вызов статической функции и константы модуля Core) проходит,
        // как и восходящее приведение FnPtr -> Local.
        let ok_core = r#"
const K = 10
fn helper(x: int) -> int:
    return x + K
fn apply_ptr(g: fn(int) -> int, x: int) -> int:
    return g(x)
fn apply_any(g, x: int) -> int:
    return g(x)
fn main():
    f: fn(int) -> int = x => helper(x)
    print(apply_ptr(f, 1))
    print(apply_ptr(x => x + 1, 1))
    c = 5
    print(apply_any(f, 1), apply_any(x => x + c, 1))
    ys = [1, 2, 3].map(f)
    fs = [f, x => x + c]
    print(apply_ptr(f, 2), ys, len(fs))
"#;
        analyze_core(ok_core).expect("captureless lambdas and FnPtr -> Local must pass");
    }

    #[test]
    fn k03_and_s05_extern_rust_crate_arity_and_cfg_out_diagnostics() {
        let mut opts = CompileOptions::core_default();
        let mut cfg_out = BTreeSet::new();
        cfg_out.insert("probe::linux_only".to_string());
        cfg_out.insert("probe::dual".to_string());
        opts.extern_crates.push(crate::meta::ExternCrateMeta {
            crate_name: "probe".to_string(),
            fns: vec![
                crate::meta::ExternFnMeta {
                    path: "probe::measure".to_string(),
                    params: vec!["i64".to_string()],
                    ret: "i64".to_string(),
                    is_unsafe: false,
                    is_async: false,
                },
                crate::meta::ExternFnMeta {
                    path: "probe::dual".to_string(),
                    params: vec!["i64".to_string()],
                    ret: "i64".to_string(),
                    is_unsafe: false,
                    is_async: false,
                },
            ],
            cfg_out_fns: cfg_out,
            ..Default::default()
        });

        let bad_arity = "import rust::probe\nfn main():\n    print(probe::measure(3, 4))\n";
        let toks = crate::lexer::lex_with_profile(bad_arity, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&toks, CompileProfile::Core).unwrap();
        let errs = analyze_with_options(&prog, &opts, &ModuleGraph::default()).unwrap_err();
        assert!(
            errs.iter().any(|e| {
                e.message.contains("probe::measure") && e.message.contains("принимает 1 аргумент")
            }),
            "{errs:?}"
        );

        let cfg_excluded = "import rust::probe\nfn main():\n    probe::linux_only()\n";
        let toks = crate::lexer::lex_with_profile(cfg_excluded, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&toks, CompileProfile::Core).unwrap();
        let errs = analyze_with_options(&prog, &opts, &ModuleGraph::default()).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("#[cfg(...)]")),
            "{errs:?}"
        );

        // Если для пути есть активная ветвь (dual), cfg_out не даёт ложной ошибки.
        let active_dual = "import rust::probe\nfn main():\n    print(probe::dual(1))\n";
        let toks = crate::lexer::lex_with_profile(active_dual, CompileProfile::Core).unwrap();
        let prog = crate::parser::parse_with_profile(&toks, CompileProfile::Core).unwrap();
        analyze_with_options(&prog, &opts, &ModuleGraph::default())
            .expect("active exact sibling must override cfg_out_fns");
    }

    #[test]
    fn generic_path_dijkstra_astar_infer_eq_hash_clone_bounds() {
        let src = r#"
common:
    fn walk_path<T>(s: T, g: T) -> Opt<List<T>>:
        return path(s, g, v => [g] if v == s else [])
    fn solve_d<T: Eq + Hash + Clone>(s: T, g: T) -> Opt<(int, List<T>)>:
        return dijkstra_path(s, g, v => [(g, 2)] if v == s else [])
    fn solve_a<T: Ord + Hash + Clone>(s: T, g: T) -> Opt<(int, List<T>)>:
        return astar(s, g, v => [(g, 2)] if v == s else [], v => 0 if v == g else 1)
    fn solve_ord<T: Ord + Clone>(s: T, g: T) -> int:
        return astar(s, g, v => [(g, 1)] if v == s else [], v => 0 if v == g else 1)![0]
part1:
    print(walk_path(0, 1)!, solve_d(Bits([0]), Bits([1]))!, solve_a(0, 1)!, solve_ord(0, 1))
"#;
        let analysis =
            analyze_src(src).expect("generic path/dijkstra_path/astar should infer cleanly");
        for fn_name in ["walk_path", "solve_d", "solve_a", "solve_ord"] {
            let bounds = &analysis.inferred_fn_bounds[&Scope::Fn {
                section: SectionKind::Common,
                name: fn_name.to_string(),
            }]["T"];
            assert!(
                bounds.iter().any(|b| b == "Eq")
                    && bounds.iter().any(|b| b == "Hash")
                    && bounds.iter().any(|b| b == "Clone"),
                "{fn_name} should infer Eq + Hash + Clone, got {bounds:?}"
            );
            assert!(
                !bounds.iter().any(|b| b == "Ord"),
                "{fn_name} should not unnecessarily infer Ord, got {bounds:?}"
            );
        }

        // Вызов `fn solve_ord<T: Ord + Clone>` с `RectIndex` (есть Ord + Clone, нет Hash) даёт чистую ошибку.
        let bad_hash = r#"
common:
    fn solve_ord<T: Ord + Clone>(s: T, g: T) -> int:
        return astar(s, g, v => [(g, 1)] if v == s else [], _ => 0)![0]
part1:
    r = RectIndex([(0, 0)])
    print(solve_ord(r, r))
"#;
        let errs = analyze_src(bad_hash).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("не удовлетворяет ограничению «Hash»")),
            "{errs:?}"
        );
    }

    #[test]
    fn bits_pipe_count_and_any_resolve_to_bits_methods() {
        let src = r#"
common:
    fn cnt(b):
        return b |> count()
part1:
    b = Bits([1, 3])
    xs = [b, Bits()]
    mask = [true, false, true]
    print(b |> count, b |> count(), b |> any, b |> any(), b |> empty)
    print(xs |>> count, xs |>> count(), xs |>> any, xs |>> any())
    print(cnt(b), xs |>> (m => m |> count()), xs |>> (m => m |> any()))
    print(mask |> count, mask |> count(), mask |> any, mask |> any())
"#;
        analyze_src(src).expect("Bits count/any pipes and Bool mask pipes should both work");
    }
}
