//! Генерация Rust-кода для операций модуля визуализации `vis` и дескриптора `VisScene`.

use super::*;

fn as_vis_str_expr(code: &Code) -> String {
    if code.pre.is_empty()
        && !code.deferred_effect
        && code.ty == Type::Str
        && let Val::Owned(s) = &code.val
        && let Some(inner) = s
            .strip_prefix("String::from(")
            .and_then(|r| r.strip_suffix(')'))
        && super::is_rust_quoted(inner, b'"')
    {
        return inner.to_string();
    }
    if code.ty == Type::StrSlice {
        return code.value();
    }
    format!("({}).as_str()", code.place())
}

fn as_vis_f64_expr(code: &Code) -> String {
    if code.ty == Type::Float {
        code.value()
    } else {
        format!("({} as f64)", code.value())
    }
}

impl<'a> Gen<'a> {
    pub(super) fn vis_mod(&self) -> String {
        format!("{}::vis", self.io_mod())
    }

    /// Генерирует вызов `aoclang::vis::*` (или `aoclang_rt_std::vis::*` в `Profile::Core`)
    /// с материализацией всех позиционных и именованных аргументов строго слева направо.
    pub(super) fn codegen_vis_call(
        &mut self,
        expr: &Expr,
        op: &str,
        recv_opt: Option<&Expr>,
        args: &[Arg],
    ) -> Code {
        let ty = self.ty(expr);
        let vis_mod = self.vis_mod();

        let mut raw = Vec::with_capacity(args.len() + usize::from(recv_opt.is_some()));
        if let Some(recv) = recv_opt {
            raw.push(self.expr(recv));
        }
        for arg in args {
            raw.push(self.expr(&arg.value));
        }

        let (mut pre, mut codes) = self.materialize(raw);
        if codes.iter().any(|c| c.ty == Type::Never) || ty == Type::Never {
            return self.never_code_from(pre, &codes, ty);
        }

        let target_expr = if recv_opt.is_some() {
            let r = codes.remove(0);
            format!("Some({})", r.value())
        } else {
            "None".to_string()
        };

        let mut positional: Vec<Code> = Vec::new();
        let mut named: Vec<(&str, Code)> = Vec::new();
        for (arg, code) in args.iter().zip(codes) {
            match arg.name.as_deref() {
                None => positional.push(code),
                Some(k) => named.push((k, code)),
            }
        }

        let find_named =
            |key: &str| -> Option<&Code> { named.iter().find(|(k, _)| *k == key).map(|(_, c)| c) };
        let str_kw = |key: &str, default_lit: &str| -> String {
            match find_named(key) {
                Some(c) => as_vis_str_expr(c),
                None => format!("{default_lit:?}"),
            }
        };
        let bool_kw = |key: &str, default_val: bool| -> String {
            match find_named(key) {
                Some(c) => c.value(),
                None => default_val.to_string(),
            }
        };
        let opt_bool_kw = |key: &str| -> String {
            match find_named(key) {
                Some(c) => format!("Some({})", c.value()),
                None => "None".to_string(),
            }
        };
        let opt_f64_kw = |key: &str| -> String {
            match find_named(key) {
                Some(c) => format!("Some({})", as_vis_f64_expr(c)),
                None => "None".to_string(),
            }
        };
        let opt_int_kw = |key: &str| -> String {
            match find_named(key) {
                Some(c) => format!("Some({} as i64)", c.value()),
                None => "None".to_string(),
            }
        };

        if matches!(op, "scene" | "view") {
            let name_s = as_vis_str_expr(&positional[0]);
            let kind_s = str_kw("kind", "plane");
            let scale_s = match find_named("scale") {
                Some(c) => format!("Some({})", as_vis_str_expr(c)),
                None => "None".to_string(),
            };
            let y_axis_s = str_kw("y_axis", "auto");
            let accum_s = bool_kw("accumulate", true);
            let grid_s = bool_kw("grid", true);
            let caption_s = str_kw("caption", "");
            let call_text = format!(
                "{vis_mod}::scene({name_s}, {kind_s}, {scale_s}, {y_axis_s}, {accum_s}, {grid_s}, {caption_s})"
            );
            return self.result(call_text, Type::VisScene, pre);
        }

        let stmt_text = match op {
            "title" => {
                let text_s = as_vis_str_expr(&positional[0]);
                format!("{vis_mod}::title({text_s});")
            }
            "step" => {
                let cap_s = if positional.is_empty() {
                    "\"\"".to_string()
                } else {
                    as_vis_str_expr(&positional[0])
                };
                let focus_s = match find_named("focus") {
                    None => "None".to_string(),
                    Some(fc) => match &fc.ty {
                        Type::AABox(2) => format!(
                            "{{ let __fb = {}; {vis_mod}::focus_box(__fb.empty, __fb.lo, __fb.hi) }}",
                            fc.refer()
                        ),
                        Type::List(_) => format!("{vis_mod}::focus_pts({})", fc.refer()),
                        _ => format!("{vis_mod}::focus_pt({})", fc.value()),
                    },
                };
                let ms_s = opt_int_kw("ms");
                format!("{vis_mod}::step({target_expr}, {cap_s}, {focus_s}, {ms_s});")
            }
            "caption" => {
                let text_s = as_vis_str_expr(&positional[0]);
                format!("{vis_mod}::caption({target_expr}, {text_s});")
            }
            "clear" => format!("{vis_mod}::clear({target_expr});"),
            "point" => {
                let pt_s = positional[0].value();
                let label_s = str_kw("label", "");
                let group_s = str_kw("group", "");
                let color_s = str_kw("color", "");
                let coords_s = opt_bool_kw("coords");
                let target_s = bool_kw("target", false);
                let axes_s = bool_kw("axes", false);
                let size_s = opt_f64_kw("size");
                let id_s = str_kw("id", "");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::point({target_expr}, {pt_s}, {label_s}, {group_s}, {color_s}, {coords_s}, {target_s}, {axes_s}, {size_s}, {id_s}, {bg_s}, {once_s});"
                )
            }
            "points" => {
                let pts_ref = positional[0].refer();
                let group_s = str_kw("group", "");
                let color_s = str_kw("color", "");
                let size_s = opt_f64_kw("size");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                let helper = if matches!(positional[0].ty, Type::Set(_)) {
                    "points_set"
                } else {
                    "points_slice"
                };
                format!(
                    "{vis_mod}::{helper}({target_expr}, {pts_ref}, {group_s}, {color_s}, {size_s}, {bg_s}, {once_s});"
                )
            }
            "segment" => {
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let dashed_s = bool_kw("dashed", false);
                let width_s = opt_f64_kw("width");
                let group_s = str_kw("group", "");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                if positional.len() == 1 {
                    let seg_ref = positional[0].refer();
                    format!(
                        "{{ let __sg = {seg_ref}; {vis_mod}::segment({target_expr}, __sg.a, __sg.b, {label_s}, {color_s}, {dashed_s}, {width_s}, {group_s}, {bg_s}, {once_s}); }}"
                    )
                } else {
                    let a_s = positional[0].value();
                    let b_s = positional[1].value();
                    format!(
                        "{vis_mod}::segment({target_expr}, {a_s}, {b_s}, {label_s}, {color_s}, {dashed_s}, {width_s}, {group_s}, {bg_s}, {once_s});"
                    )
                }
            }
            "midpoint" => {
                let a_s = positional[0].value();
                let b_s = positional[1].value();
                let mid_s = if positional.len() >= 3 {
                    format!(
                        "Some({vis_mod}::VisPt::to_vis_pt({}))",
                        positional[2].value()
                    )
                } else {
                    "None".to_string()
                };
                let label_s = str_kw("label", "середина");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::midpoint({target_expr}, {a_s}, {b_s}, {mid_s}, {label_s}, {color_s}, {group_s}, {once_s});"
                )
            }
            "arrow" => {
                let from_s = positional[0].value();
                let to_s = positional[1].value();
                let label_s = str_kw("label", "");
                let delta_s = bool_kw("delta", false);
                let color_s = str_kw("color", "");
                let curve_s = opt_f64_kw("curve");
                let dashed_s = bool_kw("dashed", false);
                let group_s = str_kw("group", "");
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::arrow({target_expr}, {from_s}, {to_s}, {label_s}, {delta_s}, {color_s}, {curve_s}, {dashed_s}, {group_s}, {once_s});"
                )
            }
            "measure" => {
                let a_s = positional[0].value();
                let b_s = positional[1].value();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::measure({target_expr}, {a_s}, {b_s}, {label_s}, {color_s}, {once_s});"
                )
            }
            "poly" => {
                let pts_ref = positional[0].refer();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let closed_s = bool_kw("closed", true);
                let fill_s = bool_kw("fill", true);
                let dashed_s = bool_kw("dashed", false);
                let group_s = str_kw("group", "");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::poly({target_expr}, {pts_ref}, {label_s}, {color_s}, {closed_s}, {fill_s}, {dashed_s}, {group_s}, {bg_s}, {once_s});"
                )
            }
            "rect" => {
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let fill_s = bool_kw("fill", true);
                let dashed_s = bool_kw("dashed", false);
                let group_s = str_kw("group", "");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                if positional.len() == 1 {
                    let box_ref = positional[0].refer();
                    format!(
                        "{{ let __rb = {box_ref}; {vis_mod}::rect_box({target_expr}, __rb.empty, __rb.lo, __rb.hi, {label_s}, {color_s}, {fill_s}, {dashed_s}, {group_s}, {bg_s}, {once_s}); }}"
                    )
                } else {
                    let a_s = positional[0].value();
                    let b_s = positional[1].value();
                    format!(
                        "{vis_mod}::rect_pts({target_expr}, {a_s}, {b_s}, {label_s}, {color_s}, {fill_s}, {dashed_s}, {group_s}, {bg_s}, {once_s});"
                    )
                }
            }
            "grid" => {
                let g_ref = positional[0].refer();
                let palette_s = match find_named("palette") {
                    None => format!("{vis_mod}::palette_str(\"terrain\")"),
                    Some(pc) => match &pc.ty {
                        Type::Dict(..) => format!("{vis_mod}::palette_map({})", pc.refer()),
                        _ => format!("{vis_mod}::palette_str({})", as_vis_str_expr(pc)),
                    },
                };
                let chars_s = bool_kw("chars", true);
                let bg_s = bool_kw("bg", true);
                format!(
                    "{{ let __vg = {g_ref}; {vis_mod}::grid({target_expr}, || (__vg.w, __vg.h, __vg.rows()), {palette_s}, {chars_s}, {bg_s}); }}"
                )
            }
            "cell" => {
                let pt_s = positional[0].value();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let target_s = bool_kw("target", false);
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::cell({target_expr}, {pt_s}, {label_s}, {color_s}, {group_s}, {target_s}, {once_s});"
                )
            }
            "cells" => {
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let bg_s = bool_kw("bg", false);
                let once_s = bool_kw("once", false);
                match &positional[0].ty {
                    Type::AABox(2) => {
                        let box_ref = positional[0].refer();
                        format!(
                            "{{ let __cb = {box_ref}; {vis_mod}::cells_box({target_expr}, __cb.empty, __cb.lo, __cb.hi, {color_s}, {group_s}, {bg_s}, {once_s}); }}"
                        )
                    }
                    Type::Set(_) => {
                        let pts_ref = positional[0].refer();
                        format!(
                            "{vis_mod}::cells_set({target_expr}, {pts_ref}, {color_s}, {group_s}, {bg_s}, {once_s});"
                        )
                    }
                    _ => {
                        let pts_ref = positional[0].refer();
                        format!(
                            "{vis_mod}::cells_slice({target_expr}, {pts_ref}, {color_s}, {group_s}, {bg_s}, {once_s});"
                        )
                    }
                }
            }
            "path" => {
                let pts_ref = positional[0].refer();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let arrows_s = bool_kw("arrows", false);
                let dashed_s = bool_kw("dashed", false);
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::path({target_expr}, {pts_ref}, {label_s}, {color_s}, {group_s}, {arrows_s}, {dashed_s}, {once_s});"
                )
            }
            "graph" => {
                let g_ref = positional[0].refer();
                let directed_s = bool_kw("directed", false);
                let layout_s = str_kw("layout", "auto");
                let helper = match &positional[0].ty {
                    Type::Dict(k, v) => match v.as_ref() {
                        Type::List(elem) if elem.as_ref() != k.as_ref() => "graph_adj_weighted",
                        _ => "graph_adj_unweighted",
                    },
                    Type::List(elem) => match elem.as_ref() {
                        Type::Tuple(items) if items.len() == 3 => "graph_edges_weighted",
                        _ => "graph_edges_unweighted",
                    },
                    _ => "graph_edges_unweighted",
                };
                format!("{vis_mod}::{helper}({target_expr}, {g_ref}, {directed_s}, {layout_s});")
            }
            "node" => {
                let key_ref = positional[0].refer();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let pos_s = match find_named("pos") {
                    Some(pc) => format!("Some({vis_mod}::VisPt::to_vis_pt({}))", pc.value()),
                    None => "None".to_string(),
                };
                let target_s = bool_kw("target", false);
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::node({target_expr}, {key_ref}, {label_s}, {color_s}, {group_s}, {pos_s}, {target_s}, {once_s});"
                )
            }
            "edge" => {
                let u_ref = positional[0].refer();
                let v_ref = positional[1].refer();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let directed_s = opt_bool_kw("directed");
                let dashed_s = bool_kw("dashed", false);
                let curve_s = opt_f64_kw("curve");
                let group_s = str_kw("group", "");
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::edge({target_expr}, {u_ref}, {v_ref}, {label_s}, {color_s}, {directed_s}, {dashed_s}, {curve_s}, {group_s}, {once_s});"
                )
            }
            "chart" => {
                let data_ref = positional[0].refer();
                let kind_s = str_kw("kind", "bar");
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let once_s = bool_kw("once", false);
                let helper = match &positional[0].ty {
                    Type::List(elem) if matches!(elem.as_ref(), Type::Tuple(items) if items.len() == 2) => {
                        "chart_labeled"
                    }
                    _ => "chart_values",
                };
                format!(
                    "{vis_mod}::{helper}({target_expr}, {data_ref}, {kind_s}, {label_s}, {color_s}, {group_s}, {once_s});"
                )
            }
            "intervals" => {
                let ivs_ref = positional[0].refer();
                let label_s = str_kw("label", "");
                let color_s = str_kw("color", "");
                let group_s = str_kw("group", "");
                let track_s = match find_named("track") {
                    Some(c) => format!("({} as i64)", c.value()),
                    None => "0i64".to_string(),
                };
                let once_s = bool_kw("once", false);
                format!(
                    "{vis_mod}::intervals({target_expr}, {ivs_ref}, {label_s}, {color_s}, {group_s}, {track_s}, {once_s});"
                )
            }
            other => unreachable!("неизвестная операция vis в кодогенерации: {other}"),
        };

        pre.push(stmt_line(stmt_text));
        Code::unit(pre)
    }
}
