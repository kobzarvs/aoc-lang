//! Экспорт C99/C11 заголовков (`include/<pkg>.h`) и C++ заголовков (`include/<pkg>.hpp`)
//! из метаданных `.aocmeta` (`AocMeta`).

use std::collections::{HashMap, HashSet};

use aoclang_core::meta::{AocMeta, PubEnumMeta, PubFnMeta, PubStructMeta, ReprAlignment};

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

/// Результат генерации C-заголовка вместе со списком предупреждений об исключённых элементах.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderedHeader {
    pub content: String,
    pub warnings: Vec<String>,
}

struct KnownCTypes<'a> {
    complete: &'a HashSet<String>,
    opaque: &'a HashSet<String>,
}

fn has_c_repr_attr(repr: Option<&str>) -> bool {
    repr.is_some_and(|r| {
        r.split(',')
            .map(str::trim)
            .any(|p| matches!(p, "C" | "transparent"))
    })
}

fn is_transparent_repr(repr: Option<&str>) -> bool {
    repr.is_some_and(|r| r.split(',').map(str::trim).any(|p| p == "transparent"))
}

fn has_c_enum_repr_attr(repr: Option<&str>) -> bool {
    repr.is_some_and(|r| {
        r.split(',').map(str::trim).any(|p| {
            matches!(
                p,
                "C" | "u8"
                    | "i8"
                    | "u16"
                    | "i16"
                    | "u32"
                    | "i32"
                    | "u64"
                    | "i64"
                    | "u128"
                    | "i128"
                    | "isize"
                    | "usize"
            )
        })
    })
}

fn is_c_or_cpp_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "alignas"
            | "alignof"
            | "and"
            | "and_eq"
            | "asm"
            | "auto"
            | "bitand"
            | "bitor"
            | "bool"
            | "break"
            | "case"
            | "catch"
            | "char"
            | "char8_t"
            | "char16_t"
            | "char32_t"
            | "class"
            | "compl"
            | "concept"
            | "const"
            | "consteval"
            | "constexpr"
            | "constinit"
            | "const_cast"
            | "continue"
            | "co_await"
            | "co_return"
            | "co_yield"
            | "decltype"
            | "default"
            | "delete"
            | "do"
            | "double"
            | "dynamic_cast"
            | "else"
            | "enum"
            | "explicit"
            | "export"
            | "extern"
            | "false"
            | "float"
            | "for"
            | "friend"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "mutable"
            | "namespace"
            | "new"
            | "noexcept"
            | "not"
            | "not_eq"
            | "nullptr"
            | "operator"
            | "or"
            | "or_eq"
            | "private"
            | "protected"
            | "public"
            | "register"
            | "reinterpret_cast"
            | "requires"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "static_assert"
            | "static_cast"
            | "struct"
            | "switch"
            | "template"
            | "this"
            | "thread_local"
            | "throw"
            | "true"
            | "try"
            | "typedef"
            | "typeid"
            | "typename"
            | "typeof"
            | "typeof_unqual"
            | "union"
            | "unsigned"
            | "using"
            | "virtual"
            | "void"
            | "volatile"
            | "wchar_t"
            | "while"
            | "xor"
            | "xor_eq"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Bool"
            | "_Complex"
            | "_Generic"
            | "_Imaginary"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
    )
}

fn sanitize_c_ident(raw: &str, used: &mut HashSet<String>) -> String {
    let mut base: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty() {
        base = "field".to_string();
    } else if base.as_bytes()[0].is_ascii_digit() {
        base.insert_str(0, "f_");
    }
    if is_c_or_cpp_keyword(&base) {
        base.push('_');
    }
    if used.insert(base.clone()) {
        return base;
    }
    let mut idx = 1usize;
    loop {
        let cand = format!("{base}_{idx}");
        if used.insert(cand.clone()) {
            return cand;
        }
        idx += 1;
    }
}

fn is_c_repr_struct(s: &PubStructMeta) -> bool {
    s.generics.is_empty() && has_c_repr_attr(s.repr.as_deref())
}

fn is_c_repr_enum(e: &PubEnumMeta) -> bool {
    e.generics.is_empty()
        && !e.variants.is_empty()
        && e.variants.iter().all(|v| v.kind == "unit")
        && has_c_enum_repr_attr(e.repr.as_deref())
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
    for part in repr.split(',').map(str::trim) {
        match part {
            "u8" => return Some(("u8", "uint8_t")),
            "i8" => return Some(("i8", "int8_t")),
            "u16" => return Some(("u16", "uint16_t")),
            "i16" => return Some(("i16", "int16_t")),
            "u32" => return Some(("u32", "uint32_t")),
            "i32" => return Some(("i32", "int32_t")),
            "u64" => return Some(("u64", "uint64_t")),
            "i64" => return Some(("i64", "int64_t")),
            "u128" => return Some(("u128", "unsigned __int128")),
            "i128" => return Some(("i128", "__int128")),
            "usize" => return Some(("usize", "uintptr_t")),
            "isize" => return Some(("isize", "intptr_t")),
            _ => {}
        }
    }
    None
}

fn map_nonnull_inner(t: &str, known_types: &KnownCTypes<'_>) -> Option<String> {
    let inner = t.strip_prefix("NonNull<")?.strip_suffix('>')?.trim();
    if inner == "()" || inner == "c_void" {
        Some("void*".to_string())
    } else {
        Some(format!("{}*", map_c_type(inner, known_types, true)?))
    }
}

fn map_c_type(ty: &str, known_types: &KnownCTypes<'_>, allow_incomplete: bool) -> Option<String> {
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
        "u128" => Some("unsigned __int128".to_string()),
        "i128" => Some("__int128".to_string()),
        "isize" => Some("intptr_t".to_string()),
        "usize" => Some("uintptr_t".to_string()),
        "f32" => Some("float".to_string()),
        "f64" => Some("double".to_string()),
        "char" => Some("uint32_t".to_string()),
        _ if t.starts_with("*const ") => {
            let inner = t.strip_prefix("*const ")?.trim();
            if inner == "()" || inner == "c_void" {
                Some("const void*".to_string())
            } else {
                let inner_c = map_c_type(inner, known_types, true)?;
                if inner_c.ends_with('*') {
                    Some(format!("{inner_c} const*"))
                } else {
                    Some(format!("const {inner_c}*"))
                }
            }
        }
        _ if t.starts_with("*mut ") => {
            let inner = t.strip_prefix("*mut ")?.trim();
            if inner == "()" || inner == "c_void" {
                Some("void*".to_string())
            } else {
                Some(format!("{}*", map_c_type(inner, known_types, true)?))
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
        _ if known_types.complete.contains(t) => Some(t.to_string()),
        _ if allow_incomplete && known_types.opaque.contains(t) => Some(t.to_string()),
        _ => None,
    }
}

fn map_fn_ptr_parts(t: &str, known_types: &KnownCTypes<'_>) -> Option<(String, String)> {
    let rest = t.strip_prefix("extern_c_fn(")?;
    let (params_raw, ret_raw) = rest.rsplit_once(") -> ")?;
    let ret_c = map_c_type(ret_raw, known_types, false)?;
    let params_list = split_top_level_comma(params_raw);
    let params_c = if params_list.is_empty() {
        "void".to_string()
    } else {
        let mut mapped = Vec::new();
        for p in params_list {
            let p_c = map_c_type(p, known_types, false)?;
            if p_c == "void" {
                return None;
            }
            mapped.push(p_c);
        }
        mapped.join(", ")
    };
    Some((ret_c, params_c))
}

/// Форматирует объявление поля/параметра C (`uint8_t data[16]`, `int32_t (*cb)(int32_t)` и т.д.).
fn map_c_decl(
    ty: &str,
    name: &str,
    known_types: &KnownCTypes<'_>,
    allow_array: bool,
) -> Option<String> {
    let t = ty.trim();
    let mut cur = t;
    let mut dims = Vec::new();
    while let Some(inner) = cur.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if !allow_array {
            return None;
        }
        let (elem, len_raw) = inner.rsplit_once(';')?;
        let n = len_raw.trim().parse::<usize>().ok().filter(|&n| n > 0)?;
        dims.push(n);
        cur = elem.trim();
    }
    if !dims.is_empty() {
        let dim_suffix: String = dims.iter().map(|n| format!("[{n}]")).collect();
        if let Some((ret_c, params_c)) = map_fn_ptr_parts(cur, known_types) {
            return Some(format!("{ret_c} (*{name}{dim_suffix})({params_c})"));
        }
        let elem_c = map_c_type(cur, known_types, false)?;
        if elem_c == "void" {
            return None;
        }
        return Some(format!("{elem_c} {name}{dim_suffix}"));
    }
    if let Some((ret_c, params_c)) = map_fn_ptr_parts(t, known_types) {
        return Some(format!("{ret_c} (*{name})({params_c})"));
    }
    let c_ty = map_c_type(t, known_types, false)?;
    if c_ty == "void" {
        return None;
    }
    Some(format!("{c_ty} {name}"))
}

fn c_export_fn_issue(f: &PubFnMeta, known_types: &KnownCTypes<'_>) -> Option<String> {
    if !f.generics.is_empty() {
        return Some(format!(
            "функция «{}» пропущена в C-заголовке: обобщённые функции не поддерживаются в C ABI",
            f.name
        ));
    }
    if map_c_type(&f.ret, known_types, false).is_none() {
        return Some(format!(
            "функция «{}» пропущена в C-заголовке: непредставимый в C тип возвращаемого значения «{}»",
            f.name, f.ret
        ));
    }
    for p in &f.params {
        if map_c_decl(&p.canonical_type, &p.name, known_types, false).is_none() {
            return Some(format!(
                "функция «{}» пропущена в C-заголовке: параметр «{}» имеет непредставимый в C тип «{}»",
                f.name, p.name, p.canonical_type
            ));
        }
    }
    None
}

fn is_zst_field_type(ty: &str) -> bool {
    let t = ty.trim();
    if t == "()"
        || ((t.starts_with("PhantomData<") || t.contains("::PhantomData<")) && t.ends_with('>'))
    {
        return true;
    }
    if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
        && let Some((elem, len)) = inner.rsplit_once(';')
    {
        return len.trim() == "0" || is_zst_field_type(elem);
    }
    false
}

fn transparent_inner_field(s: &PubStructMeta) -> Result<&str, &'static str> {
    if s.is_union {
        return Err("@repr(transparent) не поддерживается для union в C-заголовке");
    }
    let non_zst: Vec<&str> = s
        .fields
        .iter()
        .map(|f| f.canonical_type.trim())
        .filter(|ty| !is_zst_field_type(ty))
        .collect();
    match non_zst.as_slice() {
        [] => Err("@repr(transparent) структура не имеет ненулевого (non-ZST) поля"),
        [single] => {
            if single.starts_with('[') && single.ends_with(']') {
                Err("поле с массивом в @repr(transparent) не поддерживается в C ABI")
            } else {
                Ok(*single)
            }
        }
        _ => Err("@repr(transparent) структура содержит более одного non-ZST поля"),
    }
}

fn extract_dep_type_names(ty: &str) -> Vec<&str> {
    let mut t = ty.trim();
    while let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
        && let Some((elem, _)) = inner.rsplit_once(';')
    {
        t = elem.trim();
    }
    if let Some(rest) = t.strip_prefix("extern_c_fn(")
        && let Some((params_raw, ret_raw)) = rest.rsplit_once(") -> ")
    {
        let mut out = split_top_level_comma(params_raw);
        out.push(ret_raw.trim());
        return out;
    }
    vec![t]
}

fn order_typedefs<'a>(
    typedef_structs: &[(&'a PubStructMeta, &'a str)],
    by_name: &HashMap<&str, (&'a PubStructMeta, &'a str)>,
) -> Vec<(&'a PubStructMeta, &'a str)> {
    fn visit<'a>(
        item: (&'a PubStructMeta, &'a str),
        by_name: &HashMap<&str, (&'a PubStructMeta, &'a str)>,
        visiting: &mut HashSet<&'a str>,
        visited: &mut HashSet<&'a str>,
        out: &mut Vec<(&'a PubStructMeta, &'a str)>,
    ) {
        if visited.contains(item.0.name.as_str()) || !visiting.insert(&item.0.name) {
            return;
        }
        for dep_name in extract_dep_type_names(item.1) {
            if let Some(&dep) = by_name.get(dep_name) {
                visit(dep, by_name, visiting, visited, out);
            }
        }
        visiting.remove(item.0.name.as_str());
        if visited.insert(&item.0.name) {
            out.push(item);
        }
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    let mut out = Vec::with_capacity(typedef_structs.len());
    for &item in typedef_structs {
        visit(item, by_name, &mut visiting, &mut visited, &mut out);
    }
    out
}

/// A pointer can use a forward declaration, but an embedded aggregate (also in an array)
/// must be complete before its container is defined.
fn order_aggregate<'a>(
    aggregate: &'a PubStructMeta,
    by_name: &HashMap<&str, &'a PubStructMeta>,
    transparent_inner: &HashMap<&str, &str>,
    visited: &mut HashSet<&'a str>,
    ordered: &mut Vec<&'a PubStructMeta>,
) {
    if !visited.insert(&aggregate.name) {
        return;
    }
    for field in &aggregate.fields {
        let mut ty = field.canonical_type.as_str();
        let mut unwrap_guard = 0usize;
        loop {
            while let Some((element, _)) = ty.strip_prefix('[').and_then(|s| s.rsplit_once(';')) {
                ty = element.trim();
            }
            if let Some(inner) = transparent_inner.get(ty.trim())
                && unwrap_guard < 32
            {
                ty = inner;
                unwrap_guard += 1;
                continue;
            }
            break;
        }
        if let Some(dep) = by_name.get(ty.trim()) {
            order_aggregate(dep, by_name, transparent_inner, visited, ordered);
        }
    }
    ordered.push(aggregate);
}

/// Генерирует C99/C11 заголовок `include/<pkg>.h` из `AocMeta`.
pub fn render_c_header(
    pkg_name: &str,
    meta: &AocMeta,
    no_mangle_fns: Option<&HashSet<String>>,
) -> String {
    render_c_header_with_warnings(pkg_name, meta, no_mangle_fns).content
}

/// Генерирует C99/C11 заголовок `include/<pkg>.h` из `AocMeta` и собирает предупреждения
/// для всех C-экспортируемых типов и функций, которые не удалось представить полностью.
pub fn render_c_header_with_warnings(
    pkg_name: &str,
    meta: &AocMeta,
    no_mangle_fns: Option<&HashSet<String>>,
) -> RenderedHeader {
    let guard = header_guard(pkg_name, "H");
    let mut warnings: Vec<String> = Vec::new();
    let mut complete_types: HashSet<String> = HashSet::new();
    let mut opaque_types: HashSet<String> = HashSet::new();
    let mut demoted_reasons: HashMap<String, String> = HashMap::new();

    for e in &meta.enums {
        if is_c_repr_enum(e) {
            complete_types.insert(e.name.clone());
        } else if has_c_enum_repr_attr(e.repr.as_deref()) {
            let reason = if !e.generics.is_empty() {
                "обобщённое перечисление"
            } else if e.variants.is_empty() {
                "пустое перечисление"
            } else {
                "перечисление содержит варианты с полями"
            };
            warnings.push(format!(
                "перечисление «{}» пропущено в C-заголовке: {reason}",
                e.name
            ));
        }
    }

    let empty_set = HashSet::new();
    let empty_known = KnownCTypes {
        complete: &empty_set,
        opaque: &empty_set,
    };
    for s in &meta.structs {
        if !s.generics.is_empty() && has_c_repr_attr(s.repr.as_deref()) {
            let kind_ru = if s.is_union {
                "объединение"
            } else {
                "структура"
            };
            warnings.push(format!(
                "{kind_ru} «{}» пропущена в C-заголовке: обобщённые типы не поддерживаются в C ABI",
                s.name
            ));
            continue;
        }
        if !is_c_repr_struct(s) {
            continue;
        }
        if let Some(ref backing) = s.bitfield_backing {
            if map_c_type(backing, &empty_known, false).is_some_and(|c_ty| c_ty != "void") {
                complete_types.insert(s.name.clone());
            } else {
                opaque_types.insert(s.name.clone());
                let comment = format!("unsupported bitfield backing: {backing}");
                demoted_reasons.insert(s.name.clone(), comment);
                warnings.push(format!(
                    "bitfield «{}» экспортирован как непрозрачный тип (opaque): неподдерживаемый базовый тип «{backing}»",
                    s.name
                ));
            }
        } else if is_transparent_repr(s.repr.as_deref()) {
            match transparent_inner_field(s) {
                Ok(_) => {
                    complete_types.insert(s.name.clone());
                }
                Err(reason) => {
                    opaque_types.insert(s.name.clone());
                    demoted_reasons.insert(s.name.clone(), reason.to_string());
                    warnings.push(format!(
                        "структура «{}» экспортирована как непрозрачный тип (opaque): {reason}",
                        s.name
                    ));
                }
            }
        } else if s.fields.is_empty() {
            opaque_types.insert(s.name.clone());
        } else {
            complete_types.insert(s.name.clone());
        }
    }

    // Неподвижная точка: структура/объединение с непредставимым полем или полем по значению
    // из непрозрачного типа переводится в непрозрачный (opaque) тип; указатели на opaque допустимы.
    loop {
        let mut demoted_this_round: Vec<(String, bool, String, String)> = Vec::new();
        {
            let known = KnownCTypes {
                complete: &complete_types,
                opaque: &opaque_types,
            };
            for s in meta
                .structs
                .iter()
                .filter(|s| is_c_repr_struct(s) && s.bitfield_backing.is_none())
            {
                if !complete_types.contains(&s.name) {
                    continue;
                }
                if is_transparent_repr(s.repr.as_deref()) {
                    if let Ok(inner_ty) = transparent_inner_field(s)
                        && map_c_decl(inner_ty, &s.name, &known, false).is_none()
                    {
                        demoted_this_round.push((
                            s.name.clone(),
                            s.is_union,
                            "inner".to_string(),
                            inner_ty.to_string(),
                        ));
                    }
                    continue;
                }
                if let Some(bad) = s
                    .fields
                    .iter()
                    .find(|f| map_c_decl(&f.canonical_type, &f.name, &known, true).is_none())
                {
                    demoted_this_round.push((
                        s.name.clone(),
                        s.is_union,
                        bad.name.clone(),
                        bad.canonical_type.clone(),
                    ));
                }
            }
        }
        if demoted_this_round.is_empty() {
            break;
        }
        for (sname, is_union, fname, fty) in demoted_this_round {
            complete_types.remove(&sname);
            opaque_types.insert(sname.clone());
            demoted_reasons.insert(sname.clone(), format!("unsupported C field {fname}: {fty}"));
            let kind_ru = if is_union {
                "объединение"
            } else {
                "структура"
            };
            warnings.push(format!(
                "{kind_ru} «{sname}» экспортирована как непрозрачный тип (opaque): поле «{fname}» имеет непредставимый в C тип «{fty}»"
            ));
        }
    }

    let known = KnownCTypes {
        complete: &complete_types,
        opaque: &opaque_types,
    };

    let mut transparent_inner: HashMap<&str, &str> = HashMap::new();
    let mut typedef_entries: Vec<(&PubStructMeta, &str)> = Vec::new();
    for s in meta.structs.iter().filter(|s| is_c_repr_struct(s)) {
        if !complete_types.contains(&s.name) {
            continue;
        }
        if let Some(ref backing) = s.bitfield_backing {
            typedef_entries.push((s, backing.as_str()));
        } else if is_transparent_repr(s.repr.as_deref())
            && let Ok(inner_ty) = transparent_inner_field(s)
        {
            transparent_inner.insert(s.name.as_str(), inner_ty);
            typedef_entries.push((s, inner_ty));
        }
    }
    let typedef_by_name: HashMap<&str, (&PubStructMeta, &str)> = typedef_entries
        .iter()
        .map(|&(s, ty)| (s.name.as_str(), (s, ty)))
        .collect();
    let ordered_typedefs = order_typedefs(&typedef_entries, &typedef_by_name);

    let aggregates: Vec<&PubStructMeta> = meta
        .structs
        .iter()
        .filter(|s| {
            is_c_repr_struct(s)
                && s.bitfield_backing.is_none()
                && !is_transparent_repr(s.repr.as_deref())
                && !s.fields.is_empty()
                && complete_types.contains(&s.name)
        })
        .collect();
    let by_name = aggregates.iter().map(|s| (s.name.as_str(), *s)).collect();
    let mut ordered = Vec::new();
    let mut visited = HashSet::new();
    for s in aggregates {
        order_aggregate(s, &by_name, &transparent_inner, &mut visited, &mut ordered);
    }

    let mut out = String::new();
    out.push_str("/* AUTO-GENERATED BY aoclangc — DO NOT EDIT */\n");
    out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
    out.push_str("#include <stdbool.h>\n");
    out.push_str("#include <stddef.h>\n");
    out.push_str("#include <stdint.h>\n\n");
    out.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");

    let align_macro = header_guard(pkg_name, "ALIGN");
    let c_enums: Vec<&PubEnumMeta> = meta.enums.iter().filter(|e| is_c_repr_enum(e)).collect();
    let needs_align_macro = ordered.iter().any(|s| {
        ReprAlignment::from_repr(s.repr.as_deref())
            .aligned
            .is_some()
    }) || c_enums.iter().any(|e| {
        ReprAlignment::from_repr(e.repr.as_deref())
            .aligned
            .is_some()
    });
    if needs_align_macro {
        out.push_str(&format!("#if defined(_MSC_VER)\n#define {align_macro}(n) __declspec(align(n))\n#elif defined(__GNUC__) || defined(__clang__)\n#define {align_macro}(n) __attribute__((aligned(n)))\n#else\n#error \"Compiler support for explicit type alignment required\"\n#endif\n\n"));
    }
    for e in c_enums {
        if is_c_or_cpp_keyword(&e.name) {
            warnings.push(format!(
                "имя экспортируемого перечисления «{}» совпадает с ключевым словом C/C++",
                e.name
            ));
        }
        let align = ReprAlignment::from_repr(e.repr.as_deref()).aligned;
        let align_prefix = align
            .map(|n| format!("{align_macro}({n}) "))
            .unwrap_or_default();
        if let Some((repr_name, c_int_ty)) = e.repr.as_deref().and_then(fixed_width_c_int_type) {
            let repr_comment = e.repr.as_deref().unwrap_or(repr_name);
            out.push_str(&format!("/* @repr({repr_comment}) */\n"));
            out.push_str(&format!("typedef {align_prefix}{c_int_ty} {};\n", e.name));
            out.push_str("enum {\n");
            for (idx, v) in e.variants.iter().enumerate() {
                let comma = if idx + 1 < e.variants.len() { "," } else { "" };
                out.push_str(&format!("    {}_{} = {idx}{comma}\n", e.name, v.name));
            }
            out.push_str("};\n\n");
        } else {
            out.push_str(&format!("typedef enum {align_prefix}{} {{\n", e.name));
            for (idx, v) in e.variants.iter().enumerate() {
                let comma = if idx + 1 < e.variants.len() { "," } else { "" };
                out.push_str(&format!("    {}_{} = {idx}{comma}\n", e.name, v.name));
            }
            out.push_str(&format!("}} {};\n\n", e.name));
        }
    }

    for s in meta.structs.iter().filter(|s| is_c_repr_struct(s)) {
        if is_c_or_cpp_keyword(&s.name) {
            warnings.push(format!(
                "имя экспортируемого типа «{}» совпадает с ключевым словом C/C++",
                s.name
            ));
        }
        if s.bitfield_backing.is_some() || is_transparent_repr(s.repr.as_deref()) {
            if let Some(reason) = demoted_reasons.get(&s.name) {
                out.push_str(&format!(
                    "typedef struct {} {}; /* opaque: {reason} */\n",
                    s.name, s.name
                ));
            }
            continue;
        }
        let kind = if s.is_union { "union" } else { "struct" };
        if let Some(reason) = demoted_reasons.get(&s.name) {
            out.push_str(&format!(
                "typedef {kind} {} {}; /* opaque: {reason} */\n",
                s.name, s.name
            ));
        } else {
            out.push_str(&format!("typedef {kind} {} {};\n", s.name, s.name));
        }
    }
    for (s, inner_ty) in &ordered_typedefs {
        if s.bitfield_backing.is_some() {
            if let Some(c_ty) = map_c_type(inner_ty, &known, false)
                && c_ty != "void"
            {
                out.push_str(&format!("typedef {c_ty} {};\n", s.name));
            }
        } else if let Some(decl) = map_c_decl(inner_ty, &s.name, &known, false) {
            out.push_str(&format!("typedef {decl};\n"));
        }
    }
    if !complete_types.is_empty() || !opaque_types.is_empty() {
        out.push('\n');
    }

    for s in ordered {
        let kind = if s.is_union { "union" } else { "struct" };
        let layout = ReprAlignment::from_repr(s.repr.as_deref());
        if let Some(n) = layout.packed {
            out.push_str(&format!("#pragma pack(push, {n})\n"));
        }
        let align = layout
            .aligned
            .map(|n| format!("{align_macro}({n}) "))
            .unwrap_or_default();
        out.push_str(&format!("{kind} {align}{} {{\n", s.name));
        let mut used_fields = HashSet::new();
        for f in &s.fields {
            let fname = sanitize_c_ident(&f.name, &mut used_fields);
            if let Some(decl) = map_c_decl(&f.canonical_type, &fname, &known, true) {
                out.push_str(&format!("    {decl};\n"));
            }
        }
        out.push_str("};\n");
        if layout.packed.is_some() {
            out.push_str("#pragma pack(pop)\n");
        }
        out.push('\n');
    }

    if needs_align_macro {
        out.push_str(&format!("#undef {align_macro}\n\n"));
    }

    for f in &meta.fns {
        if f.is_method_of.is_some() {
            continue;
        }
        if let Some(set) = no_mangle_fns
            && !set.contains(&f.name)
        {
            continue;
        }
        if let Some(issue) = c_export_fn_issue(f, &known) {
            warnings.push(issue);
            continue;
        }
        if is_c_or_cpp_keyword(&f.name) {
            warnings.push(format!(
                "имя экспортируемой функции «{}» совпадает с ключевым словом C/C++",
                f.name
            ));
        }
        let ret_c = map_c_type(&f.ret, &known, false).unwrap_or_else(|| "void".to_string());
        let params_c = if f.params.is_empty() {
            "void".to_string()
        } else {
            let mut used_params = HashSet::new();
            f.params
                .iter()
                .filter_map(|p| {
                    let pname = sanitize_c_ident(&p.name, &mut used_params);
                    map_c_decl(&p.canonical_type, &pname, &known, false)
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        out.push_str(&format!("{ret_c} {}({params_c});\n", f.name));
    }

    out.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n");
    out.push_str(&format!("#endif /* {guard} */\n"));
    RenderedHeader {
        content: out,
        warnings,
    }
}

/// Генерирует C++ заголовок `include/<pkg>.hpp` поверх `include/<pkg>.h`.
pub fn render_cpp_header(pkg_name: &str, meta: &AocMeta) -> String {
    let guard = header_guard(pkg_name, "HPP");
    let ns = crate::sanitize_c_rust_ident(pkg_name, "aoc_module");
    let safe_header: String = pkg_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r' | '\0' | '<' | '>' | '/' | ':'))
        .collect();
    let safe_header = if safe_header.is_empty() {
        "aoc_module".to_string()
    } else {
        safe_header
    };
    let mut out = String::new();
    out.push_str("// AUTO-GENERATED BY aoclangc — DO NOT EDIT\n");
    out.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
    out.push_str("#include <cstdbool>\n");
    out.push_str("#include <cstddef>\n");
    out.push_str("#include <cstdint>\n");
    out.push_str(&format!("#include \"{safe_header}.h\"\n\n"));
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
                is_union: false,
                bitfield_backing: None,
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

    #[test]
    fn renders_bitfield_as_backing_typedef_and_union_as_c_union() {
        let meta = AocMeta {
            schema_version: 2,
            module_name: "hw".to_string(),
            profile: "no_std".to_string(),
            effects: ModuleEffects::default(),
            consts: Vec::new(),
            fns: Vec::new(),
            structs: vec![
                PubStructMeta {
                    name: "UartStatus".to_string(),
                    generics: Vec::new(),
                    fields: vec![
                        PubFieldMeta {
                            name: "rx_ready".to_string(),
                            is_pub: true,
                            canonical_type: "bool".to_string(),
                        },
                        PubFieldMeta {
                            name: "err_code".to_string(),
                            is_pub: true,
                            canonical_type: "u8".to_string(),
                        },
                    ],
                    repr: Some("C".to_string()),
                    derives: Vec::new(),
                    size: Some(4),
                    align: Some(4),
                    is_union: false,
                    bitfield_backing: Some("u32".to_string()),
                },
                PubStructMeta {
                    name: "RawWord".to_string(),
                    generics: Vec::new(),
                    fields: vec![
                        PubFieldMeta {
                            name: "u".to_string(),
                            is_pub: true,
                            canonical_type: "u32".to_string(),
                        },
                        PubFieldMeta {
                            name: "i".to_string(),
                            is_pub: true,
                            canonical_type: "i32".to_string(),
                        },
                    ],
                    repr: Some("C".to_string()),
                    derives: Vec::new(),
                    size: Some(4),
                    align: Some(4),
                    is_union: true,
                    bitfield_backing: None,
                },
            ],
            enums: Vec::new(),
            type_aliases: Vec::new(),
            layouts: Vec::new(),
        };

        let h = render_c_header("hw", &meta, None);
        assert!(h.contains("typedef uint32_t UartStatus;"), "{h}");
        assert!(!h.contains("typedef struct UartStatus"), "{h}");
        assert!(h.contains("typedef union RawWord RawWord;"), "{h}");
        assert!(h.contains("union RawWord {"), "{h}");
    }

    #[test]
    fn demotes_unsupported_and_transitive_structs_to_opaque_with_warnings_and_no_error_directives()
    {
        let meta = AocMeta {
            schema_version: 2,
            module_name: "mixed_abi".to_string(),
            profile: "core".to_string(),
            effects: ModuleEffects::default(),
            consts: Vec::new(),
            fns: vec![
                PubFnMeta {
                    name: "use_opaque_ptr".to_string(),
                    generics: Vec::new(),
                    params: vec![PubParamMeta {
                        name: "p".to_string(),
                        canonical_type: "*const HasOpt".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    }],
                    ret: "i32".to_string(),
                    is_method_of: None,
                },
                PubFnMeta {
                    name: "take_opaque_by_val".to_string(),
                    generics: Vec::new(),
                    params: vec![PubParamMeta {
                        name: "v".to_string(),
                        canonical_type: "HasOpt".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    }],
                    ret: "i32".to_string(),
                    is_method_of: None,
                },
                PubFnMeta {
                    name: "internal_rust_helper".to_string(),
                    generics: Vec::new(),
                    params: vec![PubParamMeta {
                        name: "x".to_string(),
                        canonical_type: "i32?".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    }],
                    ret: "i32?".to_string(),
                    is_method_of: None,
                },
            ],
            structs: vec![
                PubStructMeta {
                    name: "HasOpt".to_string(),
                    generics: Vec::new(),
                    fields: vec![PubFieldMeta {
                        name: "maybe".to_string(),
                        is_pub: true,
                        canonical_type: "i32?".to_string(),
                    }],
                    repr: Some("C, align(16)".to_string()),
                    derives: Vec::new(),
                    size: None,
                    align: None,
                    is_union: false,
                    bitfield_backing: None,
                },
                PubStructMeta {
                    name: "EmbedsOpaque".to_string(),
                    generics: Vec::new(),
                    fields: vec![PubFieldMeta {
                        name: "inner".to_string(),
                        is_pub: true,
                        canonical_type: "HasOpt".to_string(),
                    }],
                    repr: Some("C".to_string()),
                    derives: Vec::new(),
                    size: None,
                    align: None,
                    is_union: false,
                    bitfield_backing: None,
                },
                PubStructMeta {
                    name: "HoldsPtr".to_string(),
                    generics: Vec::new(),
                    fields: vec![PubFieldMeta {
                        name: "ptr".to_string(),
                        is_pub: true,
                        canonical_type: "*mut HasOpt".to_string(),
                    }],
                    repr: Some("C".to_string()),
                    derives: Vec::new(),
                    size: None,
                    align: None,
                    is_union: false,
                    bitfield_backing: None,
                },
            ],
            enums: vec![PubEnumMeta {
                name: "Tagged".to_string(),
                generics: Vec::new(),
                variants: vec![PubVariantMeta {
                    name: "Val".to_string(),
                    kind: "tuple".to_string(),
                    payload_types: vec!["i32".to_string()],
                    field_names: Vec::new(),
                }],
                repr: Some("C".to_string()),
                derives: Vec::new(),
            }],
            type_aliases: Vec::new(),
            layouts: Vec::new(),
        };

        let exports = HashSet::from([
            "use_opaque_ptr".to_string(),
            "take_opaque_by_val".to_string(),
        ]);
        let rendered = render_c_header_with_warnings("mixed_abi", &meta, Some(&exports));
        let h = &rendered.content;
        assert!(!h.contains("#error"), "header must stay compilable:\n{h}");
        assert!(
            !h.contains("AOCLANG_MIXED_ABI_ALIGN"),
            "unused ALIGN macro must not be emitted:\n{h}"
        );
        assert!(
            h.contains("typedef struct HasOpt HasOpt; /* opaque:"),
            "{h}"
        );
        assert!(
            h.contains("typedef struct EmbedsOpaque EmbedsOpaque; /* opaque:"),
            "{h}"
        );
        assert!(!h.contains("struct HasOpt {"), "{h}");
        assert!(!h.contains("struct EmbedsOpaque {"), "{h}");
        assert!(h.contains("struct HoldsPtr {\n    HasOpt* ptr;\n};"), "{h}");
        assert!(
            h.contains("int32_t use_opaque_ptr(const HasOpt* p);"),
            "{h}"
        );
        assert!(!h.contains("take_opaque_by_val"), "{h}");
        assert!(!h.contains("internal_rust_helper"), "{h}");

        assert!(
            rendered.warnings.iter().any(|w| w.contains("HasOpt")),
            "{:?}",
            rendered.warnings
        );
        assert!(
            rendered.warnings.iter().any(|w| w.contains("EmbedsOpaque")),
            "{:?}",
            rendered.warnings
        );
        assert!(
            rendered.warnings.iter().any(|w| w.contains("Tagged")),
            "{:?}",
            rendered.warnings
        );
        assert!(
            rendered
                .warnings
                .iter()
                .any(|w| w.contains("take_opaque_by_val")),
            "{:?}",
            rendered.warnings
        );
        assert!(
            !rendered
                .warnings
                .iter()
                .any(|w| w.contains("internal_rust_helper")),
            "non-exported helper must not warn: {:?}",
            rendered.warnings
        );
    }
}
