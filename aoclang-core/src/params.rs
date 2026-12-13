//! Способ передачи параметров функций пользователя: по значению, по ссылке для чтения или по
//! изменяемой ссылке.
//!
//! Зависит от всех функций сразу: если функция меняет параметр на месте, всякий вызов, передающий
//! в неё свой параметр, тоже считается меняющим его — поэтому правила применяются до неподвижной точки.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::CompileError;
use crate::infer::{
    Analysis, FnInfo, ParamMode, ResolvedRef, Scope, direct_non_let_assigned_names,
    reassigned_param_names,
};
use crate::types::Type;

pub type ParamAnalysis = HashMap<(Scope, String), Vec<ParamMode>>;

pub fn analyze(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    mutated: &HashSet<(Scope, String)>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
) -> ParamAnalysis {
    analyze_with_modules(
        program,
        &[],
        None,
        functions,
        mutated,
        names,
        lowered,
        &HashMap::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn analyze_with_modules(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    mutated: &HashSet<(Scope, String)>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> ParamAnalysis {
    analyze_with_modules_and_impls(
        program,
        modules,
        root_module_id,
        functions,
        mutated,
        names,
        lowered,
        resolved_call_targets,
        &HashMap::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn analyze_with_modules_and_impls(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    mutated: &HashSet<(Scope, String)>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    impl_targets: &HashMap<usize, crate::types::TypeId>,
) -> ParamAnalysis {
    analyze_with_modules_and_sigs(
        program,
        modules,
        root_module_id,
        functions,
        mutated,
        names,
        lowered,
        resolved_call_targets,
        impl_targets,
        &HashMap::new(),
        &HashMap::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn analyze_with_modules_and_sigs(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    mutated: &HashSet<(Scope, String)>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    impl_targets: &HashMap<usize, crate::types::TypeId>,
    explicit_ownerships: &HashMap<(Scope, String), Vec<OwnershipMode>>,
    typed_assign_vars: &HashMap<usize, String>,
) -> ParamAnalysis {
    // ключ функции — её параметры и тело
    let mut signatures: Vec<(Scope, Scope, Vec<String>, &[Stmt])> = Vec::new();
    for section in &program.sections {
        let owner = match section.kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        };
        for stmt in &section.body {
            if let StmtKind::FnDef { name, params, body } = &stmt.kind {
                let scope = Scope::Fn {
                    section: section.kind,
                    name: name.clone(),
                };
                signatures.push((owner.clone(), scope, params.clone(), body.as_slice()));
            }
        }
    }
    fn collect_items<'a>(
        mod_id: usize,
        items: &'a [TopItem],
        impl_targets: &HashMap<usize, crate::types::TypeId>,
        out: &mut Vec<(Scope, Scope, Vec<String>, &'a [Stmt])>,
    ) {
        let owner = Scope::Module(mod_id);
        for item in items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if let StmtKind::FnDef { name, params, body } = &stmt.kind {
                        let scope = Scope::ModFn {
                            module_id: mod_id,
                            name: name.clone(),
                        };
                        out.push((owner.clone(), scope, params.clone(), body.as_slice()));
                    }
                }
                TopItem::Impl(imp) => {
                    if let Some(&tid) = impl_targets.get(&imp.id) {
                        for (_, m_stmt) in &imp.methods {
                            if let StmtKind::FnDef { name, params, body } = &m_stmt.kind {
                                let scope = Scope::ModFn {
                                    module_id: mod_id,
                                    name: format!("__impl_{tid}_{name}"),
                                };
                                out.push((owner.clone(), scope, params.clone(), body.as_slice()));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(root_id) = root_module_id {
        collect_items(root_id, &program.items, impl_targets, &mut signatures);
    }
    for m in modules {
        collect_items(m.id, &m.program.items, impl_targets, &mut signatures);
    }

    // прямые изменения: параметр меняется на месте в теле своей функции
    let mut changing: HashMap<(Scope, String), HashSet<usize>> = HashMap::new();
    for (key, ownerships) in explicit_ownerships {
        for (idx, mode) in ownerships.iter().enumerate() {
            if *mode == OwnershipMode::Mut {
                changing.entry(key.clone()).or_default().insert(idx);
            }
        }
    }
    let mut reassigned: HashMap<(Scope, String), HashSet<usize>> = HashMap::new();
    for (_, scope, params, body) in &signatures {
        let key = fn_key(scope);
        let mut assigned = reassigned_param_names(body);
        // Присваивания параметрам внутри выражений `do { ... }` также требуют `ParamMode::Value`,
        // но затенённые лямбдой, циклом или `let` присваивания внешний параметр не затрагивают.
        let mut bound = Vec::new();
        walk_statements_scoped(
            body,
            lowered,
            &mut bound,
            &mut |sub, bound| match &sub.kind {
                ExprKind::DoBlock { stmts, .. }
                | ExprKind::UnsafeBlock { stmts, .. }
                | ExprKind::AsyncBlock { stmts, .. } => {
                    collect_unshadowed_reassigned_in_block(
                        stmts,
                        params,
                        names,
                        typed_assign_vars,
                        bound,
                        &mut assigned,
                    );
                }
                _ => {}
            },
        );
        for (index, param) in params.iter().enumerate() {
            if mutated.contains(&(scope.clone(), param.clone())) {
                changing.entry(key.clone()).or_default().insert(index);
            }
            if assigned.contains(param) {
                reassigned.entry(key.clone()).or_default().insert(index);
            }
        }
    }

    // вызовы, передающие параметр вызывающего функции в параметр вызываемой
    let mut edges: Vec<Edge> = Vec::new();
    for (owner, scope, params, body) in &signatures {
        let caller = fn_key(scope);
        let mut bound = Vec::new();
        walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
            let (target, arg_exprs): ((Scope, String), Vec<&Expr>) = match &expr.kind {
                ExprKind::Call { func, args } => {
                    let target = if let Some(t) = resolved_call_targets.get(&func.id) {
                        t.clone()
                    } else if let ExprKind::Name(callee) = &func.kind {
                        if functions.contains_key(&(owner.clone(), callee.clone())) {
                            (owner.clone(), callee.clone())
                        } else if !matches!(owner, Scope::Common | Scope::Module(_))
                            && functions.contains_key(&(Scope::Common, callee.clone()))
                        {
                            (Scope::Common, callee.clone())
                        } else {
                            return;
                        }
                    } else {
                        return;
                    };
                    (target, args.iter().map(|a| &a.value).collect())
                }
                ExprKind::Method { recv, args, .. } => {
                    let Some(target) = resolved_call_targets.get(&expr.id).cloned() else {
                        return;
                    };
                    let arity = functions.get(&target).map_or(0, |f| f.params.len());
                    let mut all = Vec::with_capacity(args.len() + 1);
                    if arity == args.len() + 1 {
                        all.push(recv.as_ref());
                    }
                    all.extend(args.iter().map(|a| &a.value));
                    (target, all)
                }
                _ => return,
            };
            let Some(arity) = functions.get(&target).map(|f| f.params.len()) else {
                return;
            };
            if arg_exprs.len() != arity {
                return;
            }
            for (position, arg_expr) in arg_exprs.iter().enumerate() {
                if let Some((root_expr, name)) = place_root_expr(arg_expr, lowered)
                    && !names.get(&root_expr.id).is_some_and(|n| n.contains('#'))
                    && !bound.iter().any(|ps| ps.iter().any(|p| p == name))
                    && let Some(index) = params.iter().position(|p| p == name)
                {
                    edges.push((caller.clone(), index, target.clone(), position));
                }
            }
        });
    }

    // неподвижная точка: изменение распространяется от вызываемой функции к вызывающей
    loop {
        let mut progress = false;
        for (caller, caller_param, callee, callee_param) in &edges {
            if changing
                .get(callee)
                .is_some_and(|set| set.contains(callee_param))
                && changing
                    .entry(caller.clone())
                    .or_default()
                    .insert(*caller_param)
            {
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }

    let mut modes = HashMap::new();
    for (_, scope, params, _) in &signatures {
        let key = fn_key(scope);
        let Some(info) = functions.get(&key) else {
            continue;
        };
        let none = HashSet::new();
        let changed = changing.get(&key).unwrap_or(&none);
        let rebound = reassigned.get(&key).unwrap_or(&none);
        modes.insert(
            key,
            params
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let ty = info.params.get(index).cloned().unwrap_or(Type::Error);
                    if is_copy(&ty) || matches!(ty, Type::Func { .. }) || rebound.contains(&index) {
                        ParamMode::Value
                    } else if changed.contains(&index) {
                        ParamMode::Mutate
                    } else {
                        ParamMode::Read
                    }
                })
                .collect(),
        );
    }
    modes
}

fn fn_key(scope: &Scope) -> (Scope, String) {
    match scope {
        Scope::Fn { section, name } => (
            match section {
                SectionKind::Const | SectionKind::Common => Scope::Common,
                other => Scope::Part(*other),
            },
            name.clone(),
        ),
        Scope::ModFn { module_id, name } => (Scope::Module(*module_id), name.clone()),
        _ => unreachable!("способ передачи считается для функции пользователя"),
    }
}

/// Вызов, передающий параметр вызывающей функции в параметр вызываемой:
/// (вызывающая, номер параметра, вызываемая, номер параметра).
type Edge = ((Scope, String), usize, (Scope, String), usize);

/// Копируемые типы передаются по значению.
fn is_copy(ty: &Type) -> bool {
    crate::codegen::is_copy(ty)
}

/// Обходит выражение и все вложенные, вызывая `visit` для каждого узла.
pub(crate) fn walk_expr(
    expr: &Expr,
    lowered: &HashMap<usize, Expr>,
    visit: &mut impl FnMut(&Expr),
) {
    if let Some(low) = lowered.get(&expr.id) {
        walk_expr(low, lowered, visit);
        return;
    }
    visit(expr);
    expr.kind
        .for_each_child(&mut |child| walk_expr(child, lowered, visit));
}

pub(crate) const DEFAULT_READ_ONLY: &str =
    "результат чтения с default= нельзя изменить: используйте m[k] или составное присваивание";

fn default_read(expr: &Expr, lowered: &HashMap<usize, Expr>) -> bool {
    if let Some(low) = lowered.get(&expr.id) {
        return default_read(low, lowered);
    }
    match &expr.kind {
        ExprKind::IndexDefault { .. } => true,
        ExprKind::Index { recv, .. } | ExprKind::Unwrap(recv) | ExprKind::Attr { recv, .. } => {
            default_read(recv, lowered)
        }
        _ => false,
    }
}

fn tuple_indexed(
    expr: &Expr,
    lowered: &HashMap<usize, Expr>,
    expr_types: &HashMap<usize, Type>,
) -> bool {
    if let Some(low) = lowered.get(&expr.id) {
        return tuple_indexed(low, lowered, expr_types);
    }
    match &expr.kind {
        ExprKind::Index { recv, .. } => {
            matches!(expr_types.get(&recv.id), Some(Type::Tuple(_)))
                || tuple_indexed(recv, lowered, expr_types)
        }
        ExprKind::Unwrap(recv) | ExprKind::Attr { recv, .. } => {
            tuple_indexed(recv, lowered, expr_types)
        }
        _ => false,
    }
}

/// Имя переменной, в которой лежит значение выражения-места: само имя, элемент по индексу,
/// поле. Остальные выражения — временные значения, они ни с чем не совпадают.
fn place_root_expr<'a>(
    expr: &'a Expr,
    lowered: &'a HashMap<usize, Expr>,
) -> Option<(&'a Expr, &'a str)> {
    if let Some(low) = lowered.get(&expr.id) {
        return place_root_expr(low, lowered);
    }
    match &expr.kind {
        ExprKind::Name(name) => Some((expr, name)),
        ExprKind::It => Some((expr, "it")),
        ExprKind::Index { recv, .. } | ExprKind::Unwrap(recv) | ExprKind::Attr { recv, .. } => {
            place_root_expr(recv, lowered)
        }
        _ => None,
    }
}

pub(crate) fn place_root<'a>(expr: &'a Expr, lowered: &'a HashMap<usize, Expr>) -> Option<&'a str> {
    place_root_expr(expr, lowered).map(|(_, name)| name)
}

fn section_scope(kind: SectionKind) -> Scope {
    match kind {
        SectionKind::Const | SectionKind::Common => Scope::Common,
        other => Scope::Part(other),
    }
}

fn resolve_callee_expr(
    owner: &Scope,
    func: &Expr,
    functions: &HashMap<(Scope, String), FnInfo>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
) -> Option<(Scope, String)> {
    if let Some(target) = resolved_call_targets.get(&func.id) {
        return Some(target.clone());
    }
    if let ExprKind::Name(callee) = &func.kind {
        resolve_callee(owner, callee, functions)
    } else {
        None
    }
}

fn callee_display_name(func: &Expr) -> String {
    match &func.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Path(segs) => segs.join("::"),
        _ => "<fn>".to_string(),
    }
}

fn resolve_callee(
    owner: &Scope,
    callee: &str,
    functions: &HashMap<(Scope, String), FnInfo>,
) -> Option<(Scope, String)> {
    if functions.contains_key(&(owner.clone(), callee.to_string())) {
        Some((owner.clone(), callee.to_string()))
    } else if !matches!(owner, Scope::Common | Scope::Module(_))
        && functions.contains_key(&(Scope::Common, callee.to_string()))
    {
        Some((Scope::Common, callee.to_string()))
    } else {
        None
    }
}

fn walk_statements_scoped<'a>(
    stmts: &'a [Stmt],
    lowered: &'a HashMap<usize, Expr>,
    bound_lambdas: &mut Vec<&'a [String]>,
    visit: &mut impl FnMut(&'a Expr, &[&'a [String]]),
) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                targets
                    .iter()
                    .for_each(|t| walk_expr_scoped(t, lowered, bound_lambdas, visit));
                walk_expr_scoped(value, lowered, bound_lambdas, visit);
            }
            StmtKind::TypedAssign { value, .. } => {
                walk_expr_scoped(value, lowered, bound_lambdas, visit);
            }
            StmtKind::AugAssign { target, value, .. } => {
                walk_expr_scoped(target, lowered, bound_lambdas, visit);
                walk_expr_scoped(value, lowered, bound_lambdas, visit);
            }
            StmtKind::Expr(expr) | StmtKind::Assert(expr) => {
                walk_expr_scoped(expr, lowered, bound_lambdas, visit)
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    walk_expr_scoped(cond.expr(), lowered, bound_lambdas, visit);
                    walk_statements_scoped(body, lowered, bound_lambdas, visit);
                }
                otherwise
                    .iter()
                    .for_each(|body| walk_statements_scoped(body, lowered, bound_lambdas, visit));
            }
            StmtKind::Match { subject, arms } => {
                walk_expr_scoped(subject, lowered, bound_lambdas, visit);
                for arm in arms {
                    arm.guard
                        .iter()
                        .for_each(|g| walk_expr_scoped(g, lowered, bound_lambdas, visit));
                    walk_statements_scoped(&arm.body, lowered, bound_lambdas, visit);
                }
            }
            StmtKind::While { cond, body } => {
                walk_expr_scoped(cond.expr(), lowered, bound_lambdas, visit);
                walk_statements_scoped(body, lowered, bound_lambdas, visit);
            }
            StmtKind::For { iter, body, .. } => {
                walk_expr_scoped(iter, lowered, bound_lambdas, visit);
                walk_statements_scoped(body, lowered, bound_lambdas, visit);
            }
            StmtKind::Return(value) => value
                .iter()
                .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit)),
            StmtKind::Unsafe { body } => {
                walk_statements_scoped(body, lowered, bound_lambdas, visit)
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                walk_statements_scoped(body, lowered, bound_lambdas, visit);
                otherwise
                    .iter()
                    .for_each(|b| walk_statements_scoped(b, lowered, bound_lambdas, visit));
            }
            StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
}

pub(crate) fn walk_expr_scoped<'a>(
    expr: &'a Expr,
    lowered: &'a HashMap<usize, Expr>,
    bound_lambdas: &mut Vec<&'a [String]>,
    visit: &mut impl FnMut(&'a Expr, &[&'a [String]]),
) {
    if let Some(low) = lowered.get(&expr.id) {
        walk_expr_scoped(low, lowered, bound_lambdas, visit);
        return;
    }
    visit(expr, bound_lambdas);
    match &expr.kind {
        ExprKind::TemplateArg {
            ordinary: operand, ..
        }
        | ExprKind::Unary { operand, .. }
        | ExprKind::Not(operand)
        | ExprKind::Unwrap(operand) => walk_expr_scoped(operand, lowered, bound_lambdas, visit),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Coalesce { lhs, rhs }
        | ExprKind::Pipe { lhs, rhs, .. } => {
            walk_expr_scoped(lhs, lowered, bound_lambdas, visit);
            walk_expr_scoped(rhs, lowered, bound_lambdas, visit);
        }
        ExprKind::PipeBind(pb) => {
            walk_expr_scoped(&pb.input, lowered, bound_lambdas, visit);
            bound_lambdas.push(std::slice::from_ref(&pb.var));
            walk_expr_scoped(&pb.body, lowered, bound_lambdas, visit);
            bound_lambdas.pop();
        }
        ExprKind::Range { start, stop, .. } => {
            walk_expr_scoped(start, lowered, bound_lambdas, visit);
            walk_expr_scoped(stop, lowered, bound_lambdas, visit);
        }
        ExprKind::Compare { first, rest } => {
            walk_expr_scoped(first, lowered, bound_lambdas, visit);
            rest.iter()
                .for_each(|(_, e)| walk_expr_scoped(e, lowered, bound_lambdas, visit));
        }
        ExprKind::Boolean { operands, .. } => operands
            .iter()
            .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit)),
        ExprKind::Call { func, args } => {
            walk_expr_scoped(func, lowered, bound_lambdas, visit);
            args.iter()
                .for_each(|a| walk_expr_scoped(&a.value, lowered, bound_lambdas, visit));
        }
        ExprKind::Method { recv, args, .. } => {
            walk_expr_scoped(recv, lowered, bound_lambdas, visit);
            args.iter()
                .for_each(|a| walk_expr_scoped(&a.value, lowered, bound_lambdas, visit));
        }
        ExprKind::Index { recv, index } => {
            walk_expr_scoped(recv, lowered, bound_lambdas, visit);
            walk_expr_scoped(index, lowered, bound_lambdas, visit);
        }
        ExprKind::IndexDefault {
            recv,
            index,
            default,
        } => {
            walk_expr_scoped(recv, lowered, bound_lambdas, visit);
            walk_expr_scoped(index, lowered, bound_lambdas, visit);
            walk_expr_scoped(default, lowered, bound_lambdas, visit);
        }
        ExprKind::Attr { recv, .. } => walk_expr_scoped(recv, lowered, bound_lambdas, visit),
        ExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => {
            walk_expr_scoped(recv, lowered, bound_lambdas, visit);
            start
                .iter()
                .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
            stop.iter()
                .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
            step.iter()
                .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
        }
        ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
            items
                .iter()
                .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
        }
        ExprKind::Dict(pairs) => pairs.iter().for_each(|(k, v)| {
            walk_expr_scoped(k, lowered, bound_lambdas, visit);
            walk_expr_scoped(v, lowered, bound_lambdas, visit);
        }),
        ExprKind::Lambda { params, body } => {
            bound_lambdas.push(params.as_slice());
            walk_expr_scoped(body, lowered, bound_lambdas, visit);
            bound_lambdas.pop();
        }
        ExprKind::Comprehension { expr, clauses } | ExprKind::SetComp { expr, clauses } => {
            walk_expr_scoped(expr, lowered, bound_lambdas, visit);
            for clause in clauses {
                walk_expr_scoped(&clause.iter, lowered, bound_lambdas, visit);
                clause
                    .cond
                    .iter()
                    .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
            }
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            walk_expr_scoped(key, lowered, bound_lambdas, visit);
            walk_expr_scoped(value, lowered, bound_lambdas, visit);
            for clause in clauses {
                walk_expr_scoped(&clause.iter, lowered, bound_lambdas, visit);
                clause
                    .cond
                    .iter()
                    .for_each(|e| walk_expr_scoped(e, lowered, bound_lambdas, visit));
            }
        }
        ExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => {
            walk_expr_scoped(cond, lowered, bound_lambdas, visit);
            walk_expr_scoped(then, lowered, bound_lambdas, visit);
            walk_expr_scoped(otherwise, lowered, bound_lambdas, visit);
        }
        ExprKind::Match { subject, arms } => {
            walk_expr_scoped(subject, lowered, bound_lambdas, visit);
            for arm in arms {
                arm.guard
                    .iter()
                    .for_each(|g| walk_expr_scoped(g, lowered, bound_lambdas, visit));
                walk_expr_scoped(&arm.body, lowered, bound_lambdas, visit);
            }
        }
        ExprKind::DoBlock { stmts, result }
        | ExprKind::UnsafeBlock { stmts, result }
        | ExprKind::AsyncBlock { stmts, result, .. } => {
            walk_statements_scoped(stmts, lowered, bound_lambdas, visit);
            if let Some(res) = result {
                walk_expr_scoped(res, lowered, bound_lambdas, visit);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                walk_expr_scoped(v, lowered, bound_lambdas, visit);
            }
        }
        ExprKind::Try(inner) | ExprKind::Await(inner) | ExprKind::Cast { expr: inner, .. } => {
            walk_expr_scoped(inner, lowered, bound_lambdas, visit)
        }
        ExprKind::MacroCall { .. }
        | ExprKind::Int { .. }
        | ExprKind::Float(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Null
        | ExprKind::It
        | ExprKind::Path(_)
        | ExprKind::Name(_) => {}
    }
}

fn is_common_root(
    expr: &Expr,
    lowered: &HashMap<usize, Expr>,
    common: &BTreeSet<String>,
    vars: &HashMap<(Scope, String), Type>,
    names: &HashMap<usize, String>,
    caller_fn_scope: Option<&Scope>,
    bound_lambdas: &[&[String]],
) -> Option<String> {
    let (root_expr, x) = place_root_expr(expr, lowered)?;
    if !common.contains(x) {
        return None;
    }
    // переменная цикла или включения затеняет общую (суффикс `#N`)
    if names
        .get(&root_expr.id)
        .is_none_or(|internal| internal.contains('#'))
    {
        return None;
    }
    // параметр объемлющей стрелочной функции затеняет общую
    if bound_lambdas.iter().any(|ps| ps.iter().any(|p| p == x)) {
        return None;
    }
    // локальная переменная или параметр вызывающей функции затеняет общую
    if let Some(fn_scope) = caller_fn_scope
        && vars.contains_key(&(fn_scope.clone(), x.to_string()))
    {
        return None;
    }
    Some(x.to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_indirect_common_mutations_with_modules(
    program: &Program,
    _modules: &[crate::module_graph::LoadedModule],
    _root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    mutated_where: &mut HashMap<Scope, BTreeSet<String>>,
) {
    let common: BTreeSet<String> = vars
        .keys()
        .filter(|(scope, name)| *scope == Scope::Common && !name.contains('#'))
        .map(|(_, name)| name.clone())
        .collect();
    if common.is_empty() {
        return;
    }
    for section in &program.sections {
        let owner = section_scope(section.kind);
        for stmt in &section.body {
            let StmtKind::FnDef { name, body, .. } = &stmt.kind else {
                continue;
            };
            let fn_scope = Scope::Fn {
                section: section.kind,
                name: name.clone(),
            };
            let mut bound = Vec::new();
            walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
                let (key, call_args): ((Scope, String), Vec<&Expr>) = match &expr.kind {
                    ExprKind::Call { func, args } => {
                        let Some(key) =
                            resolve_callee_expr(&owner, func, functions, resolved_call_targets)
                        else {
                            return;
                        };
                        (key, args.iter().map(|a| &a.value).collect())
                    }
                    ExprKind::Method { recv, args, .. } => {
                        let Some(key) = resolved_call_targets.get(&expr.id).cloned() else {
                            return;
                        };
                        let arity = functions.get(&key).map_or(0, |f| f.params.len());
                        let mut all = Vec::with_capacity(args.len() + 1);
                        if arity == args.len() + 1 {
                            all.push(recv.as_ref());
                        }
                        all.extend(args.iter().map(|a| &a.value));
                        (key, all)
                    }
                    _ => return,
                };
                let Some(param_modes) = modes.get(&key) else {
                    return;
                };
                if param_modes.len() != call_args.len() {
                    return;
                }
                for (idx, arg_expr) in call_args.iter().enumerate() {
                    if param_modes[idx] != ParamMode::Mutate {
                        continue;
                    }
                    if let Some(x) = is_common_root(
                        arg_expr,
                        lowered,
                        &common,
                        vars,
                        names,
                        Some(&fn_scope),
                        bound,
                    ) {
                        mutated_where.entry(fn_scope.clone()).or_default().insert(x);
                    }
                }
            });
        }
    }
}

type CommonAccess = (
    HashMap<(Scope, String), BTreeSet<String>>,
    HashMap<(Scope, String), BTreeSet<String>>,
);

/// Транзитивные чтения и изменения общих переменных для каждой функции пользователя.
#[allow(clippy::too_many_arguments)]
fn transitive_common_access(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    vars: &HashMap<(Scope, String), Type>,
    names: &HashMap<usize, String>,
    common: &BTreeSet<String>,
) -> CommonAccess {
    let mut trans_reads: HashMap<(Scope, String), BTreeSet<String>> = HashMap::new();
    for (scope, read_names) in common_reads {
        let owner = lambda_roots.get(scope).unwrap_or(scope);
        if let Scope::Fn { section, name } = owner
            && !name.starts_with('λ')
        {
            let key = (section_scope(*section), name.clone());
            for n in read_names {
                if common.contains(n) && !vars.contains_key(&(owner.clone(), n.clone())) {
                    trans_reads
                        .entry(key.clone())
                        .or_default()
                        .insert(n.clone());
                }
            }
        }
    }
    let mut trans_muts: HashMap<(Scope, String), BTreeSet<String>> = HashMap::new();
    for (scope, mut_names) in mutated_where {
        let owner = lambda_roots.get(scope).unwrap_or(scope);
        if let Scope::Fn { section, name } = owner
            && !name.starts_with('λ')
        {
            let key = (section_scope(*section), name.clone());
            for n in mut_names {
                if common.contains(n) && !vars.contains_key(&(owner.clone(), n.clone())) {
                    trans_muts.entry(key.clone()).or_default().insert(n.clone());
                }
            }
        }
    }
    // рёбра вызовов между функциями пользователя
    let mut edges: Vec<((Scope, String), (Scope, String))> = Vec::new();
    for section in &program.sections {
        let owner = section_scope(section.kind);
        for stmt in &section.body {
            let StmtKind::FnDef { name, params, body } = &stmt.kind else {
                continue;
            };
            let fn_scope = Scope::Fn {
                section: section.kind,
                name: name.clone(),
            };
            let caller = (owner.clone(), name.clone());
            let mut bound: Vec<&[String]> = vec![params.as_slice()];
            walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
                if let ExprKind::Call { func, .. } = &expr.kind {
                    if let Some(target) = resolved_call_targets.get(&func.id) {
                        edges.push((caller.clone(), target.clone()));
                    } else if let ExprKind::Name(callee) = &func.kind
                        && !vars.contains_key(&(fn_scope.clone(), callee.clone()))
                        && !bound.iter().any(|ps| ps.iter().any(|p| p == callee))
                        && !names.get(&func.id).is_some_and(|n| n.contains('#'))
                        && let Some(target) = resolve_callee(&owner, callee, functions)
                    {
                        edges.push((caller.clone(), target));
                    }
                }
            });
        }
    }
    propagate_access(&mut trans_reads, &edges);
    propagate_access(&mut trans_muts, &edges);
    (trans_reads, trans_muts)
}

/// Распространяет зависимости по рёбрам вызовов, включая циклы взаимной рекурсии.
pub(crate) fn propagate_access<'a, K: Clone + Eq + std::hash::Hash + 'a>(
    access: &mut HashMap<K, BTreeSet<String>>,
    edges: impl IntoIterator<Item = &'a (K, K)> + Copy,
) {
    loop {
        let mut progress = false;
        for (caller, callee) in edges {
            if let Some(fields) = access.get(callee).cloned() {
                let entry = access.entry(caller.clone()).or_default();
                let before = entry.len();
                entry.extend(fields);
                progress |= entry.len() != before;
            }
        }
        if !progress {
            break;
        }
    }
}

fn is_mutating_method(name: &str) -> bool {
    matches!(
        name,
        "append"
            | "push"
            | "clear"
            | "extend"
            | "pop"
            | "insert"
            | "remove"
            | "sort"
            | "sorted!"
            | "reverse"
            | "rotate!"
            | "roll!"
            | "rotate_to!"
            | "roll_to!"
            | "update"
            | "add"
            | "discard"
    )
}

fn collect_unshadowed_reassigned_in_block(
    stmts: &[Stmt],
    params: &[String],
    names: &HashMap<usize, String>,
    typed_assign_vars: &HashMap<usize, String>,
    bound: &[&[String]],
    out: &mut HashSet<String>,
) {
    fn target_exprs<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &expr.kind {
            ExprKind::Name(_) => out.push(expr),
            ExprKind::Tuple(parts) => {
                for p in parts {
                    target_exprs(p, out);
                }
            }
            _ => {}
        }
    }
    fn walk(
        stmts: &[Stmt],
        params: &[String],
        names: &HashMap<usize, String>,
        typed_assign_vars: &HashMap<usize, String>,
        bound: &[&[String]],
        inherited_let: &HashSet<String>,
        out: &mut HashSet<String>,
    ) {
        let mut let_bound: HashSet<String> = inherited_let.clone();
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Unsafe { body } => walk(
                    body,
                    params,
                    names,
                    typed_assign_vars,
                    bound,
                    &let_bound,
                    out,
                ),
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    walk(
                        body,
                        params,
                        names,
                        typed_assign_vars,
                        bound,
                        &let_bound,
                        out,
                    );
                    if let Some(alt) = otherwise {
                        walk(
                            alt,
                            params,
                            names,
                            typed_assign_vars,
                            bound,
                            &let_bound,
                            out,
                        );
                    }
                }
                StmtKind::Assign { targets, .. } => {
                    let mut leaves = Vec::new();
                    for t in targets {
                        target_exprs(t, &mut leaves);
                    }
                    for leaf in leaves {
                        if let ExprKind::Name(n) = &leaf.kind
                            && n != "_"
                            && params.contains(n)
                            && !let_bound.contains(n)
                            && !bound.iter().any(|ps| ps.iter().any(|p| p == n))
                            && !names.get(&leaf.id).is_some_and(|s| s.contains('#'))
                        {
                            out.insert(n.clone());
                        }
                    }
                }
                StmtKind::TypedAssign {
                    name, is_let: true, ..
                } => {
                    if name != "_" {
                        let_bound.insert(name.clone());
                    }
                }
                StmtKind::TypedAssign {
                    name,
                    is_let: false,
                    ..
                } => {
                    if name != "_"
                        && params.contains(name)
                        && !let_bound.contains(name)
                        && !bound.iter().any(|ps| ps.iter().any(|p| p == name))
                        && !typed_assign_vars
                            .get(&stmt.id)
                            .is_some_and(|s| s.contains('#'))
                    {
                        out.insert(name.clone());
                    }
                }
                StmtKind::AugAssign { target, .. } => {
                    let mut leaves = Vec::new();
                    target_exprs(target, &mut leaves);
                    for leaf in leaves {
                        if let ExprKind::Name(n) = &leaf.kind
                            && n != "_"
                            && params.contains(n)
                            && !let_bound.contains(n)
                            && !bound.iter().any(|ps| ps.iter().any(|p| p == n))
                            && !names.get(&leaf.id).is_some_and(|s| s.contains('#'))
                        {
                            out.insert(n.clone());
                        }
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        let mut pat_names = HashSet::new();
                        if let Cond::Let { pattern, .. } = cond {
                            collect_pat_names(pattern, &mut pat_names);
                        }
                        if pat_names.is_empty() {
                            walk(
                                body,
                                params,
                                names,
                                typed_assign_vars,
                                bound,
                                &let_bound,
                                out,
                            );
                        } else {
                            let extra: Vec<String> = pat_names.into_iter().collect();
                            let mut next_bound = bound.to_vec();
                            next_bound.push(&extra);
                            walk(
                                body,
                                params,
                                names,
                                typed_assign_vars,
                                &next_bound,
                                &let_bound,
                                out,
                            );
                        }
                    }
                    if let Some(alt) = otherwise {
                        walk(
                            alt,
                            params,
                            names,
                            typed_assign_vars,
                            bound,
                            &let_bound,
                            out,
                        );
                    }
                }
                StmtKind::While { cond, body } => {
                    let mut pat_names = HashSet::new();
                    if let Cond::Let { pattern, .. } = cond {
                        collect_pat_names(pattern, &mut pat_names);
                    }
                    if pat_names.is_empty() {
                        walk(
                            body,
                            params,
                            names,
                            typed_assign_vars,
                            bound,
                            &let_bound,
                            out,
                        );
                    } else {
                        let extra: Vec<String> = pat_names.into_iter().collect();
                        let mut next_bound = bound.to_vec();
                        next_bound.push(&extra);
                        walk(
                            body,
                            params,
                            names,
                            typed_assign_vars,
                            &next_bound,
                            &let_bound,
                            out,
                        );
                    }
                }
                StmtKind::For { pattern, body, .. } => {
                    let mut pat_names = HashSet::new();
                    collect_pat_names(pattern, &mut pat_names);
                    if pat_names.is_empty() {
                        walk(
                            body,
                            params,
                            names,
                            typed_assign_vars,
                            bound,
                            &let_bound,
                            out,
                        );
                    } else {
                        let extra: Vec<String> = pat_names.into_iter().collect();
                        let mut next_bound = bound.to_vec();
                        next_bound.push(&extra);
                        walk(
                            body,
                            params,
                            names,
                            typed_assign_vars,
                            &next_bound,
                            &let_bound,
                            out,
                        );
                    }
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        let mut pat_names = HashSet::new();
                        collect_match_pat_names(&arm.pat, &mut pat_names);
                        if pat_names.is_empty() {
                            walk(
                                &arm.body,
                                params,
                                names,
                                typed_assign_vars,
                                bound,
                                &let_bound,
                                out,
                            );
                        } else {
                            let extra: Vec<String> = pat_names.into_iter().collect();
                            let mut next_bound = bound.to_vec();
                            next_bound.push(&extra);
                            walk(
                                &arm.body,
                                params,
                                names,
                                typed_assign_vars,
                                &next_bound,
                                &let_bound,
                                out,
                            );
                        }
                    }
                }
                StmtKind::FnDef { body, .. } => walk(
                    body,
                    params,
                    names,
                    typed_assign_vars,
                    bound,
                    &let_bound,
                    out,
                ),
                _ => {}
            }
        }
    }
    let empty_let = HashSet::new();
    walk(
        stmts,
        params,
        names,
        typed_assign_vars,
        bound,
        &empty_let,
        out,
    );
}

fn collect_pat_names(pattern: &Pattern, out: &mut HashSet<String>) {
    match pattern {
        Pattern::Wild => {}
        Pattern::Name(n) => {
            out.insert(n.clone());
        }
        Pattern::Tuple { parts, .. } => {
            for p in parts {
                collect_pat_names(p, out);
            }
        }
    }
}

fn collect_match_pat_names(pat: &MatchPat, out: &mut HashSet<String>) {
    match pat {
        MatchPat::Name(n) => {
            out.insert(n.clone());
        }
        MatchPat::Tuple(ps) | MatchPat::Or(ps) => {
            for p in ps {
                collect_match_pat_names(p, out);
            }
        }
        MatchPat::List { prefix, rest } => {
            for p in prefix {
                collect_match_pat_names(p, out);
            }
            if let Some(r) = rest {
                collect_match_pat_names(r, out);
            }
        }
        MatchPat::Parse { inner: Some(p), .. } => {
            collect_match_pat_names(p, out);
        }
        MatchPat::Parse { inner: None, .. } => {}
        MatchPat::Variant { args, .. } => {
            for a in args {
                collect_match_pat_names(a, out);
            }
        }
        MatchPat::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_match_pat_names(p, out);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn check_inline_callback_mutations(
    containers: &[&Expr],
    args: &[Arg],
    outer_bound: &[&[String]],
    scope: &Scope,
    caller_fn_scope: Option<&Scope>,
    common: &BTreeSet<String>,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    trans_muts: &HashMap<(Scope, String), BTreeSet<String>>,
    vars: &HashMap<(Scope, String), Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    stored_lambdas: &HashSet<usize>,
    typed_assign_vars: &HashMap<usize, String>,
    errors: &mut Vec<CompileError>,
) {
    let outer_depth = outer_bound.len();
    for container_expr in containers {
        let Some((container_root, root_name)) = place_root_expr(container_expr, lowered) else {
            continue;
        };
        let container_is_common = is_common_root(
            container_expr,
            lowered,
            common,
            vars,
            names,
            caller_fn_scope,
            outer_bound,
        )
        .is_some();
        for arg in args {
            let lam_expr = lowered.get(&arg.value.id).unwrap_or(&arg.value);
            let ExprKind::Lambda {
                params: lam_params,
                body: lam_body,
            } = &lam_expr.kind
            else {
                continue;
            };
            if stored_lambdas.contains(&lam_expr.id) {
                continue;
            }
            let mut inner_bound = outer_bound.to_vec();
            inner_bound.push(lam_params.as_slice());
            let mut mutated = false;
            walk_expr_scoped(
                lam_body,
                lowered,
                &mut inner_bound,
                &mut |sub, inner_bound| {
                    if mutated {
                        return;
                    }
                    let same_var = |target: &Expr| -> bool {
                        let Some((target_root, target_name)) = place_root_expr(target, lowered)
                        else {
                            return false;
                        };
                        target_name == root_name
                            && names.get(&target_root.id) == names.get(&container_root.id)
                            && !inner_bound[outer_depth..]
                                .iter()
                                .any(|ps| ps.iter().any(|p| p == target_name))
                    };
                    match &sub.kind {
                        ExprKind::Method { recv, name, .. } if is_mutating_method(name) => {
                            if same_var(recv) {
                                mutated = true;
                            }
                        }
                        ExprKind::DoBlock { stmts, .. }
                        | ExprKind::UnsafeBlock { stmts, .. }
                        | ExprKind::AsyncBlock { stmts, .. } => {
                            fn walk_targets(
                                ss: &[Stmt],
                                root_name: &str,
                                container_internal: Option<&str>,
                                outer_shadowed: bool,
                                typed_assign_vars: &HashMap<usize, String>,
                                same_var: &impl Fn(&Expr) -> bool,
                                mutated: &mut bool,
                            ) {
                                for s in ss {
                                    if *mutated {
                                        return;
                                    }
                                    match &s.kind {
                                        StmtKind::Assign { targets, .. } => {
                                            for t in targets {
                                                if same_var(t) {
                                                    *mutated = true;
                                                    return;
                                                }
                                            }
                                        }
                                        StmtKind::TypedAssign {
                                            is_let: false,
                                            name,
                                            ..
                                        } if name != "_"
                                            && name == root_name
                                            && !outer_shadowed =>
                                        {
                                            let internal =
                                                typed_assign_vars.get(&s.id).map(String::as_str);
                                            if internal.is_none() || internal == container_internal
                                            {
                                                *mutated = true;
                                                return;
                                            }
                                        }
                                        StmtKind::AugAssign { target, .. } => {
                                            if same_var(target) {
                                                *mutated = true;
                                                return;
                                            }
                                        }
                                        StmtKind::If { arms, otherwise } => {
                                            for (_, b) in arms {
                                                walk_targets(
                                                    b,
                                                    root_name,
                                                    container_internal,
                                                    outer_shadowed,
                                                    typed_assign_vars,
                                                    same_var,
                                                    mutated,
                                                );
                                            }
                                            if let Some(b) = otherwise {
                                                walk_targets(
                                                    b,
                                                    root_name,
                                                    container_internal,
                                                    outer_shadowed,
                                                    typed_assign_vars,
                                                    same_var,
                                                    mutated,
                                                );
                                            }
                                        }
                                        StmtKind::Match { arms, .. } => {
                                            for a in arms {
                                                walk_targets(
                                                    &a.body,
                                                    root_name,
                                                    container_internal,
                                                    outer_shadowed,
                                                    typed_assign_vars,
                                                    same_var,
                                                    mutated,
                                                );
                                            }
                                        }
                                        StmtKind::While { body, .. }
                                        | StmtKind::For { body, .. }
                                        | StmtKind::Unsafe { body } => {
                                            walk_targets(
                                                body,
                                                root_name,
                                                container_internal,
                                                outer_shadowed,
                                                typed_assign_vars,
                                                same_var,
                                                mutated,
                                            );
                                        }
                                        StmtKind::When {
                                            body, otherwise, ..
                                        } => {
                                            walk_targets(
                                                body,
                                                root_name,
                                                container_internal,
                                                outer_shadowed,
                                                typed_assign_vars,
                                                same_var,
                                                mutated,
                                            );
                                            if let Some(b) = otherwise {
                                                walk_targets(
                                                    b,
                                                    root_name,
                                                    container_internal,
                                                    outer_shadowed,
                                                    typed_assign_vars,
                                                    same_var,
                                                    mutated,
                                                );
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            let outer_shadowed = inner_bound[outer_depth..]
                                .iter()
                                .any(|ps| ps.iter().any(|p| p == root_name));
                            walk_targets(
                                stmts,
                                root_name,
                                names.get(&container_root.id).map(String::as_str),
                                outer_shadowed,
                                typed_assign_vars,
                                &same_var,
                                &mut mutated,
                            );
                        }
                        ExprKind::Call {
                            func,
                            args: sub_args,
                        } => {
                            let ExprKind::Name(callee) = &func.kind else {
                                return;
                            };
                            if let Some(key) = resolve_callee(scope, callee, functions) {
                                if let Some(param_modes) = modes.get(&key)
                                    && param_modes.len() == sub_args.len()
                                {
                                    for (sub_arg, mode) in sub_args.iter().zip(param_modes) {
                                        if *mode == ParamMode::Mutate && same_var(&sub_arg.value) {
                                            mutated = true;
                                            return;
                                        }
                                    }
                                }
                                if container_is_common
                                    && trans_muts.get(&key).is_some_and(|s| s.contains(root_name))
                                {
                                    mutated = true;
                                }
                            } else if matches!(
                                callee.as_str(),
                                "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
                            ) && let Some(first_pos) =
                                sub_args.iter().find(|a| a.name.is_none())
                                && same_var(&first_pos.value)
                            {
                                mutated = true;
                            }
                        }
                        _ => {}
                    }
                },
            );
            if mutated {
                errors.push(error_at_expr(
                    lam_expr,
                    format!(
                        "нельзя изменять контейнер «{root_name}» внутри переданной ему стрелочной функции"
                    ),
                ));
            }
        }
    }
}

fn error_at_expr(expr: &Expr, message: impl Into<String>) -> CompileError {
    if expr.col > 0 {
        CompileError::with_col(expr.line, expr.col, message)
    } else {
        CompileError::new(expr.line, message)
    }
}

/// Один контейнер в двух аргументах вызова, которые функция читает или меняет по ссылке,
/// либо общий контейнер, переданный параметром функции, которая сама обращается к нему
/// (при изменении хотя бы с одной стороны): обе ссылки на него Rust не пропустит.
/// Возвращаются ошибки с номером строки вызова.
#[allow(clippy::too_many_arguments)]
pub fn aliasing_errors(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    expr_types: &HashMap<usize, Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    constants: &BTreeSet<String>,
    stored_lambdas: &HashSet<usize>,
) -> Vec<CompileError> {
    aliasing_errors_with_modules(
        program,
        &[],
        None,
        functions,
        modes,
        vars,
        expr_types,
        names,
        lowered,
        &HashMap::new(),
        common_reads,
        mutated_where,
        lambda_roots,
        constants,
        stored_lambdas,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn aliasing_errors_with_modules(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    expr_types: &HashMap<usize, Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    constants: &BTreeSet<String>,
    stored_lambdas: &HashSet<usize>,
) -> Vec<CompileError> {
    aliasing_errors_with_modules_and_impls(
        program,
        modules,
        root_module_id,
        functions,
        modes,
        vars,
        expr_types,
        names,
        lowered,
        resolved_call_targets,
        &HashMap::new(),
        common_reads,
        mutated_where,
        lambda_roots,
        constants,
        stored_lambdas,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn aliasing_errors_with_modules_and_impls(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    expr_types: &HashMap<usize, Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    impl_targets: &HashMap<usize, crate::types::TypeId>,
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    constants: &BTreeSet<String>,
    stored_lambdas: &HashSet<usize>,
) -> Vec<CompileError> {
    aliasing_errors_full(
        program,
        modules,
        root_module_id,
        functions,
        modes,
        vars,
        expr_types,
        names,
        lowered,
        resolved_call_targets,
        impl_targets,
        common_reads,
        mutated_where,
        lambda_roots,
        constants,
        stored_lambdas,
        &HashSet::new(),
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn aliasing_errors_full(
    program: &Program,
    modules: &[crate::module_graph::LoadedModule],
    root_module_id: Option<usize>,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    expr_types: &HashMap<usize, Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
    resolved_call_targets: &HashMap<usize, (Scope, String)>,
    impl_targets: &HashMap<usize, crate::types::TypeId>,
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    constants: &BTreeSet<String>,
    stored_lambdas: &HashSet<usize>,
    module_constants: &HashSet<(usize, String)>,
    imported_consts_by_mod: &HashMap<usize, HashMap<String, (usize, String)>>,
    resolved_refs: &HashMap<usize, ResolvedRef>,
    typed_assign_vars: &HashMap<usize, String>,
) -> Vec<CompileError> {
    let common: BTreeSet<String> = vars
        .keys()
        .filter(|(scope, name)| *scope == Scope::Common && !name.contains('#'))
        .map(|(_, name)| name.clone())
        .collect();
    let (trans_reads, trans_muts) = transitive_common_access(
        program,
        functions,
        lowered,
        resolved_call_targets,
        common_reads,
        mutated_where,
        lambda_roots,
        vars,
        names,
        &common,
    );
    let visible_consts_for_owner = |owner: &Scope| -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mod_id = match owner {
            Scope::Module(m) => Some(*m),
            _ => {
                out.extend(constants.iter().cloned());
                root_module_id
            }
        };
        if let Some(mid) = mod_id {
            for (m, cname) in module_constants {
                if *m == mid {
                    out.insert(cname.clone());
                }
            }
            if let Some(imports) = imported_consts_by_mod.get(&mid) {
                for (alias, (target_id, orig_name)) in imports {
                    if module_constants.contains(&(*target_id, orig_name.clone())) {
                        out.insert(alias.clone());
                    }
                }
            }
        }
        out
    };
    let mut errors = Vec::new();
    let mut check = |body: &[Stmt], scope: &Scope, caller_fn_scope: Option<&Scope>| {
        let visible_consts = visible_consts_for_owner(scope);
        let mut bound = Vec::new();
        walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
            let (callee, key, call_args): (String, (Scope, String), Vec<&Expr>) = match &expr.kind {
                ExprKind::Method { recv, name, args } => {
                    if let Some(key) = resolved_call_targets.get(&expr.id).cloned() {
                        let arity = functions.get(&key).map_or(0, |f| f.params.len());
                        let mut all = Vec::with_capacity(args.len() + 1);
                        if arity == args.len() + 1 {
                            all.push(recv.as_ref());
                        }
                        all.extend(args.iter().map(|a| &a.value));
                        (name.clone(), key, all)
                    } else {
                        let mut borrowed: Vec<&Expr> = vec![recv];
                        if name == "bfs_multi"
                            && let Some(starts) = args.iter().find(|a| a.name.is_none())
                        {
                            borrowed.push(&starts.value);
                        }
                        check_inline_callback_mutations(
                            &borrowed,
                            args,
                            bound,
                            scope,
                            caller_fn_scope,
                            &common,
                            functions,
                            modes,
                            &trans_muts,
                            vars,
                            names,
                            lowered,
                            stored_lambdas,
                            typed_assign_vars,
                            &mut errors,
                        );
                        return;
                    }
                }
                ExprKind::Call { func, args } => {
                    let callee = callee_display_name(func);
                    let Some(key) =
                        resolve_callee_expr(scope, func, functions, resolved_call_targets)
                    else {
                        if let ExprKind::Name(cname) = &func.kind
                            && matches!(
                                cname.as_str(),
                                "sorted"
                                    | "sorted!"
                                    | "min"
                                    | "max"
                                    | "count"
                                    | "group_by"
                                    | "bfs_multi"
                                    | "components"
                                    | "tap"
                            )
                            && let Some(first_pos) = args.iter().find(|a| a.name.is_none())
                        {
                            check_inline_callback_mutations(
                                &[&first_pos.value],
                                args,
                                bound,
                                scope,
                                caller_fn_scope,
                                &common,
                                functions,
                                modes,
                                &trans_muts,
                                vars,
                                names,
                                lowered,
                                stored_lambdas,
                                typed_assign_vars,
                                &mut errors,
                            );
                        }
                        return;
                    };
                    (callee, key, args.iter().map(|a| &a.value).collect())
                }
                _ => return,
            };
            let Some(param_modes) = modes.get(&key) else {
                return;
            };
            if param_modes.len() != call_args.len() {
                return;
            }
            for (arg_expr, mode) in call_args.iter().zip(param_modes) {
                if *mode == ParamMode::Mutate && default_read(arg_expr, lowered) {
                    errors.push(error_at_expr(arg_expr, DEFAULT_READ_ONLY));
                }
                if *mode == ParamMode::Mutate && tuple_indexed(arg_expr, lowered, expr_types) {
                    errors.push(error_at_expr(
                        arg_expr,
                        "кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа",
                    ));
                }
                if *mode == ParamMode::Mutate
                    && let Some((root_expr, root_name)) = place_root_expr(arg_expr, lowered)
                    && !names.get(&root_expr.id).is_some_and(|n| n.contains('#'))
                    && bound.iter().any(|ps| ps.iter().any(|p| p == root_name))
                {
                    errors.push(error_at_expr(
                        arg_expr,
                        format!(
                            "параметр «{root_name}» стрелочной функции нельзя передавать в «{callee}», которая меняет аргумент — используйте обычную функцию fn"
                        ),
                    ));
                }
                if *mode == ParamMode::Mutate {
                    if let Some(c) = is_common_root(
                        arg_expr,
                        lowered,
                        &visible_consts,
                        vars,
                        names,
                        caller_fn_scope,
                        bound,
                    ) {
                        errors.push(error_at_expr(
                            arg_expr,
                            format!(
                                "константу «{c}» нельзя передавать в «{callee}», которая меняет аргумент — скопируйте её в переменную"
                            ),
                        ));
                    } else if let Some(c) = mod_const_path_root(arg_expr, lowered, resolved_refs) {
                        errors.push(error_at_expr(
                            arg_expr,
                            format!(
                                "константу «{c}» нельзя передавать в «{callee}», которая меняет аргумент — скопируйте её в переменную"
                            ),
                        ));
                    }
                }
            }
            for first in 0..call_args.len() {
                for second in first + 1..call_args.len() {
                    let (a, b) = (&param_modes[first], &param_modes[second]);
                    if *a != ParamMode::Mutate && *b != ParamMode::Mutate {
                        continue;
                    }
                    if *a == ParamMode::Value || *b == ParamMode::Value {
                        continue;
                    }
                    let (Some(x), Some(y)) = (
                        place_root(call_args[first], lowered),
                        place_root(call_args[second], lowered),
                    ) else {
                        continue;
                    };
                    if x != y {
                        continue;
                    }
                    let plain = matches!(call_args[first].kind, ExprKind::Name(_))
                        && matches!(call_args[second].kind, ExprKind::Name(_));
                    let both_change = *a == ParamMode::Mutate && *b == ParamMode::Mutate;
                    let message = if plain && both_change {
                        format!(
                            "один и тот же контейнер передан двум параметрам, которые функция «{callee}» меняет"
                        )
                    } else if plain {
                        format!(
                            "один и тот же контейнер передан двум параметрам функции «{callee}», и один из них она меняет"
                        )
                    } else {
                        format!(
                            "параметры функции «{callee}» получают части одного контейнера «{x}», и один из них она меняет: передайте контейнер один раз, а индексы — отдельно"
                        )
                    };
                    errors.push(error_at_expr(expr, message));
                }
            }
            if common.is_empty()
                || caller_fn_scope
                    .is_some_and(|s| matches!(s, Scope::ModFn { .. } | Scope::Test(_)))
            {
                return;
            }
            let mut reported_common: HashSet<String> = HashSet::new();
            for (idx, arg_expr) in call_args.iter().enumerate() {
                if param_modes[idx] == ParamMode::Value {
                    continue;
                }
                let Some(x) = is_common_root(
                    arg_expr,
                    lowered,
                    &common,
                    vars,
                    names,
                    caller_fn_scope,
                    bound,
                ) else {
                    continue;
                };
                let callee_muts = trans_muts.get(&key).is_some_and(|s| s.contains(&x));
                let callee_reads = trans_reads.get(&key).is_some_and(|s| s.contains(&x));
                if (callee_muts || (param_modes[idx] == ParamMode::Mutate && callee_reads))
                    && reported_common.insert(x.clone())
                {
                    errors.push(error_at_expr(
                        expr,
                        format!(
                            "общий контейнер «{x}» передан параметром функции «{callee}», которая сама обращается к «{x}»"
                        ),
                    ));
                }
            }
        });
    };
    for section in &program.sections {
        let owner = section_scope(section.kind);
        check(&section.body, &owner, None);
        for stmt in &section.body {
            if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                let fn_scope = Scope::Fn {
                    section: section.kind,
                    name: name.clone(),
                };
                check(body, &owner, Some(&fn_scope));
            }
        }
    }
    if let Some(root_id) = root_module_id {
        let owner = Scope::Module(root_id);
        for item in &program.items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                        let fn_scope = Scope::ModFn {
                            module_id: root_id,
                            name: name.clone(),
                        };
                        check(body, &owner, Some(&fn_scope));
                    }
                }
                TopItem::Test(t) => {
                    let tscope = Scope::Test(t.id);
                    check(&t.body, &owner, Some(&tscope));
                }
                TopItem::Const(_)
                | TopItem::Struct(_)
                | TopItem::Union(_)
                | TopItem::Bitfield(_)
                | TopItem::Enum(_)
                | TopItem::TypeAlias(_)
                | TopItem::Extern(_)
                | TopItem::When(_) => {}
                TopItem::Impl(imp) => {
                    let tid_opt = impl_targets.get(&imp.id).copied();
                    for (_, m_stmt) in &imp.methods {
                        if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                            let fn_scope = tid_opt.map(|tid| Scope::ModFn {
                                module_id: root_id,
                                name: format!("__impl_{tid}_{name}"),
                            });
                            check(body, &owner, fn_scope.as_ref());
                        }
                    }
                }
            }
        }
    }
    for m in modules {
        let owner = Scope::Module(m.id);
        for item in &m.program.items {
            if let TopItem::Fn { stmt, .. } = item
                && let StmtKind::FnDef { name, body, .. } = &stmt.kind
            {
                let fn_scope = Scope::ModFn {
                    module_id: m.id,
                    name: name.clone(),
                };
                check(body, &owner, Some(&fn_scope));
            } else if let TopItem::Impl(imp) = item {
                let tid_opt = impl_targets.get(&imp.id).copied();
                for (_, m_stmt) in &imp.methods {
                    if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                        let fn_scope = tid_opt.map(|tid| Scope::ModFn {
                            module_id: m.id,
                            name: format!("__impl_{tid}_{name}"),
                        });
                        check(body, &owner, fn_scope.as_ref());
                    }
                }
            }
        }
    }
    errors
}

/// Функции, которым общая структура нужна изменяемой: они сами (или стрелочная функция в них)
/// меняют общую переменную на месте либо вызывают такую функцию.
pub fn ctx_mutable(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    lowered: &HashMap<usize, Expr>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    common: &BTreeSet<String>,
) -> HashSet<(Scope, String)> {
    let mut signatures: Vec<(Scope, Scope, Vec<String>, &[Stmt])> = Vec::new();
    let mut fn_shadows: HashMap<(Scope, String), HashSet<String>> = HashMap::new();
    for section in &program.sections {
        let owner = match section.kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        };
        for stmt in &section.body {
            if let StmtKind::FnDef { name, params, body } = &stmt.kind {
                let mut shadowed = direct_non_let_assigned_names(body);
                for p in params {
                    shadowed.insert(p.clone());
                }
                fn_shadows.insert((owner.clone(), name.clone()), shadowed);
                signatures.push((
                    owner.clone(),
                    Scope::Fn {
                        section: section.kind,
                        name: name.clone(),
                    },
                    params.clone(),
                    body.as_slice(),
                ));
            }
        }
    }
    let mut direct: HashSet<(Scope, String)> = HashSet::new();
    for (scope, names) in mutated_where {
        // место изменения — сама функция или стрелочная функция в ней
        let owner = lambda_roots.get(scope).unwrap_or(scope);
        if let Scope::Fn { section, name } = owner
            && !name.starts_with('λ')
        {
            let key = (
                match section {
                    SectionKind::Const | SectionKind::Common => Scope::Common,
                    other => Scope::Part(*other),
                },
                name.clone(),
            );
            let shadowed = fn_shadows.get(&key);
            if names
                .iter()
                .any(|n| common.contains(n) && !shadowed.is_some_and(|s| s.contains(n)))
            {
                direct.insert(key);
            }
        }
    }
    // вызовы между функциями пользователя
    let mut edges: Vec<((Scope, String), (Scope, String))> = Vec::new();
    for (owner, scope, params, body) in &signatures {
        let caller = match scope {
            Scope::Fn { section, name } => (
                match section {
                    SectionKind::Const | SectionKind::Common => Scope::Common,
                    other => Scope::Part(*other),
                },
                name.clone(),
            ),
            _ => unreachable!(),
        };
        let fn_shadowed: Vec<String> = fn_shadows
            .get(&caller)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_else(|| params.clone());
        let mut callees = Vec::new();
        collect_unshadowed_callees(body, lowered, &[&fn_shadowed], &mut callees);
        for callee in callees {
            if functions.contains_key(&(owner.clone(), callee.clone())) {
                edges.push((caller.clone(), (owner.clone(), callee)));
            } else if *owner != Scope::Common
                && functions.contains_key(&(Scope::Common, callee.clone()))
            {
                edges.push((caller.clone(), (Scope::Common, callee)));
            }
        }
    }
    loop {
        let mut progress = false;
        for (caller, callee) in &edges {
            if direct.contains(callee) && direct.insert(caller.clone()) {
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    direct
}

fn mod_const_path_root(
    expr: &Expr,
    lowered: &HashMap<usize, Expr>,
    resolved_refs: &HashMap<usize, ResolvedRef>,
) -> Option<String> {
    if let Some(low) = lowered.get(&expr.id) {
        return mod_const_path_root(low, lowered, resolved_refs);
    }
    match &expr.kind {
        ExprKind::Path(segs)
            if matches!(
                resolved_refs.get(&expr.id),
                Some(ResolvedRef::ModConst { .. })
            ) =>
        {
            Some(segs.join("::"))
        }
        ExprKind::Index { recv, .. } | ExprKind::Unwrap(recv) | ExprKind::Attr { recv, .. } => {
            mod_const_path_root(recv, lowered, resolved_refs)
        }
        _ => None,
    }
}

fn collect_unshadowed_callees(
    stmts: &[Stmt],
    lowered: &HashMap<usize, Expr>,
    bound: &[&[String]],
    out: &mut Vec<String>,
) {
    fn walk_expr_callees(
        expr: &Expr,
        lowered: &HashMap<usize, Expr>,
        bound: &mut Vec<Vec<String>>,
        out: &mut Vec<String>,
    ) {
        if let Some(low) = lowered.get(&expr.id) {
            walk_expr_callees(low, lowered, bound, out);
            return;
        }
        match &expr.kind {
            ExprKind::Call { func, args } => {
                if let ExprKind::Name(callee) = &func.kind
                    && !bound.iter().any(|ps| ps.iter().any(|p| p == callee))
                {
                    out.push(callee.clone());
                }
                walk_expr_callees(func, lowered, bound, out);
                for a in args {
                    walk_expr_callees(&a.value, lowered, bound, out);
                }
            }
            ExprKind::Lambda { params, body } => {
                bound.push(params.clone());
                walk_expr_callees(body, lowered, bound, out);
                bound.pop();
            }
            ExprKind::PipeBind(pb) => {
                walk_expr_callees(&pb.input, lowered, bound, out);
                bound.push(vec![pb.var.clone()]);
                walk_expr_callees(&pb.body, lowered, bound, out);
                bound.pop();
            }
            ExprKind::Match { subject, arms } => {
                walk_expr_callees(subject, lowered, bound, out);
                for arm in arms {
                    let mut p = HashSet::new();
                    collect_match_pat_names(&arm.pat, &mut p);
                    bound.push(p.into_iter().collect());
                    if let Some(g) = &arm.guard {
                        walk_expr_callees(g, lowered, bound, out);
                    }
                    walk_expr_callees(&arm.body, lowered, bound, out);
                    bound.pop();
                }
            }
            ExprKind::Comprehension {
                expr: item,
                clauses,
            }
            | ExprKind::SetComp {
                expr: item,
                clauses,
            } => {
                let mut pushed = 0usize;
                for c in clauses {
                    walk_expr_callees(&c.iter, lowered, bound, out);
                    let mut p = HashSet::new();
                    collect_pat_names(&c.pattern, &mut p);
                    bound.push(p.into_iter().collect());
                    pushed += 1;
                    if let Some(cond) = &c.cond {
                        walk_expr_callees(cond, lowered, bound, out);
                    }
                }
                walk_expr_callees(item, lowered, bound, out);
                for _ in 0..pushed {
                    bound.pop();
                }
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                let mut pushed = 0usize;
                for c in clauses {
                    walk_expr_callees(&c.iter, lowered, bound, out);
                    let mut p = HashSet::new();
                    collect_pat_names(&c.pattern, &mut p);
                    bound.push(p.into_iter().collect());
                    pushed += 1;
                    if let Some(cond) = &c.cond {
                        walk_expr_callees(cond, lowered, bound, out);
                    }
                }
                walk_expr_callees(key, lowered, bound, out);
                walk_expr_callees(value, lowered, bound, out);
                for _ in 0..pushed {
                    bound.pop();
                }
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                let base_len = bound.len();
                let mut let_names = Vec::new();
                for s in stmts {
                    walk_stmt_callees(s, lowered, bound, &mut let_names, out);
                }
                if let Some(r) = result {
                    walk_expr_callees(r, lowered, bound, out);
                }
                bound.truncate(base_len);
            }
            _ => {
                expr.kind
                    .for_each_child(&mut |child| walk_expr_callees(child, lowered, bound, out));
            }
        }
    }
    fn walk_stmt_callees(
        stmt: &Stmt,
        lowered: &HashMap<usize, Expr>,
        bound: &mut Vec<Vec<String>>,
        block_lets: &mut Vec<String>,
        out: &mut Vec<String>,
    ) {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    walk_expr_callees(t, lowered, bound, out);
                }
                walk_expr_callees(value, lowered, bound, out);
            }
            StmtKind::TypedAssign {
                name,
                is_let,
                value,
                ..
            } => {
                walk_expr_callees(value, lowered, bound, out);
                if *is_let && name != "_" {
                    block_lets.push(name.clone());
                    bound.push(vec![name.clone()]);
                }
            }
            StmtKind::AugAssign { target, value, .. } => {
                walk_expr_callees(target, lowered, bound, out);
                walk_expr_callees(value, lowered, bound, out);
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => {
                walk_expr_callees(e, lowered, bound, out);
            }
            StmtKind::Return(opt) => {
                if let Some(e) = opt {
                    walk_expr_callees(e, lowered, bound, out);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    walk_expr_callees(cond.expr(), lowered, bound, out);
                    let mut p = HashSet::new();
                    if let Cond::Let { pattern, .. } = cond {
                        collect_pat_names(pattern, &mut p);
                    }
                    bound.push(p.into_iter().collect());
                    walk_stmts_callees(body, lowered, bound, out);
                    bound.pop();
                }
                if let Some(alt) = otherwise {
                    walk_stmts_callees(alt, lowered, bound, out);
                }
            }
            StmtKind::Match { subject, arms } => {
                walk_expr_callees(subject, lowered, bound, out);
                for arm in arms {
                    let mut p = HashSet::new();
                    collect_match_pat_names(&arm.pat, &mut p);
                    bound.push(p.into_iter().collect());
                    if let Some(g) = &arm.guard {
                        walk_expr_callees(g, lowered, bound, out);
                    }
                    walk_stmts_callees(&arm.body, lowered, bound, out);
                    bound.pop();
                }
            }
            StmtKind::While { cond, body } => {
                walk_expr_callees(cond.expr(), lowered, bound, out);
                let mut p = HashSet::new();
                if let Cond::Let { pattern, .. } = cond {
                    collect_pat_names(pattern, &mut p);
                }
                bound.push(p.into_iter().collect());
                walk_stmts_callees(body, lowered, bound, out);
                bound.pop();
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                walk_expr_callees(iter, lowered, bound, out);
                let mut p = HashSet::new();
                collect_pat_names(pattern, &mut p);
                bound.push(p.into_iter().collect());
                walk_stmts_callees(body, lowered, bound, out);
                bound.pop();
            }
            StmtKind::Unsafe { body } => walk_stmts_callees(body, lowered, bound, out),
            StmtKind::When {
                body, otherwise, ..
            } => {
                walk_stmts_callees(body, lowered, bound, out);
                if let Some(alt) = otherwise {
                    walk_stmts_callees(alt, lowered, bound, out);
                }
            }
            StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
    fn walk_stmts_callees(
        stmts: &[Stmt],
        lowered: &HashMap<usize, Expr>,
        bound: &mut Vec<Vec<String>>,
        out: &mut Vec<String>,
    ) {
        let base_len = bound.len();
        let mut block_lets = Vec::new();
        for s in stmts {
            walk_stmt_callees(s, lowered, bound, &mut block_lets, out);
        }
        bound.truncate(base_len);
    }
    let mut stack: Vec<Vec<String>> = bound.iter().map(|s| s.to_vec()).collect();
    walk_stmts_callees(stmts, lowered, &mut stack, out);
}

/// Множество внутренних имён переменных (из `analysis.names` или исходных), которые могут
/// измениться или быть заново связаны внутри данного цикла или включения (`stmts` + `extra_exprs`).
///
/// Используется генератором Rust и WASM-интерпретатором для безопасного выноса
/// ленивого `RectIndex` за пределы инвариантных циклов.
pub fn loop_modified_vars(
    analysis: &Analysis,
    owner: &Scope,
    stmts: &[Stmt],
    extra_exprs: &[&Expr],
) -> HashSet<String> {
    let fn_owner = match owner {
        Scope::Fn { section, .. } => section_scope(*section),
        Scope::ModFn { module_id, .. } | Scope::Module(module_id) => Scope::Module(*module_id),
        other => other.clone(),
    };
    let mut out = HashSet::new();
    let mut may_touch_common = false;
    collect_loop_mods_stmts(analysis, &fn_owner, stmts, &mut out, &mut may_touch_common);
    for expr in extra_exprs {
        collect_loop_mods_expr(analysis, &fn_owner, expr, &mut out, &mut may_touch_common);
    }
    if may_touch_common {
        for name in &analysis.common_modified_by_fns {
            out.insert(name.clone());
        }
    }
    out
}

fn resolved_key(analysis: &Analysis, id: usize, source: &str) -> String {
    analysis
        .names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| source.to_string())
}

fn collect_assign_target_keys(analysis: &Analysis, target: &Expr, out: &mut HashSet<String>) {
    match &target.kind {
        ExprKind::Name(n) => {
            out.insert(resolved_key(analysis, target.id, n));
        }
        ExprKind::Tuple(items) | ExprKind::List(items) => {
            for item in items {
                collect_assign_target_keys(analysis, item, out);
            }
        }
        _ => {
            if let Some((root_expr, n)) = place_root_expr(target, &analysis.lowered) {
                out.insert(resolved_key(analysis, root_expr.id, n));
            }
        }
    }
}

fn collect_loop_mods_stmts(
    analysis: &Analysis,
    fn_owner: &Scope,
    stmts: &[Stmt],
    out: &mut HashSet<String>,
    may_touch_common: &mut bool,
) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    collect_assign_target_keys(analysis, t, out);
                    collect_loop_mods_expr(analysis, fn_owner, t, out, may_touch_common);
                }
                collect_loop_mods_expr(analysis, fn_owner, value, out, may_touch_common);
            }
            StmtKind::TypedAssign { name, value, .. } => {
                if name != "_" {
                    let key = analysis
                        .typed_assign_vars
                        .get(&stmt.id)
                        .cloned()
                        .unwrap_or_else(|| name.clone());
                    out.insert(key);
                }
                collect_loop_mods_expr(analysis, fn_owner, value, out, may_touch_common);
            }
            StmtKind::AugAssign { target, value, .. } => {
                if let Some((root_expr, n)) = place_root_expr(target, &analysis.lowered) {
                    out.insert(resolved_key(analysis, root_expr.id, n));
                }
                collect_loop_mods_expr(analysis, fn_owner, target, out, may_touch_common);
                collect_loop_mods_expr(analysis, fn_owner, value, out, may_touch_common);
            }
            StmtKind::Expr(expr) | StmtKind::Assert(expr) => {
                collect_loop_mods_expr(analysis, fn_owner, expr, out, may_touch_common);
            }
            StmtKind::Return(value) => {
                if let Some(expr) = value {
                    collect_loop_mods_expr(analysis, fn_owner, expr, out, may_touch_common);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (arm_i, (cond, body)) in arms.iter().enumerate() {
                    if let Some(vars) = analysis.cond_vars.get(&(stmt.id, arm_i)) {
                        for v in vars {
                            out.insert(v.clone());
                        }
                    }
                    collect_loop_mods_expr(analysis, fn_owner, cond.expr(), out, may_touch_common);
                    collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
                }
                if let Some(body) = otherwise {
                    collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
                }
            }
            StmtKind::Match { subject, arms } => {
                collect_loop_mods_expr(analysis, fn_owner, subject, out, may_touch_common);
                for (arm_i, arm) in arms.iter().enumerate() {
                    if let Some(bindings) = analysis.match_stmt_vars.get(&(stmt.id, arm_i)) {
                        for internal in bindings.values() {
                            out.insert(internal.clone());
                        }
                    }
                    if let Some(g) = &arm.guard {
                        collect_loop_mods_expr(analysis, fn_owner, g, out, may_touch_common);
                    }
                    collect_loop_mods_stmts(analysis, fn_owner, &arm.body, out, may_touch_common);
                }
            }
            StmtKind::While { cond, body } => {
                if let Some(vars) = analysis.cond_vars.get(&(stmt.id, 0)) {
                    for v in vars {
                        out.insert(v.clone());
                    }
                }
                collect_loop_mods_expr(analysis, fn_owner, cond.expr(), out, may_touch_common);
                collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
            }
            StmtKind::For { iter, body, .. } => {
                if let Some(vars) = analysis.loop_vars.get(&stmt.id) {
                    for v in vars {
                        out.insert(v.clone());
                    }
                }
                collect_loop_mods_expr(analysis, fn_owner, iter, out, may_touch_common);
                collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
            }
            StmtKind::Unsafe { body } => {
                collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                collect_loop_mods_stmts(analysis, fn_owner, body, out, may_touch_common);
                if let Some(b) = otherwise {
                    collect_loop_mods_stmts(analysis, fn_owner, b, out, may_touch_common);
                }
            }
            StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
}

fn has_func_arg(analysis: &Analysis, args: &[Arg]) -> bool {
    args.iter().any(|a| {
        matches!(
            analysis.expr_types.get(&a.value.id),
            Some(Type::Func { .. })
        )
    })
}

fn collect_loop_mods_expr(
    analysis: &Analysis,
    fn_owner: &Scope,
    expr: &Expr,
    out: &mut HashSet<String>,
    may_touch_common: &mut bool,
) {
    if let Some(low) = analysis.lowered.get(&expr.id) {
        collect_loop_mods_expr(analysis, fn_owner, low, out, may_touch_common);
        return;
    }
    if let Some(mutated) = analysis.mutated_exprs.get(&expr.id) {
        out.insert(mutated.clone());
    }
    match &expr.kind {
        ExprKind::TemplateArg {
            ordinary: operand, ..
        }
        | ExprKind::Unary { operand, .. }
        | ExprKind::Not(operand)
        | ExprKind::Unwrap(operand)
        | ExprKind::Try(operand)
        | ExprKind::Await(operand)
        | ExprKind::Cast { expr: operand, .. } => {
            collect_loop_mods_expr(analysis, fn_owner, operand, out, may_touch_common);
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Coalesce { lhs, rhs }
        | ExprKind::Pipe { lhs, rhs, .. } => {
            collect_loop_mods_expr(analysis, fn_owner, lhs, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, rhs, out, may_touch_common);
        }
        ExprKind::PipeBind(pb) => {
            out.insert(pb.internal.clone());
            collect_loop_mods_expr(analysis, fn_owner, &pb.input, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, &pb.body, out, may_touch_common);
        }
        ExprKind::Range { start, stop, .. } => {
            collect_loop_mods_expr(analysis, fn_owner, start, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, stop, out, may_touch_common);
        }
        ExprKind::Compare { first, rest } => {
            collect_loop_mods_expr(analysis, fn_owner, first, out, may_touch_common);
            for (_, e) in rest {
                collect_loop_mods_expr(analysis, fn_owner, e, out, may_touch_common);
            }
        }
        ExprKind::Boolean { operands, .. } => {
            for e in operands {
                collect_loop_mods_expr(analysis, fn_owner, e, out, may_touch_common);
            }
        }
        ExprKind::Call { func, args } => {
            if let Some(target) = resolve_callee_expr(
                fn_owner,
                func,
                &analysis.functions,
                &analysis.resolved_call_targets,
            ) {
                if let Some(modes) = analysis.param_modes.get(&target) {
                    for (pos, arg) in args.iter().enumerate() {
                        if modes.get(pos) == Some(&ParamMode::Mutate)
                            && let Some((root_expr, n)) =
                                place_root_expr(&arg.value, &analysis.lowered)
                        {
                            out.insert(resolved_key(analysis, root_expr.id, n));
                        }
                    }
                }
                *may_touch_common = true;
            } else if matches!(func.kind, ExprKind::Name(_))
                && (matches!(analysis.expr_types.get(&func.id), Some(Type::Func { .. }))
                    || has_func_arg(analysis, args))
            {
                *may_touch_common = true;
            } else if !matches!(func.kind, ExprKind::Name(_)) {
                // Вызов функционального значения / замыкания.
                *may_touch_common = true;
            }
            collect_loop_mods_expr(analysis, fn_owner, func, out, may_touch_common);
            for arg in args {
                collect_loop_mods_expr(analysis, fn_owner, &arg.value, out, may_touch_common);
            }
        }
        ExprKind::Method { recv, args, .. } => {
            if let Some(target) = analysis.resolved_call_targets.get(&expr.id) {
                if let Some(modes) = analysis.param_modes.get(target) {
                    let arity = analysis.functions.get(target).map_or(0, |f| f.params.len());
                    let mut all = Vec::with_capacity(args.len() + 1);
                    if arity == args.len() + 1 {
                        all.push(recv.as_ref());
                    }
                    all.extend(args.iter().map(|a| &a.value));
                    for (pos, arg_expr) in all.iter().enumerate() {
                        if modes.get(pos) == Some(&ParamMode::Mutate)
                            && let Some((root_expr, n)) =
                                place_root_expr(arg_expr, &analysis.lowered)
                        {
                            out.insert(resolved_key(analysis, root_expr.id, n));
                        }
                    }
                }
                *may_touch_common = true;
            } else if has_func_arg(analysis, args) {
                *may_touch_common = true;
            }
            collect_loop_mods_expr(analysis, fn_owner, recv, out, may_touch_common);
            for arg in args {
                collect_loop_mods_expr(analysis, fn_owner, &arg.value, out, may_touch_common);
            }
        }
        ExprKind::Index { recv, index } => {
            collect_loop_mods_expr(analysis, fn_owner, recv, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, index, out, may_touch_common);
        }
        ExprKind::IndexDefault {
            recv,
            index,
            default,
        } => {
            collect_loop_mods_expr(analysis, fn_owner, recv, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, index, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, default, out, may_touch_common);
        }
        ExprKind::Attr { recv, .. } => {
            collect_loop_mods_expr(analysis, fn_owner, recv, out, may_touch_common);
        }
        ExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => {
            collect_loop_mods_expr(analysis, fn_owner, recv, out, may_touch_common);
            if let Some(s) = start {
                collect_loop_mods_expr(analysis, fn_owner, s, out, may_touch_common);
            }
            if let Some(s) = stop {
                collect_loop_mods_expr(analysis, fn_owner, s, out, may_touch_common);
            }
            if let Some(s) = step {
                collect_loop_mods_expr(analysis, fn_owner, s, out, may_touch_common);
            }
        }
        ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
            for item in items {
                collect_loop_mods_expr(analysis, fn_owner, item, out, may_touch_common);
            }
        }
        ExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                collect_loop_mods_expr(analysis, fn_owner, k, out, may_touch_common);
                collect_loop_mods_expr(analysis, fn_owner, v, out, may_touch_common);
            }
        }
        ExprKind::Lambda { params, body } => {
            for p in params {
                if p != "_" {
                    out.insert(p.clone());
                }
            }
            collect_loop_mods_expr(analysis, fn_owner, body, out, may_touch_common);
        }
        ExprKind::Comprehension {
            expr: item,
            clauses,
        }
        | ExprKind::SetComp {
            expr: item,
            clauses,
        } => {
            if let Some(meta) = analysis.comp_clauses.get(&expr.id) {
                for (names, _) in meta {
                    for n in names {
                        out.insert(n.clone());
                    }
                }
            }
            collect_loop_mods_expr(analysis, fn_owner, item, out, may_touch_common);
            for clause in clauses {
                collect_loop_mods_expr(analysis, fn_owner, &clause.iter, out, may_touch_common);
                if let Some(c) = &clause.cond {
                    collect_loop_mods_expr(analysis, fn_owner, c, out, may_touch_common);
                }
            }
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            if let Some(meta) = analysis.comp_clauses.get(&expr.id) {
                for (names, _) in meta {
                    for n in names {
                        out.insert(n.clone());
                    }
                }
            }
            collect_loop_mods_expr(analysis, fn_owner, key, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, value, out, may_touch_common);
            for clause in clauses {
                collect_loop_mods_expr(analysis, fn_owner, &clause.iter, out, may_touch_common);
                if let Some(c) = &clause.cond {
                    collect_loop_mods_expr(analysis, fn_owner, c, out, may_touch_common);
                }
            }
        }
        ExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => {
            collect_loop_mods_expr(analysis, fn_owner, cond, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, then, out, may_touch_common);
            collect_loop_mods_expr(analysis, fn_owner, otherwise, out, may_touch_common);
        }
        ExprKind::Match { subject, arms } => {
            collect_loop_mods_expr(analysis, fn_owner, subject, out, may_touch_common);
            for (arm_i, arm) in arms.iter().enumerate() {
                if let Some(bindings) = analysis.match_expr_vars.get(&(expr.id, arm_i)) {
                    for internal in bindings.values() {
                        out.insert(internal.clone());
                    }
                }
                if let Some(g) = &arm.guard {
                    collect_loop_mods_expr(analysis, fn_owner, g, out, may_touch_common);
                }
                collect_loop_mods_expr(analysis, fn_owner, &arm.body, out, may_touch_common);
            }
        }
        ExprKind::DoBlock { stmts, result }
        | ExprKind::UnsafeBlock { stmts, result }
        | ExprKind::AsyncBlock { stmts, result, .. } => {
            collect_loop_mods_stmts(analysis, fn_owner, stmts, out, may_touch_common);
            if let Some(res) = result {
                collect_loop_mods_expr(analysis, fn_owner, res, out, may_touch_common);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_loop_mods_expr(analysis, fn_owner, v, out, may_touch_common);
            }
        }
        ExprKind::MacroCall { .. }
        | ExprKind::Int { .. }
        | ExprKind::Float(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Null
        | ExprKind::It
        | ExprKind::Path(_)
        | ExprKind::Name(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::compile;

    #[test]
    fn tuple_mutate_param_diagnostic_has_exact_column() {
        let src = "part1:\n    fn push1(xs):\n        xs.append(1)\n    t = ([1, 2], 3)\n    push1(t[0])\n";
        let errs = compile("probe", src).expect_err("мутация элемента кортежа должна отвергаться");
        assert_eq!(errs[0].line, 5);
        assert_eq!(
            errs[0].col,
            Some(11),
            "ожидалась точная колонка аргумента `t[0]`: {:?}",
            errs[0]
        );
        assert!(
            errs[0].message.contains("кортеж неизменяем"),
            "{:?}",
            errs[0]
        );
    }
}
