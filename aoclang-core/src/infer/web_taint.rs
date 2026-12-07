//! Анализ утечек серверного кода на фронтенд (`4D: Full-Stack Web`):
//! - вычисление эффекта `server_only` для `.aocmeta`;
//! - транзитивный taint-проход `E_CROSS_BOUNDARY_LEAK`, запрещающий попадание
//!   `@server_only`-символов, `server_only` `.aocmeta`, `sqlx`, `std::fs`, `std::env`,
//!   `DATABASE_URL`/секретов и вызывающих их функций в код для `wasm32` / `feature = "frontend"`.

use std::collections::{HashMap, HashSet};

use crate::CompileOptions;
use crate::ast::{
    Attr, Cond, Expr, ExprKind, ImportDecl, ImportRoot, ImportSpec, Program, Stmt, StmtKind,
    TopItem, TypeExpr,
};
use crate::diag::CompileError;
use crate::infer::{ROOT_MODULE_ID, ResolvedRef, Scope};
use crate::module_graph::LoadedModule;

const SERVER_ONLY_CRATE_PREFIXES: &[&str] = &[
    "sqlx",
    "axum",
    "tower_http",
    "sea_orm",
    "diesel",
    "postgres",
    "rusqlite",
];

const SERVER_ONLY_STD_PREFIXES: &[&str] = &[
    "std::fs",
    "std::env",
    "std::net",
    "std::process",
    "std::os",
    "tokio::net",
    "tokio::fs",
    "tokio::process",
    "tokio::signal",
];

const SECRET_MARKERS: &[&str] = &[
    "DATABASE_URL",
    "POSTGRES_URL",
    "DB_PASSWORD",
    "JWT_SECRET",
    "APP_SECRET",
    "API_SECRET",
    "SECRET_KEY",
    "PRIVATE_KEY",
    "SERVER_SECRET",
];

pub fn is_frontend_target(opts: &CompileOptions) -> bool {
    opts.target.arch == "wasm32" || opts.target.features.iter().any(|f| f == "frontend")
}

pub fn is_server_only_rust_path(full: &str) -> bool {
    let norm = full.trim().replace('-', "_");
    for prefix in SERVER_ONLY_CRATE_PREFIXES
        .iter()
        .chain(SERVER_ONLY_STD_PREFIXES.iter())
    {
        if norm == *prefix || norm.starts_with(&format!("{prefix}::")) {
            return true;
        }
    }
    false
}

pub fn secret_marker_in_text(text: &str) -> Option<&'static str> {
    let upper = text.to_ascii_uppercase();
    SECRET_MARKERS
        .iter()
        .copied()
        .find(|marker| upper.contains(marker))
}

fn is_secret_ident(name: &str) -> Option<&'static str> {
    let upper = name.to_ascii_uppercase();
    SECRET_MARKERS
        .iter()
        .copied()
        .find(|marker| upper == *marker || upper.ends_with(&format!("_{marker}")))
}

fn has_server_only_attr(attrs: &[Attr]) -> bool {
    attrs.iter().any(|a| a.name == "server_only")
}

fn type_expr_is_server_only(te: &TypeExpr) -> Option<String> {
    match te {
        TypeExpr::Named { path, args } => {
            let joined = path.join("::");
            if is_server_only_rust_path(&joined) {
                return Some(joined);
            }
            for a in args {
                if let Some(reason) = type_expr_is_server_only(a) {
                    return Some(reason);
                }
            }
            None
        }
        TypeExpr::Opt(inner)
        | TypeExpr::Slice { elem: inner, .. }
        | TypeExpr::Array { elem: inner, .. }
        | TypeExpr::Ptr { inner, .. } => type_expr_is_server_only(inner),
        TypeExpr::Tuple(items) => items.iter().find_map(type_expr_is_server_only),
        TypeExpr::FnPtr { params, ret, .. } => params
            .iter()
            .find_map(type_expr_is_server_only)
            .or_else(|| ret.as_deref().and_then(type_expr_is_server_only)),
        TypeExpr::StrSlice | TypeExpr::Unit => None,
    }
}

#[derive(Default)]
struct TaintState {
    /// Заражённые функции: `(Scope::Module(mid), fn_name) -> причина`.
    tainted_fns: HashMap<(Scope, String), String>,
    /// Заражённые константы: `(module_id, const_name) -> причина`.
    tainted_consts: HashMap<(usize, String), String>,
    /// Заражённые структуры/перечисления: `(module_id, type_name) -> причина`.
    tainted_types: HashMap<(usize, String), String>,
    /// Имена импортированных rust-пространств внутри модуля `module_id`: `local_bind -> full_rust_path`.
    rust_aliases: HashMap<(usize, String), String>,
    /// Внешние символы из `.aocmeta` с `effects.server_only == true`: `symbol_or_mod -> module_name`.
    extern_server_symbols: HashMap<String, String>,
    /// Локальные импорты, указывающие на `server_only` `.aocmeta` (по имени файла/модуля).
    server_only_local_mods: HashSet<usize>,
}

impl TaintState {
    fn from_options(opts: &CompileOptions) -> Self {
        let mut st = Self::default();
        for meta in &opts.extern_metas {
            if !meta.effects.server_only {
                continue;
            }
            st.extern_server_symbols
                .insert(meta.module_name.clone(), meta.module_name.clone());
            for f in &meta.fns {
                st.extern_server_symbols
                    .insert(f.path_key(&meta.module_name), meta.module_name.clone());
                st.extern_server_symbols
                    .insert(f.name.clone(), meta.module_name.clone());
            }
            for c in &meta.consts {
                st.extern_server_symbols.insert(
                    format!("{}::{}", meta.module_name, c.name),
                    meta.module_name.clone(),
                );
                st.extern_server_symbols
                    .insert(c.name.clone(), meta.module_name.clone());
            }
            for s in &meta.structs {
                st.extern_server_symbols.insert(
                    format!("{}::{}", meta.module_name, s.name),
                    meta.module_name.clone(),
                );
                st.extern_server_symbols
                    .insert(s.name.clone(), meta.module_name.clone());
            }
            for e in &meta.enums {
                st.extern_server_symbols.insert(
                    format!("{}::{}", meta.module_name, e.name),
                    meta.module_name.clone(),
                );
                st.extern_server_symbols
                    .insert(e.name.clone(), meta.module_name.clone());
            }
        }
        st
    }
}

trait FnMetaPathExt {
    fn path_key(&self, mod_name: &str) -> String;
}

impl FnMetaPathExt for crate::meta::PubFnMeta {
    fn path_key(&self, mod_name: &str) -> String {
        format!("{mod_name}::{}", self.name)
    }
}

fn import_full_rust_path(decl: &ImportDecl) -> Option<String> {
    match &decl.root {
        ImportRoot::Package(pkg) if pkg == "rust" => Some(decl.sub_path.join("::")),
        _ => None,
    }
}

fn register_module_imports(
    module_id: usize,
    program: &Program,
    local_import_map: &HashMap<usize, usize>,
    state: &mut TaintState,
    opts: &CompileOptions,
    errors: &mut Vec<CompileError>,
    emit_errors: bool,
) {
    for (idx, decl) in program.imports.iter().enumerate() {
        match &decl.root {
            ImportRoot::Package(pkg) if pkg == "rust" => {
                let base = decl.sub_path.join("::");
                let mut check_paths = Vec::new();
                match &decl.spec {
                    ImportSpec::Module { alias } => {
                        let bind = alias
                            .clone()
                            .or_else(|| decl.sub_path.last().cloned())
                            .unwrap_or_else(|| "rust".to_string());
                        state.rust_aliases.insert((module_id, bind), base.clone());
                        check_paths.push(base.clone());
                    }
                    ImportSpec::Glob => {
                        if let Some(root) = decl.sub_path.first() {
                            state
                                .rust_aliases
                                .insert((module_id, root.clone()), base.clone());
                        }
                        check_paths.push(base.clone());
                    }
                    ImportSpec::Items(items) => {
                        for it in items {
                            let tail = it.path.join("::");
                            let full = if base.is_empty() {
                                tail
                            } else {
                                format!("{base}::{tail}")
                            };
                            if let Some(orig) = it.path.last() {
                                let bind = it.alias.as_deref().unwrap_or(orig).to_string();
                                state.rust_aliases.insert((module_id, bind), full.clone());
                            }
                            check_paths.push(full);
                        }
                    }
                }
                for p in check_paths {
                    if is_server_only_rust_path(&p) && emit_errors {
                        errors.push(CompileError::with_col(
                            decl.line,
                            decl.col,
                            format!(
                                "E_CROSS_BOUNDARY_LEAK: серверный импорт «rust::{p}» недопустим в клиентском/wasm32-таргете"
                            ),
                        ));
                    }
                }
            }
            ImportRoot::Package(pkg) if pkg == "c" || pkg == "cpp" => {
                if emit_errors {
                    let sub = decl.sub_path.join("::");
                    errors.push(CompileError::with_col(
                        decl.line,
                        decl.col,
                        format!(
                            "E_CROSS_BOUNDARY_LEAK: нативный FFI-импорт «{pkg}::{sub}» недопустим в клиентском/wasm32-таргете"
                        ),
                    ));
                }
            }
            ImportRoot::Local(rel) => {
                let stem = rel
                    .trim_end_matches('/')
                    .trim_end_matches(".aoc")
                    .rsplit('/')
                    .next()
                    .unwrap_or(rel);
                let is_server_meta = opts
                    .extern_metas
                    .iter()
                    .any(|m| m.effects.server_only && m.module_name == stem);
                if is_server_meta {
                    if let Some(&target_id) = local_import_map.get(&idx) {
                        state.server_only_local_mods.insert(target_id);
                    }
                    if emit_errors {
                        errors.push(CompileError::with_col(
                            decl.line,
                            decl.col,
                            format!(
                                "E_CROSS_BOUNDARY_LEAK: импорт серверного модуля «{rel}» (server_only в .aocmeta) недопустим в клиентском/wasm32-таргете"
                            ),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn seed_direct_taints(
    module_id: usize,
    program: &Program,
    state: &mut TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    emit_errors: bool,
    errors: &mut Vec<CompileError>,
) {
    let mod_has_server_import = program.imports.iter().any(|d| {
        import_full_rust_path(d).is_some_and(|p| is_server_only_rust_path(&p))
            || matches!(&d.root, ImportRoot::Package(p) if p == "c" || p == "cpp")
    });

    for item in &program.items {
        match item {
            TopItem::Struct(s) => {
                let mut reason = if has_server_only_attr(&s.attrs) {
                    Some(format!("структура «{}» помечена @server_only", s.name))
                } else {
                    None
                };
                if reason.is_none() {
                    for f in &s.fields {
                        if let Some(m) = is_secret_ident(&f.name) {
                            reason = Some(format!("поле секрета «{}» ({m})", f.name));
                            break;
                        }
                        if let Some(r) = type_expr_is_server_only(&f.ty) {
                            reason = Some(format!("серверный тип «{r}» в поле «{}»", f.name));
                            break;
                        }
                    }
                }
                if let Some(r) = reason {
                    state
                        .tainted_types
                        .insert((module_id, s.name.clone()), r.clone());
                    if emit_errors {
                        errors.push(CompileError::new(
                            s.line,
                            format!(
                                "E_CROSS_BOUNDARY_LEAK: {r} не может присутствовать в клиентском/wasm32-коде"
                            ),
                        ));
                    }
                }
            }
            TopItem::Enum(e) => {
                if has_server_only_attr(&e.attrs) {
                    let r = format!("перечисление «{}» помечено @server_only", e.name);
                    state
                        .tainted_types
                        .insert((module_id, e.name.clone()), r.clone());
                    if emit_errors {
                        errors.push(CompileError::new(
                            e.line,
                            format!(
                                "E_CROSS_BOUNDARY_LEAK: {r} не может присутствовать в клиентском/wasm32-коде"
                            ),
                        ));
                    }
                }
            }
            TopItem::Const(c) => {
                let mut reason = is_secret_ident(&c.name)
                    .map(|m| format!("константа секрета «{}» ({m})", c.name));
                if reason.is_none() {
                    reason = expr_direct_taint_reason(&c.value, module_id, state, resolved_refs);
                }
                if let Some(r) = reason {
                    state
                        .tainted_consts
                        .insert((module_id, c.name.clone()), r.clone());
                    if emit_errors {
                        errors.push(CompileError::new(
                            c.line,
                            format!(
                                "E_CROSS_BOUNDARY_LEAK: {r} в константе «{}» недопустима в клиентском/wasm32-коде",
                                c.name
                            ),
                        ));
                    }
                }
            }
            TopItem::Fn { stmt, .. } => {
                if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                    let key = (Scope::Module(module_id), name.clone());
                    let is_annotated = program
                        .fn_sigs
                        .get(&stmt.id)
                        .is_some_and(|sig| has_server_only_attr(&sig.attrs));
                    let mut reason = if is_annotated {
                        Some(format!("функция «{name}» помечена @server_only"))
                    } else {
                        stmts_direct_taint_reason(body, module_id, state, resolved_refs)
                    };
                    if reason.is_none() && mod_has_server_import && is_annotated {
                        reason = Some(format!("функция «{name}» в серверном модуле"));
                    }
                    if let Some(r) = reason {
                        state.tainted_fns.insert(key, r.clone());
                        if emit_errors && is_annotated {
                            errors.push(CompileError::new(
                                stmt.line,
                                format!(
                                    "E_CROSS_BOUNDARY_LEAK: функция «{name}» с @server_only недопустима в клиентском/wasm32-коде"
                                ),
                            ));
                        }
                    }
                }
            }
            TopItem::Impl(imp) => {
                for (_, m_stmt) in &imp.methods {
                    if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                        let m_name = format!("{}::{name}", imp.target);
                        let key = (Scope::Module(module_id), m_name);
                        let is_annotated = program
                            .fn_sigs
                            .get(&m_stmt.id)
                            .is_some_and(|sig| has_server_only_attr(&sig.attrs));
                        let reason = if is_annotated {
                            Some(format!(
                                "метод «{}::{name}» помечен @server_only",
                                imp.target
                            ))
                        } else {
                            stmts_direct_taint_reason(body, module_id, state, resolved_refs)
                        };
                        if let Some(r) = reason {
                            state.tainted_fns.insert(key, r);
                        }
                    }
                }
            }
            TopItem::Test(t) => {
                if let Some(r) = stmts_direct_taint_reason(&t.body, module_id, state, resolved_refs)
                    && emit_errors
                {
                    errors.push(CompileError::new(
                        t.line,
                        format!(
                            "E_CROSS_BOUNDARY_LEAK: {r} в тесте «{}» недопустима в клиентском/wasm32-коде",
                            t.desc
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
}

fn expr_direct_taint_reason(
    expr: &Expr,
    module_id: usize,
    state: &TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
) -> Option<String> {
    if let Some(ResolvedRef::ExternalPath(full)) = resolved_refs.get(&expr.id) {
        if is_server_only_rust_path(full) {
            return Some(format!("серверный API «{full}»"));
        }
        if let Some(src_mod) = state.extern_server_symbols.get(full) {
            return Some(format!("серверный символ «{full}» из {src_mod}.aocmeta"));
        }
    }
    if let Some(ResolvedRef::CFfiFn(name)) = resolved_refs.get(&expr.id) {
        return Some(format!("C FFI вызов «{name}»"));
    }
    if let Some(ResolvedRef::CppFfiFn(name)) = resolved_refs.get(&expr.id) {
        return Some(format!("C++ FFI вызов «{name}»"));
    }
    match &expr.kind {
        ExprKind::Str(s) => {
            if let Some(marker) = secret_marker_in_text(s) {
                return Some(format!("секретный маркер «{marker}»"));
            }
        }
        ExprKind::Name(n) => {
            if let Some(marker) = is_secret_ident(n) {
                return Some(format!("секрет «{n}» ({marker})"));
            }
            if let Some(full) = state.rust_aliases.get(&(module_id, n.clone()))
                && is_server_only_rust_path(full)
            {
                return Some(format!("серверный импорт «{full}»"));
            }
            if let Some(src_mod) = state.extern_server_symbols.get(n) {
                return Some(format!("серверный символ «{n}» из {src_mod}.aocmeta"));
            }
        }
        ExprKind::Path(segs) => {
            let joined = segs.join("::");
            if is_server_only_rust_path(&joined) {
                return Some(format!("серверный API «{joined}»"));
            }
            if let Some(first) = segs.first()
                && let Some(base) = state.rust_aliases.get(&(module_id, first.clone()))
            {
                let full = if segs.len() > 1 {
                    format!("{base}::{}", segs[1..].join("::"))
                } else {
                    base.clone()
                };
                if is_server_only_rust_path(&full) {
                    return Some(format!("серверный API «{full}»"));
                }
            }
            if let Some(src_mod) = state.extern_server_symbols.get(&joined) {
                return Some(format!("серверный символ «{joined}» из {src_mod}.aocmeta"));
            }
        }
        ExprKind::StructLit { path, .. } => {
            let joined = path.join("::");
            if is_server_only_rust_path(&joined) {
                return Some(format!("серверная структура «{joined}»"));
            }
        }
        _ => {}
    }
    let mut found = None;
    expr.kind.for_each_child(&mut |child| {
        if found.is_none() {
            found = expr_direct_taint_reason(child, module_id, state, resolved_refs);
        }
    });
    found
}

fn stmts_direct_taint_reason(
    stmts: &[Stmt],
    module_id: usize,
    state: &TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
) -> Option<String> {
    for s in stmts {
        if let StmtKind::Assign { targets, .. } = &s.kind {
            for t in targets {
                if let ExprKind::Name(n) = &t.kind
                    && let Some(marker) = is_secret_ident(n)
                {
                    return Some(format!("переменная секрета «{n}» ({marker})"));
                }
            }
        } else if let StmtKind::TypedAssign { name, .. } = &s.kind
            && let Some(marker) = is_secret_ident(name)
        {
            return Some(format!("переменная секрета «{name}» ({marker})"));
        }
        let mut found = None;
        s.for_each_expr(&mut |e| {
            if found.is_none() {
                found = expr_direct_taint_reason(e, module_id, state, resolved_refs);
            }
        });
        if found.is_some() {
            return found;
        }
        match &s.kind {
            StmtKind::If { arms, otherwise } => {
                for (_, body) in arms {
                    if let Some(r) =
                        stmts_direct_taint_reason(body, module_id, state, resolved_refs)
                    {
                        return Some(r);
                    }
                }
                if let Some(body) = otherwise
                    && let Some(r) =
                        stmts_direct_taint_reason(body, module_id, state, resolved_refs)
                {
                    return Some(r);
                }
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    if let Some(r) =
                        stmts_direct_taint_reason(&arm.body, module_id, state, resolved_refs)
                    {
                        return Some(r);
                    }
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::For { body, .. }
            | StmtKind::FnDef { body, .. }
            | StmtKind::Unsafe { body } => {
                if let Some(r) = stmts_direct_taint_reason(body, module_id, state, resolved_refs) {
                    return Some(r);
                }
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                if let Some(r) = stmts_direct_taint_reason(body, module_id, state, resolved_refs) {
                    return Some(r);
                }
                if let Some(body) = otherwise
                    && let Some(r) =
                        stmts_direct_taint_reason(body, module_id, state, resolved_refs)
                {
                    return Some(r);
                }
            }
            _ => {}
        }
    }
    None
}

fn expr_transitive_taint_reason(
    expr: &Expr,
    module_id: usize,
    state: &TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> Option<(u32, Option<u32>, String)> {
    if let Some((target_scope, target_fn)) = resolved_call_targets.get(&expr.id)
        && let Some(reason) = state
            .tainted_fns
            .get(&(target_scope.clone(), target_fn.clone()))
    {
        return Some((
            expr.line,
            (expr.col > 0).then_some(expr.col),
            format!("вызов серверной функции «{target_fn}» ({reason})"),
        ));
    }
    if let Some(rref) = resolved_refs.get(&expr.id) {
        match rref {
            ResolvedRef::ModFn {
                module_id: tid,
                name,
            } => {
                if state.server_only_local_mods.contains(tid) {
                    return Some((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        format!("обращение к функции «{name}» из server_only модуля"),
                    ));
                }
                if let Some(reason) = state.tainted_fns.get(&(Scope::Module(*tid), name.clone())) {
                    return Some((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        format!("вызов серверной функции «{name}» ({reason})"),
                    ));
                }
            }
            ResolvedRef::ModConst {
                module_id: tid,
                name,
            } => {
                if let Some(reason) = state.tainted_consts.get(&(*tid, name.clone())) {
                    return Some((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        format!("использование серверной константы «{name}» ({reason})"),
                    ));
                }
            }
            ResolvedRef::ExternalPath(full) => {
                if is_server_only_rust_path(full) {
                    return Some((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        format!("обращение к серверному API «{full}»"),
                    ));
                }
                if let Some(src_mod) = state.extern_server_symbols.get(full) {
                    return Some((
                        expr.line,
                        (expr.col > 0).then_some(expr.col),
                        format!("использование серверного символа «{full}» из {src_mod}.aocmeta"),
                    ));
                }
            }
            ResolvedRef::CFfiFn(name) | ResolvedRef::CppFfiFn(name) => {
                return Some((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    format!("нативный FFI-вызов «{name}»"),
                ));
            }
            _ => {}
        }
    }

    match &expr.kind {
        ExprKind::Call { func, args } => {
            if let Some(hit) = expr_transitive_taint_reason(
                func,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            ) {
                return Some(hit);
            }
            if let ExprKind::Name(fn_name) = &func.kind
                && let Some(reason) = state
                    .tainted_fns
                    .get(&(Scope::Module(module_id), fn_name.clone()))
            {
                return Some((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    format!("вызов серверной функции «{fn_name}» ({reason})"),
                ));
            }
            for a in args {
                if let Some(hit) = expr_transitive_taint_reason(
                    &a.value,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                ) {
                    return Some(hit);
                }
            }
            return None;
        }
        ExprKind::Name(name) => {
            if let Some(reason) = state.tainted_consts.get(&(module_id, name.clone())) {
                return Some((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    format!("использование серверной константы «{name}» ({reason})"),
                ));
            }
            if let Some(reason) = state
                .tainted_fns
                .get(&(Scope::Module(module_id), name.clone()))
            {
                return Some((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    format!("ссылка на серверную функцию «{name}» ({reason})"),
                ));
            }
        }
        ExprKind::StructLit { path, fields } => {
            if let Some(last) = path.last()
                && let Some(reason) = state.tainted_types.get(&(module_id, last.clone()))
            {
                return Some((
                    expr.line,
                    (expr.col > 0).then_some(expr.col),
                    format!("использование серверного типа «{last}» ({reason})"),
                ));
            }
            for (_, v) in fields {
                if let Some(hit) = expr_transitive_taint_reason(
                    v,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                ) {
                    return Some(hit);
                }
            }
            return None;
        }
        _ => {}
    }

    if let Some(direct) = expr_direct_taint_reason(expr, module_id, state, resolved_refs) {
        return Some((expr.line, (expr.col > 0).then_some(expr.col), direct));
    }

    let mut found = None;
    expr.kind.for_each_child(&mut |child| {
        if found.is_none() {
            found = expr_transitive_taint_reason(
                child,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            );
        }
    });
    found
}

fn stmts_first_transitive_taint(
    stmts: &[Stmt],
    module_id: usize,
    state: &TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> Option<(u32, Option<u32>, String)> {
    for s in stmts {
        let hit = match &s.kind {
            StmtKind::Assign { targets, value } => targets
                .iter()
                .find_map(|t| {
                    expr_transitive_taint_reason(
                        t,
                        module_id,
                        state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                })
                .or_else(|| {
                    expr_transitive_taint_reason(
                        value,
                        module_id,
                        state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                }),
            StmtKind::TypedAssign { value, .. }
            | StmtKind::Expr(value)
            | StmtKind::Assert(value) => expr_transitive_taint_reason(
                value,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            ),
            StmtKind::AugAssign { target, value, .. } => expr_transitive_taint_reason(
                target,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            )
            .or_else(|| {
                expr_transitive_taint_reason(
                    value,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                )
            }),
            StmtKind::Return(Some(e)) => expr_transitive_taint_reason(
                e,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            ),
            StmtKind::If { arms, otherwise } => {
                let mut res = None;
                for (c, b) in arms {
                    let ce = match c {
                        Cond::Expr(e) | Cond::Let { value: e, .. } => e,
                    };
                    res = expr_transitive_taint_reason(
                        ce,
                        module_id,
                        state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                    .or_else(|| {
                        stmts_first_transitive_taint(
                            b,
                            module_id,
                            state,
                            resolved_refs,
                            resolved_call_targets,
                        )
                    });
                    if res.is_some() {
                        break;
                    }
                }
                res.or_else(|| {
                    otherwise.as_deref().and_then(|b| {
                        stmts_first_transitive_taint(
                            b,
                            module_id,
                            state,
                            resolved_refs,
                            resolved_call_targets,
                        )
                    })
                })
            }
            StmtKind::Match { subject, arms } => expr_transitive_taint_reason(
                subject,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            )
            .or_else(|| {
                arms.iter().find_map(|arm| {
                    arm.guard
                        .as_ref()
                        .and_then(|g| {
                            expr_transitive_taint_reason(
                                g,
                                module_id,
                                state,
                                resolved_refs,
                                resolved_call_targets,
                            )
                        })
                        .or_else(|| {
                            stmts_first_transitive_taint(
                                &arm.body,
                                module_id,
                                state,
                                resolved_refs,
                                resolved_call_targets,
                            )
                        })
                })
            }),
            StmtKind::While { cond, body } => {
                let ce = match cond {
                    Cond::Expr(e) | Cond::Let { value: e, .. } => e,
                };
                expr_transitive_taint_reason(
                    ce,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                )
                .or_else(|| {
                    stmts_first_transitive_taint(
                        body,
                        module_id,
                        state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                })
            }
            StmtKind::For { iter, body, .. } => expr_transitive_taint_reason(
                iter,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            )
            .or_else(|| {
                stmts_first_transitive_taint(
                    body,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                )
            }),
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                stmts_first_transitive_taint(
                    body,
                    module_id,
                    state,
                    resolved_refs,
                    resolved_call_targets,
                )
            }
            StmtKind::When {
                body, otherwise, ..
            } => stmts_first_transitive_taint(
                body,
                module_id,
                state,
                resolved_refs,
                resolved_call_targets,
            )
            .or_else(|| {
                otherwise.as_deref().and_then(|b| {
                    stmts_first_transitive_taint(
                        b,
                        module_id,
                        state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                })
            }),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => None,
        };
        if hit.is_some() {
            return hit;
        }
    }
    None
}

fn propagate_taints(
    program: &Program,
    modules: &[LoadedModule],
    state: &mut TaintState,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) {
    loop {
        let mut changed = false;
        let all_programs = modules
            .iter()
            .map(|m| (m.id, &m.program))
            .chain(std::iter::once((ROOT_MODULE_ID, program)));

        for (mid, prog) in all_programs {
            for item in &prog.items {
                if let TopItem::Fn { stmt, .. } = item
                    && let StmtKind::FnDef { name, body, .. } = &stmt.kind
                {
                    let key = (Scope::Module(mid), name.clone());
                    if !state.tainted_fns.contains_key(&key)
                        && let Some((_, _, reason)) = stmts_first_transitive_taint(
                            body,
                            mid,
                            state,
                            resolved_refs,
                            resolved_call_targets,
                        )
                    {
                        state.tainted_fns.insert(key, reason);
                        changed = true;
                    }
                } else if let TopItem::Impl(imp) = item {
                    for (_, m_stmt) in &imp.methods {
                        if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                            let m_name = format!("{}::{name}", imp.target);
                            let key = (Scope::Module(mid), m_name);
                            if !state.tainted_fns.contains_key(&key)
                                && let Some((_, _, reason)) = stmts_first_transitive_taint(
                                    body,
                                    mid,
                                    state,
                                    resolved_refs,
                                    resolved_call_targets,
                                )
                            {
                                state.tainted_fns.insert(key, reason);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Вычисляет, содержит ли программа серверно-ограниченные символы (`@server_only`, `sqlx`, `std::fs`, `std::env`, секреты).
pub fn compute_server_only(
    program: &Program,
    modules: &[LoadedModule],
    opts: &CompileOptions,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> bool {
    let mut state = TaintState::from_options(opts);
    let mut dummy_errors = Vec::new();
    for m in modules {
        let local_map: HashMap<usize, usize> = m
            .local_imports
            .iter()
            .map(|r| (r.decl_index, r.target_module_id))
            .collect();
        register_module_imports(
            m.id,
            &m.program,
            &local_map,
            &mut state,
            opts,
            &mut dummy_errors,
            false,
        );
        seed_direct_taints(
            m.id,
            &m.program,
            &mut state,
            resolved_refs,
            false,
            &mut dummy_errors,
        );
    }
    register_module_imports(
        ROOT_MODULE_ID,
        program,
        &HashMap::new(),
        &mut state,
        opts,
        &mut dummy_errors,
        false,
    );
    seed_direct_taints(
        ROOT_MODULE_ID,
        program,
        &mut state,
        resolved_refs,
        false,
        &mut dummy_errors,
    );
    propagate_taints(
        program,
        modules,
        &mut state,
        resolved_refs,
        resolved_call_targets,
    );

    !state.tainted_fns.is_empty()
        || !state.tainted_consts.is_empty()
        || !state.tainted_types.is_empty()
        || program
            .imports
            .iter()
            .any(|d| import_full_rust_path(d).is_some_and(|p| is_server_only_rust_path(&p)))
}

/// Проверяет границу `server` ↔ `frontend`/`wasm32` и возвращает ошибки `E_CROSS_BOUNDARY_LEAK`.
pub fn check_cross_boundary_leaks(
    program: &Program,
    modules: &[LoadedModule],
    opts: &CompileOptions,
    root_local_imports: &HashMap<usize, usize>,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> Vec<CompileError> {
    if !is_frontend_target(opts) {
        return Vec::new();
    }

    let mut errors = Vec::new();
    let mut state = TaintState::from_options(opts);

    for m in modules {
        let local_map: HashMap<usize, usize> = m
            .local_imports
            .iter()
            .map(|r| (r.decl_index, r.target_module_id))
            .collect();
        register_module_imports(
            m.id,
            &m.program,
            &local_map,
            &mut state,
            opts,
            &mut errors,
            true,
        );
        seed_direct_taints(
            m.id,
            &m.program,
            &mut state,
            resolved_refs,
            true,
            &mut errors,
        );
    }
    register_module_imports(
        ROOT_MODULE_ID,
        program,
        root_local_imports,
        &mut state,
        opts,
        &mut errors,
        true,
    );
    seed_direct_taints(
        ROOT_MODULE_ID,
        program,
        &mut state,
        resolved_refs,
        true,
        &mut errors,
    );
    propagate_taints(
        program,
        modules,
        &mut state,
        resolved_refs,
        resolved_call_targets,
    );

    // Проверяем все активные функции корневого модуля и тесты на утечку через вызов/ссылку
    for item in &program.items {
        if let TopItem::Fn { stmt, .. } = item
            && let StmtKind::FnDef { name, body, .. } = &stmt.kind
            && let Some((line, col, reason)) = stmts_first_transitive_taint(
                body,
                ROOT_MODULE_ID,
                &state,
                resolved_refs,
                resolved_call_targets,
            )
        {
            let msg = format!(
                "E_CROSS_BOUNDARY_LEAK: клиентская/wasm32-функция «{name}» обращается к серверному коду: {reason}"
            );
            errors.push(match col {
                Some(c) => CompileError::with_col(line, c, msg),
                None => CompileError::new(line, msg),
            });
        } else if let TopItem::Impl(imp) = item {
            for (_, m_stmt) in &imp.methods {
                if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind
                    && let Some((line, col, reason)) = stmts_first_transitive_taint(
                        body,
                        ROOT_MODULE_ID,
                        &state,
                        resolved_refs,
                        resolved_call_targets,
                    )
                {
                    let msg = format!(
                        "E_CROSS_BOUNDARY_LEAK: метод «{}::{name}» обращается к серверному коду: {reason}",
                        imp.target
                    );
                    errors.push(match col {
                        Some(c) => CompileError::with_col(line, c, msg),
                        None => CompileError::new(line, msg),
                    });
                }
            }
        }
    }

    // Проверяем также AoC-секции, если вдруг использованы с frontend/wasm32
    for sec in &program.sections {
        if let Some((line, col, reason)) = stmts_first_transitive_taint(
            &sec.body,
            ROOT_MODULE_ID,
            &state,
            resolved_refs,
            resolved_call_targets,
        ) {
            let msg =
                format!("E_CROSS_BOUNDARY_LEAK: секция обращается к серверному коду: {reason}");
            errors.push(match col {
                Some(c) => CompileError::with_col(line, c, msg),
                None => CompileError::new(line, msg),
            });
        }
    }

    errors
}
