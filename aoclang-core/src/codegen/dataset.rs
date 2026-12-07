//! Операции над наборами данных в сгенерированном коде: `++ -- & | ^`, поэлементная арифметика
//! и маски. Всё сводится к трём помощникам библиотеки выполнения: `concat` и теоретико-
//! множественные (порядок — по первому вхождению), `zip_with` (два списка) и `map` (список и число).

use super::*;

pub(super) fn is_dataset(ty: &Type) -> bool {
    matches!(ty, Type::List(_) | Type::Set(_))
}

fn element(ty: &Type) -> &Type {
    match ty {
        Type::List(item) | Type::Set(item) => item,
        _ => unreachable!("набор данных — список или множество"),
    }
}

/// Аргумент-срез: список передаётся по ссылке, множество разворачивается в список.
fn slice(cg: &Gen<'_>, code: &Code, ty: &Type) -> String {
    match ty {
        Type::List(_) => code.refer(),
        Type::Set(item) => format!(
            "&({}.iter().cloned().collect::<Vec<{}>>())",
            code.place(),
            cg.rust_type(item)
        ),
        _ => unreachable!("набор данных — список или множество"),
    }
}

fn seq_mod(opts: &crate::CompileOptions) -> &'static str {
    if opts.standalone_rt {
        "aoclang_rt_alloc::seq"
    } else {
        "aoclang::seq"
    }
}

fn policy_expr(opts: &crate::CompileOptions) -> &'static str {
    match opts.runtime_policy {
        crate::RuntimePolicy::Exit101 => "aoclang_rt_core::RuntimePolicy::Exit101",
        crate::RuntimePolicy::Panic => "aoclang_rt_core::RuntimePolicy::Panic",
        crate::RuntimePolicy::TrapAbort => "aoclang_rt_core::RuntimePolicy::TrapAbort",
        crate::RuntimePolicy::ReturnResult => "aoclang_rt_core::RuntimePolicy::ReturnResult",
    }
}

/// Оба операнда вычисляются слева направо один раз, даже для пустого списка.
fn map_scalar(
    list: &Code,
    scalar: &Code,
    scalar_first: bool,
    body: String,
    opts: &crate::CompileOptions,
) -> String {
    let list = list.refer();
    let scalar = scalar.value();
    let operands = if scalar_first {
        format!("let (__scalar, __items) = ({scalar}, {list});")
    } else {
        format!("let (__items, __scalar) = ({list}, {scalar});")
    };
    let seq = seq_mod(opts);
    format!("{{ {operands} {seq}::map(__items, |__item| {body}) }}")
}

/// Арифметика двух значений-выражений `a` и `b` по типу элемента.
fn arithmetic(
    op: BinOp,
    a: &str,
    b: &str,
    item: &Type,
    line: u32,
    opts: &crate::CompileOptions,
) -> String {
    let float = matches!(item, Type::Float);
    if opts.standalone_rt {
        let pol = policy_expr(opts);
        return match op {
            BinOp::Add => format!("({a} + {b})"),
            BinOp::Sub => format!("({a} - {b})"),
            BinOp::Mul => format!("({a} * {b})"),
            BinOp::Div if float => {
                if opts.profile == crate::CompileProfile::Core {
                    format!("aoclang_rt_std::fdiv_policy({a}, {b}, {line}, {pol})")
                } else {
                    format!("({a} / {b})")
                }
            }
            BinOp::Mod if float => {
                if opts.profile == crate::CompileProfile::Core {
                    format!("aoclang_rt_std::fmod_policy({a}, {b}, {line}, {pol})")
                } else {
                    format!("({a} % {b})")
                }
            }
            BinOp::Pow if float => {
                if opts.profile == crate::CompileProfile::Core {
                    format!("aoclang_rt_std::fpow({a}, {b})")
                } else {
                    format!("({a}).powf({b})")
                }
            }
            BinOp::Div => format!("aoclang_rt_core::idiv_policy({a}, {b}, {line}, {pol})"),
            BinOp::Mod => format!("aoclang_rt_core::imod_policy({a}, {b}, {line}, {pol})"),
            BinOp::Pow => format!("aoclang_rt_core::ipow_policy({a}, {b}, {line}, {pol})"),
            _ => unreachable!("арифметическая операция"),
        };
    }
    match op {
        BinOp::Add => format!("({a} + {b})"),
        BinOp::Sub => format!("({a} - {b})"),
        BinOp::Mul => format!("({a} * {b})"),
        BinOp::Div if float => format!("aoclang::rt::fdiv({a}, {b}, {line})"),
        BinOp::Mod if float => format!("aoclang::rt::fmod({a}, {b}, {line})"),
        BinOp::Pow if float => format!("aoclang::rt::fpow({a}, {b})"),
        BinOp::Div => format!("aoclang::rt::idiv({a}, {b}, {line})"),
        BinOp::Mod => format!("aoclang::rt::imod({a}, {b}, {line})"),
        BinOp::Pow => format!("aoclang::rt::ipow({a}, {b}, {line})"),
        _ => unreachable!("арифметическая операция"),
    }
}

fn comparison(op: CmpOp, a: &str, b: &str) -> String {
    format!(
        "({a} {} {b})",
        match op {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
            CmpOp::In | CmpOp::NotIn => unreachable!("in обрабатывается отдельно"),
        }
    )
}

/// `a op b`, где хотя бы один операнд — список или множество.
#[allow(clippy::too_many_arguments)]
pub(super) fn dataset_text(
    cg: &Gen<'_>,
    op: BinOp,
    left: &Code,
    left_ty: &Type,
    right: &Code,
    right_ty: &Type,
    result: &Type,
    line: u32,
) -> String {
    let opts = cg.opts;
    let seq = seq_mod(opts);
    match (left_ty, right_ty) {
        // два множества: теоретико-множественные операции напрямую над BTreeSet
        (Type::Set(_), Type::Set(_))
            if matches!(
                op,
                BinOp::Exclude | BinOp::Intersect | BinOp::Union | BinOp::SymDiff
            ) =>
        {
            let helper = match op {
                BinOp::Exclude => "set_exclude",
                BinOp::Intersect => "set_intersect",
                BinOp::Union => "set_union",
                BinOp::SymDiff => "set_symdiff",
                _ => unreachable!(),
            };
            format!("{seq}::{helper}({}, {})", left.refer(), right.refer())
        }
        // два набора
        (Type::List(_) | Type::Set(_), Type::List(_) | Type::Set(_)) => {
            let a = slice(cg, left, left_ty);
            let b = slice(cg, right, right_ty);
            let helper = match op {
                BinOp::Concat => "concat",
                BinOp::Exclude => "exclude",
                BinOp::Intersect => "intersect",
                BinOp::Union => "union",
                BinOp::SymDiff => "symdiff",
                _ => {
                    let item = element(left_ty);
                    let ty = cg.rust_type(item);
                    let body = arithmetic(op, "(*v_x)", "(*v_y)", item, line, opts);
                    return if opts.standalone_rt {
                        format!(
                            "aoclang_rt_alloc::seq::zip_with_policy({a}, {b}, {line}, |v_x: &{ty}, v_y: &{ty}| {body}, {})",
                            policy_expr(opts)
                        )
                    } else {
                        format!(
                            "aoclang::seq::zip_with({a}, {b}, {line}, |v_x: &{ty}, v_y: &{ty}| {body})"
                        )
                    };
                }
            };
            let call = format!("{seq}::{helper}({a}, {b})");
            if matches!(result, Type::Set(_)) {
                format!("{seq}::to_set(&{call})")
            } else {
                call
            }
        }
        // список и число
        (Type::List(item), _) => {
            let body = arithmetic(op, "(*__item)", "__scalar", item, line, opts);
            map_scalar(left, right, false, body, opts)
        }
        (_, Type::List(item)) => {
            let body = arithmetic(op, "__scalar", "(*__item)", item, line, opts);
            map_scalar(right, left, true, body, opts)
        }
        _ => unreachable!("хотя бы один операнд — список"),
    }
}

/// Сравнение со списком — маска: `xs > 2`, `a == b`.
pub(super) fn mask_text(
    cg: &Gen<'_>,
    op: CmpOp,
    left: &Code,
    left_ty: &Type,
    right: &Code,
    right_ty: &Type,
    line: u32,
) -> String {
    let opts = cg.opts;
    let item = if matches!(left_ty, Type::List(_)) {
        element(left_ty)
    } else {
        element(right_ty)
    };
    let ty = cg.rust_type(item);
    match (left_ty, right_ty) {
        (Type::List(_), Type::List(_)) => {
            let body = comparison(op, "(*v_x)", "(*v_y)");
            if opts.standalone_rt {
                format!(
                    "aoclang_rt_alloc::seq::zip_with_policy({}, {}, {line}, |v_x: &{ty}, v_y: &{ty}| {body}, {})",
                    left.refer(),
                    right.refer(),
                    policy_expr(opts)
                )
            } else {
                format!(
                    "aoclang::seq::zip_with({}, {}, {line}, |v_x: &{ty}, v_y: &{ty}| {body})",
                    left.refer(),
                    right.refer()
                )
            }
        }
        (Type::List(_), _) => map_scalar(
            left,
            right,
            false,
            comparison(op, "(*__item)", "__scalar"),
            opts,
        ),
        (_, Type::List(_)) => map_scalar(
            right,
            left,
            true,
            comparison(op, "__scalar", "(*__item)"),
            opts,
        ),
        _ => unreachable!("хотя бы один операнд — список"),
    }
}

/// `xs[mask]`: элементы, для которых маска истинна.
pub(super) fn mask_index(
    list: &Code,
    mask: &Code,
    line: u32,
    opts: &crate::CompileOptions,
) -> String {
    if opts.standalone_rt {
        format!(
            "aoclang_rt_alloc::seq::mask_policy({}, {}, {line}, {})",
            list.refer(),
            mask.refer(),
            policy_expr(opts)
        )
    } else {
        format!(
            "aoclang::seq::mask({}, {}, {line})",
            list.refer(),
            mask.refer()
        )
    }
}
