//! Вывод эффективных ограничений обобщённых параметров (`inferred_fn_bounds`)
//! по телам функций и методов `impl` с распространением до неподвижной точки
//! вдоль обобщённых вызовов (К-05).

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::types::Type;

use super::{Infer, ROOT_MODULE_ID, Scope};

const BOUND_ORDER: &[&str] = &[
    "Clone",
    "Copy",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Debug",
    "Show",
    "Display",
    "AocCmp",
    "Send",
    "Sync",
];

fn sort_and_simplify_bounds(set: &BTreeSet<String>) -> Vec<String> {
    let has_ord = set.contains("Ord");
    let has_eq = set.contains("Eq") || has_ord;
    let has_partial_ord = set.contains("PartialOrd") || has_ord;
    let mut out = Vec::new();
    for &b in BOUND_ORDER {
        if !set.contains(b) {
            continue;
        }
        if b == "PartialEq" && (has_eq || has_partial_ord) {
            continue;
        }
        if b == "Eq" && has_ord {
            continue;
        }
        if b == "PartialOrd" && has_ord {
            continue;
        }
        out.push(b.to_string());
    }
    for b in set {
        if !BOUND_ORDER.contains(&b.as_str()) {
            out.push(b.clone());
        }
    }
    out
}

/// Собирает имена обобщённых параметров типа (`Type::Generic(name)`), на которые
/// распространяется ограничение значения типа `ty` (не заходя под сырые указатели и `fn`).
pub(super) fn collect_generics_for_bound(
    ty: &Type,
    allowed: Option<&HashSet<String>>,
    out: &mut BTreeSet<String>,
) {
    match ty {
        Type::Generic(name) => {
            if allowed.is_none_or(|a| a.contains(name)) {
                out.insert(name.clone());
            }
        }
        Type::List(t)
        | Type::Set(t)
        | Type::Opt(t)
        | Type::Array { elem: t, .. }
        | Type::Slice { elem: t, .. } => collect_generics_for_bound(t, allowed, out),
        Type::Dict(k, v) | Type::Result(k, v) => {
            collect_generics_for_bound(k, allowed, out);
            collect_generics_for_bound(v, allowed, out);
        }
        Type::Tuple(ts) => {
            for t in ts {
                collect_generics_for_bound(t, allowed, out);
            }
        }
        Type::Struct { args, .. } | Type::Enum { args, .. } => {
            for a in args {
                collect_generics_for_bound(a, allowed, out);
            }
        }
        _ => {}
    }
}

struct GenericFnItem<'a> {
    body_scope: Scope,
    fn_key: (Scope, String),
    gen_params: HashSet<String>,
    declared_bounds: HashMap<String, Vec<String>>,
    body: &'a [Stmt],
}

impl<'a> Infer<'a> {
    pub(super) fn body_scope_for_fn_key(key: &(Scope, String)) -> Scope {
        match &key.0 {
            Scope::Common => Scope::Fn {
                section: SectionKind::Common,
                name: key.1.clone(),
            },
            Scope::Part(sec) => Scope::Fn {
                section: *sec,
                name: key.1.clone(),
            },
            Scope::Module(module_id) => Scope::ModFn {
                module_id: *module_id,
                name: key.1.clone(),
            },
            other => other.clone(),
        }
    }

    pub(super) fn infer_generic_fn_bounds(&mut self) {
        let mut items: Vec<GenericFnItem<'a>> = Vec::new();
        self.collect_generic_fn_items(ROOT_MODULE_ID, self.program, &mut items);
        for m in self.modules {
            self.collect_generic_fn_items(m.id, &m.program, &mut items);
        }
        if items.is_empty() {
            return;
        }

        // Карта: body_scope -> generic_param -> множество выведенных ограничений.
        let mut inferred: HashMap<Scope, HashMap<String, BTreeSet<String>>> = HashMap::new();
        // Карта: body_scope -> generic_param -> множество объявленных ограничений.
        let mut declared: HashMap<Scope, HashMap<String, BTreeSet<String>>> = HashMap::new();
        let mut params_by_scope: HashMap<Scope, HashSet<String>> = HashMap::new();

        for item in &items {
            params_by_scope.insert(item.body_scope.clone(), item.gen_params.clone());
            let dec_entry = declared.entry(item.body_scope.clone()).or_default();
            for (g, bs) in &item.declared_bounds {
                dec_entry
                    .entry(g.clone())
                    .or_default()
                    .extend(bs.iter().cloned());
            }
            let inf_entry = inferred.entry(item.body_scope.clone()).or_default();

            // Если возвращаемый тип функции содержит T, значение будет возвращено по значению (clone из &T).
            if let Some(finfo) = self.functions.get(&item.fn_key) {
                let ret_ty = self.table.resolve(&finfo.ret);
                Self::add_bound_for_type(&ret_ty, "Clone", &item.gen_params, inf_entry);
            }

            // Прямой анализ тела функции/метода.
            self.walk_stmts_for_bounds(item.body, &item.gen_params, inf_entry);
        }

        // Неподвижная точка: распространяем ограничения (объявленные ∪ выведенные) вдоль обобщённых вызовов.
        let edges: Vec<(Scope, Scope, String, Type)> = self
            .generic_call_edges
            .iter()
            .map(|(caller, callee, gname, arg_ty)| {
                (
                    caller.clone(),
                    callee.clone(),
                    gname.clone(),
                    self.table.resolve(arg_ty),
                )
            })
            .collect();

        loop {
            let mut changed = false;
            for (caller, callee, callee_param, arg_ty) in &edges {
                let Some(caller_gens) = params_by_scope.get(caller) else {
                    continue;
                };
                let mut callee_bounds: BTreeSet<String> = BTreeSet::new();
                if let Some(m) = declared.get(callee)
                    && let Some(bs) = m.get(callee_param)
                {
                    callee_bounds.extend(bs.iter().cloned());
                }
                if let Some(m) = inferred.get(callee)
                    && let Some(bs) = m.get(callee_param)
                {
                    callee_bounds.extend(bs.iter().cloned());
                }
                if callee_bounds.is_empty() {
                    continue;
                }
                let mut target_gens = BTreeSet::new();
                collect_generics_for_bound(arg_ty, Some(caller_gens), &mut target_gens);
                if target_gens.is_empty() {
                    continue;
                }
                let caller_map = inferred.entry(caller.clone()).or_default();
                for tg in target_gens {
                    let slot = caller_map.entry(tg).or_default();
                    for b in &callee_bounds {
                        if slot.insert(b.clone()) {
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        for (scope, param_map) in inferred {
            let mut finalized = HashMap::new();
            for (gname, bset) in param_map {
                let sorted = sort_and_simplify_bounds(&bset);
                if !sorted.is_empty() {
                    finalized.insert(gname, sorted);
                }
            }
            if !finalized.is_empty() {
                self.inferred_fn_bounds.insert(scope, finalized);
            }
        }
    }

    fn collect_generic_fn_items(
        &self,
        module_id: usize,
        program: &'a Program,
        out: &mut Vec<GenericFnItem<'a>>,
    ) {
        if module_id == ROOT_MODULE_ID {
            for section in &program.sections {
                if section.kind == SectionKind::Const {
                    continue;
                }
                for stmt in &section.body {
                    if self.skipped_dup_fn_stmt_ids.contains(&stmt.id) {
                        continue;
                    }
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let fn_key = (Scope::from_section(section.kind), name.clone());
                        let Some(sig) = self.fn_sigs.get(&fn_key) else {
                            continue;
                        };
                        if sig.sig.generics.is_empty() {
                            continue;
                        }
                        let gen_params: HashSet<String> =
                            sig.sig.generics.iter().map(|g| g.name.clone()).collect();
                        let declared_bounds: HashMap<String, Vec<String>> = sig
                            .sig
                            .generics
                            .iter()
                            .map(|g| (g.name.clone(), g.bounds.clone()))
                            .collect();
                        out.push(GenericFnItem {
                            body_scope: Scope::Fn {
                                section: section.kind,
                                name: name.clone(),
                            },
                            fn_key,
                            gen_params,
                            declared_bounds,
                            body,
                        });
                    }
                }
            }
        }

        let env_types = self.module_envs.get(&module_id).map(|e| &e.imported_types);
        for item in &program.items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if self.skipped_dup_fn_stmt_ids.contains(&stmt.id) {
                        continue;
                    }
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let fn_key = (Scope::Module(module_id), name.clone());
                        let Some(sig) = self.fn_sigs.get(&fn_key) else {
                            continue;
                        };
                        if sig.sig.generics.is_empty() {
                            continue;
                        }
                        let gen_params: HashSet<String> =
                            sig.sig.generics.iter().map(|g| g.name.clone()).collect();
                        let declared_bounds: HashMap<String, Vec<String>> = sig
                            .sig
                            .generics
                            .iter()
                            .map(|g| (g.name.clone(), g.bounds.clone()))
                            .collect();
                        out.push(GenericFnItem {
                            body_scope: Scope::ModFn {
                                module_id,
                                name: name.clone(),
                            },
                            fn_key,
                            gen_params,
                            declared_bounds,
                            body,
                        });
                    }
                }
                TopItem::Impl(imp) => {
                    let Some(env_types) = env_types else {
                        continue;
                    };
                    let id = match env_types.get(&imp.target) {
                        Some(super::TypeEntry::Struct(id)) | Some(super::TypeEntry::Enum(id)) => {
                            *id
                        }
                        _ => continue,
                    };
                    let mut base_generics: Vec<GenericParam> = imp.generics.clone();
                    if imp.type_args.is_empty() {
                        let type_gens: Vec<GenericParam> = self
                            .struct_defs
                            .get(&id)
                            .map(|s| s.generics.clone())
                            .or_else(|| self.enum_defs.get(&id).map(|e| e.generics.clone()))
                            .unwrap_or_default();
                        for g in type_gens {
                            if !base_generics.iter().any(|x| x.name == g.name) {
                                base_generics.push(g);
                            }
                        }
                    }
                    for (_, m_stmt) in &imp.methods {
                        if self.skipped_dup_fn_stmt_ids.contains(&m_stmt.id) {
                            continue;
                        }
                        if let StmtKind::FnDef {
                            name: mname, body, ..
                        } = &m_stmt.kind
                        {
                            let internal = format!("__impl_{id}_{mname}");
                            let fn_key = (Scope::Module(module_id), internal.clone());
                            let mut gen_params: HashSet<String> =
                                base_generics.iter().map(|g| g.name.clone()).collect();
                            let mut declared_bounds: HashMap<String, Vec<String>> = HashMap::new();
                            for g in &base_generics {
                                declared_bounds
                                    .entry(g.name.clone())
                                    .or_default()
                                    .extend(g.bounds.iter().cloned());
                            }
                            if let Some(sig) = self.fn_sigs.get(&fn_key) {
                                for g in &sig.sig.generics {
                                    gen_params.insert(g.name.clone());
                                    declared_bounds
                                        .entry(g.name.clone())
                                        .or_default()
                                        .extend(g.bounds.iter().cloned());
                                }
                            }
                            if gen_params.is_empty() {
                                continue;
                            }
                            out.push(GenericFnItem {
                                body_scope: Scope::ModFn {
                                    module_id,
                                    name: internal,
                                },
                                fn_key,
                                gen_params,
                                declared_bounds,
                                body,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn resolved_expr_ty(&self, expr: &Expr) -> Type {
        self.expr_types
            .get(&expr.id)
            .map(|t| self.table.resolve(t))
            .unwrap_or(Type::Error)
    }

    fn add_bound_for_type(
        ty: &Type,
        bound: &str,
        gen_params: &HashSet<String>,
        out: &mut HashMap<String, BTreeSet<String>>,
    ) {
        let mut gens = BTreeSet::new();
        collect_generics_for_bound(ty, Some(gen_params), &mut gens);
        for g in gens {
            out.entry(g).or_default().insert(bound.to_string());
        }
    }

    fn walk_stmts_for_bounds(
        &self,
        stmts: &[Stmt],
        gen_params: &HashSet<String>,
        out: &mut HashMap<String, BTreeSet<String>>,
    ) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Pass | StmtKind::Break | StmtKind::Continue => {}
                StmtKind::Expr(e) | StmtKind::Assert(e) => {
                    self.walk_expr_for_bounds(e, gen_params, out);
                }
                StmtKind::Return(opt) => {
                    if let Some(e) = opt {
                        let ty = self.resolved_expr_ty(e);
                        Self::add_bound_for_type(&ty, "Clone", gen_params, out);
                        self.walk_expr_for_bounds(e, gen_params, out);
                    }
                }
                StmtKind::Assign { targets, value } => {
                    let ty = self.resolved_expr_ty(value);
                    Self::add_bound_for_type(&ty, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(value, gen_params, out);
                    for t in targets {
                        self.walk_expr_for_bounds(t, gen_params, out);
                    }
                }
                StmtKind::TypedAssign { value, .. } => {
                    let ty = self.resolved_expr_ty(value);
                    Self::add_bound_for_type(&ty, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(value, gen_params, out);
                }
                StmtKind::AugAssign { target, value, .. } => {
                    let ty = self.resolved_expr_ty(value);
                    Self::add_bound_for_type(&ty, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(target, gen_params, out);
                    self.walk_expr_for_bounds(value, gen_params, out);
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        match cond {
                            Cond::Expr(e) | Cond::Let { value: e, .. } => {
                                self.walk_expr_for_bounds(e, gen_params, out);
                            }
                        }
                        self.walk_stmts_for_bounds(body, gen_params, out);
                    }
                    if let Some(else_body) = otherwise {
                        self.walk_stmts_for_bounds(else_body, gen_params, out);
                    }
                }
                StmtKind::While { cond, body } => {
                    match cond {
                        Cond::Expr(e) | Cond::Let { value: e, .. } => {
                            self.walk_expr_for_bounds(e, gen_params, out);
                        }
                    }
                    self.walk_stmts_for_bounds(body, gen_params, out);
                }
                StmtKind::For { iter, body, .. } => {
                    self.walk_expr_for_bounds(iter, gen_params, out);
                    self.walk_stmts_for_bounds(body, gen_params, out);
                }
                StmtKind::Match { subject, arms } => {
                    let sub_ty = self.resolved_expr_ty(subject);
                    if arms.iter().any(|a| pat_needs_eq(&a.pat)) {
                        Self::add_bound_for_type(&sub_ty, "PartialEq", gen_params, out);
                    }
                    self.walk_expr_for_bounds(subject, gen_params, out);
                    for arm in arms {
                        if let Some(g) = &arm.guard {
                            self.walk_expr_for_bounds(g, gen_params, out);
                        }
                        self.walk_stmts_for_bounds(&arm.body, gen_params, out);
                    }
                }
                StmtKind::Unsafe { body } => {
                    self.walk_stmts_for_bounds(body, gen_params, out);
                }
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    self.walk_stmts_for_bounds(body, gen_params, out);
                    if let Some(eb) = otherwise {
                        self.walk_stmts_for_bounds(eb, gen_params, out);
                    }
                }
                StmtKind::FnDef { .. } => {}
            }
        }
    }

    fn walk_expr_for_bounds(
        &self,
        expr: &Expr,
        gen_params: &HashSet<String>,
        out: &mut HashMap<String, BTreeSet<String>>,
    ) {
        if let Some(low) = self.lowered.get(&expr.id) {
            self.walk_expr_for_bounds(low, gen_params, out);
            return;
        }
        match &expr.kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Name(_)
            | ExprKind::Path(_)
            | ExprKind::It
            | ExprKind::MacroCall { .. } => {}
            ExprKind::StructLit { fields, .. } => {
                for (_, val) in fields {
                    let vty = self.resolved_expr_ty(val);
                    Self::add_bound_for_type(&vty, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(val, gen_params, out);
                }
            }
            ExprKind::Attr { recv, .. } => {
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(recv, gen_params, out);
            }
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                for it in items {
                    let ity = self.resolved_expr_ty(it);
                    Self::add_bound_for_type(&ity, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(it, gen_params, out);
                }
            }
            ExprKind::Set(items) => {
                for it in items {
                    let ity = self.resolved_expr_ty(it);
                    Self::add_bound_for_type(&ity, "Clone", gen_params, out);
                    Self::add_bound_for_type(&ity, "Ord", gen_params, out);
                    self.walk_expr_for_bounds(it, gen_params, out);
                }
            }
            ExprKind::Dict(entries) => {
                for (k, v) in entries {
                    let kty = self.resolved_expr_ty(k);
                    let vty = self.resolved_expr_ty(v);
                    Self::add_bound_for_type(&kty, "Clone", gen_params, out);
                    Self::add_bound_for_type(&kty, "Ord", gen_params, out);
                    Self::add_bound_for_type(&vty, "Clone", gen_params, out);
                    self.walk_expr_for_bounds(k, gen_params, out);
                    self.walk_expr_for_bounds(v, gen_params, out);
                }
            }
            ExprKind::TemplateArg {
                ordinary: operand, ..
            }
            | ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Try(operand)
            | ExprKind::Await(operand)
            | ExprKind::Cast { expr: operand, .. } => {
                self.walk_expr_for_bounds(operand, gen_params, out);
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(
                    op,
                    BinOp::Exclude | BinOp::Intersect | BinOp::Union | BinOp::SymDiff
                ) {
                    let lty = self.resolved_expr_ty(lhs);
                    if let Type::List(elem) | Type::Set(elem) = lty {
                        Self::add_bound_for_type(&elem, "Ord", gen_params, out);
                        Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                    }
                } else if matches!(op, BinOp::Concat) {
                    let lty = self.resolved_expr_ty(lhs);
                    if let Type::List(elem) = lty {
                        Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                    }
                }
                self.walk_expr_for_bounds(lhs, gen_params, out);
                self.walk_expr_for_bounds(rhs, gen_params, out);
            }
            ExprKind::Compare { first, rest } => {
                let mut left_ty = self.resolved_expr_ty(first);
                self.walk_expr_for_bounds(first, gen_params, out);
                for (op, rhs) in rest {
                    let right_ty = self.resolved_expr_ty(rhs);
                    match op {
                        CmpOp::Eq | CmpOp::Ne => {
                            Self::add_bound_for_type(&left_ty, "PartialEq", gen_params, out);
                            Self::add_bound_for_type(&right_ty, "PartialEq", gen_params, out);
                        }
                        CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge => {
                            Self::add_bound_for_type(&left_ty, "PartialOrd", gen_params, out);
                            Self::add_bound_for_type(&right_ty, "PartialOrd", gen_params, out);
                        }
                        CmpOp::In | CmpOp::NotIn => match &right_ty {
                            Type::List(elem) => {
                                Self::add_bound_for_type(elem, "PartialEq", gen_params, out);
                            }
                            Type::Set(elem) => {
                                Self::add_bound_for_type(elem, "Ord", gen_params, out);
                            }
                            Type::Dict(k, _) => {
                                Self::add_bound_for_type(k, "Ord", gen_params, out);
                            }
                            _ => {}
                        },
                    }
                    self.walk_expr_for_bounds(rhs, gen_params, out);
                    left_ty = right_ty;
                }
            }
            ExprKind::Boolean { operands, .. } => {
                for op in operands {
                    self.walk_expr_for_bounds(op, gen_params, out);
                }
            }
            ExprKind::Index { recv, index } => {
                let rty = self.resolved_expr_ty(recv);
                if let Type::Dict(k, _) = &rty {
                    Self::add_bound_for_type(k, "Ord", gen_params, out);
                    Self::add_bound_for_type(k, "Debug", gen_params, out);
                }
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(recv, gen_params, out);
                self.walk_expr_for_bounds(index, gen_params, out);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                let rty = self.resolved_expr_ty(recv);
                if let Type::Dict(k, _) = &rty {
                    Self::add_bound_for_type(k, "Ord", gen_params, out);
                }
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(recv, gen_params, out);
                self.walk_expr_for_bounds(index, gen_params, out);
                self.walk_expr_for_bounds(default, gen_params, out);
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(recv, gen_params, out);
                if let Some(e) = start {
                    self.walk_expr_for_bounds(e, gen_params, out);
                }
                if let Some(e) = stop {
                    self.walk_expr_for_bounds(e, gen_params, out);
                }
                if let Some(e) = step {
                    self.walk_expr_for_bounds(e, gen_params, out);
                }
            }
            ExprKind::Range { start, stop, .. }
            | ExprKind::Coalesce {
                lhs: start,
                rhs: stop,
            } => {
                if matches!(expr.kind, ExprKind::Coalesce { .. }) {
                    let res_ty = self.resolved_expr_ty(expr);
                    Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                }
                self.walk_expr_for_bounds(start, gen_params, out);
                self.walk_expr_for_bounds(stop, gen_params, out);
            }
            ExprKind::Pipe { lhs, rhs, .. } => {
                self.walk_expr_for_bounds(lhs, gen_params, out);
                self.walk_expr_for_bounds(rhs, gen_params, out);
            }
            ExprKind::PipeBind(pb) => {
                self.walk_expr_for_bounds(&pb.input, gen_params, out);
                self.walk_expr_for_bounds(&pb.body, gen_params, out);
            }
            ExprKind::Lambda { body, .. } => {
                // Замыкания захватывают внешние значения по копии.
                let body_ty = self.resolved_expr_ty(body);
                Self::add_bound_for_type(&body_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(body, gen_params, out);
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(cond, gen_params, out);
                self.walk_expr_for_bounds(then, gen_params, out);
                self.walk_expr_for_bounds(otherwise, gen_params, out);
            }
            ExprKind::Match { subject, arms } => {
                let sub_ty = self.resolved_expr_ty(subject);
                if arms.iter().any(|a| pat_needs_eq(&a.pat)) {
                    Self::add_bound_for_type(&sub_ty, "PartialEq", gen_params, out);
                }
                let res_ty = self.resolved_expr_ty(expr);
                Self::add_bound_for_type(&res_ty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(subject, gen_params, out);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        self.walk_expr_for_bounds(g, gen_params, out);
                    }
                    self.walk_expr_for_bounds(&arm.body, gen_params, out);
                }
            }
            ExprKind::Comprehension {
                expr: body,
                clauses,
            } => {
                let bty = self.resolved_expr_ty(body);
                Self::add_bound_for_type(&bty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(body, gen_params, out);
                for c in clauses {
                    self.walk_expr_for_bounds(&c.iter, gen_params, out);
                    if let Some(cond) = &c.cond {
                        self.walk_expr_for_bounds(cond, gen_params, out);
                    }
                }
            }
            ExprKind::SetComp {
                expr: body,
                clauses,
            } => {
                let bty = self.resolved_expr_ty(body);
                Self::add_bound_for_type(&bty, "Clone", gen_params, out);
                Self::add_bound_for_type(&bty, "Ord", gen_params, out);
                self.walk_expr_for_bounds(body, gen_params, out);
                for c in clauses {
                    self.walk_expr_for_bounds(&c.iter, gen_params, out);
                    if let Some(cond) = &c.cond {
                        self.walk_expr_for_bounds(cond, gen_params, out);
                    }
                }
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                let kty = self.resolved_expr_ty(key);
                let vty = self.resolved_expr_ty(value);
                Self::add_bound_for_type(&kty, "Clone", gen_params, out);
                Self::add_bound_for_type(&kty, "Ord", gen_params, out);
                Self::add_bound_for_type(&vty, "Clone", gen_params, out);
                self.walk_expr_for_bounds(key, gen_params, out);
                self.walk_expr_for_bounds(value, gen_params, out);
                for c in clauses {
                    self.walk_expr_for_bounds(&c.iter, gen_params, out);
                    if let Some(cond) = &c.cond {
                        self.walk_expr_for_bounds(cond, gen_params, out);
                    }
                }
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                self.walk_stmts_for_bounds(stmts, gen_params, out);
                if let Some(r) = result {
                    self.walk_expr_for_bounds(r, gen_params, out);
                }
            }
            ExprKind::Call { func, args } => {
                self.collect_call_bounds(func, args, gen_params, out);
                self.walk_expr_for_bounds(func, gen_params, out);
                for a in args {
                    self.walk_expr_for_bounds(&a.value, gen_params, out);
                }
            }
            ExprKind::Method { recv, name, args } => {
                self.collect_method_bounds(recv, name, args, gen_params, out);
                self.walk_expr_for_bounds(recv, gen_params, out);
                for a in args {
                    self.walk_expr_for_bounds(&a.value, gen_params, out);
                }
            }
        }
    }

    fn collect_call_bounds(
        &self,
        func: &Expr,
        args: &[Arg],
        gen_params: &HashSet<String>,
        out: &mut HashMap<String, BTreeSet<String>>,
    ) {
        // Конструктор варианта enum-кортежа (напр. `SomeEnum::V(x)`) сохраняет аргумент по значению -> Clone.
        if matches!(
            self.resolved_refs.get(&func.id),
            Some(super::ResolvedRef::EnumVariant { .. })
        ) {
            for a in args {
                let aty = self.resolved_expr_ty(&a.value);
                Self::add_bound_for_type(&aty, "Clone", gen_params, out);
            }
            return;
        }
        let builtin_name: Option<&str> = match self.resolved_refs.get(&func.id) {
            Some(super::ResolvedRef::Builtin(b)) => Some(b.as_str()),
            None => match &func.kind {
                ExprKind::Name(n) => Some(n.as_str()),
                _ => None,
            },
            _ => None,
        };
        let Some(bname) = builtin_name else {
            return;
        };
        let pos_args: Vec<&Expr> = args
            .iter()
            .filter(|a| a.name.is_none())
            .map(|a| &a.value)
            .collect();
        let key_ret_ty = || -> Option<Type> {
            args.iter()
                .find(|a| a.name.as_deref() == Some("key"))
                .and_then(|ka| match self.resolved_expr_ty(&ka.value) {
                    Type::Func { ret, .. } => Some(*ret),
                    _ => None,
                })
        };
        match bname {
            "print" | "str" => {
                for a in &pos_args {
                    let aty = self.resolved_expr_ty(a);
                    Self::add_bound_for_type(&aty, "Show", gen_params, out);
                }
            }
            "dbg" => {
                for a in &pos_args {
                    let aty = self.resolved_expr_ty(a);
                    Self::add_bound_for_type(&aty, "Show", gen_params, out);
                    Self::add_bound_for_type(&aty, "Debug", gen_params, out);
                    Self::add_bound_for_type(&aty, "Clone", gen_params, out);
                }
            }
            "sorted" | "sorted!" | "median" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                    if let Some(kty) = key_ret_ty() {
                        Self::add_bound_for_type(&kty, "AocCmp", gen_params, out);
                    } else {
                        Self::add_bound_for_type(&elem, "AocCmp", gen_params, out);
                    }
                }
            }
            "min" | "max" => {
                if pos_args.len() == 1 {
                    if let Some(elem) = seq_elem_type(&self.resolved_expr_ty(pos_args[0])) {
                        Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                        if let Some(kty) = key_ret_ty() {
                            Self::add_bound_for_type(&kty, "AocCmp", gen_params, out);
                        } else {
                            Self::add_bound_for_type(&elem, "AocCmp", gen_params, out);
                        }
                    }
                } else {
                    for a in &pos_args {
                        let aty = self.resolved_expr_ty(a);
                        Self::add_bound_for_type(&aty, "Clone", gen_params, out);
                        Self::add_bound_for_type(&aty, "AocCmp", gen_params, out);
                    }
                }
            }
            "clamp" => {
                for a in &pos_args {
                    let aty = self.resolved_expr_ty(a);
                    Self::add_bound_for_type(&aty, "PartialOrd", gen_params, out);
                    Self::add_bound_for_type(&aty, "Clone", gen_params, out);
                }
            }
            "set" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "Ord", gen_params, out);
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                }
            }
            "unique" | "count_by" | "most_common" | "least_common" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "Ord", gen_params, out);
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                    Self::add_bound_for_type(&elem, "AocCmp", gen_params, out);
                }
            }
            "group_by" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                    if let Some(kty) = key_ret_ty() {
                        Self::add_bound_for_type(&kty, "Ord", gen_params, out);
                        Self::add_bound_for_type(&kty, "Clone", gen_params, out);
                    } else if pos_args.len() >= 2
                        && let Type::Func { ret, .. } = self.resolved_expr_ty(pos_args[1])
                    {
                        Self::add_bound_for_type(&ret, "Ord", gen_params, out);
                        Self::add_bound_for_type(&ret, "Clone", gen_params, out);
                    } else {
                        Self::add_bound_for_type(&elem, "Ord", gen_params, out);
                    }
                }
            }
            "bsearch" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "AocCmp", gen_params, out);
                }
            }
            "path" | "dijkstra_path" | "astar" => {
                if let Some(a0) = pos_args.first() {
                    let node_ty = self.resolved_expr_ty(a0);
                    Self::add_bound_for_type(&node_ty, "Eq", gen_params, out);
                    Self::add_bound_for_type(&node_ty, "Hash", gen_params, out);
                    Self::add_bound_for_type(&node_ty, "Clone", gen_params, out);
                }
            }
            "fixpoint" => {
                if let Some(a0) = pos_args.first() {
                    let node_ty = self.resolved_expr_ty(a0);
                    Self::add_bound_for_type(&node_ty, "PartialEq", gen_params, out);
                    Self::add_bound_for_type(&node_ty, "Clone", gen_params, out);
                }
            }
            "bfs" | "dfs" | "dijkstra" | "dijkstra_best" | "count_paths" | "cycle" => {
                if let Some(a0) = pos_args.first() {
                    let node_ty = self.resolved_expr_ty(a0);
                    Self::add_bound_for_type(&node_ty, "Ord", gen_params, out);
                    Self::add_bound_for_type(&node_ty, "Clone", gen_params, out);
                    if bname == "cycle" {
                        Self::add_bound_for_type(&node_ty, "AocCmp", gen_params, out);
                    }
                }
            }
            "bfs_multi" | "components" | "toposort" | "max_clique" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "Ord", gen_params, out);
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                }
            }
            "graph" | "digraph" | "wgraph" | "wdigraph" => {
                if let Some(a0) = pos_args.first()
                    && let Some(Type::Tuple(parts)) = seq_elem_type(&self.resolved_expr_ty(a0))
                    && let Some(v) = parts.first()
                {
                    Self::add_bound_for_type(v, "Ord", gen_params, out);
                    Self::add_bound_for_type(v, "Clone", gen_params, out);
                }
            }
            "rle" => {
                if let Some(a0) = pos_args.first()
                    && let Some(elem) = seq_elem_type(&self.resolved_expr_ty(a0))
                {
                    Self::add_bound_for_type(&elem, "PartialEq", gen_params, out);
                    Self::add_bound_for_type(&elem, "Clone", gen_params, out);
                }
            }
            "list" | "reversed" | "flatten" | "take" | "drop" | "windows" | "chunks" | "zip"
            | "pairs" | "triples" | "permutations" | "combinations" | "comb_rep" | "product"
            | "choices" | "subsets" | "all_pairs" | "transpose" | "enumerate" | "repeat"
            | "rotate" | "roll" | "rotate_to" | "roll_to" | "repeat_to" | "period"
            | "period_len" => {
                for a in &pos_args {
                    let aty = self.resolved_expr_ty(a);
                    Self::add_bound_for_type(&aty, "Clone", gen_params, out);
                    if matches!(bname, "rotate_to" | "roll_to" | "period" | "period_len")
                        && let Some(elem) = seq_elem_type(&aty)
                    {
                        Self::add_bound_for_type(&elem, "PartialEq", gen_params, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn collect_method_bounds(
        &self,
        recv: &Expr,
        name: &str,
        args: &[Arg],
        gen_params: &HashSet<String>,
        out: &mut HashMap<String, BTreeSet<String>>,
    ) {
        let rty = self.resolved_expr_ty(recv);
        let key_ret_ty = || -> Option<Type> {
            args.iter()
                .find(|a| a.name.as_deref() == Some("key"))
                .and_then(|ka| match self.resolved_expr_ty(&ka.value) {
                    Type::Func { ret, .. } => Some(*ret),
                    _ => None,
                })
        };
        match (&rty, name) {
            (Type::List(elem), "append" | "push" | "insert" | "extend") => {
                Self::add_bound_for_type(elem, "Clone", gen_params, out);
            }
            (
                Type::List(elem),
                "remove" | "index" | "count" | "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!"
                | "period" | "period_len",
            ) => {
                Self::add_bound_for_type(elem, "PartialEq", gen_params, out);
                if matches!(name, "rotate_to" | "roll_to" | "period") {
                    Self::add_bound_for_type(elem, "Clone", gen_params, out);
                }
            }
            (Type::List(elem) | Type::Set(elem), "sort" | "sorted" | "sorted!" | "min" | "max") => {
                if name != "sort" {
                    Self::add_bound_for_type(elem, "Clone", gen_params, out);
                }
                if let Some(kty) = key_ret_ty() {
                    Self::add_bound_for_type(&kty, "AocCmp", gen_params, out);
                } else {
                    Self::add_bound_for_type(elem, "AocCmp", gen_params, out);
                }
            }
            (Type::List(elem) | Type::Set(elem), "unique" | "count_by") => {
                Self::add_bound_for_type(elem, "Ord", gen_params, out);
                Self::add_bound_for_type(elem, "Clone", gen_params, out);
            }
            (Type::List(elem) | Type::Set(elem), "group_by") => {
                Self::add_bound_for_type(elem, "Clone", gen_params, out);
                if let Some(kty) = key_ret_ty() {
                    Self::add_bound_for_type(&kty, "Ord", gen_params, out);
                    Self::add_bound_for_type(&kty, "Clone", gen_params, out);
                } else if let Some(a0) = args.first()
                    && let Type::Func { ret, .. } = self.resolved_expr_ty(&a0.value)
                {
                    Self::add_bound_for_type(&ret, "Ord", gen_params, out);
                    Self::add_bound_for_type(&ret, "Clone", gen_params, out);
                } else {
                    Self::add_bound_for_type(elem, "Ord", gen_params, out);
                }
            }
            (Type::List(elem) | Type::Set(elem), "rle") => {
                Self::add_bound_for_type(elem, "PartialEq", gen_params, out);
                Self::add_bound_for_type(elem, "Clone", gen_params, out);
            }
            (Type::List(elem) | Type::Set(elem), "join") => {
                Self::add_bound_for_type(elem, "Show", gen_params, out);
            }
            (Type::List(elem), "bsearch") => {
                Self::add_bound_for_type(elem, "AocCmp", gen_params, out);
            }
            (
                Type::List(elem),
                "copy" | "clone" | "reversed" | "filter" | "take" | "drop" | "windows" | "chunks"
                | "partition" | "rotate" | "roll" | "repeat_to" | "flatten" | "enumerate",
            ) => {
                Self::add_bound_for_type(elem, "Clone", gen_params, out);
            }
            (Type::Set(elem), _) => {
                Self::add_bound_for_type(elem, "Ord", gen_params, out);
                if matches!(
                    name,
                    "add"
                        | "insert"
                        | "union"
                        | "intersection"
                        | "difference"
                        | "sym_diff"
                        | "copy"
                        | "clone"
                        | "filter"
                        | "partition"
                ) {
                    Self::add_bound_for_type(elem, "Clone", gen_params, out);
                }
            }
            (Type::Dict(k, v), _) => {
                Self::add_bound_for_type(k, "Ord", gen_params, out);
                if matches!(
                    name,
                    "keys"
                        | "items"
                        | "copy"
                        | "clone"
                        | "set"
                        | "insert"
                        | "setdefault"
                        | "update"
                ) {
                    Self::add_bound_for_type(k, "Clone", gen_params, out);
                }
                if matches!(
                    name,
                    "get"
                        | "pop"
                        | "values"
                        | "items"
                        | "copy"
                        | "clone"
                        | "set"
                        | "insert"
                        | "setdefault"
                        | "update"
                ) {
                    Self::add_bound_for_type(v, "Clone", gen_params, out);
                }
            }
            (Type::Opt(inner), "unwrap_or") => {
                Self::add_bound_for_type(inner, "Clone", gen_params, out);
            }
            (Type::Result(ok, err), "unwrap" | "unwrap_or") => {
                Self::add_bound_for_type(ok, "Clone", gen_params, out);
                Self::add_bound_for_type(err, "Debug", gen_params, out);
            }
            (Type::Ptr { inner, .. }, "as_ref") | (Type::NonNull(inner), "as_ref" | "as_mut") => {
                Self::add_bound_for_type(inner, "Clone", gen_params, out);
            }
            (_, "clone" | "copy") => {
                Self::add_bound_for_type(&rty, "Clone", gen_params, out);
            }
            _ => {}
        }
    }
}

fn seq_elem_type(ty: &Type) -> Option<Type> {
    match ty {
        Type::List(t)
        | Type::Set(t)
        | Type::Array { elem: t, .. }
        | Type::Slice { elem: t, .. } => Some((**t).clone()),
        Type::Dict(k, _) => Some((**k).clone()),
        _ => None,
    }
}

fn pat_needs_eq(pat: &MatchPat) -> bool {
    match pat {
        MatchPat::Wild | MatchPat::Name(_) | MatchPat::Null | MatchPat::Parse { .. } => false,
        MatchPat::Int(_)
        | MatchPat::Float(_)
        | MatchPat::Str(_)
        | MatchPat::Bool(_)
        | MatchPat::Range { .. } => true,
        MatchPat::Tuple(ps) | MatchPat::Or(ps) => ps.iter().any(pat_needs_eq),
        MatchPat::List { prefix, rest } => {
            prefix.iter().any(pat_needs_eq) || rest.as_deref().is_some_and(pat_needs_eq)
        }
        MatchPat::Variant { args, .. } => args.iter().any(pat_needs_eq),
        MatchPat::Struct { fields, .. } => fields.iter().any(|(_, p)| pat_needs_eq(p)),
    }
}
