//! Генерация вспомогательного кода для 4D (Full-Stack Web):
//! - политика `json_i64 = "string"` для безопасной передачи `i64`/`u64` через JS JSON;
//! - аннотации `#[serde(with = "...")]` для полей структур и перечислений с `Serialize`/`Deserialize`.

use crate::CompileOptions;
use crate::ast::{Attr, Program, TopItem, TypeExpr};
use crate::module_graph::LoadedModule;

pub(super) fn struct_has_serde_derive(attrs: &[Attr]) -> bool {
    attrs.iter().any(|a| {
        a.name == "derive"
            && a.args.iter().any(|arg| {
                let last = arg.trim().rsplit("::").next().unwrap_or("");
                matches!(last, "Serialize" | "Deserialize")
            })
    })
}

fn program_has_serde_derive(program: &Program) -> bool {
    program.items.iter().any(|item| match item {
        TopItem::Struct(s) => struct_has_serde_derive(&s.attrs),
        TopItem::Enum(e) => struct_has_serde_derive(&e.attrs),
        _ => false,
    })
}

pub(super) fn needs_json_i64_helpers(
    program: &Program,
    modules: &[LoadedModule],
    opts: &CompileOptions,
) -> bool {
    opts.json_i64_string
        && (program_has_serde_derive(program)
            || modules.iter().any(|m| program_has_serde_derive(&m.program)))
}

fn opt_inner_serde_attr(
    inner: &TypeExpr,
    is_imported_submod: bool,
    with_default: bool,
) -> Option<&'static str> {
    let TypeExpr::Named { path, args } = inner else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    match path.last().map(String::as_str) {
        Some("i64" | "int") => Some(match (is_imported_submod, with_default) {
            (true, true) => "#[serde(default, with = \"super::__aoc_serde_opt_i64_str\")]",
            (false, true) => "#[serde(default, with = \"__aoc_serde_opt_i64_str\")]",
            (true, false) => "#[serde(with = \"super::__aoc_serde_opt_i64_str\")]",
            (false, false) => "#[serde(with = \"__aoc_serde_opt_i64_str\")]",
        }),
        Some("u64") => Some(match (is_imported_submod, with_default) {
            (true, true) => "#[serde(default, with = \"super::__aoc_serde_opt_u64_str\")]",
            (false, true) => "#[serde(default, with = \"__aoc_serde_opt_u64_str\")]",
            (true, false) => "#[serde(with = \"super::__aoc_serde_opt_u64_str\")]",
            (false, false) => "#[serde(with = \"__aoc_serde_opt_u64_str\")]",
        }),
        _ => None,
    }
}

pub(super) fn field_serde_with_attr_for_named(
    ty: &TypeExpr,
    is_imported_submod: bool,
    with_default: bool,
) -> Option<&'static str> {
    match ty {
        TypeExpr::Named { path, args } if args.is_empty() => {
            match path.last().map(String::as_str) {
                Some("i64" | "int") => Some(if is_imported_submod {
                    "#[serde(with = \"super::__aoc_serde_i64_str\")]"
                } else {
                    "#[serde(with = \"__aoc_serde_i64_str\")]"
                }),
                Some("u64") => Some(if is_imported_submod {
                    "#[serde(with = \"super::__aoc_serde_u64_str\")]"
                } else {
                    "#[serde(with = \"__aoc_serde_u64_str\")]"
                }),
                _ => None,
            }
        }
        TypeExpr::Opt(inner) => opt_inner_serde_attr(inner, is_imported_submod, with_default),
        TypeExpr::Named { path, args }
            if args.len() == 1
                && matches!(path.last().map(String::as_str), Some("Option" | "Opt")) =>
        {
            opt_inner_serde_attr(&args[0], is_imported_submod, with_default)
        }
        _ => None,
    }
}

pub(super) fn field_serde_with_attr(
    ty: &TypeExpr,
    is_imported_submod: bool,
) -> Option<&'static str> {
    field_serde_with_attr_for_named(ty, is_imported_submod, true)
}

pub(super) fn json_i64_helper_lines() -> Vec<String> {
    let code = "\
#[allow(dead_code)]
mod __aoc_serde_i64_str {
    pub fn serialize<S: serde::Serializer>(val: &i64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&val.to_string())
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = i64;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(\"i64 or decimal string\")
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<i64, E> { Ok(v) }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<i64, E> {
                i64::try_from(v).map_err(|_| E::custom(\"i64 overflow\"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<i64, E> {
                v.parse::<i64>().map_err(E::custom)
            }
        }
        d.deserialize_any(V)
    }
}

#[allow(dead_code)]
mod __aoc_serde_u64_str {
    pub fn serialize<S: serde::Serializer>(val: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&val.to_string())
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = u64;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(\"u64 or decimal string\")
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<u64, E> { Ok(v) }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<u64, E> {
                u64::try_from(v).map_err(|_| E::custom(\"u64 underflow\"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<u64, E> {
                v.parse::<u64>().map_err(E::custom)
            }
        }
        d.deserialize_any(V)
    }
}

#[allow(dead_code)]
mod __aoc_serde_opt_i64_str {
    pub fn serialize<S: serde::Serializer>(val: &Option<i64>, s: S) -> Result<S::Ok, S::Error> {
        match val {
            Some(v) => s.serialize_some(&v.to_string()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Option<i64>;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(\"optional i64 or decimal string\")
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Option<i64>, E> { Ok(None) }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Option<i64>, E> { Ok(None) }
            fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<Option<i64>, D2::Error> {
                super::__aoc_serde_i64_str::deserialize(d).map(Some)
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Option<i64>, E> { Ok(Some(v)) }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Option<i64>, E> {
                i64::try_from(v).map(Some).map_err(|_| E::custom(\"i64 overflow\"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Option<i64>, E> {
                v.parse::<i64>().map(Some).map_err(E::custom)
            }
        }
        d.deserialize_option(V)
    }
}

#[allow(dead_code)]
mod __aoc_serde_opt_u64_str {
    pub fn serialize<S: serde::Serializer>(val: &Option<u64>, s: S) -> Result<S::Ok, S::Error> {
        match val {
            Some(v) => s.serialize_some(&v.to_string()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Option<u64>;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(\"optional u64 or decimal string\")
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Option<u64>, E> { Ok(None) }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Option<u64>, E> { Ok(None) }
            fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<Option<u64>, D2::Error> {
                super::__aoc_serde_u64_str::deserialize(d).map(Some)
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Option<u64>, E> { Ok(Some(v)) }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Option<u64>, E> {
                u64::try_from(v).map(Some).map_err(|_| E::custom(\"u64 underflow\"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Option<u64>, E> {
                v.parse::<u64>().map(Some).map_err(E::custom)
            }
        }
        d.deserialize_option(V)
    }
}";
    code.lines().map(str::to_string).collect()
}
