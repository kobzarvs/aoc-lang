//! Генерация для данных: коллекции, индексы, срезы, циклы по образцу, списковые включения,
//! стрелочные функции, методы и встроенные функции над наборами.

use super::*;

/// A stored function inside a captured value needs an independent environment on clone.
fn can_hold_stateful_callback(ty: &Type) -> bool {
    match ty {
        Type::Func {
            tier: FuncTier::Local,
            ..
        }
        | Type::Struct { .. }
        | Type::Enum { .. }
        | Type::Generic(_)
        | Type::ForeignRust { .. } => true,
        Type::List(elem) | Type::Set(elem) | Type::Opt(elem) | Type::Array { elem, .. } => {
            can_hold_stateful_callback(elem)
        }
        Type::Dict(key, value) | Type::Result(key, value) => {
            can_hold_stateful_callback(key) || can_hold_stateful_callback(value)
        }
        Type::Tuple(fields) => fields.iter().any(can_hold_stateful_callback),
        _ => false,
    }
}

/// Часть элемента перебора, соответствующая одному имени образца.
#[derive(Clone, Debug)]
enum Part {
    /// Номер элемента.
    Index,
    /// Путь по полям кортежа от элемента; пустой путь — сам элемент.
    Field(Vec<usize>),
    /// Ключ или значение словаря.
    Key,
    Value,
    /// Элемент списка по номеру (разбор элемента-списка на N имён).
    At(usize),
    /// Путь по полям значения словаря: `for k, (s, n) in m`.
    ValuePath(Vec<usize>),
}

/// Ход перебора: имена образца, последовательность, источник словаря и счётчик.
struct Iteration<'a> {
    keys: &'a [String],
    current: &'a str,
    dict: Option<&'a str>,
    index: &'a str,
    line: u32,
}

enum CompTarget<'e> {
    List(&'e Expr),
    Set(&'e Expr),
    Dict(&'e Expr, &'e Expr),
    EmitWeighted(&'e Expr, &'e Expr, &'e str, Type),
    EmitUnit(&'e Expr, &'e str, Type),
}

/// Методы, меняющие контейнер на месте.
pub(super) const MUTATING: &[&str] = &[
    "append",
    "push",
    "clear",
    "extend",
    "pop",
    "insert",
    "remove",
    "sort",
    "sorted!",
    "reverse",
    "rotate!",
    "roll!",
    "rotate_to!",
    "roll_to!",
    "update",
    "add",
    "discard",
];

/// Значение словаря (с путём по полям кортежа) для имени образца: `dict_at` даёт ссылку,
/// поэтому для пустого пути она разыменовывается, а для доступа к полю Rust разыменовывает сам.
fn dict_value_part(
    dict: Option<&str>,
    key_ident: &str,
    line: u32,
    path: &[usize],
    ty: &Type,
    alloc_rt: &str,
    policy: Option<&str>,
) -> String {
    let source = dict.expect("значение словаря бывает только при переборе словаря");
    let dict_call = match policy {
        Some(pol) => {
            format!("{alloc_rt}::dict_at_policy(&{source}, &({key_ident}), {line}, {pol})")
        }
        None => format!("{alloc_rt}::dict_at(&{source}, &({key_ident}), {line})"),
    };
    let base = path
        .iter()
        .fold(dict_call, |text, field| format!("{text}.{field}"));
    if path.is_empty() {
        if is_copy(ty) {
            format!("(*{base})")
        } else {
            format!("(*{base}).clone()")
        }
    } else if is_copy(ty) {
        base
    } else {
        format!("{base}.clone()")
    }
}

/// Образец цикла: части элемента в порядке листьев (то же правило, что в выводе типов).
fn pattern_parts(pattern: &Pattern, element: &Type) -> Vec<Part> {
    match pattern {
        Pattern::Wild | Pattern::Name(_) => vec![Part::Field(Vec::new())],
        Pattern::Tuple { parts, paren } => {
            let items = match element {
                Type::Tuple(items) => Some(items),
                _ => None,
            };
            let plain = parts
                .iter()
                .all(|part| matches!(part, Pattern::Name(_) | Pattern::Wild));
            let destructure = items.as_ref().is_some_and(|items| {
                items.len() == parts.len() && (plain || *paren || parts.len() != 2)
            });
            if destructure {
                let items = items.expect("проверено выше");
                parts
                    .iter()
                    .zip(items)
                    .enumerate()
                    .flat_map(|(position, (part, ty))| {
                        pattern_parts(part, ty).into_iter().map(move |mut part| {
                            if let Part::Field(path) = &mut part {
                                path.insert(0, position);
                            }
                            part
                        })
                    })
                    .collect()
            } else if matches!(element, Type::List(_)) && !*paren && parts.len() != 2 && plain {
                // элемент-список разбирается на все имена, кроме двух (два — номер и элемент)
                (0..parts.len()).map(Part::At).collect()
            } else if !*paren && parts.len() == 2 {
                // два имени без скобок: номер и элемент
                let mut out = vec![Part::Index];
                out.extend(pattern_parts(&parts[1], element));
                out
            } else {
                Vec::new() // вывод типов уже сообщил об ошибке
            }
        }
    }
}

impl<'a> Gen<'a> {
    /// Функция-значение в роли аргумента: встроенное замыкание передаётся само, первоклассная `FuncN` — через обёртку.
    pub(super) fn callback(&self, code: &Code) -> String {
        if let Val::Owned(s) = &code.val
            && s.starts_with('|')
        {
            return s.clone();
        }
        let Type::Func { tier, params, .. } = &code.ty else {
            return code.value();
        };
        let sig: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(i, p)| format!("__a{i}: &{}", self.rust_type(p)))
            .collect();
        let pass: Vec<String> = (0..params.len()).map(|i| format!("__a{i}")).collect();
        let is_fn_ptr = matches!(
            tier,
            crate::types::FuncTier::FnPtr | crate::types::FuncTier::ExternC
        );
        match &code.val {
            Val::Place(s) => {
                if is_fn_ptr {
                    format!("|{}| ({s})({})", sig.join(", "), pass.join(", "))
                } else {
                    format!("|{}| ({s}).call({})", sig.join(", "), pass.join(", "))
                }
            }
            Val::Ref(s) if s.ends_with(".as_ref().unwrap()") => {
                if is_fn_ptr {
                    format!("|{}| (*({s}))({})", sig.join(", "), pass.join(", "))
                } else {
                    format!("|{}| (*({s})).call({})", sig.join(", "), pass.join(", "))
                }
            }
            Val::Ref(s) => {
                if is_fn_ptr {
                    format!(
                        "{{ let __cb = (*({s})); move |{}| (__cb)({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                } else {
                    format!(
                        "{{ let __cb = (*({s})).clone(); move |{}| (__cb).call({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                }
            }
            Val::Owned(s) => {
                if is_fn_ptr {
                    format!(
                        "{{ let __cb = {s}; move |{}| (__cb)({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                } else {
                    format!(
                        "{{ let __cb = {s}; move |{}| (__cb).call({}) }}",
                        sig.join(", "),
                        pass.join(", ")
                    )
                }
            }
        }
    }

    /// Аргумент `passable`: замыкание или `None`.
    fn passable_text(&self, key: &Option<Code>) -> String {
        match key {
            Some(code) => format!("Some({})", self.callback(code)),
            None => "None::<fn(&char, &char) -> bool>".to_string(),
        }
    }

    // ---------------------------------------------------------------- индекс, срез, in

    /// Неименованные выражения и индексы с возможной записью требуют обычного
    /// порядка вычисления с сохранением значения получателя.
    fn keep_index_receiver(&self, recv: &Expr, index: &Expr) -> bool {
        let ExprKind::Name(source) = &recv.kind else {
            return false;
        };
        let mut stable = true;
        crate::params::walk_expr(
            index,
            &self.analysis.lowered,
            &mut |node| match &node.kind {
                ExprKind::Method { recv, name, .. }
                    if MUTATING.contains(&name.as_str())
                        && crate::params::place_root(recv, &self.analysis.lowered)
                            == Some(source.as_str()) =>
                {
                    stable = false
                }
                ExprKind::Call { func, args } => {
                    let ExprKind::Name(name) = &func.kind else {
                        stable = false;
                        return;
                    };
                    if matches!(
                        name.as_str(),
                        "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
                    ) && args.iter().find(|arg| arg.name.is_none()).and_then(|arg| {
                        crate::params::place_root(&arg.value, &self.analysis.lowered)
                    }) == Some(source.as_str())
                    {
                        stable = false;
                    } else if let Some(key) = self.function_key(name) {
                        let modes = &self.analysis.param_modes[&key];
                        if self.ctx_mut.contains(&key)
                            && self.owner_of(&self.name_key(recv)) == Scope::Common
                            || args.iter().zip(modes).any(|(arg, mode)| {
                                *mode == ParamMode::Mutate
                                    && crate::params::place_root(&arg.value, &self.analysis.lowered)
                                        == Some(source.as_str())
                            })
                        {
                            stable = false;
                        }
                    } else if self.analysis.names.contains_key(&func.id) {
                        stable = false;
                    }
                }
                _ => {}
            },
        );
        stable
    }

    fn loop_char_cache(&mut self, recv: &Expr) -> Option<String> {
        let ExprKind::Name(source) = &recv.kind else {
            return None;
        };
        let key = self.name_key(recv);
        let owner = self.owner_of(&key);
        if self.analysis.mutated.contains(&(owner, key.clone())) || self.by_mut.contains(&key) {
            return None;
        }
        let scope = self.scope();
        // Строка из внешнего цикла постоянна только на протяжении его текущей итерации.
        let first = if key.contains('#') {
            self.loop_strings
                .iter()
                .rposition(|frame| frame.scope == scope && frame.iteration_names.contains(&key))?
                + 1
        } else {
            0
        };
        for (depth, frame) in self.loop_strings.iter_mut().enumerate().skip(first) {
            if frame.scope == scope
                && !frame.rebound.contains(source)
                && !frame.modified.contains(&key)
            {
                let cache = format!("__chars_{depth}_{}", rust_ident(&key));
                frame.caches.insert(cache.clone());
                return Some(cache);
            }
        }
        None
    }

    fn loop_rect_cache(&mut self, recv: &Expr) -> Option<String> {
        if !matches!(recv.kind, ExprKind::Name(_)) {
            return None;
        }
        let key = self.name_key(recv);
        let scope = self.scope();
        let mut target_depth: Option<usize> = None;
        for (depth, frame) in self.loop_strings.iter().enumerate().rev() {
            if frame.scope != scope {
                break;
            }
            if frame.iteration_names.contains(&key) || frame.modified.contains(&key) {
                break;
            }
            target_depth = Some(depth);
        }
        let depth = target_depth?;
        let frame = &mut self.loop_strings[depth];
        let cache = format!("__rect_{}_{}", frame.id, rust_ident(&key));
        frame.rect_caches.insert(cache.clone());
        Some(cache)
    }

    pub(super) fn index(&mut self, expr: &Expr, recv: &Expr, index: &Expr) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        // `astar(...)![0]` / `dijkstra_path(...)![0]` — отбрасываем путь и сразу вызываем cost-only поиск.
        if matches!(index.kind, ExprKind::Int { neg: false, mag: 0 })
            && let Some(cost_code) = self.try_weighted_search_unwrap_cost(recv)
        {
            return cost_code;
        }
        let recv_ty = self.ty(recv);
        let packed_attr = if let Type::Array { len, .. } = &recv_ty
            && let ExprKind::Attr {
                recv: struct_recv,
                name: field_name,
            } = &recv.kind
            && let Type::Struct { id, .. } = self.ty(struct_recv)
            && self.is_packed_non_union_struct(id)
        {
            Some((struct_recv, field_name.as_str(), *len))
        } else {
            None
        };
        let r = if let Some((struct_recv, _, _)) = packed_attr {
            self.expr(struct_recv)
        } else {
            self.expr(recv)
        };
        let mut i = self.expr(index);
        let (mut pre, [r, i]) =
            if packed_attr.is_none() && i.has_effect() && self.keep_index_receiver(recv, index) {
                let mut pre = r.pre.clone();
                pre.append(&mut i.pre);
                (pre, [r, i])
            } else {
                self.materialize_pair(r, i)
            };
        if r.ty == Type::Never || i.ty == Type::Never {
            return self.never_code_from(pre, &[r, i], ty);
        }
        let deferred_effect = r.deferred_effect || i.deferred_effect;
        let val = match recv_ty {
            Type::List(_) if matches!(&i.ty, Type::List(inner) if matches!(**inner, Type::Bool)) => {
                Val::Owned(dataset::mask_index(&r, &i, line, self.opts))
            }
            Type::List(_) => Val::Ref(self.call_rt_at(&r.refer(), &i.value(), line)),
            Type::Str if let Some(cache) = self.loop_char_cache(recv) => {
                let target = format!("{cache}.get_or_init(|| ({}).chars().collect())", r.place());
                Val::Owned(format!("(*{})", self.call_rt_at(&target, &i.value(), line)))
            }
            Type::Str => Val::Owned(self.call_rt_char_at(&r.refer(), &i.value(), line)),
            Type::Dict(ref k, _) => {
                let key_ref = if crate::codegen::is_optional(k)
                    && (i.ty == Type::Null || !crate::codegen::is_optional(&i.ty))
                {
                    format!("&({})", self.stored(k, &i))
                } else {
                    i.refer()
                };
                Val::Ref(self.call_rt_dict_at(&r.refer(), &key_ref, line))
            }
            Type::Tuple(items) => {
                let ExprKind::Int { neg: false, mag } = index.kind else {
                    unreachable!("элемент кортежа выбирается номером")
                };
                let Ok(idx) = usize::try_from(mag) else {
                    unreachable!("вывод типов проверил номер элемента кортежа")
                };
                if idx >= items.len() {
                    unreachable!("вывод типов проверил номер элемента кортежа")
                }
                Val::Ref(format!("&{}.{idx}", r.place()))
            }
            Type::Bytes | Type::Array { .. } | Type::Slice { .. } => {
                let oob = self.index_oob_fail(line);
                let conv = if i.ty == Type::Usize {
                    i.value()
                } else {
                    format!("usize::try_from({}).unwrap_or_else(|_| {oob})", i.value())
                };
                let cidx = self.fresh();
                pre.push(stmt_line(format!("let {cidx}: usize = {conv};")));
                if let Some((_, field_name, len)) = packed_attr {
                    let base_place = r.place();
                    let ident = super::rust_item_ident(field_name);
                    pre.push(stmt_line(format!("if {cidx} >= {len}usize {{ {oob} }}")));
                    Val::Owned(format!(
                        "{{ let __arr = ({base_place}).{ident}; __arr[{cidx}] }}"
                    ))
                } else {
                    pre.push(stmt_line(format!(
                        "if {cidx} >= ({}).len() {{ {oob} }}",
                        r.place()
                    )));
                    Val::Ref(format!("(&({})[{cidx}])", r.place()))
                }
            }
            Type::ForeignRust { .. } => {
                Val::Owned(format!("(({})[{}]).clone()", r.place(), i.refer()))
            }
            Type::Grid => {
                // g[x, y]: индекс — пара
                let x = self.fresh();
                let y = self.fresh();
                pre.push(stmt_line(format!("let {x} = {}.0;", i.place())));
                pre.push(stmt_line(format!("let {y} = {}.1;", i.place())));
                Val::Owned(format!("{}.get({x}, {y}, {line})", r.place()))
            }
            _ => unreachable!("индекс у списка, строки, словаря, кортежа или сетки"),
        };
        Code {
            pre,
            val,
            ty,
            deferred_effect,
        }
    }

    /// `m[k, default=expr]`: ленивое чтение по ключу со значением по умолчанию.
    /// Заимствование словаря завершается до вычисления `default`, чтобы `default` мог читать или менять словарь.
    pub(super) fn index_default(
        &mut self,
        expr: &Expr,
        recv: &Expr,
        index: &Expr,
        default: &Expr,
    ) -> Code {
        let ty = self.ty(expr);
        let r = self.expr(recv);
        let i = self.expr(index);
        let (mut pre, [r, i]) = self.materialize_pair(r, i);
        if r.ty == Type::Never || i.ty == Type::Never {
            return self.never_code_from(pre, &[r, i], ty);
        }
        let opt_temp = self.fresh();
        pre.push(stmt_line(format!(
            "let {opt_temp} = ({}).get({}).cloned();",
            r.refer(),
            i.refer()
        )));
        let def_code = self.expr_as(default, Some(&ty));
        let def_body = self.braced_as(&def_code, &ty, self.indent);
        let text = format!("match {opt_temp} {{ Some(__v) => __v, None => {def_body} }}");
        self.result(text, ty, pre)
    }

    /// Элемент в роли изменяемого места: `ys[1].append(4)`.
    pub(super) fn index_mut(&mut self, expr: &Expr, recv: &Expr, index: &Expr) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        let r = self.expr_mut(recv);
        let mut i = self.expr(index);
        let mut pre = r.pre.clone();
        pre.extend(i.pre.iter().cloned());
        if r.ty == Type::Never || i.ty == Type::Never {
            return self.never_code_from(pre, &[r, i], ty);
        }
        // Замораживаем индекс до последующих аргументов изменяемого вызова (`groups[i].append(bump())`).
        if !is_frozen(&i) {
            let temp = self.fresh();
            pre.push(stmt_line(format!("let mut {temp} = {};", i.value())));
            i = Code::owned(temp, i.ty);
        }
        let val = match r.ty {
            Type::List(_) => Val::Place(format!(
                "*{}",
                self.call_rt_at_mut(&format!("&mut {}", r.place()), &i.value(), line)
            )),
            Type::Dict(ref k, _) => {
                let key_ref = if crate::codegen::is_optional(k)
                    && (i.ty == Type::Null || !crate::codegen::is_optional(&i.ty))
                {
                    format!("&({})", self.stored(k, &i))
                } else {
                    i.refer()
                };
                Val::Place(format!(
                    "*{}",
                    self.call_rt_dict_at_mut(&format!("&mut {}", r.place()), &key_ref, line)
                ))
            }
            Type::Bytes | Type::Array { .. } | Type::Slice { mutable: true, .. } => {
                let oob = self.index_oob_fail(line);
                let conv = if i.ty == Type::Usize {
                    i.value()
                } else {
                    format!("usize::try_from({}).unwrap_or_else(|_| {oob})", i.value())
                };
                let cidx = self.fresh();
                pre.push(stmt_line(format!("let {cidx}: usize = {conv};")));
                pre.push(stmt_line(format!(
                    "if {cidx} >= ({}).len() {{ {oob} }}",
                    r.place()
                )));
                Val::Place(format!("({})[{cidx}]", r.place()))
            }
            _ => unreachable!("изменяемый элемент — в списке или словаре"),
        };
        Code {
            pre,
            val,
            ty,
            deferred_effect: false,
        }
    }

    pub(super) fn slice_of(
        &mut self,
        expr: &Expr,
        recv: &Expr,
        start: Option<&Expr>,
        stop: Option<&Expr>,
        step: Option<&Expr>,
    ) -> Code {
        let ty = self.ty(expr);
        let line = expr.line;
        let mut raw = vec![self.expr(recv)];
        if let Some(s) = start {
            raw.push(self.expr(s));
        }
        if let Some(e) = stop {
            raw.push(self.expr(e));
        }
        if let Some(st) = step {
            raw.push(self.expr(st));
        }
        let (pre, codes) = self.materialize(raw);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let mut iter = codes.into_iter();
        let r = iter.next().expect("получатель среза");
        let a = match start {
            Some(_) => format!("Some({})", iter.next().expect("начало среза").value()),
            None => "None".to_string(),
        };
        let b = match stop {
            Some(_) => format!("Some({})", iter.next().expect("конец среза").value()),
            None => "None".to_string(),
        };
        let alloc_rt = self.alloc_rt_mod();
        let val_str = match step {
            None => {
                let helper = match self.ty(recv) {
                    Type::List(_) => "slice_list",
                    Type::Str => "slice_str",
                    _ => unreachable!("срез у списка или строки"),
                };
                format!("{alloc_rt}::{helper}({}, {a}, {b})", r.refer())
            }
            Some(_) => {
                let st = iter.next().expect("шаг среза").value();
                let helper = match self.ty(recv) {
                    Type::List(_) => "slice_list_step",
                    Type::Str => "slice_str_step",
                    _ => unreachable!("срез у списка или строки"),
                };
                if self.is_standalone_core() {
                    format!(
                        "{alloc_rt}::{helper}_policy({}, {a}, {b}, {st}, {line}, {})",
                        r.refer(),
                        self.runtime_policy_expr()
                    )
                } else {
                    format!(
                        "{alloc_rt}::{helper}({}, {a}, {b}, {st}, {line})",
                        r.refer()
                    )
                }
            }
        };
        Code {
            pre,
            val: Val::Owned(val_str),
            ty,
            deferred_effect,
        }
    }

    pub(super) fn contains(
        &mut self,
        expr: &Expr,
        item: &Expr,
        container: &Expr,
        negated: bool,
    ) -> Code {
        if let ExprKind::Range {
            start,
            stop,
            inclusive,
        } = &container.kind
        {
            let it = self.expr(item);
            let s = self.expr(start);
            let e = self.expr(stop);
            let (pre, codes) = self.materialize(vec![it, s, e]);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, self.ty(expr));
            }
            let deferred_effect = codes.iter().any(|c| c.deferred_effect);
            let call = if codes[1].ty == Type::Char {
                let dots = if *inclusive { "..=" } else { ".." };
                format!(
                    "({}{dots}{}).contains(&{})",
                    codes[1].value(),
                    codes[2].value(),
                    codes[0].value()
                )
            } else {
                format!(
                    "{}::in_range({}, {}, {}, {inclusive})",
                    self.rt_mod(),
                    codes[0].value(),
                    codes[1].value(),
                    codes[2].value()
                )
            };
            return Code {
                pre,
                val: Val::Owned(if negated { format!("(!{call})") } else { call }),
                ty: Type::Bool,
                deferred_effect,
            };
        }
        let it = self.expr(item);
        let c = self.expr(container);
        let (pre, [it, c]) = self.materialize_pair(it, c);
        if it.ty == Type::Never || c.ty == Type::Never {
            return self.never_code_from(pre, &[it, c], self.ty(expr));
        }
        let deferred_effect = it.deferred_effect || c.deferred_effect;
        let text = self.membership_text(&it, &c);
        Code {
            pre,
            val: Val::Owned(if negated { format!("(!{text})") } else { text }),
            ty: Type::Bool,
            deferred_effect,
        }
    }

    pub(super) fn membership_text(&self, it: &Code, c: &Code) -> String {
        let it_ref = match &c.ty {
            Type::List(et) | Type::Set(et) | Type::Dict(et, _)
                if is_optional(et) && (it.ty == Type::Null || !is_optional(&it.ty)) =>
            {
                format!("&({})", self.stored(et, it))
            }
            _ => it.refer(),
        };
        let alloc_rt = self.alloc_rt_mod();
        match &c.ty {
            Type::List(_) => format!("{alloc_rt}::in_list({}, {it_ref})", c.refer()),
            Type::Set(_) => format!("{alloc_rt}::in_set({}, {it_ref})", c.refer()),
            Type::Dict(..) => format!("{alloc_rt}::in_dict({}, {it_ref})", c.refer()),
            Type::Str => {
                let part = if it.ty == Type::Char {
                    format!("{}.to_string()", it.value())
                } else {
                    it.value()
                };
                format!("{alloc_rt}::in_str({}, &({part}))", c.refer())
            }
            Type::Grid => format!(
                "{{ let __p = {}; {}.has(__p.0, __p.1) }}",
                it.value(),
                c.place()
            ),
            Type::RectIndex => format!("{}.contains({})", c.place(), it.value()),
            Type::Bits => format!("{}.contains({})", c.place(), it.value()),
            Type::AABox(_) | Type::Segment(_) | Type::Ray(_) | Type::Line(_) | Type::Ball(_) => {
                geom::geom_membership_text(it, c)
            }
            _ => unreachable!(
                "in для списка, словаря, множества, строки, сетки или примитива геометрии"
            ),
        }
    }

    // ---------------------------------------------------------------- литералы

    /// Значения элементов слева направо, с приведением к ожидаемому типу элемента `hint`.
    fn values_as(&mut self, items: &[Expr], hint: Option<&Type>) -> (Vec<Line>, Vec<String>, bool) {
        let raw: Vec<Code> = items.iter().map(|item| self.expr_as(item, hint)).collect();
        let (pre, codes) = self.materialize(raw);
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let parts = match hint {
            Some(target) => codes.iter().map(|c| self.stored(target, c)).collect(),
            None => codes.iter().map(Code::value).collect(),
        };
        (pre, parts, deferred_effect)
    }

    pub(super) fn list_literal(&mut self, expr: &Expr, items: &[Expr]) -> Code {
        let ty = self.ty(expr);
        let elem = match &ty {
            Type::List(item) => Some(item.as_ref()),
            _ => None,
        };
        if items.is_empty() {
            let elem_ty = elem.map_or_else(|| "()".to_string(), |t| self.rust_type(t));
            return Code::owned(format!("Vec::<{elem_ty}>::new()"), ty);
        }
        let (pre, parts, deferred_effect) = self.values_as(items, elem);
        Code {
            pre,
            val: Val::Owned(format!("vec![{}]", parts.join(", "))),
            ty,
            deferred_effect,
        }
    }

    pub(super) fn set_literal(&mut self, expr: &Expr, items: &[Expr]) -> Code {
        let ty = self.ty(expr);
        let elem = match &ty {
            Type::Set(item) => Some(item.as_ref()),
            _ => None,
        };
        if items.is_empty() {
            let elem_ty = elem.map_or_else(|| "()".to_string(), |t| self.rust_type(t));
            let col_mod = self.collections_mod();
            return Code::owned(format!("{col_mod}::BTreeSet::<{elem_ty}>::new()"), ty);
        }
        let (pre, parts, deferred_effect) = self.values_as(items, elem);
        Code {
            pre,
            val: Val::Owned(format!(
                "{}::set_from(vec![{}])",
                self.alloc_rt_mod(),
                parts.join(", ")
            )),
            ty,
            deferred_effect,
        }
    }

    pub(super) fn dict_literal(&mut self, expr: &Expr, pairs: &[(Expr, Expr)]) -> Code {
        let ty = self.ty(expr);
        let (key_ty, val_ty) = match &ty {
            Type::Dict(k, v) => (Some(k.as_ref()), Some(v.as_ref())),
            _ => (None, None),
        };
        if pairs.is_empty() {
            let kt = key_ty.map_or_else(|| "()".to_string(), |t| self.rust_type(t));
            let vt = val_ty.map_or_else(|| "()".to_string(), |t| self.rust_type(t));
            let col_mod = self.collections_mod();
            return Code::owned(format!("{col_mod}::BTreeMap::<{kt}, {vt}>::new()"), ty);
        }
        let mut raw = Vec::with_capacity(pairs.len() * 2);
        for (k, v) in pairs {
            raw.push(self.expr_as(k, key_ty));
            raw.push(self.expr_as(v, val_ty));
        }
        let (pre, codes) = self.materialize(raw);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let mut parts = Vec::with_capacity(pairs.len());
        let mut iter = codes.into_iter();
        while let (Some(key), Some(value)) = (iter.next(), iter.next()) {
            let k = match key_ty {
                Some(kt) => self.stored(kt, &key),
                None => key.value(),
            };
            let v = match val_ty {
                Some(vt) => self.stored(vt, &value),
                None => value.value(),
            };
            parts.push(format!("({k}, {v})"));
        }
        Code {
            pre,
            val: Val::Owned(format!(
                "{}::dict_from(vec![{}])",
                self.alloc_rt_mod(),
                parts.join(", ")
            )),
            ty,
            deferred_effect,
        }
    }

    pub(super) fn tuple_literal(&mut self, expr: &Expr, items: &[Expr]) -> Code {
        let ty = self.ty(expr);
        let elem_tys: Option<&[Type]> = match &ty {
            Type::Tuple(ts) if ts.len() == items.len() => Some(ts.as_slice()),
            _ => None,
        };
        let raw: Vec<Code> = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let hint = elem_tys.and_then(|ts| ts.get(i));
                self.expr_as(item, hint)
            })
            .collect();
        let (pre, codes) = self.materialize(raw);
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let parts: Vec<String> = codes
            .iter()
            .enumerate()
            .map(|(i, c)| match elem_tys.and_then(|ts| ts.get(i)) {
                Some(target) => self.stored(target, c),
                None => c.value(),
            })
            .collect();
        Code {
            pre,
            val: Val::Owned(format!("({},)", parts.join(", "))),
            ty,
            deferred_effect,
        }
    }

    // ---------------------------------------------------------------- перебор

    /// Подготовка перебора: возвращает выражение-последовательность (`Vec`), по которой идёт счётчик,
    /// и для словаря — его место (значения выбираются по ключу).
    fn iteration_setup(
        &mut self,
        iter: &Expr,
        saved_source: Option<String>,
        code: &Code,
        pre: &mut Vec<Line>,
    ) -> (String, Option<String>) {
        // Именованный контейнер сохраняет обычный обход на месте. Результат выражения
        // нужен многократно (длина, элемент, значение словаря), но вычисляется один раз.
        let source = if let Some(source) = saved_source {
            source
        } else if matches!(code.ty, Type::List(_) | Type::Dict(..))
            && (!matches!(iter.kind, ExprKind::Name(_)) || matches!(code.val, Val::Owned(_)))
        {
            let temp = self.fresh();
            pre.push(stmt_line(format!("let {temp} = {};", code.value())));
            temp
        } else {
            code.place()
        };
        match &code.ty {
            Type::List(_) => (source, None),
            Type::Str => {
                let chars = self.fresh();
                pre.push(stmt_line(format!(
                    "let {chars}: Vec<char> = {source}.chars().collect();"
                )));
                (chars, None)
            }
            Type::Dict(key, _) => {
                let keys = self.fresh();
                pre.push(stmt_line(format!(
                    "let {keys}: Vec<{}> = {source}.keys().cloned().collect();",
                    self.rust_type(key)
                )));
                (keys, Some(source))
            }
            Type::Set(item) => {
                let items = self.fresh();
                pre.push(stmt_line(format!(
                    "let {items}: Vec<{}> = {source}.iter().cloned().collect();",
                    self.rust_type(item)
                )));
                (items, None)
            }
            Type::Grid => {
                let positions = self.fresh();
                pre.push(stmt_line(format!(
                    "let {positions}: Vec<(i64, i64)> = {source}.positions();"
                )));
                (positions, None)
            }
            Type::AABox(2) => {
                let positions = self.fresh();
                pre.push(stmt_line(format!(
                    "let {positions}: Vec<(i64, i64)> = {source}.positions({});",
                    iter.line
                )));
                (positions, None)
            }
            Type::Bits => {
                let indices = self.fresh();
                pre.push(stmt_line(format!(
                    "let {indices}: Vec<i64> = {source}.bits_at({});",
                    iter.line
                )));
                (indices, None)
            }
            _ => {
                unreachable!(
                    "перебор списка, строки, словаря, множества, сетки, прямоугольника или битборда (Bits)"
                )
            }
        }
    }

    /// Строки присваивания именам образца на уровне `level`.
    fn bind(
        &mut self,
        pattern: &Pattern,
        element: &Type,
        loop_: &Iteration,
        level: usize,
    ) -> Vec<Line> {
        let Iteration {
            keys,
            current,
            dict,
            index,
            line,
        } = loop_;
        let mut parts = pattern_parts(pattern, element);
        if dict.is_some() {
            // одно имя по словарю — ключ; пара — ключ и значение
            parts = parts
                .iter()
                .map(|part| match part {
                    Part::Field(path) if path.is_empty() || *path == vec![0] => Part::Key,
                    Part::Field(path) if path.first() == Some(&0) => {
                        Part::Field(path[1..].to_vec())
                    }
                    Part::Field(path) if *path == vec![1] => Part::Value,
                    Part::Field(path) if path.first() == Some(&1) => {
                        Part::ValuePath(path[1..].to_vec())
                    }
                    other => other.clone(),
                })
                .collect();
        }
        // ключ для выбора значения словаря: имя, связанное с ключом, или элемент списка ключей
        let key_ident = keys
            .iter()
            .zip(&parts)
            .find(|(key, part)| key.as_str() != "_" && matches!(part, Part::Key))
            .map(|(key, _)| rust_ident(key))
            .unwrap_or_else(|| format!("{current}[{index}]"));
        let mut out = Vec::new();
        if matches!(parts.first(), Some(Part::At(_))) {
            out.push(deep(
                level,
                self.call_rt_check_unpack_len(
                    &format!("{current}[{index}].len()"),
                    parts.len(),
                    *line,
                ),
            ));
        }
        for ((key, part), ty) in keys
            .iter()
            .zip(parts)
            .zip(self.leaf_types(pattern, element))
        {
            if key == "_" {
                continue;
            }
            let value = self.part_value(&part, current, *dict, &key_ident, index, *line, &ty);
            // переменной цикла присваивают null или «может отсутствовать»: элемент заворачивается в Some
            let value = self.wrap_optional(key, &ty, value);
            out.push(deep(level, format!("{} = {value};", rust_ident(key))));
        }
        out
    }

    /// Значение для записи в переменную «может отсутствовать» заворачивается в `Some`.
    pub(super) fn wrap_optional(&self, key: &str, value_ty: &Type, text: String) -> String {
        let owner = self.owner_of(key);
        let var_ty = self.var_type(&owner, key);
        if is_optional(var_ty) && !is_optional(value_ty) {
            format!("Some({text})")
        } else {
            text
        }
    }

    /// Типы листьев образца в порядке следования.
    fn leaf_types(&self, pattern: &Pattern, element: &Type) -> Vec<Type> {
        match pattern {
            Pattern::Wild | Pattern::Name(_) => vec![element.clone()],
            Pattern::Tuple { parts, paren } => {
                let items = match element {
                    Type::Tuple(items) => Some(items),
                    _ => None,
                };
                let plain = parts
                    .iter()
                    .all(|part| matches!(part, Pattern::Name(_) | Pattern::Wild));
                let destructure = items.as_ref().is_some_and(|items| {
                    items.len() == parts.len() && (plain || *paren || parts.len() != 2)
                });
                if destructure {
                    let items = items.expect("проверено выше");
                    parts
                        .iter()
                        .zip(items)
                        .flat_map(|(part, ty)| self.leaf_types(part, ty))
                        .collect()
                } else if let Some(Type::List(item)) =
                    (matches!(element, Type::List(_)) && !*paren && parts.len() != 2 && plain)
                        .then_some(element)
                {
                    parts.iter().map(|_| (**item).clone()).collect()
                } else if !*paren && parts.len() == 2 {
                    let mut out = vec![Type::Int];
                    out.extend(self.leaf_types(&parts[1], element));
                    out
                } else {
                    Vec::new()
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn part_value(
        &self,
        part: &Part,
        current: &str,
        dict: Option<&str>,
        key_ident: &str,
        index: &str,
        line: u32,
        ty: &Type,
    ) -> String {
        let alloc_rt = self.alloc_rt_mod();
        let pol = self
            .is_standalone_core()
            .then(|| self.runtime_policy_expr());
        let base = match part {
            Part::Index => return format!("{index} as i64"),
            Part::Field(path) => path
                .iter()
                .fold(format!("{current}[{index}]"), |text, field| {
                    format!("{text}.{field}")
                }),
            Part::Key => return format!("{current}[{index}].clone()"),
            // значение словаря и его поля: `dict_at` даёт ссылку — копируемые типы разыменовываются
            Part::ValuePath(path) => {
                return dict_value_part(dict, key_ident, line, path, ty, alloc_rt, pol);
            }
            Part::Value => return dict_value_part(dict, key_ident, line, &[], ty, alloc_rt, pol),
            Part::At(position) => {
                let item = self.call_rt_at(
                    &format!("&{current}[{index}]"),
                    &format!("{position}i64"),
                    line,
                );
                return if is_copy(ty) {
                    format!("(*{item})")
                } else {
                    format!("{item}.clone()")
                };
            }
        };
        if is_copy(ty) {
            base
        } else {
            format!("{base}.clone()")
        }
    }

    /// `for` по образцу: счётчик растёт до входа в тело, поэтому `continue` не пропускает шаг.
    pub(super) fn for_statement(
        &mut self,
        stmt: &Stmt,
        pattern: &Pattern,
        iter: &Expr,
        body: &[Stmt],
    ) {
        let targets = self.analysis.loop_vars[&stmt.id].clone();
        if let Some(header) = self.range_loop(iter, &targets) {
            for Line(level, text) in header {
                self.line_at(self.indent + level, &text);
            }
            self.indent += 1;
            self.stmts(body);
            self.indent -= 1;
            self.line("}");
        } else {
            self.for_over(stmt, pattern, iter, body);
        }
    }

    /// Обе записи диапазона используют итератор Rust. Только образец с двумя
    /// именами добавляет нумерацию, которая всегда начинается с нуля.
    fn range_loop(&mut self, iter: &Expr, targets: &[String]) -> Option<Vec<Line>> {
        let line = iter.line;
        let (start, stop, step, inclusive) = match &iter.kind {
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => (self.expr(start), self.expr(stop), None, *inclusive),
            ExprKind::Call { func, args }
                if matches!(&func.kind, ExprKind::Name(n) if n == "range")
                    && !self.analysis.names.contains_key(&func.id)
                    && self.function_key("range").is_none() =>
            {
                let (start, stop, step) = match args.as_slice() {
                    [stop] => (Code::owned("0i64", Type::Int), self.expr(&stop.value), None),
                    [start, stop] => (self.expr(&start.value), self.expr(&stop.value), None),
                    [start, stop, step] => (
                        self.expr(&start.value),
                        self.expr(&stop.value),
                        Some(self.expr(&step.value)),
                    ),
                    _ => unreachable!("range принимает от одного до трёх аргументов"),
                };
                (start, stop, step, false)
            }
            _ => return None,
        };
        if start.ty == Type::Never
            || stop.ty == Type::Never
            || step.as_ref().is_some_and(|s| s.ty == Type::Never)
        {
            let mut raw = vec![start, stop];
            if let Some(s) = step {
                raw.push(s);
            }
            let (mut pre, codes) = self.materialize(raw);
            for c in &codes {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    pre.push(stmt_line(format!("let _ = {};", c.value())));
                }
            }
            pre.push(stmt_line("for _ in 0..0usize {"));
            return Some(pre);
        }
        let element_ty = start.ty.clone();
        let char_step = element_ty == Type::Char && step.is_some();
        let range = if let Some(step) = step {
            let (mut pre, materialized) = self.materialize(vec![start, stop, step]);
            let mut it = materialized.into_iter();
            let s_val = it.next().expect("начало range").value();
            let e_val = it.next().expect("конец range").value();
            let st_val = it.next().expect("шаг range").value();
            let first = self.fresh();
            let last = self.fresh();
            let stride = self.fresh();
            pre.push(stmt_line(format!("let {first} = {s_val};")));
            pre.push(stmt_line(format!("let {last} = {e_val};")));
            // Rank Unicode scalars densely, skipping the surrogate interval.
            if char_step {
                for v in [&first, &last] {
                    pre.push(stmt_line(format!(
                        "let {v} = {v} as i64 - if {v} as u32 >= 0xe000 {{ 0x800 }} else {{ 0 }};"
                    )));
                }
            }
            pre.push(stmt_line(format!("let {stride} = {st_val};")));
            (
                pre,
                if self.is_standalone_core() {
                    format!(
                        "aoclang_rt_core::step_range_policy({first}, {last}, {stride}, {line}, {})",
                        self.runtime_policy_expr()
                    )
                } else {
                    format!("aoclang::rt::step_range({first}, {last}, {stride}, {line})")
                },
            )
        } else {
            let (mut pre, [start, stop]) = self.materialize_pair(start, stop);
            let first = self.fresh();
            let last = self.fresh();
            pre.push(stmt_line(format!("let {first} = {};", start.value())));
            pre.push(stmt_line(format!("let {last} = {};", stop.value())));
            let dots = if inclusive { "..=" } else { ".." };
            (pre, format!("({first}{dots}{last})"))
        };
        let (mut pre, range) = range;
        let range = if char_step {
            format!(
                "{range}.map(|u| core::char::from_u32(u as u32 + if u >= 0xd800 {{ 0x800 }} else {{ 0 }}).unwrap())"
            )
        } else {
            range
        };
        let (element, index) = targets.split_last().expect("диапазон имеет образец");
        let value = if element == "_" {
            "_".to_owned()
        } else {
            self.fresh()
        };
        if let [key] = index {
            let idx = self.fresh();
            pre.push(stmt_line(format!(
                "for ({idx}, {value}) in {range}.enumerate() {{"
            )));
            if key != "_" {
                let number = self.wrap_optional(key, &Type::Int, format!("({idx} as i64)"));
                pre.push(deep(1, format!("{} = {number};", rust_ident(key))));
            }
        } else {
            pre.push(stmt_line(format!("for {value} in {range} {{")));
        }
        if element != "_" {
            let bound = self.wrap_optional(element, &element_ty, value);
            pre.push(deep(1, format!("{} = {bound};", rust_ident(element))));
        }
        Some(pre)
    }

    fn for_over(&mut self, stmt: &Stmt, pattern: &Pattern, iter: &Expr, body: &[Stmt]) {
        let element = self.analysis.loop_elements[&stmt.id].clone();
        let keys = self.analysis.loop_vars[&stmt.id].clone();
        let it = self.expr(iter);
        self.emit(&it);
        if it.ty == Type::Never {
            if !matches!(&it.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", it.value()));
            }
            self.line("for _ in 0..0usize {");
            self.indent += 1;
            self.stmts(body);
            self.indent -= 1;
            self.line("}");
            return;
        }
        let mut pre = Vec::new();
        let outer_sources = self.loop_sources.len();
        let mut saved_source = None;
        if let ExprKind::Name(name) = &iter.kind
            && matches!(it.ty, Type::List(_) | Type::Dict(..))
            && self
                .loop_strings
                .last()
                .is_some_and(|frame| frame.rebound.contains(name))
        {
            let saved = self.fresh();
            pre.push(stmt_line(format!(
                "let mut {saved}: Option<{}> = None;",
                self.rust_type(&it.ty)
            )));
            self.loop_sources
                .push((self.name_key(iter), it.place(), saved.clone()));
            saved_source = Some(format!(
                "(*{saved}.as_ref().unwrap_or_else(|| {}))",
                it.refer()
            ));
        } else if let ExprKind::Name(name) = &iter.kind
            && matches!(it.ty, Type::List(_) | Type::Dict(..))
            && self.owner_of(&self.name_key(iter)) == Scope::Common
            && self.analysis.common_rebound_by_fns.contains(name)
            && self
                .loop_strings
                .last()
                .is_some_and(|frame| frame.modified.contains(name))
        {
            let saved = self.fresh();
            pre.push(stmt_line(format!(
                "let {saved} = ({}).clone();",
                it.refer()
            )));
            saved_source = Some(saved);
        }
        let (current, dict) = self.iteration_setup(iter, saved_source, &it, &mut pre);
        self.emit(&Code {
            pre,
            val: Val::Owned(String::new()),
            ty: Type::Unit,
            deferred_effect: false,
        });
        let index = self.fresh();
        self.line(&format!("let mut {index}: usize = 0;"));
        self.line(&format!("while {index} < {current}.len() {{"));
        self.indent += 1;
        let iteration = Iteration {
            keys: &keys,
            current: &current,
            dict: dict.as_deref(),
            index: &index,
            line: stmt.line,
        };
        for Line(rel, statement) in self.bind(pattern, &element, &iteration, 0) {
            self.line_at(self.indent + rel, &statement);
        }
        self.line(&format!("{index} += 1;"));
        self.stmts(body);
        self.loop_sources.truncate(outer_sources);
        self.indent -= 1;
        self.line("}");
    }

    /// Списковое включение: вложенные циклы с накоплением, развёрнутые в подготовку выражения.
    pub(super) fn comprehension(
        &mut self,
        expr: &Expr,
        item: &Expr,
        clauses: &[CompClause],
    ) -> Code {
        self.comp_common(expr, CompTarget::List(item), clauses)
    }

    /// Включение множества.
    pub(super) fn set_comp(&mut self, expr: &Expr, item: &Expr, clauses: &[CompClause]) -> Code {
        self.comp_common(expr, CompTarget::Set(item), clauses)
    }

    /// Словарное включение.
    pub(super) fn dict_comp(
        &mut self,
        expr: &Expr,
        key: &Expr,
        value: &Expr,
        clauses: &[CompClause],
    ) -> Code {
        self.comp_common(expr, CompTarget::Dict(key, value), clauses)
    }

    fn comp_common(&mut self, expr: &Expr, target: CompTarget<'_>, clauses: &[CompClause]) -> Code {
        let ty = self.ty(expr);
        let meta = self.analysis.comp_clauses[&expr.id].clone();
        let mut extra_exprs: Vec<&Expr> = Vec::new();
        match target {
            CompTarget::List(e) | CompTarget::Set(e) | CompTarget::EmitUnit(e, ..) => {
                extra_exprs.push(e);
            }
            CompTarget::Dict(k, v) | CompTarget::EmitWeighted(k, v, ..) => {
                extra_exprs.push(k);
                extra_exprs.push(v);
            }
        }
        for clause in clauses {
            extra_exprs.push(&clause.iter);
            if let Some(c) = &clause.cond {
                extra_exprs.push(c);
            }
        }
        let id = self.next_loop_id();
        let scope = self.scope();
        let modified = crate::params::loop_modified_vars(self.analysis, &scope, &[], &extra_exprs);
        self.loop_strings.push(LoopStrings {
            id,
            scope,
            rebound: HashSet::new(),
            modified,
            iteration_names: meta
                .iter()
                .flat_map(|(names, _)| names.iter().cloned())
                .collect(),
            caches: BTreeSet::new(),
            rect_caches: BTreeSet::new(),
        });
        let mut pre = Vec::new();
        let acc = self.fresh();
        match target {
            CompTarget::List(_) | CompTarget::Set(_) | CompTarget::Dict(..) => {
                let col_mod = self.collections_mod();
                let init = match target {
                    CompTarget::List(_) => "Vec::new()".to_string(),
                    CompTarget::Set(_) => format!("{col_mod}::BTreeSet::new()"),
                    CompTarget::Dict(..) => format!("{col_mod}::BTreeMap::new()"),
                    _ => unreachable!(),
                };
                pre.push(stmt_line(format!(
                    "let mut {acc}: {} = {init};",
                    self.rust_type(&ty)
                )));
            }
            CompTarget::EmitWeighted(..) | CompTarget::EmitUnit(..) => {}
        }

        let mut level = 0usize;
        let mut open_braces: Vec<usize> = Vec::new();

        for (clause, (keys, element)) in clauses.iter().zip(meta) {
            if let Some(header) = self.range_loop(&clause.iter, &keys) {
                pre.extend(shift(header, level));
                open_braces.push(level);
                level += 1;
            } else {
                let it = self.expr(&clause.iter);
                pre.extend(shift(it.pre.clone(), level));
                if it.ty == Type::Never {
                    if !matches!(&it.val, Val::Owned(s) if is_temp_ident(s)) {
                        pre.push(deep(level, format!("let _ = {};", it.value())));
                    }
                    pre.push(deep(level, "for _ in 0..0usize {"));
                    open_braces.push(level);
                    level += 1;
                } else {
                    let mut setup_pre = Vec::new();
                    let (current, dict) =
                        self.iteration_setup(&clause.iter, None, &it, &mut setup_pre);
                    pre.extend(shift(setup_pre, level));
                    let counter = self.fresh();
                    pre.push(deep(level, format!("let mut {counter}: usize = 0;")));
                    pre.push(deep(level, format!("while {counter} < {current}.len() {{")));
                    open_braces.push(level);
                    level += 1;
                    let iteration = Iteration {
                        keys: &keys,
                        current: &current,
                        dict: dict.as_deref(),
                        index: &counter,
                        line: expr.line,
                    };
                    let mut bindings = self.bind(&clause.pattern, &element, &iteration, level);
                    pre.append(&mut bindings);
                    pre.push(deep(level, format!("{counter} += 1;")));
                }
            }
            if let Some(cond) = &clause.cond {
                let condition = self.truth(cond);
                pre.extend(shift(condition.pre.clone(), level));
                pre.push(deep(level, format!("if {} {{", condition.place())));
                open_braces.push(level);
                level += 1;
            }
        }

        match target {
            CompTarget::List(item) => {
                let elem = match &ty {
                    Type::List(t) => Some(t.as_ref()),
                    _ => None,
                };
                let item_code = self.expr_as(item, elem);
                pre.extend(shift(item_code.pre.clone(), level));
                let val = match elem {
                    Some(et) => self.stored(et, &item_code),
                    None => item_code.value(),
                };
                pre.push(deep(level, format!("{acc}.push({val});")));
            }
            CompTarget::Set(item) => {
                let elem = match &ty {
                    Type::Set(t) => Some(t.as_ref()),
                    _ => None,
                };
                let item_code = self.expr_as(item, elem);
                pre.extend(shift(item_code.pre.clone(), level));
                let val = match elem {
                    Some(et) => self.stored(et, &item_code),
                    None => item_code.value(),
                };
                pre.push(deep(level, format!("{acc}.insert({val});")));
            }
            CompTarget::Dict(key, value) => {
                let (kt, vt) = match &ty {
                    Type::Dict(k, v) => (Some(k.as_ref()), Some(v.as_ref())),
                    _ => (None, None),
                };
                let kc = self.expr_as(key, kt);
                let vc = self.expr_as(value, vt);
                let (kv_pre, [kc, vc]) = self.materialize_pair(kc, vc);
                pre.extend(shift(kv_pre, level));
                let kv = match kt {
                    Some(t) => self.stored(t, &kc),
                    None => kc.value(),
                };
                let vv = match vt {
                    Some(t) => self.stored(t, &vc),
                    None => vc.value(),
                };
                pre.push(deep(level, format!("{acc}.insert({kv}, {vv});")));
            }
            CompTarget::EmitWeighted(w_expr, cost_expr, emit_fn, ref state_ty) => {
                let wc = self.expr_as(w_expr, Some(state_ty));
                let cc = self.expr_as(cost_expr, Some(&Type::Int));
                let (wc_pre, [wc, cc]) = self.materialize_pair(wc, cc);
                pre.extend(shift(wc_pre, level));
                if wc.ty != Type::Never && cc.ty != Type::Never {
                    let wv = self.stored(state_ty, &wc);
                    let cv = self.stored(&Type::Int, &cc);
                    pre.push(deep(level, format!("{emit_fn}.push(({wv}, {cv}));")));
                }
            }
            CompTarget::EmitUnit(w_expr, emit_fn, ref state_ty) => {
                let wc = self.expr_as(w_expr, Some(state_ty));
                pre.extend(shift(wc.pre.clone(), level));
                if wc.ty != Type::Never {
                    let wv = self.stored(state_ty, &wc);
                    pre.push(deep(level, format!("{emit_fn}.push({wv});")));
                }
            }
        }

        for close_level in open_braces.into_iter().rev() {
            pre.push(deep(close_level, "}"));
        }

        let decls = self
            .loop_strings
            .pop()
            .expect("включение")
            .declarations()
            .map(stmt_line);
        pre.splice(0..0, decls);
        let (val, out_ty) = match target {
            CompTarget::EmitWeighted(..) | CompTarget::EmitUnit(..) => {
                (Val::Owned("()".to_string()), Type::Unit)
            }
            _ => (Val::Owned(acc), ty),
        };
        Code {
            pre,
            val,
            ty: out_ty,
            deferred_effect: false,
        }
    }

    // ---------------------------------------------------------------- стрелочные функции

    /// Замыкание: параметры — по ссылке; сохранённое замыкание захватывает снимки внешних переменных.
    pub(super) fn lambda(
        &mut self,
        expr: &Expr,
        params: &[String],
        body: &Expr,
        hint: Option<&Type>,
    ) -> Code {
        let mut ty = self.ty(expr);
        if let Some(expected) = hint {
            let expected_inner = match expected {
                Type::Opt(inner) => inner.as_ref(),
                other => other,
            };
            if let (
                Type::Func {
                    tier: tier @ crate::types::FuncTier::FnPtr,
                    ..
                },
                Type::Func {
                    tier: crate::types::FuncTier::ExternC,
                    ..
                },
            ) = (&mut ty, expected_inner)
            {
                *tier = crate::types::FuncTier::ExternC;
            }
        }
        let Type::Func {
            tier: fn_tier,
            params: param_types,
            ret: ret_ty,
        } = &ty
        else {
            unreachable!("тип стрелочной функции выведен")
        };
        // сохранённая стрелочная функция захватывает копии внешних переменных на момент создания:
        // замыкание переживает присваивание этим переменным, а заимствование пережить не может
        let stored = self.analysis.stored_lambdas.contains(&expr.id);
        let mut captures: Vec<(Scope, String)> = Vec::new();
        let mut uses_common_fn = false;
        let mut mutates_state = false;
        if stored {
            let mut bound = params.to_vec();
            self.collect_free_captures_full(
                body,
                &mut bound,
                &mut captures,
                &mut uses_common_fn,
                &mut mutates_state,
            );
        }

        let saved_by_ref = self.by_ref.clone();
        let saved_by_mut = self.by_mut.clone();
        let saved_captured_common = self.captured_common.clone();
        let saved_ctx_owned = self.ctx_owned;
        let saved_building_common = self.building_common;

        let mut snapshot_lines: Vec<String> = Vec::new();
        if stored {
            for (owner, key) in &captures {
                let ident = rust_ident(key);
                if *owner == Scope::Common {
                    if uses_common_fn {
                        continue;
                    }
                    let source = if self.captured_common.contains(key) {
                        ident.clone()
                    } else {
                        self.owned_place(&Scope::Common, key)
                    };
                    snapshot_lines.push(format!("let mut {ident} = ({source}).clone();"));
                } else if self.by_ref.contains(key) {
                    snapshot_lines.push(format!("let mut {ident} = (*{ident}).clone();"));
                } else {
                    snapshot_lines.push(format!("let mut {ident} = ({ident}).clone();"));
                }
            }
            if uses_common_fn {
                let source = if self.building_common {
                    "c"
                } else if self.ctx_owned {
                    "__ctx"
                } else {
                    "*__ctx"
                };
                snapshot_lines.push(format!("let mut __ctx = ({source}).clone();"));
            }
            for (owner, key) in &captures {
                if *owner == Scope::Common {
                    if !uses_common_fn {
                        self.captured_common.insert(key.clone());
                    }
                } else {
                    self.by_ref.remove(key);
                    self.by_mut.remove(key);
                }
            }
            if uses_common_fn {
                self.ctx_owned = true;
            }
            self.building_common = false;
        }

        let lambda_scope = match crate::codegen::module_of(&self.scope()) {
            Some(module_id) => Scope::ModFn {
                module_id,
                name: format!("λ{}", expr.id),
            },
            None => Scope::Fn {
                section: scope_section(&self.scope()),
                name: format!("λ{}", expr.id),
            },
        };
        self.scopes.push(lambda_scope);
        let is_extern_c = matches!(fn_tier, crate::types::FuncTier::ExternC);
        let wrap_catch = is_extern_c && self.opts.profile != crate::CompileProfile::NoStd;
        let tuple_unpack = self.analysis.tuple_lambdas.contains(&expr.id);
        let mut signature = Vec::new();
        // параметры стрелочной функции — всегда по ссылке (кроме extern "C", где ABI по значению)
        if tuple_unpack {
            let tup_ty = self.rust_type(&Type::Tuple(param_types.to_vec()));
            if is_extern_c {
                signature.push(format!("__tup: {tup_ty}"));
            } else {
                signature.push(format!("__tup: &{tup_ty}"));
            }
            for param in params {
                if param == "_" {
                    continue;
                }
                if is_extern_c {
                    self.by_ref.remove(param);
                } else {
                    self.by_ref.insert(param.clone());
                }
                self.by_mut.remove(param);
                self.captured_common.remove(param);
            }
        } else {
            for (param, ty) in params.iter().zip(param_types) {
                let rty = self.rust_type(ty);
                if param == "_" {
                    if is_extern_c {
                        signature.push(format!("_: {rty}"));
                    } else {
                        signature.push(format!("_: &{rty}"));
                    }
                    continue;
                }
                if is_extern_c {
                    signature.push(format!("mut v_{param}: {rty}"));
                    self.by_ref.remove(param);
                } else {
                    signature.push(format!("v_{param}: &{rty}"));
                    self.by_ref.insert(param.clone());
                }
                self.by_mut.remove(param);
                self.captured_common.remove(param);
            }
        }
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        let saved_rs_line = self.rs_line;
        self.in_temp_buf += 1;
        self.indent += if is_extern_c {
            if wrap_catch { 3 } else { 2 }
        } else {
            1
        };
        if tuple_unpack {
            let pats: Vec<String> = params
                .iter()
                .map(|p| {
                    if p == "_" {
                        "_".to_string()
                    } else if is_extern_c {
                        format!("mut v_{p}")
                    } else {
                        format!("ref v_{p}")
                    }
                })
                .collect();
            if is_extern_c {
                self.line(&format!("let ({}) = __tup;", pats.join(", ")));
            } else {
                self.line(&format!("let ({}) = *__tup;", pats.join(", ")));
            }
        }
        let lambda_scope = self.scope();
        if !is_extern_c {
            for (param, ty) in params.iter().zip(param_types) {
                if param != "_"
                    && self
                        .analysis
                        .mutated_lambda_params
                        .contains(&(lambda_scope.clone(), param.clone()))
                {
                    self.line(&format!(
                        "let mut v_{param}: {} = (*v_{param}).clone();",
                        self.rust_type(ty)
                    ));
                    self.by_ref.remove(param);
                }
            }
        }
        // имена включений и match внутри стрелочной функции — локальные переменные замыкания
        let locals = self.locals(&lambda_scope);
        for (key, ty) in locals {
            if params.contains(&key) {
                continue;
            }
            let declaration = self.local_var_decl(&lambda_scope, &key, &ty);
            self.line(&declaration);
        }
        let code = self.expr_as(body, Some(ret_ty));
        self.emit(&code);
        let value = self.stored(ret_ty, &code);
        self.line(&value);
        self.indent = saved_indent;
        self.rs_line = saved_rs_line;
        self.in_temp_buf -= 1;
        let buffer = std::mem::replace(&mut self.out, saved_out);
        self.scopes.pop();
        self.by_ref = saved_by_ref;
        self.by_mut = saved_by_mut;
        self.captured_common = saved_captured_common;
        self.ctx_owned = saved_ctx_owned;
        self.building_common = saved_building_common;

        let closing = INDENT.repeat(self.indent);
        if is_extern_c {
            let cb_name = self.fresh();
            let ret_sig = if **ret_ty == Type::Unit {
                String::new()
            } else {
                format!(" -> {}", self.rust_type(ret_ty))
            };
            let pad = INDENT.repeat(self.indent + 1);
            let catch_pad = INDENT.repeat(self.indent + 2);
            let mut block = String::from("{\n");
            let _ = writeln!(
                block,
                "{pad}extern \"C\" fn {cb_name}({}){ret_sig} {{",
                signature.join(", ")
            );
            if wrap_catch {
                let _ = writeln!(
                    block,
                    "{catch_pad}std::panic::catch_unwind(core::panic::AssertUnwindSafe(move || {{"
                );
                block.push_str(&buffer);
                let _ = writeln!(
                    block,
                    "{catch_pad}}})).unwrap_or_else(|_| std::process::abort())"
                );
            } else {
                block.push_str(&buffer);
            }
            let _ = writeln!(block, "{pad}}}");
            let _ = writeln!(block, "{pad}{cb_name}");
            let _ = write!(block, "{closing}}}");
            return Code::owned(block, ty);
        }
        let closure = format!("move |{}| {{\n{buffer}{closing}}}", signature.join(", "));
        if !stored {
            return Code::owned(closure.replacen("move |", "|", 1), ty);
        }
        let wrapped = match fn_tier {
            crate::types::FuncTier::FnPtr => {
                debug_assert!(
                    snapshot_lines.is_empty() && !mutates_state,
                    "FnPtr lambda cannot capture or mutate state"
                );
                format!(
                    "(({}) as {})",
                    closure.replacen("move |", "|", 1),
                    self.rust_type(&ty)
                )
            }
            crate::types::FuncTier::Local if mutates_state => {
                if self.is_standalone_core() {
                    format!(
                        "aoclang_rt_alloc::LocalFunc{}::new_value_mut_with(|__l| aoclang_rt_core::fail_core({}, aoclang_rt_core::RuntimeErrorKind::ReentrantBorrow, __l, \"reentrant borrow\"), {}, {closure})",
                        params.len(),
                        self.runtime_policy_expr(),
                        expr.line
                    )
                } else {
                    format!(
                        "aoclang::rt::LocalFunc{}::new_value_mut_with(aoclang::rt::reentrant_borrow_fail, {}, {closure})",
                        params.len(),
                        expr.line
                    )
                }
            }
            crate::types::FuncTier::Local => {
                // A captured callback can carry state even if the outer closure itself is Fn.
                let nested_state = uses_common_fn
                    || captures
                        .iter()
                        .any(|(scope, key)| can_hold_stateful_callback(self.var_type(scope, key)));
                let ctor = if nested_state { "new_value" } else { "new" };
                format!(
                    "{}::LocalFunc{}::{ctor}({closure})",
                    self.func_mod(),
                    params.len()
                )
            }
            crate::types::FuncTier::Sync => format!(
                "{}::SyncFunc{}::new({closure})",
                self.func_mod(),
                params.len()
            ),
            crate::types::FuncTier::ExternC => closure.replacen("move |", "|", 1),
        };
        if matches!(fn_tier, crate::types::FuncTier::FnPtr) {
            return Code::owned(wrapped, ty);
        }
        // { let mut v_x = (v_x).clone(); …; aoclang::rt::FuncN::new(move |…| { … }) }
        let pad = INDENT.repeat(self.indent + 1);
        let mut block = String::from("{\n");
        for line in &snapshot_lines {
            let _ = writeln!(block, "{pad}{line}");
        }
        let mut text = wrapped;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        let body = text
            .lines()
            .map(|l| format!("{pad}{l}"))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = writeln!(block, "{body}");
        let _ = write!(block, "{}}}", INDENT.repeat(self.indent));
        Code::owned(block, ty)
    }

    /// Ищет внешнюю область переменной по её внутреннему имени `key` (до входа в саму лямбду).
    fn outer_owner_of(&self, key: &str) -> Option<Scope> {
        for scope in self.scopes.iter().rev() {
            if matches!(scope, Scope::Module(_)) {
                continue;
            }
            if self
                .analysis
                .vars
                .contains_key(&(scope.clone(), key.to_string()))
            {
                if matches!(scope, Scope::Part(_)) && self.common.iter().any(|c| c == key) {
                    return Some(Scope::Common);
                }
                return Some(scope.clone());
            }
        }
        if matches!(
            self.scope(),
            Scope::Common | Scope::Part(_) | Scope::Fn { .. }
        ) && self.common.iter().any(|c| c == key)
        {
            return Some(Scope::Common);
        }
        None
    }

    fn push_bound_pat(pat: &Pattern, bound: &mut Vec<String>) {
        match pat {
            Pattern::Wild => {}
            Pattern::Name(n) => bound.push(n.clone()),
            Pattern::Tuple { parts, .. } => {
                parts.iter().for_each(|p| Self::push_bound_pat(p, bound))
            }
        }
    }

    fn push_bound_mpat(pat: &MatchPat, bound: &mut Vec<String>) {
        match pat {
            MatchPat::Name(n) => bound.push(n.clone()),
            MatchPat::Tuple(ps) | MatchPat::Or(ps) => {
                ps.iter().for_each(|p| Self::push_bound_mpat(p, bound))
            }
            MatchPat::List { prefix, rest } => {
                prefix.iter().for_each(|p| Self::push_bound_mpat(p, bound));
                if let Some(r) = rest {
                    Self::push_bound_mpat(r, bound);
                }
            }
            MatchPat::Parse { inner: Some(p), .. } => {
                Self::push_bound_mpat(p, bound);
            }
            MatchPat::Variant { args, .. } => {
                for a in args {
                    Self::push_bound_mpat(a, bound);
                }
            }
            MatchPat::Struct { fields, .. } => {
                for (_, p) in fields {
                    Self::push_bound_mpat(p, bound);
                }
            }
            _ => {}
        }
    }

    /// Детерминированно собирает все внешние переменные, используемые в теле сохранённой лямбды,
    /// отмечает вызовы пользовательских функций, читающих `common`, а также проверяет,
    /// мутирует ли тело захваченные переменные или состояние `common`.
    fn collect_free_captures_full(
        &self,
        expr: &Expr,
        bound: &mut Vec<String>,
        out: &mut Vec<(Scope, String)>,
        uses_common_fn: &mut bool,
        mutates_state: &mut bool,
    ) {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            self.collect_free_captures_full(low, bound, out, uses_common_fn, mutates_state);
            return;
        }
        match &expr.kind {
            ExprKind::Name(name) => {
                if bound.contains(name) {
                    return;
                }
                let Some(key) = self.analysis.names.get(&expr.id) else {
                    return;
                };
                if matches!(
                    key.as_str(),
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
                ) && self.outer_owner_of(key).is_none()
                {
                    return;
                }
                let Some(owner) = self.outer_owner_of(key) else {
                    return;
                };
                let entry = (owner, key.clone());
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
            ExprKind::TemplateArg {
                ordinary: operand, ..
            }
            | ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand) => {
                self.collect_free_captures_full(operand, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.collect_free_captures_full(lhs, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(rhs, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Compare { first, rest } => {
                self.collect_free_captures_full(first, bound, out, uses_common_fn, mutates_state);
                for (_, rhs) in rest {
                    self.collect_free_captures_full(rhs, bound, out, uses_common_fn, mutates_state);
                }
            }
            ExprKind::Boolean { operands, .. } => {
                for op in operands {
                    self.collect_free_captures_full(op, bound, out, uses_common_fn, mutates_state);
                }
            }
            ExprKind::Call { func, args } => {
                let mut check_fn_key = |fn_key: &(Scope, String)| {
                    if self.ctx_parameter(fn_key).is_some() {
                        *uses_common_fn = true;
                    }
                    if self.ctx_mut.contains(fn_key) {
                        *mutates_state = true;
                    }
                    if let Some(modes) = self.analysis.param_modes.get(fn_key) {
                        for (arg, mode) in args.iter().filter(|a| a.name.is_none()).zip(modes) {
                            if *mode == ParamMode::Mutate
                                && let Some(root) =
                                    crate::params::place_root(&arg.value, &self.analysis.lowered)
                                && !bound.iter().any(|b| b == root)
                            {
                                *mutates_state = true;
                            }
                        }
                    }
                };
                if let Some(fn_key) = self.analysis.resolved_call_targets.get(&func.id).cloned() {
                    check_fn_key(&fn_key);
                } else if let ExprKind::Name(name) = &func.kind
                    && !bound.contains(name)
                    && !self.analysis.names.contains_key(&func.id)
                    && let Some(fn_key) = self.function_key(name)
                {
                    check_fn_key(&fn_key);
                } else {
                    if let ExprKind::Name(name) = &func.kind
                        && matches!(
                            name.as_str(),
                            "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
                        )
                        && let Some(arg0) = args.iter().find(|a| a.name.is_none())
                        && let Some(root) =
                            crate::params::place_root(&arg0.value, &self.analysis.lowered)
                        && !bound.iter().any(|b| b == root)
                    {
                        *mutates_state = true;
                    }
                    self.collect_free_captures_full(
                        func,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                for arg in args {
                    self.collect_free_captures_full(
                        &arg.value,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
            }
            ExprKind::Method { recv, name, args } => {
                if MUTATING.contains(&name.as_str())
                    && let Some(root) = crate::params::place_root(recv, &self.analysis.lowered)
                    && !bound.iter().any(|b| b == root)
                {
                    *mutates_state = true;
                }
                self.collect_free_captures_full(recv, bound, out, uses_common_fn, mutates_state);
                for arg in args {
                    self.collect_free_captures_full(
                        &arg.value,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
            }
            ExprKind::Index { recv, index } => {
                self.collect_free_captures_full(recv, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(index, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                self.collect_free_captures_full(recv, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(index, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(default, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Attr { recv, .. } => {
                self.collect_free_captures_full(recv, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                self.collect_free_captures_full(recv, bound, out, uses_common_fn, mutates_state);
                if let Some(s) = start {
                    self.collect_free_captures_full(s, bound, out, uses_common_fn, mutates_state);
                }
                if let Some(e) = stop {
                    self.collect_free_captures_full(e, bound, out, uses_common_fn, mutates_state);
                }
                if let Some(st) = step {
                    self.collect_free_captures_full(st, bound, out, uses_common_fn, mutates_state);
                }
            }
            ExprKind::Range { start, stop, .. } => {
                self.collect_free_captures_full(start, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(stop, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Unwrap(inner) => {
                self.collect_free_captures_full(inner, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Coalesce { lhs, rhs } => {
                self.collect_free_captures_full(lhs, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(rhs, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::Match { subject, arms } => {
                self.collect_free_captures_full(subject, bound, out, uses_common_fn, mutates_state);
                for arm in arms {
                    let saved = bound.len();
                    Self::push_bound_mpat(&arm.pat, bound);
                    if let Some(guard) = &arm.guard {
                        self.collect_free_captures_full(
                            guard,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                    self.collect_free_captures_full(
                        &arm.body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    bound.truncate(saved);
                }
            }
            ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
                for item in items {
                    self.collect_free_captures_full(
                        item,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
            }
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    self.collect_free_captures_full(k, bound, out, uses_common_fn, mutates_state);
                    self.collect_free_captures_full(v, bound, out, uses_common_fn, mutates_state);
                }
            }
            ExprKind::Lambda {
                params: inner_params,
                body: inner_body,
            } => {
                let saved = bound.len();
                bound.extend(inner_params.iter().cloned());
                if self.analysis.stored_lambdas.contains(&expr.id) {
                    let mut nested_mut = false;
                    self.collect_free_captures_full(
                        inner_body,
                        bound,
                        out,
                        uses_common_fn,
                        &mut nested_mut,
                    );
                } else {
                    self.collect_free_captures_full(
                        inner_body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                bound.truncate(saved);
            }
            ExprKind::Comprehension {
                expr: item,
                clauses,
            }
            | ExprKind::SetComp {
                expr: item,
                clauses,
            } => {
                let saved = bound.len();
                for clause in clauses {
                    self.collect_free_captures_full(
                        &clause.iter,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    Self::push_bound_pat(&clause.pattern, bound);
                    if let Some(c) = &clause.cond {
                        self.collect_free_captures_full(
                            c,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                }
                self.collect_free_captures_full(item, bound, out, uses_common_fn, mutates_state);
                bound.truncate(saved);
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                let saved = bound.len();
                for clause in clauses {
                    self.collect_free_captures_full(
                        &clause.iter,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    Self::push_bound_pat(&clause.pattern, bound);
                    if let Some(c) = &clause.cond {
                        self.collect_free_captures_full(
                            c,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                }
                self.collect_free_captures_full(key, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(value, bound, out, uses_common_fn, mutates_state);
                bound.truncate(saved);
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                self.collect_free_captures_full(cond, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(then, bound, out, uses_common_fn, mutates_state);
                self.collect_free_captures_full(
                    otherwise,
                    bound,
                    out,
                    uses_common_fn,
                    mutates_state,
                );
            }
            ExprKind::PipeBind(pb) => {
                self.collect_free_captures_full(
                    &pb.input,
                    bound,
                    out,
                    uses_common_fn,
                    mutates_state,
                );
                let saved = bound.len();
                bound.push(pb.var.clone());
                self.collect_free_captures_full(
                    &pb.body,
                    bound,
                    out,
                    uses_common_fn,
                    mutates_state,
                );
                bound.truncate(saved);
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                let saved = bound.len();
                if let Some(locals) = self.analysis.do_local_names.get(&expr.id) {
                    bound.extend(locals.iter().cloned());
                }
                self.collect_free_captures_stmts_full(
                    stmts,
                    bound,
                    out,
                    uses_common_fn,
                    mutates_state,
                );
                if let Some(res) = result {
                    self.collect_free_captures_full(res, bound, out, uses_common_fn, mutates_state);
                }
                bound.truncate(saved);
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.collect_free_captures_full(v, bound, out, uses_common_fn, mutates_state);
                }
            }
            ExprKind::Try(inner) | ExprKind::Await(inner) | ExprKind::Cast { expr: inner, .. } => {
                self.collect_free_captures_full(inner, bound, out, uses_common_fn, mutates_state);
            }
            ExprKind::It => {
                if bound.iter().any(|b| b == "it") {
                    return;
                }
                let Some(key) = self.analysis.names.get(&expr.id) else {
                    return;
                };
                let Some(owner) = self.outer_owner_of(key) else {
                    return;
                };
                let entry = (owner, key.clone());
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
            ExprKind::MacroCall { .. }
            | ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Path(_)
            | ExprKind::Pipe { .. } => {}
        }
    }

    fn collect_free_captures_stmts_full(
        &self,
        stmts: &[Stmt],
        bound: &mut Vec<String>,
        out: &mut Vec<(Scope, String)>,
        uses_common_fn: &mut bool,
        mutates_state: &mut bool,
    ) {
        fn push_pat(pat: &Pattern, bound: &mut Vec<String>) {
            match pat {
                Pattern::Wild => {}
                Pattern::Name(n) => bound.push(n.clone()),
                Pattern::Tuple { parts, .. } => parts.iter().for_each(|p| push_pat(p, bound)),
            }
        }
        fn push_mpat(pat: &MatchPat, bound: &mut Vec<String>) {
            match pat {
                MatchPat::Name(n) => bound.push(n.clone()),
                MatchPat::Tuple(ps) | MatchPat::Or(ps) => {
                    ps.iter().for_each(|p| push_mpat(p, bound))
                }
                MatchPat::List { prefix, rest } => {
                    prefix.iter().for_each(|p| push_mpat(p, bound));
                    if let Some(r) = rest {
                        push_mpat(r, bound);
                    }
                }
                MatchPat::Parse { inner: Some(p), .. } => {
                    push_mpat(p, bound);
                }
                MatchPat::Variant { args, .. } => {
                    for a in args {
                        push_mpat(a, bound);
                    }
                }
                MatchPat::Struct { fields, .. } => {
                    for (_, p) in fields {
                        push_mpat(p, bound);
                    }
                }
                _ => {}
            }
        }
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, value } => {
                    for t in targets {
                        if let Some(root) = crate::params::place_root(t, &self.analysis.lowered)
                            && !bound.iter().any(|b| b == root)
                        {
                            *mutates_state = true;
                        }
                        self.collect_free_captures_full(
                            t,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                    self.collect_free_captures_full(
                        value,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                StmtKind::TypedAssign {
                    is_let,
                    name,
                    value,
                    ..
                } => {
                    if !is_let && !bound.iter().any(|b| b == name) {
                        *mutates_state = true;
                        if let Some(owner) = self.outer_owner_of(name)
                            && (!*uses_common_fn || owner != Scope::Common)
                        {
                            let cap = (owner, name.clone());
                            if !out.contains(&cap) {
                                out.push(cap);
                            }
                        }
                    }
                    self.collect_free_captures_full(
                        value,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                StmtKind::AugAssign { target, value, .. } => {
                    if let Some(root) = crate::params::place_root(target, &self.analysis.lowered)
                        && !bound.iter().any(|b| b == root)
                    {
                        *mutates_state = true;
                    }
                    self.collect_free_captures_full(
                        target,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    self.collect_free_captures_full(
                        value,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                StmtKind::Expr(e) | StmtKind::Assert(e) => {
                    self.collect_free_captures_full(e, bound, out, uses_common_fn, mutates_state);
                }
                StmtKind::Return(opt) => {
                    if let Some(e) = opt {
                        self.collect_free_captures_full(
                            e,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        self.collect_free_captures_full(
                            cond.expr(),
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                        let saved = bound.len();
                        if let Cond::Let { pattern, .. } = cond {
                            push_pat(pattern, bound);
                        }
                        self.collect_free_captures_stmts_full(
                            body,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                        bound.truncate(saved);
                    }
                    if let Some(body) = otherwise {
                        self.collect_free_captures_stmts_full(
                            body,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                }
                StmtKind::Match { subject, arms } => {
                    self.collect_free_captures_full(
                        subject,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    for arm in arms {
                        let saved = bound.len();
                        push_mpat(&arm.pat, bound);
                        if let Some(g) = &arm.guard {
                            self.collect_free_captures_full(
                                g,
                                bound,
                                out,
                                uses_common_fn,
                                mutates_state,
                            );
                        }
                        self.collect_free_captures_stmts_full(
                            &arm.body,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                        bound.truncate(saved);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.collect_free_captures_full(
                        cond.expr(),
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    let saved = bound.len();
                    if let Cond::Let { pattern, .. } = cond {
                        push_pat(pattern, bound);
                    }
                    self.collect_free_captures_stmts_full(
                        body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    bound.truncate(saved);
                }
                StmtKind::For {
                    pattern,
                    iter,
                    body,
                } => {
                    self.collect_free_captures_full(
                        iter,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    let saved = bound.len();
                    push_pat(pattern, bound);
                    self.collect_free_captures_stmts_full(
                        body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    bound.truncate(saved);
                }
                StmtKind::Unsafe { body } => {
                    self.collect_free_captures_stmts_full(
                        body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                }
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    self.collect_free_captures_stmts_full(
                        body,
                        bound,
                        out,
                        uses_common_fn,
                        mutates_state,
                    );
                    if let Some(alt) = otherwise {
                        self.collect_free_captures_stmts_full(
                            alt,
                            bound,
                            out,
                            uses_common_fn,
                            mutates_state,
                        );
                    }
                }
                StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
            }
        }
    }

    // ---------------------------------------------------------------- поля

    pub(super) fn attr(&mut self, expr: &Expr, recv: &Expr, name: &str, mutate: bool) -> Code {
        let ty = self.ty(expr);
        let recv_ty = self.ty(recv);
        let r = if mutate {
            self.expr_mut(recv)
        } else {
            self.expr(recv)
        };
        if r.ty == Type::Never || recv_ty == Type::Never {
            let pre = r.pre.clone();
            return self.never_code_from(pre, &[r], ty);
        }
        let place = r.place();
        let text = match &recv_ty {
            Type::Struct { id, .. } => {
                let ident = super::rust_item_ident(name);
                if self
                    .analysis
                    .struct_defs
                    .get(id)
                    .is_some_and(|sd| sd.is_bitfield)
                {
                    return Code {
                        pre: r.pre,
                        val: Val::Owned(format!("{place}.{ident}()")),
                        ty,
                        deferred_effect: r.deferred_effect,
                    };
                }
                if self.is_packed_non_union_struct(*id) {
                    return Code {
                        pre: r.pre,
                        val: Val::Owned(format!("({{ ({place}).{ident} }})")),
                        ty,
                        deferred_effect: r.deferred_effect,
                    };
                }
                if self
                    .analysis
                    .struct_defs
                    .get(id)
                    .is_some_and(|sd| sd.is_union)
                {
                    let is_manual = !super::is_copy(&ty);
                    let suffix = if is_manual {
                        format!("unsafe {{ (*{place}.{ident}).clone() }}")
                    } else {
                        format!("unsafe {{ {place}.{ident} }}")
                    };
                    return Code {
                        pre: r.pre,
                        val: Val::Owned(suffix),
                        ty,
                        deferred_effect: r.deferred_effect,
                    };
                }
                return Code {
                    pre: r.pre,
                    val: Val::Place(format!("{place}.{ident}")),
                    ty,
                    deferred_effect: r.deferred_effect,
                };
            }
            Type::ForeignRust { .. } => {
                return Code {
                    pre: r.pre,
                    val: Val::Place(format!("{place}.{}", super::rust_item_ident(name))),
                    ty,
                    deferred_effect: r.deferred_effect,
                };
            }
            Type::Grid => match name {
                "w" | "h" => format!("({place}.{name} as i64)"),
                "rows" | "cols" => format!("({place}).{name}()"),
                _ => unreachable!("у сетки есть поля w, h, rows, cols"),
            },
            Type::Bits => match name {
                "empty" => format!("({place}).is_empty()"),
                _ => unreachable!("у Bits есть поле empty"),
            },
            Type::AABox(_) | Type::Segment(_) | Type::Ray(_) | Type::Line(_) | Type::Ball(_) => {
                geom::geom_attr_text(&place, &recv_ty, name, expr.line)
            }
            _ => unreachable!("поля у сетки, структур или примитивов геометрии"),
        };
        Code {
            pre: r.pre,
            val: Val::Owned(text),
            ty,
            deferred_effect: r.deferred_effect,
        }
    }

    fn opt_elem_arg(&self, code: Option<&Code>, elem_ty: &Type) -> String {
        match code {
            None => "None".to_string(),
            Some(c) => {
                if is_optional(elem_ty) && (c.ty == Type::Null || !is_optional(&c.ty)) {
                    format!("Some(&({}))", self.stored(elem_ty, c))
                } else {
                    format!("Some({})", c.refer())
                }
            }
        }
    }

    // ---------------------------------------------------------------- методы

    pub(super) fn method(&mut self, expr: &Expr, recv: &Expr, name: &str, args: &[Arg]) -> Code {
        let ty = self.ty(expr);
        let line = expr.line;
        if let Some(key) = self.analysis.resolved_call_targets.get(&expr.id).cloned() {
            let has_self = self
                .analysis
                .fn_sigs
                .get(&key)
                .and_then(|s| s.sig.params.first())
                .is_some_and(|p| p.name == "self")
                || self.analysis.functions[&key].params.len() == args.len() + 1;
            if has_self {
                let mut all_args = Vec::with_capacity(args.len() + 1);
                all_args.push(Arg {
                    name: None,
                    value: recv.clone(),
                });
                all_args.extend(args.iter().cloned());
                return self.call_function(expr, &key, &all_args);
            } else {
                return self.call_function(expr, &key, args);
            }
        }
        if let ExprKind::Name(rname) = &recv.kind
            && rname == "Ray"
            && name == "through"
            && !self.analysis.names.contains_key(&recv.id)
            && self.function_key("Ray").is_none()
        {
            let raw: Vec<Code> = args.iter().map(|a| self.expr(&a.value)).collect();
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let text = geom::geom_ray_through_text(&codes[0], &codes[1]);
            return self.result(text, ty, pre);
        }
        let recv_ty = self.ty(recv);
        if recv_ty == Type::VisScene {
            return self.codegen_vis_call(expr, name, Some(recv), args);
        }
        let mutating = MUTATING.contains(&name);
        let cb_mut_ctx = self.inline_args_need_mut_ctx(args);
        let mut raw = Vec::with_capacity(args.len() + 1);
        let mut keep_place = Vec::with_capacity(args.len() + 1);
        let recv_code = if mutating {
            self.expr_mut(recv)
        } else {
            let code = self.expr(recv);
            if (cb_mut_ctx && self.touches_common_place(&code))
                || self.inline_args_mutate_var(args, recv)
            {
                self.snapshot(code)
            } else {
                code
            }
        };
        raw.push(recv_code);
        keep_place.push(mutating);
        for arg in args {
            let code = self.expr(&arg.value);
            let should_snapshot = !self.is_inline_lambda(&arg.value)
                && (mutating
                    || (cb_mut_ctx && self.touches_common_place(&code))
                    || self.inline_args_mutate_var(args, &arg.value));
            raw.push(if should_snapshot {
                self.snapshot(code)
            } else {
                code
            });
            keep_place.push(false);
        }
        let (mut pre, mut codes) = self.materialize_except(raw, &keep_place);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let deferred_effect = codes.iter().any(|c| c.deferred_effect);
        let r = codes.remove(0);
        let mut positional = Vec::new();
        let mut named = Vec::new();
        for (arg, code) in args.iter().zip(codes) {
            match &arg.name {
                None => positional.push(code),
                Some(arg_name) => named.push((arg_name.clone(), code)),
            }
        }
        // место, начинающееся с разыменования, берётся в скобки: (*at_mut(..)).push(..)
        let mut taken: Vec<(String, String)> = Vec::new();
        let common_prefix = if self.building_common {
            "c.c_"
        } else {
            "__ctx.c_"
        };
        let mut place = match &r.val {
            Val::Place(s) if s.starts_with('*') => format!("({s})"),
            _ => r.place(),
        };
        if mutating && cb_mut_ctx && place.contains(common_prefix) {
            let (lines, local) = self.take_common(&place, common_prefix, &mut taken);
            pre.extend(lines);
            place = local;
        }
        let refer = r.refer();
        let arg = |index: usize| positional[index].value();
        let arg_ref = |index: usize| positional[index].refer();
        let named_text = |key: &str, default: &str| -> String {
            match named.iter().find(|(n, _)| n == key) {
                Some((_, code)) => code.value(),
                None => default.to_string(),
            }
        };
        let named_code = |key: &str| named.iter().find(|(n, _)| n == key).map(|(_, c)| c.clone());
        let text = match (&recv_ty, name) {
            // ---- строки
            (Type::Str, "lines") => {
                format!("{place}.lines().map(String::from).collect::<Vec<String>>()")
            }
            (Type::Str, "words") => {
                format!("{place}.split_whitespace().map(String::from).collect::<Vec<String>>()")
            }
            (Type::Str, "chars") => format!("{place}.chars().collect::<Vec<char>>()"),
            (Type::Str, "nums") => self.call_rt_policy("nums", &format!("{refer}, {line}")),
            (Type::Str, "blocks") => format!("{}::blocks({refer})", self.alloc_rt_mod()),
            (Type::List(_), "nums") => {
                self.call_rt_policy("nums", &format!("&({place}.join(\"\\n\")), {line}"))
            }
            (Type::Set(_), "nums") => {
                let seq = self.alloc_seq_mod();
                self.call_rt_policy(
                    "nums",
                    &format!("&({seq}::set_to_vec({refer}).join(\"\\n\")), {line}"),
                )
            }
            (Type::Str, "split") => {
                if positional.is_empty() {
                    format!("{place}.split_whitespace().map(String::from).collect::<Vec<String>>()")
                } else {
                    format!(
                        "({place}).split({}.as_str()).map(String::from).collect::<Vec<String>>()",
                        arg(0)
                    )
                }
            }
            (Type::Str, "int") => self.call_rt_policy("parse_int", &format!("{refer}, {line}")),
            (Type::Str, "float") => self.call_rt_policy("parse_float", &format!("{refer}, {line}")),
            (Type::Str, "strip") => format!("{place}.trim().to_string()"),
            (Type::Str, "upper") => format!("{place}.to_uppercase()"),
            (Type::Str, "lower") => format!("{place}.to_lowercase()"),
            (Type::Str, "replace") => {
                format!("{place}.replace({}.as_str(), {}.as_str())", arg(0), arg(1))
            }
            (Type::Str, "starts") => format!("{place}.starts_with({}.as_str())", arg(0)),
            (Type::Str, "ends") => format!("{place}.ends_with({}.as_str())", arg(0)),
            (Type::Str, "find") => {
                format!("{}::find_str({refer}, &({}))", self.alloc_rt_mod(), arg(0))
            }
            (Type::Str, "join") => {
                let seq = self.alloc_seq_mod();
                let pol = self.policy_expr();
                match &positional[0].ty {
                    Type::List(elem) if **elem == Type::Char => {
                        format!(
                            "{seq}::join_chars_policy({}, {refer}, {line}, {pol})",
                            positional[0].refer()
                        )
                    }
                    Type::Set(elem) if **elem == Type::Char => format!(
                        "{seq}::join_chars_policy(&{seq}::set_to_vec({}), {refer}, {line}, {pol})",
                        positional[0].refer()
                    ),
                    Type::Set(_) => format!(
                        "{seq}::set_to_vec({}).join(({}).as_str())",
                        positional[0].refer(),
                        r.place()
                    ),
                    _ => format!("({}).join(({}).as_str())", positional[0].place(), r.place()),
                }
            }
            (Type::Str, "repeat_to") => {
                self.call_seq_policy("repeat_to_str", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::Str, "period_len") => {
                let wild = opt_char_arg(named_code("wild").as_ref());
                format!("{}::period_len_str({refer}, {wild})", self.alloc_seq_mod())
            }
            (Type::Str, "period") => {
                let wild = opt_char_arg(named_code("wild").as_ref());
                let fill = opt_char_arg(named_code("fill").as_ref());
                format!(
                    "{}::period_str({refer}, {wild}, {fill})",
                    self.alloc_seq_mod()
                )
            }
            (Type::Str, "rotate" | "roll") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy("rotate_str", &format!("{refer}, {}, {dir}, {line}", arg(0)))
            }
            (Type::Str, "rotate!" | "roll!") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy(
                    "rotate_str_mut",
                    &format!("&mut {place}, {}, {dir}, {line}", arg(0)),
                )
            }
            (Type::Str, "rotate_to" | "roll_to") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy(
                    "rotate_to_str",
                    &format!("{refer}, {}, {dir}, {line}", char_arg(&positional[0])),
                )
            }
            (Type::Str, "rotate_to!" | "roll_to!") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy(
                    "rotate_to_str_mut",
                    &format!("&mut {place}, {}, {dir}, {line}", char_arg(&positional[0])),
                )
            }
            (Type::Str, "parse" | "matches" | "scan") => {
                let parts = &self.analysis.parsed_templates[&expr.id];
                let call = template_call(parts, &refer, name == "scan");
                if name == "matches"
                    || (name == "parse" && crate::template::captures(parts).is_empty())
                {
                    format!("{call}.is_some()")
                } else {
                    call
                }
            }

            // ---- списки
            (Type::List(elem_ty), "append") => {
                format!("{place}.push({})", self.stored(elem_ty, &positional[0]))
            }
            (Type::List(_) | Type::Set(_), "extend") => {
                format!("{place}.extend({}.iter().cloned())", arg(0))
            }
            (Type::List(_), "pop") => {
                if positional.is_empty() {
                    let fail_call =
                        self.fail_expr_call("UserFail", line, "\"pop от пустого списка\"");
                    format!("{place}.pop().unwrap_or_else(|| {fail_call})")
                } else {
                    self.call_seq_policy(
                        "pop_at",
                        &format!("&mut {place}, Some({}), {line}", arg(0)),
                    )
                }
            }
            (Type::List(elem_ty), "insert") => self.call_seq_policy(
                "insert",
                &format!(
                    "&mut {place}, {}, {}, {line}",
                    arg(0),
                    self.stored(elem_ty, &positional[1])
                ),
            ),
            (Type::List(elem_ty), "remove") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                self.call_seq_policy(
                    "remove_value",
                    &format!("&mut {place}, {target_ref}, {line}"),
                )
            }
            (Type::List(elem_ty), "index") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("{}::position({refer}, {target_ref})", self.alloc_seq_mod())
            }
            (Type::List(elem_ty), "count") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("{}::count({refer}, {target_ref})", self.alloc_seq_mod())
            }
            (Type::List(_), "sort") => {
                let seq = self.alloc_seq_mod();
                let reverse = named_text("reverse", "false");
                match named_code("key") {
                    Some(key) => format!(
                        "{seq}::sort_by(&mut {place}, {}, {reverse})",
                        self.callback(&key)
                    ),
                    None => format!("{seq}::sort(&mut {place}, {reverse})"),
                }
            }
            (Type::List(_), "sorted") => {
                let seq = self.alloc_seq_mod();
                let reverse = named_text("reverse", "false");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => self.call_seq_policy(
                        "sorted_by_first",
                        &format!(
                            "{refer}, {}, {}, {reverse}, {line}",
                            self.callback(&key),
                            n.value()
                        ),
                    ),
                    (None, Some(n)) => self.call_seq_policy(
                        "sorted_first",
                        &format!("{refer}, {}, {reverse}, {line}", n.value()),
                    ),
                    (Some(key), None) => {
                        format!(
                            "{seq}::sorted_by({refer}, {}, {reverse})",
                            self.callback(&key)
                        )
                    }
                    (None, None) => format!("{seq}::sorted({refer}, {reverse})"),
                }
            }
            (Type::List(_), "sorted!") => {
                let seq = self.alloc_seq_mod();
                let reverse = named_text("reverse", "false");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => self.call_seq_policy(
                        "sort_by_first",
                        &format!(
                            "&mut {place}, {}, {}, {reverse}, {line}",
                            self.callback(&key),
                            n.value()
                        ),
                    ),
                    (None, Some(n)) => self.call_seq_policy(
                        "sort_first",
                        &format!("&mut {place}, {}, {reverse}, {line}", n.value()),
                    ),
                    (Some(key), None) => format!(
                        "{seq}::sort_by(&mut {place}, {}, {reverse})",
                        self.callback(&key)
                    ),
                    (None, None) => format!("{seq}::sort(&mut {place}, {reverse})"),
                }
            }
            (Type::List(_), "reverse") => format!("{place}.reverse()"),
            (Type::List(_), "repeat_to") => {
                self.call_seq_policy("repeat_to_list", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::List(elem_ty), "period_len") => {
                let wild = self.opt_elem_arg(named_code("wild").as_ref(), elem_ty);
                format!("{}::period_len_list({refer}, {wild})", self.alloc_seq_mod())
            }
            (Type::List(elem_ty), "period") => {
                let wild = self.opt_elem_arg(named_code("wild").as_ref(), elem_ty);
                let fill = self.opt_elem_arg(named_code("fill").as_ref(), elem_ty);
                format!(
                    "{}::period_list({refer}, {wild}, {fill})",
                    self.alloc_seq_mod()
                )
            }
            (Type::List(_), "rotate" | "roll") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy(
                    "rotate_list",
                    &format!("{refer}, {}, {dir}, {line}", arg(0)),
                )
            }
            (Type::List(_), "rotate!" | "roll!") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                self.call_seq_policy(
                    "rotate_list_mut",
                    &format!("&mut {place}, {}, {dir}, {line}", arg(0)),
                )
            }
            (Type::List(elem_ty), "rotate_to" | "roll_to") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                self.call_seq_policy(
                    "rotate_to_list",
                    &format!("{refer}, {target_ref}, {dir}, {line}"),
                )
            }
            (Type::List(elem_ty), "rotate_to!" | "roll_to!") => {
                let dir_def = format!("{}::DIR_LEFT", self.alloc_seq_mod());
                let dir = named_text("dir", &dir_def);
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                self.call_seq_policy(
                    "rotate_to_list_mut",
                    &format!("&mut {place}, {target_ref}, {dir}, {line}"),
                )
            }
            (Type::List(_), "map") => {
                format!(
                    "{}::map({refer}, {})",
                    self.alloc_seq_mod(),
                    self.callback(&positional[0])
                )
            }
            (Type::List(_), "filter") => {
                format!(
                    "{}::filter({refer}, {})",
                    self.alloc_seq_mod(),
                    self.callback(&positional[0])
                )
            }
            (Type::List(_), "reduce") => format!(
                "{}::reduce({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(1),
                self.callback(&positional[0])
            ),
            (Type::List(_), "fold") => format!(
                "{}::fold({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(0),
                self.callback(&positional[1])
            ),
            (Type::List(_), "scan") => format!(
                "{}::scan({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(0),
                self.callback(&positional[1])
            ),
            (Type::List(_), "windows") => {
                self.call_seq_policy("windows", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::List(_), "chunks") => {
                self.call_seq_policy("chunks", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::List(_), "take") => {
                self.call_seq_policy("take", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::List(_), "drop") => {
                self.call_seq_policy("drop", &format!("{refer}, {}, {line}", arg(0)))
            }
            (Type::List(_), "enumerate") => {
                format!("{}::enumerate({refer})", self.alloc_seq_mod())
            }
            (Type::List(_), "indices") => {
                format!("{}::indices({refer})", self.alloc_seq_mod())
            }
            (Type::List(_), "flat_map") => format!(
                "{}::flat_map({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "filter_map") => {
                let seq = self.alloc_seq_mod();
                let is_null_ret = matches!(
                    &positional[0].ty,
                    Type::Func { ret, .. } if matches!(**ret, Type::Null)
                );
                if is_null_ret {
                    let elem = match &ty {
                        Type::List(item) => self.rust_type(item),
                        _ => "()".to_string(),
                    };
                    let cb = self.fresh();
                    pre.push(stmt_line(format!(
                        "let mut {cb} = {};",
                        self.callback(&positional[0])
                    )));
                    format!(
                        "{seq}::filter_map({refer}, |__x| {{ let _ = ({cb})(__x); None::<{elem}> }})"
                    )
                } else {
                    format!(
                        "{seq}::filter_map({refer}, {})",
                        self.callback(&positional[0])
                    )
                }
            }
            (Type::List(_), "find") => format!(
                "{}::find_first({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "partition") => format!(
                "{}::partition({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "rle") => format!("{}::rle({refer})", self.alloc_seq_mod()),
            (Type::List(_), "any") => format!(
                "{}::any_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "all") => format!(
                "{}::all_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "count_if") => format!(
                "{}::count_if({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "count_distinct_by") => format!(
                "{}::count_distinct_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::List(_), "to_set") => format!("{}::to_set({refer})", self.alloc_seq_mod()),
            (Type::List(_), "to_list") => format!("({place}).clone()"),
            (Type::List(elem), "join") => {
                let seq = self.alloc_seq_mod();
                let pol = self.policy_expr();
                let sep_expr = if positional.is_empty() {
                    "\"\"".to_string()
                } else {
                    format!("({}).as_str()", positional[0].place())
                };
                match elem.as_ref() {
                    Type::Str => format!("({place}).join({sep_expr})"),
                    Type::Char => {
                        format!("{seq}::join_chars_policy({refer}, {sep_expr}, {line}, {pol})")
                    }
                    _ => format!("{seq}::join_any_policy({refer}, {sep_expr}, {line}, {pol})"),
                }
            }
            // ---- словари
            (Type::Dict(_, val_ty), "get") => {
                let default_ref = if is_optional(val_ty)
                    && (positional[1].ty == Type::Null || !is_optional(&positional[1].ty))
                {
                    let d = self.fresh();
                    pre.push(stmt_line(format!(
                        "let {d} = {};",
                        self.stored(val_ty, &positional[1])
                    )));
                    format!("&{d}")
                } else {
                    arg_ref(1)
                };
                let text = format!(
                    "{}::get_or({refer}, {}, {default_ref})",
                    self.alloc_seq_mod(),
                    arg_ref(0),
                );
                return Code {
                    pre,
                    val: Val::Ref(text),
                    ty,
                    deferred_effect,
                };
            }
            (Type::Dict(key, _), "keys") => format!(
                "{place}.keys().cloned().collect::<Vec<{}>>()",
                self.rust_type(key)
            ),
            (Type::Dict(_, value), "values") => format!(
                "{place}.values().cloned().collect::<Vec<{}>>()",
                self.rust_type(value)
            ),
            (Type::Dict(..), "items") => format!("{}::dict_items({refer})", self.alloc_seq_mod()),
            (Type::Dict(..), "most_common" | "least_common") => {
                let limit = if positional.len() == 1 {
                    format!("Some({})", arg(0))
                } else {
                    "None".to_string()
                };
                self.call_seq_policy(
                    &format!("{name}_dict"),
                    &format!("{refer}, {limit}, {line}"),
                )
            }
            (Type::Dict(..), "pop") => {
                let fail_call =
                    self.fail_expr_call("UserFail", line, "\"pop: ключа нет в словаре\"");
                format!(
                    "{place}.remove({}).unwrap_or_else(|| {fail_call})",
                    arg_ref(0)
                )
            }
            (Type::Dict(..), "update") => format!(
                "{place}.extend({}.iter().map(|(k, v)| (k.clone(), v.clone())))",
                arg(0)
            ),
            // ---- множества
            (Type::Set(elem_ty), "add") => {
                format!("{place}.insert({})", self.stored(elem_ty, &positional[0]))
            }
            (Type::Set(elem_ty), "discard") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("{place}.remove({target_ref})")
            }
            (Type::Set(elem_ty), "remove") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                self.call_seq_policy("set_remove", &format!("&mut {place}, {target_ref}, {line}"))
            }
            (Type::Set(elem_ty), "count") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("{}::set_count({refer}, {target_ref})", self.alloc_seq_mod())
            }
            (Type::Set(_), "sorted") => {
                let seq = self.alloc_seq_mod();
                let reverse = named_text("reverse", "false");
                let vec_ref = format!("&{seq}::set_to_vec({refer})");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => self.call_seq_policy(
                        "sorted_by_first",
                        &format!(
                            "{vec_ref}, {}, {}, {reverse}, {line}",
                            self.callback(&key),
                            n.value()
                        ),
                    ),
                    (None, Some(n)) => self.call_seq_policy(
                        "sorted_first",
                        &format!("{vec_ref}, {}, {reverse}, {line}", n.value()),
                    ),
                    (Some(key), None) => {
                        format!(
                            "{seq}::sorted_by({vec_ref}, {}, {reverse})",
                            self.callback(&key)
                        )
                    }
                    (None, None) => format!("{seq}::sorted({vec_ref}, {reverse})"),
                }
            }
            (Type::Set(_), "map") => format!(
                "{}::set_map({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "filter") => format!(
                "{}::set_filter({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "reduce") => format!(
                "{}::set_reduce({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(1),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "fold") => format!(
                "{}::set_fold({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(0),
                self.callback(&positional[1])
            ),
            (Type::Set(_), "scan") => format!(
                "{}::set_scan({refer}, {}, {})",
                self.alloc_seq_mod(),
                arg(0),
                self.callback(&positional[1])
            ),
            (Type::Set(_), "windows") => {
                let seq = self.alloc_seq_mod();
                self.call_seq_policy(
                    "windows",
                    &format!("&{seq}::set_to_vec({refer}), {}, {line}", arg(0)),
                )
            }
            (Type::Set(_), "chunks") => {
                let seq = self.alloc_seq_mod();
                self.call_seq_policy(
                    "chunks",
                    &format!("&{seq}::set_to_vec({refer}), {}, {line}", arg(0)),
                )
            }
            (Type::Set(_), "take") => {
                let seq = self.alloc_seq_mod();
                self.call_seq_policy(
                    "take",
                    &format!("&{seq}::set_to_vec({refer}), {}, {line}", arg(0)),
                )
            }
            (Type::Set(_), "drop") => {
                let seq = self.alloc_seq_mod();
                self.call_seq_policy(
                    "drop",
                    &format!("&{seq}::set_to_vec({refer}), {}, {line}", arg(0)),
                )
            }
            (Type::Set(_), "enumerate") => {
                let seq = self.alloc_seq_mod();
                format!("{seq}::enumerate(&{seq}::set_to_vec({refer}))")
            }
            (Type::Set(_), "flat_map") => format!(
                "{}::set_flat_map({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "filter_map") => {
                let seq = self.alloc_seq_mod();
                let is_null_ret = matches!(
                    &positional[0].ty,
                    Type::Func { ret, .. } if matches!(**ret, Type::Null)
                );
                if is_null_ret {
                    let elem = match &ty {
                        Type::List(item) => self.rust_type(item),
                        _ => "()".to_string(),
                    };
                    let cb = self.fresh();
                    pre.push(stmt_line(format!(
                        "let mut {cb} = {};",
                        self.callback(&positional[0])
                    )));
                    format!(
                        "{seq}::set_filter_map({refer}, |__x| {{ let _ = ({cb})(__x); None::<{elem}> }})"
                    )
                } else {
                    format!(
                        "{seq}::set_filter_map({refer}, {})",
                        self.callback(&positional[0])
                    )
                }
            }
            (Type::Set(_), "find") => format!(
                "{}::set_find_first({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "partition") => format!(
                "{}::set_partition({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "rle") => {
                let seq = self.alloc_seq_mod();
                format!("{seq}::rle(&{seq}::set_to_vec({refer}))")
            }
            (Type::Set(_), "any") => format!(
                "{}::set_any_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "all") => format!(
                "{}::set_all_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "count_if") => format!(
                "{}::set_count_if({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "count_distinct_by") => format!(
                "{}::set_count_distinct_by({refer}, {})",
                self.alloc_seq_mod(),
                self.callback(&positional[0])
            ),
            (Type::Set(_), "to_set") => format!("({place}).clone()"),
            (Type::Set(_), "to_list") => format!("{}::set_to_vec({refer})", self.alloc_seq_mod()),
            (Type::Set(elem), "join") => {
                let seq = self.alloc_seq_mod();
                let pol = self.policy_expr();
                let sep_expr = if positional.is_empty() {
                    "\"\"".to_string()
                } else {
                    format!("({}).as_str()", positional[0].place())
                };
                match elem.as_ref() {
                    Type::Str => format!("{seq}::set_to_vec({refer}).join({sep_expr})"),
                    Type::Char => {
                        format!(
                            "{seq}::join_chars_policy(&{seq}::set_to_vec({refer}), {sep_expr}, {line}, {pol})"
                        )
                    }
                    _ => format!(
                        "{seq}::join_any_policy(&{seq}::set_to_vec({refer}), {sep_expr}, {line}, {pol})"
                    ),
                }
            }
            (Type::Str, "code") => self.call_rt_policy("code_str", &format!("{refer}, {line}")),
            (Type::Char, "code") => format!("({} as u32 as i64)", arg_of(&r)),
            (Type::Int, "chr") => self.call_rt_policy("chr", &format!("{}, {line}", arg_of(&r))),
            // ---- сетка
            (Type::Grid, "find") => format!("{place}.find({})", char_arg(&positional[0])),
            (Type::Grid, "find_all") => format!("{place}.find_all({})", char_arg(&positional[0])),
            (Type::Grid, "only") => format!("{place}.only({}, {line})", char_arg(&positional[0])),
            (Type::Grid, "get") => {
                if positional.len() == 2 {
                    format!(
                        "{{ let __p = {}; {place}.get_or(__p.0, __p.1, {}) }}",
                        arg(0),
                        char_arg(&positional[1])
                    )
                } else {
                    format!(
                        "{place}.get_or({}, {}, {})",
                        arg(0),
                        arg(1),
                        char_arg(&positional[2])
                    )
                }
            }
            (Type::Grid, "count") => format!("{place}.count({})", char_arg(&positional[0])),
            (Type::Grid, "neighbors") => {
                let diag = named_text("diag", "false");
                format!("{place}.neighbors({}, {diag})", arg(0))
            }
            (Type::Grid, "show") => format!("{place}.show()"),
            (Type::Grid, "rotate" | "flip" | "transpose") => format!("{place}.{name}()"),
            (Type::Grid, "bfs") => {
                let passable = self.passable_text(&named_code("passable"));
                let diag = named_text("diag", "false");
                format!("{place}.bfs({}, {passable}, {diag})", arg(0))
            }
            (Type::Grid, "bfs_multi") => {
                let passable = self.passable_text(&named_code("passable"));
                let diag = named_text("diag", "false");
                let starts_arg = if matches!(positional[0].ty, Type::Set(_)) {
                    format!("&aoclang::seq::set_to_vec({})", arg_ref(0))
                } else {
                    arg_ref(0)
                };
                format!("{place}.bfs_multi({starts_arg}, {passable}, {diag})")
            }
            (Type::Grid, "dijkstra") => {
                let diag = named_text("diag", "false");
                let cost_fn = match &positional[1].ty {
                    Type::Func { ret, .. } if matches!(**ret, Type::Opt(_)) => {
                        self.callback(&positional[1])
                    }
                    Type::Func { ret, .. } if matches!(**ret, Type::Null) => {
                        let cb = self.fresh();
                        pre.push(stmt_line(format!(
                            "let mut {cb} = {};",
                            self.callback(&positional[1])
                        )));
                        format!(
                            "|__a: &char, __b: &char| {{ let _ = ({cb})(__a, __b); None::<i64> }}"
                        )
                    }
                    _ => {
                        let cb = self.fresh();
                        pre.push(stmt_line(format!(
                            "let mut {cb} = {};",
                            self.callback(&positional[1])
                        )));
                        format!("|__a: &char, __b: &char| Some(({cb})(__a, __b))")
                    }
                };
                format!("{place}.dijkstra({}, {cost_fn}, {diag}, {line})", arg(0))
            }
            (Type::Grid, "path") => {
                let passable = self.passable_text(&named_code("passable"));
                let diag = named_text("diag", "false");
                format!("{place}.path({}, {}, {passable}, {diag})", arg(0), arg(1))
            }
            (Type::Grid, "regions") => {
                let diag = named_text("diag", "false");
                format!("{place}.regions({diag})")
            }
            (Type::Bits, "with_bit" | "without_bit" | "flip_bit" | "invert") => {
                format!("{place}.{name}({}, {line})", arg(0))
            }
            (Type::Bits, "get" | "contains") => format!("{place}.contains({})", arg(0)),
            (Type::Bits, "count" | "any" | "first" | "last") => {
                format!("{place}.{name}()")
            }
            (Type::Bits, "bits") => format!("{place}.bits_at({line})"),
            (Type::Bits, "overlaps") => format!("{place}.overlaps({})", arg_ref(0)),
            (Type::Bits, "max_at" | "min_at" | "sum_at") => {
                format!("{place}.{name}({}, {line})", arg_ref(0))
            }
            (Type::RectIndex, "any" | "count") => {
                let border = named_text("border", "true");
                if positional.len() == 1 {
                    format!("{place}.{name}_box({}, {border})", arg_ref(0))
                } else {
                    format!("{place}.{name}({}, {}, {border})", arg(0), arg(1))
                }
            }
            (
                Type::AABox(_) | Type::Segment(_) | Type::Ray(_) | Type::Line(_) | Type::Ball(_),
                _,
            ) => {
                let border = named_text("border", "true");
                geom::geom_method_text(&r, &place, name, &positional, &border, line)
            }
            (Type::Result(..), "is_ok" | "is_err") => format!("{place}.{name}()"),
            (Type::Result(..), "ok" | "err") => format!("({}).{name}()", r.value()),
            (Type::Result(..), "unwrap") => {
                let fail_call = self.fail_expr_call("UnwrapNull", line, "\"unwrap on Err\"");
                format!("({}).unwrap_or_else(|_| {fail_call})", r.value())
            }
            (Type::Result(ok_ty, _), "unwrap_or") => {
                format!(
                    "({}).unwrap_or({})",
                    r.value(),
                    self.stored(ok_ty, &positional[0])
                )
            }
            (Type::Result(..), "expect") => {
                let fail_call = self.fail_expr_call("UserFail", line, &arg_ref(0));
                format!("({}).unwrap_or_else(|_| {fail_call})", r.value())
            }
            (Type::Bytes, "len") => format!("({place}.len())"),
            (Type::Bytes, "is_empty") => format!("{place}.is_empty()"),
            (Type::Bytes, "as_slice" | "as_bytes") => format!("{place}.as_slice()"),
            (Type::Bytes, "append" | "push") => format!("{place}.push({})", arg(0)),
            (Type::Bytes, "clear") => format!("{place}.clear()"),
            (Type::Bytes, "to_list") => format!("{place}.clone()"),
            (Type::Bytes, "to_str" | "decode") => {
                format!("String::from_utf8_lossy(&{place}).into_owned()")
            }
            (Type::Array { .. } | Type::Slice { .. }, "len") => format!("({place}.len())"),
            (Type::Array { .. } | Type::Slice { .. }, "is_empty") => format!("{place}.is_empty()"),
            (Type::Array { .. } | Type::Slice { .. }, "contains") => {
                format!("{place}.contains({})", arg_ref(0))
            }
            (Type::Array { .. } | Type::Slice { .. }, "to_list") => format!("{place}.to_vec()"),
            (t, "div_trunc" | "rem_trunc") if t.is_signed_int() => {
                let sfx = super::rust_int_suffix(t).unwrap_or("i64");
                self.call_rt_core_bin(&format!("{name}_{sfx}"), &r.value(), &arg(0), line)
            }
            (
                t,
                "wrapping_add" | "wrapping_sub" | "wrapping_mul" | "saturating_add"
                | "saturating_sub" | "saturating_mul" | "checked_add" | "checked_sub"
                | "checked_mul",
            ) if t.is_int() => {
                format!("({}).{name}({})", r.value(), arg(0))
            }
            (t, "abs") if t.is_signed_int() => {
                if self.opts.forbid_implicit_panics {
                    format!("({}).wrapping_abs()", r.value())
                } else {
                    format!(
                        "({}).checked_abs().unwrap_or_else(|| {})",
                        r.value(),
                        self.checked_overflow_fail(line, "переполнение при взятии модуля")
                    )
                }
            }
            (Type::Ptr { .. }, "is_null") => format!("({}).is_null()", r.value()),
            (Type::Ptr { .. }, "add" | "sub" | "offset" | "wrapping_add" | "wrapping_sub") => {
                let ty = if name == "offset" { "isize" } else { "usize" };
                format!("unsafe {{ ({}).{name}(({}) as {ty}) }}", r.value(), arg(0))
            }
            (Type::Ptr { .. }, "read" | "read_unaligned" | "read_volatile") => {
                format!("unsafe {{ ({}).{name}() }}", r.value())
            }
            (Type::Ptr { .. }, "write" | "write_unaligned" | "write_volatile") => {
                format!("unsafe {{ ({}).{name}({}) }}", r.value(), arg(0))
            }
            (Type::Ptr { .. }, "cast") => format!("({}).cast()", r.value()),
            (Type::Ptr { .. }, "as_ref") => {
                format!("unsafe {{ ({}).as_ref().cloned() }}", r.value())
            }
            (Type::NonNull(_), "as_ptr") => format!("({}).as_ptr()", r.value()),
            (Type::NonNull(_), "as_ref") => {
                format!("unsafe {{ ({}).as_ref().clone() }}", r.value())
            }
            (Type::NonNull(_), "as_mut") => {
                format!("unsafe {{ ({}).as_mut().clone() }}", r.value())
            }
            (Type::NonNull(_), "cast") => format!("({}).cast()", r.value()),
            (Type::CStr, "to_str") => format!("({}).to_str()", r.value()),
            (Type::CStr, "to_string_lossy") => {
                format!("({}).to_string_lossy().into_owned()", r.value())
            }
            (Type::CStr, "as_ptr" | "to_bytes" | "to_bytes_with_nul") => {
                format!("({}).{name}()", r.value())
            }
            (Type::CString, "as_ptr" | "into_raw" | "as_c_str") => {
                format!("({}).{name}()", r.value())
            }
            (Type::ForeignRust { .. }, _) => {
                let args_joined = positional
                    .iter()
                    .map(|p| p.value())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({place}).{name}({args_joined})")
            }
            _ => unreachable!("метод «{name}» проверен выводом типов"),
        };
        if !taken.is_empty() {
            let returns_value = ty != Type::Unit;
            let mut block = String::from("{\n");
            let inner = INDENT.repeat(self.indent + 1);
            if returns_value {
                let _ = writeln!(block, "{inner}let result = {text};");
            } else {
                let _ = writeln!(block, "{inner}{text};");
            }
            for (field, copy) in &taken {
                let _ = writeln!(block, "{inner}{field} = {copy};");
            }
            if returns_value {
                let _ = writeln!(block, "{inner}result");
            }
            let _ = write!(block, "{}}}", INDENT.repeat(self.indent));
            return self.result(block, ty, pre);
        }
        self.result(text, ty, pre)
    }

    // ---------------------------------------------------------------- встроенные функции

    pub(super) fn collection_builtin(
        &mut self,
        expr: &Expr,
        name: &str,
        args: &[Arg],
    ) -> Option<Code> {
        let line = expr.line;
        let ty = self.ty(expr);
        if matches!(name, "astar" | "dijkstra_path") {
            return Some(self.emit_weighted_search(expr, name, args, false));
        }
        let mutating = matches!(
            name,
            "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
        );
        let cb_mut_ctx = self.inline_args_need_mut_ctx(args);
        let mut raw = Vec::with_capacity(args.len());
        let mut keep_place = Vec::with_capacity(args.len());
        let mut first_pos_seen = false;
        for arg in args {
            let is_target = mutating && arg.name.is_none() && !first_pos_seen;
            if arg.name.is_none() {
                first_pos_seen = true;
            }
            let code = if is_target {
                self.expr_mut(&arg.value)
            } else {
                let code = self.expr(&arg.value);
                let should_snapshot = !self.is_inline_lambda(&arg.value)
                    && (mutating
                        || (cb_mut_ctx && self.touches_common_place(&code))
                        || self.inline_args_mutate_var(args, &arg.value));
                if should_snapshot {
                    self.snapshot(code)
                } else {
                    code
                }
            };
            raw.push(code);
            keep_place.push(is_target);
        }
        let (mut pre, materialized) = self.materialize_except(raw, &keep_place);
        if materialized.iter().any(|c| c.ty == Type::Never) {
            return Some(self.never_code_from(pre, &materialized, ty));
        }
        let mut codes = Vec::new();
        let mut pos_exprs: Vec<&Expr> = Vec::new();
        let mut key: Option<Code> = None;
        let mut first: Option<Code> = None;
        let mut reverse = "false".to_string();
        let mut dir = format!("{}::DIR_LEFT", self.alloc_seq_mod());
        let mut dir_code: Option<Code> = None;
        let mut through_code: Option<Code> = None;
        let mut wild_code: Option<Code> = None;
        let mut fill_code: Option<Code> = None;
        let mut border = "true".to_string();
        for (arg, code) in args.iter().zip(materialized) {
            match arg.name.as_deref() {
                None => {
                    pos_exprs.push(&arg.value);
                    codes.push(code);
                }
                Some("key") => key = Some(code),
                Some("reverse") => reverse = code.value(),
                Some("first") => first = Some(code),
                Some("dir") => {
                    if name == "Line" {
                        dir_code = Some(code);
                    } else {
                        dir = code.value();
                    }
                }
                Some("through") => through_code = Some(code),
                Some("wild") => wild_code = Some(code),
                Some("fill") => fill_code = Some(code),
                Some("border") => border = code.value(),
                _ => {}
            }
        }
        let element = |index: usize| -> Type {
            match &codes[index].ty {
                Type::List(item) | Type::Set(item) => (**item).clone(),
                other => other.clone(),
            }
        };
        // суффикс помощника по типу элемента
        let suffix = |index: usize| -> &'static str {
            match element(index) {
                Type::Float => "float",
                _ => "int",
            }
        };
        let value = |index: usize| codes[index].value();
        let refer = |index: usize| codes[index].refer();
        let seq = self.alloc_seq_mod();
        let slice_ref = |index: usize| -> String {
            match &codes[index].ty {
                Type::Set(_) => format!("&{seq}::set_to_vec({})", codes[index].refer()),
                _ => codes[index].refer(),
            }
        };
        let text = match name {
            "len" => match &codes[0].ty {
                Type::Grid => {
                    if is_frozen(&codes[0]) && !codes[0].deferred_effect {
                        format!("(({}.w * {}.h) as i64)", codes[0].place(), codes[0].place())
                    } else {
                        let tmp = self.fresh();
                        pre.push(stmt_line(format!("let {tmp} = {};", codes[0].value())));
                        format!("(({tmp}.w * {tmp}.h) as i64)")
                    }
                }
                Type::Bits => format!("{}.count()", codes[0].place()),
                Type::AABox(_) => format!("{}.cells({line})", codes[0].place()),
                Type::Str | Type::StrSlice => {
                    format!("({}.chars().count() as i64)", codes[0].place())
                }
                _ => format!("({}.len() as i64)", codes[0].place()),
            },
            "sum" => {
                let elem_ty = element(0);
                let is_set = matches!(&codes[0].ty, Type::Set(_));
                if elem_ty == Type::Bool {
                    if is_set {
                        format!("{seq}::sum_set_bool({})", refer(0))
                    } else {
                        format!("{seq}::sum_bool({})", refer(0))
                    }
                } else if elem_ty == Type::Float {
                    format!("{seq}::sum_float({})", refer(0))
                } else if elem_ty == Type::F32 {
                    format!("({}).iter().copied().sum::<f32>()", codes[0].place())
                } else if elem_ty == Type::Int
                    && self.opts.overflow != crate::OverflowPolicy::Checked
                {
                    if is_set {
                        format!("{seq}::sum_set_int({})", refer(0))
                    } else {
                        format!("{seq}::sum_int({})", refer(0))
                    }
                } else if elem_ty.is_int() {
                    let rs_ty = self.rust_type(&elem_ty);
                    match self.opts.overflow {
                        crate::OverflowPolicy::Checked => {
                            let fail = self.checked_overflow_fail(line, "переполнение в sum");
                            format!(
                                "({}).iter().copied().try_fold(0 as {rs_ty}, |__acc, __x| __acc.checked_add(__x)).unwrap_or_else(|| {fail})",
                                codes[0].place()
                            )
                        }
                        crate::OverflowPolicy::Wrapping => format!(
                            "({}).iter().copied().fold(0 as {rs_ty}, |__acc, __x| __acc.wrapping_add(__x))",
                            codes[0].place()
                        ),
                        crate::OverflowPolicy::Saturating => format!(
                            "({}).iter().copied().fold(0 as {rs_ty}, |__acc, __x| __acc.saturating_add(__x))",
                            codes[0].place()
                        ),
                        crate::OverflowPolicy::CargoDefault => {
                            format!("({}).iter().copied().sum::<{rs_ty}>()", codes[0].place())
                        }
                    }
                } else if is_set {
                    format!("{seq}::sum_set_int({})", refer(0))
                } else {
                    format!("{seq}::sum_{}({})", suffix(0), refer(0))
                }
            }
            "prod" => {
                let elem_ty = element(0);
                let is_set = matches!(&codes[0].ty, Type::Set(_));
                if elem_ty == Type::Float {
                    format!("{seq}::prod_float({})", refer(0))
                } else if elem_ty == Type::F32 {
                    format!("({}).iter().copied().product::<f32>()", codes[0].place())
                } else if elem_ty == Type::Int
                    && self.opts.overflow != crate::OverflowPolicy::Checked
                {
                    if is_set {
                        format!("{seq}::prod_set_int({})", refer(0))
                    } else {
                        format!("{seq}::prod_int({})", refer(0))
                    }
                } else if elem_ty.is_int() {
                    let rs_ty = self.rust_type(&elem_ty);
                    match self.opts.overflow {
                        crate::OverflowPolicy::Checked => {
                            let fail = self.checked_overflow_fail(line, "переполнение в prod");
                            format!(
                                "({}).iter().copied().try_fold(1 as {rs_ty}, |__acc, __x| __acc.checked_mul(__x)).unwrap_or_else(|| {fail})",
                                codes[0].place()
                            )
                        }
                        crate::OverflowPolicy::Wrapping => format!(
                            "({}).iter().copied().fold(1 as {rs_ty}, |__acc, __x| __acc.wrapping_mul(__x))",
                            codes[0].place()
                        ),
                        crate::OverflowPolicy::Saturating => format!(
                            "({}).iter().copied().fold(1 as {rs_ty}, |__acc, __x| __acc.saturating_mul(__x))",
                            codes[0].place()
                        ),
                        crate::OverflowPolicy::CargoDefault => {
                            format!(
                                "({}).iter().copied().product::<{rs_ty}>()",
                                codes[0].place()
                            )
                        }
                    }
                } else if is_set {
                    format!("{seq}::prod_set_int({})", refer(0))
                } else {
                    format!("{seq}::prod_{}({})", suffix(0), refer(0))
                }
            }
            "mean" => {
                let elem_ty = element(0);
                if matches!(elem_ty, Type::Float | Type::Int) {
                    self.call_seq_policy(
                        &format!("mean_{}", suffix(0)),
                        &format!("{}, {line}", slice_ref(0)),
                    )
                } else {
                    let empty_fail = self.user_fail_call(line, "среднее пустого списка");
                    format!(
                        "{{ let __xs = {}; if __xs.is_empty() {{ {empty_fail} }} __xs.iter().map(|&__x| __x as f64).sum::<f64>() / (__xs.len() as f64) }}",
                        refer(0)
                    )
                }
            }
            "median" => {
                let elem_ty = element(0);
                if elem_ty == Type::Float {
                    self.call_seq_policy("median_float", &format!("{}, {line}", slice_ref(0)))
                } else if elem_ty == Type::Int {
                    self.call_seq_policy("median", &format!("{}, {line}", slice_ref(0)))
                } else if elem_ty == Type::F32 {
                    let empty_fail = self.user_fail_call(line, "медиана пустого списка");
                    format!(
                        "{{ let mut __xs = ({}).clone(); if __xs.is_empty() {{ {empty_fail} }} __xs.sort_by(f32::total_cmp); let __n = __xs.len(); if __n % 2 == 1 {{ __xs[__n / 2] }} else {{ (__xs[__n / 2 - 1] + __xs[__n / 2]) / 2.0f32 }} }}",
                        codes[0].place()
                    )
                } else {
                    let empty_fail = self.user_fail_call(line, "медиана пустого списка");
                    let iter_src = if matches!(&codes[0].ty, Type::Set(_)) {
                        format!("{}.iter().copied().collect::<Vec<_>>()", codes[0].place())
                    } else {
                        format!("({}).clone()", codes[0].place())
                    };
                    format!(
                        "{{ let mut __xs = {iter_src}; if __xs.is_empty() {{ {empty_fail} }} __xs.sort(); __xs[(__xs.len() - 1) / 2] }}"
                    )
                }
            }
            "cumsum" => {
                let elem_ty = element(0);
                if elem_ty == Type::Float {
                    format!("{seq}::cumsum_float({})", slice_ref(0))
                } else if elem_ty == Type::F32 {
                    format!(
                        "{{ let mut __acc = 0.0f32; ({}).iter().copied().map(|__x| {{ __acc += __x; __acc }}).collect::<Vec<f32>>() }}",
                        codes[0].place()
                    )
                } else if elem_ty == Type::Int
                    && self.opts.overflow != crate::OverflowPolicy::Checked
                {
                    format!("{seq}::cumsum_int({})", slice_ref(0))
                } else if elem_ty.is_int() {
                    let rs_ty = self.rust_type(&elem_ty);
                    let step = match self.opts.overflow {
                        crate::OverflowPolicy::Checked => format!(
                            "__acc.checked_add(__x).unwrap_or_else(|| {})",
                            self.checked_overflow_fail(line, "переполнение в cumsum")
                        ),
                        crate::OverflowPolicy::Wrapping => "__acc.wrapping_add(__x)".to_string(),
                        crate::OverflowPolicy::Saturating => {
                            "__acc.saturating_add(__x)".to_string()
                        }
                        crate::OverflowPolicy::CargoDefault => "(__acc + __x)".to_string(),
                    };
                    format!(
                        "{{ let mut __acc: {rs_ty} = 0 as {rs_ty}; ({}).iter().copied().map(|__x| {{ __acc = {step}; __acc }}).collect::<Vec<{rs_ty}>>() }}",
                        codes[0].place()
                    )
                } else {
                    format!("{seq}::cumsum_{}({})", suffix(0), slice_ref(0))
                }
            }
            "diff" => {
                let elem_ty = element(0);
                if elem_ty == Type::Float {
                    format!("{seq}::diff_float({})", slice_ref(0))
                } else if elem_ty == Type::F32 {
                    format!(
                        "({}).windows(2).map(|__w| __w[1] - __w[0]).collect::<Vec<f32>>()",
                        slice_ref(0)
                    )
                } else if elem_ty == Type::Int
                    && self.opts.overflow != crate::OverflowPolicy::Checked
                {
                    format!("{seq}::diff_int({})", slice_ref(0))
                } else if elem_ty.is_int() {
                    let rs_ty = self.rust_type(&elem_ty);
                    let sub = match self.opts.overflow {
                        crate::OverflowPolicy::Checked => format!(
                            "__w[1].checked_sub(__w[0]).unwrap_or_else(|| {})",
                            self.checked_overflow_fail(line, "переполнение в diff")
                        ),
                        crate::OverflowPolicy::Wrapping => {
                            "__w[1].wrapping_sub(__w[0])".to_string()
                        }
                        crate::OverflowPolicy::Saturating => {
                            "__w[1].saturating_sub(__w[0])".to_string()
                        }
                        crate::OverflowPolicy::CargoDefault => "(__w[1] - __w[0])".to_string(),
                    };
                    format!(
                        "({}).windows(2).map(|__w| {sub}).collect::<Vec<{rs_ty}>>()",
                        slice_ref(0)
                    )
                } else {
                    format!("{seq}::diff_{}({})", suffix(0), slice_ref(0))
                }
            }
            "find" => format!("{seq}::find({})", refer(0)),
            "all" | "any" => format!("({}).iter().{name}(|b| *b)", codes[0].place()),
            "sorted" => match (&key, &first) {
                (Some(key), Some(n)) => self.call_seq_policy(
                    "sorted_by_first",
                    &format!(
                        "{}, {}, {}, {reverse}, {line}",
                        slice_ref(0),
                        self.callback(key),
                        n.value()
                    ),
                ),
                (None, Some(n)) => self.call_seq_policy(
                    "sorted_first",
                    &format!("{}, {}, {reverse}, {line}", slice_ref(0), n.value()),
                ),
                (Some(key), None) => format!(
                    "{seq}::sorted_by({}, {}, {reverse})",
                    slice_ref(0),
                    self.callback(key)
                ),
                (None, None) => format!("{seq}::sorted({}, {reverse})", slice_ref(0)),
            },
            "sorted!" => {
                let mut taken: Vec<(String, String)> = Vec::new();
                let common_prefix = if self.building_common {
                    "c.c_"
                } else {
                    "__ctx.c_"
                };
                let mut place0 = match &codes[0].val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => codes[0].place(),
                };
                if cb_mut_ctx && place0.contains(common_prefix) {
                    let (lines, local) = self.take_common(&place0, common_prefix, &mut taken);
                    pre.extend(lines);
                    place0 = local;
                }
                let call = match (&key, &first) {
                    (Some(key), Some(n)) => self.call_seq_policy(
                        "sort_by_first",
                        &format!(
                            "&mut {place0}, {}, {}, {reverse}, {line}",
                            self.callback(key),
                            n.value()
                        ),
                    ),
                    (None, Some(n)) => self.call_seq_policy(
                        "sort_first",
                        &format!("&mut {place0}, {}, {reverse}, {line}", n.value()),
                    ),
                    (Some(key), None) => format!(
                        "{seq}::sort_by(&mut {place0}, {}, {reverse})",
                        self.callback(key)
                    ),
                    (None, None) => format!("{seq}::sort(&mut {place0}, {reverse})"),
                };
                if taken.is_empty() {
                    call
                } else {
                    let mut block = String::from("{\n");
                    let inner = INDENT.repeat(self.indent + 1);
                    let _ = writeln!(block, "{inner}{call};");
                    for (field, copy) in &taken {
                        let _ = writeln!(block, "{inner}{field} = {copy};");
                    }
                    let _ = write!(block, "{}}}", INDENT.repeat(self.indent));
                    block
                }
            }
            "reversed" => match &codes[0].ty {
                Type::Str => format!("{}.chars().rev().collect::<String>()", codes[0].place()),
                Type::Set(_) => format!(
                    "({}).iter().rev().cloned().collect::<Vec<_>>()",
                    codes[0].place()
                ),
                _ => format!("{seq}::reversed({})", refer(0)),
            },
            "repeat_to" => match &codes[0].ty {
                Type::Str => self.call_seq_policy(
                    "repeat_to_str",
                    &format!("{}, {}, {line}", refer(0), value(1)),
                ),
                _ => self.call_seq_policy(
                    "repeat_to_list",
                    &format!("{}, {}, {line}", refer(0), value(1)),
                ),
            },
            "period_len" => match &codes[0].ty {
                Type::Str => {
                    let wild = opt_char_arg(wild_code.as_ref());
                    format!("{seq}::period_len_str({}, {wild})", refer(0))
                }
                Type::List(elem_ty) => {
                    let wild = self.opt_elem_arg(wild_code.as_ref(), elem_ty);
                    format!("{seq}::period_len_list({}, {wild})", refer(0))
                }
                _ => unreachable!("period_len у списка или строки"),
            },
            "period" => match &codes[0].ty {
                Type::Str => {
                    let wild = opt_char_arg(wild_code.as_ref());
                    let fill = opt_char_arg(fill_code.as_ref());
                    format!("{seq}::period_str({}, {wild}, {fill})", refer(0))
                }
                Type::List(elem_ty) => {
                    let wild = self.opt_elem_arg(wild_code.as_ref(), elem_ty);
                    let fill = self.opt_elem_arg(fill_code.as_ref(), elem_ty);
                    format!("{seq}::period_list({}, {wild}, {fill})", refer(0))
                }
                _ => unreachable!("period у списка или строки"),
            },
            "rotate" | "roll" => match &codes[0].ty {
                Type::Str => self.call_seq_policy(
                    "rotate_str",
                    &format!("{}, {}, {dir}, {line}", refer(0), value(1)),
                ),
                _ => self.call_seq_policy(
                    "rotate_list",
                    &format!("{}, {}, {dir}, {line}", refer(0), value(1)),
                ),
            },
            "rotate!" | "roll!" => {
                let place0 = match &codes[0].val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => codes[0].place(),
                };
                match &codes[0].ty {
                    Type::Str => self.call_seq_policy(
                        "rotate_str_mut",
                        &format!("&mut {place0}, {}, {dir}, {line}", value(1)),
                    ),
                    _ => self.call_seq_policy(
                        "rotate_list_mut",
                        &format!("&mut {place0}, {}, {dir}, {line}", value(1)),
                    ),
                }
            }
            "rotate_to" | "roll_to" => match &codes[0].ty {
                Type::Str => self.call_seq_policy(
                    "rotate_to_str",
                    &format!("{}, {}, {dir}, {line}", refer(0), char_arg(&codes[1])),
                ),
                Type::List(elem_ty) => {
                    let target_ref = if is_optional(elem_ty)
                        && (codes[1].ty == Type::Null || !is_optional(&codes[1].ty))
                    {
                        format!("&({})", self.stored(elem_ty, &codes[1]))
                    } else {
                        refer(1)
                    };
                    self.call_seq_policy(
                        "rotate_to_list",
                        &format!("{}, {target_ref}, {dir}, {line}", refer(0)),
                    )
                }
                _ => self.call_seq_policy(
                    "rotate_to_list",
                    &format!("{}, {}, {dir}, {line}", refer(0), refer(1)),
                ),
            },
            "rotate_to!" | "roll_to!" => {
                let place0 = match &codes[0].val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => codes[0].place(),
                };
                match &codes[0].ty {
                    Type::Str => self.call_seq_policy(
                        "rotate_to_str_mut",
                        &format!("&mut {place0}, {}, {dir}, {line}", char_arg(&codes[1])),
                    ),
                    Type::List(elem_ty) => {
                        let target_ref = if is_optional(elem_ty)
                            && (codes[1].ty == Type::Null || !is_optional(&codes[1].ty))
                        {
                            format!("&({})", self.stored(elem_ty, &codes[1]))
                        } else {
                            refer(1)
                        };
                        self.call_seq_policy(
                            "rotate_to_list_mut",
                            &format!("&mut {place0}, {target_ref}, {dir}, {line}"),
                        )
                    }
                    _ => self.call_seq_policy(
                        "rotate_to_list_mut",
                        &format!("&mut {place0}, {}, {dir}, {line}", refer(1)),
                    ),
                }
            }
            "zip" => {
                let count = codes.len();
                let refs = (0..count).map(slice_ref).collect::<Vec<_>>();
                format!("{seq}::zip{count}({})", refs.join(", "))
            }
            "pairs" => format!("{seq}::pairs({})", slice_ref(0)),
            "triples" => format!("{seq}::triples({})", slice_ref(0)),
            "windows" => self.call_seq_policy(
                "windows",
                &format!("{}, {}, {line}", slice_ref(0), value(1)),
            ),
            "chunks" => {
                self.call_seq_policy("chunks", &format!("{}, {}, {line}", slice_ref(0), value(1)))
            }
            "take" => {
                self.call_seq_policy("take", &format!("{}, {}, {line}", slice_ref(0), value(1)))
            }
            "drop" => {
                self.call_seq_policy("drop", &format!("{}, {}, {line}", slice_ref(0), value(1)))
            }
            "enumerate" => format!("{seq}::enumerate({})", slice_ref(0)),
            "rle" => format!("{seq}::rle({})", slice_ref(0)),
            "count" => match (&codes[0].ty, codes.len()) {
                (Type::Set(_), 1) => format!("{seq}::sum_set_bool({})", refer(0)),
                (Type::Set(_), _) => {
                    format!(
                        "{seq}::set_count_if({}, {})",
                        refer(0),
                        self.callback(&codes[1])
                    )
                }
                (_, 1) => format!("{seq}::sum_bool({})", refer(0)),
                _ => format!(
                    "{seq}::count_if({}, {})",
                    refer(0),
                    self.callback(&codes[1])
                ),
            },
            "most_common" | "least_common" => {
                let limit = if codes.len() == 2 {
                    format!("Some({})", value(1))
                } else {
                    "None".to_string()
                };
                match &codes[0].ty {
                    Type::Dict(..) => self.call_seq_policy(
                        &format!("{name}_dict"),
                        &format!("{}, {limit}, {line}", refer(0)),
                    ),
                    _ => self.call_seq_policy(
                        &format!("{name}_list"),
                        &format!("{}, {limit}, {line}", slice_ref(0)),
                    ),
                }
            }
            "count_by" => format!("{seq}::count_by({})", slice_ref(0)),
            "group_by" => format!(
                "{seq}::group_by({}, {})",
                slice_ref(0),
                self.callback(&codes[1])
            ),
            "unique" => format!("{seq}::unique({})", slice_ref(0)),
            "transpose" => self.call_seq_policy("transpose", &format!("{}, {line}", refer(0))),
            "flatten" => match &codes[0].ty {
                Type::List(inner) if matches!(**inner, Type::List(_)) => {
                    format!("({}).concat()", codes[0].place())
                }
                _ => format!("{seq}::flatten_iter({})", slice_ref(0)),
            },
            "repeat" if codes.len() == 3 => format!(
                "aoclang::sim::repeat({}, {}, {})",
                value(0),
                self.callback(&codes[1]),
                value(2)
            ),
            "repeat" => {
                self.call_seq_policy("repeat_at", &format!("{}, {}, {line}", refer(0), value(1)))
            }
            "set" => {
                if codes.is_empty() {
                    let elem_ty = match &ty {
                        Type::Set(item) => self.rust_type(item),
                        _ => "()".to_string(),
                    };
                    format!("{}::BTreeSet::<{elem_ty}>::new()", self.collections_mod())
                } else if matches!(codes[0].ty, Type::Set(_)) {
                    format!("({}).clone()", codes[0].place())
                } else {
                    format!("{seq}::to_set({})", refer(0))
                }
            }
            "list" => {
                if codes.is_empty() {
                    let elem_ty = match &ty {
                        Type::List(item) => self.rust_type(item),
                        _ => "()".to_string(),
                    };
                    format!("Vec::<{elem_ty}>::new()")
                } else {
                    match &codes[0].ty {
                        Type::Str => {
                            format!("({}).chars().collect::<Vec<char>>()", codes[0].place())
                        }
                        Type::Set(_) => format!("{seq}::set_to_vec({})", refer(0)),
                        _ => format!("({}).clone()", codes[0].place()),
                    }
                }
            }
            // ---- комбинаторика
            "permutations" => {
                if codes.len() == 1 {
                    format!("aoclang::comb::permutations_at({}, {line})", slice_ref(0))
                } else {
                    format!(
                        "aoclang::comb::permutations_k({}, {}, {line})",
                        slice_ref(0),
                        value(1)
                    )
                }
            }
            "combinations" => format!(
                "aoclang::comb::combinations({}, {}, {line})",
                slice_ref(0),
                value(1)
            ),
            "comb_rep" => format!(
                "aoclang::comb::comb_rep({}, {}, {line})",
                slice_ref(0),
                value(1)
            ),
            "product" => {
                if codes.len() == 2 {
                    format!(
                        "aoclang::comb::product2_at({}, {}, {line})",
                        slice_ref(0),
                        slice_ref(1)
                    )
                } else {
                    format!(
                        "aoclang::comb::product3_at({}, {}, {}, {line})",
                        slice_ref(0),
                        slice_ref(1),
                        slice_ref(2)
                    )
                }
            }
            "choices" => format!(
                "aoclang::comb::choices({}, {}, {line})",
                slice_ref(0),
                value(1)
            ),
            "subsets" => format!("aoclang::comb::subsets({}, {line})", slice_ref(0)),
            "all_pairs" => format!("aoclang::comb::all_pairs_at({}, {line})", slice_ref(0)),
            "choose" => format!("aoclang::comb::choose({}, {}, {line})", value(0), value(1)),
            "factorial" => format!("aoclang::comb::factorial({}, {line})", value(0)),
            // ---- математика и направления
            _ if crate::math::lookup(name).is_some() => {
                let f = crate::math::resolve(name, codes.len()).unwrap();
                if f.arity == 1 {
                    self.math_text(f.name, &codes[0], line)
                } else {
                    f.emit(&codes.iter().map(Code::value).collect::<Vec<_>>())
                }
            }
            "sign" | "sqrt" | "floor" | "ceil" | "round" => self.math_text(name, &codes[0], line),
            "mod_pow" => self.call_seq_policy(
                "mod_pow",
                &format!("{}, {}, {}, {line}", value(0), value(1), value(2)),
            ),
            "mod_inv" => format!("{seq}::mod_inv({}, {})", value(0), value(1)),
            "digits" => {
                let base = if codes.len() == 2 {
                    value(1)
                } else {
                    "10i64".to_string()
                };
                self.call_seq_policy("digits", &format!("{}, {base}, {line}", value(0)))
            }
            "from_digits" => {
                let base = if codes.len() == 2 {
                    value(1)
                } else {
                    "10i64".to_string()
                };
                self.call_seq_policy("from_digits", &format!("{}, {base}, {line}", refer(0)))
            }
            "isqrt" => self.call_seq_policy("isqrt", &format!("{}, {line}", value(0))),
            "divisors" => self.call_seq_policy("divisors", &format!("{}, {line}", value(0))),
            "divmod" => {
                if self.is_standalone_core() && !self.opts.alloc {
                    let pol = self.runtime_policy_expr();
                    let da = self.fresh();
                    let db = self.fresh();
                    pre.push(stmt_line(format!(
                        "let ({da}, {db}) = ({}, {});",
                        value(0),
                        value(1)
                    )));
                    format!(
                        "(aoclang_rt_core::idiv_policy({da}, {db}, {line}, {pol}), aoclang_rt_core::imod_policy({da}, {db}, {line}, {pol}))"
                    )
                } else {
                    self.call_seq_policy("divmod", &format!("{}, {}, {line}", value(0), value(1)))
                }
            }
            "clamp" => {
                if ty == Type::F32 {
                    let fail_bounds =
                        self.user_fail_call(line, "clamp: нижняя граница больше верхней");
                    let fail_nan = self.user_fail_call(line, "clamp: границы не могут быть NaN");
                    format!(
                        "{{ let (__cx, __clo, __chi): (f32, f32, f32) = ({}, {}, {}); if __clo > __chi {{ {fail_bounds} }} if __clo.is_nan() || __chi.is_nan() {{ {fail_nan} }} if __cx < __clo {{ __clo }} else if __cx > __chi {{ __chi }} else {{ __cx }} }}",
                        value(0),
                        value(1),
                        value(2)
                    )
                } else if ty != Type::Int && ty != Type::Float && ty.is_int() {
                    let rs_ty = self.rust_type(&ty);
                    let fail_bounds =
                        self.user_fail_call(line, "clamp: нижняя граница больше верхней");
                    format!(
                        "{{ let (__cx, __clo, __chi): ({rs_ty}, {rs_ty}, {rs_ty}) = ({}, {}, {}); if __clo > __chi {{ {fail_bounds} }} __cx.clamp(__clo, __chi) }}",
                        value(0),
                        value(1),
                        value(2)
                    )
                } else if self.is_standalone_core() && !self.opts.alloc {
                    let fail_bounds =
                        self.user_fail_call(line, "clamp: нижняя граница больше верхней");
                    if ty == Type::Float {
                        let fail_nan =
                            self.user_fail_call(line, "clamp: границы не могут быть NaN");
                        format!(
                            "{{ let (__cx, __clo, __chi): (f64, f64, f64) = ({}, {}, {}); if __clo > __chi {{ {fail_bounds} }} if __clo.is_nan() || __chi.is_nan() {{ {fail_nan} }} if __cx < __clo {{ __clo }} else if __cx > __chi {{ __chi }} else {{ __cx }} }}",
                            value(0),
                            value(1),
                            value(2)
                        )
                    } else {
                        format!(
                            "{{ let (__cx, __clo, __chi) = ({}, {}, {}); if __clo > __chi {{ {fail_bounds} }} __cx.clamp(__clo, __chi) }}",
                            value(0),
                            value(1),
                            value(2)
                        )
                    }
                } else {
                    let helper = if ty == Type::Float {
                        "clamp_float"
                    } else {
                        "clamp_int"
                    };
                    self.call_seq_policy(
                        helper,
                        &format!("{}, {}, {}, {line}", value(0), value(1), value(2)),
                    )
                }
            }
            "shoelace" => format!("{seq}::shoelace({})", refer(0)),
            "shoelace2" => format!("{seq}::shoelace2_at({}, {line})", refer(0)),
            "turn_left" | "turn_right" | "turn_back" => {
                format!("aoclang::grid::{name}({})", value(0))
            }
            "manhattan" => {
                let helper = match &codes[0].ty {
                    Type::Tuple(items) if items.len() == 3 => "manhattan3_at",
                    _ => "manhattan2_at",
                };
                format!(
                    "aoclang::grid::{helper}({}, {}, {line})",
                    value(0),
                    value(1)
                )
            }
            // ---- сетка и графы
            "Grid" => match &codes[0].ty {
                Type::Str => format!("aoclang::Grid::from_text({}, {line})", refer(0)),
                _ => format!("aoclang::Grid::from_lines({}, {line})", refer(0)),
            },
            "Bits" => {
                if codes.is_empty() {
                    "aoclang::Bits::ZERO".to_string()
                } else {
                    match &codes[0].ty {
                        Type::Set(_) => format!("aoclang::Bits::from_set({}, {line})", refer(0)),
                        _ => format!("aoclang::Bits::from_slice({}, {line})", refer(0)),
                    }
                }
            }
            "RectIndex" => match &codes[0].ty {
                Type::Set(_) => format!("aoclang::RectIndex::from_set({})", refer(0)),
                _ => format!("aoclang::RectIndex::from_slice({})", refer(0)),
            },
            "in_rect" | "count_in_rect" => {
                let is_count = name == "count_in_rect";
                let by_box = codes.len() == 2;
                match &codes[0].ty {
                    Type::Tuple(_) => {
                        if by_box {
                            let helper = if is_count {
                                "count_in_rect_point_box"
                            } else {
                                "in_rect_point_box"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {border})",
                                value(0),
                                refer(1)
                            )
                        } else {
                            let helper = if is_count {
                                "count_in_rect_point"
                            } else {
                                "in_rect_point"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {}, {border})",
                                value(0),
                                value(1),
                                value(2)
                            )
                        }
                    }
                    Type::RectIndex => {
                        if by_box {
                            let method = if is_count { "count_box" } else { "any_box" };
                            format!("{}.{method}({}, {border})", codes[0].place(), refer(1))
                        } else {
                            let method = if is_count { "count" } else { "any" };
                            format!(
                                "{}.{method}({}, {}, {border})",
                                codes[0].place(),
                                value(1),
                                value(2)
                            )
                        }
                    }
                    Type::Set(_) => {
                        if let Some(cache) = self.loop_rect_cache(pos_exprs[0]) {
                            if by_box {
                                let method = if is_count {
                                    "count_set_box"
                                } else {
                                    "any_set_box"
                                };
                                format!("{cache}.{method}({}, {}, {border})", refer(0), refer(1))
                            } else {
                                let method = if is_count { "count_set" } else { "any_set" };
                                format!(
                                    "{cache}.{method}({}, {}, {}, {border})",
                                    refer(0),
                                    value(1),
                                    value(2)
                                )
                            }
                        } else if by_box {
                            let helper = if is_count {
                                "count_in_rect_set_box"
                            } else {
                                "in_rect_set_box"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {border})",
                                refer(0),
                                refer(1)
                            )
                        } else {
                            let helper = if is_count {
                                "count_in_rect_set"
                            } else {
                                "in_rect_set"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {}, {border})",
                                refer(0),
                                value(1),
                                value(2)
                            )
                        }
                    }
                    _ => {
                        if let Some(cache) = self.loop_rect_cache(pos_exprs[0]) {
                            if by_box {
                                let method = if is_count {
                                    "count_slice_box"
                                } else {
                                    "any_slice_box"
                                };
                                format!("{cache}.{method}({}, {}, {border})", refer(0), refer(1))
                            } else {
                                let method = if is_count { "count_slice" } else { "any_slice" };
                                format!(
                                    "{cache}.{method}({}, {}, {}, {border})",
                                    refer(0),
                                    value(1),
                                    value(2)
                                )
                            }
                        } else if by_box {
                            let helper = if is_count {
                                "count_in_rect_slice_box"
                            } else {
                                "in_rect_slice_box"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {border})",
                                refer(0),
                                refer(1)
                            )
                        } else {
                            let helper = if is_count {
                                "count_in_rect_slice"
                            } else {
                                "in_rect_slice"
                            };
                            format!(
                                "aoclang::rt::{helper}({}, {}, {}, {border})",
                                refer(0),
                                value(1),
                                value(2)
                            )
                        }
                    }
                }
            }
            "bfs" => format!(
                "aoclang::algo::bfs({}, {})",
                value(0),
                self.callback(&codes[1])
            ),
            "bfs_multi" => format!(
                "aoclang::algo::bfs_multi({}, {})",
                slice_ref(0),
                self.callback(&codes[1])
            ),
            "dfs" => format!(
                "aoclang::algo::dfs({}, {})",
                value(0),
                self.callback(&codes[1])
            ),
            "dijkstra" => format!(
                "aoclang::algo::dijkstra_at({}, {}, {line})",
                value(0),
                self.callback(&codes[1])
            ),
            "path" => {
                if matches!(codes[1].ty, Type::Func { .. }) {
                    format!(
                        "aoclang::algo::path_by({}, {}, {})",
                        value(0),
                        self.callback(&codes[1]),
                        self.callback(&codes[2])
                    )
                } else {
                    format!(
                        "aoclang::algo::path({}, {}, {})",
                        value(0),
                        value(1),
                        self.callback(&codes[2])
                    )
                }
            }
            "dijkstra_best" => {
                let goal_fn = if matches!(codes[1].ty, Type::Func { .. }) {
                    self.callback(&codes[1])
                } else {
                    let g = self.fresh();
                    pre.push(stmt_line(format!("let {g} = {};", value(1))));
                    format!("|__v| *__v == {g}")
                };
                format!(
                    "aoclang::algo::dijkstra_best({}, {goal_fn}, {}, {line})",
                    value(0),
                    self.callback(&codes[2])
                )
            }
            "graph" | "digraph" | "wgraph" | "wdigraph" => {
                format!("aoclang::algo::{name}({})", slice_ref(0))
            }
            "count_paths" => format!(
                "aoclang::algo::count_paths({}, {}, {}, {line})",
                value(0),
                value(1),
                self.callback(&codes[2])
            ),
            "max_clique" => format!("aoclang::algo::max_clique({})", refer(0)),
            "bsearch" => {
                let pred_var = self.fresh();
                pre.push(stmt_line(format!(
                    "let mut {pred_var} = {};",
                    self.callback(&codes[2])
                )));
                if self.is_standalone_core() {
                    let seq = self.alloc_seq_mod();
                    format!(
                        "{seq}::bsearch({}, {}, |__x| ({pred_var})(&__x))",
                        value(0),
                        value(1)
                    )
                } else {
                    format!(
                        "aoclang::algo::bsearch({}, {}, |__x| ({pred_var})(&__x))",
                        value(0),
                        value(1)
                    )
                }
            }
            "merge_intervals" => format!("aoclang::algo::merge_intervals({})", slice_ref(0)),
            "subtract_intervals" => format!(
                "aoclang::algo::subtract_intervals({}, {})",
                slice_ref(0),
                slice_ref(1)
            ),
            "covered_len" => format!("aoclang::algo::covered_len_at({}, {line})", slice_ref(0)),
            "components" => format!(
                "aoclang::algo::components({}, {})",
                slice_ref(0),
                self.callback(&codes[1])
            ),
            "toposort" => format!("aoclang::algo::toposort({}, {})", refer(0), refer(1)),
            "fixpoint" => format!(
                "aoclang::sim::fixpoint({}, {})",
                value(0),
                self.callback(&codes[1])
            ),
            "cycle" => format!(
                "aoclang::sim::cycle({}, {})",
                value(0),
                self.callback(&codes[1])
            ),
            "crt" => format!(
                "aoclang::sim::crt({}, {}, {}, {})",
                value(0),
                value(1),
                value(2),
                value(3)
            ),
            "solve" => {
                let suffix = suffix(1);
                format!("aoclang::sim::solve_{suffix}({}, {})", refer(0), refer(1))
            }
            "extrapolate" => {
                let suffix = suffix(0);
                format!(
                    "aoclang::sim::extrapolate_{suffix}({}, {} as f64)",
                    refer(0),
                    value(1)
                )
            }
            "gcd" => self.call_seq_policy("gcd_at", &format!("{}, {}, {line}", value(0), value(1))),
            "lcm" => self.call_seq_policy("lcm_at", &format!("{}, {line}", slice_ref(0))),
            _ => geom::geom_builtin_text(
                name,
                &codes,
                dir_code.as_ref(),
                through_code.as_ref(),
                &border,
                &ty,
                line,
            )?,
        };
        Some(self.result(text, ty, pre))
    }

    /// Математическая функция от числа или от каждого элемента списка.
    fn math_text(&self, name: &str, code: &Code, line: u32) -> String {
        let sign_f64 = |val: &str| -> String {
            if self.is_standalone_core() && !self.opts.alloc {
                format!(
                    "{{ let __x = {val}; if __x > 0.0 {{ 1i64 }} else if __x < 0.0 {{ -1i64 }} else {{ 0i64 }} }}"
                )
            } else {
                format!("{}::sign_float({val})", self.alloc_rt_mod())
            }
        };
        let scalar = |x: &str, ty: &Type, preserve_int: bool| -> String {
            match (name, ty) {
                ("sign", Type::Float) => sign_f64(x),
                ("sign", Type::F32) => sign_f64(&format!("({x}) as f64")),
                ("sign", t) if t.is_unsigned_int() => {
                    if preserve_int {
                        let rs_ty = self.rust_type(t);
                        format!("(if ({x}) > 0 {{ 1 as {rs_ty} }} else {{ 0 as {rs_ty} }})")
                    } else {
                        format!("(if ({x}) > 0 {{ 1i64 }} else {{ 0i64 }})")
                    }
                }
                ("sign", _) => {
                    if preserve_int {
                        format!("({x}).signum()")
                    } else {
                        format!("(({x}).signum() as i64)")
                    }
                }
                (n, _) if crate::math::lookup(n).is_some() => {
                    crate::math::lookup(n).unwrap().emit(&[x.to_string()])
                }
                ("sqrt", Type::Float) => format!("({x}.sqrt())"),
                ("sqrt", _) => format!("((({x}) as f64).sqrt())"),
                ("floor", Type::Float) => {
                    self.call_std_policy("rounded_int", &format!("{x}.floor()"), line)
                }
                ("floor", Type::F32) => {
                    self.call_std_policy("rounded_int", &format!("(({x}).floor()) as f64"), line)
                }
                ("ceil", Type::Float) => {
                    self.call_std_policy("rounded_int", &format!("{x}.ceil()"), line)
                }
                ("ceil", Type::F32) => {
                    self.call_std_policy("rounded_int", &format!("(({x}).ceil()) as f64"), line)
                }
                ("round", Type::Float) => {
                    self.call_std_policy("rounded_int", &format!("{x}.round()"), line)
                }
                ("round", Type::F32) => {
                    self.call_std_policy("rounded_int", &format!("(({x}).round()) as f64"), line)
                }
                // целое остаётся целым (для списка/множества math1 выводит Int = i64)
                _ => {
                    if preserve_int || *ty == Type::Int {
                        x.to_string()
                    } else {
                        format!("(({x}) as i64)")
                    }
                }
            }
        };
        match &code.ty {
            Type::List(item) => {
                format!(
                    "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                    code.place(),
                    scalar("x", item, false)
                )
            }
            Type::Set(item) => {
                if name == "sqrt" || crate::math::lookup(name).is_some() {
                    format!(
                        "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                        code.place(),
                        scalar("x", item, false)
                    )
                } else {
                    format!(
                        "({}).iter().copied().map(|x| {}).collect::<{}::BTreeSet<_>>()",
                        code.place(),
                        scalar("x", item, false),
                        self.collections_mod()
                    )
                }
            }
            _ => scalar(&code.value(), &code.ty, true),
        }
    }

    /// Проверяет, является ли выражение `astar(...)!` или `dijkstra_path(...)!`, и понижает его
    /// в cost-only вариант (`astar_unit_each` / `astar_cost_each` / `astar_cost` / `dijkstra_cost_each`).
    pub(super) fn try_weighted_search_unwrap_cost(&mut self, value: &Expr) -> Option<Code> {
        let value = self.analysis.lowered.get(&value.id).unwrap_or(value);
        let ExprKind::Unwrap(inner) = &value.kind else {
            return None;
        };
        let inner = self.analysis.lowered.get(&inner.id).unwrap_or(inner);
        let ExprKind::Call { func, args } = &inner.kind else {
            return None;
        };
        if self.analysis.resolved_call_targets.contains_key(&func.id) {
            return None;
        }
        let bname = match self.analysis.resolved_refs.get(&func.id) {
            Some(crate::infer::ResolvedRef::Builtin(b)) => b.as_str(),
            Some(_) => return None,
            None => match &func.kind {
                ExprKind::Name(n) => {
                    if self.analysis.names.contains_key(&func.id)
                        && matches!(self.ty(func), Type::Func { .. })
                    {
                        return None;
                    }
                    if self.function_key(n).is_some() {
                        return None;
                    }
                    n.as_str()
                }
                _ => return None,
            },
        };
        let expected_args = match bname {
            "astar" => 4,
            "dijkstra_path" => 3,
            _ => return None,
        };
        if args.len() != expected_args || args.iter().any(|a| a.name.is_some()) {
            return None;
        }
        let opt_code = self.emit_weighted_search(inner, bname, args, true);
        let pre = opt_code.pre.clone();
        if opt_code.ty == Type::Never {
            return Some(self.never_code_from(pre, &[opt_code], Type::Int));
        }
        let text = self.unwrap_opt_call(&opt_code.value(), value.line);
        Some(self.result(text, Type::Int, pre))
    }

    /// Генерирует вызов `astar` / `dijkstra_path` с автоматическим понижением:
    /// - безаллокационный колбэк `emit` для литеральных списков `[(w, c), ...]` и включений `[(w, c) for ...]`;
    /// - `astar_cost_each` / `astar_unit_each` / `dijkstra_cost_each` при `cost_only = true`.
    fn emit_weighted_search(
        &mut self,
        expr: &Expr,
        name: &str,
        args: &[Arg],
        cost_only: bool,
    ) -> Code {
        let line = expr.line;
        let out_ty = if cost_only {
            Type::Opt(Box::new(Type::Int))
        } else {
            self.ty(expr)
        };
        let cb_mut_ctx = self.inline_args_need_mut_ctx(args);
        let state_ty = self.ty(&args[0].value);
        let is_astar = name == "astar";
        let allow_unit = cost_only && is_astar;

        let eval_arg = |g: &mut Self, idx: usize| -> Code {
            let arg_expr = &args[idx].value;
            let code = g.expr(arg_expr);
            let should_snapshot = !matches!(code.ty, Type::Func { .. })
                && ((cb_mut_ctx && g.touches_common_place(&code))
                    || g.inline_args_mutate_var(args, arg_expr));
            if should_snapshot {
                g.snapshot(code)
            } else {
                code
            }
        };

        let start_code = eval_arg(self, 0);
        let goal_code = eval_arg(self, 1);
        let heur_code = if is_astar {
            Some(eval_arg(self, 3))
        } else {
            None
        };

        let emit_neighbors =
            self.try_emit_weighted_neighbors_lambda(&args[2].value, &state_ty, allow_unit);
        let fallback_neighbors = if emit_neighbors.is_none() {
            Some(eval_arg(self, 2))
        } else {
            None
        };

        let mut raw = vec![start_code, goal_code];
        if let Some(nb) = fallback_neighbors {
            raw.push(nb);
        }
        if let Some(h) = heur_code {
            raw.push(h);
        }
        let (mut pre, codes) = self.materialize(raw);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, out_ty);
        }

        let start_val = codes[0].value();
        let goal_fn = if matches!(codes[1].ty, Type::Func { .. }) {
            self.callback(&codes[1])
        } else {
            let g = self.fresh();
            pre.push(stmt_line(format!("let {g} = {};", codes[1].value())));
            format!("|__v| __v == &{g}")
        };
        let (nb_code_opt, heur_code_opt) = match (emit_neighbors.is_none(), is_astar) {
            (true, true) => (Some(&codes[2]), Some(&codes[3])),
            (true, false) => (Some(&codes[2]), None),
            (false, true) => (None, Some(&codes[2])),
            (false, false) => (None, None),
        };
        let heur_fn = heur_code_opt.map(|h| self.callback(h));

        let text = match (is_astar, cost_only, emit_neighbors) {
            (true, true, Some((nb_cb, true))) => format!(
                "aoclang::algo::astar_unit_each({start_val}, {goal_fn}, {nb_cb}, {})",
                heur_fn.expect("эвристика astar"),
            ),
            (true, true, Some((nb_cb, false))) => format!(
                "aoclang::algo::astar_cost_each({start_val}, {goal_fn}, {nb_cb}, {}, {line})",
                heur_fn.expect("эвристика astar"),
            ),
            (true, true, None) => format!(
                "aoclang::algo::astar_cost({start_val}, {goal_fn}, {}, {}, {line})",
                self.callback(nb_code_opt.expect("соседи astar")),
                heur_fn.expect("эвристика astar"),
            ),
            (true, false, Some((nb_cb, _))) => format!(
                "aoclang::algo::astar_each({start_val}, {goal_fn}, {nb_cb}, {}, {line})",
                heur_fn.expect("эвристика astar"),
            ),
            (true, false, None) => format!(
                "aoclang::algo::astar({start_val}, {goal_fn}, {}, {}, {line})",
                self.callback(nb_code_opt.expect("соседи astar")),
                heur_fn.expect("эвристика astar"),
            ),
            (false, true, Some((nb_cb, _))) => format!(
                "aoclang::algo::dijkstra_cost_each({start_val}, {goal_fn}, {nb_cb}, {line})",
            ),
            (false, true, None) => {
                let nb_cb = self.callback(nb_code_opt.expect("соседи dijkstra_path"));
                format!(
                    "aoclang::algo::dijkstra_cost_each({start_val}, {goal_fn}, |__v, __out| {{ __out.extend(({nb_cb})(__v)); }}, {line})",
                )
            }
            (false, false, Some((nb_cb, _))) => format!(
                "aoclang::algo::dijkstra_path_each({start_val}, {goal_fn}, {nb_cb}, {line})",
            ),
            (false, false, None) => format!(
                "aoclang::algo::dijkstra_path({start_val}, {goal_fn}, {}, {line})",
                self.callback(nb_code_opt.expect("соседи dijkstra_path")),
            ),
        };
        self.result(text, out_ty, pre)
    }

    /// Если `expr` — встроенная стрелочная функция `v => [(w1, c1), ...]` или `v => [(w, c) for ...]`,
    /// генерирует безаллокационный колбэк `|v, emit| { ... }` и возвращает `(rust_code, is_unit_only)`.
    fn try_emit_weighted_neighbors_lambda(
        &mut self,
        expr: &Expr,
        state_ty: &Type,
        allow_unit: bool,
    ) -> Option<(String, bool)> {
        let expr = self.analysis.lowered.get(&expr.id).unwrap_or(expr);
        let ExprKind::Lambda { params, body } = &expr.kind else {
            return None;
        };
        if self.analysis.stored_lambdas.contains(&expr.id) {
            return None;
        }
        let Type::Func {
            tier,
            params: param_types,
            ..
        } = self.ty(expr)
        else {
            return None;
        };
        if matches!(tier, crate::types::FuncTier::ExternC) {
            return None;
        }
        let body = self.analysis.lowered.get(&body.id).unwrap_or(body);
        let is_one = |e: &Expr| matches!(e.kind, ExprKind::Int { neg: false, mag: 1 });
        enum BodyPlan<'a> {
            List(&'a [Expr], bool),
            Comp(&'a Expr, &'a Expr, &'a [CompClause], bool),
        }
        let plan = match &body.kind {
            ExprKind::List(items) => {
                let mut all_pairs = true;
                let mut all_unit = allow_unit;
                for item in items {
                    let item = self.analysis.lowered.get(&item.id).unwrap_or(item);
                    if let ExprKind::Tuple(ps) = &item.kind
                        && ps.len() == 2
                    {
                        if !is_one(&ps[1]) {
                            all_unit = false;
                        }
                    } else {
                        all_pairs = false;
                        break;
                    }
                }
                if !all_pairs {
                    return None;
                }
                BodyPlan::List(items.as_slice(), all_unit)
            }
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => {
                let item = self.analysis.lowered.get(&item.id).unwrap_or(item);
                let ExprKind::Tuple(ps) = &item.kind else {
                    return None;
                };
                if ps.len() != 2 {
                    return None;
                }
                let unit_only = allow_unit && is_one(&ps[1]);
                BodyPlan::Comp(&ps[0], &ps[1], clauses.as_slice(), unit_only)
            }
            _ => return None,
        };
        let unit_only = match plan {
            BodyPlan::List(_, u) | BodyPlan::Comp(_, _, _, u) => u,
        };

        let emit_fn = self.fresh();
        let saved_by_ref = self.by_ref.clone();
        let saved_by_mut = self.by_mut.clone();
        let saved_captured_common = self.captured_common.clone();
        let saved_ctx_owned = self.ctx_owned;
        let lambda_scope = match crate::codegen::module_of(&self.scope()) {
            Some(module_id) => Scope::ModFn {
                module_id,
                name: format!("λ{}", expr.id),
            },
            None => Scope::Fn {
                section: scope_section(&self.scope()),
                name: format!("λ{}", expr.id),
            },
        };
        self.scopes.push(lambda_scope.clone());

        let tuple_unpack = self.analysis.tuple_lambdas.contains(&expr.id);
        let state_rty = self.rust_type(state_ty);
        let param_sig = if tuple_unpack {
            for param in params {
                if param != "_" {
                    self.by_ref.insert(param.clone());
                    self.by_mut.remove(param);
                    self.captured_common.remove(param);
                }
            }
            format!("__tup: &{state_rty}")
        } else {
            let p = &params[0];
            if p == "_" {
                format!("_: &{state_rty}")
            } else {
                self.by_ref.insert(p.clone());
                self.by_mut.remove(p);
                self.captured_common.remove(p);
                format!("v_{p}: &{state_rty}")
            }
        };
        let emit_sig = if unit_only {
            format!("{emit_fn}: &mut Vec<{state_rty}>")
        } else {
            format!("{emit_fn}: &mut Vec<({state_rty}, i64)>")
        };

        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        let saved_rs_line = self.rs_line;
        self.in_temp_buf += 1;
        self.indent += 1;

        if tuple_unpack {
            let pats: Vec<String> = params
                .iter()
                .map(|p| {
                    if p == "_" {
                        "_".to_string()
                    } else {
                        format!("ref v_{p}")
                    }
                })
                .collect();
            self.line(&format!("let ({}) = *__tup;", pats.join(", ")));
        }
        for (param, ty) in params.iter().zip(&param_types) {
            if param != "_"
                && self
                    .analysis
                    .mutated_lambda_params
                    .contains(&(lambda_scope.clone(), param.clone()))
            {
                self.line(&format!(
                    "let mut v_{param}: {} = (*v_{param}).clone();",
                    self.rust_type(ty)
                ));
                self.by_ref.remove(param);
            }
        }
        let locals = self.locals(&lambda_scope);
        for (key, ty) in locals {
            if params.contains(&key) {
                continue;
            }
            let declaration = self.local_var_decl(&lambda_scope, &key, &ty);
            self.line(&declaration);
        }

        match plan {
            BodyPlan::List(items, is_unit) => {
                for item in items {
                    let item = self.analysis.lowered.get(&item.id).unwrap_or(item);
                    let ExprKind::Tuple(ps) = &item.kind else {
                        unreachable!();
                    };
                    if is_unit {
                        let wc = self.expr_as(&ps[0], Some(state_ty));
                        self.emit(&wc);
                        if wc.ty != Type::Never {
                            let wv = self.stored(state_ty, &wc);
                            self.line(&format!("{emit_fn}.push({wv});"));
                        }
                    } else {
                        let wc = self.expr_as(&ps[0], Some(state_ty));
                        let cc = self.expr_as(&ps[1], Some(&Type::Int));
                        let (wc_pre, [wc, cc]) = self.materialize_pair(wc, cc);
                        for Line(rel, s) in wc_pre {
                            self.line_at(self.indent + rel, &s);
                        }
                        if wc.ty != Type::Never && cc.ty != Type::Never {
                            let wv = self.stored(state_ty, &wc);
                            let cv = self.stored(&Type::Int, &cc);
                            self.line(&format!("{emit_fn}.push(({wv}, {cv}));"));
                        }
                    }
                }
            }
            BodyPlan::Comp(w_expr, cost_expr, clauses, is_unit) => {
                let target = if is_unit {
                    CompTarget::EmitUnit(w_expr, &emit_fn, state_ty.clone())
                } else {
                    CompTarget::EmitWeighted(w_expr, cost_expr, &emit_fn, state_ty.clone())
                };
                let comp_code = self.comp_common(body, target, clauses);
                self.emit(&comp_code);
            }
        }

        self.indent = saved_indent;
        self.rs_line = saved_rs_line;
        self.in_temp_buf -= 1;
        let buffer = std::mem::replace(&mut self.out, saved_out);
        self.scopes.pop();
        self.by_ref = saved_by_ref;
        self.by_mut = saved_by_mut;
        self.captured_common = saved_captured_common;
        self.ctx_owned = saved_ctx_owned;

        let closing = INDENT.repeat(self.indent);
        Some((
            format!("|{param_sig}, {emit_sig}| {{\n{buffer}{closing}}}"),
            unit_only,
        ))
    }
}

/// Значение-выражение получателя (для унарных методов).
fn arg_of(receiver: &Code) -> String {
    receiver.value()
}

/// Аргумент-символ: литерал-строка из одного символа становится символом.
fn char_arg(code: &Code) -> String {
    if code.ty == Type::Char {
        code.value()
    } else {
        format!("{}.chars().next().expect(\"символ\")", code.value())
    }
}

fn opt_char_arg(code: Option<&Code>) -> String {
    match code {
        Some(c) => format!("Some({})", char_arg(c)),
        None => "None".to_string(),
    }
}

fn placeholder_type(slot: crate::template::Placeholder) -> Type {
    use crate::template::Placeholder;
    match slot {
        Placeholder::Int | Placeholder::UInt => Type::Int,
        Placeholder::Float => Type::Float,
        Placeholder::Ident | Placeholder::Word | Placeholder::Rest => Type::Str,
        Placeholder::Char => Type::Char,
        Placeholder::Ws | Placeholder::Skip => Type::Unit,
    }
}

/// Тип захватов шаблона (`None` при 0 захватах, скаляр при 1, кортеж при >=2).
pub(super) fn template_capture_type(parts: &[crate::template::TemplatePart]) -> Option<Type> {
    let caps = crate::template::captures(parts);
    match caps.as_slice() {
        [] => None,
        [only] => Some(placeholder_type(*only)),
        many => Some(Type::Tuple(
            many.iter().copied().map(placeholder_type).collect(),
        )),
    }
}

/// Генерирует вызов матчера и преобразование выбранных подстрок в типы DSL.
pub(super) fn template_call(
    parts: &[crate::template::TemplatePart],
    text: &str,
    scan: bool,
) -> String {
    use crate::template::{Placeholder, TemplatePart};

    let mut fields = Vec::new();
    let mut captures = Vec::new();
    for part in parts {
        let field = match part {
            TemplatePart::Lit(lit) => format!("Lit({lit:?})"),
            TemplatePart::Slot(slot) => {
                let idx = captures.len();
                let capture = match slot {
                    Placeholder::Int | Placeholder::UInt => {
                        format!("__caps[{idx}].parse::<i64>().unwrap()")
                    }
                    Placeholder::Float => format!("__caps[{idx}].parse::<f64>().unwrap()"),
                    Placeholder::Char => format!("__caps[{idx}].chars().next().unwrap()"),
                    Placeholder::Ident | Placeholder::Word | Placeholder::Rest => {
                        format!("__caps[{idx}].to_owned()")
                    }
                    Placeholder::Ws | Placeholder::Skip => String::new(),
                };
                if slot.is_capture() {
                    captures.push(capture);
                }
                format!("{slot:?}")
            }
        };
        fields.push(format!("aoclang::text::Field::{field}"));
    }
    let value = match captures.as_slice() {
        [] if scan => "__matched.to_owned()".to_owned(),
        [] => "()".to_owned(),
        [one] => one.clone(),
        many => format!("({},)", many.join(", ")),
    };
    let matcher = if scan {
        "scan_template"
    } else {
        "parse_template"
    };
    format!(
        "aoclang::text::{matcher}(({text}).as_str(), &[{}], |__matched, __caps| {value})",
        fields.join(", ")
    )
}
