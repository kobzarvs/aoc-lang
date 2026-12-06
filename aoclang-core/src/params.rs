//! Способ передачи параметров функций пользователя: по значению, по ссылке для чтения или по
//! изменяемой ссылке.
//!
//! Зависит от всех функций сразу: если функция меняет параметр на месте, всякий вызов, передающий
//! в неё свой параметр, тоже считается меняющим его — поэтому правила применяются до неподвижной точки.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::CompileError;
use crate::infer::{Analysis, FnInfo, ParamMode, Scope, assigned_names};
use crate::types::Type;

pub fn analyze(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    mutated: &HashSet<(Scope, String)>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
) -> HashMap<(Scope, String), Vec<ParamMode>> {
    // ключ функции — её параметры
    let mut signatures: Vec<(Scope, Scope, Vec<String>)> = Vec::new();
    for section in &program.sections {
        let owner = match section.kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        };
        for stmt in &section.body {
            if let StmtKind::FnDef { name, params, .. } = &stmt.kind {
                let scope = Scope::Fn {
                    section: section.kind,
                    name: name.clone(),
                };
                signatures.push((owner.clone(), scope, params.clone()));
            }
        }
    }

    // прямые изменения: параметр меняется на месте в теле своей функции
    let mut changing: HashMap<(Scope, String), HashSet<usize>> = HashMap::new();
    let mut reassigned: HashMap<(Scope, String), HashSet<usize>> = HashMap::new();
    for (_, scope, params) in &signatures {
        let key = fn_key(scope);
        let body = body_of(program, scope);
        let mut assigned = assigned_names(body);
        // Присваивания параметрам внутри выражений `do { ... }` также требуют `ParamMode::Value`.
        let mut bound = Vec::new();
        walk_statements_scoped(body, lowered, &mut bound, &mut |sub, _| {
            if let ExprKind::DoBlock { stmts, .. } = &sub.kind {
                for n in assigned_names(stmts) {
                    if params.contains(&n) {
                        assigned.insert(n);
                    }
                }
            }
        });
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
    for (owner, scope, params) in &signatures {
        let body = body_of(program, scope);
        let caller = fn_key(scope);
        let mut bound = Vec::new();
        walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
            let ExprKind::Call { func, args } = &expr.kind else {
                return;
            };
            let ExprKind::Name(callee) = &func.kind else {
                return;
            };
            let target = if functions.contains_key(&(owner.clone(), callee.clone())) {
                (owner.clone(), callee.clone())
            } else if owner != &Scope::Common
                && functions.contains_key(&(Scope::Common, callee.clone()))
            {
                (Scope::Common, callee.clone())
            } else {
                return;
            };
            let arity = functions[&target].params.len();
            if args.len() != arity {
                return;
            }
            for (position, arg) in args.iter().enumerate() {
                if let Some((root_expr, name)) = place_root_expr(&arg.value, lowered)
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
    for (_, scope, params) in &signatures {
        let key = fn_key(scope);
        let info = &functions[&key];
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
                    if is_copy(&ty) || matches!(ty, Type::Func(..)) || rebound.contains(&index) {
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
        _ => unreachable!("способ передачи считается для функции пользователя"),
    }
}

fn body_of<'p>(program: &'p Program, scope: &Scope) -> &'p [Stmt] {
    let Scope::Fn { section, name, .. } = scope else {
        unreachable!()
    };
    program
        .section(*section)
        .and_then(|s| {
            s.body.iter().find_map(|stmt| match &stmt.kind {
                StmtKind::FnDef { name: n, body, .. } if n == name => Some(body.as_slice()),
                _ => None,
            })
        })
        .unwrap_or(&[])
}

/// Вызов, передающий параметр вызывающей функции в параметр вызываемой:
/// (вызывающая, номер параметра, вызываемая, номер параметра).
type Edge = ((Scope, String), usize, (Scope, String), usize);

/// Копируемые типы передаются по значению.
fn is_copy(ty: &Type) -> bool {
    crate::codegen::is_copy(ty)
}

fn walk_statements(stmts: &[Stmt], lowered: &HashMap<usize, Expr>, visit: &mut impl FnMut(&Expr)) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                targets.iter().for_each(|t| walk_expr(t, lowered, visit));
                walk_expr(value, lowered, visit);
            }
            StmtKind::AugAssign { target, value, .. } => {
                walk_expr(target, lowered, visit);
                walk_expr(value, lowered, visit);
            }
            StmtKind::Expr(expr) | StmtKind::Assert(expr) => walk_expr(expr, lowered, visit),
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    walk_expr(cond.expr(), lowered, visit);
                    walk_statements(body, lowered, visit);
                }
                otherwise
                    .iter()
                    .for_each(|body| walk_statements(body, lowered, visit));
            }
            StmtKind::Match { subject, arms } => {
                walk_expr(subject, lowered, visit);
                for arm in arms {
                    arm.guard.iter().for_each(|g| walk_expr(g, lowered, visit));
                    walk_statements(&arm.body, lowered, visit);
                }
            }
            StmtKind::While { cond, body } => {
                walk_expr(cond.expr(), lowered, visit);
                walk_statements(body, lowered, visit);
            }
            StmtKind::For { iter, body, .. } => {
                walk_expr(iter, lowered, visit);
                walk_statements(body, lowered, visit);
            }
            StmtKind::Return(value) => value.iter().for_each(|e| walk_expr(e, lowered, visit)),
            StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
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

fn resolve_callee(
    owner: &Scope,
    callee: &str,
    functions: &HashMap<(Scope, String), FnInfo>,
) -> Option<(Scope, String)> {
    if functions.contains_key(&(owner.clone(), callee.to_string())) {
        Some((owner.clone(), callee.to_string()))
    } else if *owner != Scope::Common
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
        ExprKind::Unary { operand, .. } | ExprKind::Not(operand) | ExprKind::Unwrap(operand) => {
            walk_expr_scoped(operand, lowered, bound_lambdas, visit)
        }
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
        ExprKind::DoBlock { stmts, result } => {
            walk_statements_scoped(stmts, lowered, bound_lambdas, visit);
            if let Some(res) = result {
                walk_expr_scoped(res, lowered, bound_lambdas, visit);
            }
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Null
        | ExprKind::It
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

/// Дополняет `mutated_where` общими переменными, которые функция меняет косвенно —
/// передавая общую переменную параметром с режимом `ParamMode::Mutate`.
pub(crate) fn record_indirect_common_mutations(
    program: &Program,
    functions: &HashMap<(Scope, String), FnInfo>,
    modes: &HashMap<(Scope, String), Vec<ParamMode>>,
    vars: &HashMap<(Scope, String), Type>,
    names: &HashMap<usize, String>,
    lowered: &HashMap<usize, Expr>,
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
                let ExprKind::Call { func, args } = &expr.kind else {
                    return;
                };
                let ExprKind::Name(callee) = &func.kind else {
                    return;
                };
                let Some(key) = resolve_callee(&owner, callee, functions) else {
                    return;
                };
                let Some(param_modes) = modes.get(&key) else {
                    return;
                };
                if param_modes.len() != args.len() {
                    return;
                }
                for (idx, arg) in args.iter().enumerate() {
                    if param_modes[idx] != ParamMode::Mutate {
                        continue;
                    }
                    if let Some(x) = is_common_root(
                        &arg.value,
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
    common_reads: &HashMap<Scope, BTreeSet<String>>,
    mutated_where: &HashMap<Scope, BTreeSet<String>>,
    lambda_roots: &HashMap<Scope, Scope>,
    vars: &HashMap<(Scope, String), Type>,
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
                if common.contains(n) {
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
            let StmtKind::FnDef { name, body, .. } = &stmt.kind else {
                continue;
            };
            let caller = (owner.clone(), name.clone());
            let mut callees = Vec::new();
            walk_statements(body, lowered, &mut |expr| {
                if let ExprKind::Call { func, .. } = &expr.kind
                    && let ExprKind::Name(callee) = &func.kind
                {
                    callees.push(callee.clone());
                }
            });
            for callee in callees {
                if let Some(target) = resolve_callee(&owner, &callee, functions) {
                    edges.push((caller.clone(), target));
                }
            }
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
                        ExprKind::DoBlock { stmts, .. } => {
                            let mut check_stmts = |ss: &[Stmt]| {
                                fn walk_targets(ss: &[Stmt], f: &mut impl FnMut(&Expr)) {
                                    for s in ss {
                                        match &s.kind {
                                            StmtKind::Assign { targets, .. } => {
                                                for t in targets {
                                                    f(t);
                                                }
                                            }
                                            StmtKind::AugAssign { target, .. } => f(target),
                                            StmtKind::If { arms, otherwise } => {
                                                for (_, b) in arms {
                                                    walk_targets(b, f);
                                                }
                                                if let Some(b) = otherwise {
                                                    walk_targets(b, f);
                                                }
                                            }
                                            StmtKind::Match { arms, .. } => {
                                                for a in arms {
                                                    walk_targets(&a.body, f);
                                                }
                                            }
                                            StmtKind::While { body, .. }
                                            | StmtKind::For { body, .. } => {
                                                walk_targets(body, f);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                walk_targets(ss, &mut |t| {
                                    if same_var(t) {
                                        mutated = true;
                                    }
                                });
                            };
                            check_stmts(stmts);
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
    let common: BTreeSet<String> = vars
        .keys()
        .filter(|(scope, name)| *scope == Scope::Common && !name.contains('#'))
        .map(|(_, name)| name.clone())
        .collect();
    let (trans_reads, trans_muts) = transitive_common_access(
        program,
        functions,
        lowered,
        common_reads,
        mutated_where,
        lambda_roots,
        vars,
        &common,
    );
    let mut errors = Vec::new();
    for section in &program.sections {
        let owner = section_scope(section.kind);
        // часть задачи и тела её функций: вызовы в них видят функции своей секции и общие
        let mut check = |body: &[Stmt], scope: &Scope, caller_fn_scope: Option<&Scope>| {
            let mut bound = Vec::new();
            walk_statements_scoped(body, lowered, &mut bound, &mut |expr, bound| {
                if let ExprKind::Method { recv, name, args } = &expr.kind {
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
                        &mut errors,
                    );
                    return;
                }
                let ExprKind::Call { func, args } = &expr.kind else {
                    return;
                };
                let ExprKind::Name(callee) = &func.kind else {
                    return;
                };
                let Some(key) = resolve_callee(scope, callee, functions) else {
                    if matches!(
                        callee.as_str(),
                        "sorted"
                            | "sorted!"
                            | "min"
                            | "max"
                            | "count"
                            | "group_by"
                            | "bfs_multi"
                            | "components"
                            | "tap"
                    ) && let Some(first_pos) = args.iter().find(|a| a.name.is_none())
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
                            &mut errors,
                        );
                    }
                    return;
                };
                let Some(param_modes) = modes.get(&key) else {
                    return;
                };
                if param_modes.len() != args.len() {
                    return;
                }
                for (arg, mode) in args.iter().zip(param_modes) {
                    if *mode == ParamMode::Mutate && default_read(&arg.value, lowered) {
                        errors.push(error_at_expr(&arg.value, DEFAULT_READ_ONLY));
                    }
                    if *mode == ParamMode::Mutate && tuple_indexed(&arg.value, lowered, expr_types)
                    {
                        errors.push(error_at_expr(
                            &arg.value,
                            "кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа",
                        ));
                    }
                    if *mode == ParamMode::Mutate
                        && let Some((root_expr, root_name)) = place_root_expr(&arg.value, lowered)
                        && !names.get(&root_expr.id).is_some_and(|n| n.contains('#'))
                        && bound.iter().any(|ps| ps.iter().any(|p| p == root_name))
                    {
                        errors.push(error_at_expr(
                            &arg.value,
                            format!(
                                "параметр «{root_name}» стрелочной функции нельзя передавать в «{callee}», которая меняет аргумент — используйте обычную функцию fn"
                            ),
                        ));
                    }
                    if *mode == ParamMode::Mutate
                        && let Some(c) = is_common_root(
                            &arg.value,
                            lowered,
                            constants,
                            vars,
                            names,
                            caller_fn_scope,
                            bound,
                        )
                    {
                        errors.push(error_at_expr(
                            &arg.value,
                            format!(
                                "константу «{c}» нельзя передавать в «{callee}», которая меняет аргумент — скопируйте её в переменную"
                            ),
                        ));
                    }
                }
                for first in 0..args.len() {
                    for second in first + 1..args.len() {
                        let (a, b) = (&param_modes[first], &param_modes[second]);
                        if *a != ParamMode::Mutate && *b != ParamMode::Mutate {
                            continue;
                        }
                        // значение копируется до вызова и не занимает ссылку
                        if *a == ParamMode::Value || *b == ParamMode::Value {
                            continue;
                        }
                        let (Some(x), Some(y)) = (
                            place_root(&args[first].value, lowered),
                            place_root(&args[second].value, lowered),
                        ) else {
                            continue;
                        };
                        if x != y {
                            continue;
                        }
                        let plain = matches!(args[first].value.kind, ExprKind::Name(_))
                            && matches!(args[second].value.kind, ExprKind::Name(_));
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
                if common.is_empty() {
                    return;
                }
                let mut reported_common: HashSet<String> = HashSet::new();
                for (idx, arg) in args.iter().enumerate() {
                    if param_modes[idx] == ParamMode::Value {
                        continue;
                    }
                    let Some(x) = is_common_root(
                        &arg.value,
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
    let mut signatures: Vec<(Scope, Scope, String)> = Vec::new();
    for section in &program.sections {
        let owner = match section.kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        };
        for stmt in &section.body {
            if let StmtKind::FnDef { name, .. } = &stmt.kind {
                signatures.push((
                    owner.clone(),
                    Scope::Fn {
                        section: section.kind,
                        name: name.clone(),
                    },
                    name.clone(),
                ));
            }
        }
    }
    let mut direct: HashSet<(Scope, String)> = HashSet::new();
    for (scope, names) in mutated_where {
        if names.iter().any(|n| common.contains(n)) {
            // место изменения — сама функция или стрелочная функция в ней
            let owner = lambda_roots.get(scope).unwrap_or(scope);
            if let Scope::Fn { section, name } = owner
                && !name.starts_with('λ')
            {
                let key = match section {
                    SectionKind::Const | SectionKind::Common => Scope::Common,
                    other => Scope::Part(*other),
                };
                direct.insert((key, name.clone()));
            }
        }
    }
    // вызовы между функциями пользователя
    let mut edges: Vec<((Scope, String), (Scope, String))> = Vec::new();
    for (owner, scope, _) in &signatures {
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
        let mut callees = Vec::new();
        walk_statements(body_of(program, scope), lowered, &mut |expr| {
            if let ExprKind::Call { func, .. } = &expr.kind
                && let ExprKind::Name(callee) = &func.kind
            {
                callees.push(callee.clone());
            }
        });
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
            StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
}

fn has_func_arg(analysis: &Analysis, args: &[Arg]) -> bool {
    args.iter()
        .any(|a| matches!(analysis.expr_types.get(&a.value.id), Some(Type::Func(..))))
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
        ExprKind::Unary { operand, .. } | ExprKind::Not(operand) | ExprKind::Unwrap(operand) => {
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
            if let ExprKind::Name(callee) = &func.kind {
                if let Some(target) = resolve_callee(fn_owner, callee, &analysis.functions) {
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
                } else if matches!(analysis.expr_types.get(&func.id), Some(Type::Func(..)))
                    || has_func_arg(analysis, args)
                {
                    *may_touch_common = true;
                }
            } else {
                // Вызов функционального значения / замыкания.
                *may_touch_common = true;
            }
            collect_loop_mods_expr(analysis, fn_owner, func, out, may_touch_common);
            for arg in args {
                collect_loop_mods_expr(analysis, fn_owner, &arg.value, out, may_touch_common);
            }
        }
        ExprKind::Method { recv, args, .. } => {
            if has_func_arg(analysis, args) {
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
        ExprKind::DoBlock { stmts, result } => {
            collect_loop_mods_stmts(analysis, fn_owner, stmts, out, may_touch_common);
            if let Some(res) = result {
                collect_loop_mods_expr(analysis, fn_owner, res, out, may_touch_common);
            }
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_)
        | ExprKind::Null
        | ExprKind::It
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
