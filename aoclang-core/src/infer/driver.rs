//! Статический верификатор драйверного и embedded-профиля `4A-drv` (`DriverVerifier`):
//! 1. `alloc = false` / `@isr`: запрет кучи и скрытых аллокаций (`E_NO_ALLOC_TYPE`, `E_NO_ALLOC_COMPREHENSION`),
//!    ограничение замыканий до `FuncTier::FnPtr`, при сохранении `for i in 0..N:` и `[T; N]`.
//! 2. `fpu = "forbid"` (`E_KERNEL_FPU_FORBIDDEN`) и изолированный FPU-подкрейт (`fpu_isolated = true`):
//!    разрешены только `extern "C"` границы с указателями/целыми (без `f32`/`f64` по значению),
//!    вызываемые в обрамлении `kernel_fpu_begin()`/`kernel_fpu_end()` (запрещено в `@isr`).
//! 3. `@isr` / `@irql(level)` (`E_ISR_FORBIDDEN`): запрет `alloc`, FPU, блокирующих/async вызовов,
//!    вызова функций с меньшим IRQL и `kernel_fpu_begin()`.
//! 4. `forbid_implicit_panics = true` (`E_PANIC_FREE_UNWRAP`): запрет непроверенных `arr[i]`,
//!    `/` и `%` (кроме `NonZero*` и `checked_div`/`checked_rem`), а также `!` / `.unwrap()`.
//! 5. `forbid_recursion = true` (`E_DRIVER_RECURSION`): поиск циклов в графе вызовов.

use std::collections::{HashMap, HashSet};

use crate::CompileOptions;
use crate::CompileProfile;
use crate::ast::{
    Attr, BinOp, Cond, Expr, ExprKind, ExternItem, MatchPat, PipeOp, Program, Stmt, StmtKind,
    TopItem, TypeExpr,
};
use crate::diag::CompileError;
use crate::hir::extract_isr_and_irql;
use crate::infer::{Analysis, ROOT_MODULE_ID, ResolvedRef, Scope};
use crate::module_graph::LoadedModule;
use crate::types::{FuncTier, Type};

const DIRQL_DEFAULT: u32 = 3;

const BLOCKING_NAMES: &[&str] = &[
    "sleep",
    "sleep_ms",
    "sleep_us",
    "msleep",
    "usleep",
    "mdelay",
    "udelay",
    "yield_now",
    "block_on",
    "lock",
    "lock_irq",
    "read_lock",
    "write_lock",
    "wait",
    "recv",
];

const FPU_BUILTINS: &[&str] = &["sqrt", "floor", "ceil", "round", "float", "f32", "f64"];
const ALLOC_BUILTINS: &[&str] = &[
    "str",
    "list",
    "set",
    "range",
    "repeat",
    "Bytes_from",
    "Bytes_from_static",
];

#[derive(Clone, Debug, Default)]
struct FnMeta {
    line: u32,
    is_isr: bool,
    irql: Option<u32>,
    is_async: bool,
    extern_abi: Option<String>,
    uses_alloc: bool,
    uses_fpu: bool,
    is_blocking: bool,
}

impl FnMeta {
    fn effective_irql(&self) -> Option<u32> {
        if self.is_isr {
            Some(self.irql.unwrap_or(DIRQL_DEFAULT))
        } else {
            self.irql
        }
    }
}

pub fn is_nonzero_type(ty: &Type) -> bool {
    matches!(
        ty,
        Type::ForeignRust { path, .. }
            if path.starts_with("core::num::NonZero") || path.starts_with("NonZero")
    )
}

fn contains_alloc_type(ty: &Type) -> bool {
    match ty {
        Type::Str
        | Type::List(_)
        | Type::Dict(..)
        | Type::Set(_)
        | Type::Grid
        | Type::Bytes
        | Type::CString => true,
        Type::Tuple(items) => items.iter().any(contains_alloc_type),
        Type::Opt(inner)
        | Type::Array { elem: inner, .. }
        | Type::Slice { elem: inner, .. }
        | Type::Ptr { inner, .. }
        | Type::NonNull(inner)
        | Type::Future(inner) => contains_alloc_type(inner),
        Type::Result(ok, err) => contains_alloc_type(ok) || contains_alloc_type(err),
        Type::Func {
            tier, params, ret, ..
        } => {
            !matches!(tier, FuncTier::FnPtr | FuncTier::ExternC)
                || params.iter().any(contains_alloc_type)
                || contains_alloc_type(ret)
        }
        Type::Struct { args, .. } | Type::Enum { args, .. } | Type::ForeignRust { args, .. } => {
            args.iter().any(contains_alloc_type)
        }
        _ => false,
    }
}

fn contains_float_type(ty: &Type) -> bool {
    match ty {
        Type::Float | Type::F32 => true,
        Type::Tuple(items) => items.iter().any(contains_float_type),
        Type::List(inner)
        | Type::Set(inner)
        | Type::Opt(inner)
        | Type::Array { elem: inner, .. }
        | Type::Slice { elem: inner, .. }
        | Type::Ptr { inner, .. }
        | Type::NonNull(inner)
        | Type::Future(inner) => contains_float_type(inner),
        Type::Dict(k, v) | Type::Result(k, v) => contains_float_type(k) || contains_float_type(v),
        Type::Func { params, ret, .. } => {
            params.iter().any(contains_float_type) || contains_float_type(ret)
        }
        Type::Struct { args, .. } | Type::Enum { args, .. } | Type::ForeignRust { args, .. } => {
            args.iter().any(contains_float_type)
        }
        _ => false,
    }
}

/// Для `fpu_isolated` ABI `extern "C"` допускает только указатели и целые/bool/(), без `f32`/`f64` по значению.
fn contains_fpu_by_value(ty: &Type) -> bool {
    match ty {
        Type::Float | Type::F32 => true,
        Type::Ptr { .. } | Type::NonNull(_) => false,
        Type::Tuple(items) => items.iter().any(contains_fpu_by_value),
        Type::Array { elem, .. } | Type::Opt(elem) => contains_fpu_by_value(elem),
        Type::Result(ok, err) => contains_fpu_by_value(ok) || contains_fpu_by_value(err),
        Type::Struct { args, .. } | Type::Enum { args, .. } => {
            args.iter().any(contains_fpu_by_value)
        }
        _ => false,
    }
}

fn type_expr_uses_float_by_value(te: &TypeExpr) -> bool {
    match te {
        TypeExpr::Named { path, args } => {
            let last = path.last().map(String::as_str).unwrap_or("");
            if matches!(last, "float" | "f32" | "f64") {
                return true;
            }
            args.iter().any(type_expr_uses_float_by_value)
        }
        TypeExpr::Ptr { .. } => false,
        TypeExpr::Opt(inner) | TypeExpr::Array { elem: inner, .. } => {
            type_expr_uses_float_by_value(inner)
        }
        TypeExpr::Tuple(items) => items.iter().any(type_expr_uses_float_by_value),
        _ => false,
    }
}

fn program_has_driver_attrs(program: &Program) -> bool {
    fn attrs_has_driver(attrs: &[Attr]) -> bool {
        attrs.iter().any(|a| a.name == "isr" || a.name == "irql")
    }
    program.items.iter().any(|item| match item {
        TopItem::Fn { stmt, .. } => program
            .fn_sigs
            .get(&stmt.id)
            .is_some_and(|sig| attrs_has_driver(&sig.attrs)),
        TopItem::Impl(imp) => imp.methods.iter().any(|(_, m)| {
            program
                .fn_sigs
                .get(&m.id)
                .is_some_and(|sig| attrs_has_driver(&sig.attrs))
        }),
        _ => false,
    })
}

pub fn verify_driver(
    program: &Program,
    modules: &[LoadedModule],
    opts: &CompileOptions,
    analysis: &Analysis,
) -> Vec<CompileError> {
    let any_driver_attr = program_has_driver_attrs(program)
        || modules.iter().any(|m| program_has_driver_attrs(&m.program));
    let active = opts.profile == CompileProfile::NoStd
        || opts.forbid_implicit_panics
        || opts.fpu_forbid
        || opts.fpu_isolated
        || opts.forbid_recursion
        || any_driver_attr;
    if !active {
        return Vec::new();
    }

    let mut verifier = DriverVerifier::new(opts, analysis);
    verifier.collect_fn_metas(ROOT_MODULE_ID, program);
    for m in modules {
        verifier.collect_fn_metas(m.id, &m.program);
    }
    verifier.propagate_transitive_effects(ROOT_MODULE_ID, program);
    for m in modules {
        verifier.propagate_transitive_effects(m.id, &m.program);
    }

    verifier.verify_program(ROOT_MODULE_ID, program);
    for m in modules {
        verifier.verify_program(m.id, &m.program);
    }

    if opts.forbid_recursion {
        verifier.verify_acyclic_call_graph(ROOT_MODULE_ID, program, modules);
    }

    verifier.dedup_errors();
    verifier.errors
}

#[derive(Clone, Copy)]
struct CheckCtx {
    no_alloc: bool,
    no_fpu: bool,
    in_isr: bool,
    caller_irql: Option<u32>,
    in_test: bool,
}

struct DriverVerifier<'a> {
    opts: &'a CompileOptions,
    analysis: &'a Analysis,
    fn_metas: HashMap<(Scope, String), FnMeta>,
    call_edges: HashMap<(Scope, String), HashSet<(Scope, String)>>,
    errors: Vec<CompileError>,
}

impl<'a> DriverVerifier<'a> {
    fn new(opts: &'a CompileOptions, analysis: &'a Analysis) -> Self {
        Self {
            opts,
            analysis,
            fn_metas: HashMap::new(),
            call_edges: HashMap::new(),
            errors: Vec::new(),
        }
    }

    fn push_err(&mut self, line: u32, col: Option<u32>, msg: String) {
        let err = match col.filter(|&c| c > 0) {
            Some(c) => CompileError::with_col(line, c, msg),
            None => CompileError::new(line, msg),
        };
        self.errors.push(err);
    }

    fn dedup_errors(&mut self) {
        let mut seen = HashSet::new();
        self.errors
            .retain(|e| seen.insert((e.line, e.col, e.message.clone())));
    }

    fn collect_fn_metas(&mut self, module_id: usize, program: &Program) {
        let mod_scope = Scope::Module(module_id);
        for item in &program.items {
            match item {
                TopItem::Fn { is_pub: _, stmt } => {
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let key = (mod_scope.clone(), name.clone());
                        let sig = program.fn_sigs.get(&stmt.id);
                        let (is_isr, mut irql) = sig
                            .map(|s| extract_isr_and_irql(&s.attrs))
                            .unwrap_or((false, None));
                        if let Some(s) = sig {
                            for a in &s.attrs {
                                if a.name == "irql"
                                    && let Some(arg) = a.args.first()
                                    && crate::hir::parse_irql_level(arg).is_none()
                                {
                                    self.push_err(
                                        a.line,
                                        None,
                                        format!(
                                            "E_ISR_FORBIDDEN: неизвестный уровень @irql({arg})"
                                        ),
                                    );
                                }
                            }
                        }
                        if is_isr && irql.is_none() {
                            irql = Some(DIRQL_DEFAULT);
                        }
                        let mut meta = FnMeta {
                            line: stmt.line,
                            is_isr,
                            irql,
                            is_async: sig.is_some_and(|s| s.is_async),
                            extern_abi: sig.and_then(|s| s.extern_abi.clone()),
                            uses_alloc: false,
                            uses_fpu: false,
                            is_blocking: sig.is_some_and(|s| s.is_async),
                        };
                        self.scan_direct_effects_stmts(body, &mut meta);
                        self.fn_metas.insert(key, meta);
                    }
                }
                TopItem::Impl(imp) => {
                    let tid = self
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
                    if let Some(tid) = tid {
                        for (_m_pub, m_stmt) in &imp.methods {
                            if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                                let mkey_name = format!("__impl_{tid}_{name}");
                                let key = (mod_scope.clone(), mkey_name);
                                let sig = program.fn_sigs.get(&m_stmt.id);
                                let (is_isr, mut irql) = sig
                                    .map(|s| extract_isr_and_irql(&s.attrs))
                                    .unwrap_or((false, None));
                                if is_isr && irql.is_none() {
                                    irql = Some(DIRQL_DEFAULT);
                                }
                                let mut meta = FnMeta {
                                    line: m_stmt.line,
                                    is_isr,
                                    irql,
                                    is_async: sig.is_some_and(|s| s.is_async),
                                    extern_abi: sig.and_then(|s| s.extern_abi.clone()),
                                    uses_alloc: false,
                                    uses_fpu: false,
                                    is_blocking: sig.is_some_and(|s| s.is_async),
                                };
                                self.scan_direct_effects_stmts(body, &mut meta);
                                self.fn_metas.insert(key, meta);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn scan_direct_effects_stmts(&self, stmts: &[Stmt], meta: &mut FnMeta) {
        for s in stmts {
            match &s.kind {
                StmtKind::For { iter, body, .. } => {
                    if !matches!(iter.kind, ExprKind::Range { .. }) {
                        self.scan_direct_effects_expr(iter, meta, false);
                    } else if let ExprKind::Range { start, stop, .. } = &iter.kind {
                        self.scan_direct_effects_expr(start, meta, false);
                        self.scan_direct_effects_expr(stop, meta, false);
                    }
                    self.scan_direct_effects_stmts(body, meta);
                }
                StmtKind::If { arms, otherwise } => {
                    for (c, b) in arms {
                        self.scan_direct_effects_expr(c.expr(), meta, false);
                        self.scan_direct_effects_stmts(b, meta);
                    }
                    if let Some(alt) = otherwise {
                        self.scan_direct_effects_stmts(alt, meta);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.scan_direct_effects_expr(cond.expr(), meta, false);
                    self.scan_direct_effects_stmts(body, meta);
                }
                StmtKind::Match { subject, arms } => {
                    self.scan_direct_effects_expr(subject, meta, false);
                    for arm in arms {
                        if let Some(g) = &arm.guard {
                            self.scan_direct_effects_expr(g, meta, false);
                        }
                        self.scan_direct_effects_stmts(&arm.body, meta);
                    }
                }
                StmtKind::Unsafe { body } => self.scan_direct_effects_stmts(body, meta),
                StmtKind::When {
                    cond,
                    body,
                    otherwise,
                    ..
                } => {
                    if crate::module_graph::eval_when_cond(cond, self.opts) {
                        self.scan_direct_effects_stmts(body, meta);
                    } else if let Some(alt) = otherwise {
                        self.scan_direct_effects_stmts(alt, meta);
                    }
                }
                _ => {
                    s.for_each_expr(&mut |e| self.scan_direct_effects_expr(e, meta, false));
                }
            }
        }
    }

    fn scan_direct_effects_expr(&self, expr: &Expr, meta: &mut FnMeta, in_for_iter: bool) {
        if let Some(ty) = self.analysis.expr_types.get(&expr.id) {
            let resolved = self.analysis.table.resolve_default(ty);
            if contains_alloc_type(&resolved) {
                meta.uses_alloc = true;
            }
            if contains_float_type(&resolved) {
                meta.uses_fpu = true;
            }
        }
        match &expr.kind {
            ExprKind::Float(_) => meta.uses_fpu = true,
            ExprKind::Await(_) => meta.is_blocking = true,
            ExprKind::Attr { name, .. } if name == "await" => meta.is_blocking = true,
            ExprKind::Comprehension { .. }
            | ExprKind::SetComp { .. }
            | ExprKind::DictComp { .. } => meta.uses_alloc = true,
            ExprKind::Pipe {
                op: PipeOp::Map | PipeOp::FilterMap,
                ..
            } => meta.uses_alloc = true,
            ExprKind::Range { .. } if !in_for_iter => meta.uses_alloc = true,
            ExprKind::Binary {
                op: BinOp::Concat | BinOp::Exclude,
                ..
            } => meta.uses_alloc = true,
            ExprKind::Call { func, .. } => {
                if self.is_blocking_call(func) {
                    meta.is_blocking = true;
                }
                if let Some(bname) = self.resolved_builtin_name(func) {
                    if FPU_BUILTINS.contains(&bname.as_str())
                        || crate::math::lookup(&bname).is_some()
                    {
                        meta.uses_fpu = true;
                    }
                    if ALLOC_BUILTINS.contains(&bname.as_str()) {
                        meta.uses_alloc = true;
                    }
                }
            }
            ExprKind::Method { recv, name, .. } if self.is_blocking_method(recv, name) => {
                meta.is_blocking = true;
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                if matches!(expr.kind, ExprKind::AsyncBlock { .. }) {
                    meta.is_blocking = true;
                }
                self.scan_direct_effects_stmts(stmts, meta);
                if let Some(tail) = result {
                    self.scan_direct_effects_expr(tail, meta, false);
                }
                return;
            }
            _ => {}
        }
        expr.kind.for_each_child(&mut |child| {
            self.scan_direct_effects_expr(child, meta, false);
        });
    }

    fn propagate_transitive_effects(&mut self, module_id: usize, program: &Program) {
        let mod_scope = Scope::Module(module_id);
        for item in &program.items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let caller = (mod_scope.clone(), name.clone());
                        self.collect_calls_stmts(&caller, body);
                    }
                }
                TopItem::Impl(imp) => {
                    let tid = self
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
                    if let Some(tid) = tid {
                        for (_, m_stmt) in &imp.methods {
                            if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                                let caller = (mod_scope.clone(), format!("__impl_{tid}_{name}"));
                                self.collect_calls_stmts(&caller, body);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Фиксированная точка по графу вызовов для транзитивного распространения alloc/fpu/blocking
        loop {
            let mut changed = false;
            let snapshot = self.fn_metas.clone();
            for (caller, callees) in &self.call_edges {
                let Some(cmeta) = self.fn_metas.get_mut(caller) else {
                    continue;
                };
                for callee in callees {
                    if let Some(tmeta) = snapshot.get(callee) {
                        if tmeta.uses_alloc && !cmeta.uses_alloc {
                            cmeta.uses_alloc = true;
                            changed = true;
                        }
                        if tmeta.uses_fpu && !cmeta.uses_fpu {
                            cmeta.uses_fpu = true;
                            changed = true;
                        }
                        if tmeta.is_blocking && !cmeta.is_blocking {
                            cmeta.is_blocking = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn collect_calls_stmts(&mut self, caller: &(Scope, String), stmts: &[Stmt]) {
        for s in stmts {
            s.for_each_expr(&mut |e| self.collect_calls_expr(caller, e));
        }
    }

    fn collect_calls_expr(&mut self, caller: &(Scope, String), expr: &Expr) {
        if let Some(target) = self.resolve_call_target(expr) {
            self.call_edges
                .entry(caller.clone())
                .or_default()
                .insert(target);
        }
        expr.kind
            .for_each_child(&mut |child| self.collect_calls_expr(caller, child));
    }

    fn resolve_call_target(&self, expr: &Expr) -> Option<(Scope, String)> {
        if let Some(t) = self.analysis.resolved_call_targets.get(&expr.id) {
            return Some(t.clone());
        }
        if let ExprKind::Call { func, .. } = &expr.kind {
            if let Some(t) = self.analysis.resolved_call_targets.get(&func.id) {
                return Some(t.clone());
            }
            if let Some(ResolvedRef::ModFn { module_id, name }) =
                self.analysis.resolved_refs.get(&func.id)
            {
                return Some((Scope::Module(*module_id), name.clone()));
            }
        }
        None
    }

    fn resolved_builtin_name(&self, func: &Expr) -> Option<String> {
        if let Some(ResolvedRef::Builtin(b)) = self.analysis.resolved_refs.get(&func.id) {
            return Some(b.clone());
        }
        if let ExprKind::Name(n) = &func.kind
            && !self.analysis.resolved_call_targets.contains_key(&func.id)
        {
            return Some(n.clone());
        }
        None
    }

    fn is_blocking_call(&self, func: &Expr) -> bool {
        if let Some(ResolvedRef::ExternalPath(full)) = self.analysis.resolved_refs.get(&func.id) {
            let last = full.rsplit("::").next().unwrap_or(full);
            return BLOCKING_NAMES.contains(&last);
        }
        if let ExprKind::Name(n) = &func.kind {
            return BLOCKING_NAMES.contains(&n.as_str());
        }
        if let ExprKind::Path(segs) = &func.kind {
            let last = segs.last().map(String::as_str).unwrap_or("");
            return BLOCKING_NAMES.contains(&last);
        }
        false
    }

    fn is_blocking_method(&self, recv: &Expr, name: &str) -> bool {
        if let Some(rty) = self.analysis.expr_types.get(&recv.id) {
            let resolved = self.analysis.table.resolve_default(rty);
            if matches!(&resolved, Type::ForeignRust { path, .. } if path.contains("MmioReg")) {
                return false;
            }
            if matches!(resolved, Type::Ptr { .. } | Type::NonNull(_)) {
                return false;
            }
        }
        BLOCKING_NAMES.contains(&name)
    }

    fn is_kernel_fpu_begin(&self, func: &Expr) -> bool {
        match &func.kind {
            ExprKind::Name(n) => n == "kernel_fpu_begin",
            ExprKind::Path(segs) => segs.last().is_some_and(|s| s == "kernel_fpu_begin"),
            _ => false,
        }
    }

    fn is_kernel_fpu_end(&self, func: &Expr) -> bool {
        match &func.kind {
            ExprKind::Name(n) => n == "kernel_fpu_end",
            ExprKind::Path(segs) => segs.last().is_some_and(|s| s == "kernel_fpu_end"),
            _ => false,
        }
    }

    fn verify_program(&mut self, module_id: usize, program: &Program) {
        let mod_scope = Scope::Module(module_id);
        let base_ctx = CheckCtx {
            no_alloc: !self.opts.alloc,
            no_fpu: self.opts.fpu_forbid,
            in_isr: false,
            caller_irql: None,
            in_test: false,
        };

        for item in &program.items {
            match item {
                TopItem::Const(c) => {
                    let mut depth = 0usize;
                    self.check_expr(&c.value, base_ctx, false, &mut depth);
                }
                TopItem::Struct(s) => {
                    if let Some(sdef) = self
                        .analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == module_id && sd.name == s.name)
                    {
                        for ((_, _, fty), fdecl) in sdef.fields.iter().zip(&s.fields) {
                            let r = self.analysis.table.resolve_default(fty);
                            if !self.opts.alloc && contains_alloc_type(&r) {
                                self.push_err(
                                    fdecl.line,
                                    None,
                                    format!(
                                        "E_NO_ALLOC_TYPE: поле «{}» структуры «{}» использует тип с кучей ({}) при alloc = false",
                                        fdecl.name,
                                        s.name,
                                        crate::types::name(&r)
                                    ),
                                );
                            }
                            if self.opts.fpu_forbid && contains_float_type(&r) {
                                self.push_err(
                                    fdecl.line,
                                    None,
                                    format!(
                                        "E_KERNEL_FPU_FORBIDDEN: поле «{}» структуры «{}» использует тип с плавающей точкой при fpu = \"forbid\"",
                                        fdecl.name, s.name
                                    ),
                                );
                            }
                        }
                    }
                }
                TopItem::Enum(e) => {
                    if let Some(edef) = self
                        .analysis
                        .enum_defs
                        .values()
                        .find(|ed| ed.module_id == module_id && ed.name == e.name)
                    {
                        for ((_, vk), vdecl) in edef.variants.iter().zip(&e.variants) {
                            let tys: Vec<Type> = match vk {
                                crate::infer::EnumVariantInfo::Unit => Vec::new(),
                                crate::infer::EnumVariantInfo::Tuple(ts) => ts.clone(),
                                crate::infer::EnumVariantInfo::Struct(fs) => {
                                    fs.iter().map(|(_, _, t)| t.clone()).collect()
                                }
                            };
                            for t in tys {
                                let r = self.analysis.table.resolve_default(&t);
                                if !self.opts.alloc && contains_alloc_type(&r) {
                                    self.push_err(
                                        vdecl.line,
                                        None,
                                        format!(
                                            "E_NO_ALLOC_TYPE: вариант «{}::{}» требует alloc при alloc = false",
                                            e.name, vdecl.name
                                        ),
                                    );
                                }
                                if self.opts.fpu_forbid && contains_float_type(&r) {
                                    self.push_err(
                                        vdecl.line,
                                        None,
                                        format!(
                                            "E_KERNEL_FPU_FORBIDDEN: вариант «{}::{}» использует FPU-тип при fpu = \"forbid\"",
                                            e.name, vdecl.name
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                TopItem::Extern(eb) => {
                    for ex in &eb.items {
                        if let ExternItem::Fn(ef) = ex {
                            let has_fpu_val = ef
                                .sig
                                .params
                                .iter()
                                .filter_map(|p| p.ty.as_ref())
                                .any(type_expr_uses_float_by_value)
                                || ef
                                    .sig
                                    .ret
                                    .as_ref()
                                    .is_some_and(type_expr_uses_float_by_value);
                            if (self.opts.fpu_forbid || self.opts.fpu_isolated) && has_fpu_val {
                                self.push_err(
                                    ef.line,
                                    None,
                                    format!(
                                        "E_KERNEL_FPU_FORBIDDEN: extern \"C\" функция «{}» не может принимать/возвращать f32/f64 по значению (допустимы только указатели и целые)",
                                        ef.name
                                    ),
                                );
                            }
                        }
                    }
                }
                TopItem::Fn { is_pub, stmt } => {
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let key = (mod_scope.clone(), name.clone());
                        self.verify_fn_item(stmt.line, &key, *is_pub, name, body);
                    }
                }
                TopItem::Impl(imp) => {
                    let tid = self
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
                    if let Some(tid) = tid {
                        for (m_pub, m_stmt) in &imp.methods {
                            if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                                let key = (mod_scope.clone(), format!("__impl_{tid}_{name}"));
                                self.verify_fn_item(m_stmt.line, &key, *m_pub, name, body);
                            }
                        }
                    }
                }
                TopItem::Test(t) => {
                    let test_ctx = CheckCtx {
                        in_test: true,
                        ..base_ctx
                    };
                    let mut depth = 0usize;
                    self.check_stmts(&t.body, test_ctx, &mut depth);
                }
                _ => {}
            }
        }
    }

    fn verify_fn_item(
        &mut self,
        line: u32,
        key: &(Scope, String),
        is_pub: bool,
        display_name: &str,
        body: &[Stmt],
    ) {
        let meta = self.fn_metas.get(key).cloned().unwrap_or_default();
        let ctx = CheckCtx {
            no_alloc: !self.opts.alloc || meta.is_isr,
            no_fpu: self.opts.fpu_forbid || meta.is_isr,
            in_isr: meta.is_isr,
            caller_irql: meta.effective_irql(),
            in_test: false,
        };

        if meta.is_isr && meta.is_async {
            self.push_err(
                line,
                None,
                format!("E_ISR_FORBIDDEN: @isr функция «{display_name}» не может быть async"),
            );
        }

        // Проверка сигнатуры (параметры и возвращаемое значение)
        if let Some(info) = self.analysis.functions.get(key) {
            let mut sig_tys: Vec<Type> = info.params.clone();
            sig_tys.push(info.ret.clone());
            for ty in &sig_tys {
                let r = self.analysis.table.resolve_default(ty);
                if ctx.no_alloc && contains_alloc_type(&r) {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        line,
                        None,
                        format!(
                            "{tag}: сигнатура функции «{display_name}» использует тип с кучей ({})",
                            crate::types::name(&r)
                        ),
                    );
                }
                if ctx.no_fpu && contains_float_type(&r) {
                    let tag = if ctx.in_isr {
                        "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN)"
                    } else {
                        "E_KERNEL_FPU_FORBIDDEN"
                    };
                    self.push_err(
                        line,
                        None,
                        format!(
                            "{tag}: сигнатура функции «{display_name}» использует FPU-тип ({})",
                            crate::types::name(&r)
                        ),
                    );
                }
            }

            // Изолированный FPU-подкрейт: pub/extern "C" граница допускает только extern "C" с указателями/целыми
            if self.opts.fpu_isolated && (is_pub || meta.extern_abi.is_some()) {
                if meta.extern_abi.is_none()
                    && is_pub
                    && sig_tys.iter().any(|t| {
                        let r = self.analysis.table.resolve_default(t);
                        contains_fpu_by_value(&r)
                    })
                {
                    self.push_err(
                        line,
                        None,
                        format!(
                            "E_KERNEL_FPU_FORBIDDEN: публичная граница «{display_name}» в изолированном FPU-подкрейте обязана использовать extern \"C\" ABI с указателями/целыми"
                        ),
                    );
                }
                if meta.extern_abi.is_some()
                    && sig_tys.iter().any(|t| {
                        let r = self.analysis.table.resolve_default(t);
                        contains_fpu_by_value(&r)
                    })
                {
                    self.push_err(
                        line,
                        None,
                        format!(
                            "E_KERNEL_FPU_FORBIDDEN: extern \"C\" функция «{display_name}» в изолированном FPU-подкрейте не может передавать/возвращать f32/f64 по значению (допустимы только *const/*mut/u32/u64/i32/i64)"
                        ),
                    );
                }
            }
        }

        let mut fpu_depth = 0usize;
        self.check_stmts(body, ctx, &mut fpu_depth);
        if self.opts.fpu_forbid && fpu_depth > 0 {
            self.push_err(
                line,
                None,
                format!(
                    "E_KERNEL_FPU_FORBIDDEN: в функции «{display_name}» вызов kernel_fpu_begin() не закрыт kernel_fpu_end()"
                ),
            );
        }
    }

    fn check_stmts(&mut self, stmts: &[Stmt], ctx: CheckCtx, fpu_depth: &mut usize) {
        for s in stmts {
            match &s.kind {
                StmtKind::Assign { targets, value } => {
                    for t in targets {
                        self.check_expr(t, ctx, false, fpu_depth);
                    }
                    self.check_expr(value, ctx, false, fpu_depth);
                }
                StmtKind::TypedAssign { value, .. } => {
                    self.check_expr(value, ctx, false, fpu_depth);
                }
                StmtKind::AugAssign { target, op, value } => {
                    self.check_expr(target, ctx, false, fpu_depth);
                    self.check_expr(value, ctx, false, fpu_depth);
                    if self.opts.forbid_implicit_panics
                        && matches!(op, BinOp::Div | BinOp::Mod)
                        && !self.is_safe_divisor(target, value)
                    {
                        self.push_err(
                            s.line,
                            None,
                            "E_PANIC_FREE_UNWRAP: непроверенное деление/остаток /= или %= запрещено при forbid_implicit_panics (используйте NonZero* или checked_div)".to_string(),
                        );
                    }
                    if ctx.no_alloc && matches!(op, BinOp::Concat | BinOp::Exclude) {
                        self.push_err(
                            s.line,
                            None,
                            "E_NO_ALLOC_TYPE: операция ++/-- требует аллокацию и запрещена"
                                .to_string(),
                        );
                    }
                }
                StmtKind::Expr(e) => self.check_expr(e, ctx, false, fpu_depth),
                StmtKind::Assert(e) => {
                    if self.opts.forbid_implicit_panics && !ctx.in_test {
                        self.push_err(
                            s.line,
                            None,
                            "E_PANIC_FREE_UNWRAP: assert запрещён при forbid_implicit_panics (вне test \"...\")"
                                .to_string(),
                        );
                    }
                    self.check_expr(e, ctx, false, fpu_depth);
                }
                StmtKind::Return(opt) => {
                    if let Some(e) = opt {
                        self.check_expr(e, ctx, false, fpu_depth);
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        match cond {
                            Cond::Expr(e) | Cond::Let { value: e, .. } => {
                                self.check_expr(e, ctx, false, fpu_depth);
                            }
                        }
                        self.check_stmts(body, ctx, fpu_depth);
                    }
                    if let Some(alt) = otherwise {
                        self.check_stmts(alt, ctx, fpu_depth);
                    }
                }
                StmtKind::Match { subject, arms } => {
                    self.check_expr(subject, ctx, false, fpu_depth);
                    for arm in arms {
                        if ctx.no_fpu && pat_has_float(&arm.pat) {
                            let tag = if ctx.in_isr {
                                "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN)"
                            } else {
                                "E_KERNEL_FPU_FORBIDDEN"
                            };
                            self.push_err(
                                arm.line,
                                None,
                                format!("{tag}: шаблон с плавающей точкой запрещён при fpu_forbid / @isr"),
                            );
                        }
                        if let Some(g) = &arm.guard {
                            self.check_expr(g, ctx, false, fpu_depth);
                        }
                        self.check_stmts(&arm.body, ctx, fpu_depth);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.check_expr(cond.expr(), ctx, false, fpu_depth);
                    self.check_stmts(body, ctx, fpu_depth);
                }
                StmtKind::For { iter, body, .. } => {
                    self.check_expr(iter, ctx, true, fpu_depth);
                    self.check_stmts(body, ctx, fpu_depth);
                }
                StmtKind::Unsafe { body } => self.check_stmts(body, ctx, fpu_depth),
                StmtKind::When {
                    cond,
                    body,
                    otherwise,
                    ..
                } => {
                    if crate::module_graph::eval_when_cond(cond, self.opts) {
                        self.check_stmts(body, ctx, fpu_depth);
                    } else if let Some(alt) = otherwise {
                        self.check_stmts(alt, ctx, fpu_depth);
                    }
                }
                StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
            }
        }
    }

    fn is_safe_divisor(&self, lhs: &Expr, rhs: &Expr) -> bool {
        let lhs_ty = self
            .analysis
            .expr_types
            .get(&lhs.id)
            .map(|t| self.analysis.table.resolve_default(t));
        let rhs_ty = self
            .analysis
            .expr_types
            .get(&rhs.id)
            .map(|t| self.analysis.table.resolve_default(t));
        if matches!(lhs_ty, Some(Type::Float | Type::F32))
            || matches!(rhs_ty, Some(Type::Float | Type::F32))
        {
            return true;
        }
        rhs_ty.as_ref().is_some_and(is_nonzero_type)
    }

    fn check_expr(&mut self, expr: &Expr, ctx: CheckCtx, in_for_iter: bool, fpu_depth: &mut usize) {
        let col = (expr.col > 0).then_some(expr.col);
        let expr_ty = self
            .analysis
            .expr_types
            .get(&expr.id)
            .map(|t| self.analysis.table.resolve_default(t));

        // Проверка типа самого выражения (кроме прямого заголовка `for i in 0..N:`)
        if let Some(ref ty) = expr_ty {
            let allow_for_range = in_for_iter && matches!(expr.kind, ExprKind::Range { .. });
            if ctx.no_alloc && !allow_for_range && contains_alloc_type(ty) {
                let tag = if ctx.in_isr {
                    "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                } else {
                    "E_NO_ALLOC_TYPE"
                };
                self.push_err(
                    expr.line,
                    col,
                    format!(
                        "{tag}: выражение имеет аллоцирующий тип ({}) при alloc = false / @isr",
                        crate::types::name(ty)
                    ),
                );
            }
            if ctx.no_fpu && contains_float_type(ty) {
                let tag = if ctx.in_isr {
                    "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN)"
                } else {
                    "E_KERNEL_FPU_FORBIDDEN"
                };
                self.push_err(
                    expr.line,
                    col,
                    format!(
                        "{tag}: выражение с плавающей точкой ({}) запрещено при fpu_forbid / @isr",
                        crate::types::name(ty)
                    ),
                );
            }
        }

        match &expr.kind {
            ExprKind::Float(_) => {
                if ctx.no_fpu {
                    let tag = if ctx.in_isr {
                        "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN)"
                    } else {
                        "E_KERNEL_FPU_FORBIDDEN"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: вещественный литерал запрещён при fpu_forbid / @isr"),
                    );
                }
            }
            ExprKind::Cast { expr: inner, .. } => {
                if ctx.no_fpu && expr_ty.as_ref().is_some_and(contains_float_type) {
                    self.push_err(
                        expr.line,
                        col,
                        "E_KERNEL_FPU_FORBIDDEN: приведение `as` к float/f32 запрещено".to_string(),
                    );
                }
                self.check_expr(inner, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Comprehension { .. }
            | ExprKind::SetComp { .. }
            | ExprKind::DictComp { .. } => {
                if ctx.no_alloc {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_COMPREHENSION (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_COMPREHENSION"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: списочные/словарные/множественные включения [...] запрещены при alloc = false / @isr"),
                    );
                }
            }
            ExprKind::Pipe {
                op: PipeOp::Map | PipeOp::FilterMap,
                lhs,
                rhs,
                ..
            } => {
                if ctx.no_alloc {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_COMPREHENSION (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_COMPREHENSION"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: конвейер |>> / |?>> требует аллокацию и запрещён при alloc = false / @isr"),
                    );
                }
                self.check_expr(lhs, ctx, false, fpu_depth);
                self.check_expr(rhs, ctx, false, fpu_depth);
                return;
            }
            ExprKind::PipeBind(pb) => {
                if ctx.no_alloc && matches!(expr_ty, Some(Type::List(_))) {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_COMPREHENSION (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_COMPREHENSION"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: конвейерное включение запрещено при alloc = false / @isr"),
                    );
                }
                self.check_expr(&pb.input, ctx, false, fpu_depth);
                self.check_expr(&pb.body, ctx, false, fpu_depth);
                return;
            }
            ExprKind::List(items) => {
                if ctx.no_alloc && !matches!(expr_ty, Some(Type::Array { .. })) {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: динамический список List [...] запрещён при alloc = false / @isr (используйте фиксированный массив [T; N])"),
                    );
                }
                for item in items {
                    self.check_expr(item, ctx, false, fpu_depth);
                }
                return;
            }
            ExprKind::Dict(_) | ExprKind::Set(_) => {
                if ctx.no_alloc {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!(
                            "{tag}: Dict/Set требуют аллокацию и запрещены при alloc = false / @isr"
                        ),
                    );
                }
            }
            ExprKind::Range { start, stop, .. } => {
                if ctx.no_alloc && !in_for_iter {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: материализованный диапазон range_vec запрещён при alloc = false / @isr (разрешён только прямой цикл `for i in 0..N:`)"),
                    );
                }
                self.check_expr(start, ctx, false, fpu_depth);
                self.check_expr(stop, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                if ctx.no_alloc {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: срез xs[a:b] требует аллокацию и запрещён при alloc = false / @isr"),
                    );
                }
                if self.opts.forbid_implicit_panics {
                    self.push_err(
                        expr.line,
                        col,
                        "E_PANIC_FREE_UNWRAP: непроверенный срез xs[a:b] может паниковать (используйте split_at_checked)".to_string(),
                    );
                }
                self.check_expr(recv, ctx, false, fpu_depth);
                if let Some(s) = start {
                    self.check_expr(s, ctx, false, fpu_depth);
                }
                if let Some(e) = stop {
                    self.check_expr(e, ctx, false, fpu_depth);
                }
                if let Some(st) = step {
                    self.check_expr(st, ctx, false, fpu_depth);
                }
                return;
            }
            ExprKind::Index { recv, index } => {
                if self.opts.forbid_implicit_panics {
                    let recv_ty = self
                        .analysis
                        .expr_types
                        .get(&recv.id)
                        .map(|t| self.analysis.table.resolve_default(t));
                    if !matches!(recv_ty, Some(Type::Tuple(_))) {
                        self.push_err(
                            expr.line,
                            col,
                            "E_PANIC_FREE_UNWRAP: непроверенная индексация arr[i] запрещена при forbid_implicit_panics (используйте arr.get(i) или split_at_checked)".to_string(),
                        );
                    }
                }
                self.check_expr(recv, ctx, false, fpu_depth);
                self.check_expr(index, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Unwrap(inner) => {
                if self.opts.forbid_implicit_panics {
                    self.push_err(
                        expr.line,
                        col,
                        "E_PANIC_FREE_UNWRAP: постфиксное разыменование «!» запрещено при forbid_implicit_panics (используйте match или ?)".to_string(),
                    );
                }
                self.check_expr(inner, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if ctx.no_alloc && matches!(op, BinOp::Concat | BinOp::Exclude) {
                    let tag = if ctx.in_isr {
                        "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                    } else {
                        "E_NO_ALLOC_TYPE"
                    };
                    self.push_err(
                        expr.line,
                        col,
                        format!("{tag}: операция ++ / -- запрещена при alloc = false / @isr"),
                    );
                }
                if self.opts.forbid_implicit_panics
                    && matches!(op, BinOp::Div | BinOp::Mod)
                    && !self.is_safe_divisor(lhs, rhs)
                {
                    self.push_err(
                        expr.line,
                        col,
                        "E_PANIC_FREE_UNWRAP: непроверенное деление / или остаток % запрещены при forbid_implicit_panics (используйте NonZero* или checked_div/checked_rem)".to_string(),
                    );
                }
                self.check_expr(lhs, ctx, false, fpu_depth);
                self.check_expr(rhs, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Lambda { body, .. } => {
                if ctx.no_alloc {
                    let tier_ok = matches!(
                        expr_ty,
                        Some(Type::Func {
                            tier: FuncTier::FnPtr | FuncTier::ExternC,
                            ..
                        }) | None
                    );
                    if !tier_ok {
                        let tag = if ctx.in_isr {
                            "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                        } else {
                            "E_NO_ALLOC_TYPE"
                        };
                        self.push_err(
                            expr.line,
                            col,
                            format!("{tag}: в режиме alloc = false / @isr допустимы только замыкания уровня FnPtr (без захвата)"),
                        );
                    }
                }
                self.check_expr(body, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Await(inner) => {
                if ctx.in_isr || ctx.caller_irql.is_some_and(|lvl| lvl >= 2) {
                    self.push_err(
                        expr.line,
                        col,
                        "E_ISR_FORBIDDEN: `.await` запрещён внутри @isr / повышенного IRQL"
                            .to_string(),
                    );
                }
                self.check_expr(inner, ctx, false, fpu_depth);
                return;
            }
            ExprKind::Attr { recv, name } if name == "await" => {
                if ctx.in_isr || ctx.caller_irql.is_some_and(|lvl| lvl >= 2) {
                    self.push_err(
                        expr.line,
                        col,
                        "E_ISR_FORBIDDEN: `.await` запрещён внутри @isr / повышенного IRQL"
                            .to_string(),
                    );
                }
                self.check_expr(recv, ctx, false, fpu_depth);
                return;
            }
            ExprKind::DoBlock { stmts, result } | ExprKind::UnsafeBlock { stmts, result } => {
                self.check_stmts(stmts, ctx, fpu_depth);
                if let Some(r) = result {
                    self.check_expr(r, ctx, false, fpu_depth);
                }
                return;
            }
            ExprKind::AsyncBlock { stmts, result, .. } => {
                if ctx.in_isr || ctx.caller_irql.is_some_and(|lvl| lvl >= 2) {
                    self.push_err(
                        expr.line,
                        col,
                        "E_ISR_FORBIDDEN: async-блок запрещён внутри @isr / повышенного IRQL"
                            .to_string(),
                    );
                }
                self.check_stmts(stmts, ctx, fpu_depth);
                if let Some(r) = result {
                    self.check_expr(r, ctx, false, fpu_depth);
                }
                return;
            }
            ExprKind::Call { func, args } => {
                if self.is_kernel_fpu_begin(func) {
                    if ctx.in_isr {
                        self.push_err(
                            expr.line,
                            col,
                            "E_ISR_FORBIDDEN: вызов `kernel_fpu_begin()` запрещён внутри @isr"
                                .to_string(),
                        );
                    }
                    *fpu_depth += 1;
                } else if self.is_kernel_fpu_end(func) {
                    if ctx.in_isr {
                        self.push_err(
                            expr.line,
                            col,
                            "E_ISR_FORBIDDEN: вызов `kernel_fpu_end()` запрещён внутри @isr"
                                .to_string(),
                        );
                    }
                    if *fpu_depth == 0 && self.opts.fpu_forbid {
                        self.push_err(
                            expr.line,
                            col,
                            "E_KERNEL_FPU_FORBIDDEN: `kernel_fpu_end()` без предшествующего `kernel_fpu_begin()`".to_string(),
                        );
                    } else {
                        *fpu_depth = fpu_depth.saturating_sub(1);
                    }
                }

                if let Some(bname) = self.resolved_builtin_name(func) {
                    if ctx.no_fpu
                        && (FPU_BUILTINS.contains(&bname.as_str())
                            || crate::math::lookup(&bname).is_some())
                    {
                        let tag = if ctx.in_isr {
                            "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN)"
                        } else {
                            "E_KERNEL_FPU_FORBIDDEN"
                        };
                        self.push_err(
                            expr.line,
                            col,
                            format!("{tag}: математическая FPU-функция «{bname}» запрещена при fpu_forbid / @isr"),
                        );
                    }
                    if ctx.no_alloc
                        && (ALLOC_BUILTINS.contains(&bname.as_str())
                            && !(bname == "range" && in_for_iter))
                    {
                        let tag = if ctx.in_isr {
                            "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN)"
                        } else {
                            "E_NO_ALLOC_TYPE"
                        };
                        self.push_err(
                            expr.line,
                            col,
                            format!("{tag}: функция «{bname}» требует аллокацию и запрещена при alloc = false / @isr"),
                        );
                    }
                    if self.opts.forbid_implicit_panics && bname == "fail" {
                        self.push_err(
                            expr.line,
                            col,
                            "E_PANIC_FREE_UNWRAP: вызов `fail(...)` запрещён при forbid_implicit_panics".to_string(),
                        );
                    }
                }

                // Проверка блокирующих вызовов и IRQL / транзитивных эффектов
                if (ctx.in_isr || ctx.caller_irql.is_some_and(|lvl| lvl >= 2))
                    && self.is_blocking_call(func)
                {
                    self.push_err(
                        expr.line,
                        col,
                        "E_ISR_FORBIDDEN: блокирующий вызов запрещён внутри @isr / повышенного IRQL".to_string(),
                    );
                }

                if let Some(target_key) = self.resolve_call_target(expr)
                    && let Some(tmeta) = self.fn_metas.get(&target_key).cloned()
                {
                    if let (Some(c_lvl), Some(t_lvl)) = (ctx.caller_irql, tmeta.irql)
                        && t_lvl < c_lvl
                    {
                        self.push_err(
                            expr.line,
                            col,
                            format!(
                                "E_ISR_FORBIDDEN: функция с IRQL={c_lvl} не может вызывать «{}» с более низким IRQL={t_lvl}",
                                target_key.1
                            ),
                        );
                    }
                    if ctx.in_isr {
                        if tmeta.is_blocking {
                            self.push_err(
                                expr.line,
                                col,
                                format!(
                                    "E_ISR_FORBIDDEN: @isr не может вызывать блокирующую функцию «{}»",
                                    target_key.1
                                ),
                            );
                        }
                        if tmeta.uses_alloc {
                            self.push_err(
                                expr.line,
                                col,
                                format!(
                                    "E_NO_ALLOC_TYPE (E_ISR_FORBIDDEN): @isr не может вызывать аллоцирующую функцию «{}»",
                                    target_key.1
                                ),
                            );
                        }
                        if tmeta.uses_fpu {
                            self.push_err(
                                expr.line,
                                col,
                                format!(
                                    "E_ISR_FORBIDDEN (E_KERNEL_FPU_FORBIDDEN): @isr не может вызывать FPU-функцию «{}»",
                                    target_key.1
                                ),
                            );
                        }
                    }
                }

                // Проверка extern "C" FPU-функции из изолированного подкрейта (требует kernel_fpu_begin/end)
                if self.opts.fpu_forbid
                    && *fpu_depth == 0
                    && self.call_targets_isolated_fpu(expr, func)
                {
                    self.push_err(
                        expr.line,
                        col,
                        "E_KERNEL_FPU_FORBIDDEN: вызов FPU-подкрейта в режиме fpu = \"forbid\" должен быть обёрнут в kernel_fpu_begin()/kernel_fpu_end()".to_string(),
                    );
                }

                self.check_expr(func, ctx, false, fpu_depth);
                for a in args {
                    self.check_expr(&a.value, ctx, false, fpu_depth);
                }
                return;
            }
            ExprKind::Method { recv, name, args } => {
                if self.opts.forbid_implicit_panics
                    && matches!(
                        name.as_str(),
                        "unwrap" | "expect" | "div_trunc" | "rem_trunc"
                    )
                {
                    self.push_err(
                        expr.line,
                        col,
                        format!(
                            "E_PANIC_FREE_UNWRAP: метод `.{name}(...)` может паниковать и запрещён при forbid_implicit_panics"
                        ),
                    );
                }
                if (ctx.in_isr || ctx.caller_irql.is_some_and(|lvl| lvl >= 2))
                    && self.is_blocking_method(recv, name)
                {
                    self.push_err(
                        expr.line,
                        col,
                        format!(
                            "E_ISR_FORBIDDEN: блокирующий метод `.{name}(...)` запрещён внутри @isr / повышенного IRQL"
                        ),
                    );
                }
                if let Some(target_key) = self.resolve_call_target(expr)
                    && let Some(tmeta) = self.fn_metas.get(&target_key).cloned()
                {
                    if let (Some(c_lvl), Some(t_lvl)) = (ctx.caller_irql, tmeta.irql)
                        && t_lvl < c_lvl
                    {
                        self.push_err(
                            expr.line,
                            col,
                            format!(
                                "E_ISR_FORBIDDEN: функция с IRQL={c_lvl} не может вызывать метод «{name}» с более низким IRQL={t_lvl}"
                            ),
                        );
                    }
                    if ctx.in_isr && tmeta.is_blocking {
                        self.push_err(
                            expr.line,
                            col,
                            format!(
                                "E_ISR_FORBIDDEN: @isr не может вызывать блокирующий метод «{name}»"
                            ),
                        );
                    }
                }
                self.check_expr(recv, ctx, false, fpu_depth);
                for a in args {
                    self.check_expr(&a.value, ctx, false, fpu_depth);
                }
                return;
            }
            _ => {}
        }

        expr.kind.for_each_child(&mut |child| {
            self.check_expr(child, ctx, false, fpu_depth);
        });
    }

    fn call_targets_isolated_fpu(&self, expr: &Expr, func: &Expr) -> bool {
        if let Some(ResolvedRef::ExternalPath(full)) = self.analysis.resolved_refs.get(&func.id) {
            for meta in &self.opts.extern_metas {
                if meta.effects.uses_float
                    && (full.starts_with(&format!("{}::", meta.module_name))
                        || meta.fns.iter().any(|f| {
                            f.name == *full || format!("{}::{}", meta.module_name, f.name) == *full
                        }))
                {
                    return true;
                }
            }
        }
        if let Some((Scope::Module(mid), fname)) = self.resolve_call_target(expr)
            && mid != ROOT_MODULE_ID
            && self
                .fn_metas
                .get(&(Scope::Module(mid), fname))
                .is_some_and(|m| m.uses_fpu)
        {
            return true;
        }
        false
    }

    fn verify_acyclic_call_graph(
        &mut self,
        root_id: usize,
        root_program: &Program,
        modules: &[LoadedModule],
    ) {
        let mut nodes: Vec<(Scope, String)> = self.fn_metas.keys().cloned().collect();
        nodes.sort_by(|a, b| {
            let la = self.fn_metas.get(a).map(|m| m.line).unwrap_or(0);
            let lb = self.fn_metas.get(b).map(|m| m.line).unwrap_or(0);
            la.cmp(&lb).then_with(|| a.1.cmp(&b.1))
        });
        let mut color: HashMap<(Scope, String), u8> = HashMap::new(); // 0=white, 1=gray, 2=black
        let mut stack: Vec<(Scope, String)> = Vec::new();
        let mut reported = HashSet::new();

        for node in &nodes {
            if color.get(node).copied().unwrap_or(0) == 0 {
                self.dfs_cycle(
                    node,
                    &mut color,
                    &mut stack,
                    &mut reported,
                    root_id,
                    root_program,
                    modules,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_cycle(
        &mut self,
        node: &(Scope, String),
        color: &mut HashMap<(Scope, String), u8>,
        stack: &mut Vec<(Scope, String)>,
        reported: &mut HashSet<String>,
        _root_id: usize,
        _root_program: &Program,
        _modules: &[LoadedModule],
    ) {
        color.insert(node.clone(), 1);
        stack.push(node.clone());
        if let Some(callees_set) = self.call_edges.get(node) {
            let mut callees: Vec<(Scope, String)> = callees_set.iter().cloned().collect();
            callees.sort_by(|a, b| {
                let la = self.fn_metas.get(a).map(|m| m.line).unwrap_or(0);
                let lb = self.fn_metas.get(b).map(|m| m.line).unwrap_or(0);
                la.cmp(&lb).then_with(|| a.1.cmp(&b.1))
            });
            for next in callees {
                match color.get(&next).copied().unwrap_or(0) {
                    0 => {
                        self.dfs_cycle(
                            &next,
                            color,
                            stack,
                            reported,
                            _root_id,
                            _root_program,
                            _modules,
                        );
                    }
                    1 => {
                        let start = stack.iter().position(|n| *n == next).unwrap_or(0);
                        let mut chain: Vec<String> =
                            stack[start..].iter().map(|(_, n)| n.clone()).collect();
                        chain.push(next.1.clone());
                        let chain_str = chain.join(" -> ");
                        if reported.insert(chain_str.clone()) {
                            let line = self.fn_metas.get(&next).map(|m| m.line).unwrap_or(1);
                            self.push_err(
                                line,
                                None,
                                format!(
                                    "E_DRIVER_RECURSION: обнаружен статический цикл вызовов при forbid_recursion = true: {chain_str}"
                                ),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        stack.pop();
        color.insert(node.clone(), 2);
    }
}

fn pat_has_float(pat: &MatchPat) -> bool {
    match pat {
        MatchPat::Float(_) => true,
        MatchPat::Or(alts) | MatchPat::Tuple(alts) => alts.iter().any(pat_has_float),
        MatchPat::List { prefix, .. } => prefix.iter().any(pat_has_float),
        MatchPat::Variant { args, .. } => args.iter().any(pat_has_float),
        MatchPat::Struct { fields, .. } => fields.iter().any(|(_, p)| pat_has_float(p)),
        _ => false,
    }
}
