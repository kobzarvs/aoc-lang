//! Генерация для данных: коллекции, индексы, срезы, циклы по образцу, списковые включения,
//! стрелочные функции, методы и встроенные функции над наборами.

use super::*;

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
}

/// Методы, меняющие контейнер на месте.
pub(super) const MUTATING: &[&str] = &[
    "append",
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

/// Функция-значение в роли аргумента: встроенное замыкание передаётся само, первоклассная `FuncN` — через обёртку.
pub(super) fn callback(code: &Code) -> String {
    if let Val::Owned(s) = &code.val
        && s.starts_with('|')
    {
        return s.clone();
    }
    let Type::Func(params, _) = &code.ty else {
        return code.value();
    };
    let sig: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(i, p)| format!("__a{i}: &{}", rust_type(p)))
        .collect();
    let pass: Vec<String> = (0..params.len()).map(|i| format!("__a{i}")).collect();
    match &code.val {
        Val::Place(s) => format!("|{}| ({s}).call({})", sig.join(", "), pass.join(", ")),
        Val::Ref(s) if s.ends_with(".as_ref().unwrap()") => {
            format!("|{}| (*({s})).call({})", sig.join(", "), pass.join(", "))
        }
        Val::Ref(s) => format!(
            "{{ let __cb = (*({s})).clone(); move |{}| (__cb).call({}) }}",
            sig.join(", "),
            pass.join(", ")
        ),
        Val::Owned(s) => format!(
            "{{ let __cb = {s}; move |{}| (__cb).call({}) }}",
            sig.join(", "),
            pass.join(", ")
        ),
    }
}

/// Значение словаря (с путём по полям кортежа) для имени образца: `dict_at` даёт ссылку,
/// поэтому для пустого пути она разыменовывается, а для доступа к полю Rust разыменовывает сам.
fn dict_value_part(
    dict: Option<&str>,
    key_ident: &str,
    line: u32,
    path: &[usize],
    ty: &Type,
) -> String {
    let source = dict.expect("значение словаря бывает только при переборе словаря");
    let base = path.iter().fold(
        format!("aoclang::rt::dict_at(&{source}, &({key_ident}), {line})"),
        |text, field| format!("{text}.{field}"),
    );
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
        let recv_ty = self.ty(recv);
        let r = self.expr(recv);
        let mut i = self.expr(index);
        let (mut pre, [r, i]) = if i.has_effect() && self.keep_index_receiver(recv, index) {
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
                Val::Owned(dataset::mask_index(&r, &i, line))
            }
            Type::List(_) => Val::Ref(format!(
                "aoclang::rt::at({}, {}, {line})",
                r.refer(),
                i.value()
            )),
            Type::Str if let Some(cache) = self.loop_char_cache(recv) => Val::Owned(format!(
                "(*aoclang::rt::at({cache}.get_or_init(|| ({}).chars().collect()), {}, {line}))",
                r.place(),
                i.value()
            )),
            Type::Str => Val::Owned(format!(
                "aoclang::rt::char_at({}, {}, {line})",
                r.refer(),
                i.value()
            )),
            Type::Dict(..) => Val::Ref(format!(
                "aoclang::rt::dict_at({}, {}, {line})",
                r.refer(),
                i.refer()
            )),
            Type::Tuple(items) => {
                let ExprKind::Int(n) = index.kind else {
                    unreachable!("элемент кортежа выбирается номером")
                };
                if n as usize >= items.len() {
                    unreachable!("вывод типов проверил номер элемента кортежа")
                }
                Val::Ref(format!("&{}.{n}", r.place()))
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
                "*aoclang::rt::at_mut(&mut {}, {}, {line})",
                r.place(),
                i.value()
            )),
            Type::Dict(..) => Val::Place(format!(
                "*aoclang::rt::dict_at_mut(&mut {}, {}, {line})",
                r.place(),
                i.refer()
            )),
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
        let val_str = match step {
            None => {
                let helper = match self.ty(recv) {
                    Type::List(_) => "slice_list",
                    Type::Str => "slice_str",
                    _ => unreachable!("срез у списка или строки"),
                };
                format!("aoclang::rt::{helper}({}, {a}, {b})", r.refer())
            }
            Some(_) => {
                let st = iter.next().expect("шаг среза").value();
                let helper = match self.ty(recv) {
                    Type::List(_) => "slice_list_step",
                    Type::Str => "slice_str_step",
                    _ => unreachable!("срез у списка или строки"),
                };
                format!(
                    "aoclang::rt::{helper}({}, {a}, {b}, {st}, {line})",
                    r.refer()
                )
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
            let call = format!(
                "aoclang::rt::in_range({}, {}, {}, {inclusive})",
                codes[0].value(),
                codes[1].value(),
                codes[2].value()
            );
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
        match &c.ty {
            Type::List(_) => format!("aoclang::rt::in_list({}, {it_ref})", c.refer()),
            Type::Set(_) => format!("aoclang::rt::in_set({}, {it_ref})", c.refer()),
            Type::Dict(..) => format!("aoclang::rt::in_dict({}, {it_ref})", c.refer()),
            Type::Str => {
                let part = if it.ty == Type::Char {
                    format!("{}.to_string()", it.value())
                } else {
                    it.value()
                };
                format!("aoclang::rt::in_str({}, &({part}))", c.refer())
            }
            Type::Grid => format!(
                "{{ let __p = {}; {}.has(__p.0, __p.1) }}",
                it.value(),
                c.place()
            ),
            Type::RectIndex => format!("{}.contains({})", c.place(), it.value()),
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
            let elem_ty = elem.map_or_else(|| "()".to_string(), rust_type);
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
            let elem_ty = elem.map_or_else(|| "()".to_string(), rust_type);
            return Code::owned(
                format!("std::collections::BTreeSet::<{elem_ty}>::new()"),
                ty,
            );
        }
        let (pre, parts, deferred_effect) = self.values_as(items, elem);
        Code {
            pre,
            val: Val::Owned(format!("aoclang::rt::set_from(vec![{}])", parts.join(", "))),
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
            let kt = key_ty.map_or_else(|| "()".to_string(), rust_type);
            let vt = val_ty.map_or_else(|| "()".to_string(), rust_type);
            return Code::owned(
                format!("std::collections::BTreeMap::<{kt}, {vt}>::new()"),
                ty,
            );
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
                "aoclang::rt::dict_from(vec![{}])",
                parts.join(", ")
            )),
            ty,
            deferred_effect,
        }
    }

    pub(super) fn tuple_literal(&mut self, expr: &Expr, items: &[Expr]) -> Code {
        let ty = self.ty(expr);
        let (pre, parts, deferred_effect) = self.values_as(items, None);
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
                    rust_type(key)
                )));
                (keys, Some(source))
            }
            Type::Set(item) => {
                let items = self.fresh();
                pre.push(stmt_line(format!(
                    "let {items}: Vec<{}> = {source}.iter().cloned().collect();",
                    rust_type(item)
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
            _ => {
                unreachable!("перебор списка, строки, словаря, множества, сетки или прямоугольника")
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
                format!(
                    "aoclang::rt::check_unpack_len({current}[{index}].len(), {}, {line});",
                    parts.len()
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
                return dict_value_part(dict, key_ident, line, path, ty);
            }
            Part::Value => return dict_value_part(dict, key_ident, line, &[], ty),
            Part::At(position) => {
                let item = format!("aoclang::rt::at(&{current}[{index}], {position}i64, {line})");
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
            pre.push(stmt_line(format!("let {stride} = {st_val};")));
            (
                pre,
                format!("aoclang::rt::step_range({first}, {last}, {stride}, {line})"),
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
            let bound = self.wrap_optional(element, &Type::Int, value);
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
                rust_type(&it.ty)
            )));
            self.loop_sources
                .push((self.name_key(iter), it.place(), saved.clone()));
            saved_source = Some(format!(
                "(*{saved}.as_ref().unwrap_or_else(|| {}))",
                it.refer()
            ));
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
            CompTarget::List(e) | CompTarget::Set(e) => extra_exprs.push(e),
            CompTarget::Dict(k, v) => {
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
        let init = match target {
            CompTarget::List(_) => "Vec::new()",
            CompTarget::Set(_) => "std::collections::BTreeSet::new()",
            CompTarget::Dict(..) => "std::collections::BTreeMap::new()",
        };
        pre.push(stmt_line(format!(
            "let mut {acc}: {} = {init};",
            rust_type(&ty)
        )));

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
        Code {
            pre,
            val: Val::Owned(acc),
            ty,
            deferred_effect: false,
        }
    }

    // ---------------------------------------------------------------- стрелочные функции

    /// Замыкание: параметры — по ссылке; сохранённое замыкание захватывает снимки внешних переменных.
    pub(super) fn lambda(&mut self, expr: &Expr, params: &[String], body: &Expr) -> Code {
        let ty = self.ty(expr);
        let Type::Func(param_types, ret_ty) = &ty else {
            unreachable!("тип стрелочной функции выведен")
        };
        // сохранённая стрелочная функция захватывает копии внешних переменных на момент создания:
        // замыкание переживает присваивание этим переменным, а заимствование пережить не может
        let stored = self.analysis.stored_lambdas.contains(&expr.id);
        let mut captures: Vec<(Scope, String)> = Vec::new();
        let mut uses_common_fn = false;
        if stored {
            let mut bound = params.to_vec();
            self.collect_free_captures(body, &mut bound, &mut captures, &mut uses_common_fn);
        }

        let saved_by_ref = self.by_ref.clone();
        let saved_by_mut = self.by_mut.clone();
        let saved_captured_common = self.captured_common.clone();
        let saved_ctx_owned = self.ctx_owned;

        let mut snapshot_lines: Vec<String> = Vec::new();
        if stored {
            for (owner, key) in &captures {
                let ident = rust_ident(key);
                if *owner == Scope::Common {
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
                    self.captured_common.insert(key.clone());
                } else {
                    self.by_ref.remove(key);
                    self.by_mut.remove(key);
                }
            }
            if uses_common_fn {
                self.ctx_owned = true;
            }
        }

        self.scopes.push(Scope::Fn {
            section: scope_section(&self.scope()),
            name: format!("λ{}", expr.id),
        });
        let tuple_unpack = self.analysis.tuple_lambdas.contains(&expr.id);
        let mut signature = Vec::new();
        // параметры стрелочной функции — всегда по ссылке: так их передают все помощники
        if tuple_unpack {
            signature.push(format!(
                "__tup: &{}",
                rust_type(&Type::Tuple(param_types.to_vec()))
            ));
            for param in params {
                if param == "_" {
                    continue;
                }
                self.by_ref.insert(param.clone());
                self.by_mut.remove(param);
                self.captured_common.remove(param);
            }
        } else {
            for (param, ty) in params.iter().zip(param_types) {
                if param == "_" {
                    signature.push(format!("_: &{}", rust_type(ty)));
                    continue;
                }
                signature.push(format!("v_{param}: &{}", rust_type(ty)));
                self.by_ref.insert(param.clone());
                self.by_mut.remove(param);
                self.captured_common.remove(param);
            }
        }
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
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
        let lambda_scope = self.scope();
        for (param, ty) in params.iter().zip(param_types) {
            if param != "_"
                && self
                    .analysis
                    .mutated_lambda_params
                    .contains(&(lambda_scope.clone(), param.clone()))
            {
                self.line(&format!(
                    "let mut v_{param}: {} = (*v_{param}).clone();",
                    rust_type(ty)
                ));
                self.by_ref.remove(param);
            }
        }
        // имена включений и match внутри стрелочной функции — локальные переменные замыкания
        let locals = self.locals(&lambda_scope);
        for (key, ty) in locals {
            if params.contains(&key) {
                continue;
            }
            let declaration = format!(
                "let mut {}: {} = {};",
                rust_ident(&key),
                self.rust_var_type(&lambda_scope, &key, &ty),
                default_value(&ty)
            );
            self.line(&declaration);
        }
        let code = self.expr_as(body, Some(ret_ty));
        self.emit(&code);
        let value = self.stored(ret_ty, &code);
        self.line(&value);
        self.indent = saved_indent;
        let buffer = std::mem::replace(&mut self.out, saved_out);
        self.scopes.pop();
        self.by_ref = saved_by_ref;
        self.by_mut = saved_by_mut;
        self.captured_common = saved_captured_common;
        self.ctx_owned = saved_ctx_owned;

        let closing = INDENT.repeat(self.indent);
        let closure = format!("move |{}| {{\n{buffer}{closing}}}", signature.join(", "));
        if !stored {
            return Code::owned(closure.replacen("move |", "|", 1), ty);
        }
        let wrapped = format!("aoclang::rt::Func{}::new({closure})", params.len());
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
        if self.common.iter().any(|c| c == key) {
            return Some(Scope::Common);
        }
        None
    }

    /// Детерминированно собирает все внешние переменные, используемые в теле сохранённой лямбды,
    /// и отмечает вызовы пользовательских функций, читающих `common`.
    fn collect_free_captures(
        &self,
        expr: &Expr,
        bound: &mut Vec<String>,
        out: &mut Vec<(Scope, String)>,
        uses_common_fn: &mut bool,
    ) {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            self.collect_free_captures(low, bound, out, uses_common_fn);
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
            ExprKind::Unary { operand, .. } | ExprKind::Not(operand) => {
                self.collect_free_captures(operand, bound, out, uses_common_fn);
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.collect_free_captures(lhs, bound, out, uses_common_fn);
                self.collect_free_captures(rhs, bound, out, uses_common_fn);
            }
            ExprKind::Compare { first, rest } => {
                self.collect_free_captures(first, bound, out, uses_common_fn);
                for (_, rhs) in rest {
                    self.collect_free_captures(rhs, bound, out, uses_common_fn);
                }
            }
            ExprKind::Boolean { operands, .. } => {
                for op in operands {
                    self.collect_free_captures(op, bound, out, uses_common_fn);
                }
            }
            ExprKind::Call { func, args } => {
                if let ExprKind::Name(name) = &func.kind
                    && !bound.contains(name)
                    && !self.analysis.names.contains_key(&func.id)
                    && let Some(fn_key) = self.function_key(name)
                {
                    if self.ctx_parameter(&fn_key).is_some() {
                        *uses_common_fn = true;
                    }
                } else {
                    self.collect_free_captures(func, bound, out, uses_common_fn);
                }
                for arg in args {
                    self.collect_free_captures(&arg.value, bound, out, uses_common_fn);
                }
            }
            ExprKind::Method { recv, args, .. } => {
                self.collect_free_captures(recv, bound, out, uses_common_fn);
                for arg in args {
                    self.collect_free_captures(&arg.value, bound, out, uses_common_fn);
                }
            }
            ExprKind::Index { recv, index } => {
                self.collect_free_captures(recv, bound, out, uses_common_fn);
                self.collect_free_captures(index, bound, out, uses_common_fn);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                self.collect_free_captures(recv, bound, out, uses_common_fn);
                self.collect_free_captures(index, bound, out, uses_common_fn);
                self.collect_free_captures(default, bound, out, uses_common_fn);
            }
            ExprKind::Attr { recv, .. } => {
                self.collect_free_captures(recv, bound, out, uses_common_fn);
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                self.collect_free_captures(recv, bound, out, uses_common_fn);
                if let Some(s) = start {
                    self.collect_free_captures(s, bound, out, uses_common_fn);
                }
                if let Some(e) = stop {
                    self.collect_free_captures(e, bound, out, uses_common_fn);
                }
                if let Some(st) = step {
                    self.collect_free_captures(st, bound, out, uses_common_fn);
                }
            }
            ExprKind::Range { start, stop, .. } => {
                self.collect_free_captures(start, bound, out, uses_common_fn);
                self.collect_free_captures(stop, bound, out, uses_common_fn);
            }
            ExprKind::Unwrap(inner) => {
                self.collect_free_captures(inner, bound, out, uses_common_fn);
            }
            ExprKind::Coalesce { lhs, rhs } => {
                self.collect_free_captures(lhs, bound, out, uses_common_fn);
                self.collect_free_captures(rhs, bound, out, uses_common_fn);
            }
            ExprKind::Match { subject, arms } => {
                self.collect_free_captures(subject, bound, out, uses_common_fn);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        self.collect_free_captures(guard, bound, out, uses_common_fn);
                    }
                    self.collect_free_captures(&arm.body, bound, out, uses_common_fn);
                }
            }
            ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
                for item in items {
                    self.collect_free_captures(item, bound, out, uses_common_fn);
                }
            }
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    self.collect_free_captures(k, bound, out, uses_common_fn);
                    self.collect_free_captures(v, bound, out, uses_common_fn);
                }
            }
            ExprKind::Lambda {
                params: inner_params,
                body: inner_body,
            } => {
                let saved = bound.len();
                bound.extend(inner_params.iter().cloned());
                self.collect_free_captures(inner_body, bound, out, uses_common_fn);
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
                for clause in clauses {
                    self.collect_free_captures(&clause.iter, bound, out, uses_common_fn);
                    if let Some(c) = &clause.cond {
                        self.collect_free_captures(c, bound, out, uses_common_fn);
                    }
                }
                self.collect_free_captures(item, bound, out, uses_common_fn);
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                for clause in clauses {
                    self.collect_free_captures(&clause.iter, bound, out, uses_common_fn);
                    if let Some(c) = &clause.cond {
                        self.collect_free_captures(c, bound, out, uses_common_fn);
                    }
                }
                self.collect_free_captures(key, bound, out, uses_common_fn);
                self.collect_free_captures(value, bound, out, uses_common_fn);
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                self.collect_free_captures(cond, bound, out, uses_common_fn);
                self.collect_free_captures(then, bound, out, uses_common_fn);
                self.collect_free_captures(otherwise, bound, out, uses_common_fn);
            }
            ExprKind::PipeBind(pb) => {
                self.collect_free_captures(&pb.input, bound, out, uses_common_fn);
                let saved = bound.len();
                bound.push(pb.var.clone());
                self.collect_free_captures(&pb.body, bound, out, uses_common_fn);
                bound.truncate(saved);
            }
            ExprKind::DoBlock { stmts, result } => {
                let saved = bound.len();
                if let Some(locals) = self.analysis.do_local_names.get(&expr.id) {
                    bound.extend(locals.iter().cloned());
                }
                self.collect_free_captures_stmts(stmts, bound, out, uses_common_fn);
                if let Some(res) = result {
                    self.collect_free_captures(res, bound, out, uses_common_fn);
                }
                bound.truncate(saved);
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::It
            | ExprKind::Pipe { .. } => {}
        }
    }

    fn collect_free_captures_stmts(
        &self,
        stmts: &[Stmt],
        bound: &mut Vec<String>,
        out: &mut Vec<(Scope, String)>,
        uses_common_fn: &mut bool,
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
                _ => {}
            }
        }
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, value } => {
                    for t in targets {
                        self.collect_free_captures(t, bound, out, uses_common_fn);
                    }
                    self.collect_free_captures(value, bound, out, uses_common_fn);
                }
                StmtKind::AugAssign { target, value, .. } => {
                    self.collect_free_captures(target, bound, out, uses_common_fn);
                    self.collect_free_captures(value, bound, out, uses_common_fn);
                }
                StmtKind::Expr(e) | StmtKind::Assert(e) => {
                    self.collect_free_captures(e, bound, out, uses_common_fn);
                }
                StmtKind::Return(opt) => {
                    if let Some(e) = opt {
                        self.collect_free_captures(e, bound, out, uses_common_fn);
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        self.collect_free_captures(cond.expr(), bound, out, uses_common_fn);
                        let saved = bound.len();
                        if let Cond::Let { pattern, .. } = cond {
                            push_pat(pattern, bound);
                        }
                        self.collect_free_captures_stmts(body, bound, out, uses_common_fn);
                        bound.truncate(saved);
                    }
                    if let Some(body) = otherwise {
                        self.collect_free_captures_stmts(body, bound, out, uses_common_fn);
                    }
                }
                StmtKind::Match { subject, arms } => {
                    self.collect_free_captures(subject, bound, out, uses_common_fn);
                    for arm in arms {
                        let saved = bound.len();
                        push_mpat(&arm.pat, bound);
                        if let Some(g) = &arm.guard {
                            self.collect_free_captures(g, bound, out, uses_common_fn);
                        }
                        self.collect_free_captures_stmts(&arm.body, bound, out, uses_common_fn);
                        bound.truncate(saved);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.collect_free_captures(cond.expr(), bound, out, uses_common_fn);
                    let saved = bound.len();
                    if let Cond::Let { pattern, .. } = cond {
                        push_pat(pattern, bound);
                    }
                    self.collect_free_captures_stmts(body, bound, out, uses_common_fn);
                    bound.truncate(saved);
                }
                StmtKind::For {
                    pattern,
                    iter,
                    body,
                } => {
                    self.collect_free_captures(iter, bound, out, uses_common_fn);
                    let saved = bound.len();
                    push_pat(pattern, bound);
                    self.collect_free_captures_stmts(body, bound, out, uses_common_fn);
                    bound.truncate(saved);
                }
                StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
            }
        }
    }

    // ---------------------------------------------------------------- поля

    pub(super) fn attr(&mut self, expr: &Expr, recv: &Expr, name: &str, _mutate: bool) -> Code {
        let ty = self.ty(expr);
        let recv_ty = self.ty(recv);
        let r = self.expr(recv);
        if r.ty == Type::Never || recv_ty == Type::Never {
            let pre = r.pre.clone();
            return self.never_code_from(pre, &[r], ty);
        }
        let place = r.place();
        let text = match &recv_ty {
            Type::Grid => match name {
                "w" | "h" => format!("({place}.{name} as i64)"),
                "rows" | "cols" => format!("({place}).{name}()"),
                _ => unreachable!("у сетки есть поля w, h, rows, cols"),
            },
            Type::AABox(_) | Type::Segment(_) | Type::Ray(_) | Type::Line(_) | Type::Ball(_) => {
                geom::geom_attr_text(&place, &recv_ty, name, expr.line)
            }
            _ => unreachable!("поля у сетки или примитивов геометрии"),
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
            let should_snapshot = !matches!(code.ty, Type::Func(..))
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
            (Type::Str, "nums") => format!("aoclang::rt::nums({refer}, {line})"),
            (Type::Str, "blocks") => format!("aoclang::rt::blocks({refer})"),
            (Type::List(_), "nums") => {
                format!("aoclang::rt::nums(&({place}.join(\"\n\")), {line})")
            }
            (Type::Set(_), "nums") => {
                format!(
                    "aoclang::rt::nums(&(aoclang::seq::set_to_vec({refer}).join(\"\n\")), {line})"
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
            (Type::Str, "int") => format!("aoclang::rt::parse_int({refer}, {line})"),
            (Type::Str, "float") => format!("aoclang::rt::parse_float({refer}, {line})"),
            (Type::Str, "strip") => format!("{place}.trim().to_string()"),
            (Type::Str, "upper") => format!("{place}.to_uppercase()"),
            (Type::Str, "lower") => format!("{place}.to_lowercase()"),
            (Type::Str, "replace") => {
                format!("{place}.replace({}.as_str(), {}.as_str())", arg(0), arg(1))
            }
            (Type::Str, "starts") => format!("{place}.starts_with({}.as_str())", arg(0)),
            (Type::Str, "ends") => format!("{place}.ends_with({}.as_str())", arg(0)),
            (Type::Str, "find") => format!("aoclang::rt::find_str({refer}, &({}))", arg(0)),
            (Type::Str, "join") => match &positional[0].ty {
                Type::List(elem) if **elem == Type::Char => format!(
                    "aoclang::seq::join_chars({}, {refer})",
                    positional[0].refer()
                ),
                Type::Set(elem) if **elem == Type::Char => format!(
                    "aoclang::seq::join_chars(&aoclang::seq::set_to_vec({}), {refer})",
                    positional[0].refer()
                ),
                Type::Set(_) => format!(
                    "aoclang::seq::set_to_vec({}).join(({}).as_str())",
                    positional[0].refer(),
                    r.place()
                ),
                _ => format!("({}).join(({}).as_str())", positional[0].place(), r.place()),
            },
            (Type::Str, "repeat_to") => {
                format!("aoclang::seq::repeat_to_str({refer}, {}, {line})", arg(0))
            }
            (Type::Str, "period_len") => {
                let wild = opt_char_arg(named_code("wild").as_ref());
                format!("aoclang::seq::period_len_str({refer}, {wild})")
            }
            (Type::Str, "period") => {
                let wild = opt_char_arg(named_code("wild").as_ref());
                let fill = opt_char_arg(named_code("fill").as_ref());
                format!("aoclang::seq::period_str({refer}, {wild}, {fill})")
            }
            (Type::Str, "rotate" | "roll") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_str({refer}, {}, {dir}, {line})",
                    arg(0)
                )
            }
            (Type::Str, "rotate!" | "roll!") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_str_mut(&mut {place}, {}, {dir}, {line})",
                    arg(0)
                )
            }
            (Type::Str, "rotate_to" | "roll_to") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_to_str({refer}, {}, {dir}, {line})",
                    char_arg(&positional[0])
                )
            }
            (Type::Str, "rotate_to!" | "roll_to!") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_to_str_mut(&mut {place}, {}, {dir}, {line})",
                    char_arg(&positional[0])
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
                    format!(
                        "{place}.pop().unwrap_or_else(|| aoclang::rt::fail({line}, \"pop от пустого списка\"))"
                    )
                } else {
                    format!(
                        "aoclang::seq::pop_at(&mut {place}, Some({}), {line})",
                        arg(0)
                    )
                }
            }
            (Type::List(elem_ty), "insert") => format!(
                "aoclang::seq::insert(&mut {place}, {}, {}, {line})",
                arg(0),
                self.stored(elem_ty, &positional[1])
            ),
            (Type::List(elem_ty), "remove") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("aoclang::seq::remove_value(&mut {place}, {target_ref}, {line})")
            }
            (Type::List(elem_ty), "index") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("aoclang::seq::position({refer}, {target_ref})")
            }
            (Type::List(elem_ty), "count") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("aoclang::seq::count({refer}, {target_ref})")
            }
            (Type::List(_), "sort") => {
                let reverse = named_text("reverse", "false");
                match named_code("key") {
                    Some(key) => format!(
                        "aoclang::seq::sort_by(&mut {place}, {}, {reverse})",
                        callback(&key)
                    ),
                    None => format!("aoclang::seq::sort(&mut {place}, {reverse})"),
                }
            }
            (Type::List(_), "sorted") => {
                let reverse = named_text("reverse", "false");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => format!(
                        "aoclang::seq::sorted_by_first({refer}, {}, {}, {reverse}, {line})",
                        callback(&key),
                        n.value()
                    ),
                    (None, Some(n)) => format!(
                        "aoclang::seq::sorted_first({refer}, {}, {reverse}, {line})",
                        n.value()
                    ),
                    (Some(key), None) => format!(
                        "aoclang::seq::sorted_by({refer}, {}, {reverse})",
                        callback(&key)
                    ),
                    (None, None) => format!("aoclang::seq::sorted({refer}, {reverse})"),
                }
            }
            (Type::List(_), "sorted!") => {
                let reverse = named_text("reverse", "false");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => format!(
                        "aoclang::seq::sort_by_first(&mut {place}, {}, {}, {reverse}, {line})",
                        callback(&key),
                        n.value()
                    ),
                    (None, Some(n)) => format!(
                        "aoclang::seq::sort_first(&mut {place}, {}, {reverse}, {line})",
                        n.value()
                    ),
                    (Some(key), None) => format!(
                        "aoclang::seq::sort_by(&mut {place}, {}, {reverse})",
                        callback(&key)
                    ),
                    (None, None) => format!("aoclang::seq::sort(&mut {place}, {reverse})"),
                }
            }
            (Type::List(_), "reverse") => format!("{place}.reverse()"),
            (Type::List(_), "repeat_to") => {
                format!("aoclang::seq::repeat_to_list({refer}, {}, {line})", arg(0))
            }
            (Type::List(elem_ty), "period_len") => {
                let wild = self.opt_elem_arg(named_code("wild").as_ref(), elem_ty);
                format!("aoclang::seq::period_len_list({refer}, {wild})")
            }
            (Type::List(elem_ty), "period") => {
                let wild = self.opt_elem_arg(named_code("wild").as_ref(), elem_ty);
                let fill = self.opt_elem_arg(named_code("fill").as_ref(), elem_ty);
                format!("aoclang::seq::period_list({refer}, {wild}, {fill})")
            }
            (Type::List(_), "rotate" | "roll") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_list({refer}, {}, {dir}, {line})",
                    arg(0)
                )
            }
            (Type::List(_), "rotate!" | "roll!") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                format!(
                    "aoclang::seq::rotate_list_mut(&mut {place}, {}, {dir}, {line})",
                    arg(0)
                )
            }
            (Type::List(elem_ty), "rotate_to" | "roll_to") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("aoclang::seq::rotate_to_list({refer}, {target_ref}, {dir}, {line})")
            }
            (Type::List(elem_ty), "rotate_to!" | "roll_to!") => {
                let dir = named_text("dir", "aoclang::seq::DIR_LEFT");
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!(
                    "aoclang::seq::rotate_to_list_mut(&mut {place}, {target_ref}, {dir}, {line})"
                )
            }
            (Type::List(_), "map") => {
                format!("aoclang::seq::map({refer}, {})", callback(&positional[0]))
            }
            (Type::List(_), "filter") => {
                format!(
                    "aoclang::seq::filter({refer}, {})",
                    callback(&positional[0])
                )
            }
            (Type::List(_), "reduce") => format!(
                "aoclang::seq::reduce({refer}, {}, {})",
                arg(1),
                callback(&positional[0])
            ),
            (Type::List(_), "fold") => format!(
                "aoclang::seq::fold({refer}, {}, {})",
                arg(0),
                callback(&positional[1])
            ),
            (Type::List(_), "scan") => format!(
                "aoclang::seq::scan({refer}, {}, {})",
                arg(0),
                callback(&positional[1])
            ),
            (Type::List(_), "windows") => {
                format!("aoclang::seq::windows({refer}, {}, {line})", arg(0))
            }
            (Type::List(_), "chunks") => {
                format!("aoclang::seq::chunks({refer}, {}, {line})", arg(0))
            }
            (Type::List(_), "take") => {
                format!("aoclang::seq::take({refer}, {}, {line})", arg(0))
            }
            (Type::List(_), "drop") => {
                format!("aoclang::seq::drop({refer}, {}, {line})", arg(0))
            }
            (Type::List(_), "enumerate") => format!("aoclang::seq::enumerate({refer})"),
            (Type::List(_), "indices") => format!("aoclang::seq::indices({refer})"),
            (Type::List(_), "flat_map") => format!(
                "aoclang::seq::flat_map({refer}, {})",
                callback(&positional[0])
            ),
            (Type::List(_), "filter_map") => {
                let is_null_ret = matches!(
                    &positional[0].ty,
                    Type::Func(_, ret) if matches!(**ret, Type::Null)
                );
                if is_null_ret {
                    let elem = match &ty {
                        Type::List(item) => rust_type(item),
                        _ => "()".to_string(),
                    };
                    let cb = self.fresh();
                    pre.push(stmt_line(format!(
                        "let mut {cb} = {};",
                        callback(&positional[0])
                    )));
                    format!(
                        "aoclang::seq::filter_map({refer}, |__x| {{ let _ = ({cb})(__x); None::<{elem}> }})"
                    )
                } else {
                    format!(
                        "aoclang::seq::filter_map({refer}, {})",
                        callback(&positional[0])
                    )
                }
            }
            (Type::List(_), "find") => format!(
                "aoclang::seq::find_first({refer}, {})",
                callback(&positional[0])
            ),
            (Type::List(_), "partition") => format!(
                "aoclang::seq::partition({refer}, {})",
                callback(&positional[0])
            ),
            (Type::List(_), "rle") => format!("aoclang::seq::rle({refer})"),
            (Type::List(_), "any") => {
                format!(
                    "aoclang::seq::any_by({refer}, {})",
                    callback(&positional[0])
                )
            }
            (Type::List(_), "all") => {
                format!(
                    "aoclang::seq::all_by({refer}, {})",
                    callback(&positional[0])
                )
            }
            (Type::List(_), "count_if") => format!(
                "aoclang::seq::count_if({refer}, {})",
                callback(&positional[0])
            ),
            (Type::List(_), "count_distinct_by") => format!(
                "aoclang::seq::count_distinct_by({refer}, {})",
                callback(&positional[0])
            ),
            (Type::List(_), "to_set") => format!("aoclang::seq::to_set({refer})"),
            (Type::List(_), "to_list") => format!("({place}).clone()"),
            (Type::List(elem), "join") => {
                let sep_expr = if positional.is_empty() {
                    "\"\"".to_string()
                } else {
                    format!("({}).as_str()", positional[0].place())
                };
                match elem.as_ref() {
                    Type::Str => format!("({place}).join({sep_expr})"),
                    Type::Char => format!("aoclang::seq::join_chars({refer}, {sep_expr})"),
                    _ => format!("aoclang::seq::join_any({refer}, {sep_expr})"),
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
                    "aoclang::seq::get_or({refer}, {}, {default_ref})",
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
                rust_type(key)
            ),
            (Type::Dict(_, value), "values") => format!(
                "{place}.values().cloned().collect::<Vec<{}>>()",
                rust_type(value)
            ),
            (Type::Dict(..), "items") => format!("aoclang::seq::dict_items({refer})"),
            (Type::Dict(..), "most_common" | "least_common") => {
                let limit = if positional.len() == 1 {
                    format!("Some({})", arg(0))
                } else {
                    "None".to_string()
                };
                format!("aoclang::seq::{name}_dict({refer}, {limit}, {line})")
            }
            (Type::Dict(..), "pop") => format!(
                "{place}.remove({}).unwrap_or_else(|| aoclang::rt::fail({line}, \"pop: ключа нет в словаре\"))",
                arg_ref(0)
            ),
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
                format!("aoclang::seq::set_remove(&mut {place}, {target_ref}, {line})")
            }
            (Type::Set(elem_ty), "count") => {
                let target_ref = if is_optional(elem_ty)
                    && (positional[0].ty == Type::Null || !is_optional(&positional[0].ty))
                {
                    format!("&({})", self.stored(elem_ty, &positional[0]))
                } else {
                    arg_ref(0)
                };
                format!("aoclang::seq::set_count({refer}, {target_ref})")
            }
            (Type::Set(_), "sorted") => {
                let reverse = named_text("reverse", "false");
                let vec_ref = format!("&aoclang::seq::set_to_vec({refer})");
                match (named_code("key"), named_code("first")) {
                    (Some(key), Some(n)) => format!(
                        "aoclang::seq::sorted_by_first({vec_ref}, {}, {}, {reverse}, {line})",
                        callback(&key),
                        n.value()
                    ),
                    (None, Some(n)) => format!(
                        "aoclang::seq::sorted_first({vec_ref}, {}, {reverse}, {line})",
                        n.value()
                    ),
                    (Some(key), None) => format!(
                        "aoclang::seq::sorted_by({vec_ref}, {}, {reverse})",
                        callback(&key)
                    ),
                    (None, None) => format!("aoclang::seq::sorted({vec_ref}, {reverse})"),
                }
            }
            (Type::Set(_), "map") => {
                format!(
                    "aoclang::seq::set_map({refer}, {})",
                    callback(&positional[0])
                )
            }
            (Type::Set(_), "filter") => {
                format!(
                    "aoclang::seq::set_filter({refer}, {})",
                    callback(&positional[0])
                )
            }
            (Type::Set(_), "reduce") => format!(
                "aoclang::seq::set_reduce({refer}, {}, {})",
                arg(1),
                callback(&positional[0])
            ),
            (Type::Set(_), "fold") => format!(
                "aoclang::seq::set_fold({refer}, {}, {})",
                arg(0),
                callback(&positional[1])
            ),
            (Type::Set(_), "scan") => format!(
                "aoclang::seq::set_scan({refer}, {}, {})",
                arg(0),
                callback(&positional[1])
            ),
            (Type::Set(_), "windows") => format!(
                "aoclang::seq::windows(&aoclang::seq::set_to_vec({refer}), {}, {line})",
                arg(0)
            ),
            (Type::Set(_), "chunks") => format!(
                "aoclang::seq::chunks(&aoclang::seq::set_to_vec({refer}), {}, {line})",
                arg(0)
            ),
            (Type::Set(_), "take") => format!(
                "aoclang::seq::take(&aoclang::seq::set_to_vec({refer}), {}, {line})",
                arg(0)
            ),
            (Type::Set(_), "drop") => format!(
                "aoclang::seq::drop(&aoclang::seq::set_to_vec({refer}), {}, {line})",
                arg(0)
            ),
            (Type::Set(_), "enumerate") => {
                format!("aoclang::seq::enumerate(&aoclang::seq::set_to_vec({refer}))")
            }
            (Type::Set(_), "flat_map") => format!(
                "aoclang::seq::set_flat_map({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "filter_map") => {
                let is_null_ret = matches!(
                    &positional[0].ty,
                    Type::Func(_, ret) if matches!(**ret, Type::Null)
                );
                if is_null_ret {
                    let elem = match &ty {
                        Type::List(item) => rust_type(item),
                        _ => "()".to_string(),
                    };
                    let cb = self.fresh();
                    pre.push(stmt_line(format!(
                        "let mut {cb} = {};",
                        callback(&positional[0])
                    )));
                    format!(
                        "aoclang::seq::set_filter_map({refer}, |__x| {{ let _ = ({cb})(__x); None::<{elem}> }})"
                    )
                } else {
                    format!(
                        "aoclang::seq::set_filter_map({refer}, {})",
                        callback(&positional[0])
                    )
                }
            }
            (Type::Set(_), "find") => format!(
                "aoclang::seq::set_find_first({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "partition") => format!(
                "aoclang::seq::set_partition({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "rle") => {
                format!("aoclang::seq::rle(&aoclang::seq::set_to_vec({refer}))")
            }
            (Type::Set(_), "any") => format!(
                "aoclang::seq::set_any_by({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "all") => format!(
                "aoclang::seq::set_all_by({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "count_if") => format!(
                "aoclang::seq::set_count_if({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "count_distinct_by") => format!(
                "aoclang::seq::set_count_distinct_by({refer}, {})",
                callback(&positional[0])
            ),
            (Type::Set(_), "to_set") => format!("({place}).clone()"),
            (Type::Set(_), "to_list") => format!("aoclang::seq::set_to_vec({refer})"),
            (Type::Set(elem), "join") => {
                let sep_expr = if positional.is_empty() {
                    "\"\"".to_string()
                } else {
                    format!("({}).as_str()", positional[0].place())
                };
                match elem.as_ref() {
                    Type::Str => format!("aoclang::seq::set_to_vec({refer}).join({sep_expr})"),
                    Type::Char => format!(
                        "aoclang::seq::join_chars(&aoclang::seq::set_to_vec({refer}), {sep_expr})"
                    ),
                    _ => format!(
                        "aoclang::seq::join_any(&aoclang::seq::set_to_vec({refer}), {sep_expr})"
                    ),
                }
            }
            (Type::Str, "code") => format!("aoclang::rt::code_str({refer}, {line})"),
            (Type::Char, "code") => format!("({} as u32 as i64)", arg_of(&r)),
            (Type::Int, "chr") => format!("aoclang::rt::chr({}, {line})", arg_of(&r)),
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
                let passable = passable_text(&named_code("passable"));
                let diag = named_text("diag", "false");
                format!("{place}.bfs({}, {passable}, {diag})", arg(0))
            }
            (Type::Grid, "bfs_multi") => {
                let passable = passable_text(&named_code("passable"));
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
                    Type::Func(_, ret) if matches!(**ret, Type::Opt(_)) => callback(&positional[1]),
                    Type::Func(_, ret) if matches!(**ret, Type::Null) => {
                        let cb = self.fresh();
                        pre.push(stmt_line(format!(
                            "let mut {cb} = {};",
                            callback(&positional[1])
                        )));
                        format!(
                            "|__a: &char, __b: &char| {{ let _ = ({cb})(__a, __b); None::<i64> }}"
                        )
                    }
                    _ => {
                        let cb = self.fresh();
                        pre.push(stmt_line(format!(
                            "let mut {cb} = {};",
                            callback(&positional[1])
                        )));
                        format!("|__a: &char, __b: &char| Some(({cb})(__a, __b))")
                    }
                };
                format!("{place}.dijkstra({}, {cost_fn}, {diag}, {line})", arg(0))
            }
            (Type::Grid, "path") => {
                let passable = passable_text(&named_code("passable"));
                let diag = named_text("diag", "false");
                format!("{place}.path({}, {}, {passable}, {diag})", arg(0), arg(1))
            }
            (Type::Grid, "regions") => {
                let diag = named_text("diag", "false");
                format!("{place}.regions({diag})")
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
                let should_snapshot = !matches!(code.ty, Type::Func(..))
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
        let mut dir = "aoclang::seq::DIR_LEFT".to_string();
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
        let slice_ref = |index: usize| -> String {
            match &codes[index].ty {
                Type::Set(_) => format!("&aoclang::seq::set_to_vec({})", codes[index].refer()),
                _ => codes[index].refer(),
            }
        };
        let text = match name {
            "len" => match &codes[0].ty {
                Type::Grid => format!("(({}.w * {}.h) as i64)", codes[0].place(), codes[0].place()),
                Type::AABox(_) => format!("{}.cells({line})", codes[0].place()),
                Type::Str => format!("({}.chars().count() as i64)", codes[0].place()),
                _ => format!("({}.len() as i64)", codes[0].place()),
            },
            "sum" => match &codes[0].ty {
                Type::Set(_) => {
                    let kind = if element(0) == Type::Bool {
                        "bool"
                    } else {
                        "int"
                    };
                    format!("aoclang::seq::sum_set_{kind}({})", refer(0))
                }
                _ => {
                    let kind = if element(0) == Type::Bool {
                        "bool"
                    } else {
                        suffix(0)
                    };
                    format!("aoclang::seq::sum_{kind}({})", refer(0))
                }
            },
            "prod" => match &codes[0].ty {
                Type::Set(_) => format!("aoclang::seq::prod_set_int({})", refer(0)),
                _ => format!("aoclang::seq::prod_{}({})", suffix(0), refer(0)),
            },
            "mean" => format!("aoclang::seq::mean_{}({}, {line})", suffix(0), slice_ref(0)),
            "median" => {
                if element(0) == Type::Float {
                    format!("aoclang::seq::median_float({}, {line})", slice_ref(0))
                } else {
                    format!("aoclang::seq::median({}, {line})", slice_ref(0))
                }
            }
            "cumsum" | "diff" => format!("aoclang::seq::{name}_{}({})", suffix(0), slice_ref(0)),
            "find" => format!("aoclang::seq::find({})", refer(0)),
            "all" | "any" => format!("({}).iter().{name}(|b| *b)", codes[0].place()),
            "sorted" => match (&key, &first) {
                (Some(key), Some(n)) => format!(
                    "aoclang::seq::sorted_by_first({}, {}, {}, {reverse}, {line})",
                    slice_ref(0),
                    callback(key),
                    n.value()
                ),
                (None, Some(n)) => format!(
                    "aoclang::seq::sorted_first({}, {}, {reverse}, {line})",
                    slice_ref(0),
                    n.value()
                ),
                (Some(key), None) => format!(
                    "aoclang::seq::sorted_by({}, {}, {reverse})",
                    slice_ref(0),
                    callback(key)
                ),
                (None, None) => format!("aoclang::seq::sorted({}, {reverse})", slice_ref(0)),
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
                    (Some(key), Some(n)) => format!(
                        "aoclang::seq::sort_by_first(&mut {place0}, {}, {}, {reverse}, {line})",
                        callback(key),
                        n.value()
                    ),
                    (None, Some(n)) => format!(
                        "aoclang::seq::sort_first(&mut {place0}, {}, {reverse}, {line})",
                        n.value()
                    ),
                    (Some(key), None) => format!(
                        "aoclang::seq::sort_by(&mut {place0}, {}, {reverse})",
                        callback(key)
                    ),
                    (None, None) => format!("aoclang::seq::sort(&mut {place0}, {reverse})"),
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
                _ => format!("aoclang::seq::reversed({})", refer(0)),
            },
            "repeat_to" => match &codes[0].ty {
                Type::Str => format!(
                    "aoclang::seq::repeat_to_str({}, {}, {line})",
                    refer(0),
                    value(1)
                ),
                _ => format!(
                    "aoclang::seq::repeat_to_list({}, {}, {line})",
                    refer(0),
                    value(1)
                ),
            },
            "period_len" => match &codes[0].ty {
                Type::Str => {
                    let wild = opt_char_arg(wild_code.as_ref());
                    format!("aoclang::seq::period_len_str({}, {wild})", refer(0))
                }
                Type::List(elem_ty) => {
                    let wild = self.opt_elem_arg(wild_code.as_ref(), elem_ty);
                    format!("aoclang::seq::period_len_list({}, {wild})", refer(0))
                }
                _ => unreachable!("period_len у списка или строки"),
            },
            "period" => match &codes[0].ty {
                Type::Str => {
                    let wild = opt_char_arg(wild_code.as_ref());
                    let fill = opt_char_arg(fill_code.as_ref());
                    format!("aoclang::seq::period_str({}, {wild}, {fill})", refer(0))
                }
                Type::List(elem_ty) => {
                    let wild = self.opt_elem_arg(wild_code.as_ref(), elem_ty);
                    let fill = self.opt_elem_arg(fill_code.as_ref(), elem_ty);
                    format!("aoclang::seq::period_list({}, {wild}, {fill})", refer(0))
                }
                _ => unreachable!("period у списка или строки"),
            },
            "rotate" | "roll" => match &codes[0].ty {
                Type::Str => format!(
                    "aoclang::seq::rotate_str({}, {}, {dir}, {line})",
                    refer(0),
                    value(1)
                ),
                _ => format!(
                    "aoclang::seq::rotate_list({}, {}, {dir}, {line})",
                    refer(0),
                    value(1)
                ),
            },
            "rotate!" | "roll!" => {
                let place0 = match &codes[0].val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => codes[0].place(),
                };
                match &codes[0].ty {
                    Type::Str => format!(
                        "aoclang::seq::rotate_str_mut(&mut {place0}, {}, {dir}, {line})",
                        value(1)
                    ),
                    _ => format!(
                        "aoclang::seq::rotate_list_mut(&mut {place0}, {}, {dir}, {line})",
                        value(1)
                    ),
                }
            }
            "rotate_to" | "roll_to" => match &codes[0].ty {
                Type::Str => format!(
                    "aoclang::seq::rotate_to_str({}, {}, {dir}, {line})",
                    refer(0),
                    char_arg(&codes[1])
                ),
                Type::List(elem_ty) => {
                    let target_ref = if is_optional(elem_ty)
                        && (codes[1].ty == Type::Null || !is_optional(&codes[1].ty))
                    {
                        format!("&({})", self.stored(elem_ty, &codes[1]))
                    } else {
                        refer(1)
                    };
                    format!(
                        "aoclang::seq::rotate_to_list({}, {target_ref}, {dir}, {line})",
                        refer(0)
                    )
                }
                _ => format!(
                    "aoclang::seq::rotate_to_list({}, {}, {dir}, {line})",
                    refer(0),
                    refer(1)
                ),
            },
            "rotate_to!" | "roll_to!" => {
                let place0 = match &codes[0].val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => codes[0].place(),
                };
                match &codes[0].ty {
                    Type::Str => format!(
                        "aoclang::seq::rotate_to_str_mut(&mut {place0}, {}, {dir}, {line})",
                        char_arg(&codes[1])
                    ),
                    Type::List(elem_ty) => {
                        let target_ref = if is_optional(elem_ty)
                            && (codes[1].ty == Type::Null || !is_optional(&codes[1].ty))
                        {
                            format!("&({})", self.stored(elem_ty, &codes[1]))
                        } else {
                            refer(1)
                        };
                        format!(
                            "aoclang::seq::rotate_to_list_mut(&mut {place0}, {target_ref}, {dir}, {line})"
                        )
                    }
                    _ => format!(
                        "aoclang::seq::rotate_to_list_mut(&mut {place0}, {}, {dir}, {line})",
                        refer(1)
                    ),
                }
            }
            "zip" => {
                let count = codes.len();
                let refs = (0..count).map(slice_ref).collect::<Vec<_>>();
                format!("aoclang::seq::zip{count}({})", refs.join(", "))
            }
            "pairs" => format!("aoclang::seq::pairs({})", slice_ref(0)),
            "triples" => format!("aoclang::seq::triples({})", slice_ref(0)),
            "windows" => format!(
                "aoclang::seq::windows({}, {}, {line})",
                slice_ref(0),
                value(1)
            ),
            "chunks" => format!(
                "aoclang::seq::chunks({}, {}, {line})",
                slice_ref(0),
                value(1)
            ),
            "take" => format!("aoclang::seq::take({}, {}, {line})", slice_ref(0), value(1)),
            "drop" => format!("aoclang::seq::drop({}, {}, {line})", slice_ref(0), value(1)),
            "enumerate" => format!("aoclang::seq::enumerate({})", slice_ref(0)),
            "rle" => format!("aoclang::seq::rle({})", slice_ref(0)),
            "count" => match (&codes[0].ty, codes.len()) {
                (Type::Set(_), 1) => format!("aoclang::seq::sum_set_bool({})", refer(0)),
                (Type::Set(_), _) => format!(
                    "aoclang::seq::set_count_if({}, {})",
                    refer(0),
                    callback(&codes[1])
                ),
                (_, 1) => format!("aoclang::seq::sum_bool({})", refer(0)),
                _ => format!(
                    "aoclang::seq::count_if({}, {})",
                    refer(0),
                    callback(&codes[1])
                ),
            },
            "most_common" | "least_common" => {
                let limit = if codes.len() == 2 {
                    format!("Some({})", value(1))
                } else {
                    "None".to_string()
                };
                match &codes[0].ty {
                    Type::Dict(..) => {
                        format!("aoclang::seq::{name}_dict({}, {limit}, {line})", refer(0))
                    }
                    _ => format!(
                        "aoclang::seq::{name}_list({}, {limit}, {line})",
                        slice_ref(0)
                    ),
                }
            }
            "count_by" => format!("aoclang::seq::count_by({})", slice_ref(0)),
            "group_by" => format!(
                "aoclang::seq::group_by({}, {})",
                slice_ref(0),
                callback(&codes[1])
            ),
            "unique" => format!("aoclang::seq::unique({})", slice_ref(0)),
            "transpose" => format!("aoclang::seq::transpose({}, {line})", refer(0)),
            "flatten" => match &codes[0].ty {
                Type::List(inner) if matches!(**inner, Type::List(_)) => {
                    format!("({}).concat()", codes[0].place())
                }
                _ => format!("aoclang::seq::flatten_iter({})", slice_ref(0)),
            },
            "repeat" if codes.len() == 3 => format!(
                "aoclang::sim::repeat({}, {}, {})",
                value(0),
                callback(&codes[1]),
                value(2)
            ),
            "repeat" => format!(
                "aoclang::seq::repeat_at({}, {}, {line})",
                refer(0),
                value(1)
            ),
            "set" => {
                if codes.is_empty() {
                    let elem_ty = match &ty {
                        Type::Set(item) => rust_type(item),
                        _ => "()".to_string(),
                    };
                    format!("std::collections::BTreeSet::<{elem_ty}>::new()")
                } else if matches!(codes[0].ty, Type::Set(_)) {
                    format!("({}).clone()", codes[0].place())
                } else {
                    format!("aoclang::seq::to_set({})", refer(0))
                }
            }
            "list" => {
                if codes.is_empty() {
                    let elem_ty = match &ty {
                        Type::List(item) => rust_type(item),
                        _ => "()".to_string(),
                    };
                    format!("Vec::<{elem_ty}>::new()")
                } else {
                    match &codes[0].ty {
                        Type::Str => {
                            format!("({}).chars().collect::<Vec<char>>()", codes[0].place())
                        }
                        Type::Set(_) => format!("aoclang::seq::set_to_vec({})", refer(0)),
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
            "sign" | "sqrt" | "floor" | "ceil" | "round" => self.math_text(name, &codes[0], line),
            "mod_pow" => format!(
                "aoclang::seq::mod_pow({}, {}, {}, {line})",
                value(0),
                value(1),
                value(2)
            ),
            "mod_inv" => format!("aoclang::seq::mod_inv({}, {})", value(0), value(1)),
            "digits" => {
                let base = if codes.len() == 2 {
                    value(1)
                } else {
                    "10i64".to_string()
                };
                format!("aoclang::seq::digits({}, {base}, {line})", value(0))
            }
            "from_digits" => {
                let base = if codes.len() == 2 {
                    value(1)
                } else {
                    "10i64".to_string()
                };
                format!("aoclang::seq::from_digits({}, {base}, {line})", refer(0))
            }
            "isqrt" => format!("aoclang::seq::isqrt({}, {line})", value(0)),
            "divisors" => format!("aoclang::seq::divisors({}, {line})", value(0)),
            "divmod" => format!("aoclang::seq::divmod({}, {}, {line})", value(0), value(1)),
            "clamp" => {
                let helper = if ty == Type::Float {
                    "clamp_float"
                } else {
                    "clamp_int"
                };
                format!(
                    "aoclang::seq::{helper}({}, {}, {}, {line})",
                    value(0),
                    value(1),
                    value(2)
                )
            }
            "shoelace" => format!("aoclang::seq::shoelace({})", refer(0)),
            "shoelace2" => format!("aoclang::seq::shoelace2_at({}, {line})", refer(0)),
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
            "bfs" => format!("aoclang::algo::bfs({}, {})", value(0), callback(&codes[1])),
            "bfs_multi" => format!(
                "aoclang::algo::bfs_multi({}, {})",
                slice_ref(0),
                callback(&codes[1])
            ),
            "dfs" => format!("aoclang::algo::dfs({}, {})", value(0), callback(&codes[1])),
            "dijkstra" => format!(
                "aoclang::algo::dijkstra_at({}, {}, {line})",
                value(0),
                callback(&codes[1])
            ),
            "path" => {
                if matches!(codes[1].ty, Type::Func(..)) {
                    format!(
                        "aoclang::algo::path_by({}, {}, {})",
                        value(0),
                        callback(&codes[1]),
                        callback(&codes[2])
                    )
                } else {
                    format!(
                        "aoclang::algo::path({}, {}, {})",
                        value(0),
                        value(1),
                        callback(&codes[2])
                    )
                }
            }
            "dijkstra_path" | "dijkstra_best" => {
                let goal_fn = if matches!(codes[1].ty, Type::Func(..)) {
                    callback(&codes[1])
                } else {
                    let g = self.fresh();
                    pre.push(stmt_line(format!("let {g} = {};", value(1))));
                    format!("|__v| *__v == {g}")
                };
                format!(
                    "aoclang::algo::{name}({}, {goal_fn}, {}, {line})",
                    value(0),
                    callback(&codes[2])
                )
            }
            "astar" => {
                let goal_fn = if matches!(codes[1].ty, Type::Func(..)) {
                    callback(&codes[1])
                } else {
                    let g = self.fresh();
                    pre.push(stmt_line(format!("let {g} = {};", value(1))));
                    format!("|__v| *__v == {g}")
                };
                format!(
                    "aoclang::algo::astar({}, {goal_fn}, {}, {}, {line})",
                    value(0),
                    callback(&codes[2]),
                    callback(&codes[3])
                )
            }
            "graph" | "digraph" | "wgraph" | "wdigraph" => {
                format!("aoclang::algo::{name}({})", slice_ref(0))
            }
            "count_paths" => format!(
                "aoclang::algo::count_paths({}, {}, {}, {line})",
                value(0),
                value(1),
                callback(&codes[2])
            ),
            "max_clique" => format!("aoclang::algo::max_clique({})", refer(0)),
            "bsearch" => {
                let pred_var = self.fresh();
                pre.push(stmt_line(format!(
                    "let mut {pred_var} = {};",
                    callback(&codes[2])
                )));
                format!(
                    "aoclang::algo::bsearch({}, {}, |__x| ({pred_var})(&__x))",
                    value(0),
                    value(1)
                )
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
                callback(&codes[1])
            ),
            "toposort" => format!("aoclang::algo::toposort({}, {})", refer(0), refer(1)),
            "fixpoint" => format!(
                "aoclang::sim::fixpoint({}, {})",
                value(0),
                callback(&codes[1])
            ),
            "cycle" => format!("aoclang::sim::cycle({}, {})", value(0), callback(&codes[1])),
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
            "gcd" => format!("aoclang::seq::gcd_at({}, {}, {line})", value(0), value(1)),
            "lcm" => format!("aoclang::seq::lcm_at({}, {line})", slice_ref(0)),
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
        let scalar = |x: &str, ty: &Type| -> String {
            match (name, ty) {
                ("sign", Type::Float) => format!("aoclang::rt::sign_float({x})"),
                ("sign", _) => format!("({x}).signum()"),
                ("sqrt", Type::Float) => format!("({x}.sqrt())"),
                ("sqrt", _) => format!("((({x}) as f64).sqrt())"),
                ("floor", Type::Float) => format!("aoclang::rt::rounded_int({x}.floor(), {line})"),
                ("ceil", Type::Float) => format!("aoclang::rt::rounded_int({x}.ceil(), {line})"),
                ("round", Type::Float) => format!("aoclang::rt::rounded_int({x}.round(), {line})"),
                // целое остаётся целым
                _ => x.to_string(),
            }
        };
        match &code.ty {
            Type::List(item) => {
                format!(
                    "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                    code.place(),
                    scalar("x", item)
                )
            }
            Type::Set(item) => {
                if name == "sqrt" {
                    format!(
                        "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                        code.place(),
                        scalar("x", item)
                    )
                } else {
                    format!(
                        "({}).iter().copied().map(|x| {}).collect::<std::collections::BTreeSet<_>>()",
                        code.place(),
                        scalar("x", item)
                    )
                }
            }
            _ => scalar(&code.value(), &code.ty),
        }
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

/// Аргумент `passable`: замыкание или `None`.
fn passable_text(key: &Option<Code>) -> String {
    match key {
        Some(code) => format!("Some({})", callback(code)),
        None => "None::<fn(&char, &char) -> bool>".to_string(),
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
