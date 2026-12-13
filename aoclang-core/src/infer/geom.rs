//! Вывод типов для 2D/3D векторов и геометрических примитивов:
//! `AABox(D)`, `Segment(D)`, `Ray(D)`, `Line(D)`, `Ball(D)`.

use super::collections::{owner_name, plural, suggest_method};
use super::*;

fn float_vec(d: u8) -> Type {
    Type::Tuple(vec![Type::Float; d as usize])
}

fn int_vec(d: u8) -> Type {
    Type::Tuple(vec![Type::Int; d as usize])
}

fn opt(t: Type) -> Type {
    Type::Opt(Box::new(t))
}

fn list(t: Type) -> Type {
    Type::List(Box::new(t))
}

/// Размерность линейного объекта или вектора направления (`2` или `3`).
fn dir_dim(ty: &Type) -> Option<u8> {
    match ty {
        Type::Tuple(items) if items.len() == 2 || items.len() == 3 => Some(items.len() as u8),
        Type::Segment(d) | Type::Ray(d) | Type::Line(d) => Some(*d),
        _ => None,
    }
}

/// Размерность геометрического примитива (`2` или `3`).
fn geom_dim(ty: &Type) -> Option<u8> {
    match ty {
        Type::AABox(d) | Type::Segment(d) | Type::Ray(d) | Type::Line(d) | Type::Ball(d) => {
            Some(*d)
        }
        _ => None,
    }
}

impl<'a> Infer<'a> {
    fn geom_numeric_element(&mut self, line: u32, ty: &Type) -> bool {
        match self.table.resolve_default(ty) {
            Type::Int | Type::Float | Type::Var(_) | Type::Never | Type::Error => true,
            other => {
                let what = self.type_name(&other);
                self.error(
                    line,
                    format!("ожидалось целое (int) или дробное (float) число, а получено {what}"),
                );
                false
            }
        }
    }

    fn geom_numeric(&mut self, expr: &Expr, ty: &Type) -> bool {
        if self.is_optional(ty, Some(expr)) {
            self.error_expr(expr, friendly(" или null"));
            return false;
        }
        let res = self.resolved(ty, Some(expr));
        if matches!(
            res,
            Type::Int | Type::Float | Type::Var(_) | Type::Never | Type::Error
        ) {
            true
        } else {
            let what = self.type_name(&res);
            self.error_expr(
                expr,
                format!("ожидалось целое (int) или дробное (float) число, а получено {what}"),
            );
            false
        }
    }

    /// Проверяет, что выражение — числовой кортеж заданной размерности `dim` (`Int` или `Float`),
    /// и возвращает тип координаты (`Int` или `Float`), если он известен.
    pub(super) fn expect_geom_point(
        &mut self,
        line: u32,
        expr: &Expr,
        ty: &Type,
        dim: u8,
    ) -> Option<Type> {
        if self.unchecked(expr, ty) {
            return None;
        }
        let d = dim as usize;
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Tuple(items) if items.len() == d => {
                let coord = self.table.fresh();
                let mut ok = true;
                for item in &items {
                    if !self.geom_numeric_element(expr.line, item) {
                        ok = false;
                    } else {
                        self.unify(expr.line, &coord, item);
                    }
                }
                ok.then(|| self.table.resolve_default(&coord))
            }
            Type::Var(_) => {
                let coord = self.table.fresh();
                let shape = Type::Tuple(vec![coord.clone(); d]);
                self.unify(expr.line, ty, &shape);
                Some(self.table.resolve_default(&coord))
            }
            Type::Error | Type::Never => None,
            other => {
                let what = self.type_name(&other);
                self.error_at_expr(
                    line,
                    expr,
                    format!("ожидалась {dim}D-точка (кортеж из {dim} чисел), а получено {what}"),
                );
                None
            }
        }
    }

    /// Проверяет, что выражение — целочисленный кортеж заданной размерности `dim`.
    pub(super) fn expect_int_vec(&mut self, line: u32, expr: &Expr, ty: &Type, dim: u8) {
        if self.unchecked(expr, ty) {
            return;
        }
        let d = dim as usize;
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Tuple(items) if items.len() == d => {
                for item in &items {
                    self.unify(expr.line, &Type::Int, item);
                }
            }
            Type::Var(_) => {
                self.unify_at_expr(line, expr, &int_vec(dim), ty);
            }
            Type::Error | Type::Never => {}
            other => {
                let what = self.type_name(&other);
                self.error_at_expr(
                    line,
                    expr,
                    format!(
                        "ожидалась {dim}D-точка (кортеж из {dim} целых чисел), а получено {what}"
                    ),
                );
            }
        }
    }

    fn error_at_expr(&mut self, line: u32, expr: &Expr, msg: impl Into<String>) -> Type {
        let col = (line == expr.line && expr.col > 0).then_some(expr.col);
        self.error_at(line, col, msg)
    }

    /// Один 2D- или 3D-вектор: возвращает `(dim, coord_var, is_float)`.
    fn one_num_vec(
        &mut self,
        line: u32,
        fn_name: &str,
        expr: &Expr,
        ty: &Type,
        int_only: bool,
    ) -> Result<(u8, Type, bool), Type> {
        if self.unchecked(expr, ty) {
            return Err(Type::Error);
        }
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Tuple(items) if items.len() == 2 || items.len() == 3 => {
                let d = items.len() as u8;
                if int_only {
                    for item in &items {
                        self.unify(expr.line, &Type::Int, item);
                    }
                    return Ok((d, Type::Int, false));
                }
                let coord = self.table.fresh();
                let mut ok = true;
                for item in &items {
                    if !self.geom_numeric_element(expr.line, item) {
                        ok = false;
                    } else {
                        self.unify(expr.line, &coord, item);
                    }
                }
                if !ok {
                    return Err(Type::Error);
                }
                let is_float = matches!(self.table.resolve_default(&coord), Type::Float);
                Ok((d, coord, is_float))
            }
            Type::Var(_) => Err(self.silent()),
            Type::Never => Err(Type::Never),
            Type::Error => Err(Type::Error),
            other => {
                let what = self.type_name(&other);
                Err(self.error_at_expr(
                    line,
                    expr,
                    format!(
                        "в «{fn_name}» ожидается 2D- или 3D-точка (пара или тройка чисел), а это {what}"
                    ),
                ))
            }
        }
    }

    /// Пара 2D- или 3D-точек одинаковой размерности.
    /// Возвращает `(dim, any_float)`. Если один из аргументов — кортеж из подвижных целочисленных
    /// литералов, а второй дробный, литералы автоматически продвигаются до `Float`.
    #[allow(clippy::too_many_arguments)]
    fn pair_num_vecs(
        &mut self,
        line: u32,
        fn_name: &str,
        a_expr: &Expr,
        a_ty: &Type,
        b_expr: &Expr,
        b_ty: &Type,
        int_only: bool,
    ) -> Result<(u8, bool), Type> {
        if self.unchecked(a_expr, a_ty) | self.unchecked(b_expr, b_ty) {
            return Err(Type::Error);
        }
        let ak = self.resolved_fresh(line, a_ty, Some(a_expr));
        let bk = self.resolved_fresh(line, b_ty, Some(b_expr));
        match (&ak, &bk) {
            (Type::Tuple(pa), Type::Tuple(pb))
                if pa.len() == pb.len() && (pa.len() == 2 || pa.len() == 3) =>
            {
                let d = pa.len() as u8;
                if int_only {
                    for item in pa {
                        self.unify(a_expr.line, &Type::Int, item);
                    }
                    for item in pb {
                        self.unify(b_expr.line, &Type::Int, item);
                    }
                    return Ok((d, false));
                }
                let ca = self.table.fresh();
                let cb = self.table.fresh();
                let mut ok = true;
                for item in pa {
                    if !self.geom_numeric_element(a_expr.line, item) {
                        ok = false;
                    } else {
                        self.unify(a_expr.line, &ca, item);
                    }
                }
                for item in pb {
                    if !self.geom_numeric_element(b_expr.line, item) {
                        ok = false;
                    } else {
                        self.unify(b_expr.line, &cb, item);
                    }
                }
                if !ok {
                    return Err(Type::Error);
                }
                let fa = matches!(self.table.resolve_default(&ca), Type::Float);
                let fb = matches!(self.table.resolve_default(&cb), Type::Float);
                if fa && self.table.is_flex_literal(&cb) {
                    self.unify(b_expr.line, &cb, &Type::Float);
                } else if fb && self.table.is_flex_literal(&ca) {
                    self.unify(a_expr.line, &ca, &Type::Float);
                }
                Ok((d, fa || fb))
            }
            (Type::Tuple(pa), Type::Tuple(pb)) => Err(self.error(
                line,
                format!(
                    "в «{fn_name}» точки должны иметь одинаковую размерность (2 или 3), а получено {} и {}",
                    pa.len(),
                    pb.len()
                ),
            )),
            (Type::Tuple(pa), Type::Var(_)) if pa.len() == 2 || pa.len() == 3 => {
                let d = pa.len() as u8;
                if int_only {
                    for item in pa {
                        self.unify(a_expr.line, &Type::Int, item);
                    }
                    self.unify(b_expr.line, b_ty, &int_vec(d));
                    return Ok((d, false));
                }
                let ca = self.table.fresh();
                for item in pa {
                    if self.geom_numeric_element(a_expr.line, item) {
                        self.unify(a_expr.line, &ca, item);
                    }
                }
                let cb = self.table.fresh();
                self.unify(b_expr.line, b_ty, &Type::Tuple(vec![cb.clone(); d as usize]));
                let fa = matches!(self.table.resolve_default(&ca), Type::Float);
                Ok((d, fa))
            }
            (Type::Var(_), Type::Tuple(pb)) if pb.len() == 2 || pb.len() == 3 => {
                let d = pb.len() as u8;
                if int_only {
                    for item in pb {
                        self.unify(b_expr.line, &Type::Int, item);
                    }
                    self.unify(a_expr.line, a_ty, &int_vec(d));
                    return Ok((d, false));
                }
                let cb = self.table.fresh();
                for item in pb {
                    if self.geom_numeric_element(b_expr.line, item) {
                        self.unify(b_expr.line, &cb, item);
                    }
                }
                let ca = self.table.fresh();
                self.unify(a_expr.line, a_ty, &Type::Tuple(vec![ca.clone(); d as usize]));
                let fb = matches!(self.table.resolve_default(&cb), Type::Float);
                Ok((d, fb))
            }
            (Type::Var(_), Type::Var(_)) => {
                if int_only {
                    self.unify(line, a_ty, b_ty);
                }
                Err(self.silent())
            }
            (Type::Never, _) | (_, Type::Never) => Err(Type::Never),
            (Type::Error, _) | (_, Type::Error) => Err(Type::Error),
            _ => {
                let bad = if !matches!(ak, Type::Tuple(ref p) if p.len() == 2 || p.len() == 3) {
                    (a_expr, &ak)
                } else {
                    (b_expr, &bk)
                };
                let what = self.type_name(bad.1);
                Err(self.error_at_expr(
                    bad.0.line,
                    bad.0,
                    format!(
                        "в «{fn_name}» ожидаются 2D- или 3D-точки (пары или тройки чисел), а это {what}"
                    ),
                ))
            }
        }
    }

    // ---------------------------------------------------------------- бинарные операции AABox

    #[allow(clippy::too_many_arguments)]
    pub(super) fn aabox_binary(
        &mut self,
        line: u32,
        op: BinOp,
        left_kind: &Type,
        right_kind: &Type,
        raw_left: &Type,
        lhs: &Expr,
        raw_right: &Type,
        rhs: &Expr,
    ) -> Type {
        match op {
            BinOp::Add => match (left_kind, right_kind) {
                (Type::AABox(d), _) => {
                    self.expect_int_vec(rhs.line, rhs, raw_right, *d);
                    Type::AABox(*d)
                }
                (_, Type::AABox(d)) => {
                    self.expect_int_vec(lhs.line, lhs, raw_left, *d);
                    Type::AABox(*d)
                }
                _ => unreachable!(),
            },
            BinOp::Sub => match (left_kind, right_kind) {
                (Type::AABox(d), _) => {
                    self.expect_int_vec(rhs.line, rhs, raw_right, *d);
                    Type::AABox(*d)
                }
                _ => self.error(
                    line,
                    "вычитать прямоугольник/параллелепипед из другого значения нельзя; для сдвига пишите box - delta",
                ),
            },
            BinOp::Intersect => match (left_kind, right_kind) {
                (Type::AABox(d1), Type::AABox(d2)) if d1 == d2 => opt(Type::AABox(*d1)),
                (Type::AABox(_), Type::AABox(_)) => {
                    self.unify(line, raw_left, raw_right);
                    Type::Error
                }
                (Type::AABox(d), Type::Var(_)) => {
                    self.unify(rhs.line, raw_right, &Type::AABox(*d));
                    opt(Type::AABox(*d))
                }
                (Type::Var(_), Type::AABox(d)) => {
                    self.unify(lhs.line, raw_left, &Type::AABox(*d));
                    opt(Type::AABox(*d))
                }
                _ => self.error(
                    line,
                    "операция & для прямоугольников/параллелепипедов ожидает второй такой же примитив",
                ),
            },
            _ => self.error(
                line,
                "для прямоугольников и параллелепипедов определены сдвиг (+, -) и пересечение (&)",
            ),
        }
    }

    // ---------------------------------------------------------------- поля примитивов

    pub(super) fn geom_attr(&mut self, line: u32, recv_ty: &Type, name: &str) -> Type {
        match recv_ty {
            Type::AABox(2) => match name {
                "lo" | "hi" | "size" => int_vec(2),
                "left" | "top" | "right" | "bottom" | "w" | "h" | "area" | "perimeter"
                | "cells" => Type::Int,
                "center" => float_vec(2),
                "empty" => Type::Bool,
                other => self.error(
                    line,
                    format!(
                        "у прямоугольника нет поля «{other}»: есть lo, hi, left, top, right, bottom, w, h, size, area, perimeter, cells, center, empty"
                    ),
                ),
            },
            Type::AABox(3) => match name {
                "lo" | "hi" | "size" => int_vec(3),
                "volume" | "surface" | "cells" => Type::Int,
                "center" => float_vec(3),
                "empty" => Type::Bool,
                other => self.error(
                    line,
                    format!(
                        "у параллелепипеда нет поля «{other}»: есть lo, hi, size, volume, surface, cells, center, empty"
                    ),
                ),
            },
            Type::Segment(d) => match name {
                "a" | "b" | "dir" | "mid" => float_vec(*d),
                "len" | "len2" => Type::Float,
                other => self.error(
                    line,
                    format!("у {} нет поля «{other}»: есть a, b, dir, mid, len, len2", owner_name(recv_ty)),
                ),
            },
            Type::Ray(d) => match name {
                "origin" | "dir" => float_vec(*d),
                other => self.error(
                    line,
                    format!("у {} нет поля «{other}»: есть origin, dir", owner_name(recv_ty)),
                ),
            },
            Type::Line(d) => match name {
                "a" | "dir" => float_vec(*d),
                other => self.error(
                    line,
                    format!("у {} нет поля «{other}»: есть a, dir", owner_name(recv_ty)),
                ),
            },
            Type::Ball(2) => match name {
                "center" => float_vec(2),
                "r" | "area" | "perimeter" => Type::Float,
                other => self.error(
                    line,
                    format!("у окружности нет поля «{other}»: есть center, r, area, perimeter"),
                ),
            },
            Type::Ball(3) => match name {
                "center" => float_vec(3),
                "r" | "volume" | "surface" => Type::Float,
                other => self.error(
                    line,
                    format!("у сферы нет поля «{other}»: есть center, r, volume, surface"),
                ),
            },
            _ => unreachable!(),
        }
    }

    // ---------------------------------------------------------------- методы примитивов

    pub(super) fn geom_ray_through(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        let line = expr.line;
        if !self.arity(line, "Ray.through", args, 2..=2, &[]) {
            return Type::Error;
        }
        let (a_expr, a_ty) = self.arg(scope, args, 0, state);
        let (b_expr, b_ty) = self.arg(scope, args, 1, state);
        match self.pair_num_vecs(line, "Ray.through", &a_expr, &a_ty, &b_expr, &b_ty, false) {
            Ok((d, _)) => Type::Ray(d),
            Err(t) => t,
        }
    }

    pub(super) fn geom_method(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv_ty: &Type,
        name: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        let line = expr.line;
        match (recv_ty, name) {
            // ---- AABox(2 | 3)
            (Type::AABox(d), "resize") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (off_expr, off_ty) = self.arg(scope, args, 0, state);
                    self.check_resize_arg(line, &off_expr, &off_ty, *d);
                }
                Type::AABox(*d)
            }
            (Type::AABox(d), "shift") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (delta_expr, delta_ty) = self.arg(scope, args, 0, state);
                    self.expect_int_vec(delta_expr.line, &delta_expr, &delta_ty, *d);
                }
                Type::AABox(*d)
            }
            (Type::AABox(d), "corners") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(int_vec(*d))
            }
            (Type::AABox(d), "overlaps") => {
                if self.arity(line, name, args, 1..=1, &["border"]) {
                    let (other_expr, other_ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&other_expr, &other_ty) {
                        self.unify_at_expr(
                            other_expr.line,
                            &other_expr,
                            &Type::AABox(*d),
                            &other_ty,
                        );
                    }
                    self.bool_option(scope, args, "border", state);
                }
                Type::Bool
            }
            (
                Type::AABox(d) | Type::Segment(d) | Type::Ray(d) | Type::Line(d) | Type::Ball(d),
                "contains",
            ) => {
                if self.arity(line, name, args, 1..=1, &["border"]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, *d);
                    self.bool_option(scope, args, "border", state);
                }
                Type::Bool
            }
            // ---- Segment / Ray / Line общие методы
            (Type::Segment(d) | Type::Ray(d) | Type::Line(d), "at") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (t_expr, t_ty) = self.arg(scope, args, 0, state);
                    self.geom_numeric(&t_expr, &t_ty);
                }
                float_vec(*d)
            }
            (Type::Segment(d) | Type::Ray(d) | Type::Line(d), "project") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, *d);
                }
                float_vec(*d)
            }
            (Type::Segment(d) | Type::Ray(d) | Type::Line(d), "dist") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, *d);
                }
                Type::Float
            }
            // ---- 2D перпендикуляры и решётка
            (Type::Segment(2) | Type::Ray(2) | Type::Line(2), "perp_at") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, 2);
                }
                Type::Line(2)
            }
            (Type::Segment(2), "lattice_points") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(int_vec(2))
            }
            // ---- Окружность: касательные
            (Type::Ball(2), "tangents_from") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, 2);
                }
                list(float_vec(2))
            }
            (Type::Ball(2), "tangent_lines") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (pt_expr, pt_ty) = self.arg(scope, args, 0, state);
                    self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, 2);
                }
                list(Type::Line(2))
            }
            // ---- Универсальные пересечения .intersects / .intersect
            (
                Type::AABox(_) | Type::Segment(2) | Type::Ray(2) | Type::Line(2) | Type::Ball(_),
                "intersects",
            ) => {
                if self.arity(line, name, args, 1..=1, &["border"]) {
                    let (other_expr, other_ty) = self.arg(scope, args, 0, state);
                    self.bool_option(scope, args, "border", state);
                    self.check_intersects_pair(line, recv_ty, &other_expr, &other_ty);
                }
                Type::Bool
            }
            (
                Type::AABox(_) | Type::Segment(2) | Type::Ray(2) | Type::Line(2) | Type::Ball(2),
                "intersect",
            ) => {
                if !self.arity(line, name, args, 1..=1, &["border"]) {
                    return Type::Error;
                }
                let (other_expr, other_ty) = self.arg(scope, args, 0, state);
                self.bool_option(scope, args, "border", state);
                self.check_intersect_pair(line, recv_ty, &other_expr, &other_ty)
            }
            (other, method) => {
                let hint = suggest_method(other, method);
                self.error_expr(
                    expr,
                    format!("у {} нет метода «{method}»{hint}", owner_name(other)),
                )
            }
        }
    }

    fn check_resize_arg(&mut self, line: u32, expr: &Expr, ty: &Type, dim: u8) {
        if self.unchecked(expr, ty) {
            return;
        }
        let d = dim as usize;
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::Int | Type::Never => {}
            Type::List(item) => {
                if let ExprKind::List(elems) = &expr.kind
                    && elems.len() != 2
                {
                    self.error_at_expr(
                        line,
                        expr,
                        "список угловых смещений в resize должен содержать ровно 2 элемента [d_lo, d_hi]",
                    );
                    return;
                }
                match self.resolved_fresh(expr.line, &item, None) {
                    Type::Tuple(coords) if coords.len() == d => {
                        self.unify(expr.line, &int_vec(dim), &item);
                    }
                    Type::Var(_) => {
                        self.unify(expr.line, &int_vec(dim), &item);
                    }
                    Type::Error | Type::Never => {}
                    _ => {
                        let example = if dim == 2 {
                            "[(dx1, dy1), (dx2, dy2)]"
                        } else {
                            "[(dx1, dy1, dz1), (dx2, dy2, dz2)]"
                        };
                        let single = if dim == 2 { "(dx, dy)" } else { "(dx, dy, dz)" };
                        self.error_at_expr(
                            line,
                            expr,
                            format!(
                                "в resize список задаёт два угловых смещения {example}; для одного {dim}D-смещения используйте кортеж {single}"
                            ),
                        );
                    }
                }
            }
            Type::Tuple(items) => {
                let first_is_tuple = items
                    .first()
                    .is_some_and(|first| matches!(self.table.resolve(first), Type::Tuple(_)));
                if items.len() == 2 && first_is_tuple {
                    let corner = int_vec(dim);
                    self.unify(expr.line, &corner, &items[0]);
                    self.unify(expr.line, &corner, &items[1]);
                } else if items.len() == d {
                    for item in &items {
                        self.unify(expr.line, &Type::Int, item);
                    }
                } else {
                    self.error_at_expr(
                        line,
                        expr,
                        format!(
                            "resize ожидает целое число, {dim}D-кортеж смещений или пару угловых смещений [d_lo, d_hi], а получено кортеж из {}",
                            plural(items.len(), "элемента", "элементов", "элементов")
                        ),
                    );
                }
            }
            Type::Var(_) => {}
            Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error_at_expr(
                    line,
                    expr,
                    format!(
                        "resize ожидает целое число, {dim}D-кортеж или список из 2 угловых смещений, а получено {what}"
                    ),
                );
            }
        }
    }

    fn check_intersects_pair(
        &mut self,
        line: u32,
        left_kind: &Type,
        right_expr: &Expr,
        right_ty: &Type,
    ) {
        if self.unchecked(right_expr, right_ty) {
            return;
        }
        let rk = self.resolved_fresh(line, right_ty, Some(right_expr));
        match (left_kind, &rk) {
            (_, Type::Var(_) | Type::Never | Type::Error) => {}
            (
                Type::AABox(2) | Type::Segment(2) | Type::Ray(2) | Type::Line(2) | Type::Ball(2),
                Type::AABox(2) | Type::Segment(2) | Type::Ray(2) | Type::Line(2) | Type::Ball(2),
            ) => {}
            (Type::AABox(3) | Type::Ball(3), Type::AABox(3) | Type::Ball(3)) => {}
            _ => {
                let l_name = self.type_name(left_kind);
                let r_name = self.type_name(&rk);
                self.error_at_expr(
                    right_expr.line,
                    right_expr,
                    format!("intersects не определён между «{l_name}» и «{r_name}»"),
                );
            }
        }
    }

    fn check_intersect_pair(
        &mut self,
        line: u32,
        left_kind: &Type,
        right_expr: &Expr,
        right_ty: &Type,
    ) -> Type {
        if self.unchecked(right_expr, right_ty) {
            return Type::Error;
        }
        let rk = self.resolved_fresh(line, right_ty, Some(right_expr));
        match (left_kind, &rk) {
            (Type::AABox(d), Type::AABox(d2)) if d == d2 => opt(Type::AABox(*d)),
            (Type::AABox(3), Type::Var(_)) => {
                self.unify(right_expr.line, right_ty, &Type::AABox(3));
                opt(Type::AABox(3))
            }
            (
                Type::Segment(2) | Type::Ray(2) | Type::Line(2),
                Type::Segment(2) | Type::Ray(2) | Type::Line(2),
            ) => opt(float_vec(2)),
            (Type::Segment(2) | Type::Ray(2) | Type::Line(2), Type::AABox(2) | Type::Ball(2))
            | (Type::AABox(2) | Type::Ball(2), Type::Segment(2) | Type::Ray(2) | Type::Line(2))
            | (Type::Ball(2), Type::Ball(2) | Type::AABox(2))
            | (Type::AABox(2), Type::Ball(2)) => list(float_vec(2)),
            (_, Type::Var(_)) => self.silent(),
            (_, Type::Never) => Type::Never,
            (_, Type::Error) => Type::Error,
            _ => {
                let l_name = self.type_name(left_kind);
                let r_name = self.type_name(&rk);
                self.error_at_expr(
                    right_expr.line,
                    right_expr,
                    format!("intersect не определён между «{l_name}» и «{r_name}»"),
                )
            }
        }
    }

    // ---------------------------------------------------------------- встроенные функции

    pub(super) fn geom_builtin(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        name: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Option<Type> {
        let line = expr.line;
        Some(match name {
            "dot" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((_, true)) => Type::Float,
                        Ok((_, false)) => Type::Int,
                        Err(t) => t,
                    }
                }
            }
            "cross" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((2, true)) => Type::Float,
                        Ok((2, false)) => Type::Int,
                        Ok((3, true)) => float_vec(3),
                        Ok((3, false)) => int_vec(3),
                        Ok(_) => unreachable!(),
                        Err(t) => t,
                    }
                }
            }
            "ccw" => {
                if !self.arity(line, name, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    for index in 0..3 {
                        let (pt_expr, pt_ty) = self.arg(scope, args, index, state);
                        self.expect_geom_point(pt_expr.line, &pt_expr, &pt_ty, 2);
                    }
                    Type::Int
                }
            }
            "perp" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (v_expr, v_ty) = self.arg(scope, args, 0, state);
                    match self.expect_geom_point(v_expr.line, &v_expr, &v_ty, 2) {
                        Some(Type::Float) => float_vec(2),
                        Some(_) => int_vec(2),
                        None => Type::Error,
                    }
                }
            }
            "unit_step" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (v_expr, v_ty) = self.arg(scope, args, 0, state);
                    match self.one_num_vec(line, name, &v_expr, &v_ty, true) {
                        Ok((d, _, _)) => int_vec(d),
                        Err(t) => t,
                    }
                }
            }
            "dist" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok(_) => Type::Float,
                        Err(Type::Error) => Type::Error,
                        Err(_) => Type::Float,
                    }
                }
            }
            "dist2" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((_, true)) => Type::Float,
                        Ok((_, false)) => Type::Int,
                        Err(t) => t,
                    }
                }
            }
            "is_parallel" | "is_perp" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    if !self.unchecked(&a_expr, &a_ty) && !self.unchecked(&b_expr, &b_ty) {
                        let ak = self.resolved_fresh(line, &a_ty, Some(&a_expr));
                        let bk = self.resolved_fresh(line, &b_ty, Some(&b_expr));
                        let da = self.check_dir_operand(name, &a_expr, &ak);
                        let db = self.check_dir_operand(name, &b_expr, &bk);
                        if let (Some(d1), Some(d2)) = (da, db)
                            && d1 != d2
                        {
                            self.error(
                                line,
                                format!(
                                    "в «{name}» направления должны иметь одинаковую размерность, а получено {d1}D и {d2}D"
                                ),
                            );
                        }
                    }
                    Type::Bool
                }
            }
            "Rectangle" | "Rect" => {
                if args.is_empty() {
                    Type::AABox(2)
                } else {
                    if self.arity(line, name, args, 2..=2, &[]) {
                        let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                        let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                        self.expect_int_vec(a_expr.line, &a_expr, &a_ty, 2);
                        self.expect_int_vec(b_expr.line, &b_expr, &b_ty, 2);
                    }
                    Type::AABox(2)
                }
            }
            "Box" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, true) {
                        Ok((d, _)) => Type::AABox(d),
                        Err(t) => t,
                    }
                }
            }
            "bbox" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (pts_expr, pts_ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&pts_expr, &pts_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &pts_ty, Some(&pts_expr)) {
                            Type::List(item) | Type::Set(item) => {
                                match self.resolved_fresh(pts_expr.line, &item, None) {
                                    Type::Tuple(coords)
                                        if coords.len() == 2 || coords.len() == 3 =>
                                    {
                                        let d = coords.len() as u8;
                                        self.unify(pts_expr.line, &int_vec(d), &item);
                                        Type::AABox(d)
                                    }
                                    Type::Var(_) => {
                                        self.need_element(line, &item, "bbox");
                                        self.silent()
                                    }
                                    Type::Never => Type::Never,
                                    Type::Error => Type::Error,
                                    other => self.error_at_expr(
                                        pts_expr.line,
                                        &pts_expr,
                                        format!(
                                            "bbox(…) ожидает список или множество 2D/3D целочисленных точек, а элементы — {}",
                                            self.type_name(&other)
                                        ),
                                    ),
                                }
                            }
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error_at_expr(
                                pts_expr.line,
                                &pts_expr,
                                format!(
                                    "bbox(…) ожидает список или множество точек, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "Segment" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((d, _)) => Type::Segment(d),
                        Err(t) => t,
                    }
                }
            }
            "Ray" => {
                if !self.arity(line, name, args, 2..=2, &["through"]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    self.bool_option(scope, args, "through", state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((d, _)) => Type::Ray(d),
                        Err(t) => t,
                    }
                }
            }
            "ray_through" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((d, _)) => Type::Ray(d),
                        Err(t) => t,
                    }
                }
            }
            "Line" => {
                let has_dir = args.iter().any(|a| a.name.as_deref() == Some("dir"));
                if has_dir {
                    if !self.arity(line, name, args, 1..=1, &["dir"]) {
                        Type::Error
                    } else {
                        let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                        let dir_arg = args
                            .iter()
                            .find(|a| a.name.as_deref() == Some("dir"))
                            .expect("dir проверен");
                        let dir_ty = self.expr(scope, &dir_arg.value, state);
                        match self.pair_num_vecs(
                            line,
                            name,
                            &a_expr,
                            &a_ty,
                            &dir_arg.value,
                            &dir_ty,
                            false,
                        ) {
                            Ok((d, _)) => Type::Line(d),
                            Err(t) => t,
                        }
                    }
                } else if !self.arity(line, name, args, 2..=2, &["dir"]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    match self.pair_num_vecs(line, name, &a_expr, &a_ty, &b_expr, &b_ty, false) {
                        Ok((d, _)) => Type::Line(d),
                        Err(t) => t,
                    }
                }
            }
            "Circle" => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let (c_expr, c_ty) = self.arg(scope, args, 0, state);
                    let (r_expr, r_ty) = self.arg(scope, args, 1, state);
                    self.expect_geom_point(c_expr.line, &c_expr, &c_ty, 2);
                    self.geom_numeric(&r_expr, &r_ty);
                }
                Type::Ball(2)
            }
            "Sphere" => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let (c_expr, c_ty) = self.arg(scope, args, 0, state);
                    let (r_expr, r_ty) = self.arg(scope, args, 1, state);
                    self.expect_geom_point(c_expr.line, &c_expr, &c_ty, 3);
                    self.geom_numeric(&r_expr, &r_ty);
                }
                Type::Ball(3)
            }
            "intersects" => {
                if self.arity(line, name, args, 2..=2, &["border"]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    self.bool_option(scope, args, "border", state);
                    if !self.unchecked(&a_expr, &a_ty) {
                        let ak = self.resolved_fresh(line, &a_ty, Some(&a_expr));
                        if matches!(ak, Type::Var(_) | Type::Never | Type::Error) {
                            // ждём следующего прохода
                        } else if geom_dim(&ak).is_some() {
                            self.check_intersects_pair(line, &ak, &b_expr, &b_ty);
                        } else {
                            let what = self.type_name(&ak);
                            self.error_at_expr(
                                a_expr.line,
                                &a_expr,
                                format!(
                                    "intersects ожидает геометрические примитивы, а получено {what}"
                                ),
                            );
                        }
                    }
                }
                Type::Bool
            }
            "intersect" => {
                if !self.arity(line, name, args, 2..=2, &["border"]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    self.bool_option(scope, args, "border", state);
                    if self.unchecked(&a_expr, &a_ty) {
                        Type::Error
                    } else {
                        let ak = self.resolved_fresh(line, &a_ty, Some(&a_expr));
                        match ak {
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            _ if geom_dim(&ak).is_some() => {
                                self.check_intersect_pair(line, &ak, &b_expr, &b_ty)
                            }
                            other => {
                                let what = self.type_name(&other);
                                self.error_at_expr(
                                    a_expr.line,
                                    &a_expr,
                                    format!("intersect ожидает геометрические примитивы, а получено {what}"),
                                )
                            }
                        }
                    }
                }
            }
            _ => return None,
        })
    }

    fn check_dir_operand(&mut self, fn_name: &str, expr: &Expr, kind: &Type) -> Option<u8> {
        match kind {
            Type::Tuple(items) if items.len() == 2 || items.len() == 3 => {
                let coord = self.table.fresh();
                for item in items {
                    if self.geom_numeric_element(expr.line, item) {
                        self.unify(expr.line, &coord, item);
                    }
                }
                Some(items.len() as u8)
            }
            Type::Segment(d) | Type::Ray(d) | Type::Line(d) => Some(*d),
            Type::Var(_) | Type::Never | Type::Error => None,
            other => {
                let what = self.type_name(other);
                self.error_at_expr(
                    expr.line,
                    expr,
                    format!(
                        "в «{fn_name}» ожидается вектор, отрезок, луч или прямая, а это {what}"
                    ),
                );
                dir_dim(other)
            }
        }
    }
}
