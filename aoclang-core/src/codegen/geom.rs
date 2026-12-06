//! Генерация кода Rust для 2D/3D векторов и геометрических примитивов:
//! `AABox<D>`, `Segment<D>`, `Ray<D>`, `Line<D>`, `Ball<D>`.

use super::*;

pub(super) fn is_int_tuple(ty: &Type) -> bool {
    matches!(ty, Type::Tuple(items) if items.first() == Some(&Type::Int))
}

pub(super) fn tuple_dim(ty: &Type) -> u8 {
    match ty {
        Type::Tuple(items) => items.len() as u8,
        _ => unreachable!("ожидался кортеж-вектор, а получено {ty:?}"),
    }
}

pub(super) fn i64_arr(code: &Code, d: u8) -> String {
    let v = code.value();
    match d {
        2 => format!("{{ let __p = {v}; [__p.0, __p.1] }}"),
        3 => format!("{{ let __p = {v}; [__p.0, __p.1, __p.2] }}"),
        _ => unreachable!(),
    }
}

pub(super) fn f64_arr(code: &Code, d: u8) -> String {
    let v = code.value();
    if is_int_tuple(&code.ty) {
        match d {
            2 => format!("{{ let __p = {v}; [__p.0 as f64, __p.1 as f64] }}"),
            3 => format!("{{ let __p = {v}; [__p.0 as f64, __p.1 as f64, __p.2 as f64] }}"),
            _ => unreachable!(),
        }
    } else {
        match d {
            2 => format!("{{ let __p = {v}; [__p.0, __p.1] }}"),
            3 => format!("{{ let __p = {v}; [__p.0, __p.1, __p.2] }}"),
            _ => unreachable!(),
        }
    }
}

pub(super) fn f64_tuple(code: &Code, d: u8) -> String {
    let v = code.value();
    if is_int_tuple(&code.ty) {
        match d {
            2 => format!("{{ let __p = {v}; (__p.0 as f64, __p.1 as f64) }}"),
            3 => format!("{{ let __p = {v}; (__p.0 as f64, __p.1 as f64, __p.2 as f64) }}"),
            _ => unreachable!(),
        }
    } else {
        v
    }
}

pub(super) fn f64_scalar(code: &Code) -> String {
    if code.ty == Type::Int {
        format!("({} as f64)", code.value())
    } else {
        code.value()
    }
}

pub(super) fn aabox_binary_text(
    op: BinOp,
    left: &Code,
    left_ty: &Type,
    right: &Code,
    right_ty: &Type,
    line: u32,
) -> String {
    match op {
        BinOp::Add => match (left_ty, right_ty) {
            (Type::AABox(d), _) => {
                format!("{}.shift({}, 1, {line})", left.place(), i64_arr(right, *d))
            }
            (_, Type::AABox(d)) => {
                format!("{}.shift({}, 1, {line})", right.place(), i64_arr(left, *d))
            }
            _ => unreachable!(),
        },
        BinOp::Sub => match left_ty {
            Type::AABox(d) => format!("{}.shift({}, -1, {line})", left.place(), i64_arr(right, *d)),
            _ => unreachable!(),
        },
        BinOp::Intersect => format!("{}.intersect_box({}, true)", left.place(), right.refer()),
        _ => unreachable!(),
    }
}

pub(super) fn geom_membership_text(it: &Code, c: &Code) -> String {
    match &c.ty {
        Type::AABox(d) | Type::Ball(d) => {
            if is_int_tuple(&it.ty) {
                format!("{}.contains_int({}, true)", c.place(), i64_arr(it, *d))
            } else {
                format!("{}.contains_float({}, true)", c.place(), f64_arr(it, *d))
            }
        }
        Type::Segment(d) | Type::Ray(d) => {
            if is_int_tuple(&it.ty) {
                format!("{}.contains_int({}, true)", c.place(), i64_arr(it, *d))
            } else {
                format!("{}.contains_tuple({}, true)", c.place(), f64_tuple(it, *d))
            }
        }
        Type::Line(d) => {
            if is_int_tuple(&it.ty) {
                format!("{}.contains_int({}, true)", c.place(), i64_arr(it, *d))
            } else {
                format!("{}.contains_tuple({})", c.place(), f64_tuple(it, *d))
            }
        }
        _ => unreachable!(),
    }
}

pub(super) fn geom_attr_text(place: &str, recv_ty: &Type, name: &str, line: u32) -> String {
    match recv_ty {
        Type::AABox(2) => match name {
            "lo" => format!("{place}.lo_tuple()"),
            "hi" => format!("{place}.hi_tuple()"),
            "left" => format!("{place}.lo[0]"),
            "top" => format!("{place}.lo[1]"),
            "right" => format!("{place}.hi[0]"),
            "bottom" => format!("{place}.hi[1]"),
            "w" => format!("{place}.width({line})"),
            "h" => format!("{place}.height({line})"),
            "size" => format!("{place}.size_tuple({line})"),
            "area" => format!("{place}.area({line})"),
            "perimeter" => format!("{place}.perimeter({line})"),
            "cells" => format!("{place}.cells({line})"),
            "center" => format!("{place}.center()"),
            "empty" => format!("{place}.is_empty()"),
            _ => unreachable!(),
        },
        Type::AABox(3) => match name {
            "lo" => format!("{place}.lo_tuple()"),
            "hi" => format!("{place}.hi_tuple()"),
            "size" => format!("{place}.size_tuple({line})"),
            "volume" => format!("{place}.volume({line})"),
            "surface" => format!("{place}.surface({line})"),
            "cells" => format!("{place}.cells({line})"),
            "center" => format!("{place}.center()"),
            "empty" => format!("{place}.is_empty()"),
            _ => unreachable!(),
        },
        Type::Segment(_) => match name {
            "a" => format!("{place}.a_tuple()"),
            "b" => format!("{place}.b_tuple()"),
            "dir" => format!("{place}.dir_tuple()"),
            "mid" => format!("{place}.mid_tuple()"),
            "len" => format!("{place}.length()"),
            "len2" => format!("{place}.length2()"),
            _ => unreachable!(),
        },
        Type::Ray(_) => match name {
            "origin" => format!("{place}.origin_tuple()"),
            "dir" => format!("{place}.dir_tuple()"),
            _ => unreachable!(),
        },
        Type::Line(_) => match name {
            "a" => format!("{place}.a_tuple()"),
            "dir" => format!("{place}.dir_tuple()"),
            _ => unreachable!(),
        },
        Type::Ball(2) => match name {
            "center" => format!("{place}.center_tuple()"),
            "r" => format!("{place}.r"),
            "area" => format!("{place}.area()"),
            "perimeter" => format!("{place}.perimeter()"),
            _ => unreachable!(),
        },
        Type::Ball(3) => match name {
            "center" => format!("{place}.center_tuple()"),
            "r" => format!("{place}.r"),
            "volume" => format!("{place}.volume()"),
            "surface" => format!("{place}.surface()"),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    }
}

pub(super) fn intersects_pair_text(a: &Code, b: &Code, border: &str) -> String {
    let ar = a.refer();
    let br = b.refer();
    match (&a.ty, &b.ty) {
        (Type::AABox(_), Type::AABox(_)) => format!("{}.overlaps({br}, {border})", a.place()),
        (
            Type::Segment(2) | Type::Ray(2) | Type::Line(2),
            Type::Segment(2) | Type::Ray(2) | Type::Line(2),
        ) => format!("aoclang::geom::linear_intersects({ar}, {br}, {border})"),
        (Type::Segment(2) | Type::Ray(2) | Type::Line(2), Type::AABox(2)) => {
            format!("aoclang::geom::linear_box_intersects({ar}, {br}, {border})")
        }
        (Type::AABox(2), Type::Segment(2) | Type::Ray(2) | Type::Line(2)) => {
            format!("aoclang::geom::linear_box_intersects({br}, {ar}, {border})")
        }
        (Type::Segment(2) | Type::Ray(2) | Type::Line(2), Type::Ball(2)) => {
            format!("aoclang::geom::linear_circle_intersects({ar}, {br}, {border})")
        }
        (Type::Ball(2), Type::Segment(2) | Type::Ray(2) | Type::Line(2)) => {
            format!("aoclang::geom::linear_circle_intersects({br}, {ar}, {border})")
        }
        (Type::Ball(_), Type::Ball(_)) => {
            format!("aoclang::geom::ball_intersects({ar}, {br}, {border})")
        }
        (Type::Ball(_), Type::AABox(_)) => {
            format!("aoclang::geom::ball_box_intersects({ar}, {br}, {border})")
        }
        (Type::AABox(_), Type::Ball(_)) => {
            format!("aoclang::geom::ball_box_intersects({br}, {ar}, {border})")
        }
        _ => unreachable!("intersects_pair_text: {:?} vs {:?}", a.ty, b.ty),
    }
}

pub(super) fn intersect_pair_text(a: &Code, b: &Code, border: &str) -> String {
    let ar = a.refer();
    let br = b.refer();
    match (&a.ty, &b.ty) {
        (Type::AABox(_), Type::AABox(_)) => format!("{}.intersect_box({br}, {border})", a.place()),
        (
            Type::Segment(2) | Type::Ray(2) | Type::Line(2),
            Type::Segment(2) | Type::Ray(2) | Type::Line(2),
        ) => format!("aoclang::geom::linear_intersect_point({ar}, {br}, {border})"),
        (Type::Segment(2) | Type::Ray(2) | Type::Line(2), Type::AABox(2)) => {
            format!("aoclang::geom::linear_box_intersect_points({ar}, {br}, {border})")
        }
        (Type::AABox(2), Type::Segment(2) | Type::Ray(2) | Type::Line(2)) => {
            format!("aoclang::geom::linear_box_intersect_points({br}, {ar}, {border})")
        }
        (Type::Segment(2) | Type::Ray(2) | Type::Line(2), Type::Ball(2)) => {
            format!("aoclang::geom::linear_circle_intersect({ar}, {br}, {border})")
        }
        (Type::Ball(2), Type::Segment(2) | Type::Ray(2) | Type::Line(2)) => {
            format!("aoclang::geom::linear_circle_intersect({br}, {ar}, {border})")
        }
        (Type::Ball(2), Type::Ball(2)) => {
            format!("{{ let _ = {border}; aoclang::geom::circle_circle_intersect({ar}, {br}) }}")
        }
        (Type::Ball(2), Type::AABox(2)) => {
            format!("{{ let _ = {border}; aoclang::geom::circle_box_intersect({ar}, {br}) }}")
        }
        (Type::AABox(2), Type::Ball(2)) => {
            format!("{{ let _ = {border}; aoclang::geom::circle_box_intersect({br}, {ar}) }}")
        }
        _ => unreachable!("intersect_pair_text: {:?} vs {:?}", a.ty, b.ty),
    }
}

pub(super) fn geom_ray_through_text(a: &Code, b: &Code) -> String {
    let d = tuple_dim(&a.ty);
    if is_int_tuple(&a.ty) && is_int_tuple(&b.ty) {
        format!(
            "aoclang::Ray::<{d}>::through_int({}, {})",
            i64_arr(a, d),
            i64_arr(b, d)
        )
    } else {
        format!(
            "aoclang::Ray::<{d}>::through_float({}, {})",
            f64_arr(a, d),
            f64_arr(b, d)
        )
    }
}

pub(super) fn geom_method_text(
    recv: &Code,
    place: &str,
    name: &str,
    positional: &[Code],
    border: &str,
    line: u32,
) -> String {
    match (&recv.ty, name) {
        (Type::AABox(d), "resize") => {
            let off = &positional[0];
            match &off.ty {
                Type::Int => format!("{place}.resize_scalar({}, {line})", off.value()),
                Type::List(_) => format!("{place}.resize_list({}, {line})", off.refer()),
                Type::Tuple(items) if matches!(items.first(), Some(Type::Tuple(_))) => {
                    let v = off.value();
                    match *d {
                        2 => format!(
                            "{{ let __o = {v}; {place}.resize_corners([__o.0.0, __o.0.1], [__o.1.0, __o.1.1], {line}) }}"
                        ),
                        3 => format!(
                            "{{ let __o = {v}; {place}.resize_corners([__o.0.0, __o.0.1, __o.0.2], [__o.1.0, __o.1.1, __o.1.2], {line}) }}"
                        ),
                        _ => unreachable!(),
                    }
                }
                Type::Tuple(_) => {
                    format!("{place}.resize_symmetric({}, {line})", i64_arr(off, *d))
                }
                _ => unreachable!("resize arg: {:?}", off.ty),
            }
        }
        (Type::AABox(d), "shift") => {
            format!("{place}.shift({}, 1, {line})", i64_arr(&positional[0], *d))
        }
        (Type::AABox(_), "corners") => format!("{place}.corners()"),
        (Type::AABox(_), "overlaps") => {
            format!("{place}.overlaps({}, {border})", positional[0].refer())
        }
        (Type::AABox(d) | Type::Ball(d), "contains") => {
            let pt = &positional[0];
            if is_int_tuple(&pt.ty) {
                format!("{place}.contains_int({}, {border})", i64_arr(pt, *d))
            } else {
                format!("{place}.contains_float({}, {border})", f64_arr(pt, *d))
            }
        }
        (Type::Segment(d) | Type::Ray(d), "contains") => {
            let pt = &positional[0];
            if is_int_tuple(&pt.ty) {
                format!("{place}.contains_int({}, {border})", i64_arr(pt, *d))
            } else {
                format!("{place}.contains_tuple({}, {border})", f64_tuple(pt, *d))
            }
        }
        (Type::Line(d), "contains") => {
            let pt = &positional[0];
            if is_int_tuple(&pt.ty) {
                format!(
                    "{{ let _ = {border}; {place}.contains_int({}, true) }}",
                    i64_arr(pt, *d)
                )
            } else {
                format!(
                    "{{ let _ = {border}; {place}.contains_tuple({}) }}",
                    f64_tuple(pt, *d)
                )
            }
        }
        (Type::Segment(_) | Type::Ray(_) | Type::Line(_), "at") => {
            format!("{place}.at_tuple({})", f64_scalar(&positional[0]))
        }
        (Type::Segment(d) | Type::Ray(d) | Type::Line(d), "project") => {
            format!("{place}.project_tuple({})", f64_tuple(&positional[0], *d))
        }
        (Type::Segment(d) | Type::Ray(d) | Type::Line(d), "dist") => {
            format!("{place}.dist_tuple({})", f64_tuple(&positional[0], *d))
        }
        (Type::Segment(2) | Type::Ray(2) | Type::Line(2), "perp_at") => {
            format!("{place}.perp_at({})", f64_tuple(&positional[0], 2))
        }
        (Type::Segment(2), "lattice_points") => format!("{place}.lattice_points({line})"),
        (Type::Ball(2), "tangents_from") => {
            format!("{place}.tangents_from({})", f64_tuple(&positional[0], 2))
        }
        (Type::Ball(2), "tangent_lines") => {
            format!("{place}.tangent_lines({})", f64_tuple(&positional[0], 2))
        }
        (_, "intersects") => intersects_pair_text(recv, &positional[0], border),
        (_, "intersect") => intersect_pair_text(recv, &positional[0], border),
        _ => unreachable!("geom_method_text: {:?}.{name}", recv.ty),
    }
}

fn dir_dim_of(ty: &Type) -> u8 {
    match ty {
        Type::Tuple(items) => items.len() as u8,
        Type::Segment(d) | Type::Ray(d) | Type::Line(d) => *d,
        _ => unreachable!(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn geom_builtin_text(
    name: &str,
    codes: &[Code],
    dir_opt: Option<&Code>,
    through_opt: Option<&Code>,
    border: &str,
    result_ty: &Type,
    line: u32,
) -> Option<String> {
    Some(match name {
        "dot" => {
            let d = tuple_dim(&codes[0].ty);
            if *result_ty == Type::Int {
                format!(
                    "aoclang::geom::dot{d}_int({}, {}, {line})",
                    codes[0].value(),
                    codes[1].value()
                )
            } else {
                format!(
                    "aoclang::geom::dot{d}_float({}, {})",
                    f64_tuple(&codes[0], d),
                    f64_tuple(&codes[1], d)
                )
            }
        }
        "cross" => {
            let d = tuple_dim(&codes[0].ty);
            let is_int = *result_ty == Type::Int || is_int_tuple(result_ty);
            if is_int {
                format!(
                    "aoclang::geom::cross{d}_int({}, {}, {line})",
                    codes[0].value(),
                    codes[1].value()
                )
            } else {
                format!(
                    "aoclang::geom::cross{d}_float({}, {})",
                    f64_tuple(&codes[0], d),
                    f64_tuple(&codes[1], d)
                )
            }
        }
        "ccw" => {
            if is_int_tuple(&codes[0].ty)
                && is_int_tuple(&codes[1].ty)
                && is_int_tuple(&codes[2].ty)
            {
                format!(
                    "aoclang::geom::ccw_int({}, {}, {})",
                    codes[0].value(),
                    codes[1].value(),
                    codes[2].value()
                )
            } else {
                format!(
                    "aoclang::geom::ccw_float({}, {}, {})",
                    f64_tuple(&codes[0], 2),
                    f64_tuple(&codes[1], 2),
                    f64_tuple(&codes[2], 2)
                )
            }
        }
        "perp" => {
            if is_int_tuple(&codes[0].ty) {
                format!("aoclang::geom::perp_int({}, {line})", codes[0].value())
            } else {
                format!("aoclang::geom::perp_float({})", f64_tuple(&codes[0], 2))
            }
        }
        "unit_step" => {
            let d = tuple_dim(&codes[0].ty);
            format!("aoclang::geom::unit_step{d}({}, {line})", codes[0].value())
        }
        "dist" => {
            let d = tuple_dim(&codes[0].ty);
            format!(
                "aoclang::geom::dist_{d}d({}, {})",
                f64_tuple(&codes[0], d),
                f64_tuple(&codes[1], d)
            )
        }
        "dist2" => {
            let d = tuple_dim(&codes[0].ty);
            if *result_ty == Type::Int {
                format!(
                    "aoclang::geom::dist2_{d}d_int({}, {}, {line})",
                    codes[0].value(),
                    codes[1].value()
                )
            } else {
                format!(
                    "aoclang::geom::dist2_{d}d_float({}, {})",
                    f64_tuple(&codes[0], d),
                    f64_tuple(&codes[1], d)
                )
            }
        }
        "is_parallel" => {
            let d = dir_dim_of(&codes[0].ty);
            format!(
                "aoclang::geom::parallel_{d}d({}, {})",
                codes[0].refer(),
                codes[1].refer()
            )
        }
        "is_perp" => {
            let d = dir_dim_of(&codes[0].ty);
            format!(
                "aoclang::geom::perp_{d}d({}, {})",
                codes[0].refer(),
                codes[1].refer()
            )
        }
        "Rectangle" | "Rect" => {
            if codes.is_empty() {
                "aoclang::AABox::<2>::empty_box()".to_string()
            } else {
                format!(
                    "aoclang::AABox::new2({}, {})",
                    codes[0].value(),
                    codes[1].value()
                )
            }
        }
        "Box" => {
            let d = tuple_dim(&codes[0].ty);
            format!(
                "aoclang::AABox::new{d}({}, {})",
                codes[0].value(),
                codes[1].value()
            )
        }
        "bbox" => {
            let Type::AABox(d) = result_ty else {
                unreachable!()
            };
            match &codes[0].ty {
                Type::Set(_) => format!("aoclang::AABox::<{d}>::bbox_set({})", codes[0].refer()),
                _ => format!("aoclang::AABox::<{d}>::bbox_slice({})", codes[0].refer()),
            }
        }
        "Segment" => {
            let d = tuple_dim(&codes[0].ty);
            if is_int_tuple(&codes[0].ty) && is_int_tuple(&codes[1].ty) {
                format!(
                    "aoclang::Segment::<{d}>::from_int({}, {})",
                    i64_arr(&codes[0], d),
                    i64_arr(&codes[1], d)
                )
            } else {
                format!(
                    "aoclang::Segment::<{d}>::from_float({}, {})",
                    f64_arr(&codes[0], d),
                    f64_arr(&codes[1], d)
                )
            }
        }
        "Ray" => {
            let d = tuple_dim(&codes[0].ty);
            let both_int = is_int_tuple(&codes[0].ty) && is_int_tuple(&codes[1].ty);
            match through_opt.map(Code::value).as_deref() {
                None | Some("false") => {
                    if both_int {
                        format!(
                            "aoclang::Ray::<{d}>::from_int({}, {})",
                            i64_arr(&codes[0], d),
                            i64_arr(&codes[1], d)
                        )
                    } else {
                        format!(
                            "aoclang::Ray::<{d}>::from_float({}, {})",
                            f64_arr(&codes[0], d),
                            f64_arr(&codes[1], d)
                        )
                    }
                }
                Some("true") => geom_ray_through_text(&codes[0], &codes[1]),
                Some(flag) => {
                    if both_int {
                        let a = i64_arr(&codes[0], d);
                        let b = i64_arr(&codes[1], d);
                        format!(
                            "if {flag} {{ aoclang::Ray::<{d}>::through_int({a}, {b}) }} else {{ aoclang::Ray::<{d}>::from_int({a}, {b}) }}"
                        )
                    } else {
                        let a = f64_arr(&codes[0], d);
                        let b = f64_arr(&codes[1], d);
                        format!(
                            "if {flag} {{ aoclang::Ray::<{d}>::through_float({a}, {b}) }} else {{ aoclang::Ray::<{d}>::from_float({a}, {b}) }}"
                        )
                    }
                }
            }
        }
        "ray_through" => geom_ray_through_text(&codes[0], &codes[1]),
        "Line" => {
            let d = tuple_dim(&codes[0].ty);
            if let Some(dir_code) = dir_opt {
                if is_int_tuple(&codes[0].ty) && is_int_tuple(&dir_code.ty) {
                    format!(
                        "aoclang::Line::<{d}>::from_point_dir_int({}, {})",
                        i64_arr(&codes[0], d),
                        i64_arr(dir_code, d)
                    )
                } else {
                    format!(
                        "aoclang::Line::<{d}>::from_point_dir_float({}, {})",
                        f64_arr(&codes[0], d),
                        f64_arr(dir_code, d)
                    )
                }
            } else if is_int_tuple(&codes[0].ty) && is_int_tuple(&codes[1].ty) {
                format!(
                    "aoclang::Line::<{d}>::from_points_int({}, {})",
                    i64_arr(&codes[0], d),
                    i64_arr(&codes[1], d)
                )
            } else {
                format!(
                    "aoclang::Line::<{d}>::from_points_float({}, {})",
                    f64_arr(&codes[0], d),
                    f64_arr(&codes[1], d)
                )
            }
        }
        "Circle" | "Sphere" => {
            let d = if name == "Circle" { 2 } else { 3 };
            if is_int_tuple(&codes[0].ty) && codes[1].ty == Type::Int {
                format!(
                    "aoclang::Ball::<{d}>::from_int({}, {}, \"{name}\", {line})",
                    i64_arr(&codes[0], d),
                    codes[1].value()
                )
            } else {
                format!(
                    "aoclang::Ball::<{d}>::from_float({}, {}, \"{name}\", {line})",
                    f64_arr(&codes[0], d),
                    f64_scalar(&codes[1])
                )
            }
        }
        "intersects" => intersects_pair_text(&codes[0], &codes[1], border),
        "intersect" => intersect_pair_text(&codes[0], &codes[1], border),
        _ => return None,
    })
}
