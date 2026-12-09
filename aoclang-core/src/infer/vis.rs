//! Поддержка модуля визуализации `vis` (`use vis` / `import vis` / `import std::vis`)
//! и методов дескриптора `Type::VisScene` в выводе типов Хиндли — Милнера.

use super::*;

pub const VIS_BUILTIN_PREFIX: &str = "__vis_";

/// Все 23 функции модуля `vis` (включая псевдоним `view` для `scene`).
pub const VIS_MODULE_OPS: &[&str] = &[
    "title",
    "scene",
    "view",
    "step",
    "caption",
    "clear",
    "point",
    "points",
    "segment",
    "midpoint",
    "arrow",
    "measure",
    "poly",
    "rect",
    "grid",
    "cell",
    "cells",
    "path",
    "graph",
    "node",
    "edge",
    "chart",
    "intervals",
];

/// Все 20 методов экземпляра `VisScene`.
pub const VIS_SCENE_METHODS: &[&str] = &[
    "step",
    "caption",
    "clear",
    "point",
    "points",
    "segment",
    "midpoint",
    "arrow",
    "measure",
    "poly",
    "rect",
    "grid",
    "cell",
    "cells",
    "path",
    "graph",
    "node",
    "edge",
    "chart",
    "intervals",
];

#[inline]
pub fn is_vis_module_op(name: &str) -> bool {
    VIS_MODULE_OPS.contains(&name)
}

#[inline]
pub fn is_vis_scene_method(name: &str) -> bool {
    VIS_SCENE_METHODS.contains(&name)
}

#[inline]
pub fn strip_vis_builtin(name: &str) -> Option<&str> {
    name.strip_prefix(VIS_BUILTIN_PREFIX)
}

/// Отложенные полиморфные ограничения аргументов `vis`, проверяемые в `Infer::finish()`
/// после унификации всех пользовательских функций и `realize_defaults()`.
#[derive(Clone, Debug)]
pub(super) enum VisConstraint {
    Numeric {
        line: u32,
        op: &'static str,
        ty: Type,
    },
    Point {
        line: u32,
        op: &'static str,
        ty: Type,
        prefer_int_default: bool,
    },
    Focus {
        line: u32,
        ty: Type,
    },
    IterPt {
        line: u32,
        op: &'static str,
        allow_aabox: bool,
        ty: Type,
    },
    Palette {
        line: u32,
        ty: Type,
    },
    Key {
        line: u32,
        op: &'static str,
        ty: Type,
    },
    Graph {
        line: u32,
        ty: Type,
    },
    Chart {
        line: u32,
        ty: Type,
    },
}

fn static_vis_op_name(op: &str) -> &'static str {
    VIS_MODULE_OPS
        .iter()
        .copied()
        .find(|&s| s == op)
        .unwrap_or("vis")
}

impl<'a> Infer<'a> {
    /// Является ли идентификатор `name` не затенённым пространством имён `ImportedNamespace::StdVis`.
    pub(super) fn is_std_vis_namespace(&self, scope: &Scope, name: &str) -> bool {
        if self.find_var(scope, name).is_some() || self.function_key(scope, name).is_some() {
            return false;
        }
        self.module_envs
            .get(&Self::env_id_for_scope(scope))
            .and_then(|env| env.imported_modules.get(name))
            .is_some_and(|ns| matches!(ns, ImportedNamespace::StdVis))
    }

    pub(super) fn resolve_vis_import(
        &mut self,
        decl: &ImportDecl,
        profile: CompileProfile,
        sub_segs: &[&str],
        env: &mut ModuleEnv,
    ) {
        if profile == CompileProfile::NoStd || self.opts.profile == CompileProfile::NoStd {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                "модуль «vis» недоступен в профиле no_std",
            ));
            return;
        }
        match (sub_segs, &decl.spec) {
            ([], ImportSpec::Module { alias }) => {
                let bind = alias.clone().unwrap_or_else(|| "vis".to_string());
                env.imported_modules.insert(bind, ImportedNamespace::StdVis);
            }
            ([], ImportSpec::Glob) => {
                env.imported_modules
                    .insert("vis".to_string(), ImportedNamespace::StdVis);
                env.vis_glob = true;
            }
            ([], ImportSpec::Items(items)) => {
                for item in items {
                    if item.path.len() == 1 {
                        self.import_vis_item(decl, &item.path[0], item.alias.as_deref(), env);
                    } else {
                        self.errors.push(CompileError::with_col(
                            decl.line,
                            decl.col,
                            format!("в модуле «vis» нет элемента «{}»", item.path.join("::")),
                        ));
                    }
                }
            }
            ([name], ImportSpec::Module { alias }) => {
                self.import_vis_item(decl, name, alias.as_deref(), env);
            }
            _ => {
                self.errors.push(CompileError::with_col(
                    decl.line,
                    decl.col,
                    format!("неизвестный путь импорта vis::{}", sub_segs.join("::")),
                ));
            }
        }
    }

    fn import_vis_item(
        &mut self,
        decl: &ImportDecl,
        item_name: &str,
        alias: Option<&str>,
        env: &mut ModuleEnv,
    ) {
        if item_name == "VisScene" {
            if let Some(bind) = alias
                && bind != "VisScene"
            {
                env.imported_types
                    .insert(bind.to_string(), TypeEntry::VisScene);
                env.type_origins
                    .entry(bind.to_string())
                    .or_insert(TypeOrigin::Imported(decl.line));
            }
            return;
        }
        if !is_vis_module_op(item_name) {
            self.errors.push(CompileError::with_col(
                decl.line,
                decl.col,
                format!("в модуле «vis» нет элемента «{item_name}»"),
            ));
            return;
        }
        let bind_as = alias.unwrap_or(item_name).to_string();
        env.imported_builtins
            .insert(bind_as, format!("{VIS_BUILTIN_PREFIX}{item_name}"));
    }

    /// Единая проверка типов для всех 22 операций `vis` (как модульных `vis.op` / `vis::op`,
    /// так и методов экземпляра `sc.op`).
    /// Все позиционные и именованные аргументы обходятся строго слева направо!
    pub(super) fn check_vis_op(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        op: &str,
        is_scene_handle: bool,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        let line = expr.line;
        let op_static = static_vis_op_name(op);

        if is_scene_handle && matches!(op, "title" | "scene" | "view") {
            for arg in args {
                self.expr(scope, &arg.value, state);
            }
            return self.error_expr(
                expr,
                format!("«{op}» вызывается на модуле vis (vis.{op}(…)), а не на сцене VisScene"),
            );
        }

        let (pos_range, allowed_kwargs, ret_ty): (std::ops::RangeInclusive<usize>, &[&str], Type) =
            match op {
                "title" => (1..=1, &[], Type::Unit),
                "scene" | "view" => (
                    1..=1,
                    &["kind", "scale", "y_axis", "accumulate", "grid", "caption"],
                    Type::VisScene,
                ),
                "step" => (0..=1, &["focus", "ms"], Type::Unit),
                "caption" => (1..=1, &[], Type::Unit),
                "clear" => (0..=0, &[], Type::Unit),
                "point" => (
                    1..=1,
                    &[
                        "label", "group", "color", "coords", "target", "axes", "size", "id", "bg",
                        "once",
                    ],
                    Type::Unit,
                ),
                "points" => (1..=1, &["group", "color", "size", "bg", "once"], Type::Unit),
                "segment" => (
                    1..=2,
                    &["label", "color", "dashed", "width", "group", "bg", "once"],
                    Type::Unit,
                ),
                "midpoint" => (2..=3, &["label", "color", "group", "once"], Type::Unit),
                "arrow" => (
                    2..=2,
                    &[
                        "label", "delta", "color", "curve", "dashed", "group", "once",
                    ],
                    Type::Unit,
                ),
                "measure" => (2..=2, &["label", "color", "once"], Type::Unit),
                "poly" => (
                    1..=1,
                    &[
                        "label", "color", "closed", "fill", "dashed", "group", "bg", "once",
                    ],
                    Type::Unit,
                ),
                "rect" => (
                    1..=2,
                    &["label", "color", "fill", "dashed", "group", "bg", "once"],
                    Type::Unit,
                ),
                "grid" => (1..=1, &["palette", "chars", "bg"], Type::Unit),
                "cell" => (
                    1..=1,
                    &["label", "color", "group", "target", "once"],
                    Type::Unit,
                ),
                "cells" => (1..=1, &["color", "group", "bg", "once"], Type::Unit),
                "path" => (
                    1..=1,
                    &["label", "color", "group", "arrows", "dashed", "once"],
                    Type::Unit,
                ),
                "graph" => (1..=1, &["directed", "layout"], Type::Unit),
                "node" => (
                    1..=1,
                    &["label", "color", "group", "pos", "target", "once"],
                    Type::Unit,
                ),
                "edge" => (
                    2..=2,
                    &[
                        "label", "color", "directed", "dashed", "curve", "group", "once",
                    ],
                    Type::Unit,
                ),
                "chart" => (
                    1..=1,
                    &["kind", "label", "color", "group", "once"],
                    Type::Unit,
                ),
                "intervals" => (
                    1..=1,
                    &["label", "color", "group", "track", "once"],
                    Type::Unit,
                ),
                _ => {
                    for arg in args {
                        self.expr(scope, &arg.value, state);
                    }
                    return self.error_expr(expr, format!("неизвестная операция vis «{op}»"));
                }
            };

        let vis_label = if is_scene_handle {
            format!("VisScene.{op}")
        } else {
            format!("vis.{op}")
        };
        let arity_ok = self.arity(line, &vis_label, args, pos_range, allowed_kwargs);
        let pos_total = args.iter().filter(|a| a.name.is_none()).count();

        // Вычисляем все аргументы строго слева направо (в порядке записи в исходнике)!
        let mut evaluated: Vec<(Option<&str>, &Expr, Type)> = Vec::with_capacity(args.len());
        let mut any_never = false;
        for arg in args {
            let ty = self.expr(scope, &arg.value, state);
            if self.table.resolve(&ty) == Type::Never {
                any_never = true;
            }
            evaluated.push((arg.name.as_deref(), &arg.value, ty));
        }

        if !arity_ok {
            return Type::Error;
        }

        let mut pos_idx = 0usize;
        for (kw_opt, arg_expr, arg_ty) in evaluated {
            if self.unchecked(arg_expr, &arg_ty) {
                if kw_opt.is_none() {
                    pos_idx += 1;
                }
                continue;
            }
            match kw_opt {
                None => {
                    let cur_pos = pos_idx;
                    pos_idx += 1;
                    self.check_vis_positional(op_static, cur_pos, pos_total, arg_expr, &arg_ty);
                }
                Some(kw) => {
                    self.check_vis_kwarg(op_static, kw, arg_expr, &arg_ty);
                }
            }
        }

        if any_never { Type::Never } else { ret_ty }
    }

    fn check_vis_positional(
        &mut self,
        op: &'static str,
        pos_idx: usize,
        pos_total: usize,
        arg_expr: &Expr,
        arg_ty: &Type,
    ) {
        let line = arg_expr.line;
        match (op, pos_idx, pos_total) {
            ("title" | "scene" | "view" | "caption" | "step", 0, _) => {
                self.expect_str(line, arg_expr, arg_ty);
            }
            ("point" | "cell", 0, _) => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            ("points", 0, _) => {
                self.expect_vis_iter_pt(line, op, false, arg_expr, arg_ty);
            }
            ("cells", 0, _) => {
                self.expect_vis_iter_pt(line, op, true, arg_expr, arg_ty);
            }
            ("segment", 0, 1) => {
                self.unify_at_expr(line, arg_expr, &Type::Segment(2), arg_ty);
            }
            ("segment", 0 | 1, 2) => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            ("midpoint", 0..=2, _) => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            ("arrow" | "measure", 0 | 1, _) => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            ("poly" | "path" | "intervals", 0, _) => {
                self.expect_vis_list_pt(line, op, arg_expr, arg_ty);
            }
            ("rect", 0, 1) => {
                self.unify_at_expr(line, arg_expr, &Type::AABox(2), arg_ty);
            }
            ("rect", 0 | 1, 2) => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            ("grid", 0, _) => {
                self.unify_at_expr(line, arg_expr, &Type::Grid, arg_ty);
            }
            ("graph", 0, _) => {
                self.expect_vis_graph(line, arg_expr, arg_ty);
            }
            ("node", 0, _) => {
                self.expect_vis_key(line, op, arg_expr, arg_ty);
            }
            ("edge", 0 | 1, _) => {
                self.expect_vis_key(line, op, arg_expr, arg_ty);
            }
            ("chart", 0, _) => {
                self.expect_vis_chart(line, arg_expr, arg_ty);
            }
            _ => {}
        }
    }

    fn check_vis_kwarg(&mut self, op: &'static str, kw: &str, arg_expr: &Expr, arg_ty: &Type) {
        let line = arg_expr.line;
        match kw {
            "kind" | "scale" | "y_axis" | "caption" | "label" | "group" | "color" | "id"
            | "layout" => {
                self.expect_str(line, arg_expr, arg_ty);
            }
            "accumulate" | "grid" | "coords" | "target" | "axes" | "bg" | "once" | "dashed"
            | "delta" | "closed" | "fill" | "chars" | "arrows" | "directed" => {
                self.unify_at_expr(line, arg_expr, &Type::Bool, arg_ty);
            }
            "ms" | "track" => {
                self.expect_int(line, arg_expr, arg_ty);
            }
            "size" | "width" | "curve" => {
                self.expect_vis_num(line, op, arg_expr, arg_ty);
            }
            "pos" => {
                self.expect_vis_pt(line, op, arg_expr, arg_ty, false);
            }
            "focus" => {
                self.expect_vis_focus(line, arg_expr, arg_ty);
            }
            "palette" => {
                self.expect_vis_palette(line, arg_expr, arg_ty);
            }
            _ => {}
        }
    }

    /// Числовой аргумент (`Int` или `Float`) без преждевременного прибивания `Type::Var` к `Int`.
    fn expect_vis_num(&mut self, line: u32, op: &'static str, expr: &Expr, ty: &Type) {
        match self.resolved_fresh(line, ty, Some(expr)) {
            t if t.is_numeric() => {}
            Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::Numeric {
                    line,
                    op,
                    ty: ty.clone(),
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_expr(expr, format!("в «{op}» ожидалось число, а получено {what}"));
            }
        }
    }

    /// Двумерная точка `(Num, Num)`. Если тип ещё является свободной переменной `Type::Var`,
    /// связываем его со структурой кортежа `(tx, ty_c)` из двух свежих типовых переменных
    /// и откладываем проверку числовой природы `tx`, `ty_c` до `finish()`, чтобы словари
    /// `(float, float)` и `(int, int)` выводились без единой аннотации типов.
    fn expect_vis_pt(
        &mut self,
        line: u32,
        op: &'static str,
        expr: &Expr,
        ty: &Type,
        prefer_int_default: bool,
    ) {
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Tuple(items) if items.len() == 2 => {
                for item in &items {
                    self.expect_vis_num_inner(line, op, item, prefer_int_default);
                }
            }
            Type::Var(_) => {
                let tx = self.table.fresh();
                let ty_c = self.table.fresh();
                let tuple_ty = Type::Tuple(vec![tx.clone(), ty_c.clone()]);
                self.unify_at_expr(line, expr, &tuple_ty, ty);
                self.vis_constraints.push(VisConstraint::Point {
                    line,
                    op,
                    ty: tuple_ty,
                    prefer_int_default,
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!("в «{op}» ожидается 2D-точка (пара чисел), а получено {what}"),
                );
            }
        }
    }

    fn expect_vis_num_inner(
        &mut self,
        line: u32,
        op: &'static str,
        ty: &Type,
        prefer_int_default: bool,
    ) {
        let current = self.table.resolve(ty);
        match current {
            t if t.is_numeric() => {}
            Type::Var(_) => {
                if prefer_int_default {
                    self.vis_constraints.push(VisConstraint::Point {
                        line,
                        op,
                        ty: Type::Tuple(vec![ty.clone(), Type::Int]),
                        prefer_int_default: true,
                    });
                } else {
                    self.vis_constraints.push(VisConstraint::Numeric {
                        line,
                        op,
                        ty: ty.clone(),
                    });
                }
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error(
                    line,
                    format!("в «{op}» координата точки должна быть числом, а получено {what}"),
                );
            }
        }
    }

    fn expect_vis_list_pt(&mut self, line: u32, op: &'static str, expr: &Expr, ty: &Type) {
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::List(item) => {
                self.expect_vis_pt_elem(line, op, &item, false);
            }
            Type::Var(_) => {
                let tx = self.table.fresh();
                let ty_c = self.table.fresh();
                let pt = Type::Tuple(vec![tx, ty_c]);
                let list_ty = Type::List(Box::new(pt.clone()));
                self.unify_at_expr(line, expr, &list_ty, ty);
                self.vis_constraints.push(VisConstraint::Point {
                    line,
                    op,
                    ty: pt,
                    prefer_int_default: false,
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!("в «{op}» ожидается список 2D-точек, а получено {what}"),
                );
            }
        }
    }

    fn expect_vis_pt_elem(
        &mut self,
        line: u32,
        op: &'static str,
        elem_ty: &Type,
        prefer_int_default: bool,
    ) {
        match self.table.resolve(elem_ty) {
            Type::Tuple(items) if items.len() == 2 => {
                for item in &items {
                    self.expect_vis_num_inner(line, op, item, prefer_int_default);
                }
            }
            Type::Var(_) => {
                let tx = self.table.fresh();
                let ty_c = self.table.fresh();
                let pt = Type::Tuple(vec![tx, ty_c]);
                self.unify(line, elem_ty, &pt);
                self.vis_constraints.push(VisConstraint::Point {
                    line,
                    op,
                    ty: pt,
                    prefer_int_default,
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error(
                    line,
                    format!("в «{op}» ожидается 2D-точка (пара чисел), а получено {what}"),
                );
            }
        }
    }

    fn expect_vis_iter_pt(
        &mut self,
        line: u32,
        op: &'static str,
        allow_aabox: bool,
        expr: &Expr,
        ty: &Type,
    ) {
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::List(item) => {
                self.expect_vis_pt_elem(line, op, &item, false);
            }
            Type::Set(item) => {
                self.expect_vis_pt_elem(line, op, &item, true);
            }
            Type::AABox(2) if allow_aabox => {}
            Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::IterPt {
                    line,
                    op,
                    allow_aabox,
                    ty: ty.clone(),
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                let expected = if allow_aabox {
                    "список, множество 2D-точек или прямоугольник"
                } else {
                    "список или множество 2D-точек"
                };
                self.error_expr(
                    expr,
                    format!("в «{op}» ожидается {expected}, а получено {what}"),
                );
            }
        }
    }

    fn expect_vis_focus(&mut self, line: u32, expr: &Expr, ty: &Type) {
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::AABox(2) | Type::Never | Type::Error => {}
            Type::Tuple(items) if items.len() == 2 => {
                for item in &items {
                    self.expect_vis_num_inner(line, "step", item, false);
                }
            }
            Type::List(item) => {
                self.expect_vis_pt_elem(line, "step", &item, false);
            }
            Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::Focus {
                    line,
                    ty: ty.clone(),
                });
            }
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!(
                        "в «step» аргумент focus ожидает точку (x, y), список точек или прямоугольник, а получено {what}"
                    ),
                );
            }
        }
    }

    fn expect_vis_palette(&mut self, line: u32, expr: &Expr, ty: &Type) {
        if self.table.flex_of(ty) == Some(Flex::CharLit) {
            self.unify_at_expr(line, expr, &Type::Str, ty);
            return;
        }
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Str | Type::StrSlice | Type::Never | Type::Error => {}
            Type::Dict(k, v) => {
                self.unify(line, &v, &Type::Str);
                self.vis_constraints.push(VisConstraint::Palette {
                    line,
                    ty: Type::Dict(k, Box::new(Type::Str)),
                });
            }
            Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::Palette {
                    line,
                    ty: ty.clone(),
                });
            }
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!(
                        "в «grid» аргумент palette ожидает строку или словарь цветов, а получено {what}"
                    ),
                );
            }
        }
    }

    fn expect_vis_key(&mut self, line: u32, op: &'static str, expr: &Expr, ty: &Type) {
        let resolved = self.resolved_fresh(line, ty, Some(expr));
        if matches!(resolved, Type::Never | Type::Error) {
            return;
        }
        self.vis_constraints.push(VisConstraint::Key {
            line,
            op,
            ty: ty.clone(),
        });
    }

    fn expect_vis_graph(&mut self, line: u32, expr: &Expr, ty: &Type) {
        let resolved = self.resolved_fresh(line, ty, Some(expr));
        match resolved {
            Type::Dict(_, _) | Type::List(_) | Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::Graph {
                    line,
                    ty: ty.clone(),
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!(
                        "в «graph» ожидается словарь смежности или список рёбер, а получено {what}"
                    ),
                );
            }
        }
    }

    fn expect_vis_chart(&mut self, line: u32, expr: &Expr, ty: &Type) {
        let resolved = self.resolved_fresh(line, ty, Some(expr));
        match resolved {
            Type::List(_) | Type::Var(_) => {
                self.vis_constraints.push(VisConstraint::Chart {
                    line,
                    ty: ty.clone(),
                });
            }
            Type::Never | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_expr(
                    expr,
                    format!(
                        "в «chart» ожидается список чисел или список пар (ключ, число), а получено {what}"
                    ),
                );
            }
        }
    }

    /// Проверяет и дорешивает все отложенные ограничения `vis` в `Infer::finish()`
    /// после `realize_defaults()` и до материализации таблиц `vars` и `expr_types`.
    pub(super) fn resolve_vis_constraints(&mut self) {
        let constraints = std::mem::take(&mut self.vis_constraints);
        for c in constraints {
            match c {
                VisConstraint::Numeric { line, op, ty } => {
                    self.finish_vis_num(line, op, &ty, false);
                }
                VisConstraint::Point {
                    line,
                    op,
                    ty,
                    prefer_int_default,
                } => {
                    self.finish_vis_point(line, op, &ty, prefer_int_default);
                }
                VisConstraint::Focus { line, ty } => match self.table.resolve(&ty) {
                    Type::AABox(2) | Type::Never | Type::Error => {}
                    Type::Tuple(items) if items.len() == 2 => {
                        for item in &items {
                            self.finish_vis_num(line, "step", item, false);
                        }
                    }
                    Type::List(item) => {
                        self.finish_vis_point(line, "step", &item, false);
                    }
                    Type::Var(_) => {
                        let _ = self
                            .table
                            .unify(&ty, &Type::Tuple(vec![Type::Float, Type::Float]));
                    }
                    other => {
                        self.errors.push(CompileError::new(
                            line,
                            format!(
                                "в «step» аргумент focus ожидает точку (x, y), список точек или прямоугольник, а получено {}",
                                name(&other)
                            ),
                        ));
                    }
                },
                VisConstraint::IterPt {
                    line,
                    op,
                    allow_aabox,
                    ty,
                } => match self.table.resolve(&ty) {
                    Type::AABox(2) if allow_aabox => {}
                    Type::List(item) => {
                        self.finish_vis_point(line, op, &item, false);
                    }
                    Type::Set(item) => {
                        self.finish_vis_point(line, op, &item, true);
                    }
                    Type::Var(_) => {
                        let _ = self.table.unify(
                            &ty,
                            &Type::List(Box::new(Type::Tuple(vec![Type::Float, Type::Float]))),
                        );
                    }
                    Type::Never | Type::Error => {}
                    other => {
                        let expected = if allow_aabox {
                            "список, множество 2D-точек или прямоугольник"
                        } else {
                            "список или множество 2D-точек"
                        };
                        self.errors.push(CompileError::new(
                            line,
                            format!("в «{op}» ожидается {expected}, а получено {}", name(&other)),
                        ));
                    }
                },
                VisConstraint::Palette { line, ty } => match self.table.resolve(&ty) {
                    Type::Str | Type::StrSlice | Type::Never | Type::Error => {}
                    Type::Dict(k, v) => {
                        let _ = self.table.unify(&v, &Type::Str);
                        match self.table.resolve(&k) {
                            Type::Str | Type::Char | Type::Never | Type::Error => {}
                            Type::Var(_) => {
                                let _ = self.table.unify(&k, &Type::Str);
                            }
                            other => {
                                self.errors.push(CompileError::new(
                                    line,
                                    format!(
                                        "в «grid» ключи словаря palette должны быть строками или символами, а получено {}",
                                        name(&other)
                                    ),
                                ));
                            }
                        }
                    }
                    Type::Var(_) => {
                        let _ = self.table.unify(&ty, &Type::Str);
                    }
                    other => {
                        self.errors.push(CompileError::new(
                            line,
                            format!(
                                "в «grid» аргумент palette ожидает строку или словарь цветов, а получено {}",
                                name(&other)
                            ),
                        ));
                    }
                },
                VisConstraint::Key { line, op, ty } => {
                    self.finish_vis_key(line, op, &ty);
                }
                VisConstraint::Graph { line, ty } => {
                    self.finish_vis_graph(line, &ty);
                }
                VisConstraint::Chart { line, ty } => {
                    self.finish_vis_chart(line, &ty);
                }
            }
        }
    }

    fn finish_vis_num(&mut self, line: u32, op: &'static str, ty: &Type, prefer_int_default: bool) {
        match self.table.resolve(ty) {
            t if t.is_numeric() => {}
            Type::Var(_) => {
                let def = if prefer_int_default {
                    Type::Int
                } else {
                    Type::Float
                };
                let _ = self.table.unify(ty, &def);
            }
            Type::Never | Type::Error => {}
            other => {
                self.errors.push(CompileError::new(
                    line,
                    format!("в «{op}» ожидалось число, а получено {}", name(&other)),
                ));
            }
        }
    }

    fn finish_vis_point(
        &mut self,
        line: u32,
        op: &'static str,
        ty: &Type,
        prefer_int_default: bool,
    ) {
        match self.table.resolve(ty) {
            Type::Tuple(items) if items.len() == 2 => {
                for item in &items {
                    self.finish_vis_num(line, op, item, prefer_int_default);
                }
            }
            Type::Var(_) => {
                let c = if prefer_int_default {
                    Type::Int
                } else {
                    Type::Float
                };
                let _ = self.table.unify(ty, &Type::Tuple(vec![c.clone(), c]));
            }
            Type::Never | Type::Error => {}
            other => {
                self.errors.push(CompileError::new(
                    line,
                    format!(
                        "в «{op}» ожидается 2D-точка (пара чисел), а получено {}",
                        name(&other)
                    ),
                ));
            }
        }
    }

    fn finish_vis_key(&mut self, line: u32, op: &'static str, ty: &Type) {
        let resolved = self.table.resolve(ty);
        match resolved {
            Type::Var(_) => {
                let _ = self.table.unify(ty, &Type::Str);
            }
            Type::Never | Type::Error => {}
            Type::Unit | Type::Null | Type::Opt(_) => {
                self.errors.push(CompileError::new(
                    line,
                    format!("в «{op}» ключ вершины не может быть {}", name(&resolved)),
                ));
            }
            other => {
                let custom_show = self.custom_show_type_ids(!self.opts.alloc);
                if contains_func(&other)
                    || !type_can_show_with_custom(
                        &other,
                        false,
                        &self.struct_defs,
                        &self.enum_defs,
                        &custom_show,
                    )
                {
                    self.errors.push(CompileError::new(
                        line,
                        format!(
                            "в «{op}» ключ вершины должен быть отображаемым значением, а получено {}",
                            name(&other)
                        ),
                    ));
                }
            }
        }
    }

    fn finish_vis_graph(&mut self, line: u32, ty: &Type) {
        match self.table.resolve(ty) {
            Type::Dict(k, v) => {
                self.finish_vis_key(line, "graph", &k);
                let rk = self.table.resolve(&k);
                match self.table.resolve(&v) {
                    Type::Var(_) => {
                        let _ = self.table.unify(&v, &Type::List(Box::new(rk)));
                    }
                    Type::List(elem) => {
                        let relem = self.table.resolve(&elem);
                        if matches!(relem, Type::Var(_)) {
                            let _ = self.table.unify(&elem, &rk);
                        } else if relem == rk || matches!(relem, Type::Never | Type::Error) {
                            // Dict<Key, List<Key>>
                        } else if let Type::Tuple(items) = &relem
                            && items.len() == 2
                            && self.table.unify(&items[0], &rk).is_ok()
                        {
                            // Dict<Key, List<(Key, Num)>>
                            self.finish_vis_num(line, "graph", &items[1], false);
                        } else {
                            self.errors.push(CompileError::new(
                                line,
                                format!(
                                    "в «graph» список соседей должен содержать ключи «{}» или пары «({}, вес)», а получено {}",
                                    name(&rk),
                                    name(&rk),
                                    name(&relem)
                                ),
                            ));
                        }
                    }
                    Type::Never | Type::Error => {}
                    other => {
                        self.errors.push(CompileError::new(
                            line,
                            format!(
                                "в «graph» значения словаря смежности должны быть списками соседей, а получено {}",
                                name(&other)
                            ),
                        ));
                    }
                }
            }
            Type::List(elem) => match self.table.resolve(&elem) {
                Type::Var(_) => {
                    let _ = self
                        .table
                        .unify(&elem, &Type::Tuple(vec![Type::Str, Type::Str]));
                }
                Type::Tuple(items) if items.len() == 2 => {
                    self.finish_vis_key(line, "graph", &items[0]);
                    self.finish_vis_key(line, "graph", &items[1]);
                }
                Type::Tuple(items) if items.len() == 3 => {
                    self.finish_vis_key(line, "graph", &items[0]);
                    self.finish_vis_key(line, "graph", &items[1]);
                    self.finish_vis_num(line, "graph", &items[2], false);
                }
                Type::Never | Type::Error => {}
                other => {
                    self.errors.push(CompileError::new(
                        line,
                        format!(
                            "в «graph» элементы списка рёбер должны быть парами (u, v) или тройками (u, v, вес), а получено {}",
                            name(&other)
                        ),
                    ));
                }
            },
            Type::Var(_) => {
                let _ = self.table.unify(
                    ty,
                    &Type::List(Box::new(Type::Tuple(vec![Type::Str, Type::Str]))),
                );
            }
            Type::Never | Type::Error => {}
            other => {
                self.errors.push(CompileError::new(
                    line,
                    format!(
                        "в «graph» ожидается словарь смежности или список рёбер, а получено {}",
                        name(&other)
                    ),
                ));
            }
        }
    }

    fn finish_vis_chart(&mut self, line: u32, ty: &Type) {
        match self.table.resolve(ty) {
            Type::List(elem) => match self.table.resolve(&elem) {
                t if t.is_numeric() => {}
                Type::Var(_) => {
                    let _ = self.table.unify(&elem, &Type::Float);
                }
                Type::Tuple(items) if items.len() == 2 => {
                    self.finish_vis_key(line, "chart", &items[0]);
                    self.finish_vis_num(line, "chart", &items[1], false);
                }
                Type::Never | Type::Error => {}
                other => {
                    self.errors.push(CompileError::new(
                        line,
                        format!(
                            "в «chart» ожидается список чисел или список пар (ключ, число), а получено список из {}",
                            name(&other)
                        ),
                    ));
                }
            },
            Type::Var(_) => {
                let _ = self.table.unify(ty, &Type::List(Box::new(Type::Float)));
            }
            Type::Never | Type::Error => {}
            other => {
                self.errors.push(CompileError::new(
                    line,
                    format!(
                        "в «chart» ожидается список чисел или список пар (ключ, число), а получено {}",
                        name(&other)
                    ),
                ));
            }
        }
    }
}
