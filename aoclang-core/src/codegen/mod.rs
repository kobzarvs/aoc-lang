//! Генерация Rust по синтаксическому дереву и результату вывода типов.
//!
//! Каждое выражение превращается в подготовку — строки операторов с отступом относительно строки
//! оператора, по временной переменной на каждый вызов, слева направо — и в итоговое выражение.
//! Итоговое выражение знает свою форму: «место» (переменная, элемент контейнера), «по ссылке»
//! и «по значению» (с копированием, когда тип некопируемый). Благодаря этому присваивание копирует,
//! а чтение не копирует лишнего. Данные (коллекции, методы, включения, стрелочные функции) — в `data`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use crate::ast::*;
use crate::infer::{Analysis, ParamMode, Scope, is_lambda, rust_ident};
use crate::types::Type;

mod data;
mod dataset;
mod geom;
#[cfg(test)]
mod tests;

/// Сгенерированный код не обязан быть безупречным для rustc: переменные объявлены заранее,
/// поэтому часть присваиваний «не используется», а имена пользователя могут нарушать змеиный регистр.
const ALLOW: &str = "#[allow(unused_mut, unused_variables, unused_assignments, unused_parens, \
     unused_braces, unreachable_code, non_snake_case, dead_code, clippy::all)]";

const INDENT: &str = "    ";

/// Сгенерированный код программы `name`.
pub fn generate(name: &str, program: &Program, analysis: &Analysis) -> String {
    let mut generator = Gen::new(program, analysis);
    generator.module(name);
    generator.out
}

/// Строка подготовки: отступ относительно строки оператора и текст.
#[derive(Clone, Debug)]
struct Line(usize, String);

fn stmt_line(text: impl Into<String>) -> Line {
    Line(0, text.into())
}

fn deep(level: usize, text: impl Into<String>) -> Line {
    Line(level, text.into())
}

/// Строки подготовки на `by` уровней глубже.
fn shift(mut pre: Vec<Line>, by: usize) -> Vec<Line> {
    for Line(rel, _) in &mut pre {
        *rel += by;
    }
    pre
}

fn is_temp_ident(s: &str) -> bool {
    s.strip_prefix("__t")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn is_rust_quoted(s: &str, quote: u8) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != quote || bytes[bytes.len() - 1] != quote {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() - 1 {
        if bytes[i] == b'\\' {
            i += 2;
            if i > bytes.len() - 1 {
                return false;
            }
        } else if bytes[i] == quote {
            return false;
        } else {
            i += 1;
        }
    }
    true
}

fn is_numeric_literal(s: &str) -> bool {
    let Some(body) = s.strip_suffix("i64").or_else(|| s.strip_suffix("f64")) else {
        return false;
    };
    let body = body.strip_prefix('-').unwrap_or(body);
    if body.is_empty() {
        return false;
    }
    let mut bytes = body.bytes().peekable();
    let mut has_digits = false;
    while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
        has_digits = true;
        bytes.next();
    }
    if !has_digits {
        return false;
    }
    if bytes.peek() == Some(&b'.') {
        bytes.next();
        let mut frac_digits = false;
        while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
            frac_digits = true;
            bytes.next();
        }
        if !frac_digits {
            return false;
        }
    }
    if matches!(bytes.peek(), Some(b'e' | b'E')) {
        bytes.next();
        if matches!(bytes.peek(), Some(b'+' | b'-')) {
            bytes.next();
        }
        let mut exp_digits = false;
        while bytes.peek().is_some_and(|b| b.is_ascii_digit()) {
            exp_digits = true;
            bytes.next();
        }
        if !exp_digits {
            return false;
        }
    }
    bytes.next().is_none()
}

fn is_pure_literal(s: &str, ty: &Type) -> bool {
    if matches!(
        s,
        "true" | "false" | "()" | "f64::NAN" | "f64::INFINITY" | "f64::NEG_INFINITY"
    ) {
        return true;
    }
    if *ty == Type::Null && s.starts_with("None::<") && s.ends_with('>') {
        return true;
    }
    if let Some(inner) = s
        .strip_prefix("String::from(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return is_rust_quoted(inner, b'"');
    }
    if is_rust_quoted(s, b'\'') {
        return true;
    }
    is_numeric_literal(s)
}

/// Выражение уже заморожено во временной переменной или чистом литерале и не зависит от
/// изменяемого состояния программы (последующие побочные эффекты не могут его исказить).
fn is_frozen(code: &Code) -> bool {
    if matches!(code.ty, Type::Unit) {
        return true;
    }
    if code.deferred_effect {
        return false;
    }
    let Val::Owned(s) = &code.val else {
        return false;
    };
    if matches!(code.ty, Type::Func(..)) && s.starts_with('|') {
        return true;
    }
    is_temp_ident(s) || is_pure_literal(s, &code.ty)
}

/// Как получить значение выражения.
#[derive(Clone, Debug)]
enum Val {
    /// Место: переменная или элемент контейнера — читается и пишется без копирования.
    Place(String),
    /// Выражение типа `&T` (проверенное значение «может отсутствовать», элемент по индексу).
    Ref(String),
    /// Готовое значение во владении; использовать один раз.
    Owned(String),
}

/// Результат выражения: подготовка, итоговое выражение и его тип.
#[derive(Clone, Debug)]
struct Code {
    pre: Vec<Line>,
    val: Val,
    ty: Type,
    /// Внутри `val` есть отложенный побочный эффект (ленивая ветка `if`, `and`/`or`, цепочка сравнений).
    deferred_effect: bool,
}

impl Code {
    fn owned(text: impl Into<String>, ty: Type) -> Self {
        Code {
            pre: Vec::new(),
            val: Val::Owned(text.into()),
            ty,
            deferred_effect: false,
        }
    }

    fn unit(pre: Vec<Line>) -> Self {
        Code {
            pre,
            val: Val::Owned("()".to_string()),
            ty: Type::Unit,
            deferred_effect: false,
        }
    }

    fn has_effect(&self) -> bool {
        !self.pre.is_empty() || self.deferred_effect
    }

    /// Значение для чтения или записи (без копирования).
    fn place(&self) -> String {
        match &self.val {
            Val::Place(s) => s.clone(),
            Val::Ref(s) => format!("(*{s})"),
            Val::Owned(s) => s.clone(),
        }
    }

    /// Заимствование `&T`.
    fn refer(&self) -> String {
        match &self.val {
            Val::Place(s) => format!("&{s}"),
            Val::Ref(s) => s.clone(),
            Val::Owned(s) => format!("&({s})"),
        }
    }

    /// Изменяемое заимствование `&mut T` (для параметра, который функция меняет).
    fn mut_ref(&self) -> String {
        match &self.val {
            Val::Place(s) => format!("&mut {s}"),
            Val::Ref(s) => format!("&mut (*{s})"),
            Val::Owned(s) => format!("&mut ({s})"),
        }
    }

    /// Значение во владении: некопируемое копируется явно.
    fn value(&self) -> String {
        match &self.val {
            Val::Owned(s) => s.clone(),
            val if is_copy(&self.ty) => Code {
                pre: Vec::new(),
                val: val.clone(),
                ty: self.ty.clone(),
                deferred_effect: false,
            }
            .place(),
            // выражение-ссылка разыменовывается до клонирования: `(&t).clone()` клонировал бы
            // ссылку; место берётся в скобки — `&t.0.clone()` тоже клонирует ссылку
            Val::Ref(s) => format!("(*({s})).clone()"),
            Val::Place(s) => format!("({s}).clone()"),
        }
    }

    /// Значение как выражение; подготовка выполняется внутри блока — для ветвления и короткого
    /// замыкания. `level` — отступ строки, в которой стоит выражение.
    fn block(&self, level: usize) -> String {
        let value = self.value();
        if self.pre.is_empty() {
            return value;
        }
        let mut text = String::from("{\n");
        for Line(rel, statement) in &self.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(level + 1 + rel));
        }
        let _ = write!(
            text,
            "{}{value}\n{}}}",
            INDENT.repeat(level),
            INDENT.repeat(level)
        );
        text
    }
}

/// Тип языка в типе Rust.
pub fn rust_type(ty: &Type) -> String {
    match ty {
        Type::Int => "i64".to_string(),
        Type::Float => "f64".to_string(),
        Type::Bool => "bool".to_string(),
        Type::Char => "char".to_string(),
        Type::Str => "String".to_string(),
        Type::Grid => "aoclang::Grid".to_string(),
        Type::RectIndex => "aoclang::RectIndex".to_string(),
        Type::AABox(d) => format!("aoclang::AABox<{d}>"),
        Type::Segment(d) => format!("aoclang::Segment<{d}>"),
        Type::Ray(d) => format!("aoclang::Ray<{d}>"),
        Type::Line(d) => format!("aoclang::Line<{d}>"),
        Type::Ball(d) => format!("aoclang::Ball<{d}>"),
        Type::Unit => "()".to_string(),
        Type::Null => "Option<()>".to_string(),
        Type::Error | Type::Var(_) | Type::Never => "()".to_string(),
        Type::Func(params, ret) => {
            let mut parts: Vec<String> = params.iter().map(rust_type).collect();
            parts.push(rust_type(ret));
            format!("aoclang::rt::Func{}<{}>", params.len(), parts.join(", "))
        }
        Type::List(item) => format!("Vec<{}>", rust_type(item)),
        Type::Tuple(items) => {
            let parts = items.iter().map(rust_type).collect::<Vec<_>>().join(", ");
            format!("({parts},)")
        }
        Type::Dict(key, value) => format!(
            "std::collections::BTreeMap<{}, {}>",
            rust_type(key),
            rust_type(value)
        ),
        Type::Set(item) => format!("std::collections::BTreeSet<{}>", rust_type(item)),
        Type::Opt(inner) => format!("Option<{}>", rust_type(inner)),
    }
}

/// Копируется ли значение присваиванием само (числа, символы, логические, кортежи из них).
pub(crate) fn is_copy(ty: &Type) -> bool {
    match ty {
        Type::Int
        | Type::Float
        | Type::Bool
        | Type::Char
        | Type::AABox(_)
        | Type::Segment(_)
        | Type::Ray(_)
        | Type::Line(_)
        | Type::Ball(_)
        | Type::Unit
        | Type::Null
        | Type::Never => true,
        Type::Tuple(items) => items.iter().all(is_copy),
        Type::Opt(inner) => is_copy(inner),
        _ => false,
    }
}

/// Начальное значение переменной: читается только после присваивания, поэтому любое.
fn default_value(ty: &Type) -> String {
    match ty {
        Type::Int => "0".to_string(),
        Type::Float => "0.0".to_string(),
        Type::Bool => "false".to_string(),
        Type::Char => "' '".to_string(),
        Type::Str => "String::new()".to_string(),
        Type::List(_) => "Vec::new()".to_string(),
        Type::Dict(_, _) => "std::collections::BTreeMap::new()".to_string(),
        Type::Set(_) => "std::collections::BTreeSet::new()".to_string(),
        Type::Tuple(items) => format!(
            "({})",
            items
                .iter()
                .map(default_value)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Type::Opt(_) | Type::Null => "None".to_string(),
        Type::Grid => "aoclang::Grid::default()".to_string(),
        Type::RectIndex => "aoclang::RectIndex::default()".to_string(),
        Type::AABox(d) => format!("aoclang::AABox::<{d}>::default()"),
        Type::Segment(d) => format!("aoclang::Segment::<{d}>::default()"),
        Type::Ray(d) => format!("aoclang::Ray::<{d}>::default()"),
        Type::Line(d) => format!("aoclang::Line::<{d}>::default()"),
        Type::Ball(d) => format!("aoclang::Ball::<{d}>::default()"),
        Type::Func(params, ret) => {
            let mut parts: Vec<String> = params.iter().map(rust_type).collect();
            parts.push(rust_type(ret));
            format!(
                "aoclang::rt::Func{}::<{}>::empty()",
                params.len(),
                parts.join(", ")
            )
        }
        Type::Unit | Type::Error | Type::Var(_) | Type::Never => "()".to_string(),
    }
}

fn float_literal(value: f64) -> String {
    if value.is_nan() {
        "f64::NAN".to_string()
    } else if value.is_infinite() {
        if value > 0.0 {
            "f64::INFINITY".to_string()
        } else {
            "f64::NEG_INFINITY".to_string()
        }
    } else {
        // суффикс типа отделяет литерал от следующего вызова метода: 5.5f64.abs()
        format!("{value:?}f64")
    }
}

fn cmp_operator(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "==",
        CmpOp::Ne => "!=",
        CmpOp::Lt => "<",
        CmpOp::Le => "<=",
        CmpOp::Gt => ">",
        CmpOp::Ge => ">=",
        CmpOp::In | CmpOp::NotIn => unreachable!("операция in — в data"),
    }
}

fn section_number(kind: SectionKind) -> u8 {
    match kind {
        SectionKind::Part1 => 1,
        SectionKind::Part2 => 2,
        SectionKind::Const | SectionKind::Common => 0,
    }
}

fn section_scope(kind: SectionKind) -> Scope {
    match kind {
        SectionKind::Const | SectionKind::Common => Scope::Common,
        other => Scope::Part(other),
    }
}

fn scope_section(scope: &Scope) -> SectionKind {
    match scope {
        Scope::Common => SectionKind::Common,
        Scope::Part(kind) => *kind,
        Scope::Fn { section, .. } => *section,
    }
}

fn scope_of(scope: &Scope) -> Scope {
    match scope {
        Scope::Fn { section, .. } => section_scope(*section),
        other => other.clone(),
    }
}

fn is_optional(ty: &Type) -> bool {
    matches!(ty, Type::Opt(_) | Type::Null)
}

/// Имя функции в Rust: в разных секциях могут быть одноимённые функции.
fn rust_fn_name(owner: &Scope, name: &str) -> String {
    match owner {
        Scope::Common => format!("aoc_fn_common_{name}"),
        Scope::Part(kind) => format!("aoc_fn_part{}_{}", section_number(*kind), name),
        Scope::Fn { .. } => unreachable!("владелец функции — секция"),
    }
}

/// Стабильные строковые переменные и кэши `RectIndex` внутри одного цикла или включения.
struct LoopStrings {
    id: usize,
    scope: Scope,
    rebound: HashSet<String>,
    modified: HashSet<String>,
    iteration_names: Vec<String>,
    caches: BTreeSet<String>,
    rect_caches: BTreeSet<String>,
}

impl LoopStrings {
    fn declarations(self) -> impl Iterator<Item = String> {
        let chars = self
            .caches
            .into_iter()
            .map(|name| format!("let {name} = std::cell::OnceCell::<Vec<char>>::new();"));
        let rects = self
            .rect_caches
            .into_iter()
            .map(|name| format!("let {name} = aoclang::rt::LoopRectCache::new();"));
        chars.chain(rects)
    }
}

struct Gen<'a> {
    program: &'a Program,
    analysis: &'a Analysis,
    out: String,
    indent: usize,
    temp: usize,
    /// Цепочка областей видимости, последняя — текущая (стрелочная функция вложена в функцию).
    scopes: Vec<Scope>,
    /// Тело секции const: константы — поля строящейся структуры `__const_init`.
    building_const: bool,
    /// Тело общей секции: общие переменные — поля строящейся структуры `c`.
    building_common: bool,
    /// Тип результата текущей функции без «может отсутствовать»; для частей — отсутствие значения.
    ret: Type,
    may_return_null: bool,
    /// Общие переменные в алфавитном порядке.
    common: Vec<String>,
    /// Параметры текущей функции (или стрелочной функции), хранящиеся по ссылке, и изменяемые из них.
    by_ref: HashSet<String>,
    by_mut: HashSet<String>,
    /// Общие переменные, захваченные по значению в снимки текущей сохранённой стрелочной функции.
    captured_common: HashSet<String>,
    /// Общая структура захвачена во владение (внутри сохранённой стрелочной функции).
    ctx_owned: bool,
    loop_strings: Vec<LoopStrings>,
    loop_id: usize,
    /// Имя источника активного for, его исходное место и ячейка для первого переприсваивания.
    loop_sources: Vec<(String, String, String)>,
    /// Функции, которым общая структура нужна изменяемой.
    ctx_mut: HashSet<(Scope, String)>,
}

impl<'a> Gen<'a> {
    fn new(program: &'a Program, analysis: &'a Analysis) -> Self {
        // поля структуры — общие переменные; имена циклов и включений общей секции — её локальные
        let mut common: Vec<String> = analysis
            .vars
            .keys()
            .filter(|(scope, name)| *scope == Scope::Common && !name.contains('#'))
            .map(|(_, name)| name.clone())
            .collect();
        common.sort();
        let common_set: BTreeSet<String> = common.iter().cloned().collect();
        let ctx_mut = crate::params::ctx_mutable(
            program,
            &analysis.functions,
            &analysis.lowered,
            &analysis.mutated_where,
            &analysis.lambda_roots,
            &common_set,
        );
        Gen {
            program,
            analysis,
            out: String::new(),
            indent: 0,
            temp: 0,
            scopes: Vec::new(),
            building_const: false,
            building_common: false,
            ret: Type::Unit,
            may_return_null: false,
            common,
            by_ref: HashSet::new(),
            by_mut: HashSet::new(),
            captured_common: HashSet::new(),
            ctx_owned: false,
            loop_strings: Vec::new(),
            loop_id: 0,
            loop_sources: Vec::new(),
            ctx_mut,
        }
    }

    fn has_common(&self) -> bool {
        !self.common.is_empty()
    }

    fn scope(&self) -> Scope {
        self.scopes.last().expect("есть текущая область").clone()
    }

    // ---------------------------------------------------------------- вывод

    fn line(&mut self, text: &str) {
        self.line_at(self.indent, text);
    }

    fn line_at(&mut self, indent: usize, text: &str) {
        for _ in 0..indent {
            self.out.push_str(INDENT);
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// Печатает подготовку выражения в текущем блоке.
    fn emit(&mut self, code: &Code) {
        for Line(rel, statement) in &code.pre {
            self.line_at(self.indent + rel, statement);
        }
    }

    fn fresh(&mut self) -> String {
        self.temp += 1;
        format!("__t{}", self.temp)
    }

    fn ty(&self, expr: &Expr) -> Type {
        self.analysis
            .expr_types
            .get(&expr.id)
            .cloned()
            .unwrap_or_else(|| panic!("тип выражения в строке {} выведен", expr.line))
    }

    /// Вызов во временную переменную; отсутствие значения — просто оператор.
    fn result(&mut self, text: String, ty: Type, pre: Vec<Line>) -> Code {
        let mut pre = pre;
        if ty == Type::Unit {
            pre.push(stmt_line(format!("{text};")));
            Code::unit(pre)
        } else {
            let temp = self.fresh();
            pre.push(stmt_line(format!("let mut {temp} = {text};")));
            Code {
                pre,
                val: Val::Owned(temp),
                ty,
                deferred_effect: false,
            }
        }
    }

    /// Результат выражения, вычисление которого заведомо завершилось расходящимся подвыражением (`fail`).
    fn never_code(&mut self, mut pre: Vec<Line>, ty: Type) -> Code {
        if ty == Type::Unit {
            Code::unit(pre)
        } else {
            let temp = self.fresh();
            pre.push(stmt_line(format!(
                "let mut {temp}: {} = unreachable!();",
                rust_type(&ty)
            )));
            Code {
                pre,
                val: Val::Owned(temp),
                ty,
                deferred_effect: false,
            }
        }
    }

    /// То же, что `never_code`, но сначала исполняет любые ленивые `Never`-значения (например `if c { fail(..) } else { fail(..) }`),
    /// чьё расхождение лежит в `val`, а не в `pre`.
    fn never_code_from(&mut self, mut pre: Vec<Line>, codes: &[Code], ty: Type) -> Code {
        for c in codes {
            if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                pre.push(stmt_line(format!("let _ = {};", c.value())));
            }
        }
        self.never_code(pre, ty)
    }

    fn touches_common_place(&self, code: &Code) -> bool {
        let place = code.place();
        place.contains("c.c_")
            || place.contains("__ctx.c_")
            || place.contains("c.__const.c_")
            || place.contains("__ctx.__const.c_")
    }

    fn expr_calls_ctx_mut(&self, expr: &Expr) -> bool {
        let mut found = false;
        crate::params::walk_expr(expr, &self.analysis.lowered, &mut |node| {
            if found {
                return;
            }
            if let ExprKind::Call { func, .. } = &node.kind
                && let ExprKind::Name(name) = &func.kind
                && !self.analysis.names.contains_key(&func.id)
                && let Some(key) = self.function_key(name)
                && self.ctx_mut.contains(&key)
            {
                found = true;
            }
        });
        found
    }

    fn inline_args_need_mut_ctx(&self, args: &[Arg]) -> bool {
        args.iter().any(|arg| {
            let node = self
                .analysis
                .lowered
                .get(&arg.value.id)
                .unwrap_or(&arg.value);
            matches!(node.kind, ExprKind::Lambda { .. })
                && !self.analysis.stored_lambdas.contains(&node.id)
                && self.expr_calls_ctx_mut(node)
        })
    }

    fn inline_args_mutate_var(&self, args: &[Arg], target: &Expr) -> bool {
        args.iter()
            .any(|arg| self.lambda_mutates_var(&arg.value, target))
    }

    fn lambda_mutates_var(&self, candidate: &Expr, target: &Expr) -> bool {
        let Some(root) = crate::params::place_root(target, &self.analysis.lowered) else {
            return false;
        };
        let node = self
            .analysis
            .lowered
            .get(&candidate.id)
            .unwrap_or(candidate);
        if !(matches!(node.kind, ExprKind::Lambda { .. })
            && !self.analysis.stored_lambdas.contains(&node.id))
        {
            return false;
        }
        let mut found = false;
        crate::params::walk_expr(node, &self.analysis.lowered, &mut |n| {
            if found {
                return;
            }
            match &n.kind {
                ExprKind::Method { recv, name, .. }
                    if data::MUTATING.contains(&name.as_str())
                        && crate::params::place_root(recv, &self.analysis.lowered)
                            == Some(root) =>
                {
                    found = true;
                }
                ExprKind::DoBlock { stmts, .. } => {
                    fn hits_target(
                        ss: &[Stmt],
                        root: &str,
                        lowered: &std::collections::HashMap<usize, Expr>,
                    ) -> bool {
                        for s in ss {
                            match &s.kind {
                                StmtKind::Assign { targets, .. } => {
                                    if targets.iter().any(|t| {
                                        crate::params::place_root(t, lowered) == Some(root)
                                    }) {
                                        return true;
                                    }
                                }
                                StmtKind::AugAssign { target, .. } => {
                                    if crate::params::place_root(target, lowered) == Some(root) {
                                        return true;
                                    }
                                }
                                StmtKind::If { arms, otherwise } => {
                                    if arms.iter().any(|(_, b)| hits_target(b, root, lowered))
                                        || otherwise
                                            .as_deref()
                                            .is_some_and(|b| hits_target(b, root, lowered))
                                    {
                                        return true;
                                    }
                                }
                                StmtKind::Match { arms, .. } => {
                                    if arms.iter().any(|a| hits_target(&a.body, root, lowered)) {
                                        return true;
                                    }
                                }
                                StmtKind::While { body, .. } | StmtKind::For { body, .. }
                                    if hits_target(body, root, lowered) =>
                                {
                                    return true;
                                }
                                _ => {}
                            }
                        }
                        false
                    }
                    if hits_target(stmts, root, &self.analysis.lowered) {
                        found = true;
                    }
                }
                ExprKind::Call { func, args: cargs } => {
                    if let ExprKind::Name(name) = &func.kind {
                        if matches!(
                            name.as_str(),
                            "rotate!" | "roll!" | "rotate_to!" | "roll_to!" | "sorted!"
                        ) && cargs.iter().find(|a| a.name.is_none()).and_then(|a| {
                            crate::params::place_root(&a.value, &self.analysis.lowered)
                        }) == Some(root)
                        {
                            found = true;
                        } else if !self.analysis.names.contains_key(&func.id)
                            && let Some(key) = self.function_key(name)
                            && let Some(modes) = self.analysis.param_modes.get(&key)
                            && cargs.iter().zip(modes).any(|(a, m)| {
                                *m == ParamMode::Mutate
                                    && crate::params::place_root(&a.value, &self.analysis.lowered)
                                        == Some(root)
                            })
                        {
                            found = true;
                        }
                    }
                }
                _ => {}
            }
        });
        found
    }

    /// Считывает значение до того, как вызов заимствует изменяемый аргумент.
    fn snapshot(&mut self, mut code: Code) -> Code {
        if !is_frozen(&code) {
            let value = self.fresh();
            code.pre
                .push(stmt_line(format!("let mut {value} = {};", code.value())));
            code.val = Val::Owned(value);
            code.deferred_effect = false;
        }
        code
    }

    /// Выстраивает подготовку операндов слева направо: каждый незамороженный операнд перед
    /// последующим побочным эффектом сохраняется во временную переменную до более правых `pre`.
    fn materialize(&mut self, codes: Vec<Code>) -> (Vec<Line>, Vec<Code>) {
        let keep_place = vec![false; codes.len()];
        self.materialize_except(codes, &keep_place)
    }

    /// То же, но позиции с `keep_place[i] == true` остаются изменяемыми местами без копирования.
    fn materialize_except(
        &mut self,
        mut codes: Vec<Code>,
        keep_place: &[bool],
    ) -> (Vec<Line>, Vec<Code>) {
        let mut pre = Vec::new();
        let mut suffix = vec![(false, false); codes.len()];
        let mut effects = (false, false);
        for (code, later) in codes.iter().zip(&mut suffix).rev() {
            *later = effects;
            effects.0 |= code.has_effect();
            effects.1 |= !is_frozen(code);
        }
        for (i, (later_has_effect, later_unfrozen)) in suffix.into_iter().enumerate() {
            pre.append(&mut codes[i].pre);
            let should_freeze = !keep_place[i]
                && !is_frozen(&codes[i])
                && (later_has_effect || (codes[i].deferred_effect && later_unfrozen));
            if should_freeze {
                let temp = self.fresh();
                pre.push(stmt_line(format!("let mut {temp} = {};", codes[i].value())));
                codes[i] = Code::owned(temp, codes[i].ty.clone());
            }
        }
        (pre, codes)
    }

    fn materialize_pair(&mut self, left: Code, right: Code) -> (Vec<Line>, [Code; 2]) {
        let (pre, codes) = self.materialize(vec![left, right]);
        let mut iter = codes.into_iter();
        let first = iter.next().expect("первый операнд");
        let second = iter.next().expect("второй операнд");
        (pre, [first, second])
    }

    // ---------------------------------------------------------------- имена

    /// Внутреннее имя переменной по выражению-имени.
    fn name_key(&self, expr: &Expr) -> String {
        self.analysis
            .names
            .get(&expr.id)
            .cloned()
            .unwrap_or_else(|| panic!("имя в строке {} разрешено", expr.line))
    }

    /// Область, которой принадлежит внутреннее имя: ищем от текущей области наружу, затем common.
    fn owner_of(&self, key: &str) -> Scope {
        for scope in self.scopes.iter().rev() {
            if self
                .analysis
                .vars
                .contains_key(&(scope.clone(), key.to_string()))
            {
                // в секции-части имя общей переменной обозначает её собственную копию общей переменной
                if matches!(scope, Scope::Part(_)) && self.common.iter().any(|c| c == key) {
                    return Scope::Common;
                }
                return scope.clone();
            }
        }
        Scope::Common
    }

    fn var_type(&self, owner: &Scope, key: &str) -> &Type {
        self.analysis
            .vars
            .get(&(owner.clone(), key.to_string()))
            .unwrap_or_else(|| panic!("тип переменной «{key}» выведен"))
    }

    /// Место переменной во владении (не по ссылке).
    fn owned_place(&self, owner: &Scope, key: &str) -> String {
        if key.contains('#') {
            // имя цикла или включения — всегда локальное, даже в общей секции
            rust_ident(key)
        } else if owner == &Scope::Common {
            if self.analysis.constants.contains(key) {
                if self.building_const {
                    format!("__const_init.c_{key}")
                } else if self.building_common {
                    format!("c.__const.c_{key}")
                } else {
                    format!("__ctx.__const.c_{key}")
                }
            } else if self.building_common {
                format!("c.c_{key}")
            } else {
                format!("__ctx.c_{key}")
            }
        } else {
            rust_ident(key)
        }
    }

    /// Функция, видимая из текущей области: сначала своя секция, затем common.
    fn function_key(&self, name: &str) -> Option<(Scope, String)> {
        let own = (scope_of(&self.scope()), name.to_string());
        if self.analysis.functions.contains_key(&own) {
            return Some(own);
        }
        let shared = (Scope::Common, name.to_string());
        if own.0 != Scope::Common && self.analysis.functions.contains_key(&shared) {
            return Some(shared);
        }
        None
    }

    /// Скрытый параметр у функции, читающей общие переменные; изменяемый — если она их меняет.
    fn ctx_parameter(&self, key: &(Scope, String)) -> Option<&'static str> {
        if !self.has_common() || !self.fn_reads_common(&self.scope_of_key(key)) {
            return None;
        }
        Some(if self.ctx_mut.contains(key) {
            "__ctx: &mut AocCommon"
        } else {
            "__ctx: &AocCommon"
        })
    }

    fn scope_of_key(&self, key: &(Scope, String)) -> Scope {
        Scope::Fn {
            section: scope_section(&key.0),
            name: key.1.clone(),
        }
    }

    fn fn_reads_common(&self, scope: &Scope) -> bool {
        self.analysis
            .common_reads
            .get(scope)
            .is_some_and(|names| !names.is_empty())
    }

    /// Аргумент-структура при вызове функции пользователя.
    fn ctx_argument(&self, key: &(Scope, String)) -> Option<String> {
        self.ctx_parameter(key).map(|_| {
            if self.ctx_owned {
                if self.ctx_mut.contains(key) {
                    "&mut __ctx".to_string()
                } else {
                    "&__ctx".to_string()
                }
            } else if self.building_common {
                if self.ctx_mut.contains(key) {
                    "&mut c".to_string()
                } else {
                    "&c".to_string()
                }
            } else {
                "__ctx".to_string()
            }
        })
    }

    /// Тип переменной в Rust. Переменная, которой присваивали только `null`, не знает, чего именно
    /// не оказалось: тип её значения берётся из первого использования после проверки на `null`.
    fn rust_var_type(&self, owner: &Scope, key: &str, ty: &Type) -> String {
        if *ty != Type::Null {
            return rust_type(ty);
        }
        match self
            .analysis
            .null_inner
            .get(&(owner.clone(), key.to_string()))
        {
            Some(inner) => format!("Option<{}>", rust_type(inner)),
            None => rust_type(ty),
        }
    }

    // ---------------------------------------------------------------- программа

    fn module(&mut self, name: &str) {
        let program = self.program;
        let safe_name: String = name.chars().filter(|c| !c.is_control()).collect();
        self.line(&format!(
            "// aoclang: блок «{safe_name}», сгенерировано макросом aoc!"
        ));
        self.line(&format!("const AOC_NAME: &str = {name:?};"));
        // константы из секции const — хранятся один раз в Arc и не клонируются между частями
        let constants: Vec<String> = self.analysis.constants.iter().cloned().collect();
        let has_consts = !constants.is_empty();
        if has_consts {
            self.line("struct AocConst {");
            self.indent += 1;
            for key in &constants {
                let ty = self.var_type(&Scope::Common, key);
                let field = format!("c_{key}: {},", self.rust_var_type(&Scope::Common, key, ty));
                self.line(&field);
            }
            self.indent -= 1;
            self.line("}");
            self.line("");
        }
        // общая секция — структура и функция её заполнения (пустые, если секции нет)
        let common = self.common.clone();
        self.line("#[derive(Clone)]");
        self.line("struct AocCommon {");
        self.indent += 1;
        if has_consts {
            self.line("__const: std::sync::Arc<AocConst>,");
        }
        for key in &common {
            if self.analysis.constants.contains(key) {
                continue;
            }
            let ty = self.var_type(&Scope::Common, key);
            let field = format!("c_{key}: {},", self.rust_var_type(&Scope::Common, key, ty));
            self.line(&field);
        }
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.line(ALLOW);
        self.line("fn aoc_common() -> AocCommon {");
        self.indent += 1;
        self.temp = 0;
        self.ret = Type::Unit;
        self.may_return_null = false;
        self.captured_common.clear();
        self.ctx_owned = false;
        if program.section(SectionKind::Const).is_some()
            || program.section(SectionKind::Common).is_some()
        {
            // имена циклов и включений секций const/common — локальные переменные загрузчика
            let scoped = self.locals(&Scope::Common);
            for (key, ty) in scoped {
                if key.contains('#') {
                    let declaration = format!(
                        "let mut {}: {} = {};",
                        rust_ident(&key),
                        self.rust_var_type(&Scope::Common, &key, &ty),
                        default_value(&ty)
                    );
                    self.line(&declaration);
                }
            }
        }
        if has_consts {
            self.line("let mut __const_init = AocConst {");
            self.indent += 1;
            for key in &constants {
                let ty = self.var_type(&Scope::Common, key);
                let field = format!("c_{key}: {},", default_value(ty));
                self.line(&field);
            }
            self.indent -= 1;
            self.line("};");
        }
        if let Some(section) = program.section(SectionKind::Const) {
            let body = &section.body;
            self.building_const = true;
            self.scopes = vec![Scope::Common];
            self.stmts(body);
            self.building_const = false;
            self.scopes.clear();
        }
        if has_consts {
            self.line("let __const = std::sync::Arc::new(__const_init);");
        }
        self.line("let mut c = AocCommon {");
        self.indent += 1;
        if has_consts {
            self.line("__const,");
        }
        for key in &common {
            if self.analysis.constants.contains(key) {
                continue;
            }
            let ty = self.var_type(&Scope::Common, key);
            let field = format!("c_{key}: {},", default_value(ty));
            self.line(&field);
        }
        self.indent -= 1;
        self.line("};");
        if let Some(section) = program.section(SectionKind::Common) {
            let body = &section.body;
            self.building_common = true;
            self.scopes = vec![Scope::Common];
            self.stmts(body);
            self.building_common = false;
            self.scopes.clear();
        }
        self.line("c");
        self.indent -= 1;
        self.line("}");
        for section in &program.sections {
            for stmt in &section.body {
                if matches!(stmt.kind, StmtKind::FnDef { .. }) {
                    self.function(&section_scope(section.kind), stmt);
                }
            }
        }
        for kind in [SectionKind::Part1, SectionKind::Part2] {
            if let Some(section) = program.section(kind) {
                let body = &section.body;
                self.part(kind, body);
            }
        }
        self.line("");
        self.line(ALLOW);
        self.line("fn main() {");
        self.indent += 1;
        self.line("aoclang::rt::set_program(AOC_NAME);");
        self.line("let __common = aoc_common();");
        for kind in [SectionKind::Part1, SectionKind::Part2] {
            if program.section(kind).is_some() {
                let number = section_number(kind);
                let call = format!(
                    "aoclang::rt::run_part(&__common, \"part{number}\", {number}, aoc_part{number});"
                );
                self.line(&call);
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    /// Переменные области видимости: внутреннее имя и тип, в алфавитном порядке.
    fn locals(&self, scope: &Scope) -> Vec<(String, Type)> {
        let mut names = self
            .analysis
            .vars
            .iter()
            .filter(|((owner, _), _)| owner == scope)
            .map(|((_, name), ty)| (name.clone(), ty.clone()))
            .collect::<Vec<_>>();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        names
    }

    fn function(&mut self, owner: &Scope, stmt: &Stmt) {
        let StmtKind::FnDef {
            name, params, body, ..
        } = &stmt.kind
        else {
            unreachable!("function вызывается для определения функции");
        };
        let key = (owner.clone(), name.clone());
        let info = self
            .analysis
            .functions
            .get(&key)
            .expect("типы функции выведены")
            .clone();
        let scope = Scope::Fn {
            section: scope_section(owner),
            name: name.clone(),
        };
        self.scopes = vec![scope.clone()];
        self.ret = info.ret.clone();
        self.may_return_null = info.may_return_null;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let modes = self
            .analysis
            .param_modes
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let mut signature: Vec<String> = Vec::new();
        for (position, (param, ty)) in params.iter().zip(&info.params).enumerate() {
            let ident = rust_ident(param);
            match modes.get(position) {
                Some(ParamMode::Read) => {
                    signature.push(format!("{ident}: &{}", rust_type(ty)));
                    self.by_ref.insert(param.clone());
                }
                Some(ParamMode::Mutate) => {
                    signature.push(format!("{ident}: &mut {}", rust_type(ty)));
                    self.by_ref.insert(param.clone());
                    self.by_mut.insert(param.clone());
                }
                // изменяемый: функция может менять параметр на месте до присваивания ему нового значения
                _ => signature.push(format!("mut {ident}: {}", rust_type(ty))),
            }
        }
        // структура общих переменных — последним параметром: к этому моменту аргументы уже вычислены
        if let Some(ctx) = self.ctx_parameter(&key) {
            signature.push(ctx.to_string());
        }
        let returns_value = info.ret != Type::Unit || info.may_return_null;
        let result = if !returns_value {
            String::new()
        } else if info.may_return_null {
            format!(" -> Option<{}>", rust_type(&info.ret))
        } else {
            format!(" -> {}", rust_type(&info.ret))
        };
        self.line("");
        self.line(ALLOW);
        let rust_name = rust_fn_name(owner, name);
        self.line(&format!(
            "fn {rust_name}({}){result} {{",
            signature.join(", ")
        ));
        self.indent += 1;
        for (local, ty) in self.locals(&scope) {
            if params.contains(&local) {
                continue;
            }
            let declaration = format!(
                "let mut {}: {} = {};",
                rust_ident(&local),
                self.rust_var_type(&scope, &local, &ty),
                default_value(&ty)
            );
            self.line(&declaration);
        }
        self.stmts(body);
        if returns_value {
            let tail = format!("aoclang::rt::no_return({name:?}, {});", stmt.line);
            self.line(&tail);
        }
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    fn part(&mut self, kind: SectionKind, body: &[Stmt]) {
        let scope = Scope::Part(kind);
        self.scopes = vec![scope.clone()];
        self.ret = Type::Unit;
        self.may_return_null = false;
        self.temp = 0;
        self.by_ref.clear();
        self.by_mut.clear();
        self.captured_common.clear();
        self.ctx_owned = false;
        let number = section_number(kind);
        self.line("");
        self.line(ALLOW);
        self.line(&format!("fn aoc_part{number}(__ctx: &mut AocCommon) {{"));
        self.indent += 1;
        for (key, ty) in self.locals(&scope) {
            // общая переменная живёт в структуре — у части её собственная копия
            if self.common.contains(&key) {
                continue;
            }
            let declaration = format!(
                "let mut {}: {} = {};",
                rust_ident(&key),
                self.rust_var_type(&scope, &key, &ty),
                default_value(&ty)
            );
            self.line(&declaration);
        }
        self.stmts(body);
        self.indent -= 1;
        self.line("}");
        self.scopes.clear();
    }

    // ---------------------------------------------------------------- операторы

    /// `true` — блок заканчивается выходом (`return`, `break`, `continue`).
    fn stmts(&mut self, stmts: &[Stmt]) -> bool {
        let mut diverges = false;
        for stmt in stmts {
            if diverges {
                break; // код после выхода недостижим — вывод типов его не проверял
            }
            diverges = self.stmt(stmt);
        }
        diverges
    }

    /// `true` — оператор заканчивает блок выходом.
    fn stmt(&mut self, stmt: &Stmt) -> bool {
        let line = stmt.line;
        match &stmt.kind {
            StmtKind::Pass | StmtKind::FnDef { .. } => {}
            StmtKind::Expr(expr) => {
                let code = self.expr(expr);
                self.emit(&code);
                if code.ty == Type::Never {
                    if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", code.value()));
                    }
                    return true;
                }
                if self.is_fail_call(expr) {
                    return true;
                }
                // вызовы без результата уже выполнены в подготовке
                if code.ty != Type::Unit {
                    self.line(&format!("let _ = {};", code.value()));
                }
            }
            StmtKind::Assert(expr) => self.assert(expr, line),
            StmtKind::Break => {
                self.line("break;");
                return true;
            }
            StmtKind::Continue => {
                self.line("continue;");
                return true;
            }
            StmtKind::Return(value) => {
                self.return_statement(value.as_ref(), line);
                return true;
            }
            StmtKind::Assign { targets, value } => match targets.as_slice() {
                [target] => self.assign_to(target, value),
                parts => self.unpack(parts, value, line),
            },
            StmtKind::AugAssign { target, op, value } => self.aug_assign(target, *op, value),
            StmtKind::If { arms, otherwise } => {
                // блок заканчивается выходом, только если выходят все ветки и ветка «иначе» есть
                let mut all_exit = otherwise.is_some();
                self.if_statement(stmt.id, arms, otherwise.as_deref(), &mut all_exit);
                return all_exit;
            }
            StmtKind::Match { subject, arms } => return self.match_stmt(stmt, subject, arms),
            StmtKind::While { cond, body } => {
                let iter_names = self
                    .analysis
                    .cond_vars
                    .get(&(stmt.id, 0))
                    .cloned()
                    .unwrap_or_default();
                self.with_loop_strings(body, &[cond.expr()], iter_names, |g| {
                    g.while_statement(stmt.id, cond, body)
                });
                return self.analysis.diverging_loops.contains(&stmt.id);
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                let names = self.analysis.loop_vars[&stmt.id].clone();
                self.with_loop_strings(body, &[iter], names, |g| {
                    g.for_statement(stmt, pattern, iter, body)
                });
            }
        }
        false
    }

    fn next_loop_id(&mut self) -> usize {
        let id = self.loop_id;
        self.loop_id += 1;
        id
    }

    fn with_loop_strings(
        &mut self,
        body: &[Stmt],
        extra_exprs: &[&Expr],
        iteration_names: Vec<String>,
        emit_loop: impl FnOnce(&mut Self),
    ) {
        let id = self.next_loop_id();
        let scope = self.scope();
        let modified = crate::params::loop_modified_vars(self.analysis, &scope, body, extra_exprs);
        self.loop_strings.push(LoopStrings {
            id,
            scope,
            rebound: crate::infer::assigned_names(body),
            modified,
            iteration_names,
            caches: BTreeSet::new(),
            rect_caches: BTreeSet::new(),
        });
        let start = self.out.len();
        emit_loop(self);
        let indent = INDENT.repeat(self.indent);
        let mut declarations = String::new();
        for decl in self.loop_strings.pop().expect("цикл").declarations() {
            let _ = writeln!(declarations, "{indent}{decl}");
        }
        self.out.insert_str(start, &declarations);
    }

    fn is_fail_call(&self, expr: &Expr) -> bool {
        let expr = self.analysis.lowered.get(&expr.id).unwrap_or(expr);
        matches!(
            &expr.kind,
            ExprKind::Call { func, .. }
                if matches!(&func.kind, ExprKind::Name(n) if n == "fail")
                    && self.function_key("fail").is_none()
                    && !self.analysis.names.contains_key(&func.id)
        )
    }

    /// Значение для записи в переменную типа `var_ty`: проверенное значение заворачивается в `Some`,
    /// а значение типа `Type::Null` (в Rust оно может иметь тип `Option<()>` или другой `Option<U>`)
    /// приводится к целевому `Option<T>`.
    fn stored(&self, var_ty: &Type, code: &Code) -> String {
        if code.ty == Type::Never && *var_ty != Type::Never {
            return if matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                "unreachable!()".to_string()
            } else {
                format!("{{ let _ = {}; unreachable!() }}", code.value())
            };
        }
        if code.ty == Type::Null && is_optional(var_ty) {
            let inner_rs = match var_ty {
                Type::Opt(inner) => rust_type(inner),
                _ => "()".to_string(),
            };
            if matches!(&code.val, Val::Owned(s) if is_pure_literal(s, &Type::Null)) {
                return format!("None::<{inner_rs}>");
            }
            return format!("{{ let _ = {}; None::<{inner_rs}> }}", code.refer());
        }
        let value = code.value();
        if is_optional(var_ty) && !is_optional(&code.ty) {
            format!("Some({value})")
        } else {
            value
        }
    }

    /// Значение как блок `{ …; значение }` с приведением к `target_ty` (для веток условного выражения).
    fn braced_as(&self, code: &Code, target_ty: &Type, level: usize) -> String {
        let value = self.stored(target_ty, code);
        if code.pre.is_empty() {
            return format!("{{ {value} }}");
        }
        let mut text = String::from("{\n");
        for Line(rel, statement) in &code.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(level + 1 + rel));
        }
        let _ = write!(
            text,
            "{}{value}\n{}}}",
            INDENT.repeat(level + 1),
            INDENT.repeat(level)
        );
        text
    }

    fn aug_assign(&mut self, target: &Expr, op: BinOp, value: &Expr) {
        match &target.kind {
            ExprKind::Name(_) => {
                let code = self.binary(target, op, target, value);
                self.store(target, code);
            }
            ExprKind::Index { .. } => self.aug_assign_index(target, op, value),
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.aug_assign_index_default(target, recv, index, default, op, value),
            _ => unreachable!("слева от «+=» — имя или элемент контейнера"),
        }
    }

    /// `m[k, default=expr] += v`: лениво читает текущее значение или `default`, вычисляет новое и записывает обратно.
    /// Заимствование словаря завершается до `default` и `v`, чтобы оба могли читать и менять словарь.
    fn aug_assign_index_default(
        &mut self,
        target: &Expr,
        recv: &Expr,
        index: &Expr,
        default: &Expr,
        op: BinOp,
        value: &Expr,
    ) {
        let elem_ty = self.ty(target);
        let rhs_ty = self.ty(value);
        let recv_code = self.expr_mut(recv);
        let index_code = self.expr(index);
        let (pre, mut parts) = self.materialize_except(vec![recv_code, index_code], &[true, false]);
        let index_code = parts.pop().expect("индекс");
        let recv_code = parts.pop().expect("словарь");
        for Line(rel, statement) in &pre {
            self.line_at(self.indent + rel, statement);
        }
        if recv_code.ty == Type::Never || index_code.ty == Type::Never {
            for c in [&recv_code, &index_code] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let key_temp = self.fresh();
        self.line(&format!("let mut {key_temp} = {};", index_code.value()));
        let recv_place = match &recv_code.val {
            Val::Place(s) if s.starts_with('*') => format!("({s})"),
            _ => recv_code.place(),
        };
        let opt_temp = self.fresh();
        self.line(&format!(
            "let {opt_temp} = (&{recv_place}).get(&{key_temp}).cloned();"
        ));
        let def_code = self.expr_as(default, Some(&elem_ty));
        let def_body = self.braced_as(&def_code, &elem_ty, self.indent);
        let old_temp = self.fresh();
        self.line(&format!(
            "let {old_temp} = match {opt_temp} {{ Some(__v) => __v, None => {def_body} }};"
        ));
        let rhs_code = self.expr(value);
        self.emit(&rhs_code);
        if rhs_code.ty == Type::Never {
            if !matches!(&rhs_code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", rhs_code.value()));
            }
            return;
        }
        let old_code = Code::owned(old_temp, elem_ty.clone());
        let new_expr = binary_text(
            op,
            &old_code,
            &elem_ty,
            &rhs_code,
            &rhs_ty,
            &elem_ty,
            target.line,
        );
        let new_temp = self.fresh();
        self.line(&format!("let mut {new_temp} = {new_expr};"));
        self.line(&format!(
            "aoclang::rt::dict_insert(&mut {recv_place}, {key_temp}, {new_temp});"
        ));
    }

    /// `xs[i] += v`, `m[k][j] += v`, `p![0] += v`: корень и каждый индекс вычисляются строго один раз,
    /// старое значение читается до вычисления правой части (освобождая заимствование контейнера).
    fn aug_assign_index(&mut self, target: &Expr, op: BinOp, value: &Expr) {
        enum AugStep<'e> {
            Index {
                recv: &'e Expr,
                index: &'e Expr,
                line: u32,
            },
            Unwrap {
                line: u32,
            },
        }
        let mut steps: Vec<AugStep<'_>> = Vec::new();
        let mut cur = target;
        loop {
            match &cur.kind {
                ExprKind::Index { recv, index } => {
                    steps.push(AugStep::Index {
                        recv,
                        index,
                        line: cur.line,
                    });
                    cur = recv;
                }
                ExprKind::Unwrap(inner) => {
                    steps.push(AugStep::Unwrap { line: cur.line });
                    cur = inner;
                }
                _ => break,
            }
        }
        steps.reverse();
        let root_expr = cur;
        let is_name_root = matches!(root_expr.kind, ExprKind::Name(_));
        let non_name_root = if is_name_root {
            None
        } else {
            let root_code = self.expr(root_expr);
            self.emit(&root_code);
            if root_code.ty == Type::Never {
                if !matches!(&root_code.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", root_code.value()));
                }
                return;
            }
            let root_temp = self.fresh();
            self.line(&format!("let mut {root_temp} = {};", root_code.value()));
            Some(Code {
                pre: Vec::new(),
                val: Val::Place(root_temp),
                ty: root_code.ty,
                deferred_effect: false,
            })
        };

        // Вычисляем все индексы цепочки строго один раз слева направо.
        let raw_indices: Vec<Code> = steps
            .iter()
            .filter_map(|step| match step {
                AugStep::Index { index, .. } => Some(self.expr(index)),
                AugStep::Unwrap { .. } => None,
            })
            .collect();
        let (idx_pre, idx_codes) = self.materialize(raw_indices);
        for Line(rel, statement) in &idx_pre {
            self.line_at(self.indent + rel, statement);
        }
        if idx_codes.iter().any(|c| c.ty == Type::Never) {
            for c in &idx_codes {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let mut idx_vars: Vec<String> = Vec::with_capacity(idx_codes.len());
        for idx_code in idx_codes {
            if let Val::Owned(ref name) = idx_code.val
                && is_temp_ident(name)
            {
                idx_vars.push(name.clone());
            } else {
                let temp = self.fresh();
                self.line(&format!("let mut {temp} = {};", idx_code.value()));
                idx_vars.push(temp);
            }
        }

        // Читаем старое значение элемента и сразу завершаем заимствование контейнера до `value`.
        let read_root = match &non_name_root {
            Some(root) => root.clone(),
            None => self.expr(root_expr),
        };
        let mut cur_ref = read_root.refer();
        let mut idx_pos = 0usize;
        for step in &steps {
            match step {
                AugStep::Index {
                    recv,
                    line: step_line,
                    ..
                } => {
                    let idx_var = &idx_vars[idx_pos];
                    idx_pos += 1;
                    cur_ref = match self.ty(recv) {
                        Type::List(_) => {
                            format!("aoclang::rt::at({cur_ref}, {idx_var}, {step_line})")
                        }
                        Type::Dict(..) => {
                            format!("aoclang::rt::dict_at({cur_ref}, &{idx_var}, {step_line})")
                        }
                        _ => unreachable!("изменяемый элемент — в списке или словаре"),
                    };
                }
                AugStep::Unwrap { line: step_line } => {
                    cur_ref =
                        format!("&(*aoclang::rt::unwrap_opt(({cur_ref}).as_ref(), {step_line}))");
                }
            }
        }
        let elem_ty = self.ty(target);
        let old_temp = self.fresh();
        if is_copy(&elem_ty) {
            self.line(&format!("let {old_temp} = (*{cur_ref});"));
        } else {
            self.line(&format!("let {old_temp} = (*({cur_ref})).clone();"));
        }

        // Вычисляем правую часть и новое значение.
        let rhs_ty = self.ty(value);
        let rhs = self.expr(value);
        self.emit(&rhs);
        if rhs.ty == Type::Never {
            if !matches!(&rhs.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", rhs.value()));
            }
            return;
        }
        let old_code = Code::owned(old_temp, elem_ty.clone());
        let new_expr = binary_text(
            op,
            &old_code,
            &elem_ty,
            &rhs,
            &rhs_ty,
            &elem_ty,
            target.line,
        );
        let new_temp = self.fresh();
        self.line(&format!("let mut {new_temp} = {new_expr};"));

        // Записываем новое значение по уже сохранённым индексам.
        let write_root = match non_name_root {
            Some(root) => root,
            None => self.expr_mut(root_expr),
        };
        let mut cur_mut = write_root.place();
        let last = steps.len() - 1;
        let mut write_idx_pos = 0usize;
        for step in &steps[..last] {
            match step {
                AugStep::Index {
                    recv,
                    line: step_line,
                    ..
                } => {
                    let idx_var = &idx_vars[write_idx_pos];
                    write_idx_pos += 1;
                    cur_mut = match self.ty(recv) {
                        Type::List(_) => {
                            format!("*aoclang::rt::at_mut(&mut {cur_mut}, {idx_var}, {step_line})")
                        }
                        Type::Dict(..) => {
                            format!(
                                "*aoclang::rt::dict_at_mut(&mut {cur_mut}, &{idx_var}, {step_line})"
                            )
                        }
                        _ => unreachable!("изменяемый элемент — в списке или словаре"),
                    };
                }
                AugStep::Unwrap { line: step_line } => {
                    cur_mut =
                        format!("*aoclang::rt::unwrap_opt(({cur_mut}).as_mut(), {step_line})");
                }
            }
        }
        let AugStep::Index {
            recv: last_recv,
            line: last_line,
            ..
        } = steps[last]
        else {
            unreachable!("запись по индексу заканчивается шагом индексации");
        };
        let last_idx = &idx_vars[write_idx_pos];
        match self.ty(last_recv) {
            Type::List(_) => {
                self.line(&format!(
                    "*aoclang::rt::at_mut(&mut {cur_mut}, {last_idx}, {last_line}) = {new_temp};"
                ));
            }
            Type::Dict(..) => {
                self.line(&format!(
                    "aoclang::rt::dict_insert(&mut {cur_mut}, {last_idx}, {new_temp});"
                ));
            }
            _ => unreachable!("запись по индексу — в список или словарь"),
        }
    }

    /// Записывает значение `code` в цель присваивания: имя, элемент контейнера или кортеж имён.
    fn store(&mut self, target: &Expr, code: Code) {
        match &target.kind {
            ExprKind::Name(n) if n == "_" => {
                self.emit(&code);
                if code.ty != Type::Unit && code.deferred_effect {
                    self.line(&format!("let _ = {};", code.value()));
                }
            }
            ExprKind::Name(_) => {
                let key = self.name_key(target);
                let owner = self.owner_of(&key);
                self.emit(&code);
                let target_ty = self.value_hint(&owner, &key);
                let stored = self.stored(&target_ty, &code);
                let place = self.owned_place(&owner, &key);
                let active: Vec<_> = self
                    .loop_sources
                    .iter()
                    .filter(|(source, _, _)| source == &key)
                    .cloned()
                    .collect();
                if active.is_empty() {
                    self.line(&format!("{place} = {stored};"));
                } else {
                    // Правая часть может сначала изменить старый контейнер.
                    let new = self.fresh();
                    self.line(&format!("let {new} = {stored};"));
                    for (_, original, saved) in active {
                        self.line(&format!(
                            "{saved}.get_or_insert_with(|| ({original}).clone());"
                        ));
                    }
                    self.line(&format!("{place} = {new};"));
                }
            }
            ExprKind::Index { recv, index } => {
                self.store_index(recv, index, code);
            }
            ExprKind::Tuple(parts) => {
                self.emit(&code);
                self.unpack_parts(parts, code, target.line);
            }
            ExprKind::Attr { .. } => unreachable!("запись в поле добавляется с сеткой"),
            _ => unreachable!("слева от «=» — имя или элемент контейнера"),
        }
    }

    /// `xs[i] = v`, `m[k] = v`, в том числе по цепочке индексов.
    fn store_index(&mut self, recv: &Expr, index: &Expr, code: Code) {
        // как в Python: сначала значение, затем индекс, затем контейнер
        let index_code = self.expr(index);
        let recv_code = self.expr_mut(recv);
        let (pre, mut parts) =
            self.materialize_except(vec![code, index_code, recv_code], &[false, false, true]);
        let recv_code = parts.pop().expect("контейнер");
        let index_code = parts.pop().expect("индекс");
        let code = parts.pop().expect("значение");
        for Line(rel, statement) in &pre {
            self.line_at(self.indent + rel, statement);
        }
        if code.ty == Type::Never || index_code.ty == Type::Never || recv_code.ty == Type::Never {
            for c in [&code, &index_code, &recv_code] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let line = index.line;
        // ключ и значение — во временные переменные: они могут читать тот же контейнер, который теперь меняется
        let key = self.fresh();
        self.line(&format!("let mut {key} = {};", index_code.value()));
        let value = self.fresh();
        let stored_val = match &recv_code.ty {
            Type::List(item) => self.stored(item, &code),
            Type::Dict(_, item) => self.stored(item, &code),
            _ => code.value(),
        };
        self.line(&format!("let mut {value} = {stored_val};"));
        match recv_code.ty {
            Type::Grid => {
                let place = match &recv_code.val {
                    Val::Place(s) if s.starts_with('*') => format!("({s})"),
                    _ => recv_code.place(),
                };
                self.line(&format!("{place}.set({key}.0, {key}.1, {value}, {line});"));
            }
            Type::List(_) => {
                self.line(&format!(
                    "*aoclang::rt::at_mut(&mut {}, {key}, {line}) = {value};",
                    recv_code.place()
                ));
            }
            Type::Dict(..) => {
                self.line(&format!(
                    "aoclang::rt::dict_insert(&mut {}, {key}, {value});",
                    recv_code.place()
                ));
            }
            _ => unreachable!("запись по индексу — в список или словарь"),
        }
    }

    /// Присваивание одному целевому выражению.
    fn assign_to(&mut self, target: &Expr, value: &Expr) {
        if matches!(&target.kind, ExprKind::Name(n) if n == "_") {
            let code = self.expr(value);
            self.emit(&code);
            if code.ty != Type::Unit {
                self.line(&format!("let _ = {};", code.value()));
            }
            return;
        }
        // `q = p`, где обе переменные — `Type::Null` с одинаковым копируемым внутренним типом:
        // присваивание напрямую без обёртки `{ let _ = ...; None }`.
        if matches!(target.kind, ExprKind::Name(_))
            && matches!(value.kind, ExprKind::Name(_))
            && !self.analysis.unwrapped.contains(&value.id)
        {
            let t_key = self.name_key(target);
            let t_owner = self.owner_of(&t_key);
            let v_key = self.name_key(value);
            let v_owner = self.owner_of(&v_key);
            if *self.var_type(&t_owner, &t_key) == Type::Null
                && *self.var_type(&v_owner, &v_key) == Type::Null
            {
                let t_inner = self
                    .analysis
                    .null_inner
                    .get(&(t_owner.clone(), t_key.clone()));
                let v_inner = self.analysis.null_inner.get(&(v_owner, v_key));
                if t_inner == v_inner && t_inner.is_none_or(is_copy) {
                    let code = self.expr(value);
                    self.emit(&code);
                    let place = self.owned_place(&t_owner, &t_key);
                    self.line(&format!("{place} = {};", code.value()));
                    return;
                }
            }
        }
        let hint = match &target.kind {
            ExprKind::Name(_) => {
                let key = self.name_key(target);
                let owner = self.owner_of(&key);
                Some(self.value_hint(&owner, &key))
            }
            _ => None,
        };
        let code = self.expr_as(value, hint.as_ref());
        self.store(target, code);
    }

    /// Тип значения переменной с учётом «чего не оказалось»: подсказка для литерала `null`.
    fn value_hint(&self, owner: &Scope, key: &str) -> Type {
        let ty = self.var_type(owner, key).clone();
        match (ty == Type::Null)
            .then(|| {
                self.analysis
                    .null_inner
                    .get(&(owner.clone(), key.to_string()))
            })
            .flatten()
        {
            Some(inner) => Type::Opt(Box::new(inner.clone())),
            None => ty,
        }
    }

    /// `x, y = …`: части кортежа или списка.
    fn unpack(&mut self, parts: &[Expr], value: &Expr, line: u32) {
        let code = self.expr(value);
        self.emit(&code);
        self.unpack_parts(parts, code, line);
    }

    fn unpack_parts(&mut self, parts: &[Expr], code: Code, line: u32) {
        if code.ty == Type::Never {
            if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", code.value()));
            }
            return;
        }
        let temp = self.fresh();
        self.line(&format!("let mut {temp} = {};", code.value()));
        if matches!(code.ty, Type::List(_)) {
            let count = parts.len();
            self.line(&format!(
                "aoclang::rt::check_unpack_len({temp}.len(), {count}, {line});"
            ));
        }
        for (position, part) in parts.iter().enumerate() {
            if matches!(&part.kind, ExprKind::Name(n) if n == "_") {
                continue;
            }
            let item_ty = match &code.ty {
                Type::Tuple(items) => items[position].clone(),
                Type::List(item) => (**item).clone(),
                _ => unreachable!("распаковка кортежа или списка"),
            };
            let val = match code.ty {
                Type::Tuple(_) => Val::Ref(format!("&{temp}.{position}")),
                _ => Val::Ref(format!("aoclang::rt::at(&{temp}, {position}i64, {line})")),
            };
            let item = Code {
                pre: Vec::new(),
                val,
                ty: item_ty,
                deferred_effect: false,
            };
            self.store(part, item);
        }
    }

    fn opt_cond_code(&mut self, value: &Expr, payload_ty: &Type) -> (Vec<Line>, String) {
        let opt_hint = Type::Opt(Box::new(payload_ty.clone()));
        let inner_code = self.expr_as(value, Some(&opt_hint));
        let mut pre = inner_code.pre.clone();
        let opt_val = if inner_code.ty == Type::Never {
            if !matches!(&inner_code.val, Val::Owned(s) if is_temp_ident(s)) {
                pre.push(stmt_line(format!("let _ = {};", inner_code.value())));
            }
            format!("None::<{}>", rust_type(payload_ty))
        } else if inner_code.ty == Type::Null {
            self.stored(&opt_hint, &inner_code)
        } else {
            inner_code.value()
        };
        (pre, opt_val)
    }

    fn emit_cond_pattern_assign(
        &mut self,
        pattern: &Pattern,
        payload_ty: &Type,
        val_expr: String,
        vars: &mut &[String],
        line: u32,
    ) {
        match pattern {
            Pattern::Wild => {
                let _ = (&vars[0], val_expr);
                *vars = &vars[1..];
            }
            Pattern::Name(_) => {
                let internal = &vars[0];
                *vars = &vars[1..];
                let stored = self.wrap_optional(internal, payload_ty, val_expr);
                self.line(&format!("{} = {stored};", rust_ident(internal)));
            }
            Pattern::Tuple { parts, .. } => {
                let temp = self.fresh();
                self.line(&format!("let {temp} = {val_expr};"));
                match payload_ty {
                    Type::Tuple(elem_tys) => {
                        for (idx, (part, item_ty)) in parts.iter().zip(elem_tys).enumerate() {
                            self.emit_cond_pattern_assign(
                                part,
                                item_ty,
                                format!("{temp}.{idx}"),
                                vars,
                                line,
                            );
                        }
                    }
                    Type::List(item_ty) => {
                        self.line(&format!(
                            "aoclang::rt::check_unpack_len({temp}.len(), {}, {line});",
                            parts.len()
                        ));
                        let iter_tmp = self.fresh();
                        self.line(&format!("let mut {iter_tmp} = {temp}.into_iter();"));
                        for part in parts {
                            self.emit_cond_pattern_assign(
                                part,
                                item_ty,
                                format!("{iter_tmp}.next().unwrap()"),
                                vars,
                                line,
                            );
                        }
                    }
                    Type::Never => {
                        for _ in 0..parts.len() {
                            if !vars.is_empty() {
                                *vars = &vars[1..];
                            }
                        }
                    }
                    _ => unreachable!("распаковка Cond::Let проверена выводом типов"),
                }
            }
        }
    }

    fn if_statement(
        &mut self,
        stmt_id: usize,
        arms: &[(Cond, Vec<Stmt>)],
        otherwise: Option<&[Stmt]>,
        all_exit: &mut bool,
    ) {
        let base = self.indent;
        if arms.len() > 32 {
            // Длинные цепочки `elif`: плоские независимые `if !matched` без вложенных `else if`
            // и без помеченных блоков, чтобы не мешать `break`/`continue` внешнего цикла.
            let matched = self.fresh();
            self.line(&format!("let mut {matched} = false;"));
            for (index, (cond, body)) in arms.iter().enumerate() {
                if index > 0 {
                    self.indent = base;
                    self.line(&format!("if !{matched} {{"));
                    self.indent = base + 1;
                } else {
                    self.indent = base;
                }
                let inner = self.indent;
                match cond {
                    Cond::Expr(expr) => {
                        let condition = self.truth(expr);
                        self.emit(&condition);
                        self.line(&format!("if {} {{", condition.place()));
                        self.indent = inner + 1;
                        self.line(&format!("{matched} = true;"));
                        *all_exit &= self.stmts(body);
                        self.indent = inner;
                        self.line("}");
                    }
                    Cond::Let { pattern, value } => {
                        let payload_ty = self.analysis.cond_payloads[&(stmt_id, index)].clone();
                        let vars = self.analysis.cond_vars[&(stmt_id, index)].clone();
                        let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                        let tmp = self.fresh();
                        for Line(rel, statement) in pre {
                            self.line_at(inner + rel, &statement);
                        }
                        self.line(&format!("if let Some({tmp}) = {opt_val} {{"));
                        self.indent = inner + 1;
                        self.line(&format!("{matched} = true;"));
                        let mut slice = vars.as_slice();
                        self.emit_cond_pattern_assign(
                            pattern,
                            &payload_ty,
                            tmp,
                            &mut slice,
                            value.line,
                        );
                        *all_exit &= self.stmts(body);
                        self.indent = inner;
                        self.line("}");
                    }
                }
                if index > 0 {
                    self.indent = base;
                    self.line("}");
                }
            }
            if let Some(body) = otherwise {
                self.indent = base;
                self.line(&format!("if !{matched} {{"));
                self.indent = base + 1;
                *all_exit &= self.stmts(body);
                self.indent = base;
                self.line("}");
            }
            self.indent = base;
            return;
        }
        for (index, (cond, body)) in arms.iter().enumerate() {
            match cond {
                Cond::Expr(expr) => {
                    // подготовка условия первой ветки — перед if; условие ветки elif вычисляется лениво,
                    // поэтому его подготовка уходит в блок `else if { …; условие }`
                    let condition = self.truth(expr);
                    let keyword = if index == 0 {
                        self.emit(&condition);
                        "if"
                    } else {
                        "} else if"
                    };
                    let text = if index == 0 || condition.pre.is_empty() {
                        condition.place()
                    } else {
                        condition.block(base)
                    };
                    self.line(&format!("{keyword} {text} {{"));
                    self.indent = base + 1;
                    *all_exit &= self.stmts(body);
                    self.indent = base;
                }
                Cond::Let { pattern, value } => {
                    let payload_ty = self.analysis.cond_payloads[&(stmt_id, index)].clone();
                    let vars = self.analysis.cond_vars[&(stmt_id, index)].clone();
                    let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                    let tmp = self.fresh();
                    if index == 0 {
                        for Line(rel, statement) in pre {
                            self.line_at(base + rel, &statement);
                        }
                        self.line(&format!("if let Some({tmp}) = {opt_val} {{"));
                    } else if pre.is_empty() {
                        self.line(&format!("}} else if let Some({tmp}) = {opt_val} {{"));
                    } else {
                        self.line(&format!("}} else if let Some({tmp}) = {{"));
                        for Line(rel, statement) in pre {
                            self.line_at(base + 1 + rel, &statement);
                        }
                        self.line_at(base + 1, &opt_val);
                        self.line("} {");
                    }
                    self.indent = base + 1;
                    let mut slice = vars.as_slice();
                    self.emit_cond_pattern_assign(
                        pattern,
                        &payload_ty,
                        tmp,
                        &mut slice,
                        value.line,
                    );
                    *all_exit &= self.stmts(body);
                    self.indent = base;
                }
            }
        }
        self.indent = base;
        if let Some(body) = otherwise {
            self.line("} else {");
            self.indent = base + 1;
            *all_exit &= self.stmts(body);
            self.indent = base;
        }
        self.line("}");
    }

    fn while_statement(&mut self, stmt_id: usize, cond: &Cond, body: &[Stmt]) {
        // `while true:` — только выход по break; так же считает и вывод типов
        if crate::infer::always_true(cond) {
            self.line("loop {");
            self.indent += 1;
            self.stmts(body);
            self.indent -= 1;
            self.line("}");
            return;
        }
        match cond {
            Cond::Expr(expr) => {
                let condition = self.truth(expr);
                let text = if condition.pre.is_empty() {
                    condition.place()
                } else {
                    condition.block(self.indent)
                };
                self.line(&format!("while {text} {{"));
                self.indent += 1;
                self.stmts(body);
                self.indent -= 1;
                self.line("}");
            }
            Cond::Let { pattern, value } => {
                let base = self.indent;
                let payload_ty = self.analysis.cond_payloads[&(stmt_id, 0)].clone();
                let vars = self.analysis.cond_vars[&(stmt_id, 0)].clone();
                let (pre, opt_val) = self.opt_cond_code(value, &payload_ty);
                let tmp = self.fresh();
                if pre.is_empty() {
                    self.line(&format!("while let Some({tmp}) = {opt_val} {{"));
                } else {
                    self.line(&format!("while let Some({tmp}) = {{"));
                    for Line(rel, statement) in pre {
                        self.line_at(base + 1 + rel, &statement);
                    }
                    self.line_at(base + 1, &opt_val);
                    self.line("} {");
                }
                self.indent = base + 1;
                let mut slice = vars.as_slice();
                self.emit_cond_pattern_assign(pattern, &payload_ty, tmp, &mut slice, value.line);
                self.stmts(body);
                self.indent = base;
                self.line("}");
            }
        }
    }

    fn return_statement(&mut self, value: Option<&Expr>, line: u32) {
        let in_function = matches!(self.scope(), Scope::Fn { .. }) && !is_lambda(&self.scope());
        let Some(expr) = value else {
            if in_function && (self.ret != Type::Unit || self.may_return_null) {
                let name = match self.scope() {
                    Scope::Fn { name, .. } => name,
                    _ => unreachable!(),
                };
                self.line(&format!("aoclang::rt::no_return({name:?}, {line});"));
            } else {
                self.line("return;");
            }
            return;
        };
        let hint = if self.may_return_null {
            Type::Opt(Box::new(self.ret.clone()))
        } else {
            self.ret.clone()
        };
        let code = self.expr_as(expr, Some(&hint));
        self.emit(&code);
        if code.ty == Type::Never {
            if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                self.line(&format!("let _ = {};", code.value()));
            }
            if self.ret == Type::Unit && !self.may_return_null {
                self.line("return;");
            } else {
                self.line("return unreachable!();");
            }
            return;
        }
        let value = match (&code.ty, self.may_return_null) {
            (Type::Null, _) if !code.deferred_effect => "None".to_string(),
            (Type::Null, _) => format!("{{ let _ = {}; None }}", code.refer()),
            (_, true) if !is_optional(&code.ty) => format!("Some({})", code.value()),
            _ => code.value(),
        };
        self.line(&format!("return {value};"));
    }

    fn assert(&mut self, expr: &Expr, line: u32) {
        let comparison = match &expr.kind {
            ExprKind::Compare { first, rest } if rest.len() == 1 => Some((first, &rest[0])),
            _ => None,
        };
        let Some((first, (op, rhs))) = comparison else {
            let condition = self.truth(expr);
            self.emit(&condition);
            self.line(&format!("if !({}) {{", condition.place()));
            self.indent += 1;
            self.line(&format!(
                "aoclang::rt::assert_failed({line}, || String::new());"
            ));
            self.indent -= 1;
            self.line("}");
            return;
        };
        if matches!(op, CmpOp::In | CmpOp::NotIn) {
            self.assert_membership(first, rhs, *op == CmpOp::NotIn, line);
            return;
        }
        // операнды нужны дважды: в условии и в тексте сообщения
        let left = self.expr(first);
        let right = self.expr(rhs);
        let (mut pre, [left, right]) = self.materialize_pair(left, right);
        if left.ty == Type::Never || right.ty == Type::Never {
            for Line(rel, statement) in pre {
                self.line_at(self.indent + rel, &statement);
            }
            for c in [&left, &right] {
                if c.ty == Type::Never && !matches!(&c.val, Val::Owned(s) if is_temp_ident(s)) {
                    self.line(&format!("let _ = {};", c.value()));
                }
            }
            return;
        }
        let copy = is_copy(&left.ty) && is_copy(&right.ty);
        let mut operand = |code: &Code| {
            if copy && (matches!(code.val, Val::Place(_)) || is_frozen(code)) {
                return code.place();
            }
            let name = self.fresh();
            pre.push(stmt_line(format!("let {name} = {};", code.value())));
            name
        };
        let (a, b) = (operand(&left), operand(&right));
        for Line(rel, statement) in pre {
            self.line_at(self.indent + rel, &statement);
        }
        let (left_text, right_text) = if copy {
            (a.clone(), b.clone())
        } else {
            (format!("{a}.clone()"), format!("{b}.clone()"))
        };
        let operator = cmp_operator(*op);
        let condition = if matches!(op, CmpOp::Eq | CmpOp::Ne)
            && (left.ty == Type::Null || right.ty == Type::Null)
        {
            let (other, ty) = if left.ty == Type::Null {
                (&b, &right.ty)
            } else {
                (&a, &left.ty)
            };
            match (ty, op) {
                (Type::Opt(_) | Type::Null, CmpOp::Eq) => format!("({other}).is_none()"),
                (Type::Opt(_) | Type::Null, _) => format!("({other}).is_some()"),
                (_, CmpOp::Eq) => "false".to_string(),
                _ => "true".to_string(),
            }
        } else {
            format!("{left_text} {operator} {right_text}")
        };
        self.line(&format!("if !({condition}) {{"));
        self.indent += 1;
        self.line(&format!(
            "aoclang::rt::assert_failed({line}, || format!(\"{{}} {operator} {{}}\", aoclang::to_str(&{a}), aoclang::to_str(&{b})));"
        ));
        self.indent -= 1;
        self.line("}");
    }

    fn assert_membership(&mut self, item: &Expr, container: &Expr, negated: bool, line: u32) {
        let op = if negated { "not in" } else { "in" };
        let item = self.expr(item);
        let (pre, condition, message) = if let ExprKind::Range {
            start,
            stop,
            inclusive,
        } = &container.kind
        {
            let start = self.expr(start);
            let stop = self.expr(stop);
            let (mut pre, values) = self.materialize(vec![item, start, stop]);
            if values.iter().any(|v| v.ty == Type::Never) {
                for Line(level, text) in pre {
                    self.line_at(self.indent + level, &text);
                }
                for v in &values {
                    if v.ty == Type::Never && !matches!(&v.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", v.value()));
                    }
                }
                return;
            }
            let mut names = Vec::new();
            for value in values {
                let name = self.fresh();
                pre.push(stmt_line(format!("let {name} = {};", value.value())));
                names.push(name);
            }
            let (x, a, b) = (&names[0], &names[1], &names[2]);
            let dots = if *inclusive { "..=" } else { ".." };
            (
                pre,
                format!("aoclang::rt::in_range({x}, {a}, {b}, {inclusive})"),
                format!("format!(\"{{{x}}} {op} {{{a}}}{dots}{{{b}}}\")"),
            )
        } else {
            let container = self.expr(container);
            let (mut pre, [mut item, mut container]) = self.materialize_pair(item, container);
            if item.ty == Type::Never || container.ty == Type::Never {
                for Line(level, text) in pre {
                    self.line_at(self.indent + level, &text);
                }
                for v in [&item, &container] {
                    if v.ty == Type::Never && !matches!(&v.val, Val::Owned(s) if is_temp_ident(s)) {
                        self.line(&format!("let _ = {};", v.value()));
                    }
                }
                return;
            }
            for code in [&mut item, &mut container] {
                let name = self.fresh();
                pre.push(stmt_line(format!("let {name} = {};", code.refer())));
                code.val = Val::Ref(name);
            }
            (
                pre,
                self.membership_text(&item, &container),
                format!(
                    "format!(\"{{}} {op} {{}}\", aoclang::to_str({}), aoclang::to_str({}))",
                    item.refer(),
                    container.refer()
                ),
            )
        };
        for Line(level, text) in pre {
            self.line_at(self.indent + level, &text);
        }
        let failed = if negated {
            condition
        } else {
            format!("!({condition})")
        };
        self.line(&format!(
            "if {failed} {{ aoclang::rt::assert_failed({line}, || {message}); }}"
        ));
    }

    // ---------------------------------------------------------------- выражения

    fn expr(&mut self, expr: &Expr) -> Code {
        self.expr_with(expr, None, false)
    }

    /// Значение для чтения; `hint` — ожидаемый тип (нужен только литералу `null`).
    fn expr_as(&mut self, expr: &Expr, hint: Option<&Type>) -> Code {
        self.expr_with(expr, hint, false)
    }

    /// Значение в роли изменяемого места (запись по индексу, изменяющий метод, параметр `&mut`).
    fn expr_mut(&mut self, expr: &Expr) -> Code {
        self.expr_with(expr, None, true)
    }

    fn expr_with(&mut self, expr: &Expr, hint: Option<&Type>, mutate: bool) -> Code {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            return self.expr_with(low, hint, mutate);
        }
        let ty = self.ty(expr);
        // тип литерала никогда не «может отсутствовать»: `p = 5; p = null` делает необязательной
        // переменную p, а не само число
        let ty = match (&expr.kind, &ty) {
            (
                ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_),
                Type::Opt(inner),
            ) => (**inner).clone(),
            _ => ty,
        };
        match &expr.kind {
            ExprKind::Int(value) => {
                let text = if ty == Type::Float {
                    format!("{}f64", *value as f64)
                } else {
                    format!("{value}i64")
                };
                Code::owned(text, ty)
            }
            ExprKind::Float(value) => Code::owned(float_literal(*value), ty),
            ExprKind::Str(text) => {
                let literal = if ty == Type::Char {
                    format!("{:?}", text.chars().next().expect("в символе один знак"))
                } else {
                    format!("String::from({text:?})")
                };
                Code::owned(literal, ty)
            }
            ExprKind::Bool(value) => Code::owned(value.to_string(), ty),
            ExprKind::Null => {
                let inner = match hint {
                    Some(Type::Opt(inner)) => rust_type(inner),
                    _ => "()".to_string(),
                };
                Code::owned(format!("None::<{inner}>"), Type::Null)
            }
            ExprKind::Name(_) => self.name(expr, ty, mutate, true),
            ExprKind::Unary { operand, .. } => {
                let inner = self.expr(operand);
                if inner.ty == Type::Never || ty == Type::Never {
                    let pre = inner.pre.clone();
                    return self.never_code_from(pre, &[inner], ty);
                }
                let text = match &ty {
                    Type::Tuple(items) if items.len() == 2 => {
                        format!("{{ let __u = {}; (-__u.0, -__u.1) }}", inner.value())
                    }
                    Type::Tuple(items) if items.len() == 3 => {
                        format!(
                            "{{ let __u = {}; (-__u.0, -__u.1, -__u.2) }}",
                            inner.value()
                        )
                    }
                    _ => format!("(-{})", inner.value()),
                };
                Code {
                    pre: inner.pre,
                    val: Val::Owned(text),
                    ty,
                    deferred_effect: inner.deferred_effect,
                }
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(expr, *op, lhs, rhs),
            ExprKind::Compare { first, rest } => self.compare(expr, first, rest),
            ExprKind::Boolean { op, operands } => self.boolean(*op, operands),
            ExprKind::Not(operand) => {
                let inner = self.truth(operand);
                let text = format!("(!{})", inner.place());
                Code {
                    pre: inner.pre,
                    val: Val::Owned(text),
                    ty,
                    deferred_effect: inner.deferred_effect,
                }
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                let level = self.indent;
                let condition = self.truth(cond);
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let branch_hint = Some(&effective_ty);
                let left = self.expr_as(then, branch_hint);
                let right = self.expr_as(otherwise, branch_hint);
                let deferred_effect =
                    condition.deferred_effect || left.has_effect() || right.has_effect();
                let text = format!(
                    "if {} {} else {}",
                    condition.place(),
                    self.braced_as(&left, &effective_ty, level),
                    self.braced_as(&right, &effective_ty, level)
                );
                Code {
                    pre: condition.pre,
                    val: Val::Owned(text),
                    ty: effective_ty,
                    deferred_effect,
                }
            }
            ExprKind::Call { func, args } => self.call(expr, func, args, hint),
            ExprKind::Index { recv, index } => {
                if mutate {
                    self.index_mut(expr, recv, index)
                } else {
                    self.index(expr, recv, index)
                }
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.index_default(expr, recv, index, default),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => self.slice_of(
                expr,
                recv,
                start.as_deref(),
                stop.as_deref(),
                step.as_deref(),
            ),
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => self.range_expr(expr, start, stop, *inclusive),
            ExprKind::Unwrap(inner)
                if mutate && !matches!(self.ty(inner), Type::Null | Type::Never) =>
            {
                let opt = self.expr_mut(inner);
                let place = opt.place();
                Code {
                    pre: opt.pre,
                    val: Val::Ref(format!(
                        "aoclang::rt::unwrap_opt(({place}).as_mut(), {})",
                        expr.line
                    )),
                    ty,
                    deferred_effect: true,
                }
            }
            ExprKind::Unwrap(inner) => self.unwrap_expr(expr, inner),
            ExprKind::Coalesce { lhs, rhs } => self.coalesce_expr(expr, lhs, rhs, hint),
            ExprKind::Match { subject, arms } => self.match_expr(expr, subject, arms, hint),
            ExprKind::List(items) => self.list_literal(expr, items),
            ExprKind::Dict(pairs) => self.dict_literal(expr, pairs),
            ExprKind::Set(items) => self.set_literal(expr, items),
            ExprKind::Tuple(items) => self.tuple_literal(expr, items),
            ExprKind::Method { recv, name, args } => self.method(expr, recv, name, args),
            ExprKind::Attr { recv, name } => self.attr(expr, recv, name, mutate),
            ExprKind::Lambda { params, body } => self.lambda(expr, params, body),
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => self.comprehension(expr, item, clauses),
            ExprKind::SetComp {
                expr: item,
                clauses,
            } => self.set_comp(expr, item, clauses),
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => self.dict_comp(expr, key, value, clauses),
            ExprKind::DoBlock { stmts, result } => {
                self.do_block(expr, stmts, result.as_deref(), hint)
            }
            ExprKind::PipeBind(pb) if !pb.optional => {
                let input = &pb.input;
                let internal = &pb.internal;
                let body = &pb.body;
                let owner = self.owner_of(internal);
                let var_ty = {
                    let raw = self.var_type(&owner, internal).clone();
                    if raw == Type::Null {
                        match self
                            .analysis
                            .null_inner
                            .get(&(owner.clone(), internal.clone()))
                        {
                            Some(inner) => Type::Opt(Box::new(inner.clone())),
                            None => Type::Null,
                        }
                    } else {
                        raw
                    }
                };
                let in_code = self.expr_as(input, Some(&var_ty));
                let stored_in = self.stored(&var_ty, &in_code);
                let mut pre = in_code.pre;
                pre.push(stmt_line(format!(
                    "{} = {stored_in};",
                    rust_ident(internal)
                )));
                let body_code = self.expr_with(body, hint, mutate);
                pre.extend(body_code.pre);
                Code {
                    pre,
                    val: body_code.val,
                    ty: body_code.ty,
                    deferred_effect: in_code.deferred_effect || body_code.deferred_effect,
                }
            }
            ExprKind::PipeBind(pb) => {
                let input = &pb.input;
                let internal = &pb.internal;
                let body = &pb.body;
                let level = self.indent;
                let owner = self.owner_of(internal);
                let bound_ty = {
                    let raw = self.var_type(&owner, internal).clone();
                    if raw == Type::Null {
                        match self
                            .analysis
                            .null_inner
                            .get(&(owner.clone(), internal.clone()))
                        {
                            Some(inner) => Type::Opt(Box::new(inner.clone())),
                            None => Type::Null,
                        }
                    } else {
                        raw
                    }
                };
                let lhs_opt_ty = Type::Opt(Box::new(bound_ty.clone()));
                let left = self.expr_as(input, Some(&lhs_opt_ty));
                if left.ty == Type::Never {
                    let pre = left.pre.clone();
                    return self.never_code_from(pre, &[left], ty);
                }
                let left_is_null = left.ty == Type::Null;
                if ty == Type::Unit {
                    let saved_indent = self.indent;
                    self.indent = level + 1;
                    let right = self.expr(body);
                    self.indent = saved_indent;
                    let left_ref = left.refer();
                    let left_val = left.value();
                    let right_val = right.value();
                    let right_is_unit = right.ty == Type::Unit;
                    let mut pre = left.pre;
                    if left_is_null {
                        pre.push(stmt_line(format!("let _ = {left_ref};")));
                        return Code::unit(pre);
                    }
                    let tmp = self.fresh();
                    let stored_tmp = self.wrap_optional(internal, &bound_ty, tmp.clone());
                    pre.push(Line(0, format!("if let Some({tmp}) = {left_val} {{")));
                    pre.push(Line(1, format!("{} = {stored_tmp};", rust_ident(internal))));
                    for Line(rel, st) in right.pre {
                        pre.push(Line(1 + rel, st));
                    }
                    if !right_is_unit {
                        pre.push(Line(1, format!("let _ = {right_val};")));
                    }
                    pre.push(Line(0, "}".to_string()));
                    return Code::unit(pre);
                }
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let none_rs = match &effective_ty {
                    Type::Opt(inner) => format!("None::<{}>", rust_type(inner)),
                    _ => "None::<()>".to_string(),
                };
                let saved_indent = self.indent;
                self.indent = level + 2;
                let right = self.expr_as(body, Some(&effective_ty));
                self.indent = saved_indent;
                let deferred_effect = left.deferred_effect || right.has_effect();
                let text = if left_is_null {
                    format!("{{ let _ = {}; {none_rs} }}", left.refer())
                } else {
                    let tmp = self.fresh();
                    let stored_tmp = self.wrap_optional(internal, &bound_ty, tmp.clone());
                    let right_val = self.stored(&effective_ty, &right);
                    let pad1 = INDENT.repeat(level + 1);
                    let pad2 = INDENT.repeat(level + 2);
                    let mut some_arm = String::from("{\n");
                    let _ = writeln!(some_arm, "{pad2}{} = {stored_tmp};", rust_ident(internal));
                    for Line(rel, st) in &right.pre {
                        let _ = writeln!(some_arm, "{}{st}", INDENT.repeat(level + 2 + rel));
                    }
                    let _ = writeln!(some_arm, "{pad2}{right_val}");
                    let _ = write!(some_arm, "{pad1}}}");
                    format!(
                        "match {} {{\n{pad1}Some({tmp}) => {some_arm},\n{pad1}None => {none_rs},\n{}}}",
                        left.value(),
                        INDENT.repeat(level)
                    )
                };
                Code {
                    pre: left.pre,
                    val: Val::Owned(text),
                    ty: effective_ty,
                    deferred_effect,
                }
            }
            ExprKind::It | ExprKind::Pipe { .. } => {
                unreachable!("конвейер и it должны быть понижены при проверке типов")
            }
        }
    }

    fn is_builtin_const(&self, key: &str) -> bool {
        !self.common.iter().any(|c| c == key)
            && self.scopes.iter().all(|s| {
                !self
                    .analysis
                    .vars
                    .contains_key(&(s.clone(), key.to_string()))
            })
    }

    /// Имя переменной: по ссылке — параметр-контейнер; после проверки на null — само значение.
    fn name(&mut self, expr: &Expr, ty: Type, mutate: bool, unwrap: bool) -> Code {
        let key = self.name_key(expr);
        if self.is_builtin_const(&key) {
            match key.as_str() {
                "LEFT" | "FORWARD" => {
                    return Code::owned("aoclang::seq::DIR_LEFT".to_string(), ty);
                }
                "RIGHT" | "BACK" => {
                    return Code::owned("aoclang::seq::DIR_RIGHT".to_string(), ty);
                }
                _ => {}
            }
            let source = match key.as_str() {
                "DIRS4" => Some("dirs4"),
                "DIRS8" => Some("dirs8"),
                "NORTH" => Some("north"),
                "EAST" => Some("east"),
                "SOUTH" => Some("south"),
                "WEST" => Some("west"),
                _ => None,
            };
            if let Some(source) = source {
                return Code::owned(format!("aoclang::grid::{source}()"), ty);
            }
        }
        let owner = self.owner_of(&key);
        let ident = rust_ident(&key);
        let captured = owner == Scope::Common && self.captured_common.contains(&key);
        let place = if owner == Scope::Common && !captured {
            self.owned_place(&owner, &key)
        } else if self.by_ref.contains(&key) {
            // параметр-контейнер передан по ссылке: разыменовываем — чтение, запись и клонирование
            format!("(*{ident})")
        } else {
            ident.clone()
        };
        let val = if unwrap && self.analysis.unwrapped.contains(&expr.id) {
            // изменяемое место — только у владеющих переменных и параметров `&mut`
            let read_only = self.by_ref.contains(&key) && !self.by_mut.contains(&key);
            let projection = if mutate && !read_only {
                "as_mut"
            } else {
                "as_ref"
            };
            // общая переменная — поле структуры, параметр-контейнер — по ссылке
            let base = if owner == Scope::Common && !captured {
                self.owned_place(&owner, &key)
            } else {
                ident.clone()
            };
            Val::Ref(format!("{base}.{projection}().unwrap()"))
        } else {
            Val::Place(place)
        };
        Code {
            pre: Vec::new(),
            val,
            ty,
            deferred_effect: false,
        }
    }

    fn binary(&mut self, expr: &Expr, op: BinOp, lhs: &Expr, rhs: &Expr) -> Code {
        let line = expr.line;
        let result = self.ty(expr);
        let left_ty = self.ty(lhs);
        let right_ty = self.ty(rhs);
        let left = self.expr(lhs);
        let right = self.expr(rhs);
        let (pre, [left, right]) = self.materialize_pair(left, right);
        if left.ty == Type::Never || right.ty == Type::Never || result == Type::Never {
            return self.never_code_from(pre, &[left, right], result);
        }
        let deferred_effect = left.deferred_effect || right.deferred_effect;
        let text = binary_text(op, &left, &left_ty, &right, &right_ty, &result, line);
        Code {
            pre,
            val: Val::Owned(text),
            ty: result,
            deferred_effect,
        }
    }

    /// `x == null` и `x != null`; значение без «может отсутствовать» никогда не равно `null`.
    fn null_comparison(&mut self, op: CmpOp, other: &Expr) -> Option<Code> {
        if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            return None;
        }
        // сравнение с null смотрит на саму переменную, даже если она уже проверена
        let code = match &other.kind {
            ExprKind::Name(_) => {
                let ty = self.ty(other);
                self.name(other, ty, false, false)
            }
            _ => self.expr(other),
        };
        if code.ty == Type::Never {
            let pre = code.pre.clone();
            return Some(self.never_code_from(pre, &[code], Type::Never));
        }
        let probe = code.place();
        let text = match (&code.ty, op) {
            (Type::Opt(_) | Type::Null, CmpOp::Eq) => format!("{probe}.is_none()"),
            (Type::Opt(_) | Type::Null, CmpOp::Ne) => format!("{probe}.is_some()"),
            _ => format!("{{ let _ = {}; {} }}", code.refer(), op == CmpOp::Ne),
        };
        Some(Code {
            pre: code.pre,
            val: Val::Owned(text),
            ty: Type::Bool,
            deferred_effect: code.deferred_effect,
        })
    }

    fn compare(&mut self, expr: &Expr, first: &Expr, rest: &[(CmpOp, Expr)]) -> Code {
        if let [(op, rhs)] = rest {
            if matches!(op, CmpOp::In | CmpOp::NotIn) {
                return self.contains(expr, first, rhs, *op == CmpOp::NotIn);
            }
            if self.ty(first) == Type::Never || self.ty(rhs) == Type::Never {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                return self.never_code_from(pre, &[left, right], self.ty(expr));
            }
            let other = match (&first.kind, &rhs.kind) {
                (ExprKind::Null, _) => Some(rhs),
                (_, ExprKind::Null) => Some(first),
                _ => None,
            };
            if let Some(other) = other {
                return self
                    .null_comparison(*op, other)
                    .unwrap_or_else(|| Code::owned("false", Type::Bool));
            }
            // Сравнение с переменной типа `Type::Null` (`n = null; xs != n`) проверяем ДО
            // `dataset::is_dataset`, иначе сравнение списка с `n` ошибочно пойдёт в маску.
            if matches!(op, CmpOp::Eq | CmpOp::Ne)
                && (self.ty(first) == Type::Null || self.ty(rhs) == Type::Null)
            {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                let deferred_effect = left.deferred_effect || right.deferred_effect;
                let eq = matches!(op, CmpOp::Eq);
                let text = match (&left.ty, &right.ty) {
                    (Type::Null, Type::Null) => {
                        format!(
                            "{{ let _ = {}; let _ = {}; {eq} }}",
                            left.refer(),
                            right.refer()
                        )
                    }
                    (Type::Null, Type::Opt(_)) => {
                        let check = if eq { "is_none" } else { "is_some" };
                        format!(
                            "{{ let _ = {}; {}.{}() }}",
                            left.refer(),
                            right.place(),
                            check
                        )
                    }
                    (Type::Opt(_), Type::Null) => {
                        let check = if eq { "is_none" } else { "is_some" };
                        format!(
                            "{{ let _ = {}; {}.{}() }}",
                            right.refer(),
                            left.place(),
                            check
                        )
                    }
                    _ => {
                        format!(
                            "{{ let _ = {}; let _ = {}; {} }}",
                            left.refer(),
                            right.refer(),
                            !eq
                        )
                    }
                };
                return Code {
                    pre,
                    val: Val::Owned(text),
                    ty: Type::Bool,
                    deferred_effect,
                };
            }
            // сравнение со списком даёт маску
            if dataset::is_dataset(&self.ty(first)) || dataset::is_dataset(&self.ty(rhs)) {
                let left = self.expr(first);
                let right = self.expr(rhs);
                let (pre, [left, right]) = self.materialize_pair(left, right);
                let deferred_effect = left.deferred_effect || right.deferred_effect;
                let text = dataset::mask_text(
                    *op,
                    &left,
                    &left.ty.clone(),
                    &right,
                    &right.ty.clone(),
                    expr.line,
                );
                return Code {
                    pre,
                    val: Val::Owned(text),
                    ty: Type::List(Box::new(Type::Bool)),
                    deferred_effect,
                };
            }
            let left = self.expr(first);
            let right = self.expr(rhs);
            let (pre, [left, right]) = self.materialize_pair(left, right);
            let deferred_effect = left.deferred_effect || right.deferred_effect;
            let text = format!("({} {} {})", left.place(), cmp_operator(*op), right.place());
            return Code {
                pre,
                val: Val::Owned(text),
                ty: Type::Bool,
                deferred_effect,
            };
        }
        // цепочка сравнений длины >= 2: плоский помеченный блок с коротким замыканием,
        // каждый операнд вычисляется не более раза и без рекурсивного роста вложенности
        self.temp += 1;
        let label = format!("'__cmp{}", self.temp);
        let base_level = self.indent;
        let saved_indent = self.indent;
        let mut any_effect = false;
        self.indent = base_level + 1;
        let pad = INDENT.repeat(base_level + 1);
        let mut text = format!("{label}: {{\n");
        let e0 = self.expr(first);
        any_effect |= e0.has_effect();
        for Line(rel, statement) in &e0.pre {
            let _ = writeln!(text, "{}{statement}", INDENT.repeat(base_level + 1 + rel));
        }
        if e0.ty == Type::Never {
            if !matches!(&e0.val, Val::Owned(s) if is_temp_ident(s)) {
                let _ = writeln!(text, "{pad}let _ = {};", e0.value());
            }
            let _ = writeln!(text, "{pad}break {label} false;");
        } else {
            let mut prev_var = self.fresh();
            let _ = writeln!(text, "{pad}let {prev_var} = {};", e0.value());
            for (idx, (op, rhs)) in rest.iter().enumerate() {
                let code = self.expr(rhs);
                any_effect |= code.has_effect();
                for Line(rel, statement) in &code.pre {
                    let _ = writeln!(text, "{}{statement}", INDENT.repeat(base_level + 1 + rel));
                }
                if code.ty == Type::Never {
                    if !matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                        let _ = writeln!(text, "{pad}let _ = {};", code.value());
                    }
                    let _ = writeln!(text, "{pad}break {label} false;");
                    break;
                }
                let next_var = self.fresh();
                let _ = writeln!(text, "{pad}let {next_var} = {};", code.value());
                let op_str = cmp_operator(*op);
                if idx + 1 == rest.len() {
                    let _ = writeln!(text, "{pad}((&{prev_var}) {op_str} (&{next_var}))");
                } else {
                    let _ = writeln!(
                        text,
                        "{pad}if !((&{prev_var}) {op_str} (&{next_var})) {{ break {label} false; }}"
                    );
                    prev_var = next_var;
                }
            }
        }
        self.indent = saved_indent;
        let _ = write!(text, "{}}}", INDENT.repeat(base_level));
        let res_ty = if self.ty(expr) == Type::Never {
            Type::Never
        } else {
            Type::Bool
        };
        Code {
            pre: Vec::new(),
            val: Val::Owned(text),
            ty: res_ty,
            deferred_effect: any_effect,
        }
    }

    /// `a and b` — правая часть вычисляется только при нужде: её подготовка уходит в блок.
    fn boolean(&mut self, op: BoolOp, operands: &[Expr]) -> Code {
        let level = self.indent;
        let mut pre = Vec::new();
        let mut parts = Vec::new();
        let mut deferred_effect = false;
        for (index, operand) in operands.iter().enumerate() {
            let code = self.truth(operand);
            if index == 0 {
                deferred_effect |= code.deferred_effect;
                pre.extend(code.pre.iter().cloned());
                parts.push(code.place());
            } else {
                deferred_effect |= code.has_effect();
                parts.push(code.block(level));
            }
        }
        let joiner = match op {
            BoolOp::And => " && ",
            BoolOp::Or => " || ",
        };
        Code {
            pre,
            val: Val::Owned(format!("({})", parts.join(joiner))),
            ty: Type::Bool,
            deferred_effect,
        }
    }

    /// Условие: значение приводится к логическому по правилам истинности (`null` всегда ложен,
    /// присутствующее значение в `Option<T>` проверяется по тем же правилам, что и `T`).
    fn truth(&mut self, expr: &Expr) -> Code {
        let code = self.expr(expr);
        let probe = code.place();
        let text = match &code.ty {
            Type::Bool => probe,
            Type::Int => format!("({probe} != 0)"),
            Type::Float => format!("({probe} != 0.0)"),
            Type::Str
            | Type::List(_)
            | Type::Dict(..)
            | Type::Set(_)
            | Type::Grid
            | Type::RectIndex
            | Type::AABox(_) => {
                format!("(!{probe}.is_empty())")
            }
            Type::Null => format!("({probe}.is_some())"),
            Type::Never => {
                if matches!(&code.val, Val::Owned(s) if is_temp_ident(s)) {
                    "false".to_string()
                } else {
                    format!("{{ let _ = {}; false }}", code.value())
                }
            }
            Type::Opt(inner) => match inner.as_ref() {
                Type::Bool => format!("(({probe}) == Some(true))"),
                Type::Int => format!("(({probe}).is_some_and(|__v| __v != 0))"),
                Type::Float => format!("(({probe}).is_some_and(|__v| __v != 0.0))"),
                Type::Str
                | Type::List(_)
                | Type::Dict(..)
                | Type::Set(_)
                | Type::Grid
                | Type::RectIndex
                | Type::AABox(_) => {
                    format!("(({probe}).as_ref().is_some_and(|__v| !__v.is_empty()))")
                }
                _ => format!("({probe}.is_some())"),
            },
            other => unreachable!("вывод типов не пропускает {other:?} в условии"),
        };
        Code {
            pre: code.pre,
            val: Val::Owned(text),
            ty: Type::Bool,
            deferred_effect: code.deferred_effect,
        }
    }

    fn call(&mut self, expr: &Expr, func: &Expr, args: &[Arg], hint: Option<&Type>) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        let ExprKind::Name(name) = &func.kind else {
            // (x => x * 2)(3): вызов записанной прямо стрелочной функции
            return self.call_value(expr, func, args);
        };
        // переменная или параметр, в котором хранится функция-значение: f = x => x * 2; f(3)
        if self.analysis.names.contains_key(&func.id) && matches!(self.ty(func), Type::Func(..)) {
            return self.call_value(expr, func, args);
        }
        if let Some(key) = self.function_key(name) {
            return self.call_function(expr, &key, args);
        }
        match name.as_str() {
            "print" => {
                let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                let (mut pre, codes) = self.materialize(raw);
                let shown: Vec<String> = codes.iter().map(Code::refer).collect();
                pre.push(stmt_line(format!(
                    "aoclang::print(&[{}]);",
                    shown.join(", ")
                )));
                Code::unit(pre)
            }
            "dbg" => {
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                if args.len() == 1 {
                    let v = self.expr_as(&args[0].value, Some(&effective_ty));
                    if v.ty == Type::Never {
                        return self.never_code_from(v.pre.clone(), &[v], effective_ty);
                    }
                    let mut pre = v.pre.clone();
                    let tmp = self.fresh();
                    let stored_v = self.stored(&effective_ty, &v);
                    pre.push(stmt_line(format!(
                        "let mut {tmp}: {} = {stored_v};",
                        rust_type(&effective_ty)
                    )));
                    pre.push(stmt_line(format!("aoclang::dbg_write(&{tmp});")));
                    Code {
                        pre,
                        val: Val::Owned(tmp),
                        ty: effective_ty,
                        deferred_effect: false,
                    }
                } else {
                    let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                    let (mut pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, Type::Str);
                    }
                    let shown: Vec<String> = codes.iter().map(Code::refer).collect();
                    let tmp = self.fresh();
                    pre.push(stmt_line(format!(
                        "let mut {tmp}: String = aoclang::dbg_concat(&[{}], {});",
                        shown.join(", "),
                        expr.line
                    )));
                    Code {
                        pre,
                        val: Val::Owned(tmp),
                        ty: Type::Str,
                        deferred_effect: false,
                    }
                }
            }
            "tap" => {
                let effective_ty = if ty == Type::Null {
                    hint.cloned().unwrap_or(Type::Null)
                } else {
                    ty.clone()
                };
                let v = self.expr_as(&args[0].value, Some(&effective_ty));
                let cb_code = self.expr(&args[1].value);
                if v.ty == Type::Never || cb_code.ty == Type::Never {
                    let (pre, [v, cb_code]) = self.materialize_pair(v, cb_code);
                    return self.never_code_from(pre, &[v, cb_code], effective_ty);
                }
                let val_param_ty = match &cb_code.ty {
                    Type::Func(ps, _) if ps.len() == 1 => ps[0].clone(),
                    _ => effective_ty.clone(),
                };
                let mut pre = v.pre.clone();
                let tmp = self.fresh();
                let stored_v = self.stored(&effective_ty, &v);
                pre.push(stmt_line(format!(
                    "let mut {tmp}: {} = {stored_v};",
                    rust_type(&effective_ty)
                )));
                pre.extend(cb_code.pre.iter().cloned());
                let cb = data::callback(&cb_code);
                let arg_ref = if effective_ty == val_param_ty {
                    format!("&{tmp}")
                } else if val_param_ty == Type::Null {
                    "&None::<()>".to_string()
                } else {
                    let arg_tmp = Code::owned(tmp.clone(), effective_ty.clone());
                    format!("&({})", self.stored(&val_param_ty, &arg_tmp))
                };
                pre.push(stmt_line(format!("let _ = ({cb})({arg_ref});")));
                Code {
                    pre,
                    val: Val::Owned(tmp),
                    ty: effective_ty,
                    deferred_effect: false,
                }
            }
            "input" => match args.len() {
                0 => self.result(
                    format!("aoclang::input::read(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), {line})"),
                    ty,
                    Vec::new(),
                ),
                1 => {
                    let raw = vec![self.expr(&args[0].value)];
                    let (pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let call = match &codes[0].ty {
                        Type::Int => format!(
                            "aoclang::input::read_year(AOC_NAME, env!(\"CARGO_MANIFEST_DIR\"), {}, {line})",
                            codes[0].value()
                        ),
                        _ => format!(
                            "aoclang::input::read_file(env!(\"CARGO_MANIFEST_DIR\"), {}, {line})",
                            codes[0].refer()
                        ),
                    };
                    self.result(call, ty, pre)
                }
                2 => {
                    let raw: Vec<Code> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                    let (pre, codes) = self.materialize(raw);
                    if codes.iter().any(|c| c.ty == Type::Never) {
                        return self.never_code_from(pre, &codes, ty);
                    }
                    let call = format!(
                        "aoclang::input::read_year_file(env!(\"CARGO_MANIFEST_DIR\"), {}, {}, {line})",
                        codes[0].value(),
                        codes[1].refer()
                    );
                    self.result(call, ty, pre)
                }
                _ => unreachable!("число аргументов input проверено выводом типов"),
            },
            "fail" => {
                let [arg] = args else {
                    unreachable!("у «fail» один аргумент: проверяет вывод типов")
                };
                let code = self.expr(&arg.value);
                let mut pre = code.pre.clone();
                if code.ty == Type::Never {
                    return self.never_code_from(pre, &[code], Type::Never);
                }
                let temp = self.fresh();
                pre.push(stmt_line(format!(
                    "let mut {temp}: () = aoclang::rt::fail({line}, {});",
                    code.refer()
                )));
                Code {
                    pre,
                    val: Val::Owned(temp),
                    ty: Type::Never,
                    deferred_effect: false,
                }
            }
            "abs" | "str" | "int" | "float" => {
                let [arg] = args else {
                    unreachable!("у «{name}» один аргумент: проверяет вывод типов")
                };
                let code = self.expr(&arg.value);
                let arg_ty = code.ty.clone();
                let pre = code.pre.clone();
                if arg_ty == Type::Never && name == "abs" {
                    return self.never_code_from(pre, &[code], ty);
                }
                let text = match name.as_str() {
                    "abs" => self.abs_text(&code, &arg_ty, line),
                    "str" => format!("aoclang::to_str({})", code.refer()),
                    "int" => match arg_ty {
                        Type::Int => code.value(),
                        Type::Float => format!("({} as i64)", code.value()),
                        Type::Str => format!("aoclang::rt::parse_int({}, {line})", code.refer()),
                        // символ и другое — через текстовое представление
                        _ => format!(
                            "aoclang::rt::parse_int(&aoclang::to_str({}), {line})",
                            code.refer()
                        ),
                    },
                    _ => match arg_ty {
                        Type::Float => code.value(),
                        Type::Int => format!("({} as f64)", code.value()),
                        Type::Str => format!("aoclang::rt::parse_float({}, {line})", code.refer()),
                        _ => format!(
                            "aoclang::rt::parse_float(&aoclang::to_str({}), {line})",
                            code.refer()
                        ),
                    },
                };
                self.result(text, ty, pre)
            }
            "min" | "max" => {
                let cb_mut_ctx = self.inline_args_need_mut_ctx(args);
                let raw: Vec<Code> = args
                    .iter()
                    .map(|arg| {
                        let code = self.expr(&arg.value);
                        if !matches!(code.ty, Type::Func(..))
                            && ((cb_mut_ctx && self.touches_common_place(&code))
                                || self.inline_args_mutate_var(args, &arg.value))
                        {
                            self.snapshot(code)
                        } else {
                            code
                        }
                    })
                    .collect();
                let (pre, codes) = self.materialize(raw);
                if codes.iter().any(|c| c.ty == Type::Never) {
                    return self.never_code_from(pre, &codes, ty);
                }
                let mut values = Vec::new();
                let mut key: Option<Code> = None;
                for (arg, code) in args.iter().zip(codes) {
                    match arg.name.as_deref() {
                        None => values.push(code),
                        Some("key") => key = Some(code),
                        _ => {}
                    }
                }
                // min(xs, key=f) / min(xs): элемент с наименьшим или наибольшим значением/ключом
                if let [code] = values.as_slice()
                    && let Type::List(item) | Type::Set(item) = &code.ty
                {
                    let is_set = matches!(&code.ty, Type::Set(_));
                    if let Some(key_code) = key {
                        let pick = if name == "min" { "min_by" } else { "max_by" };
                        let slice_arg = if is_set {
                            format!("&aoclang::seq::set_to_vec({})", code.refer())
                        } else {
                            code.refer()
                        };
                        let text = format!(
                            "aoclang::seq::{pick}({slice_arg}, {line}, {})",
                            data::callback(&key_code)
                        );
                        return self.result(text, (**item).clone(), pre);
                    }
                    let text = if is_set {
                        let pick = if name == "min" {
                            "min_of_set"
                        } else {
                            "max_of_set"
                        };
                        format!("aoclang::seq::{pick}({}, {line})", code.refer())
                    } else {
                        let pick = if name == "min" { "min_of" } else { "max_of" };
                        format!("aoclang::seq::{pick}({}, {line})", code.refer())
                    };
                    return self.result(text, (**item).clone(), pre);
                }
                // список/множество и число: ограничение каждого элемента
                if let [left, right] = values.as_slice()
                    && (matches!(left.ty, Type::List(_) | Type::Set(_))
                        || matches!(right.ty, Type::List(_) | Type::Set(_)))
                {
                    let (container, scalar, item, is_set) = match (&left.ty, &right.ty) {
                        (Type::List(item), _) => (left, right, item, false),
                        (_, Type::List(item)) => (right, left, item, false),
                        (Type::Set(item), _) => (left, right, item, true),
                        (_, Type::Set(item)) => (right, left, item, true),
                        _ => unreachable!("два аргумента min/max — список/множество и число"),
                    };
                    let item_ty = rust_type(item);
                    let pick = if name == "min" { "min_val" } else { "max_val" };
                    let text = if is_set {
                        format!(
                            "({}).iter().copied().map(|v_x: {item_ty}| aoclang::rt::{pick}(v_x, {})).collect::<std::collections::BTreeSet<_>>()",
                            container.place(),
                            scalar.value()
                        )
                    } else {
                        format!(
                            "aoclang::seq::map({}, |v_x: &{item_ty}| aoclang::rt::{pick}(*v_x, {}))",
                            container.refer(),
                            scalar.value()
                        )
                    };
                    return self.result(text, ty, pre);
                }
                let pick = if name == "min" { "min_val" } else { "max_val" };
                let mut text = values[0].value();
                for value in &values[1..] {
                    text = format!("aoclang::rt::{pick}({text}, {})", value.value());
                }
                self.result(text, ty, pre)
            }
            other => {
                if let Some(code) = self.collection_builtin(expr, other, args) {
                    return code;
                }
                unreachable!("неизвестная встроенная функция «{other}»")
            }
        }
    }

    fn abs_text(&self, code: &Code, arg_ty: &Type, line: u32) -> String {
        let abs = |value: &str, ty: &Type| {
            if *ty == Type::Int {
                format!("aoclang::rt::int_abs({value}, {line})")
            } else {
                format!("({value}).abs()")
            }
        };
        match arg_ty {
            Type::List(item) => format!(
                "({}).iter().copied().map(|x| {}).collect::<Vec<_>>()",
                code.place(),
                abs("x", item)
            ),
            Type::Set(item) => format!(
                "({}).iter().copied().map(|x| {}).collect::<std::collections::BTreeSet<_>>()",
                code.place(),
                abs("x", item)
            ),
            _ => abs(&code.value(), arg_ty),
        }
    }

    /// Вызов функции пользователя: аргументы вычисляются слева направо во временные переменные;
    /// контейнеры передаются по ссылке в зависимости от того, меняет ли их функция.
    fn call_function(&mut self, expr: &Expr, key: &(Scope, String), args: &[Arg]) -> Code {
        let ty = self.ty(expr);
        let info = self.analysis.functions[key].clone();
        let modes = self
            .analysis
            .param_modes
            .get(key)
            .cloned()
            .unwrap_or_default();
        // функция видит общую структуру (читает или меняет): её поля нельзя заимствовать в том же вызове
        let common_prefix = if self.building_common {
            "c.c_"
        } else {
            "__ctx.c_"
        };
        let const_prefix = if self.building_common {
            "c.__const.c_"
        } else {
            "__ctx.__const.c_"
        };
        let sees_common = self.ctx_parameter(key).is_some() && !self.building_common
            || self.building_common && self.fn_reads_common(&self.scope_of_key(key));
        let mut raw_codes = Vec::with_capacity(args.len());
        let mut keep_place = Vec::with_capacity(args.len());
        for (position, (arg, param)) in args.iter().zip(&info.params).enumerate() {
            // изменяемому параметру нужно изменяемое место (`ys[0]`, а не ссылка для чтения)
            let mutable = matches!(modes.get(position), Some(ParamMode::Mutate));
            let mut code = self.expr_with(&arg.value, Some(param), mutable);
            // Скалярный или не-именованный читаемый аргумент может обращаться к передаваемому
            // изменяемому контейнеру: `add(xs, xs[0])`, `f(xs, ys[xs[0]])`.
            // Замораживаем его до выдачи изменяемых ссылок и перемещения контейнера в `Some`.
            let arg_expr = self
                .analysis
                .lowered
                .get(&arg.value.id)
                .unwrap_or(&arg.value);
            if modes.contains(&ParamMode::Mutate)
                && (modes.get(position) == Some(&ParamMode::Value)
                    || (modes.get(position) == Some(&ParamMode::Read)
                        && !matches!(arg_expr.kind, ExprKind::Name(_))))
            {
                code = self.snapshot(code);
            }
            raw_codes.push(code);
            keep_place.push(mutable);
        }
        let (mut pre, codes) = self.materialize_except(raw_codes, &keep_place);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let mut call_args = Vec::new();
        // общие поля, временно изъятые из структуры: поле и его временная копия
        let mut taken: Vec<(String, String)> = Vec::new();
        let mut optional_places = Vec::new();
        for (position, code) in codes.into_iter().enumerate() {
            let param_ty = &info.params[position];
            let needs_opt_coerce = matches!(param_ty, Type::Opt(_))
                && (code.ty == Type::Null || !is_optional(&code.ty));
            let touches_common =
                code.place().contains(common_prefix) || code.place().contains(const_prefix);
            let value = match modes.get(position) {
                Some(ParamMode::Read) => {
                    if needs_opt_coerce {
                        format!("&({})", self.stored(param_ty, &code))
                    } else if sees_common && touches_common {
                        // читающему параметру достаточно копии (заимствование общей структуры конфликтовало бы)
                        format!("&({})", code.value())
                    } else {
                        code.refer()
                    }
                }
                Some(ParamMode::Mutate)
                    if needs_opt_coerce
                        && (code.ty == Type::Null || matches!(code.val, Val::Owned(_))) =>
                {
                    format!("&mut ({})", self.stored(param_ty, &code))
                }
                Some(ParamMode::Mutate) => {
                    let mut place = code.mut_ref();
                    if sees_common && touches_common {
                        let (lines, local) = self.take_common(&place, common_prefix, &mut taken);
                        pre.extend(lines);
                        place = local;
                    }
                    if needs_opt_coerce {
                        // Аргумент T для &mut Option<T>: сохраняем адрес места (индекс вычисляется
                        // один раз) и возвращаем изменённый контейнер после вызова.
                        let address = self.fresh();
                        let opt = self.fresh();
                        pre.push(stmt_line(format!("let {address} = {place};")));
                        pre.push(stmt_line(format!(
                            "let mut {opt} = Some(std::mem::take({address}));"
                        )));
                        optional_places.push((address, opt.clone()));
                        format!("&mut {opt}")
                    } else {
                        place
                    }
                }
                _ if needs_opt_coerce => self.stored(param_ty, &code),
                _ => code.value(),
            };
            call_args.push(value);
        }
        if let Some(ctx) = self.ctx_argument(key) {
            call_args.push(ctx);
        }
        let call = format!("{}({})", rust_fn_name(&key.0, &key.1), call_args.join(", "));
        if taken.is_empty() && optional_places.is_empty() {
            return self.result(call, ty, pre);
        }
        // { let результат = вызов(…); поле = изъятое; результат }
        let returns_value = ty != Type::Unit;
        let mut block = String::from("{\n");
        let inner = INDENT.repeat(self.indent + 1);
        if returns_value {
            let _ = writeln!(block, "{inner}let result = {call};");
        } else {
            let _ = writeln!(block, "{inner}{call};");
        }
        for (address, opt) in &optional_places {
            let _ = writeln!(
                block,
                "{inner}if let Some(__v) = {opt} {{ *{address} = __v; }}"
            );
        }
        for (field, copy) in &taken {
            let _ = writeln!(block, "{inner}{field} = {copy};");
        }
        if returns_value {
            let _ = writeln!(block, "{inner}result");
        }
        let _ = write!(block, "{}}}", INDENT.repeat(self.indent));
        self.result(block, ty, pre)
    }

    /// Общее поле, на которое ссылается `place`, изымается из структуры во временную переменную
    /// (если ещё не изъято); возвращает строку подготовки и `place` с заменённым полем.
    fn take_common(
        &mut self,
        place: &str,
        prefix: &str,
        taken: &mut Vec<(String, String)>,
    ) -> (Vec<Line>, String) {
        let Some(at) = place.find(prefix) else {
            return (Vec::new(), place.to_string());
        };
        let rest = &place[at + prefix.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let field = format!("{}{}", prefix, &rest[..end]);
        let mut lines = Vec::new();
        let copy = match taken.iter().find(|(f, _)| *f == field) {
            Some((_, copy)) => copy.clone(),
            None => {
                let copy = self.fresh();
                lines.push(stmt_line(format!(
                    "let mut {copy} = std::mem::take(&mut {field});"
                )));
                taken.push((field, copy.clone()));
                copy
            }
        };
        (lines, format!("{}{}{}", &place[..at], copy, &rest[end..]))
    }

    /// Вызов функции-значения: стрелочной функции или переменной, в которой она сохранена.
    fn call_value(&mut self, expr: &Expr, func: &Expr, args: &[Arg]) -> Code {
        let ty = self.ty(expr);
        let func_ty = self.ty(func);
        if func_ty == Type::Never {
            let mut raw = Vec::with_capacity(args.len() + 1);
            raw.push(self.expr(func));
            for arg in args {
                raw.push(self.expr(&arg.value));
            }
            let (pre, codes) = self.materialize(raw);
            return self.never_code_from(pre, &codes, ty);
        }
        let Type::Func(params, _) = func_ty else {
            unreachable!("тип функции-значения выведен")
        };
        let direct_lambda = matches!(func.kind, ExprKind::Lambda { .. })
            && !self.analysis.stored_lambdas.contains(&func.id);
        let arg_hints: Vec<Type> = if self.analysis.tuple_lambdas.contains(&func.id) {
            vec![Type::Tuple(params.clone())]
        } else {
            params.clone()
        };
        if direct_lambda {
            let needs_mut_ctx = self.expr_calls_ctx_mut(func);
            let mut raw = Vec::with_capacity(args.len());
            for (arg, param) in args.iter().zip(&arg_hints) {
                let c = self.expr_as(&arg.value, Some(param));
                let c = if !matches!(c.val, Val::Place(_))
                    || is_copy(&c.ty)
                    || (needs_mut_ctx && self.touches_common_place(&c))
                    || self.lambda_mutates_var(func, &arg.value)
                {
                    self.snapshot(c)
                } else {
                    c
                };
                raw.push(c);
            }
            let (pre, codes) = self.materialize(raw);
            if codes.iter().any(|c| c.ty == Type::Never) {
                return self.never_code_from(pre, &codes, ty);
            }
            let func_code = self.expr(func);
            let call_args: Vec<String> = codes
                .iter()
                .zip(&arg_hints)
                .map(|(code, param_ty)| {
                    if matches!(param_ty, Type::Opt(_))
                        && (code.ty == Type::Null || !is_optional(&code.ty))
                    {
                        format!("&({})", self.stored(param_ty, code))
                    } else {
                        code.refer()
                    }
                })
                .collect();
            let text = format!("({})({})", func_code.place(), call_args.join(", "));
            return self.result(text, ty, pre);
        }
        let mut raw = Vec::with_capacity(args.len() + 1);
        raw.push(self.expr(func));
        for (arg, param) in args.iter().zip(&arg_hints) {
            raw.push(self.expr_as(&arg.value, Some(param)));
        }
        let mut keep_place = vec![false; raw.len()];
        keep_place[0] = matches!(func.kind, ExprKind::Name(_));
        let (pre, mut codes) = self.materialize_except(raw, &keep_place);
        if codes.iter().any(|c| c.ty == Type::Never) {
            return self.never_code_from(pre, &codes, ty);
        }
        let func_code = codes.remove(0);
        // параметры стрелочной функции — всегда по ссылке
        let call_args: Vec<String> = codes
            .iter()
            .zip(&arg_hints)
            .map(|(code, param_ty)| {
                if matches!(param_ty, Type::Opt(_))
                    && (code.ty == Type::Null || !is_optional(&code.ty))
                {
                    format!("&({})", self.stored(param_ty, code))
                } else {
                    code.refer()
                }
            })
            .collect();
        let text = format!("({}).call({})", func_code.place(), call_args.join(", "));
        self.result(text, ty, pre)
    }

    // ---------------------------------------------------------------- диапазоны, !, ??, match

    fn range_expr(&mut self, expr: &Expr, start: &Expr, stop: &Expr, inclusive: bool) -> Code {
        let ty = self.ty(expr);
        let s = self.expr(start);
        let e = self.expr(stop);
        let (pre, [s, e]) = self.materialize_pair(s, e);
        if s.ty == Type::Never || e.ty == Type::Never {
            return self.never_code_from(pre, &[s, e], ty);
        }
        let deferred_effect = s.deferred_effect || e.deferred_effect;
        let line = expr.line;
        Code {
            pre,
            val: Val::Owned(format!(
                "aoclang::rt::range_vec_at({}, {}, {inclusive}, {line})",
                s.value(),
                e.value()
            )),
            ty,
            deferred_effect,
        }
    }

    fn unwrap_expr(&mut self, expr: &Expr, inner: &Expr) -> Code {
        let line = expr.line;
        let ty = self.ty(expr);
        let opt_hint = Type::Opt(Box::new(ty.clone()));
        let inner_code = self.expr_as(inner, Some(&opt_hint));
        let pre = inner_code.pre.clone();
        if inner_code.ty == Type::Never {
            return self.never_code_from(pre, &[inner_code], ty);
        }
        let opt_val = if inner_code.ty == Type::Null {
            self.stored(&opt_hint, &inner_code)
        } else {
            inner_code.value()
        };
        let text = format!("aoclang::rt::unwrap_opt({opt_val}, {line})");
        self.result(text, ty, pre)
    }

    fn coalesce_expr(&mut self, expr: &Expr, lhs: &Expr, rhs: &Expr, hint: Option<&Type>) -> Code {
        let ty = self.ty(expr);
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else {
            ty.clone()
        };
        let level = self.indent;
        let lhs_hint = match &effective_ty {
            Type::Opt(_) => Some(effective_ty.clone()),
            Type::Null => None,
            other => Some(Type::Opt(Box::new(other.clone()))),
        };
        let left = self.expr_as(lhs, lhs_hint.as_ref());
        if left.ty == Type::Never {
            let pre = left.pre.clone();
            return self.never_code_from(pre, &[left], effective_ty);
        }
        let left_is_null = left.ty == Type::Null;
        let right = self.expr_as(rhs, Some(&effective_ty));
        let deferred_effect = left.deferred_effect || right.has_effect();
        let none_arm = self.braced_as(&right, &effective_ty, level);
        let text = if left_is_null {
            format!(
                "match {} {{ Some(_) => unreachable!(), None => {none_arm} }}",
                left.refer()
            )
        } else {
            let v = self.fresh();
            let some_arm = if is_optional(&effective_ty) {
                format!("Some({v})")
            } else {
                v.clone()
            };
            format!(
                "match {} {{ Some({v}) => {some_arm}, None => {none_arm} }}",
                left.value()
            )
        };
        Code {
            pre: left.pre,
            val: Val::Owned(text),
            ty: effective_ty,
            deferred_effect,
        }
    }

    fn subject_type(&self, subject: &Expr) -> Type {
        let ty = self.ty(subject);
        match (&subject.kind, &ty) {
            (
                ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_),
                Type::Opt(inner),
            ) => (**inner).clone(),
            _ => ty,
        }
    }

    fn subject_value(code: &Code) -> String {
        if code.ty == Type::Null {
            match &code.val {
                Val::Place(s) => format!("({s}).clone()"),
                Val::Ref(s) => format!("(*({s})).clone()"),
                Val::Owned(s) => s.clone(),
            }
        } else {
            code.value()
        }
    }

    fn match_target(&mut self, subject: &Expr, has_guards: bool) -> (Vec<Line>, String) {
        let code = self.expr(subject);
        // Когда у ветвей нет условий, только выбранное тело может изменить имя.
        // К этому моменту все его образцы и локальные привязки уже вычислены.
        if !has_guards
            && matches!(subject.kind, ExprKind::Name(_))
            && !is_copy(&code.ty)
            && !matches!(code.val, Val::Owned(_))
        {
            let target = code.refer();
            return (code.pre, target);
        }
        let temp = self.fresh();
        let value = Self::subject_value(&code);
        let mut pre = code.pre;
        pre.push(stmt_line(format!("let {temp} = {value};")));
        (pre, format!("&{temp}"))
    }

    fn match_stmt(&mut self, stmt: &Stmt, subject: &Expr, arms: &[MatchStmtArm]) -> bool {
        let subj_ty = self.subject_type(subject);
        let (pre, target_ref) =
            self.match_target(subject, arms.iter().any(|arm| arm.guard.is_some()));
        for Line(level, text) in pre {
            self.line_at(self.indent + level, &text);
        }
        if subj_ty == Type::Never {
            return true;
        }
        let matched = self.fresh();
        self.line(&format!("let mut {matched} = false;"));
        let mut all_exit = true;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let arm_vars = self
                .analysis
                .match_stmt_vars
                .get(&(stmt.id, arm_idx))
                .cloned()
                .unwrap_or_default();
            let mut arm_diverges = false;
            let matched_ref = &matched;
            self.line(&format!("if !{matched} {{"));
            self.indent += 1;
            self.emit_match_pat(
                &arm.pat,
                &target_ref,
                &subj_ty,
                &arm_vars,
                Box::new(|this| {
                    if let Some(guard) = &arm.guard {
                        let cond = this.truth(guard);
                        this.emit(&cond);
                        this.line(&format!("if {} {{", cond.place()));
                        this.indent += 1;
                        this.line(&format!("{matched_ref} = true;"));
                        arm_diverges = this.stmts(&arm.body);
                        this.indent -= 1;
                        this.line("}");
                    } else {
                        this.line(&format!("{matched_ref} = true;"));
                        arm_diverges = this.stmts(&arm.body);
                    }
                }),
            );
            self.indent -= 1;
            self.line("}");
            all_exit &= arm_diverges;
        }
        self.line(&format!(
            "if !{matched} {{ aoclang::rt::match_failed({}); }}",
            stmt.line
        ));
        all_exit
    }

    fn match_expr(
        &mut self,
        expr: &Expr,
        subject: &Expr,
        arms: &[MatchExprArm],
        hint: Option<&Type>,
    ) -> Code {
        let ty = self.ty(expr);
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else {
            ty.clone()
        };
        let subj_ty = self.subject_type(subject);
        let (mut pre, target_ref) =
            self.match_target(subject, arms.iter().any(|arm| arm.guard.is_some()));
        if subj_ty == Type::Never {
            return self.never_code(pre, effective_ty);
        }
        self.temp += 1;
        let label = format!("'__m{}", self.temp);
        let arm_hint = Some(&effective_ty);

        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 1;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let arm_vars = self
                .analysis
                .match_expr_vars
                .get(&(expr.id, arm_idx))
                .cloned()
                .unwrap_or_default();
            let label_ref = &label;
            let ty_ref = &effective_ty;
            self.emit_match_pat(
                &arm.pat,
                &target_ref,
                &subj_ty,
                &arm_vars,
                Box::new(move |this| {
                    let emit_body = |this: &mut Self| {
                        let body_code = this.expr_as(&arm.body, arm_hint);
                        this.emit(&body_code);
                        if *ty_ref == Type::Unit {
                            if body_code.ty != Type::Unit {
                                this.line(&format!("let _ = {};", body_code.value()));
                            }
                            this.line(&format!("break {label_ref};"));
                        } else {
                            let val = this.stored(ty_ref, &body_code);
                            this.line(&format!("break {label_ref} ({val});"));
                        }
                    };
                    if let Some(guard) = &arm.guard {
                        let cond = this.truth(guard);
                        this.emit(&cond);
                        this.line(&format!("if {} {{", cond.place()));
                        this.indent += 1;
                        emit_body(this);
                        this.indent -= 1;
                        this.line("}");
                    } else {
                        emit_body(this);
                    }
                }),
            );
        }
        self.line(&format!("aoclang::rt::match_failed({});", expr.line));
        self.indent = saved_indent;
        let body_buf = std::mem::replace(&mut self.out, saved_out);
        let body_lines = lines_from_buffer(&body_buf);

        if effective_ty == Type::Unit {
            pre.push(stmt_line(format!("{label}: {{")));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            Code::unit(pre)
        } else {
            let res = self.fresh();
            pre.push(stmt_line(format!("let mut {res} = {label}: {{")));
            pre.extend(body_lines);
            pre.push(stmt_line("};"));
            Code {
                pre,
                val: Val::Owned(res),
                ty: effective_ty,
                deferred_effect: false,
            }
        }
    }

    fn do_block(
        &mut self,
        expr: &Expr,
        stmts: &[Stmt],
        result: Option<&Expr>,
        hint: Option<&Type>,
    ) -> Code {
        let ty = self.ty(expr);
        let effective_ty = if ty == Type::Null {
            hint.cloned().unwrap_or(Type::Null)
        } else {
            ty.clone()
        };
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 1;
        let diverged = self.stmts(stmts);
        let mut tail_never = false;
        if !diverged && let Some(res_expr) = result {
            let res_code = self.expr_as(res_expr, Some(&effective_ty));
            self.emit(&res_code);
            if effective_ty == Type::Unit {
                if res_code.ty != Type::Unit && res_code.ty != Type::Never {
                    self.line(&format!("let _ = {};", res_code.value()));
                }
            } else if res_code.ty == Type::Never {
                tail_never = true;
            } else {
                let val = self.stored(&effective_ty, &res_code);
                self.line(&val);
            }
        }
        self.indent = saved_indent;
        let body_buf = std::mem::replace(&mut self.out, saved_out);
        let body_lines = lines_from_buffer(&body_buf);

        let mut pre = Vec::new();
        if diverged || tail_never || effective_ty == Type::Never {
            pre.push(stmt_line("{"));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            self.never_code(pre, effective_ty)
        } else if effective_ty == Type::Unit || result.is_none() {
            pre.push(stmt_line("{"));
            pre.extend(body_lines);
            pre.push(stmt_line("}"));
            Code::unit(pre)
        } else {
            let res = self.fresh();
            pre.push(stmt_line(format!("let mut {res} = {{")));
            pre.extend(body_lines);
            pre.push(stmt_line("};"));
            Code {
                pre,
                val: Val::Owned(res),
                ty: effective_ty,
                deferred_effect: false,
            }
        }
    }

    /// Логический предикат для образца без связываний имён (литералы, диапазоны, `|`, кортежи/списки/шаблоны без имён).
    fn match_pat_pred(&mut self, pat: &MatchPat, target_expr: &str, target_ty: &Type) -> String {
        match target_ty {
            Type::Opt(inner) => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => format!("({target_expr}).is_none()"),
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                _ => {
                    let v = self.fresh();
                    let sub = self.match_pat_pred(pat, &v, inner);
                    format!(
                        "(if let Some({v}) = ({target_expr}).as_ref() {{ {sub} }} else {{ false }})"
                    )
                }
            },
            Type::Null => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => format!("({target_expr}).is_none()"),
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                _ => "false".to_string(),
            },
            _ => match pat {
                MatchPat::Wild => "true".to_string(),
                MatchPat::Null => "false".to_string(),
                MatchPat::Int(k) => {
                    if *target_ty == Type::Float {
                        format!("(*({target_expr}) == {}f64)", *k as f64)
                    } else {
                        format!("(*({target_expr}) == {k}i64)")
                    }
                }
                MatchPat::Float(f) => format!("(*({target_expr}) == {})", float_literal(*f)),
                MatchPat::Bool(b) => format!("(*({target_expr}) == {b})"),
                MatchPat::Str(s) => {
                    if *target_ty == Type::Char {
                        let ch = s.chars().next().expect("в символе один знак");
                        format!("(*({target_expr}) == {ch:?})")
                    } else {
                        format!("(({target_expr}).as_str() == {s:?})")
                    }
                }
                MatchPat::Range { lo, hi, inclusive } => {
                    format!(
                        "aoclang::rt::in_range(*({target_expr}), {lo}i64, {hi}i64, {inclusive})"
                    )
                }
                MatchPat::Tuple(ps) => {
                    let Type::Tuple(elem_tys) = target_ty else {
                        unreachable!("образец кортежа для кортежа")
                    };
                    if ps.is_empty() {
                        "true".to_string()
                    } else {
                        let parts: Vec<String> = ps
                            .iter()
                            .zip(elem_tys)
                            .enumerate()
                            .map(|(j, (p, ety))| {
                                self.match_pat_pred(p, &format!("&({target_expr}).{j}"), ety)
                            })
                            .collect();
                        format!("({})", parts.join(" && "))
                    }
                }
                MatchPat::List { prefix, rest } => {
                    let Type::List(elem_ty) = target_ty else {
                        unreachable!("образец списка для списка")
                    };
                    let mut checks = Vec::with_capacity(prefix.len() + 1);
                    if rest.is_none() {
                        checks.push(format!("({target_expr}).len() == {}", prefix.len()));
                    } else if !prefix.is_empty() {
                        checks.push(format!("({target_expr}).len() >= {}", prefix.len()));
                    }
                    for (j, p) in prefix.iter().enumerate() {
                        checks.push(self.match_pat_pred(
                            p,
                            &format!("&({target_expr})[{j}]"),
                            elem_ty,
                        ));
                    }
                    if checks.is_empty() {
                        "true".to_string()
                    } else {
                        format!("({})", checks.join(" && "))
                    }
                }
                MatchPat::Or(alts) => {
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|alt| self.match_pat_pred(alt, target_expr, target_ty))
                        .collect();
                    format!("({})", parts.join(" || "))
                }
                MatchPat::Parse { parts, inner, .. } => {
                    let matched = data::template_call(parts, target_expr, false);
                    match inner {
                        None => format!("{matched}.is_some()"),
                        Some(inner_pat) => {
                            let cap_ty = data::template_capture_type(parts)
                                .expect("шаблон с внутренним образцом имеет захваты");
                            let pv = self.fresh();
                            let sub = self.match_pat_pred(inner_pat, &format!("&{pv}"), &cap_ty);
                            format!("(if let Some({pv}) = {matched} {{ {sub} }} else {{ false }})")
                        }
                    }
                }
                MatchPat::Name(_) => unreachable!("имя в предикате образца без связываний"),
            },
        }
    }

    /// Рекурсивная генерация сопоставления образца `pat` с выражением `target_expr: &TargetTy`.
    fn emit_match_pat<'p>(
        &mut self,
        pat: &'p MatchPat,
        target_expr: &str,
        target_ty: &'p Type,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        match target_ty {
            Type::Opt(inner) => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Null => {
                    self.line(&format!("if ({target_expr}).is_none() {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                _ => {
                    let inner_var = self.fresh();
                    self.line(&format!(
                        "if let Some({inner_var}) = ({target_expr}).as_ref() {{"
                    ));
                    self.indent += 1;
                    self.emit_match_pat(pat, &inner_var, inner, arm_vars, on_match);
                    self.indent -= 1;
                    self.line("}");
                }
            },
            Type::Null => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Null => {
                    self.line(&format!("if ({target_expr}).is_none() {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                _ => {
                    self.line("if false {");
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
            },
            _ => match pat {
                MatchPat::Wild => on_match(self),
                MatchPat::Name(n) => {
                    let internal = &arm_vars[n];
                    let val = if is_copy(target_ty) {
                        format!("(*({target_expr}))")
                    } else {
                        format!("(*({target_expr})).clone()")
                    };
                    let val = self.wrap_optional(internal, target_ty, val);
                    self.line(&format!("{} = {val};", rust_ident(internal)));
                    on_match(self);
                }
                MatchPat::Null
                | MatchPat::Int(_)
                | MatchPat::Float(_)
                | MatchPat::Bool(_)
                | MatchPat::Str(_)
                | MatchPat::Range { .. }
                | MatchPat::Or(_) => {
                    let pred = self.match_pat_pred(pat, target_expr, target_ty);
                    self.line(&format!("if {pred} {{"));
                    self.indent += 1;
                    on_match(self);
                    self.indent -= 1;
                    self.line("}");
                }
                MatchPat::Tuple(ps) => {
                    let Type::Tuple(elem_tys) = target_ty else {
                        unreachable!("образец кортежа для кортежа")
                    };
                    self.emit_match_tuple_elems(ps, elem_tys, target_expr, 0, arm_vars, on_match);
                }
                MatchPat::List { prefix, rest } => {
                    let Type::List(elem_ty) = target_ty else {
                        unreachable!("образец списка для списка")
                    };
                    if rest.is_none() {
                        self.line(&format!("if ({target_expr}).len() == {} {{", prefix.len()));
                        self.indent += 1;
                        self.emit_match_list_elems(
                            prefix,
                            None,
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                        self.indent -= 1;
                        self.line("}");
                    } else if !prefix.is_empty() {
                        self.line(&format!("if ({target_expr}).len() >= {} {{", prefix.len()));
                        self.indent += 1;
                        self.emit_match_list_elems(
                            prefix,
                            rest.as_deref(),
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                        self.indent -= 1;
                        self.line("}");
                    } else {
                        self.emit_match_list_elems(
                            prefix,
                            rest.as_deref(),
                            elem_ty,
                            target_ty,
                            target_expr,
                            0,
                            arm_vars,
                            on_match,
                        );
                    }
                }
                MatchPat::Parse { parts, inner, .. } => {
                    let matched = data::template_call(parts, target_expr, false);
                    match inner {
                        None => {
                            self.line(&format!("if {matched}.is_some() {{"));
                            self.indent += 1;
                            on_match(self);
                            self.indent -= 1;
                            self.line("}");
                        }
                        Some(inner_pat) => {
                            let cap_ty = data::template_capture_type(parts)
                                .expect("шаблон с внутренним образцом имеет захваты");
                            let pv = self.fresh();
                            self.line(&format!("if let Some({pv}) = {matched} {{"));
                            self.indent += 1;
                            self.emit_match_pat(
                                inner_pat,
                                &format!("&{pv}"),
                                &cap_ty,
                                arm_vars,
                                on_match,
                            );
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
            },
        }
    }

    fn emit_match_tuple_elems<'p>(
        &mut self,
        pats: &'p [MatchPat],
        tys: &'p [Type],
        target_expr: &str,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx == pats.len() {
            on_match(self);
            return;
        }
        let elem_expr = format!("&({target_expr}).{idx}");
        let target_owned = target_expr.to_string();
        self.emit_match_pat(
            &pats[idx],
            &elem_expr,
            &tys[idx],
            arm_vars,
            Box::new(move |this| {
                this.emit_match_tuple_elems(pats, tys, &target_owned, idx + 1, arm_vars, on_match);
            }),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_match_list_elems<'p>(
        &mut self,
        prefix: &'p [MatchPat],
        rest: Option<&'p MatchPat>,
        elem_ty: &'p Type,
        list_ty: &'p Type,
        target_expr: &str,
        idx: usize,
        arm_vars: &'p HashMap<String, String>,
        on_match: Box<dyn FnOnce(&mut Self) + 'p>,
    ) {
        if idx == prefix.len() {
            match rest {
                None | Some(MatchPat::Wild) => on_match(self),
                Some(MatchPat::Name(n)) => {
                    let internal = &arm_vars[n];
                    let slice_val = format!("({target_expr})[{}..].to_vec()", prefix.len());
                    let val = self.wrap_optional(internal, list_ty, slice_val);
                    self.line(&format!("{} = {val};", rust_ident(internal)));
                    on_match(self);
                }
                Some(other_rest) => {
                    let rv = self.fresh();
                    self.line(&format!(
                        "let {rv} = ({target_expr})[{}..].to_vec();",
                        prefix.len()
                    ));
                    self.emit_match_pat(other_rest, &format!("&{rv}"), list_ty, arm_vars, on_match);
                }
            }
            return;
        }
        let elem_expr = format!("&({target_expr})[{idx}]");
        let target_owned = target_expr.to_string();
        self.emit_match_pat(
            &prefix[idx],
            &elem_expr,
            elem_ty,
            arm_vars,
            Box::new(move |this| {
                this.emit_match_list_elems(
                    prefix,
                    rest,
                    elem_ty,
                    list_ty,
                    &target_owned,
                    idx + 1,
                    arm_vars,
                    on_match,
                );
            }),
        );
    }
}

fn lines_from_buffer(buf: &str) -> Vec<Line> {
    buf.lines()
        .map(|l| {
            let mut rest = l;
            let mut level = 0;
            while let Some(stripped) = rest.strip_prefix(INDENT) {
                level += 1;
                rest = stripped;
            }
            Line(level, rest.to_string())
        })
        .collect()
}

/// Текст бинарной операции по типам операндов; `line` — для сообщений во время выполнения.
fn binary_text(
    op: BinOp,
    left: &Code,
    left_ty: &Type,
    right: &Code,
    right_ty: &Type,
    result: &Type,
    line: u32,
) -> String {
    if dataset::is_dataset(left_ty) || dataset::is_dataset(right_ty) {
        return dataset::dataset_text(op, left, left_ty, right, right_ty, result, line);
    }
    if matches!(left_ty, Type::AABox(_)) || matches!(right_ty, Type::AABox(_)) {
        return geom::aabox_binary_text(op, left, left_ty, right, right_ty, line);
    }
    if matches!(left_ty, Type::Tuple(_)) || matches!(right_ty, Type::Tuple(_)) {
        return match (op, left_ty, right_ty) {
            (BinOp::Add | BinOp::Sub, Type::Tuple(a), Type::Tuple(_)) => {
                let op_str = if op == BinOp::Add { "+" } else { "-" };
                let lv = left.value();
                let rv = right.value();
                match a.len() {
                    2 => format!(
                        "{{ let __a = {lv}; let __b = {rv}; (__a.0 {op_str} __b.0, __a.1 {op_str} __b.1) }}"
                    ),
                    3 => format!(
                        "{{ let __a = {lv}; let __b = {rv}; (__a.0 {op_str} __b.0, __a.1 {op_str} __b.1, __a.2 {op_str} __b.2) }}"
                    ),
                    _ => unreachable!("кортежная арифметика для пар и троек"),
                }
            }
            (BinOp::Mul, Type::Tuple(a), Type::Int | Type::Float) => {
                let pv = left.value();
                let kv = right.value();
                match a.len() {
                    2 => {
                        format!("{{ let __p = {pv}; let __k = {kv}; (__p.0 * __k, __p.1 * __k) }}")
                    }
                    3 => format!(
                        "{{ let __p = {pv}; let __k = {kv}; (__p.0 * __k, __p.1 * __k, __p.2 * __k) }}"
                    ),
                    _ => unreachable!("кортежная арифметика для пар и троек"),
                }
            }
            (BinOp::Mul, Type::Int | Type::Float, Type::Tuple(b)) => {
                let kv = left.value();
                let pv = right.value();
                match b.len() {
                    2 => {
                        format!("{{ let __k = {kv}; let __p = {pv}; (__p.0 * __k, __p.1 * __k) }}")
                    }
                    3 => format!(
                        "{{ let __k = {kv}; let __p = {pv}; (__p.0 * __k, __p.1 * __k, __p.2 * __k) }}"
                    ),
                    _ => unreachable!("кортежная арифметика для пар и троек"),
                }
            }
            (BinOp::Div, Type::Tuple(a), Type::Int | Type::Float) => {
                let pv = left.value();
                let kv = right.value();
                let helper = if matches!(a.first(), Some(Type::Float)) {
                    "fdiv"
                } else {
                    "idiv"
                };
                match a.len() {
                    2 => format!(
                        "{{ let __p = {pv}; let __k = {kv}; (aoclang::rt::{helper}(__p.0, __k, {line}), aoclang::rt::{helper}(__p.1, __k, {line})) }}"
                    ),
                    3 => format!(
                        "{{ let __p = {pv}; let __k = {kv}; (aoclang::rt::{helper}(__p.0, __k, {line}), aoclang::rt::{helper}(__p.1, __k, {line}), aoclang::rt::{helper}(__p.2, __k, {line})) }}"
                    ),
                    _ => unreachable!("кортежная арифметика для пар и троек"),
                }
            }
            _ => unreachable!("кортежная арифметика"),
        };
    }
    let text =
        matches!(left_ty, Type::Str | Type::Char) || matches!(right_ty, Type::Str | Type::Char);
    if text {
        return match op {
            BinOp::Add | BinOp::Concat => {
                // левая часть переходит во владение, правая заимствуется; символы становятся строками
                // (символ с символом не складывается — вывод типов сообщает об этом раньше)
                let a = if *left_ty == Type::Char {
                    format!("{}.to_string()", left.value())
                } else {
                    left.value()
                };
                let b = if *right_ty == Type::Char {
                    format!("&({}.to_string())", right.value())
                } else {
                    right.refer()
                };
                format!("aoclang::rt::str_add({a}, {b})")
            }
            BinOp::Mul => {
                // строка или символ повторяется целое число раз
                let (text, text_ty, count) = if matches!(left_ty, Type::Str | Type::Char) {
                    (left.value(), left_ty, right.value())
                } else {
                    (right.value(), right_ty, left.value())
                };
                let repeated = if *text_ty == Type::Char {
                    format!("({text}).to_string()")
                } else {
                    text
                };
                format!("aoclang::rt::repeat_str_at(&({repeated}), {count}, {line})")
            }
            _ => unreachable!("для строк вывод типов допускает только +, ++ и *"),
        };
    }
    let float = matches!(result, Type::Float);
    let operand = |code: &Code, ty: &Type| {
        let value = code.value();
        if float && matches!(ty, Type::Int) {
            format!("({value} as f64)")
        } else {
            value
        }
    };
    let (a, b) = (operand(left, left_ty), operand(right, right_ty));
    match op {
        BinOp::Add => format!("({a} + {b})"),
        BinOp::Sub => format!("({a} - {b})"),
        BinOp::Mul => format!("({a} * {b})"),
        BinOp::Div => {
            if float {
                format!("aoclang::rt::fdiv({a}, {b}, {line})")
            } else {
                format!("aoclang::rt::idiv({a}, {b}, {line})")
            }
        }
        BinOp::Mod => {
            if float {
                format!("aoclang::rt::fmod({a}, {b}, {line})")
            } else {
                format!("aoclang::rt::imod({a}, {b}, {line})")
            }
        }
        BinOp::Pow => {
            if float {
                format!("aoclang::rt::fpow({a}, {b})")
            } else {
                format!("aoclang::rt::ipow({a}, {b}, {line})")
            }
        }
        BinOp::Shl => format!("aoclang::rt::ishl({a}, {b}, {line})"),
        BinOp::Shr => format!("aoclang::rt::ishr({a}, {b}, {line})"),
        BinOp::Intersect => format!("({a} & {b})"),
        BinOp::Union => format!("({a} | {b})"),
        BinOp::SymDiff => format!("({a} ^ {b})"),
        _ => unreachable!("операции над наборами — в data"),
    }
}
