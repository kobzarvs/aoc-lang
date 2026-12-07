//! Экспорт C99/C11 заголовков (`include/<pkg>.h`) и C++ заголовков (`include/<pkg>.hpp`)
//! из метаданных `.aocmeta` (`AocMeta`).

use std::collections::HashSet;

use aoclang_core::meta::{AocMeta, PubEnumMeta, PubFnMeta, PubStructMeta};

/// Извлекает имена `@no_mangle extern "C"` функций из сгенерированного Rust-кода.
pub fn extract_no_mangle_c_fns(rust_code: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let lines: Vec<&str> = rust_code.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == "#[unsafe(no_mangle)]" || trimmed == "#[no_mangle]" {
            for next in lines.iter().skip(idx + 1).take(4) {
                let nt = next.trim();
                if nt.starts_with("#[") {
                    continue;
                }
                if let Some(pos) = nt.find("extern \"C")
                    && let Some(fn_pos) = nt[pos..].find("fn ")
                {
                    let rest = &nt[pos + fn_pos + 3..];
                    let fname: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !fname.is_empty() {
                        out.insert(fname);
                    }
                }
                break;
            }
        }
    }
    out
}

/// Проверяет, содержит ли `AocMeta` экспортируемые для C элементы (`@repr(C)` типы или `@no_mangle` функции).
pub fn has_c_exports(meta: &AocMeta, no_mangle_fns: Option<&HashSet<String>>) -> bool {
    let has_c_struct = meta.structs.iter().any(is_c_repr_struct);
    let has_c_enum = meta.enums.iter().any(is_c_repr_enum);
    let has_c_fn = match no_mangle_fns {
        Some(set) => !set.is_empty(),
        None => meta
            .fns
            .iter()
            .any(|f| f.generics.is_empty() && f.is_method_of.is_none()),
    };
    has_c_struct || has_c_enum || has_c_fn
}

fn is_c_repr_struct(s: &PubStructMeta) -> bool {
    s.generics.is_empty()
        && s.repr
            .as_deref()
            .is_some_and(|r| r.contains('C') || r.contains("transparent"))
}

fn is_c_repr_enum(e: &PubEnumMeta) -> bool {
    e.generics.is_empty()
        && !e.variants.is_empty()
        && e.variants.iter().all(|v| v.kind == "unit")
        && e.repr.as_deref().is_some_and(|r| {
            r.contains('C')
                || matches!(
                    r,
                    "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "u64" | "i64"
                )
        })
}

fn header_guard(pkg_name: &str, suffix: &str) -> String {
    let mut clean: String = pkg_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        clean = "MODULE".to_string();
    }
    format!("AOCLANG_{clean}_{suffix}")
}

fn split_top_level_comma(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth_angle = 0usize;
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '<' => depth_angle += 1,
            '>' => depth_angle = depth_angle.saturating_sub(1),
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_bracket += 1,
            ']' => depth_bracket = depth_bracket.saturating_sub(1),
            ',' if depth_angle == 0 && depth_paren == 0 && depth_bracket == 0 => {
                parts.push(s[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn fixed_width_c_int_type(repr: &str) -> Option<(&'static str, &'static str)> {
    match repr.trim() {
        "u8" => Some(("u8", "uint8_t")),
        "i8" => Some(("i8", "int8_t")),
        "u16" => Some(("u16", "uint16_t")),
        "i16" => Some(("i16", "int16_t")),
        "u32" => Some(("u32", "uint32_t")),
        "i32" => Some(("i32", "int32_t")),
        "u64" => Some(("u64", "uint64_t")),
        "i64" => Some(("i64", "int64_t")),
        _ => None,
    }
}

fn map_nonnull_inner(t: &str, known_types: &HashSet<String>) -> Option<String> {
    let inner = t.strip_prefix("NonNull<")?.strip_suffix('>')?.trim();
    if inner == "()" || inner == "c_void" {
        Some("void*".to_string())
    } else {
        Some(format!("{}*", map_c_type(inner, known_types)?))
    }
}

fn map_c_type(ty: &str, known_types: &HashSet<String>) -> Option<String> {
    let t = ty.trim();
    match t {
        "()" | "c_void" => Some("void".to_string()),
        "bool" => Some("bool".to_string()),
        "i8" => Some("int8_t".to_string()),
        "u8" => Some("uint8_t".to_string()),
        "i16" => Some("int16_t".to_string()),
        "u16" => Some("uint16_t".to_string()),
        "i32" => Some("int32_t".to_string()),
        "u32" => Some("uint32_t".to_string()),
        "i64" => Some("int64_t".to_string()),
        "u64" => Some("uint64_t".to_string()),
        "isize" => Some("intptr_t".to_string()),
        "usize" => Some("uintptr_t".to_string()),
        "f32" => Some("float".to_string()),
        "f64" => Some("double".to_string()),
        "char" => Some("uint32_t".to_string()),
        "CStr" => Some("const char*".to_string()),
        _ if t.starts_with("*const ") => {
            let inner = t.strip_prefix("*const ")?.trim();
            if inner == "()" || inner == "c_void" {
                Some("const void*".to_string())
            } else {
                Some(format!("const {}*", map_c_type(inner, known_types)?))
            }
        }
        _ if t.starts_with("*mut ") => {
            let inner = t.strip_prefix("*mut ")?.trim();
            if inner == "()" || inner == "c_void" {
                Some("void*".to_string())
            } else {
                Some(format!("{}*", map_c_type(inner, known_types)?))
            }
        }
        _ if t.starts_with("NonNull<") && t.ends_with('>') => map_nonnull_inner(t, known_types),
        _ if t.starts_with("NonNull<") && t.ends_with(">?") => {
            map_nonnull_inner(t.strip_suffix('?')?.trim(), known_types)
        }
        _ if t.starts_with("Option<NonNull<") && t.ends_with(">>") => {
            let inner = t.strip_prefix("Option<")?.strip_suffix('>')?.trim();
            map_nonnull_inner(inner, known_types)
        }
        _ if t.starts_with("Opaque#") || known_types.contains(t) => Some(t.to_string()),
        _ => None,
    }
}

/// Форматирует объявление поля/параметра C (`uint8_t data[16]`, `int32_t (*cb)(int32_t)` и т.д.).
fn map_c_decl(ty: &str, name: &str, known_types: &HashSet<String>) -> Option<String> {
    let t = ty.trim();
    if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
        && let Some((elem, len)) = inner.rsplit_once(';')
    {
        let elem_c = map_c_type(elem, known_types)?;
        return Some(format!("{elem_c} {name}[{}]", len.trim()));
    }
    if let Some(rest) = t.strip_prefix("extern_c_fn(")
        && let Some((params_raw, ret_raw)) = rest.rsplit_once(") -> ")
    {
        let ret_c = map_c_type(ret_raw, known_types)?;
        let params_list = split_top_level_comma(params_raw);
        let params_c = if params_list.is_empty() {
            "void".to_string()
        } else {
            let mut mapped = Vec::new();
            for p in params_list {
                mapped.push(map_c_type(p, known_types)?);
            }
            mapped.join(", ")
        };
        return Some(format!("{ret_c} (*{name})({params_c})"));
    }
    let c_ty = map_c_type(t, known_types)?;
    Some(format!("{c_ty} {name}"))
}

fn is_c_exportable_fn(
    f: &PubFnMeta,
    no_mangle_fns: Option<&HashSet<String>>,
    known_types: &HashSet<String>,
) -> bool {
    if !f.generics.is_empty() || f.is_method_of.is_some() {
        return false;
    }
    if let Some(set) = no_mangle_fns
        && !set.contains(&f.name)
    {
        return false;
    }
    if map_c_type(&f.ret, known_types).is_none() {
        return false;
    }
    f.params
        .iter()
        .all(|p| map_c_decl(&p.canonical_type, &p.name, known_types).is_some())
}

/// Генерирует C99/C11 заголовок `include/<pkg>.h` из `AocMeta`.
pub fn render_c_header(
    pkg_name: &str,
    meta: &AocMeta,
    no_mangle_fns: Option<&HashSet<String>>,
) -> String {
    let guard = header_guard(pkg_name, "H");
    let mut known_types: HashSet<String> = HashSet::new();
    for s in &meta.structs {
        if is_c_repr_struct(s) {
            known_types.insert(s.name.clone());
        }
    }
    for e in &meta.enums {
        if is_c_repr_enum(e) {
            known_types.insert(e.name.clone());
        }
    }

    let mut out = String::new();
    out.push_str("/* AUTO-GENERATED BY aoclangc — DO NOT EDIT */\n");
    out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
    out.push_str("#include <stdbool.h>\n");
    out.push_str("#include <stddef.h>\n");
    out.push_str("#include <stdint.h>\n\n");
    out.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");

    for e in &meta.enums {
        if !is_c_repr_enum(e) {
            continue;
        }
        if let Some((repr_name, c_int_ty)) = e.repr.as_deref().and_then(fixed_width_c_int_type) {
            out.push_str(&format!("/* @repr({repr_name}) */\n"));
            out.push_str(&format!("typedef {c_int_ty} {};\n", e.name));
            out.push_str("enum {\n");
            for (idx, v) in e.variants.iter().enumerate() {
                let comma = if idx + 1 < e.variants.len() { "," } else { "" };
                out.push_str(&format!("    {}_{} = {idx}{comma}\n", e.name, v.name));
            }
            out.push_str("};\n\n");
        } else {
            out.push_str(&format!("typedef enum {} {{\n", e.name));
            for (idx, v) in e.variants.iter().enumerate() {
                let comma = if idx + 1 < e.variants.len() { "," } else { "" };
                out.push_str(&format!("    {}_{} = {idx}{comma}\n", e.name, v.name));
            }
            out.push_str(&format!("}} {};\n\n", e.name));
        }
    }

    for s in &meta.structs {
        if !is_c_repr_struct(s) {
            continue;
        }
        if s.fields.is_empty() {
            out.push_str(&format!("typedef struct {} {};\n\n", s.name, s.name));
            continue;
        }
        let is_packed = s.repr.as_deref().is_some_and(|r| r.contains("packed"));
        if is_packed {
            out.push_str("#pragma pack(push, 1)\n");
        }
        out.push_str(&format!("typedef struct {} {{\n", s.name));
        for f in &s.fields {
            if let Some(decl) = map_c_decl(&f.canonical_type, &f.name, &known_types) {
                out.push_str(&format!("    {decl};\n"));
            } else {
                out.push_str(&format!(
                    "    /* unsupported field {}: {} */\n",
                    f.name, f.canonical_type
                ));
            }
        }
        out.push_str(&format!("}} {};\n", s.name));
        if is_packed {
            out.push_str("#pragma pack(pop)\n");
        }
        out.push('\n');
    }

    for f in &meta.fns {
        if !is_c_exportable_fn(f, no_mangle_fns, &known_types) {
            continue;
        }
        let ret_c = map_c_type(&f.ret, &known_types).unwrap_or_else(|| "void".to_string());
        let params_c = if f.params.is_empty() {
            "void".to_string()
        } else {
            f.params
                .iter()
                .filter_map(|p| map_c_decl(&p.canonical_type, &p.name, &known_types))
                .collect::<Vec<_>>()
                .join(", ")
        };
        out.push_str(&format!("{ret_c} {}({params_c});\n", f.name));
    }

    out.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n");
    out.push_str(&format!("#endif /* {guard} */\n"));
    out
}

/// Генерирует C++ заголовок `include/<pkg>.hpp` поверх `include/<pkg>.h`.
pub fn render_cpp_header(pkg_name: &str, meta: &AocMeta) -> String {
    let guard = header_guard(pkg_name, "HPP");
    let ns: String = pkg_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut out = String::new();
    out.push_str("// AUTO-GENERATED BY aoclangc — DO NOT EDIT\n");
    out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
    out.push_str("#include <cstdbool>\n");
    out.push_str("#include <cstddef>\n");
    out.push_str("#include <cstdint>\n");
    out.push_str(&format!("#include \"{pkg_name}.h\"\n\n"));
    out.push_str(&format!("namespace {ns} {{\n"));
    for s in &meta.structs {
        if is_c_repr_struct(s) {
            out.push_str(&format!("    using ::{};\n", s.name));
        }
    }
    for e in &meta.enums {
        if is_c_repr_enum(e) {
            out.push_str(&format!("    using ::{};\n", e.name));
        }
    }
    out.push_str(&format!("}} // namespace {ns}\n\n"));
    out.push_str(&format!("#endif // {guard}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoclang_core::meta::{ModuleEffects, PubFieldMeta, PubParamMeta, PubVariantMeta};

    #[test]
    fn renders_valid_c11_and_cpp_headers_from_aocmeta() {
        let meta = AocMeta {
            schema_version: 2,
            module_name: "net_ffi".to_string(),
            profile: "core".to_string(),
            effects: ModuleEffects::default(),
            consts: Vec::new(),
            fns: vec![PubFnMeta {
                name: "packet_sum".to_string(),
                generics: Vec::new(),
                params: vec![
                    PubParamMeta {
                        name: "pkt".to_string(),
                        canonical_type: "*const Packet".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "cb".to_string(),
                        canonical_type: "extern_c_fn(i32) -> i32".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                ],
                ret: "i32".to_string(),
                is_method_of: None,
            }],
            structs: vec![PubStructMeta {
                name: "Packet".to_string(),
                generics: Vec::new(),
                fields: vec![
                    PubFieldMeta {
                        name: "tag".to_string(),
                        is_pub: true,
                        canonical_type: "u8".to_string(),
                    },
                    PubFieldMeta {
                        name: "payload".to_string(),
                        is_pub: true,
                        canonical_type: "[u8; 4]".to_string(),
                    },
                ],
                repr: Some("C, packed".to_string()),
                derives: Vec::new(),
                size: Some(5),
                align: Some(1),
            }],
            enums: vec![PubEnumMeta {
                name: "Status".to_string(),
                generics: Vec::new(),
                variants: vec![
                    PubVariantMeta {
                        name: "Ok".to_string(),
                        kind: "unit".to_string(),
                        payload_types: Vec::new(),
                        field_names: Vec::new(),
                    },
                    PubVariantMeta {
                        name: "Err".to_string(),
                        kind: "unit".to_string(),
                        payload_types: Vec::new(),
                        field_names: Vec::new(),
                    },
                ],
                repr: Some("C".to_string()),
                derives: Vec::new(),
            }],
            type_aliases: Vec::new(),
            layouts: Vec::new(),
        };

        let mut exported = HashSet::new();
        exported.insert("packet_sum".to_string());
        let h = render_c_header("net_ffi", &meta, Some(&exported));
        assert!(h.contains("#ifndef AOCLANG_NET_FFI_H"), "{h}");
        assert!(h.contains("#include <stdint.h>"), "{h}");
        assert!(h.contains("#pragma pack(push, 1)"), "{h}");
        assert!(h.contains("uint8_t payload[4];"), "{h}");
        assert!(h.contains("int32_t (*cb)(int32_t)"), "{h}");
        assert!(
            h.contains("int32_t packet_sum(const Packet* pkt, int32_t (*cb)(int32_t));"),
            "{h}"
        );

        let hpp = render_cpp_header("net_ffi", &meta);
        assert!(hpp.contains("#include \"net_ffi.h\""), "{hpp}");
        assert!(hpp.contains("namespace net_ffi"), "{hpp}");
    }

    #[test]
    fn renders_nullable_nonnull_and_fixed_width_repr_enums() {
        let meta = AocMeta {
            schema_version: 2,
            module_name: "abi".to_string(),
            profile: "core".to_string(),
            effects: ModuleEffects::default(),
            consts: Vec::new(),
            fns: vec![PubFnMeta {
                name: "take_opt_ptr".to_string(),
                generics: Vec::new(),
                params: vec![
                    PubParamMeta {
                        name: "p".to_string(),
                        canonical_type: "NonNull<u8>?".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "v".to_string(),
                        canonical_type: "Option<NonNull<c_void>>".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "c".to_string(),
                        canonical_type: "Color".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                ],
                ret: "NonNull<i32>?".to_string(),
                is_method_of: None,
            }],
            structs: Vec::new(),
            enums: vec![PubEnumMeta {
                name: "Color".to_string(),
                generics: Vec::new(),
                variants: vec![
                    PubVariantMeta {
                        name: "Red".to_string(),
                        kind: "unit".to_string(),
                        payload_types: Vec::new(),
                        field_names: Vec::new(),
                    },
                    PubVariantMeta {
                        name: "Blue".to_string(),
                        kind: "unit".to_string(),
                        payload_types: Vec::new(),
                        field_names: Vec::new(),
                    },
                ],
                repr: Some("u8".to_string()),
                derives: Vec::new(),
            }],
            type_aliases: Vec::new(),
            layouts: Vec::new(),
        };
        let h = render_c_header("abi", &meta, None);
        assert!(h.contains("/* @repr(u8) */"), "{h}");
        assert!(h.contains("typedef uint8_t Color;"), "{h}");
        assert!(h.contains("Color_Red = 0"), "{h}");
        assert!(
            h.contains("int32_t* take_opt_ptr(uint8_t* p, void* v, Color c);"),
            "{h}"
        );
    }
}
