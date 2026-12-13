//! Вывод типов и понижение конвейеров (`|>`, `|?>`, `|>>`, `|?>>`), ключевого слова `it`
//! и единого разрешения функций/методов (UFCS) в функциональных аргументах.

use super::*;
use crate::infer::collections::plural;

/// Внутреннее имя источника привязки `it` для `PipeBind` (без `#`, чтобы `common_reads`
/// не принимал его за общую переменную `AocCommon`).
pub(super) const PIPE_VAR_SOURCE: &str = "__pipe_λ";

/// Максимальное число синтетических `Expr::id`, выделяемых на один узел исходного AST.
pub(super) const SYNTH_STRIDE: usize = 16;

/// Ищет максимальный `Expr::id` в программе для детерминированной выдачи синтетических ID.
pub(super) fn max_expr_id_in_program(program: &Program) -> usize {
    let mut max_id = 0usize;
    for section in &program.sections {
        walk_stmts_max_id(&section.body, &mut max_id);
    }
    for item in &program.items {
        match item {
            TopItem::Const(c) => walk_expr_max_id(&c.value, &mut max_id),
            TopItem::Fn { stmt, .. } => walk_stmts_max_id(std::slice::from_ref(stmt), &mut max_id),
            TopItem::Impl(imp) => {
                for (_, m_stmt) in &imp.methods {
                    walk_stmts_max_id(std::slice::from_ref(m_stmt), &mut max_id);
                }
            }
            TopItem::Struct(_)
            | TopItem::Union(_)
            | TopItem::Bitfield(_)
            | TopItem::Enum(_)
            | TopItem::TypeAlias(_)
            | TopItem::Extern(_)
            | TopItem::When(_) => {}
            TopItem::Test(t) => walk_stmts_max_id(&t.body, &mut max_id),
        }
    }
    max_id
}

pub(super) fn max_expr_id_in_modules(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
) -> usize {
    let mut max_id = max_expr_id_in_program(program);
    for m in modules {
        max_id = max_id.max(max_expr_id_in_program(&m.program));
    }
    max_id
}

fn walk_stmts_max_id(stmts: &[Stmt], max_id: &mut usize) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    walk_expr_max_id(t, max_id);
                }
                walk_expr_max_id(value, max_id);
            }
            StmtKind::TypedAssign { value, .. } => walk_expr_max_id(value, max_id),
            StmtKind::AugAssign { target, value, .. } => {
                walk_expr_max_id(target, max_id);
                walk_expr_max_id(value, max_id);
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => walk_expr_max_id(e, max_id),
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    walk_expr_max_id(cond.expr(), max_id);
                    walk_stmts_max_id(body, max_id);
                }
                if let Some(body) = otherwise {
                    walk_stmts_max_id(body, max_id);
                }
            }
            StmtKind::Match { subject, arms } => {
                walk_expr_max_id(subject, max_id);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        walk_expr_max_id(g, max_id);
                    }
                    walk_stmts_max_id(&arm.body, max_id);
                }
            }
            StmtKind::While { cond, body } => {
                walk_expr_max_id(cond.expr(), max_id);
                walk_stmts_max_id(body, max_id);
            }
            StmtKind::For { iter, body, .. } => {
                walk_expr_max_id(iter, max_id);
                walk_stmts_max_id(body, max_id);
            }
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                walk_stmts_max_id(body, max_id)
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                walk_stmts_max_id(body, max_id);
                if let Some(alt) = otherwise {
                    walk_stmts_max_id(alt, max_id);
                }
            }
            StmtKind::Return(val) => {
                if let Some(e) = val {
                    walk_expr_max_id(e, max_id);
                }
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
}

fn walk_expr_max_id(expr: &Expr, max_id: &mut usize) {
    if expr.id > *max_id {
        *max_id = expr.id;
    }
    expr.kind
        .for_each_child(&mut |child| walk_expr_max_id(child, max_id));
}

fn match_pat_binds_name(pat: &MatchPat, target: &str) -> bool {
    match pat {
        MatchPat::Name(name) => name == target,
        MatchPat::Tuple(parts) | MatchPat::Or(parts) => {
            parts.iter().any(|p| match_pat_binds_name(p, target))
        }
        MatchPat::List { prefix, rest } => {
            prefix.iter().any(|p| match_pat_binds_name(p, target))
                || rest
                    .as_deref()
                    .is_some_and(|p| match_pat_binds_name(p, target))
        }
        MatchPat::Parse { inner, .. } => inner
            .as_deref()
            .is_some_and(|p| match_pat_binds_name(p, target)),
        MatchPat::Variant { args, .. } => args.iter().any(|p| match_pat_binds_name(p, target)),
        MatchPat::Struct { fields, .. } => {
            fields.iter().any(|(_, p)| match_pat_binds_name(p, target))
        }
        MatchPat::Wild
        | MatchPat::Int(_)
        | MatchPat::Float(_)
        | MatchPat::Bool(_)
        | MatchPat::Str(_)
        | MatchPat::Null
        | MatchPat::Range { .. } => false,
    }
}

fn pattern_binds_name(pat: &Pattern, target: &str) -> bool {
    match pat {
        Pattern::Wild => false,
        Pattern::Name(name) => name == target,
        Pattern::Tuple { parts, .. } => parts.iter().any(|p| pattern_binds_name(p, target)),
    }
}

fn target_expr_binds_name(expr: &Expr, target: &str) -> bool {
    match &expr.kind {
        ExprKind::It => target == "it",
        ExprKind::Name(n) => n == target,
        ExprKind::Tuple(parts) | ExprKind::List(parts) => {
            parts.iter().any(|p| target_expr_binds_name(p, target))
        }
        _ => false,
    }
}

fn contains_pipe_it_target(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::It | ExprKind::Name(_) => false,
        ExprKind::Tuple(parts) | ExprKind::List(parts) => parts.iter().any(contains_pipe_it_target),
        _ => contains_pipe_it(expr),
    }
}

fn stmt_shadows_it(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::Assign { targets, .. } => targets.iter().any(|t| target_expr_binds_name(t, "it")),
        StmtKind::TypedAssign { name, .. } => name == "it",
        StmtKind::FnDef { name, .. } => name == "it",
        _ => false,
    }
}

fn contains_pipe_it_stmts(stmts: &[Stmt]) -> (bool, bool) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                if contains_pipe_it(value) {
                    return (true, false);
                }
                for t in targets {
                    if contains_pipe_it_target(t) {
                        return (true, false);
                    }
                }
                if stmt_shadows_it(stmt) {
                    return (false, true);
                }
            }
            StmtKind::TypedAssign { value, .. } => {
                if contains_pipe_it(value) {
                    return (true, false);
                }
                if stmt_shadows_it(stmt) {
                    return (false, true);
                }
            }
            StmtKind::AugAssign { target, value, .. } => {
                if contains_pipe_it(target) || contains_pipe_it(value) {
                    return (true, false);
                }
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => {
                if contains_pipe_it(e) {
                    return (true, false);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    let cond_shadows = match cond {
                        Cond::Expr(e) => {
                            if contains_pipe_it(e) {
                                return (true, false);
                            }
                            false
                        }
                        Cond::Let { pattern, value } => {
                            if contains_pipe_it(value) {
                                return (true, false);
                            }
                            pattern_binds_name(pattern, "it")
                        }
                    };
                    if !cond_shadows && contains_pipe_it_stmts(body).0 {
                        return (true, false);
                    }
                }
                if let Some(body) = otherwise
                    && contains_pipe_it_stmts(body).0
                {
                    return (true, false);
                }
            }
            StmtKind::Match { subject, arms } => {
                if contains_pipe_it(subject) {
                    return (true, false);
                }
                for arm in arms {
                    if !match_pat_binds_name(&arm.pat, "it")
                        && (arm.guard.as_ref().is_some_and(contains_pipe_it)
                            || contains_pipe_it_stmts(&arm.body).0)
                    {
                        return (true, false);
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let cond_shadows = match cond {
                    Cond::Expr(e) => {
                        if contains_pipe_it(e) {
                            return (true, false);
                        }
                        false
                    }
                    Cond::Let { pattern, value } => {
                        if contains_pipe_it(value) {
                            return (true, false);
                        }
                        pattern_binds_name(pattern, "it")
                    }
                };
                if !cond_shadows && contains_pipe_it_stmts(body).0 {
                    return (true, false);
                }
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                if contains_pipe_it(iter) {
                    return (true, false);
                }
                if !pattern_binds_name(pattern, "it") && contains_pipe_it_stmts(body).0 {
                    return (true, false);
                }
            }
            StmtKind::Unsafe { body } => {
                if contains_pipe_it_stmts(body).0 {
                    return (true, false);
                }
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                if contains_pipe_it_stmts(body).0
                    || otherwise
                        .as_deref()
                        .is_some_and(|b| contains_pipe_it_stmts(b).0)
                {
                    return (true, false);
                }
            }
            StmtKind::FnDef { name, params, body } => {
                if name != "it"
                    && !params.iter().any(|p| p == "it")
                    && contains_pipe_it_stmts(body).0
                {
                    return (true, false);
                }
                if name == "it" {
                    return (false, true);
                }
            }
            StmtKind::Return(val) => {
                if val.as_ref().is_some_and(contains_pipe_it) {
                    return (true, false);
                }
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
    (false, false)
}

/// Содержит ли выражение `it` на текущем уровне конвейера (не заходя в правую часть вложенных `|>`,
/// и уважая лексическое затенение параметрами лямбд, включений и ветвей `match`).
pub(super) fn contains_pipe_it(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::It => true,
        ExprKind::Name(n) if n == "it" => true,
        ExprKind::Pipe { lhs, .. } => contains_pipe_it(lhs),
        ExprKind::PipeBind(pb) => contains_pipe_it(&pb.input),
        ExprKind::Lambda { params, body } => {
            !params.iter().any(|p| p == "it") && contains_pipe_it(body)
        }
        ExprKind::Match { subject, arms } => {
            if contains_pipe_it(subject) {
                return true;
            }
            arms.iter().any(|arm| {
                !match_pat_binds_name(&arm.pat, "it")
                    && (arm.guard.as_ref().is_some_and(contains_pipe_it)
                        || contains_pipe_it(&arm.body))
            })
        }
        ExprKind::Comprehension {
            expr: item,
            clauses,
        }
        | ExprKind::SetComp {
            expr: item,
            clauses,
        } => {
            for clause in clauses {
                if contains_pipe_it(&clause.iter) {
                    return true;
                }
                if pattern_binds_name(&clause.pattern, "it") {
                    return false;
                }
                if clause.cond.as_ref().is_some_and(contains_pipe_it) {
                    return true;
                }
            }
            contains_pipe_it(item)
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            for clause in clauses {
                if contains_pipe_it(&clause.iter) {
                    return true;
                }
                if pattern_binds_name(&clause.pattern, "it") {
                    return false;
                }
                if clause.cond.as_ref().is_some_and(contains_pipe_it) {
                    return true;
                }
            }
            contains_pipe_it(key) || contains_pipe_it(value)
        }
        ExprKind::DoBlock { stmts, result }
        | ExprKind::UnsafeBlock { stmts, result }
        | ExprKind::AsyncBlock { stmts, result, .. } => {
            let (found, shadowed) = contains_pipe_it_stmts(stmts);
            found || (!shadowed && result.as_deref().is_some_and(contains_pipe_it))
        }
        _ => {
            let mut found = false;
            expr.kind.for_each_child(&mut |child| {
                if !found && contains_pipe_it(child) {
                    found = true;
                }
            });
            found
        }
    }
}

/// Заменяет все незатенённые вхождения `it` на текущем уровне конвейера (входя в `Pipe.lhs`,
/// но не в `Pipe.rhs`) на `ExprKind::Name(var_name)`, сохраняя исходные `id`, `line`, `col`.
pub(super) fn replace_pipe_it(expr: &Expr, var_name: &str) -> Expr {
    let kind = match &expr.kind {
        ExprKind::It => ExprKind::Name(var_name.to_string()),
        ExprKind::Name(n) if n == "it" => ExprKind::Name(var_name.to_string()),
        ExprKind::Pipe {
            op,
            lhs,
            rhs,
            rhs_paren,
        } => ExprKind::Pipe {
            op: *op,
            lhs: Box::new(replace_pipe_it(lhs, var_name)),
            rhs: rhs.clone(),
            rhs_paren: *rhs_paren,
        },
        ExprKind::PipeBind(pb) => ExprKind::PipeBind(Box::new(PipeBind {
            input: replace_pipe_it(&pb.input, var_name),
            optional: pb.optional,
            var: pb.var.clone(),
            internal: pb.internal.clone(),
            body: pb.body.clone(),
        })),
        ExprKind::TemplateArg {
            literal,
            ordinary,
            error,
        } => ExprKind::TemplateArg {
            literal: literal.clone(),
            ordinary: Box::new(replace_pipe_it(ordinary, var_name)),
            error: error.clone(),
        },
        ExprKind::Unary { op, operand } => ExprKind::Unary {
            op: *op,
            operand: Box::new(replace_pipe_it(operand, var_name)),
        },
        ExprKind::Not(operand) => ExprKind::Not(Box::new(replace_pipe_it(operand, var_name))),
        ExprKind::Unwrap(operand) => ExprKind::Unwrap(Box::new(replace_pipe_it(operand, var_name))),
        ExprKind::Try(operand) => ExprKind::Try(Box::new(replace_pipe_it(operand, var_name))),
        ExprKind::Await(operand) => ExprKind::Await(Box::new(replace_pipe_it(operand, var_name))),
        ExprKind::Cast { expr, ty } => ExprKind::Cast {
            expr: Box::new(replace_pipe_it(expr, var_name)),
            ty: ty.clone(),
        },
        ExprKind::StructLit { path, fields } => ExprKind::StructLit {
            path: path.clone(),
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), replace_pipe_it(v, var_name)))
                .collect(),
        },
        ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary {
            op: *op,
            lhs: Box::new(replace_pipe_it(lhs, var_name)),
            rhs: Box::new(replace_pipe_it(rhs, var_name)),
        },
        ExprKind::Coalesce { lhs, rhs } => ExprKind::Coalesce {
            lhs: Box::new(replace_pipe_it(lhs, var_name)),
            rhs: Box::new(replace_pipe_it(rhs, var_name)),
        },
        ExprKind::Range {
            start,
            stop,
            inclusive,
        } => ExprKind::Range {
            start: Box::new(replace_pipe_it(start, var_name)),
            stop: Box::new(replace_pipe_it(stop, var_name)),
            inclusive: *inclusive,
        },
        ExprKind::Compare { first, rest } => ExprKind::Compare {
            first: Box::new(replace_pipe_it(first, var_name)),
            rest: rest
                .iter()
                .map(|(op, e)| (*op, replace_pipe_it(e, var_name)))
                .collect(),
        },
        ExprKind::Boolean { op, operands } => ExprKind::Boolean {
            op: *op,
            operands: operands
                .iter()
                .map(|e| replace_pipe_it(e, var_name))
                .collect(),
        },
        ExprKind::Call { func, args } => ExprKind::Call {
            func: Box::new(replace_pipe_it(func, var_name)),
            args: args
                .iter()
                .map(|a| Arg {
                    name: a.name.clone(),
                    value: replace_pipe_it(&a.value, var_name),
                })
                .collect(),
        },
        ExprKind::Method { recv, name, args } => ExprKind::Method {
            recv: Box::new(replace_pipe_it(recv, var_name)),
            name: name.clone(),
            args: args
                .iter()
                .map(|a| Arg {
                    name: a.name.clone(),
                    value: replace_pipe_it(&a.value, var_name),
                })
                .collect(),
        },
        ExprKind::Attr { recv, name } => ExprKind::Attr {
            recv: Box::new(replace_pipe_it(recv, var_name)),
            name: name.clone(),
        },
        ExprKind::Index { recv, index } => ExprKind::Index {
            recv: Box::new(replace_pipe_it(recv, var_name)),
            index: Box::new(replace_pipe_it(index, var_name)),
        },
        ExprKind::IndexDefault {
            recv,
            index,
            default,
        } => ExprKind::IndexDefault {
            recv: Box::new(replace_pipe_it(recv, var_name)),
            index: Box::new(replace_pipe_it(index, var_name)),
            default: Box::new(replace_pipe_it(default, var_name)),
        },
        ExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => ExprKind::Slice {
            recv: Box::new(replace_pipe_it(recv, var_name)),
            start: start
                .as_ref()
                .map(|e| Box::new(replace_pipe_it(e, var_name))),
            stop: stop
                .as_ref()
                .map(|e| Box::new(replace_pipe_it(e, var_name))),
            step: step
                .as_ref()
                .map(|e| Box::new(replace_pipe_it(e, var_name))),
        },
        ExprKind::Tuple(items) => {
            ExprKind::Tuple(items.iter().map(|e| replace_pipe_it(e, var_name)).collect())
        }
        ExprKind::List(items) => {
            ExprKind::List(items.iter().map(|e| replace_pipe_it(e, var_name)).collect())
        }
        ExprKind::Set(items) => {
            ExprKind::Set(items.iter().map(|e| replace_pipe_it(e, var_name)).collect())
        }
        ExprKind::Dict(pairs) => ExprKind::Dict(
            pairs
                .iter()
                .map(|(k, v)| (replace_pipe_it(k, var_name), replace_pipe_it(v, var_name)))
                .collect(),
        ),
        ExprKind::Lambda { params, body } => ExprKind::Lambda {
            params: params.clone(),
            body: if params.iter().any(|p| p == "it") {
                body.clone()
            } else {
                Box::new(replace_pipe_it(body, var_name))
            },
        },
        ExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => ExprKind::IfExp {
            cond: Box::new(replace_pipe_it(cond, var_name)),
            then: Box::new(replace_pipe_it(then, var_name)),
            otherwise: Box::new(replace_pipe_it(otherwise, var_name)),
        },
        ExprKind::Match { subject, arms } => ExprKind::Match {
            subject: Box::new(replace_pipe_it(subject, var_name)),
            arms: arms
                .iter()
                .map(|arm| {
                    if match_pat_binds_name(&arm.pat, "it") {
                        arm.clone()
                    } else {
                        MatchExprArm {
                            line: arm.line,
                            pat: arm.pat.clone(),
                            guard: arm.guard.as_ref().map(|g| replace_pipe_it(g, var_name)),
                            body: replace_pipe_it(&arm.body, var_name),
                        }
                    }
                })
                .collect(),
        },
        ExprKind::Comprehension {
            expr: item,
            clauses,
        } => {
            let mut shadowed = false;
            let new_clauses = clauses
                .iter()
                .map(|c| {
                    if shadowed {
                        return c.clone();
                    }
                    let iter = replace_pipe_it(&c.iter, var_name);
                    if pattern_binds_name(&c.pattern, "it") {
                        shadowed = true;
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.clone(),
                        }
                    } else {
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.as_ref().map(|g| replace_pipe_it(g, var_name)),
                        }
                    }
                })
                .collect();
            ExprKind::Comprehension {
                expr: if shadowed {
                    item.clone()
                } else {
                    Box::new(replace_pipe_it(item, var_name))
                },
                clauses: new_clauses,
            }
        }
        ExprKind::SetComp {
            expr: item,
            clauses,
        } => {
            let mut shadowed = false;
            let new_clauses = clauses
                .iter()
                .map(|c| {
                    if shadowed {
                        return c.clone();
                    }
                    let iter = replace_pipe_it(&c.iter, var_name);
                    if pattern_binds_name(&c.pattern, "it") {
                        shadowed = true;
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.clone(),
                        }
                    } else {
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.as_ref().map(|g| replace_pipe_it(g, var_name)),
                        }
                    }
                })
                .collect();
            ExprKind::SetComp {
                expr: if shadowed {
                    item.clone()
                } else {
                    Box::new(replace_pipe_it(item, var_name))
                },
                clauses: new_clauses,
            }
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            let mut shadowed = false;
            let new_clauses = clauses
                .iter()
                .map(|c| {
                    if shadowed {
                        return c.clone();
                    }
                    let iter = replace_pipe_it(&c.iter, var_name);
                    if pattern_binds_name(&c.pattern, "it") {
                        shadowed = true;
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.clone(),
                        }
                    } else {
                        CompClause {
                            pattern: c.pattern.clone(),
                            iter,
                            cond: c.cond.as_ref().map(|g| replace_pipe_it(g, var_name)),
                        }
                    }
                })
                .collect();
            ExprKind::DictComp {
                key: if shadowed {
                    key.clone()
                } else {
                    Box::new(replace_pipe_it(key, var_name))
                },
                value: if shadowed {
                    value.clone()
                } else {
                    Box::new(replace_pipe_it(value, var_name))
                },
                clauses: new_clauses,
            }
        }
        ExprKind::DoBlock { stmts, result } => {
            let (new_stmts, shadowed) = replace_pipe_it_stmts(stmts, var_name);
            ExprKind::DoBlock {
                stmts: new_stmts,
                result: if shadowed {
                    result.clone()
                } else {
                    result
                        .as_ref()
                        .map(|e| Box::new(replace_pipe_it(e, var_name)))
                },
            }
        }
        ExprKind::UnsafeBlock { stmts, result } => {
            let (new_stmts, shadowed) = replace_pipe_it_stmts(stmts, var_name);
            ExprKind::UnsafeBlock {
                stmts: new_stmts,
                result: if shadowed {
                    result.clone()
                } else {
                    result
                        .as_ref()
                        .map(|e| Box::new(replace_pipe_it(e, var_name)))
                },
            }
        }
        ExprKind::AsyncBlock {
            is_move,
            stmts,
            result,
        } => {
            let (new_stmts, shadowed) = replace_pipe_it_stmts(stmts, var_name);
            ExprKind::AsyncBlock {
                is_move: *is_move,
                stmts: new_stmts,
                result: if shadowed {
                    result.clone()
                } else {
                    result
                        .as_ref()
                        .map(|e| Box::new(replace_pipe_it(e, var_name)))
                },
            }
        }
        ExprKind::MacroCall { .. }
        | ExprKind::Int { .. }
        | ExprKind::Float(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Null
        | ExprKind::Path(_)
        | ExprKind::Name(_) => expr.kind.clone(),
    };
    Expr {
        id: expr.id,
        line: expr.line,
        col: expr.col,
        kind,
    }
}

fn replace_pipe_it_target(expr: &Expr, var_name: &str) -> Expr {
    let kind = match &expr.kind {
        ExprKind::It | ExprKind::Name(_) => expr.kind.clone(),
        ExprKind::Tuple(parts) => ExprKind::Tuple(
            parts
                .iter()
                .map(|p| replace_pipe_it_target(p, var_name))
                .collect(),
        ),
        ExprKind::List(parts) => ExprKind::List(
            parts
                .iter()
                .map(|p| replace_pipe_it_target(p, var_name))
                .collect(),
        ),
        _ => return replace_pipe_it(expr, var_name),
    };
    Expr {
        id: expr.id,
        line: expr.line,
        col: expr.col,
        kind,
    }
}

fn replace_pipe_it_stmts(stmts: &[Stmt], var_name: &str) -> (Vec<Stmt>, bool) {
    let mut shadowed = false;
    let mut new_stmts = Vec::with_capacity(stmts.len());
    for s in stmts {
        if shadowed {
            new_stmts.push(s.clone());
        } else {
            let replaced = replace_pipe_it_stmt(s, var_name);
            if stmt_shadows_it(s) {
                shadowed = true;
            }
            new_stmts.push(replaced);
        }
    }
    (new_stmts, shadowed)
}

fn replace_pipe_it_cond(cond: &Cond, var_name: &str) -> Cond {
    match cond {
        Cond::Expr(e) => Cond::Expr(replace_pipe_it(e, var_name)),
        Cond::Let { pattern, value } => Cond::Let {
            pattern: pattern.clone(),
            value: replace_pipe_it(value, var_name),
        },
    }
}

fn replace_pipe_it_stmt(stmt: &Stmt, var_name: &str) -> Stmt {
    let kind = match &stmt.kind {
        StmtKind::Assign { targets, value } => StmtKind::Assign {
            targets: targets
                .iter()
                .map(|t| replace_pipe_it_target(t, var_name))
                .collect(),
            value: replace_pipe_it(value, var_name),
        },
        StmtKind::TypedAssign {
            name,
            is_let,
            ty,
            value,
        } => StmtKind::TypedAssign {
            name: name.clone(),
            is_let: *is_let,
            ty: ty.clone(),
            value: replace_pipe_it(value, var_name),
        },
        StmtKind::AugAssign { target, op, value } => StmtKind::AugAssign {
            target: replace_pipe_it(target, var_name),
            op: *op,
            value: replace_pipe_it(value, var_name),
        },
        StmtKind::Expr(e) => StmtKind::Expr(replace_pipe_it(e, var_name)),
        StmtKind::Assert(e) => StmtKind::Assert(replace_pipe_it(e, var_name)),
        StmtKind::Return(opt) => {
            StmtKind::Return(opt.as_ref().map(|e| replace_pipe_it(e, var_name)))
        }
        StmtKind::If { arms, otherwise } => StmtKind::If {
            arms: arms
                .iter()
                .map(|(c, body)| {
                    let cond = replace_pipe_it_cond(c, var_name);
                    let cond_shadows =
                        matches!(c, Cond::Let { pattern, .. } if pattern_binds_name(pattern, "it"));
                    let new_body = if cond_shadows {
                        body.clone()
                    } else {
                        replace_pipe_it_stmts(body, var_name).0
                    };
                    (cond, new_body)
                })
                .collect(),
            otherwise: otherwise
                .as_ref()
                .map(|body| replace_pipe_it_stmts(body, var_name).0),
        },
        StmtKind::Match { subject, arms } => StmtKind::Match {
            subject: replace_pipe_it(subject, var_name),
            arms: arms
                .iter()
                .map(|arm| {
                    if match_pat_binds_name(&arm.pat, "it") {
                        arm.clone()
                    } else {
                        MatchStmtArm {
                            line: arm.line,
                            pat: arm.pat.clone(),
                            guard: arm.guard.as_ref().map(|g| replace_pipe_it(g, var_name)),
                            body: replace_pipe_it_stmts(&arm.body, var_name).0,
                        }
                    }
                })
                .collect(),
        },
        StmtKind::While { cond, body } => {
            let new_cond = replace_pipe_it_cond(cond, var_name);
            let cond_shadows =
                matches!(cond, Cond::Let { pattern, .. } if pattern_binds_name(pattern, "it"));
            StmtKind::While {
                cond: new_cond,
                body: if cond_shadows {
                    body.clone()
                } else {
                    replace_pipe_it_stmts(body, var_name).0
                },
            }
        }
        StmtKind::For {
            pattern,
            iter,
            body,
        } => StmtKind::For {
            pattern: pattern.clone(),
            iter: replace_pipe_it(iter, var_name),
            body: if pattern_binds_name(pattern, "it") {
                body.clone()
            } else {
                replace_pipe_it_stmts(body, var_name).0
            },
        },
        StmtKind::FnDef { name, params, body } => StmtKind::FnDef {
            name: name.clone(),
            params: params.clone(),
            body: if name == "it" || params.iter().any(|p| p == "it") {
                body.clone()
            } else {
                replace_pipe_it_stmts(body, var_name).0
            },
        },
        StmtKind::Unsafe { body } => StmtKind::Unsafe {
            body: replace_pipe_it_stmts(body, var_name).0,
        },
        StmtKind::When {
            is_cfg,
            cond,
            body,
            otherwise,
        } => StmtKind::When {
            is_cfg: *is_cfg,
            cond: cond.clone(),
            body: replace_pipe_it_stmts(body, var_name).0,
            otherwise: otherwise
                .as_ref()
                .map(|b| replace_pipe_it_stmts(b, var_name).0),
        },
        StmtKind::Break | StmtKind::Continue | StmtKind::Pass => stmt.kind.clone(),
    };
    Stmt {
        id: stmt.id,
        line: stmt.line,
        kind,
    }
}

/// Есть ли у типа поле (атрибут без скобок) с указанным именем.
fn has_attr_for_type(ty: &Type, name: &str) -> bool {
    match ty {
        Type::Grid => matches!(name, "w" | "h" | "rows" | "cols"),
        Type::Bits => matches!(name, "empty"),
        Type::AABox(2) => matches!(
            name,
            "lo" | "hi"
                | "size"
                | "left"
                | "top"
                | "right"
                | "bottom"
                | "w"
                | "h"
                | "area"
                | "perimeter"
                | "cells"
                | "center"
                | "empty"
        ),
        Type::AABox(3) => matches!(
            name,
            "lo" | "hi" | "size" | "volume" | "surface" | "cells" | "center" | "empty"
        ),
        Type::Segment(_) => matches!(name, "a" | "b" | "dir" | "mid" | "len" | "len2"),
        Type::Ray(_) => matches!(name, "origin" | "dir"),
        Type::Line(_) => matches!(name, "a" | "dir"),
        Type::Ball(2) => matches!(name, "center" | "r" | "area" | "perimeter"),
        Type::Ball(3) => matches!(name, "center" | "r" | "volume" | "surface"),
        _ => false,
    }
}

/// Известное имя поля (атрибута) одного из встроенных типов языка.
fn is_known_attr_name(name: &str) -> bool {
    matches!(
        name,
        "w" | "h"
            | "rows"
            | "cols"
            | "lo"
            | "hi"
            | "size"
            | "left"
            | "top"
            | "right"
            | "bottom"
            | "area"
            | "perimeter"
            | "cells"
            | "center"
            | "empty"
            | "volume"
            | "surface"
            | "a"
            | "b"
            | "dir"
            | "mid"
            | "len"
            | "len2"
            | "origin"
            | "r"
    )
}

/// Встроенная константа-значение (не функция).
fn is_builtin_constant(name: &str) -> bool {
    matches!(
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
}

/// Связанный метод в шаге конвейера или коллбэке (`"".join`, `sep.join`, `g.find!`, `"".join[:2]`).
struct BoundMethodStep {
    target: Expr,
    method_name: String,
    attr_line: u32,
    attr_col: u32,
    outer_steps: Vec<PostfixStep>,
}

/// Есть ли у типа метод с указанным именем (с учётом числа дополнительных аргументов).
fn has_method_for_type(ty: &Type, name: &str, extra_args: usize) -> bool {
    // `find`, `any`, `all`, `count` без доп. аргументов — свободные функции масок,
    // кроме нульарных методов `Bits.count()` и `Bits.any()`.
    if extra_args == 0
        && matches!(name, "find" | "any" | "all" | "count")
        && !matches!(ty, Type::Bits)
    {
        return false;
    }
    match ty {
        Type::Str => matches!(
            name,
            "lines"
                | "nums"
                | "blocks"
                | "words"
                | "split"
                | "int"
                | "float"
                | "strip"
                | "replace"
                | "upper"
                | "lower"
                | "starts"
                | "ends"
                | "find"
                | "join"
                | "chars"
                | "parse"
                | "scan"
                | "matches"
                | "rotate"
                | "roll"
                | "rotate!"
                | "roll!"
                | "rotate_to"
                | "roll_to"
                | "rotate_to!"
                | "roll_to!"
                | "repeat_to"
                | "period"
                | "period_len"
                | "code"
        ),
        Type::Char => name == "code",
        Type::Int => name == "chr",
        Type::List(item) => {
            if name == "nums" {
                return matches!(**item, Type::Str | Type::Var(_));
            }
            matches!(
                name,
                "append"
                    | "extend"
                    | "pop"
                    | "insert"
                    | "remove"
                    | "index"
                    | "count"
                    | "sort"
                    | "sorted"
                    | "sorted!"
                    | "reverse"
                    | "rotate"
                    | "roll"
                    | "rotate!"
                    | "roll!"
                    | "rotate_to"
                    | "roll_to"
                    | "rotate_to!"
                    | "roll_to!"
                    | "repeat_to"
                    | "period"
                    | "period_len"
                    | "map"
                    | "filter"
                    | "reduce"
                    | "windows"
                    | "chunks"
                    | "take"
                    | "drop"
                    | "enumerate"
                    | "indices"
                    | "flat_map"
                    | "filter_map"
                    | "find"
                    | "fold"
                    | "scan"
                    | "partition"
                    | "rle"
                    | "any"
                    | "all"
                    | "count_if"
                    | "count_distinct_by"
                    | "to_set"
                    | "to_list"
                    | "join"
            )
        }
        Type::Dict(_, _) => matches!(
            name,
            "get" | "keys" | "values" | "items" | "pop" | "update" | "most_common" | "least_common"
        ),
        Type::Set(item) => {
            if name == "nums" {
                return matches!(**item, Type::Str | Type::Var(_));
            }
            matches!(
                name,
                "add"
                    | "discard"
                    | "remove"
                    | "extend"
                    | "count"
                    | "sorted"
                    | "map"
                    | "filter"
                    | "reduce"
                    | "windows"
                    | "chunks"
                    | "take"
                    | "drop"
                    | "enumerate"
                    | "flat_map"
                    | "filter_map"
                    | "find"
                    | "fold"
                    | "scan"
                    | "partition"
                    | "rle"
                    | "any"
                    | "all"
                    | "count_if"
                    | "count_distinct_by"
                    | "to_set"
                    | "to_list"
                    | "join"
            )
        }
        Type::Grid => matches!(
            name,
            "find"
                | "find_all"
                | "only"
                | "get"
                | "count"
                | "neighbors"
                | "show"
                | "rotate"
                | "flip"
                | "transpose"
                | "bfs"
                | "bfs_multi"
                | "dijkstra"
                | "path"
                | "regions"
        ),
        Type::RectIndex => matches!(name, "any" | "count"),
        Type::Bits => matches!(
            name,
            "with_bit"
                | "without_bit"
                | "flip_bit"
                | "get"
                | "contains"
                | "count"
                | "any"
                | "overlaps"
                | "invert"
                | "first"
                | "last"
                | "bits"
                | "max_at"
                | "min_at"
                | "sum_at"
        ),
        Type::VisScene => super::vis::is_vis_scene_method(name),
        Type::AABox(_) => matches!(
            name,
            "resize" | "shift" | "contains" | "overlaps" | "intersects" | "intersect" | "corners"
        ),
        Type::Segment(2) => matches!(
            name,
            "at" | "contains"
                | "project"
                | "dist"
                | "perp_at"
                | "lattice_points"
                | "intersects"
                | "intersect"
        ),
        Type::Segment(3) => matches!(name, "at" | "contains" | "project" | "dist"),
        Type::Ray(2) | Type::Line(2) => matches!(
            name,
            "at" | "contains" | "project" | "dist" | "perp_at" | "intersects" | "intersect"
        ),
        Type::Ray(3) | Type::Line(3) => matches!(name, "at" | "contains" | "project" | "dist"),
        Type::Ball(2) => matches!(
            name,
            "contains" | "tangents_from" | "tangent_lines" | "intersects" | "intersect"
        ),
        Type::Ball(3) => matches!(name, "contains" | "intersects"),
        _ => false,
    }
}

/// Единственный шаг постфиксной цепочки (от корня кнаружи).
#[derive(Clone)]
enum PostfixStep {
    Unwrap {
        id: usize,
        line: u32,
        col: u32,
    },
    Index {
        id: usize,
        line: u32,
        col: u32,
        index: Expr,
    },
    IndexDefault {
        id: usize,
        line: u32,
        col: u32,
        index: Expr,
        default: Expr,
    },
    Slice {
        id: usize,
        line: u32,
        col: u32,
        start: Option<Box<Expr>>,
        stop: Option<Box<Expr>>,
        step: Option<Box<Expr>>,
    },
    Attr {
        id: usize,
        line: u32,
        col: u32,
        name: String,
    },
    Method {
        id: usize,
        line: u32,
        col: u32,
        name: String,
        args: Vec<Arg>,
    },
}

/// Разбирает выражение на корневой узел и стек постфиксных обёрток (в порядке от внешнего к внутреннему).
fn peel_postfix(mut expr: &Expr) -> (&Expr, Vec<PostfixStep>) {
    let mut steps = Vec::new();
    loop {
        match &expr.kind {
            ExprKind::Unwrap(inner) => {
                steps.push(PostfixStep::Unwrap {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                });
                expr = inner;
            }
            ExprKind::Index { recv, index } => {
                steps.push(PostfixStep::Index {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                    index: (**index).clone(),
                });
                expr = recv;
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                steps.push(PostfixStep::IndexDefault {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                    index: (**index).clone(),
                    default: (**default).clone(),
                });
                expr = recv;
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                steps.push(PostfixStep::Slice {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                    start: start.clone(),
                    stop: stop.clone(),
                    step: step.clone(),
                });
                expr = recv;
            }
            ExprKind::Attr { recv, name } => {
                steps.push(PostfixStep::Attr {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                    name: name.clone(),
                });
                expr = recv;
            }
            ExprKind::Method { recv, name, args } => {
                steps.push(PostfixStep::Method {
                    id: expr.id,
                    line: expr.line,
                    col: expr.col,
                    name: name.clone(),
                    args: args.clone(),
                });
                expr = recv;
            }
            _ => break,
        }
    }
    (expr, steps)
}

fn rewrap_postfix(mut expr: Expr, steps: Vec<PostfixStep>) -> Expr {
    for step in steps.into_iter().rev() {
        expr = match step {
            PostfixStep::Unwrap { id, line, col } => Expr {
                id,
                line,
                col,
                kind: ExprKind::Unwrap(Box::new(expr)),
            },
            PostfixStep::Index {
                id,
                line,
                col,
                index,
            } => Expr {
                id,
                line,
                col,
                kind: ExprKind::Index {
                    recv: Box::new(expr),
                    index: Box::new(index),
                },
            },
            PostfixStep::IndexDefault {
                id,
                line,
                col,
                index,
                default,
            } => Expr {
                id,
                line,
                col,
                kind: ExprKind::IndexDefault {
                    recv: Box::new(expr),
                    index: Box::new(index),
                    default: Box::new(default),
                },
            },
            PostfixStep::Slice {
                id,
                line,
                col,
                start,
                stop,
                step,
            } => Expr {
                id,
                line,
                col,
                kind: ExprKind::Slice {
                    recv: Box::new(expr),
                    start,
                    stop,
                    step,
                },
            },
            PostfixStep::Attr {
                id,
                line,
                col,
                name,
            } => Expr {
                id,
                line,
                col,
                kind: ExprKind::Attr {
                    recv: Box::new(expr),
                    name,
                },
            },
            PostfixStep::Method {
                id,
                line,
                col,
                name,
                args,
            } => Expr {
                id,
                line,
                col,
                kind: ExprKind::Method {
                    recv: Box::new(expr),
                    name,
                    args,
                },
            },
        };
    }
    expr
}

impl<'a> Infer<'a> {
    pub(super) fn synth_id(&self, owner_id: usize, slot: usize) -> usize {
        debug_assert!(slot < SYNTH_STRIDE);
        self.synth_base + owner_id * SYNTH_STRIDE + slot
    }

    fn is_callable_hint(&self, scope: &Scope, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Lambda { .. } => true,
            ExprKind::Path(segs) => self.is_path_callable(scope, segs),
            ExprKind::Name(name) => {
                if let Some((_, _, vty)) = self.find_var(scope, name) {
                    return matches!(self.table.resolve_default(&vty), Type::Func { .. });
                }
                self.function_key(scope, name).is_some()
                    || self.resolve_builtin_name(scope, name).is_some()
            }
            _ => false,
        }
    }

    /// Проверяет, является ли аргумент частичным UFCS-шагом в одноаргументном функциональном слоте
    /// (например, `split(",")`, `parse("{int},{int}")`, `parse("{int}")!`, `take(3)`), а не
    /// готовым вызовом, возвращающим функцию (вроде `with_offset(3)`).
    fn is_partial_ufcs_call(&self, scope: &Scope, expr: &Expr) -> bool {
        let (root, steps) = peel_postfix(expr);
        if let ExprKind::Name(head) = &root.kind
            && matches!(steps.last(), Some(PostfixStep::Method { .. }))
        {
            if self.is_std_vis_namespace(scope, head) {
                return true;
            }
            if let Some((_, _, vty)) = self.find_var(scope, head)
                && self.table.resolve_default(&vty) == Type::VisScene
            {
                return true;
            }
        }
        let ExprKind::Call { func, args } = &root.kind else {
            return false;
        };
        let ExprKind::Name(fname) = &func.kind else {
            return false;
        };
        // Переменная-функция высшего порядка (`with_offset(3)`): обычный вызов, возвращающий функцию.
        if let Some((_, _, vty)) = self.find_var(scope, fname)
            && matches!(
                self.table.resolve_default(&vty),
                Type::Func { .. } | Type::Var(_)
            )
        {
            return false;
        }
        // Пользовательская `fn` с точным совпадением арности: обычный вызов (`make_adder(3)`).
        if let Some(key) = self.function_key(scope, fname)
            && self.functions[&key].params.len() == args.len()
        {
            return false;
        }
        true
    }

    /// Распознаёт ссылку на связанный метод `<target>.<method>` (возможно, с внешними постфиксами
    /// вроде `!`, `[:k]`, `.upper()`), чтобы передать значение конвейера или элемента аргументом:
    /// `digits(9, 8) |>> str |> "".join`, `chars |?>> g.find`, `rows.map(sep.join)`.
    fn try_extract_bound_method(
        &self,
        scope: &Scope,
        rhs: &Expr,
        recv_kind: Option<&Type>,
    ) -> Option<BoundMethodStep> {
        let (root, steps) = peel_postfix(rhs);
        let root_has_no_attrs = matches!(
            &root.kind,
            ExprKind::Name(head)
                if self.is_std_vis_namespace(scope, head)
                    || self
                        .find_var(scope, head)
                        .is_some_and(|(_, _, vty)| self.table.resolve_default(&vty) == Type::VisScene)
        );
        let bound_idx = steps.iter().rposition(|step| {
            matches!(
                step,
                PostfixStep::Attr { name, .. } if root_has_no_attrs || !is_known_attr_name(name)
            )
        })?;
        let PostfixStep::Attr {
            line: attr_line,
            col: attr_col,
            name: method_name,
            ..
        } = &steps[bound_idx]
        else {
            unreachable!();
        };
        let method_name = method_name.clone();
        let attr_line = *attr_line;
        let attr_col = *attr_col;

        // Если корень — голое имя, проверяем, что это не функция / встроенный вызов / UFCS-метод
        // левой части конвейера (например, `lines.foo` при отсутствии переменной `lines`).
        if let ExprKind::Name(head) = &root.kind {
            let is_value_root = self.find_var(scope, head).is_some()
                || is_builtin_constant(head)
                || self.is_std_vis_namespace(scope, head)
                || (bound_idx + 1 == steps.len()
                    && head == "Ray"
                    && method_name == "through"
                    && self.function_key(scope, "Ray").is_none());
            if !is_value_root {
                let is_callable_or_ufcs = self.function_key(scope, head).is_some()
                    || self.is_builtin_active(scope, head)
                    || recv_kind.is_some_and(|rk| {
                        has_attr_for_type(rk, head) || has_method_for_type(rk, head, 0)
                    });
                if is_callable_or_ufcs {
                    return None;
                }
            }
        }

        let mut outer_steps = steps;
        let mut tail = outer_steps.split_off(bound_idx);
        let inner_steps = tail.split_off(1);
        let target = rewrap_postfix(root.clone(), inner_steps);
        Some(BoundMethodStep {
            target,
            method_name,
            attr_line,
            attr_col,
            outer_steps,
        })
    }

    /// Строит пониженное выражение одного шага конвейера `recv_expr |> rhs`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_pipe_step(
        &mut self,
        scope: &Scope,
        owner_id: usize,
        slot_base: usize,
        recv_expr: Expr,
        recv_ty: &Type,
        rhs: &Expr,
        rhs_paren: bool,
        state: &FlowState,
    ) -> Expr {
        let line = rhs.line;
        let col = rhs.col;

        // 1. В шаге присутствует `it`: подставляем значение конвейера.
        if contains_pipe_it(rhs) {
            if let ExprKind::Name(vname) = &recv_expr.kind
                && (vname == PIPE_VAR_SOURCE
                    || vname.starts_with("__pipe_el_λ")
                    || vname.starts_with("__ufcs_λ"))
            {
                return replace_pipe_it(rhs, vname);
            }
            let internal = format!("{PIPE_VAR_SOURCE}#{owner_id}");
            let body = replace_pipe_it(rhs, PIPE_VAR_SOURCE);
            return Expr {
                id: self.synth_id(owner_id, slot_base),
                line,
                col,
                kind: ExprKind::PipeBind(Box::new(PipeBind {
                    input: recv_expr,
                    optional: false,
                    var: PIPE_VAR_SOURCE.to_string(),
                    internal,
                    body,
                })),
            };
        }

        // 2. Литеральная лямбда или бессубъектный `match`: вызов от 1 аргумента.
        if matches!(rhs.kind, ExprKind::Lambda { .. } | ExprKind::Match { .. }) {
            return Expr {
                id: self.synth_id(owner_id, slot_base),
                line,
                col,
                kind: ExprKind::Call {
                    func: Box::new(rhs.clone()),
                    args: vec![Arg {
                        name: None,
                        value: recv_expr,
                    }],
                },
            };
        }

        let recv_kind = self.resolved_fresh(line, recv_ty, Some(&recv_expr));

        // 3. Связанный метод `<target>.<method>` (например `"".join`, `sep.join`, `g.find!`, `"".join[:2]`):
        //    вычисляем левую часть строго до `<target>` (если `<target>` не чистый литерал и значение
        //    ещё не связано во временной переменной конвейера).
        if let Some(bound) = self.try_extract_bound_method(scope, rhs, Some(&recv_kind)) {
            if let ExprKind::Name(ns_name) = &bound.target.kind
                && self.is_std_vis_namespace(scope, ns_name)
            {
                let path_func = Expr {
                    id: self.synth_id(owner_id, slot_base + 1),
                    line: bound.target.line,
                    col: bound.target.col,
                    kind: ExprKind::Path(vec![ns_name.clone(), bound.method_name]),
                };
                let call = Expr {
                    id: self.synth_id(owner_id, slot_base),
                    line: bound.attr_line,
                    col: bound.attr_col,
                    kind: ExprKind::Call {
                        func: Box::new(path_func),
                        args: vec![Arg {
                            name: None,
                            value: recv_expr,
                        }],
                    },
                };
                return rewrap_postfix(call, bound.outer_steps);
            }
            let already_bound = matches!(
                &recv_expr.kind,
                ExprKind::Name(vname)
                    if vname == PIPE_VAR_SOURCE
                        || vname.starts_with("__pipe_el_λ")
                        || vname.starts_with("__ufcs_λ")
            );
            let target_is_pure_literal = matches!(
                bound.target.kind,
                ExprKind::Str(_)
                    | ExprKind::Int { .. }
                    | ExprKind::Float(_)
                    | ExprKind::Bool(_)
                    | ExprKind::Null
            );
            if already_bound || target_is_pure_literal {
                let method = Expr {
                    id: self.synth_id(owner_id, slot_base),
                    line: bound.attr_line,
                    col: bound.attr_col,
                    kind: ExprKind::Method {
                        recv: Box::new(bound.target),
                        name: bound.method_name,
                        args: vec![Arg {
                            name: None,
                            value: recv_expr,
                        }],
                    },
                };
                return rewrap_postfix(method, bound.outer_steps);
            }
            let internal = format!("{PIPE_VAR_SOURCE}#{owner_id}");
            let arg_var = Expr {
                id: self.synth_id(owner_id, slot_base + 1),
                line: bound.attr_line,
                col: bound.attr_col,
                kind: ExprKind::Name(PIPE_VAR_SOURCE.to_string()),
            };
            let method = Expr {
                id: self.synth_id(owner_id, slot_base + 2),
                line: bound.attr_line,
                col: bound.attr_col,
                kind: ExprKind::Method {
                    recv: Box::new(bound.target),
                    name: bound.method_name,
                    args: vec![Arg {
                        name: None,
                        value: arg_var,
                    }],
                },
            };
            let body = rewrap_postfix(method, bound.outer_steps);
            return Expr {
                id: self.synth_id(owner_id, slot_base),
                line,
                col,
                kind: ExprKind::PipeBind(Box::new(PipeBind {
                    input: recv_expr,
                    optional: false,
                    var: PIPE_VAR_SOURCE.to_string(),
                    internal,
                    body,
                })),
            };
        }

        // 4. Явно взятое в скобки выражение `(expr)`: вызов от 1 аргумента.
        if rhs_paren {
            return Expr {
                id: self.synth_id(owner_id, slot_base),
                line,
                col,
                kind: ExprKind::Call {
                    func: Box::new(rhs.clone()),
                    args: vec![Arg {
                        name: None,
                        value: recv_expr,
                    }],
                },
            };
        }

        // 5. Постфиксная цепочка от имени или вызова (`blocks`, `sorted(reverse=true)[:3]`, `parse("…")!`).
        let (root, mut steps) = peel_postfix(rhs);

        match &root.kind {
            ExprKind::Name(head) => {
                if self.is_std_vis_namespace(scope, head)
                    && let Some(PostfixStep::Method {
                        line: mline,
                        col: mcol,
                        name: mname,
                        args: margs,
                        ..
                    }) = steps.last().cloned()
                {
                    steps.pop();
                    let path_func = Expr {
                        id: self.synth_id(owner_id, slot_base + 1),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Path(vec![head.clone(), mname]),
                    };
                    let mut new_args = Vec::with_capacity(margs.len() + 1);
                    new_args.push(Arg {
                        name: None,
                        value: recv_expr,
                    });
                    new_args.extend(margs);
                    let call = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: mline,
                        col: mcol,
                        kind: ExprKind::Call {
                            func: Box::new(path_func),
                            args: new_args,
                        },
                    };
                    return rewrap_postfix(call, steps);
                }
                if self
                    .find_var(scope, head)
                    .is_some_and(|(_, _, vty)| self.table.resolve_default(&vty) == Type::VisScene)
                    && let Some(PostfixStep::Method {
                        line: mline,
                        col: mcol,
                        name: mname,
                        args: margs,
                        ..
                    }) = steps.last().cloned()
                {
                    steps.pop();
                    let mut new_args = Vec::with_capacity(margs.len() + 1);
                    new_args.push(Arg {
                        name: None,
                        value: recv_expr,
                    });
                    new_args.extend(margs);
                    let method = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: mline,
                        col: mcol,
                        kind: ExprKind::Method {
                            recv: Box::new(root.clone()),
                            name: mname,
                            args: new_args,
                        },
                    };
                    return rewrap_postfix(method, steps);
                }
                // Если есть постфикс (`ops["+"]`, `fs[0]`, `maybe_fn!`) и корень — переменная в области,
                // вся цепочка является выражением-функцией: `(ops["+"])(recv)`.
                if !steps.is_empty() && self.find_var(scope, head).is_some() {
                    return Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line,
                        col,
                        kind: ExprKind::Call {
                            func: Box::new(rhs.clone()),
                            args: vec![Arg {
                                name: None,
                                value: recv_expr,
                            }],
                        },
                    };
                }
                // Если это голое имя переменной типа функции — вызываем её напрямую.
                if steps.is_empty()
                    && let Some((_, _, vty)) = self.find_var(scope, head)
                {
                    let resolved = match self.table.resolve_default(&vty) {
                        Type::Opt(inner) if state.nonnull.contains(head) => *inner,
                        other => other,
                    };
                    if matches!(resolved, Type::Func { .. } | Type::Var(_) | Type::Error) {
                        return Expr {
                            id: self.synth_id(owner_id, slot_base),
                            line,
                            col,
                            kind: ExprKind::Call {
                                func: Box::new(rhs.clone()),
                                args: vec![Arg {
                                    name: None,
                                    value: recv_expr,
                                }],
                            },
                        };
                    }
                }

                // Пользовательская функция `fn head(...)`:
                if self.function_key(scope, head).is_some() {
                    let call = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Call {
                            func: Box::new(root.clone()),
                            args: vec![Arg {
                                name: None,
                                value: recv_expr,
                            }],
                        },
                    };
                    return rewrap_postfix(call, steps);
                }

                // Поле (атрибут) типа получателя (`g |> w`, `seg |> len`, `box |> area`):
                if has_attr_for_type(&recv_kind, head) {
                    let attr = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Attr {
                            recv: Box::new(recv_expr),
                            name: head.clone(),
                        },
                    };
                    return rewrap_postfix(attr, steps);
                }

                // Метод без доп. аргументов типа получателя (`input() |> blocks`, `m |> items`):
                // Если тип получателя ещё не известен (`Type::Var`, например в лямбде `s => s |> nums`
                // на первом проходе), но имя не входит в `BUILTINS`, откладываем его как метод,
                // чтобы на следующем проходе `resolved_fresh` выбрал точное правило.
                if has_method_for_type(&recv_kind, head, 0)
                    || (matches!(recv_kind, Type::Var(_))
                        && self.resolve_builtin_name(scope, head).is_none())
                {
                    let method = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Method {
                            recv: Box::new(recv_expr),
                            name: head.clone(),
                            args: Vec::new(),
                        },
                    };
                    return rewrap_postfix(method, steps);
                }

                // Встроенная функция (`sum`, `max`, `sorted`, `print`, `dbg`, `Grid` и др.) или
                // неизвестное имя:
                let call = Expr {
                    id: self.synth_id(owner_id, slot_base),
                    line: root.line,
                    col: root.col,
                    kind: ExprKind::Call {
                        func: Box::new(root.clone()),
                        args: vec![Arg {
                            name: None,
                            value: recv_expr,
                        }],
                    },
                };
                rewrap_postfix(call, steps)
            }
            ExprKind::Path(_) => {
                let call = Expr {
                    id: self.synth_id(owner_id, slot_base),
                    line: root.line,
                    col: root.col,
                    kind: ExprKind::Call {
                        func: Box::new(root.clone()),
                        args: vec![Arg {
                            name: None,
                            value: recv_expr,
                        }],
                    },
                };
                rewrap_postfix(call, steps)
            }
            ExprKind::Call { func, args } => {
                if matches!(func.kind, ExprKind::Path(_)) {
                    let mut new_args = Vec::with_capacity(args.len() + 1);
                    new_args.push(Arg {
                        name: None,
                        value: recv_expr,
                    });
                    new_args.extend(args.iter().cloned());
                    let call = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Call {
                            func: func.clone(),
                            args: new_args,
                        },
                    };
                    return rewrap_postfix(call, steps);
                }
                if let ExprKind::Name(head) = &func.kind {
                    let func_var = self.find_var(scope, head).is_some_and(|(_, _, vty)| {
                        let resolved = match self.table.resolve_default(&vty) {
                            Type::Opt(inner) if state.nonnull.contains(head) => *inner,
                            other => other,
                        };
                        matches!(resolved, Type::Func { .. } | Type::Var(_))
                    });
                    if func_var || self.function_key(scope, head).is_some() {
                        let mut new_args = Vec::with_capacity(args.len() + 1);
                        new_args.push(Arg {
                            name: None,
                            value: recv_expr,
                        });
                        new_args.extend(args.iter().cloned());
                        let call = Expr {
                            id: self.synth_id(owner_id, slot_base),
                            line: root.line,
                            col: root.col,
                            kind: ExprKind::Call {
                                func: func.clone(),
                                args: new_args,
                            },
                        };
                        return rewrap_postfix(call, steps);
                    }

                    // Особый случай `xs |> count(pred)` vs `xs |> count(val)`:
                    if head == "count"
                        && matches!(recv_kind, Type::List(_) | Type::Set(_))
                        && args.len() == 1
                        && args[0].name.is_none()
                    {
                        if self.is_callable_hint(scope, &args[0].value) {
                            let new_args = vec![
                                Arg {
                                    name: None,
                                    value: recv_expr,
                                },
                                args[0].clone(),
                            ];
                            let call = Expr {
                                id: self.synth_id(owner_id, slot_base),
                                line: root.line,
                                col: root.col,
                                kind: ExprKind::Call {
                                    func: func.clone(),
                                    args: new_args,
                                },
                            };
                            return rewrap_postfix(call, steps);
                        }
                        let method = Expr {
                            id: self.synth_id(owner_id, slot_base),
                            line: root.line,
                            col: root.col,
                            kind: ExprKind::Method {
                                recv: Box::new(recv_expr),
                                name: head.clone(),
                                args: args.clone(),
                            },
                        };
                        return rewrap_postfix(method, steps);
                    }

                    if has_method_for_type(&recv_kind, head, args.len())
                        || (matches!(recv_kind, Type::Var(_))
                            && self.resolve_builtin_name(scope, head).is_none())
                    {
                        let method = Expr {
                            id: self.synth_id(owner_id, slot_base),
                            line: root.line,
                            col: root.col,
                            kind: ExprKind::Method {
                                recv: Box::new(recv_expr),
                                name: head.clone(),
                                args: args.clone(),
                            },
                        };
                        return rewrap_postfix(method, steps);
                    }

                    // Свободная встроенная функция (`sorted(reverse=true)`, `take(3)`, `dbg("tag")`, `tap(print)`):
                    let mut new_args = Vec::with_capacity(args.len() + 1);
                    new_args.push(Arg {
                        name: None,
                        value: recv_expr,
                    });
                    new_args.extend(args.iter().cloned());
                    let call = Expr {
                        id: self.synth_id(owner_id, slot_base),
                        line: root.line,
                        col: root.col,
                        kind: ExprKind::Call {
                            func: func.clone(),
                            args: new_args,
                        },
                    };
                    return rewrap_postfix(call, steps);
                }

                // Не-именованный вызов (например `ops["+"](2)`): вставляем первым аргументом.
                let mut new_args = Vec::with_capacity(args.len() + 1);
                new_args.push(Arg {
                    name: None,
                    value: recv_expr,
                });
                new_args.extend(args.iter().cloned());
                let call = Expr {
                    id: self.synth_id(owner_id, slot_base),
                    line: root.line,
                    col: root.col,
                    kind: ExprKind::Call {
                        func: func.clone(),
                        args: new_args,
                    },
                };
                rewrap_postfix(call, steps)
            }
            _ => Expr {
                id: self.synth_id(owner_id, slot_base),
                line,
                col,
                kind: ExprKind::Call {
                    func: Box::new(rhs.clone()),
                    args: vec![Arg {
                        name: None,
                        value: recv_expr,
                    }],
                },
            },
        }
    }

    /// Проверяет и понижает выражение конвейера (`|>`, `|?>`, `|>>`, `|?>>`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pipe_expr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        op: PipeOp,
        lhs: &Expr,
        rhs: &Expr,
        rhs_paren: bool,
        state: &FlowState,
    ) -> Type {
        // Адресная подсказка для привычки из Kotlin: `xs |> filter(it > 0)` / `xs |> map(it * 2)`
        if matches!(op, PipeOp::Value | PipeOp::OptValue)
            && !rhs_paren
            && let ExprKind::Call { func, args } = &rhs.kind
            && let ExprKind::Name(fname) = &func.kind
            && matches!(
                fname.as_str(),
                "map" | "filter" | "flat_map" | "filter_map" | "count_if" | "partition"
            )
            && args.len() == 1
            && contains_pipe_it(&args[0].value)
        {
            let _ = self.expr(scope, lhs, state);
            return self.error_expr(
                rhs,
                format!(
                    "внутри «{fname}(…)» укажите стрелочную функцию «x => …»; ключевое слово «it» обозначает всё значение слева от конвейера"
                ),
            );
        }

        match op {
            PipeOp::Value => {
                let lhs_ty = self.expr(scope, lhs, state);
                let lhs_resolved = self.resolved(&lhs_ty, Some(lhs));
                if lhs_resolved == Type::Unit {
                    return self
                        .error_expr(lhs, "левая часть конвейера «|>» не возвращает значения");
                }
                if lhs_resolved == Type::Never {
                    self.lowered.insert(expr.id, lhs.clone());
                    return Type::Never;
                }
                if !rhs_paren
                    && !contains_pipe_it(rhs)
                    && let Type::List(ref elem) | Type::Set(ref elem) = lhs_resolved
                {
                    let elem_resolved = self.resolved(elem, None);
                    let coll_kind = if matches!(lhs_resolved, Type::List(_)) {
                        "список"
                    } else {
                        "множество"
                    };
                    let (root, _steps) = peel_postfix(rhs);
                    let elem_member = match &root.kind {
                        ExprKind::Name(head)
                            if self.find_var(scope, head).is_none()
                                && self.function_key(scope, head).is_none()
                                && self.resolve_builtin_name(scope, head).is_none()
                                && !has_attr_for_type(&lhs_resolved, head)
                                && !has_method_for_type(&lhs_resolved, head, 0) =>
                        {
                            if has_attr_for_type(&elem_resolved, head) {
                                Some((head.as_str(), "поле", root.line, root.col))
                            } else if has_method_for_type(&elem_resolved, head, 0) {
                                Some((head.as_str(), "метод", root.line, root.col))
                            } else {
                                None
                            }
                        }
                        ExprKind::Call { func, args } => {
                            if let ExprKind::Name(head) = &func.kind
                                && self.find_var(scope, head).is_none()
                                && self.function_key(scope, head).is_none()
                                && self.resolve_builtin_name(scope, head).is_none()
                                && !has_method_for_type(&lhs_resolved, head, args.len())
                                && has_method_for_type(&elem_resolved, head, args.len())
                            {
                                Some((head.as_str(), "метод", root.line, root.col))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((head, kind_word, mline, mcol)) = elem_member {
                        return self.error_at(
                            mline,
                            (mcol > 0).then_some(mcol),
                            format!(
                                "«{head}» — {kind_word} элемента {}, а слева от «|>» {coll_kind} {}: используйте поэлементный конвейер «|>>»",
                                self.display_type(&elem_resolved),
                                self.display_type(&lhs_resolved),
                            ),
                        );
                    }
                }
                let lowered = self.build_pipe_step(
                    scope,
                    expr.id,
                    0,
                    lhs.clone(),
                    &lhs_ty,
                    rhs,
                    rhs_paren,
                    state,
                );
                self.pre_inferred.insert(lhs.id, lhs_ty);
                let inserted_lhs = self.value_pipe_lhs_ids.insert(lhs.id);
                let result_ty = self.expr(scope, &lowered, state);
                if inserted_lhs {
                    self.value_pipe_lhs_ids.remove(&lhs.id);
                }
                self.pre_inferred.remove(&lhs.id);
                self.lowered.insert(expr.id, lowered);
                result_ty
            }
            PipeOp::OptValue => {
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
                let is_literal = matches!(
                    lhs.kind,
                    ExprKind::Int { .. }
                        | ExprKind::Float(_)
                        | ExprKind::Str(_)
                        | ExprKind::Bool(_)
                );
                if is_literal {
                    return self.error_expr(
                        expr,
                        "«|?>» применяется к значению, которое может быть null",
                    );
                }
                let inner_ty = match self.table.resolve(&lhs_ty) {
                    Type::Opt(x) => {
                        self.freshen_opt_inner(scope, lhs, &x, expr.line);
                        *x
                    }
                    Type::Null => {
                        let inner = self.inner_type(&lhs_ty, expr.line);
                        if let ExprKind::Name(n) = &lhs.kind
                            && let Some((owner, internal, _)) = self.find_var(scope, n)
                        {
                            self.null_inner.insert((owner, internal), inner.clone());
                        }
                        inner
                    }
                    Type::Never => {
                        self.lowered.insert(expr.id, lhs.clone());
                        return Type::Never;
                    }
                    Type::Error => return Type::Error,
                    Type::Var(_) => match self.resolved_preserving_opt(&lhs_ty, Some(lhs)) {
                        Type::Opt(known) => {
                            let inner = self.inner_type(&lhs_ty, expr.line);
                            if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                                let shape = self.freshen_shape(&known);
                                self.unify(expr.line, &inner, &shape);
                            }
                            inner
                        }
                        Type::Null | Type::Var(_) | Type::Error => {
                            self.inner_type(&lhs_ty, expr.line)
                        }
                        Type::Never => {
                            self.lowered.insert(expr.id, lhs.clone());
                            return Type::Never;
                        }
                        _ => {
                            return self.error_expr(
                                expr,
                                "«|?>» применяется к значению, которое может быть null",
                            );
                        }
                    },
                    _ => {
                        return self.error_expr(
                            expr,
                            "«|?>» применяется к значению, которое может быть null",
                        );
                    }
                };

                let internal = format!("{PIPE_VAR_SOURCE}#{}", expr.id);
                let recv_name = Expr {
                    id: self.synth_id(expr.id, 0),
                    line: rhs.line,
                    col: rhs.col,
                    kind: ExprKind::Name(PIPE_VAR_SOURCE.to_string()),
                };
                let step_body = self.build_pipe_step(
                    scope, expr.id, 1, recv_name, &inner_ty, rhs, rhs_paren, state,
                );
                let lowered = Expr {
                    id: self.synth_id(expr.id, 7),
                    line: expr.line,
                    col: expr.col,
                    kind: ExprKind::PipeBind(Box::new(PipeBind {
                        input: lhs.clone(),
                        optional: true,
                        var: PIPE_VAR_SOURCE.to_string(),
                        internal: internal.clone(),
                        body: step_body.clone(),
                    })),
                };
                let result_ty = self.pipe_bind_inner(
                    scope,
                    &lowered,
                    lhs,
                    &lhs_ty,
                    true,
                    inner_ty,
                    PIPE_VAR_SOURCE,
                    &internal,
                    &step_body,
                    state,
                );
                self.expr_types.insert(lowered.id, result_ty.clone());
                self.lowered.insert(expr.id, lowered);
                result_ty
            }
            PipeOp::Map | PipeOp::FilterMap => {
                let op_str = if op == PipeOp::Map { "|>>" } else { "|?>>" };
                let lhs_ty = self.expr(scope, lhs, state);
                if self.unchecked(lhs, &lhs_ty) {
                    return Type::Error;
                }
                let elem_ty = match self.resolved_fresh(lhs.line, &lhs_ty, Some(lhs)) {
                    Type::List(item) | Type::Set(item) => *item,
                    Type::Never => {
                        self.lowered.insert(expr.id, lhs.clone());
                        return Type::Never;
                    }
                    Type::Var(_) => {
                        let item = self.table.fresh();
                        self.unify(lhs.line, &lhs_ty, &Type::List(Box::new(item.clone())));
                        item
                    }
                    Type::Error => return Type::Error,
                    Type::Str => {
                        return self.error_expr(
                            lhs,
                            format!(
                                "оператор «{op_str}» применяется к списку, а получена строка (используйте chars или lines)"
                            ),
                        );
                    }
                    other => {
                        let what = self.type_name(&other);
                        return self.error_expr(
                            lhs,
                            format!(
                                "оператор «{op_str}» применяется к списку или множеству, а получено {what}"
                            ),
                        );
                    }
                };

                // Если справа уже литеральная стрелочная функция без `it` — передаём её напрямую в map/filter_map.
                let lam = if matches!(rhs.kind, ExprKind::Lambda { .. }) && !contains_pipe_it(rhs) {
                    rhs.clone()
                } else {
                    let el_param = format!("__pipe_el_λ{}", expr.id);
                    let recv_el = Expr {
                        id: self.synth_id(expr.id, 0),
                        line: rhs.line,
                        col: rhs.col,
                        kind: ExprKind::Name(el_param.clone()),
                    };
                    let step_body = self.build_pipe_step(
                        scope, expr.id, 1, recv_el, &elem_ty, rhs, rhs_paren, state,
                    );
                    Expr {
                        id: self.synth_id(expr.id, 6),
                        line: rhs.line,
                        col: rhs.col,
                        kind: ExprKind::Lambda {
                            params: vec![el_param],
                            body: Box::new(step_body),
                        },
                    }
                };

                let method_name = if op == PipeOp::Map {
                    "map"
                } else {
                    "filter_map"
                };
                let method_expr = Expr {
                    id: self.synth_id(expr.id, 7),
                    line: expr.line,
                    col: expr.col,
                    kind: ExprKind::Method {
                        recv: Box::new(lhs.clone()),
                        name: method_name.to_string(),
                        args: vec![Arg {
                            name: None,
                            value: lam,
                        }],
                    },
                };

                // Проверяем через стандартный `method`, подменяя диагностику `null` на адресную для `|>>`/`|?>>`.
                let err_mark = self.errors.len();
                self.pre_inferred.insert(lhs.id, lhs_ty);
                let result_ty = self.expr(scope, &method_expr, state);
                self.pre_inferred.remove(&lhs.id);

                let rhs_col = (rhs.col > 0).then_some(rhs.col);
                let is_unit_result = matches!(
                    self.resolved(&result_ty, None),
                    Type::List(ref it) if **it == Type::Unit
                );
                if op == PipeOp::Map {
                    let mut rewritten_unit = false;
                    for err in &mut self.errors[err_mark..] {
                        if err.message.contains("в коллекции не может храниться null")
                        {
                            err.message = "шаг «|>>» возвращает значение, которое может быть null, а список не хранит null: добавьте «!» или используйте «|?>>»".to_string();
                        } else if is_unit_result
                            && err.line == rhs.line
                            && err.col == rhs_col
                            && err.message.contains("функция в map не возвращает значения")
                        {
                            err.message = "шаг «|>>» не возвращает значения (для побочных эффектов используйте цикл for)".to_string();
                            rewritten_unit = true;
                        }
                    }
                    if is_unit_result && !rewritten_unit {
                        self.error_expr(
                            rhs,
                            "шаг «|>>» не возвращает значения (для побочных эффектов используйте цикл for)",
                        );
                    }
                } else {
                    for err in &mut self.errors[err_mark..] {
                        if err
                            .message
                            .contains("функция в filter_map должна возвращать")
                        {
                            err.message = "шаг «|?>>» должен возвращать значение, которое может быть null (для обычного поэлементного шага используйте «|>>»)".to_string();
                        } else if is_unit_result
                            && err.line == rhs.line
                            && err.col == rhs_col
                            && err
                                .message
                                .contains("функция в filter_map не возвращает значения")
                        {
                            err.message = "шаг «|?>>» не возвращает значения (для побочных эффектов используйте цикл for)".to_string();
                        }
                    }
                }

                self.lowered.insert(expr.id, method_expr);
                result_ty
            }
        }
    }

    /// Вывод типов для пониженного узла `ExprKind::PipeBind`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pipe_bind(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        input: &Expr,
        optional: bool,
        var: &str,
        internal: &str,
        body: &Expr,
        state: &FlowState,
    ) -> Type {
        let in_ty = self.expr(scope, input, state);
        let bound_ty = if optional {
            match self.table.resolve(&in_ty) {
                Type::Opt(x) => *x,
                Type::Null => self.inner_type(&in_ty, expr.line),
                Type::Error => return Type::Error,
                _ => self.inner_type(&in_ty, expr.line),
            }
        } else {
            in_ty.clone()
        };
        self.pipe_bind_inner(
            scope, expr, input, &in_ty, optional, bound_ty, var, internal, body, state,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn pipe_bind_inner(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        input: &Expr,
        in_ty: &Type,
        optional: bool,
        bound_ty: Type,
        var: &str,
        internal: &str,
        body: &Expr,
        state: &FlowState,
    ) -> Type {
        let mut inner_state = state.clone();
        self.vars
            .insert((scope.clone(), internal.to_string()), bound_ty);
        self.var_lines
            .insert((scope.clone(), internal.to_string()), expr.line);
        self.bindings
            .entry((scope.clone(), var.to_string()))
            .or_default()
            .push(internal.to_string());
        inner_state.defined.insert(var.to_string());
        let is_opt = !optional && self.is_optional(in_ty, Some(input));
        if is_opt {
            inner_state.nonnull.remove(var);
        } else {
            inner_state.nonnull.insert(var.to_string());
        }
        inner_state.local_nonnull.remove(var);

        let pushed_pipe_bind = var == PIPE_VAR_SOURCE;
        if pushed_pipe_bind {
            self.value_pipe_active_bind.push(!optional);
        }
        let body_ty = self.expr(scope, body, &inner_state);
        if pushed_pipe_bind {
            self.value_pipe_active_bind.pop();
        }
        self.pop_binding(scope, var);

        if !optional {
            return body_ty;
        }

        if body_ty == Type::Error {
            return Type::Error;
        }
        let body_resolved = self.resolved(&body_ty, Some(body));
        if body_resolved == Type::Unit {
            return Type::Unit;
        }
        let body_null = matches!(body.kind, ExprKind::Null)
            || self.resolved_preserving_opt(&body_ty, Some(body)) == Type::Null;
        if body_null {
            return Type::Null;
        }
        if self.is_optional(&body_ty, Some(body)) {
            let inner = self.inner_type(&body_ty, body.line);
            Type::Opt(Box::new(inner))
        } else {
            Type::Opt(Box::new(body_ty))
        }
    }

    /// Проверяет функциональный аргумент stdlib с поддержкой UFCS-сокращений
    /// (`map(nums)`, `map(sum)`, `map(split(","))`, `filter_map(parse("…"))`, `sorted(key=len)`,
    /// `fold(0, max)`, `cycle(seed, step)`).
    pub(super) fn func_arg(
        &mut self,
        scope: &Scope,
        arg_expr: &Expr,
        params: Vec<Type>,
        ret: Type,
        state: &FlowState,
    ) {
        if let ExprKind::Path(segs) = &arg_expr.kind
            && self.is_path_callable(scope, segs)
        {
            if params.len() == 1 {
                let p_name = format!("__ufcs_λ{}", arg_expr.id);
                let recv = Expr {
                    id: self.synth_id(arg_expr.id, 0),
                    line: arg_expr.line,
                    col: arg_expr.col,
                    kind: ExprKind::Name(p_name.clone()),
                };
                let mut rhs_fresh = arg_expr.clone();
                rhs_fresh.id = self.synth_id(arg_expr.id, 12);
                let step = Expr {
                    id: self.synth_id(arg_expr.id, 1),
                    line: arg_expr.line,
                    col: arg_expr.col,
                    kind: ExprKind::Call {
                        func: Box::new(rhs_fresh),
                        args: vec![Arg {
                            name: None,
                            value: recv,
                        }],
                    },
                };
                let lam = Expr {
                    id: self.synth_id(arg_expr.id, 6),
                    line: arg_expr.line,
                    col: arg_expr.col,
                    kind: ExprKind::Lambda {
                        params: vec![p_name],
                        body: Box::new(step),
                    },
                };
                let ty = self.eval_func_arg_expr(scope, &lam, &params, state);
                self.expr_types.insert(arg_expr.id, ty.clone());
                self.unify_function(scope, arg_expr.line, &lam, &ty, params, ret, state);
                self.lowered.insert(arg_expr.id, lam);
                return;
            } else if params.len() >= 2 {
                let mut p_names = Vec::with_capacity(params.len());
                let mut call_args = Vec::with_capacity(params.len());
                for i in 0..params.len() {
                    let p_name = format!("__ufcs_λ{}_{i}", arg_expr.id);
                    call_args.push(Arg {
                        name: None,
                        value: Expr {
                            id: self.synth_id(arg_expr.id, i),
                            line: arg_expr.line,
                            col: arg_expr.col,
                            kind: ExprKind::Name(p_name.clone()),
                        },
                    });
                    p_names.push(p_name);
                }
                let mut fn_fresh = arg_expr.clone();
                fn_fresh.id = self.synth_id(arg_expr.id, 12);
                let call = Expr {
                    id: self.synth_id(arg_expr.id, 13),
                    line: arg_expr.line,
                    col: arg_expr.col,
                    kind: ExprKind::Call {
                        func: Box::new(fn_fresh),
                        args: call_args,
                    },
                };
                let lam = Expr {
                    id: self.synth_id(arg_expr.id, 14),
                    line: arg_expr.line,
                    col: arg_expr.col,
                    kind: ExprKind::Lambda {
                        params: p_names,
                        body: Box::new(call),
                    },
                };
                let ty = self.eval_func_arg_expr(scope, &lam, &params, state);
                self.expr_types.insert(arg_expr.id, ty.clone());
                self.unify_function(scope, arg_expr.line, &lam, &ty, params, ret, state);
                self.lowered.insert(arg_expr.id, lam);
                return;
            }
        }
        if let ExprKind::Name(fname) = &arg_expr.kind {
            let is_func_var = self.find_var(scope, fname).is_some_and(|(_, _, vty)| {
                let resolved = match self.table.resolve_default(&vty) {
                    Type::Opt(inner) if state.nonnull.contains(fname) => *inner,
                    other => other,
                };
                matches!(resolved, Type::Func { .. } | Type::Var(_))
            });
            if !is_func_var {
                if params.len() == 1 {
                    let p_name = format!("__ufcs_λ{}", arg_expr.id);
                    let recv = Expr {
                        id: self.synth_id(arg_expr.id, 0),
                        line: arg_expr.line,
                        col: arg_expr.col,
                        kind: ExprKind::Name(p_name.clone()),
                    };
                    let mut rhs_fresh = arg_expr.clone();
                    rhs_fresh.id = self.synth_id(arg_expr.id, 12);
                    let step = self.build_pipe_step(
                        scope,
                        arg_expr.id,
                        1,
                        recv,
                        &params[0],
                        &rhs_fresh,
                        false,
                        state,
                    );
                    let lam = Expr {
                        id: self.synth_id(arg_expr.id, 6),
                        line: arg_expr.line,
                        col: arg_expr.col,
                        kind: ExprKind::Lambda {
                            params: vec![p_name],
                            body: Box::new(step),
                        },
                    };
                    let ty = self.eval_func_arg_expr(scope, &lam, &params, state);
                    self.expr_types.insert(arg_expr.id, ty.clone());
                    self.unify_function(scope, arg_expr.line, &lam, &ty, params, ret, state);
                    self.lowered.insert(arg_expr.id, lam);
                    return;
                } else if params.len() >= 2
                    && (self.function_key(scope, fname).is_some()
                        || self.resolve_builtin_name(scope, fname).is_some())
                {
                    let mut p_names = Vec::with_capacity(params.len());
                    let mut call_args = Vec::with_capacity(params.len());
                    for i in 0..params.len() {
                        let p_name = format!("__ufcs_λ{}_{i}", arg_expr.id);
                        call_args.push(Arg {
                            name: None,
                            value: Expr {
                                id: self.synth_id(arg_expr.id, i),
                                line: arg_expr.line,
                                col: arg_expr.col,
                                kind: ExprKind::Name(p_name.clone()),
                            },
                        });
                        p_names.push(p_name);
                    }
                    let mut fn_fresh = arg_expr.clone();
                    fn_fresh.id = self.synth_id(arg_expr.id, 12);
                    let call = Expr {
                        id: self.synth_id(arg_expr.id, 13),
                        line: arg_expr.line,
                        col: arg_expr.col,
                        kind: ExprKind::Call {
                            func: Box::new(fn_fresh),
                            args: call_args,
                        },
                    };
                    let lam = Expr {
                        id: self.synth_id(arg_expr.id, 14),
                        line: arg_expr.line,
                        col: arg_expr.col,
                        kind: ExprKind::Lambda {
                            params: p_names,
                            body: Box::new(call),
                        },
                    };
                    let ty = self.eval_func_arg_expr(scope, &lam, &params, state);
                    self.expr_types.insert(arg_expr.id, ty.clone());
                    self.unify_function(scope, arg_expr.line, &lam, &ty, params, ret, state);
                    self.lowered.insert(arg_expr.id, lam);
                    return;
                }
            }
        } else if params.len() == 1
            && (self.is_partial_ufcs_call(scope, arg_expr)
                || self
                    .try_extract_bound_method(scope, arg_expr, Some(&params[0]))
                    .is_some())
        {
            if contains_pipe_it(arg_expr) {
                self.error_expr(
                    arg_expr,
                    "внутри функции элемента укажите стрелочную запись «x => …»; «it» используется только после конвейера «|>»",
                );
                return;
            }
            let p_name = format!("__ufcs_λ{}", arg_expr.id);
            let recv = Expr {
                id: self.synth_id(arg_expr.id, 0),
                line: arg_expr.line,
                col: arg_expr.col,
                kind: ExprKind::Name(p_name.clone()),
            };
            let mut rhs_fresh = arg_expr.clone();
            rhs_fresh.id = self.synth_id(arg_expr.id, 12);
            let step = self.build_pipe_step(
                scope,
                arg_expr.id,
                1,
                recv,
                &params[0],
                &rhs_fresh,
                false,
                state,
            );
            let lam = Expr {
                id: self.synth_id(arg_expr.id, 6),
                line: arg_expr.line,
                col: arg_expr.col,
                kind: ExprKind::Lambda {
                    params: vec![p_name],
                    body: Box::new(step),
                },
            };
            let ty = self.eval_func_arg_expr(scope, &lam, &params, state);
            self.expr_types.insert(arg_expr.id, ty.clone());
            self.unify_function(scope, arg_expr.line, &lam, &ty, params, ret, state);
            self.lowered.insert(arg_expr.id, lam);
            return;
        }

        let ty = self.eval_func_arg_expr(scope, arg_expr, &params, state);
        self.unify_function(scope, arg_expr.line, arg_expr, &ty, params, ret, state);
    }

    pub(super) fn eval_func_arg_expr(
        &mut self,
        scope: &Scope,
        arg_expr: &Expr,
        params: &[Type],
        state: &FlowState,
    ) -> Type {
        if let ExprKind::Lambda {
            params: lparams,
            body,
        } = &arg_expr.kind
        {
            let expected = if lparams.len() == params.len() {
                Some(params.to_vec())
            } else if params.len() == 1
                && lparams.len() >= 2
                && let Type::Tuple(items) = self.resolved_fresh(arg_expr.line, &params[0], None)
                && items.len() == lparams.len()
            {
                self.tuple_lambdas.insert(arg_expr.id);
                Some(items)
            } else {
                None
            };
            let ty = self.lambda_with_expected(
                scope,
                arg_expr,
                lparams,
                body,
                expected.as_deref(),
                state,
            );
            self.expr_types.insert(arg_expr.id, ty.clone());
            ty
        } else {
            self.expr(scope, arg_expr, state)
        }
    }

    /// Проверяет `goal` в `path` / `dijkstra_path` / `dijkstra_best` / `astar`:
    /// узел `T`, предикат `T => Bool`, имя функции-предиката `fn is_goal(v):`
    /// или связанный метод-предикат (например, `box.contains`).
    pub(super) fn goal_arg(&mut self, scope: &Scope, goal: &Expr, node: &Type, state: &FlowState) {
        if let ExprKind::Name(fname) = &goal.kind
            && self.find_var(scope, fname).is_none()
            && self.function_key(scope, fname).is_some()
        {
            self.func_arg(scope, goal, vec![node.clone()], Type::Bool, state);
            return;
        }
        if self
            .try_extract_bound_method(scope, goal, Some(node))
            .is_some()
        {
            self.func_arg(scope, goal, vec![node.clone()], Type::Bool, state);
            return;
        }
        let goal_ty = self.eval_func_arg_expr(scope, goal, std::slice::from_ref(node), state);
        let is_pred = matches!(goal.kind, ExprKind::Lambda { .. })
            || matches!(self.resolved(&goal_ty, Some(goal)), Type::Func { .. });
        if is_pred {
            self.unify_function(
                scope,
                goal.line,
                goal,
                &goal_ty,
                vec![node.clone()],
                Type::Bool,
                state,
            );
        } else if !self.unchecked(goal, &goal_ty) {
            self.unify(goal.line, node, &goal_ty);
        }
    }

    /// Автораспаковка кортежа в прямом вызове литеральной лямбды `((a, b) => a + b)(pair)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_tuple_call_value(
        &mut self,
        expr: &Expr,
        func: &Expr,
        params: &[Type],
        ret: &Type,
        args: &[Arg],
        scope: &Scope,
        state: &FlowState,
    ) -> Option<Type> {
        if args.len() != 1 || params.len() < 2 || !matches!(func.kind, ExprKind::Lambda { .. }) {
            return None;
        }
        let arg_ty = self.expr(scope, &args[0].value, state);
        if self.unchecked(&args[0].value, &arg_ty) {
            return Some(Type::Error);
        }
        match self.resolved_fresh(args[0].value.line, &arg_ty, Some(&args[0].value)) {
            Type::Tuple(items) if items.len() == params.len() => {
                for (item, param) in items.iter().zip(params) {
                    self.unify_expr(&args[0].value, param, item);
                }
                self.tuple_lambdas.insert(func.id);
                Some(ret.clone())
            }
            Type::Var(_) => {
                self.unify_expr(&args[0].value, &Type::Tuple(params.to_vec()), &arg_ty);
                self.tuple_lambdas.insert(func.id);
                Some(ret.clone())
            }
            other => {
                let mut msg = format!(
                    "функция принимает {}, а передано {}",
                    plural(params.len(), "аргумент", "аргумента", "аргументов"),
                    args.len()
                );
                if self.is_value_pipe_expr(&args[0].value) {
                    let coll_hint = match other {
                        Type::List(inner) if matches!(self.table.resolve_default(&inner), Type::Tuple(xs) if xs.len() == params.len()) => {
                            Some("список")
                        }
                        Type::Set(inner) if matches!(self.table.resolve_default(&inner), Type::Tuple(xs) if xs.len() == params.len()) => {
                            Some("множество")
                        }
                        _ => None,
                    };
                    if let Some(coll_kind) = coll_hint {
                        msg.push_str(&format!(
                            " (слева от «|>» {coll_kind}: для обработки каждого элемента используйте «|>>»)"
                        ));
                    }
                }
                self.error(expr.line, msg);
                Some(Type::Error)
            }
        }
    }
}
