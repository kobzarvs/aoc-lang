//! Вывод типов для данных: списки, словари, множества, кортежи, строки, включения, стрелочные
//! функции, методы и встроенные функции над наборами.
//!
//! Правила, общие для всего модуля:
//! * коллекции не хранят `null` — элемент, который «может отсутствовать», ошибка с подсказкой;
//! * значение «может отсутствовать» нельзя читать (индекс, срез, метод, перебор), пока оно не проверено;
//! * метод, меняющий контейнер на месте, помечает переменную — от этого зависит способ передачи
//!   параметра функции;
//! * если тип получателя ещё не известен (первый проход), ошибка не сообщается — следующий проход
//!   знает типы из предыдущего.

use super::*;

/// Что перебирается в цикле.
enum Iterable {
    List(Type),
    Str,
    Dict(Type, Type),
    Set(Type),
    Range,
    Grid,
    Box2,
    Bits,
}

/// Методы по типам получателя — для подсказки при опечатке.
const METHODS: &[(&str, &[&str])] = &[
    (
        "строки",
        &[
            "lines",
            "nums",
            "blocks",
            "words",
            "split",
            "int",
            "float",
            "strip",
            "replace",
            "upper",
            "lower",
            "starts",
            "ends",
            "find",
            "join",
            "chars",
            "parse",
            "scan",
            "matches",
            "rotate",
            "roll",
            "rotate!",
            "roll!",
            "rotate_to",
            "roll_to",
            "rotate_to!",
            "roll_to!",
            "repeat_to",
            "period",
            "period_len",
        ],
    ),
    (
        "списка",
        &[
            "append",
            "extend",
            "pop",
            "insert",
            "remove",
            "index",
            "count",
            "sort",
            "sorted",
            "sorted!",
            "reverse",
            "rotate",
            "roll",
            "rotate!",
            "roll!",
            "rotate_to",
            "roll_to",
            "rotate_to!",
            "roll_to!",
            "repeat_to",
            "period",
            "period_len",
            "map",
            "filter",
            "reduce",
            "windows",
            "chunks",
            "take",
            "drop",
            "enumerate",
            "indices",
            "flat_map",
            "filter_map",
            "find",
            "fold",
            "scan",
            "partition",
            "rle",
            "any",
            "all",
            "count_if",
            "count_distinct_by",
            "to_set",
            "to_list",
            "join",
        ],
    ),
    (
        "словаря",
        &[
            "get",
            "keys",
            "values",
            "items",
            "pop",
            "update",
            "most_common",
            "least_common",
        ],
    ),
    (
        "множества",
        &[
            "add",
            "discard",
            "remove",
            "extend",
            "count",
            "sorted",
            "map",
            "filter",
            "reduce",
            "windows",
            "chunks",
            "take",
            "drop",
            "enumerate",
            "flat_map",
            "filter_map",
            "find",
            "fold",
            "scan",
            "partition",
            "rle",
            "any",
            "all",
            "count_if",
            "count_distinct_by",
            "to_set",
            "to_list",
            "join",
            "nums",
        ],
    ),
    (
        "сетки",
        &[
            "find",
            "find_all",
            "only",
            "get",
            "count",
            "neighbors",
            "rows",
            "cols",
            "show",
            "rotate",
            "flip",
            "transpose",
            "bfs",
            "bfs_multi",
            "dijkstra",
            "path",
            "regions",
        ],
    ),
    ("индекса точек", &["any", "count"]),
    (
        "Bits",
        &[
            "with_bit",
            "without_bit",
            "flip_bit",
            "get",
            "contains",
            "count",
            "any",
            "overlaps",
            "invert",
            "first",
            "last",
            "bits",
            "max_at",
            "min_at",
            "sum_at",
        ],
    ),
    (
        "прямоугольника",
        &[
            "resize",
            "shift",
            "contains",
            "overlaps",
            "intersects",
            "intersect",
            "corners",
        ],
    ),
    (
        "параллелепипеда",
        &[
            "resize",
            "shift",
            "contains",
            "overlaps",
            "intersects",
            "intersect",
            "corners",
        ],
    ),
    (
        "отрезка",
        &[
            "at",
            "contains",
            "project",
            "dist",
            "perp_at",
            "lattice_points",
            "intersects",
            "intersect",
        ],
    ),
    ("3D-отрезка", &["at", "contains", "project", "dist"]),
    (
        "луча",
        &[
            "at",
            "contains",
            "project",
            "dist",
            "perp_at",
            "intersects",
            "intersect",
        ],
    ),
    ("3D-луча", &["at", "contains", "project", "dist"]),
    (
        "прямой",
        &[
            "at",
            "contains",
            "project",
            "dist",
            "perp_at",
            "intersects",
            "intersect",
        ],
    ),
    ("3D-прямой", &["at", "contains", "project", "dist"]),
    (
        "окружности",
        &[
            "contains",
            "tangents_from",
            "tangent_lines",
            "intersects",
            "intersect",
        ],
    ),
    ("сферы", &["contains", "intersects"]),
    ("сцены VisScene", super::vis::VIS_SCENE_METHODS),
];

pub(super) fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
    let word = match n {
        1 => one,
        2..=4 => few,
        _ => many,
    };
    format!("{n} {word}")
}

fn list(item: Type) -> Type {
    Type::List(Box::new(item))
}

/// Позиция сетки: пара «столбец, строка».
fn point() -> Type {
    Type::Tuple(vec![Type::Int, Type::Int])
}

fn set_flag(set: &mut std::collections::HashSet<String>, name: &str, value: bool) {
    if value {
        set.insert(name.to_string());
    } else {
        set.remove(name);
    }
}

/// Название типа получателя для подсказки.
pub(super) fn owner_name(ty: &Type) -> &'static str {
    match ty {
        Type::Str => "строки",
        Type::StrSlice => "среза строки",
        Type::Bytes => "буфера Bytes",
        Type::Ptr { .. } => "указателя",
        Type::NonNull(_) => "указателя NonNull",
        Type::CStr => "строки CStr",
        Type::CString => "строки CString",
        Type::Opaque(_) => "непрозрачного типа",
        Type::ForeignRust { .. } => "внешнего типа Rust",
        Type::Future(_) => "Future",
        Type::Slice { .. } => "среза",
        Type::Array { .. } => "массива",
        Type::Char => "символа",
        Type::List(_) => "списка",
        Type::Dict(..) => "словаря",
        Type::Set(_) => "множества",
        Type::Result(..) => "Result",
        Type::Struct { .. } => "структуры",
        Type::Enum { .. } => "перечисления",
        Type::Grid => "сетки",
        Type::RectIndex => "индекса точек",
        Type::Bits => "Bits",
        Type::VisScene => "сцены VisScene",
        Type::AABox(2) => "прямоугольника",
        Type::AABox(_) => "параллелепипеда",
        Type::Segment(2) => "отрезка",
        Type::Segment(_) => "3D-отрезка",
        Type::Ray(2) => "луча",
        Type::Ray(_) => "3D-луча",
        Type::Line(2) => "прямой",
        Type::Line(_) => "3D-прямой",
        Type::Ball(2) => "окружности",
        Type::Ball(_) => "сферы",
        t if t.is_numeric() => "числа",
        Type::Bool => "логического значения",
        Type::Tuple(_) => "кортежа",
        _ => "значения",
    }
}

impl<'a> Infer<'a> {
    /// Название типа для сообщений: подвижные литералы показываются своим типом по умолчанию,
    /// чтобы сообщение не говорило «не удалось вывести» о числе `1`.
    pub(super) fn type_name(&self, ty: &Type) -> String {
        name(&self.table.resolve_default(ty))
    }

    /// Компактная читаемая запись типа для диагностик (`Int`, `(Int, Int)`, `List<(Int, Int)>`, имена struct/enum).
    pub(super) fn display_type(&self, ty: &Type) -> String {
        let resolved = self.table.resolve_default(ty);
        self.display_type_resolved(&resolved)
    }

    pub(super) fn display_type_resolved(&self, ty: &Type) -> String {
        match ty {
            Type::Int => "Int".to_string(),
            Type::I8 => "i8".to_string(),
            Type::I16 => "i16".to_string(),
            Type::I32 => "i32".to_string(),
            Type::I128 => "i128".to_string(),
            Type::Isize => "isize".to_string(),
            Type::U8 => "u8".to_string(),
            Type::U16 => "u16".to_string(),
            Type::U32 => "u32".to_string(),
            Type::U64 => "u64".to_string(),
            Type::U128 => "u128".to_string(),
            Type::Usize => "usize".to_string(),
            Type::Float => "Float".to_string(),
            Type::F32 => "f32".to_string(),
            Type::Bool => "Bool".to_string(),
            Type::Char => "Char".to_string(),
            Type::Str => "Str".to_string(),
            Type::StrSlice => "&str".to_string(),
            Type::Bytes => "Bytes".to_string(),
            Type::Slice { elem, mutable } => {
                if *mutable {
                    format!("&mut [{}]", self.display_type_resolved(elem))
                } else {
                    format!("&[{}]", self.display_type_resolved(elem))
                }
            }
            Type::Array { elem, len } => {
                format!("[{}; {len}]", self.display_type_resolved(elem))
            }
            Type::Grid => "Grid".to_string(),
            Type::RectIndex => "RectIndex".to_string(),
            Type::Bits => "Bits".to_string(),
            Type::VisScene => "VisScene".to_string(),
            Type::AABox(2) => "Rectangle".to_string(),
            Type::AABox(3) => "Box".to_string(),
            Type::AABox(d) => format!("Box{d}D"),
            Type::Segment(2) => "Segment".to_string(),
            Type::Segment(d) => format!("Segment{d}D"),
            Type::Ray(2) => "Ray".to_string(),
            Type::Ray(d) => format!("Ray{d}D"),
            Type::Line(2) => "Line".to_string(),
            Type::Line(d) => format!("Line{d}D"),
            Type::Ball(2) => "Circle".to_string(),
            Type::Ball(3) => "Sphere".to_string(),
            Type::Ball(d) => format!("Ball{d}D"),
            Type::Unit => "Unit".to_string(),
            Type::Never => "Never".to_string(),
            Type::Null => "null".to_string(),
            Type::Error => "_".to_string(),
            Type::Var(_) => "_".to_string(),
            Type::List(x) => format!("List<{}>", self.display_type_resolved(x)),
            Type::Set(x) => format!("Set<{}>", self.display_type_resolved(x)),
            Type::Dict(k, v) => format!(
                "Dict<{}, {}>",
                self.display_type_resolved(k),
                self.display_type_resolved(v)
            ),
            Type::Tuple(xs) => format!(
                "({})",
                xs.iter()
                    .map(|x| self.display_type_resolved(x))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Type::Struct { id, args } | Type::Enum { id, args } => {
                let base = self
                    .type_names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| format!("Type#{id}"));
                if args.is_empty() {
                    base
                } else {
                    format!(
                        "{base}<{}>",
                        args.iter()
                            .map(|a| self.display_type_resolved(a))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Type::Result(ok, err) => format!(
                "Result<{}, {}>",
                self.display_type_resolved(ok),
                self.display_type_resolved(err)
            ),
            Type::Ptr { mutable, inner } => {
                if *mutable {
                    format!("*mut {}", self.display_type_resolved(inner))
                } else {
                    format!("*const {}", self.display_type_resolved(inner))
                }
            }
            Type::NonNull(inner) => format!("NonNull<{}>", self.display_type_resolved(inner)),
            Type::CStr => "CStr".to_string(),
            Type::CString => "CString".to_string(),
            Type::Opaque(id) => self
                .type_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("Opaque#{id}")),
            Type::ForeignRust { path, args, .. } => {
                if args.is_empty() {
                    path.clone()
                } else {
                    format!(
                        "{path}<{}>",
                        args.iter()
                            .map(|a| self.display_type_resolved(a))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Type::Future(inner) => format!("Future<{}>", self.display_type_resolved(inner)),
            Type::Generic(g) => g.clone(),
            Type::Func { params, ret, .. } => format!(
                "fn({}) -> {}",
                params
                    .iter()
                    .map(|p| self.display_type_resolved(p))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.display_type_resolved(ret)
            ),
            Type::Opt(inner) => format!("Opt<{}>", self.display_type_resolved(inner)),
        }
    }

    /// Нужен ли компактный формат вместо словесного `types::name` (вложенные контейнеры/кортежи или struct/enum).
    pub(super) fn prefers_display_type(&self, ty: &Type) -> bool {
        fn is_compound(t: &Type) -> bool {
            matches!(
                t,
                Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(_, _)
                    | Type::Tuple(_)
                    | Type::Struct { .. }
                    | Type::Enum { .. }
                    | Type::Result(_, _)
                    | Type::Opt(_)
                    | Type::Func { .. }
            )
        }
        match self.table.resolve_default(ty) {
            Type::Struct { .. } | Type::Enum { .. } => true,
            Type::List(x) | Type::Set(x) | Type::Opt(x) => is_compound(&x),
            Type::Dict(k, v) | Type::Result(k, v) => is_compound(&k) || is_compound(&v),
            Type::Tuple(xs) => xs.iter().any(is_compound),
            _ => false,
        }
    }

    /// Проверяет без мутации таблицы типов, совместимы ли два типа по структуре.
    pub(super) fn types_compatible_readonly(&self, a: &Type, b: &Type) -> bool {
        let ra = self.table.resolve_default(a);
        let rb = self.table.resolve_default(b);
        match (&ra, &rb) {
            (Type::Var(_), _) | (_, Type::Var(_)) | (Type::Error, _) | (_, Type::Error) => true,
            (Type::List(x), Type::List(y))
            | (Type::Set(x), Type::Set(y))
            | (Type::Opt(x), Type::Opt(y))
            | (Type::Future(x), Type::Future(y))
            | (Type::NonNull(x), Type::NonNull(y)) => self.types_compatible_readonly(x, y),
            (Type::Dict(k1, v1), Type::Dict(k2, v2))
            | (Type::Result(k1, v1), Type::Result(k2, v2)) => {
                self.types_compatible_readonly(k1, k2) && self.types_compatible_readonly(v1, v2)
            }
            (Type::Tuple(xs), Type::Tuple(ys)) if xs.len() == ys.len() => xs
                .iter()
                .zip(ys.iter())
                .all(|(x, y)| self.types_compatible_readonly(x, y)),
            (Type::Struct { id: i1, args: a1 }, Type::Struct { id: i2, args: a2 })
            | (Type::Enum { id: i1, args: a1 }, Type::Enum { id: i2, args: a2 })
                if i1 == i2 && a1.len() == a2.len() =>
            {
                a1.iter()
                    .zip(a2.iter())
                    .all(|(x, y)| self.types_compatible_readonly(x, y))
            }
            (Type::Array { elem: e1, len: l1 }, Type::Array { elem: e2, len: l2 }) if l1 == l2 => {
                self.types_compatible_readonly(e1, e2)
            }
            _ => ra == rb,
        }
    }

    /// Если `actual` — `List<T>` или `Set<T>`, а `expected` совместим с `T`, возвращает вид коллекции.
    pub(super) fn collection_of_expected(
        &self,
        expected: &Type,
        actual: &Type,
    ) -> Option<&'static str> {
        let exp = self.table.resolve_default(expected);
        if matches!(exp, Type::Var(_) | Type::Error | Type::Never) {
            return None;
        }
        match self.table.resolve_default(actual) {
            Type::List(elem) if self.types_compatible_readonly(&exp, &elem) => Some("список"),
            Type::Set(elem) if self.types_compatible_readonly(&exp, &elem) => Some("множество"),
            _ => None,
        }
    }

    /// Решённый тип с переменными текущего прохода. Если тип известен только из прошлого прохода,
    /// его структура связывается с типом из свежих переменных: переменные прошлого прохода нельзя
    /// унифицировать с текущими (у них другая нумерация).
    pub(super) fn resolved_fresh(&mut self, line: u32, ty: &Type, expr: Option<&Expr>) -> Type {
        let current = self.table.resolve(ty);
        if !matches!(current, Type::Var(_)) {
            return current;
        }
        let known = self.resolved(ty, expr);
        if matches!(known, Type::Var(_)) && self.table.is_flex_literal(ty) {
            // подвижный литерал, о котором ничего не известно: для решений берётся тип по умолчанию
            // (1 — целое, "a" — строка), но сама переменная остаётся свободной — литерал подстроится
            return self.table.resolve_default(ty);
        }
        // непроверенное значение «может отсутствовать»: callers всё равно сообщат об ошибке,
        // а связывать параметр с «может отсутствовать» нельзя — вызов с проверенным значением
        // сделает его необязательным навсегда
        if matches!(known, Type::Opt(_)) {
            return known;
        }
        if matches!(known, Type::Var(_) | Type::Error | Type::Null) {
            return current;
        }
        let shape = self.freshen_shape(&known);
        self.unify(line, ty, &shape.clone());
        shape
    }

    /// Переносит известную структуру типа из прошлого прохода в текущую таблицу,
    /// заменяя любые нерешённые переменные/заглушки прошлого прохода на свежие переменные текущего.
    pub(super) fn freshen_shape(&mut self, ty: &Type) -> Type {
        match ty {
            Type::List(item) => Type::List(Box::new(self.freshen_shape(item))),
            Type::Dict(key, value) => Type::Dict(
                Box::new(self.freshen_shape(key)),
                Box::new(self.freshen_shape(value)),
            ),
            Type::Tuple(items) => {
                Type::Tuple(items.iter().map(|item| self.freshen_shape(item)).collect())
            }
            Type::Slice { elem, mutable } => Type::Slice {
                elem: Box::new(self.freshen_shape(elem)),
                mutable: *mutable,
            },
            Type::Array { elem, len } => Type::Array {
                elem: Box::new(self.freshen_shape(elem)),
                len: *len,
            },
            Type::Struct { id, args } => Type::Struct {
                id: *id,
                args: args.iter().map(|a| self.freshen_shape(a)).collect(),
            },
            Type::Enum { id, args } => Type::Enum {
                id: *id,
                args: args.iter().map(|a| self.freshen_shape(a)).collect(),
            },
            Type::Result(ok, err) => Type::Result(
                Box::new(self.freshen_shape(ok)),
                Box::new(self.freshen_shape(err)),
            ),
            Type::Func { tier, params, ret } => Type::Func {
                tier: *tier,
                params: params.iter().map(|p| self.freshen_shape(p)).collect(),
                ret: Box::new(self.freshen_shape(ret)),
            },
            Type::Opt(inner) => Type::Opt(Box::new(self.freshen_shape(inner))),
            Type::Set(item) => Type::Set(Box::new(self.freshen_shape(item))),
            Type::Ptr { mutable, inner } => Type::Ptr {
                mutable: *mutable,
                inner: Box::new(self.freshen_shape(inner)),
            },
            Type::NonNull(inner) => Type::NonNull(Box::new(self.freshen_shape(inner))),
            Type::Future(inner) => Type::Future(Box::new(self.freshen_shape(inner))),
            Type::ForeignRust {
                path,
                args,
                copy,
                send_sync,
            } => Type::ForeignRust {
                path: path.clone(),
                args: args.iter().map(|a| self.freshen_shape(a)).collect(),
                copy: *copy,
                send_sync: *send_sync,
            },
            Type::Str
            | Type::StrSlice
            | Type::Bytes
            | Type::CStr
            | Type::CString
            | Type::Opaque(_)
            | Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::I128
            | Type::Isize
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::U128
            | Type::Usize
            | Type::Float
            | Type::F32
            | Type::Bool
            | Type::Char
            | Type::Grid
            | Type::RectIndex
            | Type::Bits
            | Type::VisScene
            | Type::AABox(_)
            | Type::Segment(_)
            | Type::Ray(_)
            | Type::Line(_)
            | Type::Ball(_)
            | Type::Unit
            | Type::Generic(_)
            | Type::Never => ty.clone(),
            Type::Var(_) | Type::Error | Type::Null => self.table.fresh(),
        }
    }

    /// Непроверенное значение «может отсутствовать»: ошибка записана, возвращается `true`.
    pub(super) fn unchecked(&mut self, expr: &Expr, ty: &Type) -> bool {
        if self.is_optional(ty, Some(expr)) {
            self.error_expr(expr, friendly(" или null"));
            return true;
        }
        false
    }

    /// Ошибка без сообщения: тип ещё неизвестен в первом проходе — следующий проход разберётся.
    pub(super) fn silent(&self) -> Type {
        Type::Error
    }

    /// Элемент коллекции не может оказаться `null` или отсутствием значения (`Unit`).
    fn check_collection_item(&mut self, line: u32, expr: &Expr, ty: &Type) -> bool {
        if self.is_optional(ty, Some(expr)) {
            let col = (line == expr.line && expr.col > 0).then_some(expr.col);
            self.error_at(
                line,
                col,
                "в коллекции не может храниться null: проверьте значение на null до использования",
            );
            return false;
        }
        if self.resolved(ty, Some(expr)) == Type::Unit {
            let col = (line == expr.line && expr.col > 0).then_some(expr.col);
            self.error_at(
                line,
                col,
                "вызов не возвращает значения: его нельзя поместить в коллекцию",
            );
            return false;
        }
        true
    }

    pub(super) fn check_named(&mut self, name: &str, args: &[Arg], named: &[&str]) -> bool {
        if let Some(arg) = args.iter().find(|arg| {
            arg.name
                .as_ref()
                .is_some_and(|n| !named.contains(&n.as_str()))
        }) {
            let given = arg.name.as_deref().unwrap_or_default().to_string();
            self.error_expr(
                &arg.value,
                format!("у «{name}» нет именованного аргумента «{given}»"),
            );
            return false;
        }
        true
    }

    /// Число позиционных аргументов в допустимых пределах; именованные допускаются только из `named`.
    pub(super) fn arity(
        &mut self,
        line: u32,
        name: &str,
        args: &[Arg],
        range: std::ops::RangeInclusive<usize>,
        named: &[&str],
    ) -> bool {
        if !self.check_named(name, args, named) {
            return false;
        }
        let positional = args.iter().filter(|arg| arg.name.is_none()).count();
        if !range.contains(&positional) {
            let allowed = range.clone().collect::<Vec<_>>();
            let expected = match (allowed.first(), allowed.last()) {
                (Some(a), Some(b)) if a == b => plural(*a, "аргумент", "аргумента", "аргументов"),
                (Some(a), Some(b)) => format!("от {a} до {b} аргументов"),
                _ => String::new(),
            };
            self.error(
                line,
                format!("«{name}» принимает {expected}, а передано {positional}"),
            );
            return false;
        }
        true
    }

    /// Первый позиционный аргумент (после проверки числа аргументов).
    pub(super) fn arg(
        &mut self,
        scope: &Scope,
        args: &[Arg],
        index: usize,
        state: &FlowState,
    ) -> (Expr, Type) {
        let arg = args
            .iter()
            .filter(|arg| arg.name.is_none())
            .nth(index)
            .expect("число аргументов проверено");
        let ty = self.expr(scope, &arg.value, state);
        (arg.value.clone(), ty)
    }

    /// Позиционный аргумент без вычисления (для `func_arg`).
    pub(super) fn pos_arg<'b>(&self, args: &'b [Arg], index: usize) -> &'b Expr {
        &args
            .iter()
            .filter(|arg| arg.name.is_none())
            .nth(index)
            .expect("число аргументов проверено")
            .value
    }

    /// Аргумент должен быть целым числом.
    pub(super) fn expect_int(&mut self, line: u32, expr: &Expr, ty: &Type) {
        if self.unchecked(expr, ty) {
            return;
        }
        self.unify_at_expr(line, expr, &Type::Int, ty);
    }

    /// Аргумент должен быть символом (литерал из одного символа подходит).
    fn expect_char(&mut self, line: u32, expr: &Expr, ty: &Type) {
        if self.unchecked(expr, ty) {
            return;
        }
        self.unify_at_expr(line, expr, &Type::Char, ty);
    }

    fn char_option(&mut self, scope: &Scope, args: &[Arg], name: &str, state: &FlowState) {
        if let Some(arg) = args.iter().find(|arg| arg.name.as_deref() == Some(name)) {
            let ty = self.expr(scope, &arg.value, state);
            self.expect_char(arg.value.line, &arg.value, &ty);
        }
    }

    fn item_option(
        &mut self,
        scope: &Scope,
        args: &[Arg],
        name: &str,
        item: &Type,
        state: &FlowState,
    ) {
        if let Some(arg) = args.iter().find(|arg| arg.name.as_deref() == Some(name)) {
            let ty = self.expr(scope, &arg.value, state);
            if !self.unchecked(&arg.value, &ty) {
                self.unify_at_expr(arg.value.line, &arg.value, item, &ty);
            }
        }
    }

    /// Аргумент должен быть парой целых — позицией сетки.
    fn expect_point(&mut self, line: u32, expr: &Expr, ty: &Type) {
        if self.unchecked(expr, ty) {
            return;
        }
        self.unify_at_expr(line, expr, &point(), ty);
    }

    /// Именованный аргумент `name` — строго логическое значение (`Bool`).
    pub(super) fn bool_option(
        &mut self,
        scope: &Scope,
        args: &[Arg],
        name: &str,
        state: &FlowState,
    ) {
        if let Some(arg) = args.iter().find(|arg| arg.name.as_deref() == Some(name)) {
            let ty = self.expr(scope, &arg.value, state);
            if !self.unchecked(&arg.value, &ty) {
                self.unify_at_expr(arg.value.line, &arg.value, &Type::Bool, &ty);
            }
        }
    }

    /// Именованный аргумент `dir` (`LEFT`/`FORWARD` или `RIGHT`/`BACK`).
    fn dir_option(&mut self, scope: &Scope, args: &[Arg], state: &FlowState) {
        if let Some(arg) = args.iter().find(|arg| arg.name.as_deref() == Some("dir")) {
            let ty = self.expr(scope, &arg.value, state);
            self.expect_int(arg.value.line, &arg.value, &ty);
        }
    }

    /// Именованный аргумент `passable` — функция «из символа в символ» → логическое значение.
    fn passable_option(&mut self, scope: &Scope, args: &[Arg], state: &FlowState) {
        if let Some(arg) = args
            .iter()
            .find(|arg| arg.name.as_deref() == Some("passable"))
        {
            self.func_arg(
                scope,
                &arg.value,
                vec![Type::Char, Type::Char],
                Type::Bool,
                state,
            );
        }
    }

    /// Аргумент должен быть строкой (допускается литерал из одного символа).
    pub(super) fn expect_str(&mut self, line: u32, expr: &Expr, ty: &Type) {
        if self.unchecked(expr, ty) {
            return;
        }
        self.unify_at_expr(line, expr, &Type::Str, ty);
    }

    /// Проверяет, что все захваченные сохранённой стрелочной функцией значения
    /// «может отсутствовать» проверены в точке вызова или передачи.
    pub(super) fn check_stored_lambda_use(
        &mut self,
        line: u32,
        scope: &Scope,
        fname: &str,
        state: &FlowState,
    ) {
        let Some((owner, internal, _)) = self.find_var(scope, fname) else {
            return;
        };
        let Some(lambdas) = self.lambda_of_var.get(&(owner, internal)).cloned() else {
            return;
        };
        for id in lambdas {
            for name in self.lambda_captures.get(&id).into_iter().flatten() {
                if !state.nonnull.contains(name) {
                    self.errors.push(CompileError::new(
                        line,
                        format!(
                            "стрелочная функция «{fname}» использует «{name}», которое здесь может оказаться null: проверьте «{name}» до вызова"
                        ),
                    ));
                }
            }
        }
    }

    /// Аргумент-функция: связывает тип значения-функции с параметрами и результатом.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn unify_function(
        &mut self,
        scope: &Scope,
        line: u32,
        arg: &Expr,
        ty: &Type,
        params: Vec<Type>,
        ret: Type,
        state: &FlowState,
    ) {
        if self.unchecked(arg, ty) {
            return;
        }
        if let ExprKind::Lambda {
            params: lparams, ..
        } = &arg.kind
        {
            self.stored_lambdas.remove(&arg.id);
            // Автораспаковка кортежа: слот ждёт 1 аргумент-кортеж `(T1, …, Tk)`, а лямбда имеет k >= 2 параметров.
            if params.len() == 1
                && lparams.len() >= 2
                && let Type::Func {
                    params: l_param_tys,
                    ret: l_ret,
                    ..
                } = self.table.resolve(ty)
                && l_param_tys.len() == lparams.len()
            {
                self.unify_at_expr(line, arg, &params[0], &Type::Tuple(l_param_tys));
                self.unify_at_expr(line, arg, &ret, &l_ret);
                self.tuple_lambdas.insert(arg.id);
                return;
            }
        }
        if let ExprKind::Name(fname) = &arg.kind {
            self.check_stored_lambda_use(arg.line, scope, fname, state);
        }
        let src = self.unwrap_fnptr_source(ty);
        self.unify_at_expr(
            line,
            arg,
            &src,
            &Type::Func {
                tier: crate::types::FuncTier::Local,
                params,
                ret: Box::new(ret),
            },
        );
    }

    /// Опции `sort`/`sorted`: `key=` — функция от элемента, `reverse=` — логическое значение.
    fn sort_options(
        &mut self,
        line: u32,
        scope: &Scope,
        args: &[Arg],
        item: &Type,
        state: &FlowState,
    ) {
        if let Some(arg) = args.iter().find(|arg| arg.name.as_deref() == Some("key")) {
            let key = self.table.fresh();
            self.func_arg(scope, &arg.value, vec![item.clone()], key.clone(), state);
            self.cmp_sites.push((arg.value.line, key));
        } else {
            self.cmp_sites.push((line, item.clone()));
        }
        if let Some(arg) = args
            .iter()
            .find(|arg| arg.name.as_deref() == Some("reverse"))
        {
            let ty = self.expr(scope, &arg.value, state);
            if !self.unchecked(&arg.value, &ty) {
                self.unify_at_expr(arg.value.line, &arg.value, &Type::Bool, &ty);
            }
        }
    }

    /// Переменная, стоящая в корне выражения (имя или цепочка индексов), меняется на месте.
    pub(super) fn mark_mutated(&mut self, scope: &Scope, expr: &Expr) {
        match &expr.kind {
            ExprKind::Name(name) => {
                // переменная может принадлежать объемлющей функции, если меняют её из стрелочной функции
                if let Some((owner, internal, _)) = self.find_var(scope, name) {
                    if owner == Scope::Common && self.building_const {
                        return;
                    }
                    let is_const = (owner == Scope::Common && self.constants.contains(&internal))
                        || matches!(owner, Scope::Module(m) if self.is_module_const(m, &internal));
                    if is_const {
                        self.error(
                            expr.line,
                            format!(
                                "константу «{name}» нельзя изменять — скопируйте её в переменную"
                            ),
                        );
                        return;
                    }
                    if super::is_lambda(&owner) && !internal.contains('#') {
                        self.error(
                            expr.line,
                            format!(
                                "параметр «{name}» стрелочной функции нельзя изменять на месте — используйте обычную функцию fn"
                            ),
                        );
                        return;
                    }
                    let is_common = owner == Scope::Common;
                    self.mutated.insert((owner, internal.clone()));
                    self.mutated_exprs.insert(expr.id, internal.clone());
                    if is_common {
                        self.mutated_where
                            .entry(scope.clone())
                            .or_default()
                            .insert(internal);
                    }
                }
            }
            ExprKind::Path(segs)
                if matches!(
                    self.resolved_refs.get(&expr.id),
                    Some(super::ResolvedRef::ModConst { .. })
                ) =>
            {
                let shown = segs.join("::");
                self.error(
                    expr.line,
                    format!("константу «{shown}» нельзя изменять — скопируйте её в переменную"),
                );
            }
            ExprKind::IndexDefault { .. } => {
                self.error(expr.line, crate::params::DEFAULT_READ_ONLY);
            }
            ExprKind::Index { recv, .. } => {
                if let Some(recv_ty) = self.expr_types.get(&recv.id).cloned() {
                    let resolved = self.resolved_fresh(expr.line, &recv_ty, Some(recv));
                    match resolved {
                        Type::Tuple(_) => {
                            self.error_expr(
                                expr,
                                "кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа",
                            );
                            return;
                        }
                        Type::Slice { mutable: false, .. } => {
                            self.error_expr(expr, "неизменяемый срез нельзя менять по индексу");
                            return;
                        }
                        _ => {}
                    }
                }
                self.mark_mutated(scope, recv);
            }
            ExprKind::Unwrap(recv) | ExprKind::Attr { recv, .. } => self.mark_mutated(scope, recv),
            _ => {}
        }
    }

    /// Индекс — проверенное целое число.
    fn integer_index(&mut self, index: &Expr, ty: &Type) -> bool {
        if !self.numeric(index, ty) {
            return false;
        }
        let resolved = self.table.resolve(ty);
        if resolved.is_float() {
            self.error(index.line, "индекс — целое число, а здесь дробное");
            return false;
        }
        if resolved.is_int() {
            return true;
        }
        self.unify_expr(index, &Type::Int, ty);
        !self.table.resolve(ty).is_float()
    }

    /// Тип элемента в `solve`/`extrapolate` должен быть `Int` или `Float`.
    fn solve_numeric_element(&mut self, line: u32, ty: &Type) -> bool {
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

    /// Тип элемента списка должен быть числом: без подстановки типа всего выражения из прошлого прохода.
    pub(super) fn numeric_element(&mut self, line: u32, ty: &Type) -> bool {
        match self.table.resolve_default(ty) {
            t if t.is_numeric() => true,
            Type::Var(_) | Type::Never | Type::Error => true,
            other => {
                let what = self.type_name(&other);
                self.error(line, format!("ожидалось число, а получено {what}"));
                false
            }
        }
    }

    pub(super) fn owner_section(scope: &Scope) -> SectionKind {
        match scope {
            Scope::Common => SectionKind::Common,
            Scope::Part(kind) => *kind,
            Scope::Fn { section, .. } => *section,
            Scope::Module(_) | Scope::ModFn { .. } | Scope::Test(_) => SectionKind::Common,
        }
    }

    pub(super) fn module_of(scope: &Scope) -> Option<usize> {
        match scope {
            Scope::Module(id) | Scope::ModFn { module_id: id, .. } => Some(*id),
            Scope::Test(_) => Some(super::ROOT_MODULE_ID),
            _ => None,
        }
    }

    /// Список в аргументе: тип элемента. `None` — ошибка или тип ещё неизвестен.
    pub(super) fn list_element(
        &mut self,
        line: u32,
        name: &str,
        expr: &Expr,
        ty: &Type,
    ) -> Option<Type> {
        if self.unchecked(expr, ty) {
            return None;
        }
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::List(item) => {
                self.need_element(line, &item, name);
                Some(*item)
            }
            Type::Var(_) => Some(self.table.fresh()),
            Type::Never => Some(Type::Never),
            Type::Error => None,
            other => {
                self.error(
                    line,
                    format!("«{name}» ожидает список, а это {}", self.type_name(&other)),
                );
                None
            }
        }
    }

    pub(super) fn seq_element(
        &mut self,
        line: u32,
        name: &str,
        expr: &Expr,
        ty: &Type,
    ) -> Option<Type> {
        if self.unchecked(expr, ty) {
            return None;
        }
        match self.resolved_fresh(line, ty, Some(expr)) {
            Type::List(item) | Type::Set(item) => {
                self.need_element(line, &item, name);
                Some(*item)
            }
            Type::Var(_) => Some(self.table.fresh()),
            Type::Never => Some(Type::Never),
            Type::Error => None,
            other => {
                self.error(
                    line,
                    format!(
                        "«{name}» ожидает список или множество, а это {}",
                        self.type_name(&other)
                    ),
                );
                None
            }
        }
    }

    // ---------------------------------------------------------------- литералы

    pub(super) fn list_literal(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        items: &[Expr],
        state: &FlowState,
    ) -> Type {
        let item = self.table.fresh();
        for element in items {
            let ty = self.expr(scope, element, state);
            if let ExprKind::Name(fname) = &element.kind {
                self.check_stored_lambda_use(element.line, scope, fname, state);
            }
            if self.check_collection_item(expr.line, element, &ty) {
                let elem_src = self.unwrap_fnptr_source(&ty);
                self.unify_expr(element, &item, &elem_src);
            }
        }
        list(item)
    }

    pub(super) fn set_literal(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        items: &[Expr],
        state: &FlowState,
    ) -> Type {
        let item = self.table.fresh();
        for element in items {
            let ty = self.expr(scope, element, state);
            if self.check_collection_item(expr.line, element, &ty) {
                let elem_src = self.unwrap_fnptr_source(&ty);
                self.unify_expr(element, &item, &elem_src);
            }
        }
        self.key_sites.push((expr.line, item.clone()));
        Type::Set(Box::new(item))
    }

    pub(super) fn dict_literal(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        pairs: &[(Expr, Expr)],
        state: &FlowState,
    ) -> Type {
        let key = self.table.fresh();
        let value = self.table.fresh();
        for (k, v) in pairs {
            let kt = self.expr(scope, k, state);
            let k_ok = self.check_collection_item(expr.line, k, &kt);
            let vt = self.expr(scope, v, state);
            if let ExprKind::Name(fname) = &v.kind {
                self.check_stored_lambda_use(v.line, scope, fname, state);
            }
            let v_ok = self.check_collection_item(expr.line, v, &vt);
            if k_ok {
                self.unify_expr(k, &key, &kt);
            }
            if v_ok {
                let val_src = self.unwrap_fnptr_source(&vt);
                self.unify_expr(v, &value, &val_src);
            }
        }
        self.key_sites.push((expr.line, key.clone()));
        Type::Dict(Box::new(key), Box::new(value))
    }

    pub(super) fn tuple_literal(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        items: &[Expr],
        state: &FlowState,
    ) -> Type {
        if items.len() > 12 {
            self.error(expr.line, "кортеж может содержать не более 12 элементов");
        }
        // внутри кортежа значение «может отсутствовать» допустимо: кортеж — запись, а не коллекция
        Type::Tuple(
            items
                .iter()
                .map(|item| {
                    let ty = self.expr(scope, item, state);
                    if let ExprKind::Name(fname) = &item.kind {
                        self.check_stored_lambda_use(item.line, scope, fname, state);
                    }
                    ty
                })
                .collect(),
        )
    }

    // ---------------------------------------------------------------- индекс, срез, in

    pub(super) fn index(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        index: &Expr,
        state: &FlowState,
    ) -> Type {
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return Type::Error;
        }
        let kind = self.resolved_fresh(expr.line, &recv_ty, Some(recv));
        let index_ty = self.expr(scope, index, state);
        if kind == Type::Never
            || self.resolved_fresh(index.line, &index_ty, Some(index)) == Type::Never
        {
            return Type::Never;
        }
        let index_ok = !self.unchecked(index, &index_ty);
        match &kind {
            Type::List(item) => {
                // маска: xs[xs > 2] — элементы, для которых маска истинна
                if matches!(self.resolved_fresh(index.line, &index_ty, Some(index)), Type::List(mask) if matches!(*mask, Type::Bool | Type::Var(_)))
                {
                    return list((**item).clone());
                }
                if index_ok && self.integer_index(index, &index_ty) {
                    (**item).clone()
                } else {
                    Type::Error
                }
            }
            Type::Str => {
                if index_ok && self.integer_index(index, &index_ty) {
                    Type::Char
                } else {
                    Type::Error
                }
            }
            Type::Dict(key, value) => {
                if index_ok {
                    self.unify_expr(index, key, &index_ty);
                }
                (**value).clone()
            }
            Type::Bytes => {
                if index_ok && self.integer_index(index, &index_ty) {
                    Type::U8
                } else {
                    Type::Error
                }
            }
            Type::Slice { elem, .. } | Type::Array { elem, .. } => {
                if index_ok && self.integer_index(index, &index_ty) {
                    (**elem).clone()
                } else {
                    Type::Error
                }
            }
            Type::Tuple(items) => match index.kind {
                ExprKind::Int { neg: false, mag } => {
                    match usize::try_from(mag).ok().and_then(|n| items.get(n)) {
                        Some(item) => item.clone(),
                        None => self.error(
                            expr.line,
                            format!(
                                "в кортеже из {} нет элемента с номером {mag}",
                                plural(items.len(), "элемента", "элементов", "элементов")
                            ),
                        ),
                    }
                }
                _ => self.error(
                    expr.line,
                    "элемент кортежа выбирается номером: t[0] (или X, Y, Z)",
                ),
            },
            Type::Grid => self.grid_index(index, &index_ty),
            Type::ForeignRust { path, .. } => {
                if path == "serde_json::Value" {
                    Type::ForeignRust {
                        path: "serde_json::Value".to_string(),
                        args: Vec::new(),
                        copy: false,
                        send_sync: true,
                    }
                } else {
                    self.table.fresh()
                }
            }
            Type::Var(_) => {
                self.deferred_collection.get_or_insert(expr.line);
                self.table.fresh()
            }
            Type::Set(_) => self.error(
                expr.line,
                "элементы множества не выбираются по индексу: переберите их в цикле for",
            ),
            Type::Error => Type::Error,
            other => self.error(
                expr.line,
                format!(
                    "у {other} нет элементов по индексу",
                    other = self.type_name(other)
                ),
            ),
        }
    }

    fn grid_index(&mut self, index: &Expr, ty: &Type) -> Type {
        match self.resolved_fresh(index.line, ty, Some(index)) {
            Type::Tuple(parts) if parts.len() == 2 => {
                for part in &parts {
                    self.unify(index.line, &Type::Int, part);
                }
                Type::Char
            }
            Type::Var(_) => Type::Char,
            Type::Error => Type::Error,
            Type::Never => Type::Never,
            _ => self.error(index.line, "у сетки индекс — пара координат: g[x, y]"),
        }
    }

    /// Чтение из словаря со значением по умолчанию: `m[k, default=expr]`.
    pub(super) fn index_default(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        index: &Expr,
        default: &Expr,
        state: &FlowState,
    ) -> Type {
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return Type::Error;
        }
        let kind = self.resolved_fresh(expr.line, &recv_ty, Some(recv));
        let index_ty = self.expr(scope, index, state);
        let index_ok = !self.unchecked(index, &index_ty);
        let default_ty = self.expr(scope, default, state);
        if kind == Type::Never
            || self.resolved_fresh(index.line, &index_ty, Some(index)) == Type::Never
        {
            return Type::Never;
        }
        let default_ok = self.check_collection_item(expr.line, default, &default_ty);
        match &kind {
            Type::Dict(key, value) => {
                if index_ok {
                    self.unify_expr(index, key, &index_ty);
                }
                if default_ok {
                    self.unify_expr(default, value, &default_ty);
                }
                (**value).clone()
            }
            Type::Var(_) => self.table.fresh(),
            Type::Error => Type::Error,
            other => self.error(
                expr.line,
                format!(
                    "индекс с default= определён только для словаря, а это {}",
                    self.type_name(other)
                ),
            ),
        }
    }

    /// Запись в контейнер: `xs[i] = v`, `m[k] = v`, `g[x, y] = c`.
    // аргументы повторяют части синтаксической конструкции, которую проверяет функция
    #[allow(clippy::too_many_arguments)]
    pub(super) fn assign_index(
        &mut self,
        scope: &Scope,
        target: &Expr,
        recv: &Expr,
        index: &Expr,
        value: &Type,
        value_expr: &Expr,
        state: &FlowState,
    ) {
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return;
        }
        let kind = self.resolved_fresh(target.line, &recv_ty, Some(recv));
        let index_ty = self.expr(scope, index, state);
        let index_ok = !self.unchecked(index, &index_ty);
        let item_allows_opt = matches!(
            &kind,
            Type::Array { elem, .. } | Type::Slice { elem, mutable: true }
                if matches!(self.table.resolve(elem), Type::Opt(_))
        );
        let item_ok = if item_allows_opt {
            if self.resolved(value, Some(value_expr)) == Type::Unit {
                let col = (target.line == value_expr.line && value_expr.col > 0)
                    .then_some(value_expr.col);
                self.error_at(
                    target.line,
                    col,
                    "вызов не возвращает значения: его нельзя поместить в коллекцию",
                );
                false
            } else {
                true
            }
        } else {
            self.check_collection_item(target.line, value_expr, value)
        };
        let val_src = self.unwrap_fnptr_source(value);
        match &kind {
            Type::List(item) | Type::Array { elem: item, .. } => {
                if index_ok && self.integer_index(index, &index_ty) && item_ok {
                    self.record_fn_tier_check(value_expr.line, item, value, value_expr);
                    self.unify_to_expected(value_expr.line, value_expr, item, &val_src);
                    self.mark_mutated(scope, recv);
                }
            }
            Type::Slice { elem, mutable } => {
                if !*mutable {
                    self.error(target.line, "неизменяемый срез нельзя менять по индексу");
                } else if index_ok && self.integer_index(index, &index_ty) && item_ok {
                    self.record_fn_tier_check(value_expr.line, elem, value, value_expr);
                    self.unify_to_expected(value_expr.line, value_expr, elem, &val_src);
                    self.mark_mutated(scope, recv);
                }
            }
            Type::Dict(key, item) => {
                if index_ok && item_ok {
                    self.unify_expr(index, key, &index_ty);
                    self.record_fn_tier_check(value_expr.line, item, value, value_expr);
                    self.unify_to_expected(value_expr.line, value_expr, item, &val_src);
                    self.mark_mutated(scope, recv);
                }
            }
            Type::Bytes => {
                if index_ok && self.integer_index(index, &index_ty) && item_ok {
                    self.unify_expr(value_expr, &Type::U8, &val_src);
                    self.mark_mutated(scope, recv);
                }
            }
            Type::Grid => {
                if index_ok {
                    self.grid_index(index, &index_ty);
                }
                if item_ok {
                    self.unify(target.line, &Type::Char, value);
                }
                if index_ok && item_ok {
                    self.mark_mutated(scope, recv);
                }
            }
            Type::Str => {
                self.error(
                    target.line,
                    "строка не меняется по индексу: соберите новую строку",
                );
            }
            Type::Var(_) => {
                self.mark_mutated(scope, recv);
            }
            Type::Error | Type::Never => {}
            other => {
                self.error(
                    target.line,
                    format!(
                        "слева от «[» ожидается список, словарь или сетка, а это {}",
                        self.type_name(other)
                    ),
                );
            }
        }
    }

    /// Запись в поле структуры, union, bitfield или внешнего типа Rust: `s.field = v`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn assign_attr(
        &mut self,
        scope: &Scope,
        target: &Expr,
        recv: &Expr,
        name: &str,
        value: &Type,
        value_expr: &Expr,
        state: &FlowState,
    ) {
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return;
        }
        let kind = self.resolved_fresh(target.line, &recv_ty, Some(recv));
        if matches!(kind, Type::Never | Type::Error) {
            return;
        }
        if let Type::Struct { id, .. } = &kind
            && let Some(s) = self.struct_defs.get(id)
            && self
                .host_properties
                .iter()
                .any(|p| p.module_id == s.module_id)
        {
            let Some(prop) = self
                .host_properties
                .iter()
                .find(|p| p.module_id == s.module_id && p.object == s.name && p.field == name)
            else {
                self.error(
                    target.line,
                    format!(
                        "Свойство «{}.{name}» доступно только для чтения или отсутствует",
                        s.name
                    ),
                );
                return;
            };
            if prop.scalar {
                if !matches!(
                    self.table.resolve(value),
                    Type::Int
                        | Type::Float
                        | Type::Bool
                        | Type::Str
                        | Type::Char
                        | Type::Var(_)
                        | Type::Error
                ) {
                    self.error(
                        target.line,
                        "Для ячейки ожидается строка, число или логическое значение",
                    );
                }
            } else if let Some((_, true, ty)) = s.fields.iter().find(|(n, _, _)| n == name) {
                let ty = ty.clone();
                self.unify_at_expr(target.line, value_expr, &ty, value);
            }
            return;
        }
        if !matches!(
            recv.kind,
            ExprKind::Name(_)
                | ExprKind::Attr { .. }
                | ExprKind::Index { .. }
                | ExprKind::IndexDefault { .. }
                | ExprKind::Unwrap(_)
        ) {
            self.error(
                target.line,
                "слева от «=» при записи в поле должна стоять изменяемая переменная или место",
            );
            return;
        }
        match kind {
            Type::Struct { id, args } => {
                let Some(sdef) = self.struct_defs.get(&id).cloned() else {
                    self.error(target.line, "неизвестная структура");
                    return;
                };
                let Some((_, fpub, fty)) = sdef.fields.iter().find(|(n, _, _)| n == name) else {
                    self.error(
                        target.line,
                        format!("у структуры «{}» нет поля «{name}»", sdef.name),
                    );
                    return;
                };
                let env_id = Self::env_id_for_scope(scope);
                if !*fpub && sdef.module_id != env_id {
                    self.error(
                        target.line,
                        format!("поле «{name}» структуры «{}» закрыто (не pub)", sdef.name),
                    );
                    return;
                }
                let gmap: HashMap<String, Type> = sdef
                    .generics
                    .iter()
                    .map(|g| g.name.clone())
                    .zip(args.iter().cloned())
                    .collect();
                let field_ty = Self::substitute_type(fty, &gmap);
                self.mark_mutated(scope, recv);
                self.record_fn_tier_check(target.line, &field_ty, value, value_expr);
                if !self.check_explicit_optional(
                    value_expr,
                    Some(value_expr),
                    &field_ty,
                    value,
                    false,
                ) {
                    self.unify_to_expected(target.line, value_expr, &field_ty, value);
                }
            }
            Type::ForeignRust { .. } => {
                self.mark_mutated(scope, recv);
                let field_ty = self.table.fresh();
                self.unify_at_expr(target.line, value_expr, &field_ty, value);
            }
            Type::Var(_) => {
                self.mark_mutated(scope, recv);
            }
            Type::Grid
            | Type::Bits
            | Type::AABox(_)
            | Type::Segment(_)
            | Type::Ray(_)
            | Type::Line(_)
            | Type::Ball(_) => {
                self.error(
                    target.line,
                    format!("поле «{name}» доступно только для чтения"),
                );
            }
            other => {
                self.error(
                    target.line,
                    format!("у {} нет изменяемых полей", self.type_name(&other)),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn slice_of(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        start: Option<&Expr>,
        stop: Option<&Expr>,
        step: Option<&Expr>,
        state: &FlowState,
    ) -> Type {
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return Type::Error;
        }
        let mut any_never = self.resolved_fresh(expr.line, &recv_ty, Some(recv)) == Type::Never;
        for bound in start.into_iter().chain(stop).chain(step) {
            let ty = self.expr(scope, bound, state);
            if self.resolved_fresh(bound.line, &ty, Some(bound)) == Type::Never {
                any_never = true;
                continue;
            }
            if self.unchecked(bound, &ty) || !self.integer_index(bound, &ty) {
                return Type::Error;
            }
        }
        if any_never {
            return Type::Never;
        }
        match self.resolved_fresh(expr.line, &recv_ty, Some(recv)) {
            Type::List(item) => list(*item),
            Type::Str => Type::Str,
            Type::Var(_) => self.silent(),
            Type::Error => Type::Error,
            other => self.error(
                expr.line,
                format!(
                    "срез берётся у списка или строки, а это {}",
                    self.type_name(&other)
                ),
            ),
        }
    }

    /// `item in xs` / `item not in xs`.
    fn contains(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        item: &Expr,
        container: &Expr,
        state: &FlowState,
    ) -> Type {
        let item_ty = self.expr(scope, item, state);
        let container_ty = self.expr(scope, container, state);
        if self.resolved(&item_ty, Some(item)) == Type::Never
            || self.resolved(&container_ty, Some(container)) == Type::Never
        {
            return Type::Never;
        }
        if self.unchecked(container, &container_ty) {
            return Type::Error;
        }
        match self.resolved_fresh(expr.line, &container_ty, Some(container)) {
            Type::List(element) => {
                self.eq_sites.push((expr.line, (*element).clone()));
                if !self.unchecked(item, &item_ty) {
                    self.unify(item.line, &element, &item_ty);
                }
            }
            Type::Set(element) => {
                if !self.unchecked(item, &item_ty) {
                    self.unify(item.line, &element, &item_ty);
                }
            }
            Type::Dict(key, _) => {
                if !self.unchecked(item, &item_ty) {
                    self.unify(item.line, &key, &item_ty);
                }
            }
            Type::Str => {
                let kind = self.resolved(&item_ty, Some(item));
                if !matches!(kind, Type::Str | Type::Char | Type::Var(_) | Type::Error) {
                    let what = self.type_name(&kind);
                    self.error(
                        item.line,
                        format!("в строке ищут строку или символ, а здесь {what}"),
                    );
                }
            }
            Type::Grid | Type::RectIndex => {
                if !self.unchecked(item, &item_ty) {
                    self.expect_point(item.line, item, &item_ty);
                }
            }
            Type::Bits => {
                if !self.unchecked(item, &item_ty) && self.numeric(item, &item_ty) {
                    self.unify(item.line, &Type::Int, &item_ty);
                }
            }
            Type::AABox(d) | Type::Segment(d) | Type::Ray(d) | Type::Line(d) | Type::Ball(d) => {
                self.expect_geom_point(item.line, item, &item_ty, d);
            }
            Type::Var(_) | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                self.error(expr.line, format!("операция in определена для списка, словаря, множества и строки, а это {what}"));
            }
        }
        Type::Bool
    }

    /// Цепочка сравнений и `in`.
    pub(super) fn compare(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        first: &Expr,
        rest: &[(CmpOp, Expr)],
        state: &FlowState,
    ) -> Type {
        if let [(op, rhs)] = rest
            && matches!(op, CmpOp::In | CmpOp::NotIn)
        {
            return self.contains(scope, expr, first, rhs, state);
        }
        if rest
            .iter()
            .any(|(op, _)| matches!(op, CmpOp::In | CmpOp::NotIn))
        {
            return self.error_expr(
                expr,
                "операция in не сочетается в цепочке с другими сравнениями",
            );
        }
        let mut left = self.expr(scope, first, state);
        let mut left_expr = first;
        let mut must_diverge = self.resolved(&left, Some(left_expr)) == Type::Never;
        for (idx, (op, rhs)) in rest.iter().enumerate() {
            let right = self.expr(scope, rhs, state);
            if self.resolved(&left, Some(left_expr)) == Type::Never
                || self.resolved(&right, Some(rhs)) == Type::Never
            {
                if idx == 0 {
                    must_diverge = true;
                }
                left = right;
                left_expr = rhs;
                continue;
            }
            let left_lit_null = matches!(left_expr.kind, ExprKind::Null);
            let right_lit_null = matches!(rhs.kind, ExprKind::Null);
            let left_is_null =
                left_lit_null || self.resolved_preserving_opt(&left, Some(left_expr)) == Type::Null;
            let right_is_null =
                right_lit_null || self.resolved_preserving_opt(&right, Some(rhs)) == Type::Null;
            if (left_lit_null || right_lit_null)
                || ((left_is_null || right_is_null) && matches!(op, CmpOp::Eq | CmpOp::Ne))
            {
                if rest.len() >= 2 {
                    return self.error_expr(
                        expr,
                        "сравнение с null не объединяется в цепочку; используйте скобки или and",
                    );
                }
                if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
                    return self.error_expr(
                        expr,
                        "с null можно сравнивать только на равенство: == или !=",
                    );
                }
                if left_is_null {
                    self.null_handled_uses.insert(rhs.id);
                }
                if right_is_null {
                    self.null_handled_uses.insert(left_expr.id);
                }
                left = right;
                left_expr = rhs;
                continue;
            }
            // сравнение с чем-либо, кроме null, требует проверенного значения
            let unchecked =
                self.is_optional(&left, Some(left_expr)) || self.is_optional(&right, Some(rhs));
            if unchecked {
                let bad = if self.is_optional(&left, Some(left_expr)) {
                    left_expr
                } else {
                    rhs
                };
                self.error_expr(bad, friendly(" или null"));
                left = right;
                left_expr = rhs;
                continue;
            }
            // сравнение со списком даёт маску — список логических значений
            if rest.len() == 1
                && let Some(mask) =
                    self.dataset_compare(expr.line, *op, &left, left_expr, &right, rhs)
            {
                return mask;
            }
            // у функции-значения нет сравнения: замыкания не сравниваются
            let func = super::contains_func(&self.resolved(&left, Some(left_expr)))
                || super::contains_func(&self.resolved(&right, Some(rhs)));
            if func {
                self.error_expr(expr, "функцию-значение нельзя сравнивать");
            } else {
                let rl = self.resolved(&left, Some(left_expr));
                let rr = self.resolved(&right, Some(rhs));
                if !matches!(op, CmpOp::Eq | CmpOp::Ne)
                    && matches!(rl, Type::Set(_))
                    && matches!(rr, Type::Set(_))
                {
                    let what = self.type_name(&rr);
                    self.error(
                        expr.line,
                        format!(
                            "маска получается при сравнении двух списков или списка с числом, а здесь {what}"
                        ),
                    );
                } else {
                    if !self.defer_unknown(&left, &right) {
                        self.unify(expr.line, &left, &right);
                    }
                    if matches!(op, CmpOp::Eq | CmpOp::Ne) {
                        self.eq_sites.push((expr.line, left.clone()));
                    } else {
                        self.ord_sites.push((expr.line, left.clone()));
                    }
                }
            }
            left = right;
            left_expr = rhs;
        }
        if must_diverge {
            Type::Never
        } else {
            Type::Bool
        }
    }

    // ---------------------------------------------------------------- цикл for

    pub(super) fn range_element(
        &mut self,
        scope: &Scope,
        start: &Expr,
        stop: &Expr,
        state: &FlowState,
    ) -> Type {
        let a = self.expr(scope, start, state);
        let b = self.expr(scope, stop, state);
        let chars = matches!(
            self.resolved_fresh(start.line, &a, Some(start)),
            Type::Char | Type::Str
        ) || matches!(
            self.resolved_fresh(stop.line, &b, Some(stop)),
            Type::Char | Type::Str
        );
        if chars {
            self.expect_char(start.line, start, &a);
            self.expect_char(stop.line, stop, &b);
            Type::Char
        } else {
            self.expect_int(start.line, start, &a);
            self.expect_int(stop.line, stop, &b);
            Type::Int
        }
    }

    fn iterable_kind(&mut self, scope: &Scope, iter: &Expr, state: &FlowState) -> Option<Iterable> {
        if let ExprKind::Call { func, args } = &iter.kind
            && let ExprKind::Name(n) = &func.kind
            && n == "range"
            && self.find_var(scope, "range").is_none()
            && self.function_key(scope, "range").is_none()
        {
            if !self.arity(iter.line, "range", args, 1..=3, &[]) {
                return Some(Iterable::Range);
            }
            let element = if args.len() >= 2 {
                self.range_element(scope, &args[0].value, &args[1].value, state)
            } else {
                Type::Int
            };
            if args.len() != 2 {
                let expr = &args.last().unwrap().value;
                let ty = self.expr(scope, expr, state);
                self.expect_int(expr.line, expr, &ty);
            }
            return Some(if element == Type::Char {
                Iterable::List(Type::Char)
            } else {
                Iterable::Range
            });
        }
        let ty = self.expr(scope, iter, state);
        if self.unchecked(iter, &ty) {
            return None;
        }
        match self.resolved_fresh(iter.line, &ty, Some(iter)) {
            Type::List(item) => Some(Iterable::List(*item)),
            Type::Str => Some(Iterable::Str),
            Type::Dict(key, value) => Some(Iterable::Dict(*key, *value)),
            Type::Set(item) => Some(Iterable::Set(*item)),
            Type::Grid => Some(Iterable::Grid),
            Type::AABox(2) => Some(Iterable::Box2),
            Type::Bits => Some(Iterable::Bits),
            Type::Never => Some(Iterable::List(Type::Never)),
            Type::Var(_) => {
                self.deferred_collection.get_or_insert(iter.line);
                None
            }
            Type::Error => None,
            other => {
                let what = self.type_name(&other);
                self.error(iter.line, format!("{what} нельзя перебрать в цикле: ожидается список, строка, словарь, множество или range(…)"));
                None
            }
        }
    }

    fn element_of(kind: &Iterable) -> Type {
        match kind {
            Iterable::List(t) | Iterable::Set(t) => t.clone(),
            Iterable::Str => Type::Char,
            Iterable::Dict(k, v) => Type::Tuple(vec![k.clone(), v.clone()]),
            Iterable::Range | Iterable::Bits => Type::Int,
            Iterable::Grid | Iterable::Box2 => Type::Tuple(vec![Type::Int, Type::Int]),
        }
    }

    /// Имена образца с типами (в порядке листьев) и внутренними именами; затенение действует до `pop`.
    fn pattern_bindings(
        &mut self,
        scope: &Scope,
        line: u32,
        pattern: &Pattern,
        kind: &Iterable,
    ) -> Vec<(String, String, Type)> {
        let element = Self::element_of(kind);
        let mut out = Vec::new();
        self.bind_pattern(scope, line, pattern, &element, kind, &mut out);
        out
    }

    /// Правило имён в цикле (раздел 4): одно имя — элемент (для словаря — ключ); несколько имён
    /// без скобок — естественные части элемента, если элемент — кортеж той же длины, иначе номер и элемент;
    /// в скобках — разбор элемента на части всегда.
    fn bind_pattern(
        &mut self,
        scope: &Scope,
        line: u32,
        pattern: &Pattern,
        element: &Type,
        kind: &Iterable,
        out: &mut Vec<(String, String, Type)>,
    ) {
        match pattern {
            Pattern::Wild => {
                let ty = match kind {
                    Iterable::Dict(k, _) => k.clone(),
                    _ => element.clone(),
                };
                out.push(("_".to_string(), "_".to_string(), ty));
            }
            Pattern::Name(n) => {
                // одно имя по словарю перебирает ключи
                let ty = match kind {
                    Iterable::Dict(k, _) => k.clone(),
                    _ => element.clone(),
                };
                let internal = self.push_binding(scope, n);
                out.push((n.clone(), internal, ty));
            }
            Pattern::Tuple { parts, paren } => {
                // части элемента: простые имена (или «_»), явные внешние скобки, или три и более частей;
                // два элемента без внешних скобок со вложенным образцом — «номер и элемент»
                let plain = parts
                    .iter()
                    .all(|part| matches!(part, Pattern::Name(_) | Pattern::Wild));
                let parts_of = match element {
                    Type::Tuple(items)
                        if items.len() == parts.len() && (plain || *paren || parts.len() != 2) =>
                    {
                        Some(items.clone())
                    }
                    _ => None,
                };
                if let Some(items) = parts_of {
                    for (part, ty) in parts.iter().zip(items) {
                        self.bind_pattern(scope, line, part, &ty, &Iterable::Range, out);
                    }
                } else if matches!(element, Type::Error) {
                    for part in parts {
                        self.bind_pattern(scope, line, part, &Type::Error, &Iterable::Range, out);
                    }
                } else if *paren {
                    let what = self.type_name(element);
                    self.error(
                        line,
                        format!(
                            "элемент нельзя разобрать на {}: это {what}",
                            plural(parts.len(), "часть", "части", "частей")
                        ),
                    );
                } else if let Type::List(item) = element
                    && parts.len() != 2
                    && parts
                        .iter()
                        .all(|part| matches!(part, Pattern::Name(_) | Pattern::Wild))
                {
                    // элемент-список разбирается на все имена, кроме двух (те — номер и элемент);
                    // длину проверяет выполнение
                    for part in parts {
                        self.bind_pattern(scope, line, part, item, &Iterable::Range, out);
                    }
                } else if parts.len() == 2 {
                    // два имени без скобок: номер и элемент
                    self.bind_pattern(scope, line, &parts[0], &Type::Int, &Iterable::Range, out);
                    self.bind_pattern(scope, line, &parts[1], element, &Iterable::Range, out);
                } else {
                    let what = self.type_name(element);
                    self.error(
                        line,
                        format!(
                            "элемент нельзя разобрать на {}: это {what}",
                            plural(parts.len(), "часть", "части", "частей")
                        ),
                    );
                }
            }
        }
    }

    pub(super) fn for_statement(
        &mut self,
        scope: &Scope,
        stmt: &Stmt,
        pattern: &Pattern,
        iter: &Expr,
        body: &[Stmt],
        state: &mut FlowState,
    ) {
        let Some(kind) = self.iterable_kind(scope, iter, state) else {
            return;
        };
        let element = Self::element_of(&kind);
        let names = self.pattern_bindings(scope, stmt.line, pattern, &kind);
        self.loop_vars.insert(
            stmt.id,
            names
                .iter()
                .map(|(_, internal, _)| internal.clone())
                .collect(),
        );
        self.loop_elements.insert(stmt.id, element);
        // факты о затенённых именах после цикла возвращаются к прежним
        let saved: Vec<(String, bool, bool)> = names
            .iter()
            .filter(|(_, internal, _)| internal != "_")
            .map(|(source, _, _)| {
                (
                    source.clone(),
                    state.defined.contains(source),
                    state.nonnull.contains(source),
                )
            })
            .collect();
        let entry = state.clone();
        self.loop_depth += 1;
        self.break_states.push(Vec::new());
        // тело выполняется много раз: на входе в очередную итерацию верно только то, что верно
        // и до цикла, и в конце предыдущей — анализ идёт до неподвижной точки
        let mut current = entry.clone();
        loop {
            let mark = self.errors.len();
            let marks = (
                self.unwrapped.len(),
                self.pending_strip.len(),
                self.element_uses.len(),
                self.join_sites.len(),
                self.div_var_uses.len(),
                self.pending_args.len(),
            );
            let mut probe = current.clone();
            for (source, internal, ty) in &names {
                if internal != "_" {
                    self.define_loop_var(scope, source, internal, ty, iter, &mut probe);
                }
            }
            self.continue_states.push(Vec::new());
            let diverged = self.block(scope, body, &mut probe);
            let continues = self.continue_states.pop().unwrap_or_default();
            if let Some(exits) = self.break_states.last_mut() {
                exits.clear();
            }
            self.errors.truncate(mark);
            self.unwrapped.truncate(marks.0);
            self.pending_strip.truncate(marks.1);
            self.element_uses.truncate(marks.2);
            self.join_sites.truncate(marks.3);
            self.div_var_uses.truncate(marks.4);
            self.pending_args.truncate(marks.5);
            let iter_end = (!diverged)
                .then_some(probe)
                .into_iter()
                .chain(continues)
                .reduce(|a, b| FlowState::merge(&a, &b));
            let next = match iter_end {
                Some(end) => FlowState::merge(&entry, &end),
                None => entry.clone(),
            };
            if next == current {
                break;
            }
            current = next;
        }
        // последний проход — с сообщениями
        let mut body_state = current.clone();
        for (source, internal, ty) in &names {
            if internal != "_" {
                self.define_loop_var(scope, source, internal, ty, iter, &mut body_state);
            }
        }
        self.continue_states.push(Vec::new());
        let final_diverged = self.block(scope, body, &mut body_state);
        let final_continues = self.continue_states.pop().unwrap_or_default();
        self.loop_depth -= 1;
        let exits = self.break_states.pop().unwrap_or_default();
        // цикл может не выполниться ни разу: верно только то, что верно и до, и на всех выходах тела
        let mut after = entry;
        for exit in (!final_diverged)
            .then_some(body_state)
            .into_iter()
            .chain(final_continues)
            .chain(exits)
        {
            after = FlowState::merge(&after, &exit);
        }
        *state = after;
        for (source, defined, nonnull) in saved {
            set_flag(&mut state.defined, &source, defined);
            set_flag(&mut state.nonnull, &source, nonnull);
        }
        for (source, internal, _) in &names {
            if internal != "_" {
                self.pop_binding(scope, source);
            }
        }
    }

    // ---------------------------------------------------------------- включения

    fn pattern_binds_name(pat: &Pattern, target: &str) -> bool {
        match pat {
            Pattern::Wild => false,
            Pattern::Name(n) => n == target,
            Pattern::Tuple { parts, .. } => {
                parts.iter().any(|p| Self::pattern_binds_name(p, target))
            }
        }
    }

    fn with_comp_clauses<R>(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        clauses: &[CompClause],
        state: &FlowState,
        body: impl FnOnce(&mut Self, &FlowState) -> R,
    ) -> Option<R> {
        let mut inner = state.clone();
        let mut pushed: Vec<String> = Vec::new();
        let mut meta: Vec<(Vec<String>, Type)> = Vec::new();
        let mut ok = true;
        let saved_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        let saved_break_states = std::mem::take(&mut self.break_states);
        let saved_continue_states = std::mem::take(&mut self.continue_states);
        for (idx, clause) in clauses.iter().enumerate() {
            if let ExprKind::Name(n) = &clause.iter.kind
                && self.find_var(scope, n).is_none()
                && clauses[idx + 1..]
                    .iter()
                    .any(|later| Self::pattern_binds_name(&later.pattern, n))
            {
                self.error_expr(
                    &clause.iter,
                    format!(
                        "неизвестное имя «{n}»: во вложенном включении внешний цикл пишется первым (сначала «for {n} in …», затем «for … in {n}»)"
                    ),
                );
                ok = false;
                break;
            }
            let Some(kind) = self.iterable_kind(scope, &clause.iter, &inner) else {
                ok = false;
                break;
            };
            let element = Self::element_of(&kind);
            let names = self.pattern_bindings(scope, clause.iter.line, &clause.pattern, &kind);
            let clause_vars: Vec<String> = names
                .iter()
                .map(|(_, internal, _)| internal.clone())
                .collect();
            meta.push((clause_vars, element));
            for (source, internal, ty) in &names {
                if internal != "_" {
                    self.define_internal(scope, source, internal, ty, &clause.iter, &mut inner);
                    pushed.push(source.clone());
                }
            }
            if let Some(cond) = &clause.cond {
                let (then_facts, _) = self.condition(scope, cond, &inner);
                // `[p + x for x in xs if p != null]`: условие проверяет p для элемента
                for name in then_facts {
                    inner.nonnull.insert(name.clone());
                    inner.local_nonnull.insert(name);
                }
            }
        }
        let result = if ok {
            self.comp_clauses.insert(expr.id, meta);
            Some(body(self, &inner))
        } else {
            None
        };
        self.loop_depth = saved_loop_depth;
        self.break_states = saved_break_states;
        self.continue_states = saved_continue_states;
        for source in pushed.into_iter().rev() {
            self.pop_binding(scope, &source);
        }
        result
    }

    pub(super) fn comprehension(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        item: &Expr,
        clauses: &[CompClause],
        state: &FlowState,
    ) -> Type {
        self.with_comp_clauses(scope, expr, clauses, state, |this, inner| {
            let ty = this.expr(scope, item, inner);
            this.check_collection_item(expr.line, item, &ty);
            list(ty)
        })
        .unwrap_or(Type::Error)
    }

    pub(super) fn set_comp(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        item: &Expr,
        clauses: &[CompClause],
        state: &FlowState,
    ) -> Type {
        self.with_comp_clauses(scope, expr, clauses, state, |this, inner| {
            let ty = this.expr(scope, item, inner);
            this.check_collection_item(expr.line, item, &ty);
            this.key_sites.push((expr.line, ty.clone()));
            Type::Set(Box::new(ty))
        })
        .unwrap_or(Type::Error)
    }

    pub(super) fn dict_comp(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        key: &Expr,
        value: &Expr,
        clauses: &[CompClause],
        state: &FlowState,
    ) -> Type {
        self.with_comp_clauses(scope, expr, clauses, state, |this, inner| {
            let kt = this.expr(scope, key, inner);
            this.check_collection_item(expr.line, key, &kt);
            let vt = this.expr(scope, value, inner);
            this.check_collection_item(expr.line, value, &vt);
            this.key_sites.push((expr.line, kt.clone()));
            Type::Dict(Box::new(kt), Box::new(vt))
        })
        .unwrap_or(Type::Error)
    }

    // ---------------------------------------------------------------- match

    fn define_pattern_var(
        &mut self,
        scope: &Scope,
        source: &str,
        internal: &str,
        ty: &Type,
        line: u32,
        state: &mut FlowState,
    ) {
        let key = (scope.clone(), internal.to_string());
        let var = self.table.fresh();
        self.vars.insert(key.clone(), var.clone());
        self.var_lines.insert(key, line);
        self.unify(line, &var, ty);
        state.defined.insert(source.to_string());
        if matches!(
            self.resolved_preserving_opt(ty, None),
            Type::Opt(_) | Type::Null
        ) {
            state.nonnull.remove(source);
        } else {
            state.nonnull.insert(source.to_string());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_match_pat(
        &mut self,
        scope: &Scope,
        line: u32,
        pat: &MatchPat,
        target: &Type,
        target_is_opt: bool,
        root_inner: Option<&Type>,
        arm_vars: &mut HashMap<String, String>,
        bound: &mut Vec<(String, String, Type)>,
    ) {
        if target_is_opt {
            match pat {
                MatchPat::Wild | MatchPat::Null => return,
                MatchPat::Or(alts) => {
                    for alt in alts {
                        if matches!(alt, MatchPat::Null | MatchPat::Wild) {
                            continue;
                        }
                        let inner = match root_inner {
                            Some(inner) => inner.clone(),
                            None => self.inner_type(target, line),
                        };
                        self.bind_match_pat(scope, line, alt, &inner, false, None, arm_vars, bound);
                    }
                    return;
                }
                _ => {
                    let inner = match root_inner {
                        Some(inner) => inner.clone(),
                        None => self.inner_type(target, line),
                    };
                    self.bind_match_pat(scope, line, pat, &inner, false, None, arm_vars, bound);
                    return;
                }
            }
        }
        match pat {
            MatchPat::Wild | MatchPat::Null => {}
            MatchPat::Name(n) => {
                if self.is_unit_enum_variant_in_target(scope, n, target) {
                    return;
                }
                let internal = self.push_binding(scope, n);
                arm_vars.insert(n.clone(), internal.clone());
                bound.push((n.clone(), internal, target.clone()));
            }
            MatchPat::Int(v) => {
                let resolved_target = self.table.resolve(target);
                if resolved_target.is_int() {
                    let lit = self.table.fresh_flex(Flex::int_i64(*v));
                    self.unify(line, target, &lit);
                } else {
                    self.unify(line, target, &Type::Int);
                }
            }
            MatchPat::Range { lo, hi, .. } => {
                let resolved_target = self.table.resolve(target);
                if resolved_target.is_int() {
                    let l1 = self.table.fresh_flex(Flex::int_i64(*lo));
                    let l2 = self.table.fresh_flex(Flex::int_i64(*hi));
                    self.unify(line, target, &l1);
                    self.unify(line, target, &l2);
                } else {
                    self.unify(line, target, &Type::Int);
                }
            }
            MatchPat::Float(_) => {
                self.unify(line, target, &Type::Float);
            }
            MatchPat::Bool(_) => {
                self.unify(line, target, &Type::Bool);
            }
            MatchPat::Str(s) => {
                if s.chars().count() == 1 {
                    let lit = self.table.fresh_flex(Flex::CharLit);
                    self.unify(line, target, &lit);
                } else {
                    self.unify(line, target, &Type::Str);
                }
            }
            MatchPat::Tuple(ps) => {
                let prev_opt: Vec<bool> = match self.resolved_preserving_opt(target, None) {
                    Type::Tuple(prev_items) if prev_items.len() == ps.len() => prev_items
                        .iter()
                        .map(|t| matches!(t, Type::Opt(_) | Type::Null))
                        .collect(),
                    _ => vec![false; ps.len()],
                };
                let elem_tys: Vec<Type> = (0..ps.len()).map(|_| self.table.fresh()).collect();
                self.unify(line, target, &Type::Tuple(elem_tys.clone()));
                for ((p, e_ty), was_opt) in ps.iter().zip(&elem_tys).zip(prev_opt) {
                    let e_opt =
                        matches!(self.table.resolve(e_ty), Type::Opt(_) | Type::Null) || was_opt;
                    self.bind_match_pat(scope, line, p, e_ty, e_opt, None, arm_vars, bound);
                }
            }
            MatchPat::List { prefix, rest } => {
                let elem = self.table.fresh();
                self.unify(line, target, &list(elem.clone()));
                for p in prefix {
                    self.bind_match_pat(scope, line, p, &elem, false, None, arm_vars, bound);
                }
                if let Some(rest_pat) = rest {
                    let rest_ty = list(elem);
                    self.bind_match_pat(
                        scope, line, rest_pat, &rest_ty, false, None, arm_vars, bound,
                    );
                }
            }
            MatchPat::Or(alts) => {
                for alt in alts {
                    self.bind_match_pat(scope, line, alt, target, false, None, arm_vars, bound);
                }
            }
            MatchPat::Parse { parts, inner, .. } => {
                self.unify(line, target, &Type::Str);
                if let Some(inner_pat) = inner
                    && let Some(cap_ty) = template_capture_type(parts)
                {
                    self.bind_match_pat(
                        scope, line, inner_pat, &cap_ty, false, None, arm_vars, bound,
                    );
                }
            }
            MatchPat::Variant { path, args } => {
                self.bind_variant_pat(scope, line, path, args, target, arm_vars, bound);
            }
            MatchPat::Struct { path, fields } => {
                self.bind_struct_pat(scope, line, path, fields, target, arm_vars, bound);
            }
        }
    }

    pub(super) fn match_stmt(
        &mut self,
        scope: &Scope,
        stmt: &Stmt,
        subject: &Expr,
        arms: &[MatchStmtArm],
        state: &mut FlowState,
    ) -> bool {
        let subj_ty = self.expr(scope, subject, state);
        let subj_literal = matches!(
            subject.kind,
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        let root_opt = !subj_literal
            && matches!(
                self.resolved_preserving_opt(&subj_ty, Some(subject)),
                Type::Opt(_) | Type::Null
            );
        let root_inner = if root_opt {
            self.null_handled_uses.insert(subject.id);
            let inner = self.inner_type(&subj_ty, subject.line);
            self.freshen_opt_inner(scope, subject, &inner, subject.line);
            if self.table.resolve(&subj_ty) == Type::Null
                && let ExprKind::Name(n) = &subject.kind
                && let Some((owner, internal, _)) = self.find_var(scope, n)
            {
                self.null_inner.insert((owner, internal), inner.clone());
            }
            Some(inner)
        } else {
            None
        };
        let subj_opt_name = match &subject.kind {
            ExprKind::Name(n) if self.name_is_optional(scope, n, state) => Some(n.clone()),
            _ => None,
        };

        let mut outcomes = Vec::new();
        let mut null_handled = false;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let mut arm_vars = HashMap::new();
            let mut bound = Vec::new();
            self.bind_match_pat(
                scope,
                arm.line,
                &arm.pat,
                &subj_ty,
                root_opt,
                root_inner.as_ref(),
                &mut arm_vars,
                &mut bound,
            );
            self.match_stmt_vars.insert((stmt.id, arm_idx), arm_vars);

            let saved: Vec<(String, bool, bool)> = bound
                .iter()
                .map(|(source, _, _)| {
                    (
                        source.clone(),
                        state.defined.contains(source),
                        state.nonnull.contains(source),
                    )
                })
                .collect();
            let mut arm_state = state.clone();
            if let Some(subj_name) = &subj_opt_name
                && (null_handled || !pat_covers_null(&arm.pat))
            {
                arm_state.nonnull.insert(subj_name.clone());
            }
            for (source, internal, ty) in &bound {
                self.define_pattern_var(scope, source, internal, ty, arm.line, &mut arm_state);
            }
            if let Some(guard) = &arm.guard {
                let (then_facts, _) = self.condition(scope, guard, &arm_state);
                for n in then_facts {
                    arm_state.nonnull.insert(n);
                }
            }
            let break_mark = self.break_states.last().map_or(0, Vec::len);
            let cont_mark = self.continue_states.last().map_or(0, Vec::len);
            let diverges = self.block(scope, &arm.body, &mut arm_state);
            if let Some(exits) = self.break_states.last_mut() {
                for exit in &mut exits[break_mark..] {
                    for (source, defined, nonnull) in &saved {
                        set_flag(&mut exit.defined, source, *defined);
                        set_flag(&mut exit.nonnull, source, *nonnull);
                    }
                }
            }
            if let Some(continues) = self.continue_states.last_mut() {
                for cont in &mut continues[cont_mark..] {
                    for (source, defined, nonnull) in &saved {
                        set_flag(&mut cont.defined, source, *defined);
                        set_flag(&mut cont.nonnull, source, *nonnull);
                    }
                }
            }
            for (source, defined, nonnull) in saved {
                set_flag(&mut arm_state.defined, &source, defined);
                set_flag(&mut arm_state.nonnull, &source, nonnull);
            }
            for (source, _, _) in bound.into_iter().rev() {
                self.pop_binding(scope, &source);
            }
            if !diverges {
                outcomes.push(arm_state);
            }
            if arm.guard.is_none() && pat_covers_null(&arm.pat) {
                null_handled = true;
            }
        }
        if outcomes.is_empty() {
            return true;
        }
        *state = outcomes
            .into_iter()
            .reduce(|a, b| FlowState::merge(&a, &b))
            .expect("исходов не меньше одного");
        false
    }

    pub(super) fn match_expr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        subject: &Expr,
        arms: &[MatchExprArm],
        state: &FlowState,
    ) -> Type {
        let subj_ty = self.expr(scope, subject, state);
        let subj_literal = matches!(
            subject.kind,
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        let root_opt = !subj_literal
            && matches!(
                self.resolved_preserving_opt(&subj_ty, Some(subject)),
                Type::Opt(_) | Type::Null
            );
        let root_inner = if root_opt {
            self.null_handled_uses.insert(subject.id);
            let inner = self.inner_type(&subj_ty, subject.line);
            self.freshen_opt_inner(scope, subject, &inner, subject.line);
            if self.table.resolve(&subj_ty) == Type::Null
                && let ExprKind::Name(n) = &subject.kind
                && let Some((owner, internal, _)) = self.find_var(scope, n)
            {
                self.null_inner.insert((owner, internal), inner.clone());
            }
            Some(inner)
        } else {
            None
        };
        let subj_opt_name = match &subject.kind {
            ExprKind::Name(n) if self.name_is_optional(scope, n, state) => Some(n.clone()),
            _ => None,
        };

        let mut arm_results: Vec<(&Expr, Type)> = Vec::with_capacity(arms.len());
        let mut null_handled = false;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let mut arm_vars = HashMap::new();
            let mut bound = Vec::new();
            self.bind_match_pat(
                scope,
                arm.line,
                &arm.pat,
                &subj_ty,
                root_opt,
                root_inner.as_ref(),
                &mut arm_vars,
                &mut bound,
            );
            self.match_expr_vars.insert((expr.id, arm_idx), arm_vars);

            let mut arm_state = state.clone();
            if let Some(subj_name) = &subj_opt_name
                && (null_handled || !pat_covers_null(&arm.pat))
            {
                arm_state.nonnull.insert(subj_name.clone());
                arm_state.local_nonnull.insert(subj_name.clone());
            }
            for (source, internal, ty) in &bound {
                self.define_pattern_var(scope, source, internal, ty, arm.line, &mut arm_state);
            }
            if let Some(guard) = &arm.guard {
                let (then_facts, _) = self.condition(scope, guard, &arm_state);
                for n in then_facts {
                    arm_state.nonnull.insert(n.clone());
                    arm_state.local_nonnull.insert(n);
                }
            }
            let body_ty = self.expr(scope, &arm.body, &arm_state);
            arm_results.push((&arm.body, body_ty));
            for (source, _, _) in bound.into_iter().rev() {
                self.pop_binding(scope, &source);
            }
            if arm.guard.is_none() && pat_covers_null(&arm.pat) {
                null_handled = true;
            }
        }

        let any_opt = arm_results
            .iter()
            .any(|(b, t)| matches!(b.kind, ExprKind::Null) || self.is_optional(t, Some(b)));
        if !any_opt {
            let result = self.table.fresh();
            for (b, t) in &arm_results {
                self.unify(b.line, &result, t);
            }
            return result;
        }
        let all_null = arm_results.iter().all(|(b, t)| {
            matches!(b.kind, ExprKind::Null)
                || matches!(
                    self.resolved_preserving_opt(t, Some(b)),
                    Type::Null | Type::Never
                )
        });
        if all_null {
            return Type::Null;
        }
        let inner = self.table.fresh();
        for (b, t) in &arm_results {
            if matches!(b.kind, ExprKind::Null) || self.resolved(t, Some(b)) == Type::Never {
                continue;
            }
            if self.is_optional(t, Some(b)) {
                if self.resolved_preserving_opt(t, Some(b)) == Type::Null {
                    if self.table.is_null_bound(t) {
                        let Type::Var(index) = self.table.fresh() else {
                            unreachable!("fresh создаёт переменную")
                        };
                        self.table.rebind_optional(t, index);
                        self.unify(b.line, &Type::Var(index), &inner);
                    }
                } else {
                    let arm_inner = self.inner_type(t, b.line);
                    self.unify(b.line, &inner, &arm_inner);
                }
            } else {
                self.unify(b.line, &inner, t);
            }
        }
        Type::Opt(Box::new(inner))
    }

    // ---------------------------------------------------------------- стрелочные функции

    pub(super) fn lambda(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        params: &[String],
        body: &Expr,
        state: &FlowState,
    ) -> Type {
        self.lambda_with_expected(scope, expr, params, body, None, state)
    }

    pub(super) fn lambda_with_expected(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        params: &[String],
        body: &Expr,
        expected: Option<&[Type]>,
        state: &FlowState,
    ) -> Type {
        if params.len() > 12 {
            self.error(
                expr.line,
                "стрелочная функция может принимать не более 12 параметров",
            );
        }
        // По умолчанию стрелочная функция — первоклассное значение со снимками захватов;
        // если она передана прямо в stdlib-помощник (`expected.is_some()` / `unify_function`), это встроенный коллбэк.
        if expected.is_none() {
            self.stored_lambdas.insert(expr.id);
        }
        let lambda_scope = match Self::module_of(scope) {
            Some(module_id) => Scope::ModFn {
                module_id,
                name: format!("λ{id}", id = expr.id),
            },
            None => Scope::Fn {
                section: Self::owner_section(scope),
                name: format!("λ{id}", id = expr.id),
            },
        };
        self.lambda_parents
            .insert(lambda_scope.clone(), scope.clone());
        self.lambda_roots
            .insert(lambda_scope.clone(), self.lambda_root(&lambda_scope));
        let lambda_ret_var = self.table.fresh();
        self.lambda_rets
            .insert(lambda_scope.clone(), lambda_ret_var.clone());
        let mut types = Vec::new();
        let mut inner = state.clone();
        if !is_lambda(scope) {
            inner.local_nonnull.clear();
        }
        for (position, param) in params.iter().enumerate() {
            // параметр «может отсутствовать», только если так решил предыдущий проход
            let optional = param != "_"
                && matches!(
                    self.previous_var(&lambda_scope, param),
                    Some(Type::Opt(_) | Type::Null)
                );
            let ty = self.table.fresh();
            if let Some(exp_ty) = expected.and_then(|es| es.get(position)) {
                let exp_res = self.resolved_preserving_opt(exp_ty, None);
                if self.table.flex_of(exp_ty).is_none()
                    && !matches!(exp_res, Type::Opt(_) | Type::Null | Type::Error)
                {
                    self.unify(expr.line, &ty, exp_ty);
                }
            }
            if param == "_" {
                types.push(ty);
                continue;
            }
            if params[..position].contains(param) {
                self.error(expr.line, format!("параметр «{param}» повторяется"));
            }
            let key = (lambda_scope.clone(), param.clone());
            self.vars.insert(key.clone(), ty.clone());
            self.var_lines.insert(key, expr.line);
            inner.defined.insert(param.clone());
            set_flag(&mut inner.nonnull, param, !optional);
            inner.local_nonnull.remove(param);
            types.push(ty);
        }
        self.lambda_params.insert(
            lambda_scope.clone(),
            params
                .iter()
                .filter(|p| p.as_str() != "_")
                .cloned()
                .collect(),
        );
        let saved_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        let saved_break_states = std::mem::take(&mut self.break_states);
        let saved_continue_states = std::mem::take(&mut self.continue_states);
        let ret = self.expr(&lambda_scope, body, &inner);
        let ret = if self.table.resolve(&ret) == Type::Never {
            if matches!(self.table.resolve(&lambda_ret_var), Type::Var(_)) {
                ret
            } else {
                lambda_ret_var
            }
        } else {
            self.unify_expr(body, &lambda_ret_var, &ret);
            lambda_ret_var
        };
        self.loop_depth = saved_loop_depth;
        self.break_states = saved_break_states;
        self.continue_states = saved_continue_states;
        // захваченные значения «может отсутствовать»: при вызове сохранённой функции они должны быть проверены
        let mut refs: Vec<(usize, String)> = Vec::new();
        let mut bound_lambdas = Vec::new();
        crate::params::walk_expr_scoped(
            body,
            &self.lowered,
            &mut bound_lambdas,
            &mut |sub, bound| {
                if let ExprKind::Name(name) = &sub.kind
                    && !bound.iter().any(|ps| ps.iter().any(|p| p == name))
                {
                    refs.push((sub.id, name.clone()));
                } else if matches!(sub.kind, ExprKind::It)
                    && !bound.iter().any(|ps| ps.iter().any(|p| p == "it"))
                {
                    refs.push((sub.id, "it".to_string()));
                }
            },
        );
        let mut captured = BTreeSet::new();
        let mut has_any_capture = false;
        for (id, name) in refs {
            let internal = self.names.get(&id).cloned().unwrap_or_else(|| name.clone());
            if self.vars.contains_key(&(lambda_scope.clone(), internal)) {
                continue;
            }
            if let Some((owner, _, _)) = self.find_var(&lambda_scope, &name) {
                let is_mod_const =
                    matches!(owner, Scope::Module(mid) if self.is_module_const(mid, &name));
                if !is_mod_const {
                    has_any_capture = true;
                }
            } else if let Some((fn_owner, _)) = self.function_key(&lambda_scope, &name)
                && !matches!(fn_owner, Scope::Module(_))
            {
                has_any_capture = true;
            }
            if self.name_is_optional(&lambda_scope, &name, &inner)
                && !self.null_handled_uses.contains(&id)
            {
                captured.insert(name.clone());
            }
            if let Some((owner, resolved, _)) = self.find_var(&lambda_scope, &name)
                && let Some(lambdas) = self.lambda_of_var.get(&(owner, resolved))
            {
                for nested_id in lambdas {
                    if let Some(nested) = self.lambda_captures.get(nested_id) {
                        captured.extend(nested.iter().cloned());
                    }
                }
            }
        }
        self.lambda_has_capture.insert(
            lambda_scope.clone(),
            has_any_capture || !captured.is_empty(),
        );
        let tier = if !has_any_capture && captured.is_empty() {
            crate::types::FuncTier::FnPtr
        } else {
            crate::types::FuncTier::Local
        };
        self.lambda_captures.insert(expr.id, captured);
        let fn_ty = Type::Func {
            tier,
            params: types,
            ret: Box::new(ret),
        };
        let wrapped = self.table.fresh();
        self.unify(expr.line, &wrapped, &fn_ty);
        wrapped
    }

    /// Вызов функции-значения: стрелочной функции или переменной, в которой она сохранена.
    pub(super) fn call_value(
        &mut self,
        expr: &Expr,
        func: &Expr,
        func_ty: &Type,
        args: &[Arg],
        scope: &Scope,
        state: &FlowState,
    ) -> Type {
        if let Some(arg) = args.iter().find(|arg| arg.name.is_some()) {
            return self.error_expr(
                &arg.value,
                "у функции-значения аргументы только позиционные",
            );
        }
        let kind = self.resolved_fresh(func.line, func_ty, Some(func));
        let (params, ret) = match kind {
            Type::Func { tier, params, ret } => {
                if tier == crate::types::FuncTier::ExternC {
                    self.unsafe_calls.insert(expr.id);
                }
                (params, *ret)
            }
            Type::Var(_) => {
                let params: Vec<Type> = (0..args.len()).map(|_| self.table.fresh()).collect();
                let ret = self.table.fresh();
                self.unify(
                    expr.line,
                    func_ty,
                    &Type::Func {
                        tier: crate::types::FuncTier::Local,
                        params: params.clone(),
                        ret: Box::new(ret.clone()),
                    },
                );
                (params, ret)
            }
            Type::Never => {
                for arg in args {
                    self.expr(scope, &arg.value, state);
                }
                return Type::Never;
            }
            Type::Error => return Type::Error,
            _ => {
                return self.error(expr.line, "это значение — не функция: вызвать его нельзя");
            }
        };
        if args.len() != params.len() {
            if let Some(res) =
                self.try_tuple_call_value(expr, func, &params, &ret, args, scope, state)
            {
                return res;
            }
            return self.error(
                expr.line,
                format!(
                    "функция принимает {}, а передано {}",
                    plural(params.len(), "аргумент", "аргумента", "аргументов"),
                    args.len()
                ),
            );
        }
        for (arg, param) in args.iter().zip(&params) {
            let ty = self.expr(scope, &arg.value, state);
            self.unify_arg_to_param(&arg.value, param, &ty);
        }
        ret
    }

    // ---------------------------------------------------------------- обращение к полю

    pub(super) fn attr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        name: &str,
        state: &FlowState,
    ) -> Type {
        if let ExprKind::Name(rname) = &recv.kind
            && self.is_std_vis_namespace(scope, rname)
        {
            if super::vis::is_vis_module_op(name) {
                return self.error_expr(
                    expr,
                    format!(
                        "«{rname}.{name}» — функция модуля vis: для вызова нужны скобки, {rname}.{name}(…)"
                    ),
                );
            }
            return self.error_expr(expr, format!("в модуле «vis» нет элемента «{name}»"));
        }
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return Type::Error;
        }
        match self.resolved_fresh(expr.line, &recv_ty, Some(recv)) {
            Type::Grid => match name {
                "w" | "h" => Type::Int,
                "rows" | "cols" => list(Type::Str),
                other => self.error(
                    expr.line,
                    format!("у сетки нет поля «{other}»: есть w, h, rows, cols"),
                ),
            },
            Type::Bits => match name {
                "empty" => Type::Bool,
                other => self.error(expr.line, format!("у Bits нет поля «{other}»: есть empty")),
            },
            other @ (Type::AABox(_)
            | Type::Segment(_)
            | Type::Ray(_)
            | Type::Line(_)
            | Type::Ball(_)) => self.geom_attr(expr.line, &other, name),
            Type::Struct { id, args } => self.struct_attr(scope, expr.line, id, &args, name),
            Type::ForeignRust { .. } => self.table.fresh(),
            Type::Var(_) => self.silent(),
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            other => self.error(expr.line, format!("у {} нет полей", self.type_name(&other))),
        }
    }

    // ---------------------------------------------------------------- распаковка

    /// `x, y = …`: части кортежа или элементы списка известного типа.
    pub(super) fn unpack(
        &mut self,
        scope: &Scope,
        line: u32,
        parts: &[Expr],
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        match self.resolved_fresh(value_expr.line, value, Some(value_expr)) {
            Type::Tuple(items) if items.len() == parts.len() => {
                for (part, item) in parts.iter().zip(items) {
                    self.bind_target(scope, part, &item, value_expr, state);
                }
            }
            Type::List(item) => {
                for part in parts {
                    self.bind_target(scope, part, &item, value_expr, state);
                }
            }
            Type::Var(_) => {}
            Type::Never => {
                for part in parts {
                    self.bind_target(scope, part, &Type::Never, value_expr, state);
                }
            }
            Type::Error => {
                for part in parts {
                    self.bind_target(scope, part, &Type::Error, value_expr, state);
                }
            }
            other => {
                let what = self.type_name(&other);
                self.error(
                    line,
                    format!(
                        "значение нельзя разобрать на {}: это {what}",
                        plural(parts.len(), "часть", "части", "частей")
                    ),
                );
            }
        }
    }

    // ---------------------------------------------------------------- методы

    pub(super) fn method(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        recv: &Expr,
        name: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        if let ExprKind::Name(rname) = &recv.kind
            && self.is_std_vis_namespace(scope, rname)
        {
            let path_func = Expr {
                id: self.synth_id(expr.id, 0),
                line: recv.line,
                col: recv.col,
                kind: ExprKind::Path(vec![rname.clone(), name.to_string()]),
            };
            let lowered_call = Expr {
                id: self.synth_id(expr.id, 1),
                line: expr.line,
                col: expr.col,
                kind: ExprKind::Call {
                    func: Box::new(path_func),
                    args: args.to_vec(),
                },
            };
            let ty = self.expr(scope, &lowered_call, state);
            self.lowered.insert(expr.id, lowered_call);
            return ty;
        }
        if let ExprKind::Name(rname) = &recv.kind
            && rname == "Ray"
            && name == "through"
            && self.find_var(scope, "Ray").is_none()
            && self.function_key(scope, "Ray").is_none()
        {
            return self.geom_ray_through(scope, expr, args, state);
        }
        let recv_ty = self.expr(scope, recv, state);
        if self.unchecked(recv, &recv_ty) {
            return Type::Error;
        }
        let kind = self.resolved_fresh(expr.line, &recv_ty, Some(recv));
        let line = expr.line;
        match (&kind, name) {
            (Type::Never, _) => {
                for arg in args {
                    self.expr(scope, &arg.value, state);
                }
                Type::Never
            }
            // ---- строки
            (Type::Str, "lines" | "words") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Str)
            }
            (Type::Str, "chars") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Char)
            }
            (Type::Str, "nums") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Int)
            }
            // все числа нескольких строк — как у целого текста
            (Type::List(item) | Type::Set(item), "nums")
                if matches!(**item, Type::Str | Type::Var(_)) =>
            {
                self.arity(line, name, args, 0..=0, &[]);
                self.unify(line, item, &Type::Str);
                list(Type::Int)
            }
            (Type::Str, "blocks") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(list(Type::Str))
            }
            (Type::Str, "int") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Int
            }
            (Type::Str, "float") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Float
            }
            (Type::Str, "strip" | "upper" | "lower") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Str
            }
            (Type::Str, "replace") => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    for index in 0..2 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_str(arg_expr.line, &arg_expr, &ty);
                    }
                }
                Type::Str
            }
            // без разделителя — по любым пробелам
            (Type::Str, "split") => {
                if self.arity(line, name, args, 0..=1, &[]) && !args.is_empty() {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_str(arg_expr.line, &arg_expr, &ty);
                }
                list(Type::Str)
            }
            (Type::Str, "starts" | "ends" | "find" | "join") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if name == "join" {
                        if !self.unchecked(&arg_expr, &ty) {
                            let elem = self.table.fresh();
                            match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                                Type::Set(it) => {
                                    self.unify(line, &elem, &it);
                                }
                                _ => {
                                    self.unify(line, &list(elem.clone()), &ty);
                                }
                            }
                            self.join_sites.push((arg_expr.line, elem, true));
                        }
                    } else {
                        self.expect_str(arg_expr.line, &arg_expr, &ty);
                    }
                }
                match name {
                    "find" => Type::Int,
                    "join" => Type::Str,
                    _ => Type::Bool,
                }
            }
            (Type::Str, "parse" | "scan" | "matches") => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    return Type::Error;
                }
                let original = &args[0].value;
                let arg_expr = if let ExprKind::TemplateArg { literal, .. } = &original.kind {
                    self.lowered.insert(original.id, (**literal).clone());
                    self.expr_types.insert(original.id, Type::Str);
                    literal.as_ref()
                } else {
                    original
                };
                self.expr(scope, arg_expr, state);
                let ExprKind::Str(raw) = &arg_expr.kind else {
                    return self.error(
                        arg_expr.line,
                        format!("аргумент «{name}» должен быть строковым литералом-шаблоном"),
                    );
                };
                match crate::template::parse_template(raw, arg_expr.line) {
                    Ok(parts) => {
                        let cap_ty = template_capture_type(&parts);
                        self.parsed_templates.insert(expr.id, parts);
                        match name {
                            "matches" => Type::Bool,
                            "parse" => match cap_ty {
                                None => Type::Bool,
                                Some(t) => Type::Opt(Box::new(t)),
                            },
                            "scan" => match cap_ty {
                                None => list(Type::Str),
                                Some(t) => list(t),
                            },
                            _ => unreachable!(),
                        }
                    }
                    Err(err) => {
                        self.errors.push(err);
                        Type::Error
                    }
                }
            }
            (Type::Str, "rotate" | "roll" | "rotate!" | "roll!") => {
                if self.arity(line, name, args, 1..=1, &["dir"]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                    self.dir_option(scope, args, state);
                }
                if name.ends_with('!') {
                    self.mark_mutated(scope, recv);
                    Type::Unit
                } else {
                    Type::Str
                }
            }
            (Type::Str, "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!") => {
                if self.arity(line, name, args, 1..=1, &["dir"]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_char(arg_expr.line, &arg_expr, &ty);
                    self.dir_option(scope, args, state);
                }
                if name.ends_with('!') {
                    self.mark_mutated(scope, recv);
                    Type::Int
                } else {
                    Type::Tuple(vec![Type::Str, Type::Int])
                }
            }
            (Type::Str, "repeat_to") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                Type::Str
            }
            (Type::Str, "period_len") => {
                if self.arity(line, name, args, 0..=0, &["wild"]) {
                    self.char_option(scope, args, "wild", state);
                }
                Type::Int
            }
            (Type::Str, "period") => {
                if self.arity(line, name, args, 0..=0, &["wild", "fill"]) {
                    self.char_option(scope, args, "wild", state);
                    self.char_option(scope, args, "fill", state);
                }
                Type::Str
            }
            // ---- списки
            (Type::List(item), "append") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if let ExprKind::Name(fname) = &arg_expr.kind {
                        self.check_stored_lambda_use(arg_expr.line, scope, fname, state);
                    }
                    if self.check_collection_item(line, &arg_expr, &ty) {
                        self.record_fn_tier_check(line, item, &ty, &arg_expr);
                        let src = self.unwrap_fnptr_source(&ty);
                        self.unify_at_expr(line, &arg_expr, item, &src);
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (rec @ (Type::List(item) | Type::Set(item)), "extend") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                            Type::Set(other_item) => {
                                self.record_fn_tier_check(line, item, &other_item, &arg_expr);
                                self.unify_at_expr(line, &arg_expr, item, &other_item);
                            }
                            _ => {
                                let expected = list((**item).clone());
                                self.record_fn_tier_check(line, &expected, &ty, &arg_expr);
                                self.unify_at_expr(line, &arg_expr, &expected, &ty);
                            }
                        }
                        if matches!(rec, Type::Set(_)) {
                            self.key_sites.push((line, (**item).clone()));
                        }
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::List(item), "pop") => {
                if self.arity(line, name, args, 0..=1, &[]) && !args.is_empty() {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&arg_expr, &ty);
                }
                self.mark_mutated(scope, recv);
                (**item).clone()
            }
            (Type::List(item), "insert") => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&arg_expr, &ty);
                    let (value_expr, value) = self.arg(scope, args, 1, state);
                    if let ExprKind::Name(fname) = &value_expr.kind {
                        self.check_stored_lambda_use(value_expr.line, scope, fname, state);
                    }
                    if self.check_collection_item(line, &value_expr, &value) {
                        self.record_fn_tier_check(line, item, &value, &value_expr);
                        let src = self.unwrap_fnptr_source(&value);
                        self.unify_at_expr(line, &value_expr, item, &src);
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::List(item), "remove") => {
                self.eq_sites.push((line, (**item).clone()));
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        self.unify_at_expr(line, &arg_expr, item, &ty);
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::List(item), "index") | (Type::List(item) | Type::Set(item), "count") => {
                self.eq_sites.push((line, (**item).clone()));
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        self.unify_at_expr(line, &arg_expr, item, &ty);
                    }
                }
                Type::Int
            }
            (Type::List(item), "sort") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 0..=0, &["key", "reverse"]) {
                    self.sort_options(line, scope, args, item, state);
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::List(item), "sorted!") | (Type::List(item) | Type::Set(item), "sorted") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 0..=0, &["key", "reverse", "first"]) {
                    self.sort_options(line, scope, args, item, state);
                    if let Some(first_arg) =
                        args.iter().find(|arg| arg.name.as_deref() == Some("first"))
                    {
                        let first_ty = self.expr(scope, &first_arg.value, state);
                        self.expect_int(first_arg.value.line, &first_arg.value, &first_ty);
                    }
                }
                if name == "sorted!" {
                    self.mark_mutated(scope, recv);
                    Type::Unit
                } else {
                    list((**item).clone())
                }
            }
            (Type::List(item), "reverse") => {
                self.need_element(line, item, name);
                self.arity(line, name, args, 0..=0, &[]);
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::List(item), "rotate" | "roll" | "rotate!" | "roll!") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 1..=1, &["dir"]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                    self.dir_option(scope, args, state);
                }
                if name.ends_with('!') {
                    self.mark_mutated(scope, recv);
                    Type::Unit
                } else {
                    list((**item).clone())
                }
            }
            (Type::List(item), "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!") => {
                self.eq_sites.push((line, (**item).clone()));
                if self.arity(line, name, args, 1..=1, &["dir"]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        self.unify_at_expr(line, &arg_expr, item, &ty);
                    }
                    self.dir_option(scope, args, state);
                }
                if name.ends_with('!') {
                    self.mark_mutated(scope, recv);
                    Type::Int
                } else {
                    Type::Tuple(vec![list((**item).clone()), Type::Int])
                }
            }
            (Type::List(item), "repeat_to") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                list((**item).clone())
            }
            (Type::List(item), "period_len") => {
                self.need_element(line, item, name);
                self.eq_sites.push((line, (**item).clone()));
                if self.arity(line, name, args, 0..=0, &["wild"]) {
                    self.item_option(scope, args, "wild", item, state);
                }
                Type::Int
            }
            (Type::List(item), "period") => {
                self.need_element(line, item, name);
                self.eq_sites.push((line, (**item).clone()));
                if self.arity(line, name, args, 0..=0, &["wild", "fill"]) {
                    self.item_option(scope, args, "wild", item, state);
                    self.item_option(scope, args, "fill", item, state);
                }
                list((**item).clone())
            }
            (Type::List(item) | Type::Set(item), "map") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    let ret = self.table.fresh();
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], ret.clone(), state);
                    match self.resolved_preserving_opt(&ret, None) {
                        Type::Opt(_) | Type::Null => {
                            self.errors.push(CompileError::new(
                                line,
                                "в коллекции не может храниться null: проверьте значение на null до использования",
                            ));
                        }
                        Type::Unit => {
                            self.error_expr(
                                arg_expr,
                                "функция в map не возвращает значения (для побочных эффектов используйте цикл for)",
                            );
                        }
                        _ => {}
                    }
                    return list(ret);
                }
                Type::Error
            }
            (rec @ (Type::List(item) | Type::Set(item)), "filter") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], Type::Bool, state);
                }
                if matches!(rec, Type::Set(_)) {
                    Type::Set(item.clone())
                } else {
                    list((**item).clone())
                }
            }
            (Type::List(item) | Type::Set(item), "reduce") => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let func_expr = self.pos_arg(args, 0);
                    let (init_expr, init) = self.arg(scope, args, 1, state);
                    let acc = self.table.fresh();
                    if !self.unchecked(&init_expr, &init) {
                        self.unify(init_expr.line, &acc, &init);
                        self.func_arg(
                            scope,
                            func_expr,
                            vec![acc.clone(), (**item).clone()],
                            acc.clone(),
                            state,
                        );
                        return acc;
                    }
                }
                Type::Error
            }
            (Type::List(item) | Type::Set(item), "fold" | "scan") => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let (init_expr, init) = self.arg(scope, args, 0, state);
                    let func_expr = self.pos_arg(args, 1);
                    let init_ok = if name == "scan" {
                        self.check_collection_item(init_expr.line, &init_expr, &init)
                    } else {
                        !self.unchecked(&init_expr, &init)
                    };
                    if init_ok {
                        let acc = self.table.fresh();
                        self.unify(init_expr.line, &acc, &init);
                        self.func_arg(
                            scope,
                            func_expr,
                            vec![acc.clone(), (**item).clone()],
                            acc.clone(),
                            state,
                        );
                        if name == "scan" {
                            match self.resolved_preserving_opt(&acc, None) {
                                Type::Opt(_) | Type::Null => {
                                    self.errors.push(CompileError::new(
                                        line,
                                        "в коллекции не может храниться null: проверьте значение на null до использования",
                                    ));
                                }
                                Type::Unit => {
                                    self.error_expr(
                                        func_expr,
                                        "функция в scan не возвращает значения (для побочных эффектов используйте цикл for)",
                                    );
                                }
                                _ => {}
                            }
                            return list(acc);
                        }
                        return acc;
                    }
                }
                Type::Error
            }
            (Type::List(item) | Type::Set(item), "windows" | "chunks") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                list(list((**item).clone()))
            }
            (Type::List(item) | Type::Set(item), "take" | "drop") => {
                self.need_element(line, item, name);
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                list((**item).clone())
            }
            (Type::List(item) | Type::Set(item), "enumerate") => {
                self.need_element(line, item, name);
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Tuple(vec![Type::Int, (**item).clone()]))
            }
            (Type::List(_), "indices") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Int)
            }
            (Type::List(item) | Type::Set(item), "flat_map") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    let raw_ret = self.table.fresh();
                    self.func_arg(
                        scope,
                        arg_expr,
                        vec![(**item).clone()],
                        raw_ret.clone(),
                        state,
                    );
                    return match self.resolved_fresh(arg_expr.line, &raw_ret, None) {
                        Type::List(inner) | Type::Set(inner) => list(*inner),
                        Type::Var(_) => list(self.table.fresh()),
                        Type::Error => Type::Error,
                        _ => {
                            let ret_elem = self.table.fresh();
                            self.unify_at_expr(
                                arg_expr.line,
                                arg_expr,
                                &list(ret_elem.clone()),
                                &raw_ret,
                            );
                            list(ret_elem)
                        }
                    };
                }
                Type::Error
            }
            (Type::List(item) | Type::Set(item), "filter_map") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    let raw_ret = self.table.fresh();
                    self.func_arg(
                        scope,
                        arg_expr,
                        vec![(**item).clone()],
                        raw_ret.clone(),
                        state,
                    );
                    let unit_msg = "функция в filter_map не возвращает значения (для побочных эффектов используйте цикл for)";
                    return match self.table.resolve(&raw_ret) {
                        Type::Opt(inner) => {
                            if self.resolved(&inner, None) == Type::Unit {
                                self.error_expr(arg_expr, unit_msg);
                            }
                            list(*inner)
                        }
                        Type::Null => list(self.table.fresh()),
                        Type::Error => Type::Error,
                        Type::Unit => {
                            self.error_expr(arg_expr, unit_msg);
                            list(Type::Unit)
                        }
                        Type::Var(_) => {
                            let inner = self.inner_type(&raw_ret, arg_expr.line);
                            if self.resolved(&inner, None) == Type::Unit {
                                self.error_expr(arg_expr, unit_msg);
                            }
                            list(inner)
                        }
                        other => {
                            if matches!(
                                self.resolved_preserving_opt(&raw_ret, None),
                                Type::Opt(_) | Type::Null
                            ) {
                                let inner = self.inner_type(&raw_ret, arg_expr.line);
                                if self.resolved(&inner, None) == Type::Unit {
                                    self.error_expr(arg_expr, unit_msg);
                                }
                                list(inner)
                            } else {
                                self.errors.push(CompileError::new(
                                    arg_expr.line,
                                    "функция в filter_map должна возвращать значение, которое может быть null",
                                ));
                                list(other)
                            }
                        }
                    };
                }
                Type::Error
            }
            (Type::List(item) | Type::Set(item), "find") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], Type::Bool, state);
                }
                Type::Opt(Box::new((**item).clone()))
            }
            (rec @ (Type::List(item) | Type::Set(item)), "partition") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], Type::Bool, state);
                }
                if matches!(rec, Type::Set(_)) {
                    Type::Tuple(vec![Type::Set(item.clone()), Type::Set(item.clone())])
                } else {
                    Type::Tuple(vec![list((**item).clone()), list((**item).clone())])
                }
            }
            (Type::List(item) | Type::Set(item), "rle") => {
                self.need_element(line, item, name);
                self.eq_sites.push((line, (**item).clone()));
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Tuple(vec![(**item).clone(), Type::Int]))
            }
            (Type::List(item) | Type::Set(item), "any" | "all" | "count_if") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], Type::Bool, state);
                }
                if name == "count_if" {
                    Type::Int
                } else {
                    Type::Bool
                }
            }
            (Type::List(item) | Type::Set(item), "count_distinct_by") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let arg_expr = self.pos_arg(args, 0);
                    let key = self.table.fresh();
                    self.func_arg(scope, arg_expr, vec![(**item).clone()], key.clone(), state);
                    self.key_sites.push((line, key));
                }
                Type::Int
            }
            (Type::List(item) | Type::Set(item), "to_set") => {
                self.need_element(line, item, name);
                self.arity(line, name, args, 0..=0, &[]);
                self.key_sites.push((line, (**item).clone()));
                Type::Set(item.clone())
            }
            (Type::List(item) | Type::Set(item), "to_list") => {
                self.need_element(line, item, name);
                self.arity(line, name, args, 0..=0, &[]);
                list((**item).clone())
            }
            (Type::List(item) | Type::Set(item), "join") => {
                if self.arity(line, name, args, 0..=1, &[]) && !args.is_empty() {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_str(arg_expr.line, &arg_expr, &ty);
                }
                self.join_sites.push((line, (**item).clone(), false));
                Type::Str
            }
            // ---- словари
            (Type::Dict(key, value), "get") => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    let (key_expr, key_ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&key_expr, &key_ty) {
                        self.unify_at_expr(line, &key_expr, key, &key_ty);
                    }
                    let (default_expr, default) = self.arg(scope, args, 1, state);
                    if self.check_collection_item(line, &default_expr, &default) {
                        self.record_fn_tier_check(line, value, &default, &default_expr);
                        let src = self.unwrap_fnptr_source(&default);
                        self.unify_at_expr(line, &default_expr, value, &src);
                    }
                }
                (**value).clone()
            }
            (Type::Dict(key, value), "keys" | "values") => {
                self.arity(line, name, args, 0..=0, &[]);
                let item = if name == "keys" { key } else { value };
                list((**item).clone())
            }
            (Type::Dict(key, value), "items") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Tuple(vec![(**key).clone(), (**value).clone()]))
            }
            (Type::Dict(key, value), "most_common" | "least_common") => {
                if self.arity(line, name, args, 0..=1, &[]) && !args.is_empty() {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                self.unify(line, value, &Type::Int);
                list(Type::Tuple(vec![(**key).clone(), Type::Int]))
            }
            (Type::Dict(key, value), "pop") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (key_expr, key_ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&key_expr, &key_ty) {
                        self.unify_at_expr(line, &key_expr, key, &key_ty);
                    }
                }
                self.mark_mutated(scope, recv);
                (**value).clone()
            }
            (Type::Dict(key, value), "update") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        let expected = Type::Dict(key.clone(), value.clone());
                        self.record_fn_tier_check(line, &expected, &ty, &arg_expr);
                        self.unify_at_expr(line, &arg_expr, &expected, &ty);
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::Str, "code") => {
                // строка из одного символа — его код
                self.arity(line, name, args, 0..=0, &[]);
                Type::Int
            }
            // ---- символы и числа
            (Type::Char, "code") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Int
            }
            (Type::Int, "chr") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Char
            }
            // ---- сетка
            (Type::Grid, "find") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_char(line, &arg_expr, &ty);
                }
                Type::Opt(Box::new(point()))
            }
            (Type::Grid, "find_all") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_char(line, &arg_expr, &ty);
                }
                list(point())
            }
            (Type::Grid, "only") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_char(line, &arg_expr, &ty);
                }
                point()
            }
            (Type::Grid, "get") => {
                if self.arity(line, name, args, 2..=3, &[]) {
                    let positional = args.iter().filter(|a| a.name.is_none()).count();
                    if positional == 2 {
                        let (p_expr, p_ty) = self.arg(scope, args, 0, state);
                        self.expect_point(p_expr.line, &p_expr, &p_ty);
                        let (d_expr, d_ty) = self.arg(scope, args, 1, state);
                        self.expect_char(d_expr.line, &d_expr, &d_ty);
                    } else {
                        let (x_expr, x_ty) = self.arg(scope, args, 0, state);
                        self.expect_int(x_expr.line, &x_expr, &x_ty);
                        let (y_expr, y_ty) = self.arg(scope, args, 1, state);
                        self.expect_int(y_expr.line, &y_expr, &y_ty);
                        let (d_expr, d_ty) = self.arg(scope, args, 2, state);
                        self.expect_char(d_expr.line, &d_expr, &d_ty);
                    }
                }
                Type::Char
            }
            (Type::Grid, "bfs_multi") => {
                if self.arity(line, name, args, 1..=1, &["passable", "diag"]) {
                    let (starts_expr, starts_ty) = self.arg(scope, args, 0, state);
                    if let Some(elem) = self.seq_element(line, name, &starts_expr, &starts_ty) {
                        self.unify(starts_expr.line, &point(), &elem);
                    }
                    self.passable_option(scope, args, state);
                    self.bool_option(scope, args, "diag", state);
                }
                Type::Dict(Box::new(point()), Box::new(Type::Int))
            }
            (Type::Grid, "dijkstra") => {
                if self.arity(line, name, args, 2..=2, &["diag"]) {
                    let (start_expr, start_ty) = self.arg(scope, args, 0, state);
                    self.expect_point(start_expr.line, &start_expr, &start_ty);
                    let cost_expr = self.pos_arg(args, 1);
                    let raw_ret = self.table.fresh();
                    self.func_arg(
                        scope,
                        cost_expr,
                        vec![Type::Char, Type::Char],
                        raw_ret.clone(),
                        state,
                    );
                    match self.table.resolve(&raw_ret) {
                        Type::Opt(inner) => self.unify(cost_expr.line, &inner, &Type::Int),
                        Type::Null | Type::Error => {}
                        Type::Var(_) => {
                            if matches!(
                                self.resolved_preserving_opt(&raw_ret, None),
                                Type::Opt(_) | Type::Null
                            ) {
                                let inner = self.inner_type(&raw_ret, cost_expr.line);
                                self.unify(cost_expr.line, &inner, &Type::Int);
                            } else {
                                self.unify(cost_expr.line, &raw_ret, &Type::Int);
                            }
                        }
                        _ => self.unify(cost_expr.line, &raw_ret, &Type::Int),
                    }
                    self.bool_option(scope, args, "diag", state);
                }
                Type::Dict(Box::new(point()), Box::new(Type::Int))
            }
            (Type::Grid, "count") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_char(line, &arg_expr, &ty);
                }
                Type::Int
            }
            (Type::Grid, "neighbors") => {
                if self.arity(line, name, args, 1..=1, &["diag"]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_point(line, &arg_expr, &ty);
                    self.bool_option(scope, args, "diag", state);
                }
                list(point())
            }
            (Type::Grid, "show") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Unit
            }
            (Type::Grid, "rotate" | "flip" | "transpose") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Grid
            }
            (Type::Grid, "bfs" | "path") => {
                let wanted = if name == "bfs" { 1 } else { 2 };
                if self.arity(line, name, args, wanted..=wanted, &["passable", "diag"]) {
                    for position in 0..wanted {
                        let (arg_expr, ty) = self.arg(scope, args, position, state);
                        self.expect_point(line, &arg_expr, &ty);
                    }
                    self.passable_option(scope, args, state);
                    self.bool_option(scope, args, "diag", state);
                }
                if name == "bfs" {
                    Type::Dict(Box::new(point()), Box::new(Type::Int))
                } else {
                    Type::Opt(Box::new(list(point())))
                }
            }
            (Type::Grid, "regions") => {
                if self.arity(line, name, args, 0..=0, &["diag"]) {
                    self.bool_option(scope, args, "diag", state);
                }
                list(list(point()))
            }
            (Type::VisScene, _)
                if super::vis::is_vis_scene_method(name)
                    || matches!(name, "title" | "scene" | "view") =>
            {
                self.check_vis_op(scope, expr, name, true, args, state)
            }
            // ---- гибридный SIMD-битборд Bits
            (Type::Bits, "with_bit" | "without_bit" | "flip_bit") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) && self.numeric(&arg_expr, &ty) {
                        self.unify(arg_expr.line, &Type::Int, &ty);
                    }
                }
                Type::Bits
            }
            (Type::Bits, "get" | "contains") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) && self.numeric(&arg_expr, &ty) {
                        self.unify(arg_expr.line, &Type::Int, &ty);
                    }
                }
                Type::Bool
            }
            (Type::Bits, "count") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Int
            }
            (Type::Bits, "any") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Bool
            }
            (Type::Bits, "overlaps") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        self.unify_at_expr(arg_expr.line, &arg_expr, &Type::Bits, &ty);
                    }
                }
                Type::Bool
            }
            (Type::Bits, "invert") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) && self.numeric(&arg_expr, &ty) {
                        self.unify(arg_expr.line, &Type::Int, &ty);
                    }
                }
                Type::Bits
            }
            (Type::Bits, "first" | "last") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Opt(Box::new(Type::Int))
            }
            (Type::Bits, "bits") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::Int)
            }
            (Type::Bits, "max_at" | "min_at" | "sum_at") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if !self.unchecked(&arg_expr, &ty) {
                        self.unify_at_expr(arg_expr.line, &arg_expr, &list(Type::Int), &ty);
                    }
                }
                Type::Int
            }
            // ---- индекс точек
            (Type::RectIndex, "any" | "count") => {
                if self.arity(line, name, args, 1..=2, &["border"]) {
                    let pos_count = args.iter().filter(|a| a.name.is_none()).count();
                    if pos_count == 1 {
                        let (r_expr, r_ty) = self.arg(scope, args, 0, state);
                        if !self.unchecked(&r_expr, &r_ty) {
                            self.unify_at_expr(r_expr.line, &r_expr, &Type::AABox(2), &r_ty);
                        }
                    } else {
                        let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                        let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                        self.expect_point(a_expr.line, &a_expr, &a_ty);
                        self.expect_point(b_expr.line, &b_expr, &b_ty);
                    }
                    self.bool_option(scope, args, "border", state);
                }
                if name == "any" { Type::Bool } else { Type::Int }
            }
            (
                other @ (Type::AABox(_)
                | Type::Segment(_)
                | Type::Ray(_)
                | Type::Line(_)
                | Type::Ball(_)),
                _,
            ) => self.geom_method(scope, expr, other, name, args, state),
            // ---- множества
            (Type::Set(item), "add" | "discard" | "remove") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    let ok = if name == "add" {
                        self.check_collection_item(line, &arg_expr, &ty)
                    } else {
                        !self.unchecked(&arg_expr, &ty)
                    };
                    if ok {
                        if name == "add" {
                            self.record_fn_tier_check(line, item, &ty, &arg_expr);
                        }
                        let src = self.unwrap_fnptr_source(&ty);
                        self.unify(line, item, &src);
                        if name == "add" {
                            self.key_sites.push((line, (**item).clone()));
                        }
                    }
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            // ---- Result<T, E>
            (Type::Result(ok, err), "is_ok" | "is_err") => {
                self.arity(line, name, args, 0..=0, &[]);
                let _ = (ok, err);
                Type::Bool
            }
            (Type::Result(ok, _), "unwrap") => {
                self.arity(line, name, args, 0..=0, &[]);
                (**ok).clone()
            }
            (Type::Result(ok, _), "unwrap_or") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (def_expr, def_ty) = self.arg(scope, args, 0, state);
                    self.record_fn_tier_check(line, ok, &def_ty, &def_expr);
                    if matches!(self.table.resolve(ok), Type::Var(_))
                        || !self.check_explicit_optional(
                            &def_expr,
                            Some(&def_expr),
                            ok,
                            &def_ty,
                            false,
                        )
                    {
                        self.unify_to_expected(line, &def_expr, ok, &def_ty);
                    }
                }
                (**ok).clone()
            }
            (Type::Result(ok, _), "expect") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (msg_expr, msg_ty) = self.arg(scope, args, 0, state);
                    self.expect_str(msg_expr.line, &msg_expr, &msg_ty);
                }
                (**ok).clone()
            }
            (Type::Result(ok, _), "ok") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Opt(ok.clone())
            }
            (Type::Result(_, err), "err") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Opt(err.clone())
            }
            // ---- Bytes, Slice, Array
            (Type::Bytes, "len") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Usize
            }
            (Type::Bytes, "is_empty") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Bool
            }
            (Type::Bytes, "as_slice" | "as_bytes") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Slice {
                    elem: Box::new(Type::U8),
                    mutable: false,
                }
            }
            (Type::Bytes, "append" | "push") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.unify_at_expr(line, &a_expr, &Type::U8, &a_ty);
                }
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::Bytes, "clear") => {
                self.arity(line, name, args, 0..=0, &[]);
                self.mark_mutated(scope, recv);
                Type::Unit
            }
            (Type::Bytes, "to_list") => {
                self.arity(line, name, args, 0..=0, &[]);
                list(Type::U8)
            }
            (Type::Bytes, "to_str" | "decode") => {
                self.arity(line, name, args, 0..=0, &[]);
                Type::Str
            }
            (Type::Bytes, "get") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&a_expr, &a_ty);
                }
                Type::Opt(Box::new(Type::U8))
            }
            (Type::Bytes, "split_at_checked") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&a_expr, &a_ty);
                }
                let half = Type::Slice {
                    elem: Box::new(Type::U8),
                    mutable: false,
                };
                Type::Opt(Box::new(Type::Tuple(vec![half.clone(), half])))
            }
            (Type::Slice { elem, .. } | Type::Array { elem, .. }, "len") => {
                self.arity(line, name, args, 0..=0, &[]);
                let _ = elem;
                Type::Usize
            }
            (Type::Slice { elem, .. } | Type::Array { elem, .. }, "is_empty") => {
                self.arity(line, name, args, 0..=0, &[]);
                let _ = elem;
                Type::Bool
            }
            (Type::Slice { elem, .. } | Type::Array { elem, .. }, "get") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&a_expr, &a_ty);
                }
                Type::Opt(elem.clone())
            }
            (Type::Slice { elem, .. } | Type::Array { elem, .. }, "split_at_checked") => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.integer_index(&a_expr, &a_ty);
                }
                let half = Type::Slice {
                    elem: elem.clone(),
                    mutable: false,
                };
                Type::Opt(Box::new(Type::Tuple(vec![half.clone(), half])))
            }
            // ---- Размерные и знаковые целые методы
            (int_ty, "div_trunc" | "rem_trunc") if int_ty.is_signed_int() => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.unify_at_expr(line, &a_expr, int_ty, &a_ty);
                }
                int_ty.clone()
            }
            (
                int_ty,
                "wrapping_add" | "wrapping_sub" | "wrapping_mul" | "saturating_add"
                | "saturating_sub" | "saturating_mul",
            ) if int_ty.is_int() => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.unify_at_expr(line, &a_expr, int_ty, &a_ty);
                }
                int_ty.clone()
            }
            (int_ty, "checked_add" | "checked_sub" | "checked_mul") if int_ty.is_int() => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    self.unify_at_expr(line, &a_expr, int_ty, &a_ty);
                }
                Type::Opt(Box::new(int_ty.clone()))
            }
            (
                Type::Struct {
                    id,
                    args: type_args,
                }
                | Type::Enum {
                    id,
                    args: type_args,
                },
                mname,
            ) => {
                let id = *id;
                let type_args = type_args.clone();
                self.call_impl_method(scope, expr, recv, id, &type_args, mname, args, state)
            }
            (Type::Ptr { mutable, inner }, mname) => {
                let mutable = *mutable;
                let inner = (**inner).clone();
                match mname {
                    "is_null" => {
                        self.arity(line, name, args, 0..=0, &[]);
                        Type::Bool
                    }
                    "add" | "sub" | "offset" | "wrapping_add" | "wrapping_sub" => {
                        if matches!(mname, "add" | "sub" | "offset") {
                            self.unsafe_calls.insert(expr.id);
                        }
                        if self.arity(line, name, args, 1..=1, &[]) {
                            let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                            self.integer_index(&a_expr, &a_ty);
                        }
                        Type::Ptr {
                            mutable,
                            inner: Box::new(inner),
                        }
                    }
                    "read" | "read_unaligned" | "read_volatile" => {
                        self.unsafe_calls.insert(expr.id);
                        self.arity(line, name, args, 0..=0, &[]);
                        inner
                    }
                    "write" | "write_unaligned" | "write_volatile" => {
                        self.unsafe_calls.insert(expr.id);
                        if !mutable {
                            self.error_expr(
                                expr,
                                format!(
                                    "нельзя записывать через константный указатель «*const T» с помощью `.{mname}(...)`"
                                ),
                            );
                        }
                        if self.arity(line, name, args, 1..=1, &[]) {
                            let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                            self.unify_at_expr(line, &a_expr, &inner, &a_ty);
                        }
                        Type::Unit
                    }
                    "cast" => {
                        self.arity(line, name, args, 0..=0, &[]);
                        Type::Ptr {
                            mutable,
                            inner: Box::new(self.table.fresh()),
                        }
                    }
                    "as_ref" => {
                        self.unsafe_calls.insert(expr.id);
                        self.arity(line, name, args, 0..=0, &[]);
                        Type::Opt(Box::new(inner))
                    }
                    _ => self.error_expr(expr, format!("у указателя нет метода «{mname}»")),
                }
            }
            (Type::NonNull(inner), mname) => {
                let inner = (**inner).clone();
                match mname {
                    "as_ptr" => {
                        self.arity(line, name, args, 0..=0, &[]);
                        Type::Ptr {
                            mutable: true,
                            inner: Box::new(inner),
                        }
                    }
                    "as_ref" | "as_mut" => {
                        self.unsafe_calls.insert(expr.id);
                        self.arity(line, name, args, 0..=0, &[]);
                        inner
                    }
                    "cast" => {
                        self.arity(line, name, args, 0..=0, &[]);
                        Type::NonNull(Box::new(self.table.fresh()))
                    }
                    _ => self.error_expr(expr, format!("у NonNull<T> нет метода «{mname}»")),
                }
            }
            (Type::CStr, mname) => match mname {
                "to_str" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Result(
                        Box::new(Type::StrSlice),
                        Box::new(Type::ForeignRust {
                            path: "core::str::Utf8Error".to_string(),
                            args: Vec::new(),
                            copy: true,
                            send_sync: true,
                        }),
                    )
                }
                "to_string_lossy" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Str
                }
                "as_ptr" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Ptr {
                        mutable: false,
                        inner: Box::new(Type::I8),
                    }
                }
                "to_bytes" | "to_bytes_with_nul" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Slice {
                        elem: Box::new(Type::U8),
                        mutable: false,
                    }
                }
                _ => self.error_expr(expr, format!("у CStr нет метода «{mname}»")),
            },
            (Type::CString, mname) => match mname {
                "as_ptr" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Ptr {
                        mutable: false,
                        inner: Box::new(Type::I8),
                    }
                }
                "into_raw" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::Ptr {
                        mutable: true,
                        inner: Box::new(Type::I8),
                    }
                }
                "as_c_str" => {
                    self.arity(line, name, args, 0..=0, &[]);
                    Type::CStr
                }
                _ => self.error_expr(expr, format!("у CString нет метода «{mname}»")),
            },
            (Type::ForeignRust { path, .. }, mname) => {
                let path = path.clone();
                for a in args {
                    self.expr(scope, &a.value, state);
                }
                if path == "serde_json::Value" {
                    match mname {
                        "as_str" => Type::Opt(Box::new(Type::StrSlice)),
                        "as_i64" => Type::Opt(Box::new(Type::Int)),
                        "as_u64" => Type::Opt(Box::new(Type::U64)),
                        "as_f64" => Type::Opt(Box::new(Type::Float)),
                        "as_bool" => Type::Opt(Box::new(Type::Bool)),
                        "is_object" | "is_array" | "is_string" | "is_null" | "is_number"
                        | "is_boolean" => Type::Bool,
                        "to_string" => Type::Str,
                        "get" => Type::Opt(Box::new(Type::ForeignRust {
                            path: "serde_json::Value".to_string(),
                            args: Vec::new(),
                            copy: false,
                            send_sync: true,
                        })),
                        _ => self.table.fresh(),
                    }
                } else {
                    self.table.fresh()
                }
            }
            (Type::Var(_), _) => self.silent(),
            (Type::Error, _) => Type::Error,
            (other, method) => {
                let hint = suggest_method(other, method);
                self.error_expr(
                    expr,
                    format!("у {} нет метода «{method}»{hint}", owner_name(other)),
                )
            }
        }
    }

    // ---------------------------------------------------------------- встроенные функции

    /// Математическая функция от числа или от каждого элемента списка.
    // аргументы повторяют части синтаксической конструкции, которую проверяет функция
    #[allow(clippy::too_many_arguments)]
    fn math1(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        name: &str,
        args: &[Arg],
        state: &FlowState,
        scalar: Type,
        element: Type,
    ) -> Type {
        if !self.arity(expr.line, name, args, 1..=1, &[]) {
            return Type::Error;
        }
        let (arg_expr, ty) = self.arg(scope, args, 0, state);
        if self.unchecked(&arg_expr, &ty) {
            return Type::Error;
        }
        match self.resolved_fresh(expr.line, &ty, Some(&arg_expr)) {
            Type::Never => Type::Never,
            t if t.is_numeric() => {
                if scalar == Type::Int && t.is_int() {
                    t
                } else {
                    scalar
                }
            }
            Type::Var(_) => scalar,
            Type::List(item) => {
                if !self.numeric_element(expr.line, &item) {
                    return Type::Error;
                }
                self.need_element(expr.line, &item, name);
                list(element)
            }
            Type::Set(item) => {
                if !self.numeric_element(expr.line, &item) {
                    return Type::Error;
                }
                self.need_element(expr.line, &item, name);
                if element == Type::Int {
                    Type::Set(Box::new(element))
                } else {
                    list(element)
                }
            }
            Type::Error => Type::Error,
            other => self.error(
                expr.line,
                format!(
                    "«{name}» ожидает число или список чисел, а это {}",
                    self.type_name(&other)
                ),
            ),
        }
    }

    /// Встроенные функции над наборами; `None` — такой функции здесь нет.
    #[allow(clippy::too_many_lines)]
    pub(super) fn collection_builtin(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        name: &str,
        args: &[Arg],
        state: &FlowState,
    ) -> Option<Type> {
        let line = expr.line;
        Some(match name {
            "len" => {
                let [arg] = args else {
                    self.arity(line, name, args, 1..=1, &[]);
                    return Some(Type::Error);
                };
                let ty = self.expr(scope, &arg.value, state);
                if self.unchecked(&arg.value, &ty) {
                    Type::Error
                } else {
                    match self.resolved_fresh(line, &ty, Some(&arg.value)) {
                        Type::List(_)
                        | Type::Str
                        | Type::Dict(..)
                        | Type::Set(_)
                        | Type::Grid
                        | Type::RectIndex
                        | Type::Bits
                        | Type::AABox(_) => Type::Int,
                        Type::Var(_) => self.silent(),
                        Type::Never => Type::Never,
                        Type::Error => Type::Error,
                        other => self.error(line, format!("в len(…) ожидается список, строка, словарь, множество, сетка или RectIndex, а это {}", self.type_name(&other))),
                    }
                }
            }
            "sum" => {
                let (_, item) = self.element_arg(line, name, args, state, scope);
                match item {
                    None => Type::Error,
                    Some(Type::Never) => Type::Never,
                    Some(item) => {
                        let result = self.table.fresh();
                        let kind = self.table.resolve(&item);
                        if matches!(kind, Type::Bool) {
                            self.unify(line, &result, &Type::Int);
                        } else if self.numeric_element(line, &item) {
                            self.unify(line, &result, &item);
                        }
                        result
                    }
                }
            }
            "prod" => {
                let (_, item) = self.element_arg(line, name, args, state, scope);
                match item {
                    None => Type::Error,
                    Some(Type::Never) => Type::Never,
                    Some(item) => {
                        let result = self.table.fresh();
                        if self.numeric_element(line, &item) {
                            self.unify(line, &result, &item);
                        }
                        result
                    }
                }
            }
            "mean" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) if self.numeric_element(line, &item) => Type::Float,
                _ => Type::Error,
            },
            "median" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) if self.numeric_element(line, &item) => item,
                _ => Type::Error,
            },
            "cumsum" | "diff" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) if self.numeric_element(line, &item) => list(item),
                _ => Type::Error,
            },
            "find" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    match self.list_element(line, name, &arg_expr, &ty) {
                        Some(item) => {
                            self.unify(line, &Type::Bool, &item);
                            list(Type::Int)
                        }
                        None => Type::Error,
                    }
                }
            }
            "all" | "any" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    self.unify(line, &Type::Bool, &item);
                    Type::Bool
                }
                None => Type::Error,
            },
            "sorted" | "sorted!" => {
                if !self.arity(line, name, args, 1..=1, &["key", "reverse", "first"]) {
                    Type::Error
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    let elem = if name == "sorted!" {
                        self.list_element(line, name, &arg_expr, &ty)
                    } else {
                        self.seq_element(line, name, &arg_expr, &ty)
                    };
                    match elem {
                        Some(item) => {
                            self.sort_options(line, scope, args, &item, state);
                            if let Some(first_arg) =
                                args.iter().find(|arg| arg.name.as_deref() == Some("first"))
                            {
                                let first_ty = self.expr(scope, &first_arg.value, state);
                                self.expect_int(first_arg.value.line, &first_arg.value, &first_ty);
                            }
                            if name == "sorted!" {
                                self.mark_mutated(scope, &arg_expr);
                                Type::Unit
                            } else {
                                list(item)
                            }
                        }
                        None => Type::Error,
                    }
                }
            }
            "reversed" => {
                let [arg] = args else {
                    self.arity(line, name, args, 1..=1, &[]);
                    return Some(Type::Error);
                };
                let ty = self.expr(scope, &arg.value, state);
                if self.unchecked(&arg.value, &ty) {
                    Type::Error
                } else {
                    match self.resolved_fresh(line, &ty, Some(&arg.value)) {
                        Type::List(item) | Type::Set(item) => {
                            self.need_element(line, &item, name);
                            list(*item)
                        }
                        Type::Str => Type::Str,
                        Type::Var(_) => self.silent(),
                        Type::Never => Type::Never,
                        Type::Error => Type::Error,
                        other => self.error(
                            line,
                            format!(
                                "в reversed(…) ожидается список, множество или строка, а это {}",
                                self.type_name(&other)
                            ),
                        ),
                    }
                }
            }
            "repeat_to" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (seq_expr, seq_ty) = self.arg(scope, args, 0, state);
                    let (n_expr, n_ty) = self.arg(scope, args, 1, state);
                    self.expect_int(n_expr.line, &n_expr, &n_ty);
                    if self.unchecked(&seq_expr, &seq_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &seq_ty, Some(&seq_expr)) {
                            Type::List(item) => {
                                self.need_element(line, &item, name);
                                list(*item)
                            }
                            Type::Str => Type::Str,
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в {name}(…) ожидается список или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "period_len" => {
                if !self.arity(line, name, args, 1..=1, &["wild"]) {
                    Type::Error
                } else {
                    let (seq_expr, seq_ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&seq_expr, &seq_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &seq_ty, Some(&seq_expr)) {
                            Type::List(item) => {
                                self.need_element(line, &item, name);
                                self.eq_sites.push((line, (*item).clone()));
                                self.item_option(scope, args, "wild", &item, state);
                                Type::Int
                            }
                            Type::Str => {
                                self.char_option(scope, args, "wild", state);
                                Type::Int
                            }
                            Type::Var(_) => {
                                if let Some(arg) =
                                    args.iter().find(|arg| arg.name.as_deref() == Some("wild"))
                                {
                                    let _ = self.expr(scope, &arg.value, state);
                                }
                                Type::Int
                            }
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в {name}(…) ожидается список или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "period" => {
                if !self.arity(line, name, args, 1..=1, &["wild", "fill"]) {
                    Type::Error
                } else {
                    let (seq_expr, seq_ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&seq_expr, &seq_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &seq_ty, Some(&seq_expr)) {
                            Type::List(item) => {
                                self.need_element(line, &item, name);
                                self.eq_sites.push((line, (*item).clone()));
                                self.item_option(scope, args, "wild", &item, state);
                                self.item_option(scope, args, "fill", &item, state);
                                list(*item)
                            }
                            Type::Str => {
                                self.char_option(scope, args, "wild", state);
                                self.char_option(scope, args, "fill", state);
                                Type::Str
                            }
                            Type::Var(_) => {
                                for opt_name in ["wild", "fill"] {
                                    if let Some(arg) = args
                                        .iter()
                                        .find(|arg| arg.name.as_deref() == Some(opt_name))
                                    {
                                        let _ = self.expr(scope, &arg.value, state);
                                    }
                                }
                                self.silent()
                            }
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в {name}(…) ожидается список или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "rotate" | "roll" | "rotate!" | "roll!" => {
                if !self.arity(line, name, args, 2..=2, &["dir"]) {
                    Type::Error
                } else {
                    let (seq_expr, seq_ty) = self.arg(scope, args, 0, state);
                    let (k_expr, k_ty) = self.arg(scope, args, 1, state);
                    self.expect_int(k_expr.line, &k_expr, &k_ty);
                    self.dir_option(scope, args, state);
                    if self.unchecked(&seq_expr, &seq_ty) {
                        Type::Error
                    } else {
                        let resolved = self.resolved_fresh(line, &seq_ty, Some(&seq_expr));
                        if name.ends_with('!') {
                            self.mark_mutated(scope, &seq_expr);
                        }
                        match resolved {
                            Type::List(item) => {
                                self.need_element(line, &item, name);
                                if name.ends_with('!') {
                                    Type::Unit
                                } else {
                                    list(*item)
                                }
                            }
                            Type::Str => {
                                if name.ends_with('!') {
                                    Type::Unit
                                } else {
                                    Type::Str
                                }
                            }
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в {name}(…) ожидается список или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "rotate_to" | "roll_to" | "rotate_to!" | "roll_to!" => {
                if !self.arity(line, name, args, 2..=2, &["dir"]) {
                    Type::Error
                } else {
                    let (seq_expr, seq_ty) = self.arg(scope, args, 0, state);
                    let (val_expr, val_ty) = self.arg(scope, args, 1, state);
                    self.dir_option(scope, args, state);
                    if self.unchecked(&seq_expr, &seq_ty) {
                        Type::Error
                    } else {
                        let resolved = self.resolved_fresh(line, &seq_ty, Some(&seq_expr));
                        if name.ends_with('!') {
                            self.mark_mutated(scope, &seq_expr);
                        }
                        match resolved {
                            Type::List(item) => {
                                self.eq_sites.push((line, (*item).clone()));
                                if !self.unchecked(&val_expr, &val_ty) {
                                    self.unify(line, &item, &val_ty);
                                }
                                if name.ends_with('!') {
                                    Type::Int
                                } else {
                                    Type::Tuple(vec![list(*item), Type::Int])
                                }
                            }
                            Type::Str => {
                                self.expect_char(val_expr.line, &val_expr, &val_ty);
                                if name.ends_with('!') {
                                    Type::Int
                                } else {
                                    Type::Tuple(vec![Type::Str, Type::Int])
                                }
                            }
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в {name}(…) ожидается список или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "zip" => {
                if !self.arity(line, name, args, 2..=4, &[]) {
                    Type::Error
                } else {
                    let mut items = Vec::new();
                    for arg in args {
                        let ty = self.expr(scope, &arg.value, state);
                        match self.seq_element(line, name, &arg.value, &ty) {
                            Some(item) => items.push(item),
                            None => return Some(Type::Error),
                        }
                    }
                    list(Type::Tuple(items))
                }
            }
            "pairs" | "triples" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    let count = if name == "pairs" { 2 } else { 3 };
                    list(Type::Tuple(vec![item; count]))
                }
                None => Type::Error,
            },
            "count_by" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    self.key_sites.push((line, item.clone()));
                    Type::Dict(Box::new(item), Box::new(Type::Int))
                }
                None => Type::Error,
            },
            "group_by" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (list_expr, list_ty) = self.arg(scope, args, 0, state);
                    match self.seq_element(line, name, &list_expr, &list_ty) {
                        Some(item) => {
                            let func_expr = self.pos_arg(args, 1);
                            let key = self.table.fresh();
                            self.func_arg(scope, func_expr, vec![item.clone()], key.clone(), state);
                            self.key_sites.push((line, key.clone()));
                            Type::Dict(Box::new(key), Box::new(list(item)))
                        }
                        None => Type::Error,
                    }
                }
            }
            "unique" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    self.key_sites.push((line, item.clone()));
                    list(item)
                }
                None => Type::Error,
            },
            "transpose" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    match self.list_element(line, name, &arg_expr, &ty) {
                        Some(item) => {
                            let inner = self.table.fresh();
                            self.unify(line, &list(inner.clone()), &item);
                            self.need_element(line, &inner, name);
                            list(list(inner))
                        }
                        None => Type::Error,
                    }
                }
            }
            "flatten" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    let inner = match self.table.resolve(&item) {
                        Type::Set(sub) => *sub,
                        _ => {
                            let inner = self.table.fresh();
                            self.unify(line, &list(inner.clone()), &item);
                            inner
                        }
                    };
                    self.need_element(line, &inner, name);
                    list(inner)
                }
                None => Type::Error,
            },
            "repeat" => {
                // repeat(x, n) — список из n копий; repeat(x, step, n) — применить step n раз
                if args.iter().filter(|arg| arg.name.is_none()).count() == 3 {
                    if !self.arity(line, name, args, 3..=3, &[]) {
                        Type::Error
                    } else {
                        let (start, start_ty) = self.arg(scope, args, 0, state);
                        let step = self.pos_arg(args, 1);
                        let (count, count_ty) = self.arg(scope, args, 2, state);
                        let node = self.table.fresh();
                        self.unify(start.line, &node, &start_ty);
                        self.func_arg(scope, step, vec![node.clone()], node.clone(), state);
                        self.integer_index(&count, &count_ty);
                        node
                    }
                } else if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (value_expr, value) = self.arg(scope, args, 0, state);
                    let (count_expr, count) = self.arg(scope, args, 1, state);
                    let value_ok = self.check_collection_item(line, &value_expr, &value);
                    let count_ok = !self.unchecked(&count_expr, &count)
                        && self.integer_index(&count_expr, &count);
                    if value_ok && count_ok {
                        list(value)
                    } else {
                        Type::Error
                    }
                }
            }
            "set" => {
                if !self.arity(line, name, args, 0..=1, &[]) {
                    Type::Error
                } else if args.is_empty() {
                    let item = self.table.fresh();
                    self.key_sites.push((line, item.clone()));
                    Type::Set(Box::new(item))
                } else {
                    match self.element_arg(line, name, args, state, scope).1 {
                        Some(item) => {
                            self.key_sites.push((line, item.clone()));
                            Type::Set(Box::new(item))
                        }
                        None => Type::Error,
                    }
                }
            }
            "list" => {
                if !self.arity(line, name, args, 0..=1, &[]) {
                    Type::Error
                } else if args.is_empty() {
                    list(self.table.fresh())
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&arg_expr, &ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                            Type::List(item) | Type::Set(item) => {
                                self.need_element(line, &item, name);
                                list(*item)
                            }
                            Type::Str => list(Type::Char),
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "в list(…) ожидается список, множество или строка, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "Grid" => {
                // сетка из списка строк или из целого текста
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&arg_expr, &ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                            Type::Str => Type::Grid,
                            Type::List(item) => {
                                self.unify(line, &item, &Type::Str);
                                Type::Grid
                            }
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "Grid(…) строится из списка строк или из целого текста, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "Bits" => {
                if !self.arity(line, name, args, 0..=1, &[]) {
                    Type::Error
                } else if args.is_empty() {
                    Type::Bits
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&arg_expr, &ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                            Type::List(item) | Type::Set(item) => {
                                self.unify(arg_expr.line, &Type::Int, &item);
                                Type::Bits
                            }
                            Type::Var(_) => Type::Bits,
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "Bits(…) строится без аргументов или из списка/множества целых индексов, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "RectIndex" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&arg_expr, &ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &ty, Some(&arg_expr)) {
                            Type::List(item) | Type::Set(item) => {
                                self.unify(arg_expr.line, &point(), &item);
                                Type::RectIndex
                            }
                            Type::Var(_) => Type::RectIndex,
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "RectIndex(…) строится из списка или множества точек (x, y), а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "in_rect" | "count_in_rect" => {
                let result = if name == "in_rect" {
                    Type::Bool
                } else {
                    Type::Int
                };
                if !self.arity(line, name, args, 2..=3, &["border"]) {
                    Type::Error
                } else {
                    let pos_count = args.iter().filter(|a| a.name.is_none()).count();
                    let (target, target_ty) = self.arg(scope, args, 0, state);
                    if pos_count == 2 {
                        let (r_expr, r_ty) = self.arg(scope, args, 1, state);
                        if !self.unchecked(&r_expr, &r_ty) {
                            self.unify_at_expr(r_expr.line, &r_expr, &Type::AABox(2), &r_ty);
                        }
                    } else {
                        let (a_expr, a_ty) = self.arg(scope, args, 1, state);
                        let (b_expr, b_ty) = self.arg(scope, args, 2, state);
                        self.expect_point(a_expr.line, &a_expr, &a_ty);
                        self.expect_point(b_expr.line, &b_expr, &b_ty);
                    }
                    self.bool_option(scope, args, "border", state);
                    if self.unchecked(&target, &target_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &target_ty, Some(&target)) {
                            Type::Tuple(_) => {
                                self.expect_point(target.line, &target, &target_ty);
                                result
                            }
                            Type::List(item) | Type::Set(item) => {
                                self.unify(target.line, &point(), &item);
                                result
                            }
                            Type::RectIndex | Type::Var(_) => result,
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                target.line,
                                format!(
                                    "«{name}» ожидает точку (x, y), список/множество точек или RectIndex, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "bfs" | "dijkstra" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let step = self.pos_arg(args, 1);
                    let node = self.table.fresh();
                    self.unify(start.line, &node, &start_ty);
                    self.key_sites.push((line, node.clone()));
                    let edge = if name == "bfs" {
                        node.clone()
                    } else {
                        Type::Tuple(vec![node.clone(), Type::Int])
                    };
                    self.func_arg(scope, step, vec![node.clone()], list(edge), state);
                    Type::Dict(Box::new(node), Box::new(Type::Int))
                }
            }
            "dfs" | "components" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (first, first_ty) = self.arg(scope, args, 0, state);
                    let step = self.pos_arg(args, 1);
                    let node = self.table.fresh();
                    let first_ty = self.resolved_fresh(line, &first_ty, Some(&first));
                    if name == "components" {
                        self.unify(first.line, &first_ty, &list(node.clone()));
                        self.need_element(line, &node, name);
                    } else {
                        self.unify(first.line, &node, &first_ty);
                    }
                    self.key_sites.push((line, node.clone()));
                    self.func_arg(scope, step, vec![node.clone()], list(node.clone()), state);
                    if name == "dfs" {
                        list(node)
                    } else {
                        list(list(node))
                    }
                }
            }
            "path" => {
                let vis_glob = self
                    .module_envs
                    .get(&Self::env_id_for_scope(scope))
                    .is_some_and(|e| e.vis_glob);
                let display = if vis_glob {
                    "path (прелюдия AoC)"
                } else {
                    name
                };
                if !self.arity(line, display, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let goal = self.pos_arg(args, 1);
                    let step = self.pos_arg(args, 2);
                    let node = self.table.fresh();
                    if !self.unchecked(&start, &start_ty) {
                        self.unify(start.line, &node, &start_ty);
                    }
                    self.goal_arg(scope, goal, &node, state);
                    self.key_sites.push((line, node.clone()));
                    self.func_arg(scope, step, vec![node.clone()], list(node.clone()), state);
                    Type::Opt(Box::new(list(node)))
                }
            }
            "bfs_multi" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (starts, starts_ty) = self.arg(scope, args, 0, state);
                    let step = self.pos_arg(args, 1);
                    if let Some(node) = self.seq_element(line, name, &starts, &starts_ty) {
                        self.key_sites.push((line, node.clone()));
                        self.func_arg(scope, step, vec![node.clone()], list(node.clone()), state);
                        Type::Dict(Box::new(node), Box::new(Type::Int))
                    } else {
                        Type::Error
                    }
                }
            }
            "dijkstra_path" | "dijkstra_best" => {
                if !self.arity(line, name, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let goal = self.pos_arg(args, 1);
                    let step = self.pos_arg(args, 2);
                    let node = self.table.fresh();
                    if !self.unchecked(&start, &start_ty) {
                        self.unify(start.line, &node, &start_ty);
                    }
                    self.goal_arg(scope, goal, &node, state);
                    self.key_sites.push((line, node.clone()));
                    self.func_arg(
                        scope,
                        step,
                        vec![node.clone()],
                        list(Type::Tuple(vec![node.clone(), Type::Int])),
                        state,
                    );
                    let payload = if name == "dijkstra_path" {
                        list(node)
                    } else {
                        Type::Set(Box::new(node))
                    };
                    Type::Opt(Box::new(Type::Tuple(vec![Type::Int, payload])))
                }
            }
            "astar" => {
                if !self.arity(line, name, args, 4..=4, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let goal = self.pos_arg(args, 1);
                    let step = self.pos_arg(args, 2);
                    let heur = self.pos_arg(args, 3);
                    let node = self.table.fresh();
                    if !self.unchecked(&start, &start_ty) {
                        self.unify(start.line, &node, &start_ty);
                    }
                    self.goal_arg(scope, goal, &node, state);
                    self.key_sites.push((line, node.clone()));
                    self.func_arg(
                        scope,
                        step,
                        vec![node.clone()],
                        list(Type::Tuple(vec![node.clone(), Type::Int])),
                        state,
                    );
                    self.func_arg(scope, heur, vec![node.clone()], Type::Int, state);
                    Type::Opt(Box::new(Type::Tuple(vec![Type::Int, list(node)])))
                }
            }
            "graph" | "digraph" => {
                let vis_glob = self
                    .module_envs
                    .get(&Self::env_id_for_scope(scope))
                    .is_some_and(|e| e.vis_glob);
                let display = if name == "graph" && vis_glob {
                    "graph (прелюдия AoC)"
                } else {
                    name
                };
                if !self.arity(line, display, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (edges, edges_ty) = self.arg(scope, args, 0, state);
                    if let Some(edge) = self.seq_element(line, display, &edges, &edges_ty) {
                        let v = self.table.fresh();
                        self.unify(edges.line, &edge, &Type::Tuple(vec![v.clone(), v.clone()]));
                        self.need_element(line, &v, display);
                        self.key_sites.push((line, v.clone()));
                        Type::Dict(Box::new(v.clone()), Box::new(list(v)))
                    } else {
                        Type::Error
                    }
                }
            }
            "wgraph" | "wdigraph" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (edges, edges_ty) = self.arg(scope, args, 0, state);
                    if let Some(edge) = self.seq_element(line, name, &edges, &edges_ty) {
                        let v = self.table.fresh();
                        self.unify(
                            edges.line,
                            &edge,
                            &Type::Tuple(vec![v.clone(), v.clone(), Type::Int]),
                        );
                        self.need_element(line, &v, name);
                        self.key_sites.push((line, v.clone()));
                        Type::Dict(
                            Box::new(v.clone()),
                            Box::new(list(Type::Tuple(vec![v, Type::Int]))),
                        )
                    } else {
                        Type::Error
                    }
                }
            }
            "count_paths" => {
                if !self.arity(line, name, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let (goal, goal_ty) = self.arg(scope, args, 1, state);
                    let step = self.pos_arg(args, 2);
                    let node = self.table.fresh();
                    if !self.unchecked(&start, &start_ty) {
                        self.unify(start.line, &node, &start_ty);
                    }
                    if !self.unchecked(&goal, &goal_ty) {
                        self.unify(goal.line, &node, &goal_ty);
                    }
                    self.key_sites.push((line, node.clone()));
                    self.func_arg(scope, step, vec![node.clone()], list(node), state);
                    Type::Int
                }
            }
            "max_clique" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (adj, adj_ty) = self.arg(scope, args, 0, state);
                    if self.unchecked(&adj, &adj_ty) {
                        Type::Error
                    } else {
                        let v = self.table.fresh();
                        self.unify(
                            adj.line,
                            &adj_ty,
                            &Type::Dict(Box::new(v.clone()), Box::new(list(v.clone()))),
                        );
                        self.need_element(line, &v, name);
                        self.key_sites.push((line, v.clone()));
                        list(v)
                    }
                }
            }
            "bsearch" => {
                if !self.arity(line, name, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    let (lo, lo_ty) = self.arg(scope, args, 0, state);
                    let (hi, hi_ty) = self.arg(scope, args, 1, state);
                    let pred = self.pos_arg(args, 2);
                    self.expect_int(lo.line, &lo, &lo_ty);
                    self.expect_int(hi.line, &hi, &hi_ty);
                    self.func_arg(scope, pred, vec![Type::Int], Type::Bool, state);
                    Type::Int
                }
            }
            "merge_intervals" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (ivs, ivs_ty) = self.arg(scope, args, 0, state);
                    if let Some(item) = self.seq_element(line, name, &ivs, &ivs_ty) {
                        self.unify(ivs.line, &point(), &item);
                        list(point())
                    } else {
                        Type::Error
                    }
                }
            }
            "subtract_intervals" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (from, from_ty) = self.arg(scope, args, 0, state);
                    let (what, what_ty) = self.arg(scope, args, 1, state);
                    let a = self.seq_element(line, name, &from, &from_ty);
                    let b = self.seq_element(line, name, &what, &what_ty);
                    if let (Some(ai), Some(bi)) = (a, b) {
                        self.unify(from.line, &point(), &ai);
                        self.unify(what.line, &point(), &bi);
                        list(point())
                    } else {
                        Type::Error
                    }
                }
            }
            "covered_len" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (ivs, ivs_ty) = self.arg(scope, args, 0, state);
                    if let Some(item) = self.seq_element(line, name, &ivs, &ivs_ty) {
                        self.unify(ivs.line, &point(), &item);
                        Type::Int
                    } else {
                        Type::Error
                    }
                }
            }
            "turn_left" | "turn_right" | "turn_back" => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (d, d_ty) = self.arg(scope, args, 0, state);
                    self.expect_point(d.line, &d, &d_ty);
                }
                point()
            }
            "manhattan" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a_expr, a_ty) = self.arg(scope, args, 0, state);
                    let (b_expr, b_ty) = self.arg(scope, args, 1, state);
                    if self.unchecked(&a_expr, &a_ty) || self.unchecked(&b_expr, &b_ty) {
                        Type::Error
                    } else {
                        let ak = self.resolved_fresh(line, &a_ty, Some(&a_expr));
                        let bk = self.resolved_fresh(line, &b_ty, Some(&b_expr));
                        match (&ak, &bk) {
                            (Type::Tuple(pa), Type::Tuple(pb))
                                if pa.len() == pb.len() && (pa.len() == 2 || pa.len() == 3) =>
                            {
                                for item in pa {
                                    self.unify(a_expr.line, &Type::Int, item);
                                }
                                for item in pb {
                                    self.unify(b_expr.line, &Type::Int, item);
                                }
                                Type::Int
                            }
                            (Type::Tuple(pa), Type::Var(_)) if pa.len() == 2 || pa.len() == 3 => {
                                for item in pa {
                                    self.unify(a_expr.line, &Type::Int, item);
                                }
                                let pt = Type::Tuple(vec![Type::Int; pa.len()]);
                                self.unify(b_expr.line, &b_ty, &pt);
                                Type::Int
                            }
                            (Type::Var(_), Type::Tuple(pb)) if pb.len() == 2 || pb.len() == 3 => {
                                for item in pb {
                                    self.unify(b_expr.line, &Type::Int, item);
                                }
                                let pt = Type::Tuple(vec![Type::Int; pb.len()]);
                                self.unify(a_expr.line, &a_ty, &pt);
                                Type::Int
                            }
                            (Type::Var(_), Type::Var(_)) => {
                                self.unify(line, &a_ty, &b_ty);
                                Type::Int
                            }
                            (Type::Never, _) | (_, Type::Never) => Type::Never,
                            (Type::Error, _) | (_, Type::Error) => Type::Error,
                            _ => self.error(
                                line,
                                "«manhattan» принимает две пары или две тройки целых чисел",
                            ),
                        }
                    }
                }
            }
            "permutations" => {
                if !self.arity(line, name, args, 1..=2, &[]) {
                    Type::Error
                } else {
                    let (xs, xs_ty) = self.arg(scope, args, 0, state);
                    if args.len() == 2 {
                        let (k, k_ty) = self.arg(scope, args, 1, state);
                        self.expect_int(k.line, &k, &k_ty);
                    }
                    match self.seq_element(line, name, &xs, &xs_ty) {
                        Some(item) => {
                            self.need_element(line, &item, name);
                            list(list(item))
                        }
                        None => Type::Error,
                    }
                }
            }
            "combinations" | "comb_rep" | "choices" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (xs, xs_ty) = self.arg(scope, args, 0, state);
                    let (k, k_ty) = self.arg(scope, args, 1, state);
                    self.expect_int(k.line, &k, &k_ty);
                    match self.seq_element(line, name, &xs, &xs_ty) {
                        Some(item) => {
                            self.need_element(line, &item, name);
                            list(list(item))
                        }
                        None => Type::Error,
                    }
                }
            }
            "product" => {
                if !self.arity(line, name, args, 2..=3, &[]) {
                    Type::Error
                } else {
                    let mut items = Vec::new();
                    for arg in args {
                        let ty = self.expr(scope, &arg.value, state);
                        match self.seq_element(line, name, &arg.value, &ty) {
                            Some(item) => {
                                self.need_element(line, &item, name);
                                items.push(item);
                            }
                            None => return Some(Type::Error),
                        }
                    }
                    list(Type::Tuple(items))
                }
            }
            "subsets" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => list(list(item)),
                None => Type::Error,
            },
            "all_pairs" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => list(Type::Tuple(vec![item.clone(), item])),
                None => Type::Error,
            },
            "choose" => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    for index in 0..2 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_int(arg_expr.line, &arg_expr, &ty);
                    }
                }
                Type::Int
            }
            "factorial" | "isqrt" => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                Type::Int
            }
            "divisors" => {
                if self.arity(line, name, args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_int(arg_expr.line, &arg_expr, &ty);
                }
                list(Type::Int)
            }
            "mod_pow" => {
                if self.arity(line, name, args, 3..=3, &[]) {
                    for index in 0..3 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_int(arg_expr.line, &arg_expr, &ty);
                    }
                }
                Type::Int
            }
            "mod_inv" => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    for index in 0..2 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_int(arg_expr.line, &arg_expr, &ty);
                    }
                }
                Type::Opt(Box::new(Type::Int))
            }
            "digits" => {
                if self.arity(line, name, args, 1..=2, &[]) {
                    for index in 0..args.len() {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_int(arg_expr.line, &arg_expr, &ty);
                    }
                }
                list(Type::Int)
            }
            "from_digits" => {
                if self.arity(line, name, args, 1..=2, &[]) {
                    let (ds, ds_ty) = self.arg(scope, args, 0, state);
                    if let Some(item) = self.list_element(line, name, &ds, &ds_ty) {
                        self.unify(ds.line, &Type::Int, &item);
                    }
                    if args.len() == 2 {
                        let (base, base_ty) = self.arg(scope, args, 1, state);
                        self.expect_int(base.line, &base, &base_ty);
                    }
                }
                Type::Int
            }
            "divmod" => {
                if self.arity(line, name, args, 2..=2, &[]) {
                    for index in 0..2 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.expect_int(arg_expr.line, &arg_expr, &ty);
                    }
                }
                point()
            }
            "clamp" => {
                if !self.arity(line, name, args, 3..=3, &[]) {
                    Type::Error
                } else {
                    let mut ok = true;
                    let res = self.table.fresh();
                    for index in 0..3 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        if !self.numeric(&arg_expr, &ty) {
                            ok = false;
                        } else {
                            self.unify(arg_expr.line, &res, &ty);
                        }
                    }
                    if ok { res } else { Type::Error }
                }
            }
            "shoelace" | "shoelace2" => {
                if !self.arity(line, name, args, 1..=1, &[]) {
                    Type::Error
                } else {
                    let (pts, pts_ty) = self.arg(scope, args, 0, state);
                    if let Some(item) = self.list_element(line, name, &pts, &pts_ty) {
                        self.unify(pts.line, &point(), &item);
                        if name == "shoelace" {
                            Type::Float
                        } else {
                            Type::Int
                        }
                    } else {
                        Type::Error
                    }
                }
            }
            "windows" | "chunks" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (xs, xs_ty) = self.arg(scope, args, 0, state);
                    let (k, k_ty) = self.arg(scope, args, 1, state);
                    self.expect_int(k.line, &k, &k_ty);
                    match self.seq_element(line, name, &xs, &xs_ty) {
                        Some(item) => {
                            self.need_element(line, &item, name);
                            list(list(item))
                        }
                        None => Type::Error,
                    }
                }
            }
            "take" | "drop" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (xs, xs_ty) = self.arg(scope, args, 0, state);
                    let (n, n_ty) = self.arg(scope, args, 1, state);
                    self.expect_int(n.line, &n, &n_ty);
                    match self.seq_element(line, name, &xs, &xs_ty) {
                        Some(item) => {
                            self.need_element(line, &item, name);
                            list(item)
                        }
                        None => Type::Error,
                    }
                }
            }
            "enumerate" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => list(Type::Tuple(vec![Type::Int, item])),
                None => Type::Error,
            },
            "rle" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    self.eq_sites.push((line, item.clone()));
                    list(Type::Tuple(vec![item, Type::Int]))
                }
                None => Type::Error,
            },
            "count" => {
                if !self.arity(line, name, args, 1..=2, &[]) {
                    Type::Error
                } else if args.len() == 1 {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    if let Some(item) = self.seq_element(line, name, &arg_expr, &ty) {
                        self.need_element(line, &item, name);
                        self.unify(line, &Type::Bool, &item);
                    }
                    Type::Int
                } else {
                    let (xs, xs_ty) = self.arg(scope, args, 0, state);
                    let pred = self.pos_arg(args, 1);
                    if let Some(item) = self.seq_element(line, name, &xs, &xs_ty) {
                        self.func_arg(scope, pred, vec![item], Type::Bool, state);
                    }
                    Type::Int
                }
            }
            "most_common" | "least_common" => {
                if !self.arity(line, name, args, 1..=2, &[]) {
                    Type::Error
                } else {
                    let (src, src_ty) = self.arg(scope, args, 0, state);
                    if args.len() == 2 {
                        let (n, n_ty) = self.arg(scope, args, 1, state);
                        self.expect_int(n.line, &n, &n_ty);
                    }
                    if self.unchecked(&src, &src_ty) {
                        Type::Error
                    } else {
                        match self.resolved_fresh(line, &src_ty, Some(&src)) {
                            Type::List(item) | Type::Set(item) => {
                                self.need_element(line, &item, name);
                                self.key_sites.push((line, (*item).clone()));
                                list(Type::Tuple(vec![*item, Type::Int]))
                            }
                            Type::Dict(key, val) => {
                                self.unify(line, &val, &Type::Int);
                                self.key_sites.push((line, (*key).clone()));
                                list(Type::Tuple(vec![*key, Type::Int]))
                            }
                            Type::Var(_) => self.silent(),
                            Type::Never => Type::Never,
                            Type::Error => Type::Error,
                            other => self.error(
                                line,
                                format!(
                                    "«{name}» ожидает список или словарь счётчиков, а это {}",
                                    self.type_name(&other)
                                ),
                            ),
                        }
                    }
                }
            }
            "toposort" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (nodes, nodes_ty) = self.arg(scope, args, 0, state);
                    let (edges, edges_ty) = self.arg(scope, args, 1, state);
                    let node = self.table.fresh();
                    self.unify(nodes.line, &nodes_ty, &list(node.clone()));
                    self.unify(
                        edges.line,
                        &edges_ty,
                        &Type::Dict(Box::new(node.clone()), Box::new(list(node.clone()))),
                    );
                    self.need_element(line, &node, name);
                    self.key_sites.push((line, node.clone()));
                    Type::Opt(Box::new(list(node)))
                }
            }
            "fixpoint" | "cycle" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (start, start_ty) = self.arg(scope, args, 0, state);
                    let step = self.pos_arg(args, 1);
                    let node = self.table.fresh();
                    self.unify(start.line, &node, &start_ty);
                    if name == "fixpoint" {
                        self.eq_sites.push((line, node.clone()));
                    } else {
                        self.cmp_sites.push((line, node.clone()));
                    }
                    self.func_arg(scope, step, vec![node.clone()], node.clone(), state);
                    if name == "fixpoint" {
                        Type::Tuple(vec![node, Type::Int])
                    } else {
                        Type::Tuple(vec![Type::Int, Type::Int])
                    }
                }
            }
            "crt" => {
                if !self.arity(line, name, args, 4..=4, &[]) {
                    Type::Error
                } else {
                    for position in 0..4 {
                        let (arg_expr, ty) = self.arg(scope, args, position, state);
                        self.integer_index(&arg_expr, &ty);
                    }
                    Type::Opt(Box::new(Type::Tuple(vec![Type::Int, Type::Int])))
                }
            }
            "solve" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (a, a_ty) = self.arg(scope, args, 0, state);
                    let (b, b_ty) = self.arg(scope, args, 1, state);
                    let row = self.table.fresh();
                    let item = self.table.fresh();
                    self.unify(a.line, &a_ty, &list(row.clone()));
                    self.unify(a.line, &row, &list(item.clone()));
                    self.unify(b.line, &b_ty, &list(item.clone()));
                    self.need_element(line, &item, name);
                    if self.solve_numeric_element(line, &item) {
                        Type::Opt(Box::new(list(Type::Float)))
                    } else {
                        Type::Error
                    }
                }
            }
            "extrapolate" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    let (ys, ys_ty) = self.arg(scope, args, 0, state);
                    let (x, x_ty) = self.arg(scope, args, 1, state);
                    let item = self.table.fresh();
                    self.unify(ys.line, &ys_ty, &list(item.clone()));
                    self.need_element(line, &item, name);
                    let ok = self.solve_numeric_element(line, &item)
                        & self.solve_numeric_element(x.line, &x_ty);
                    if ok { Type::Float } else { Type::Error }
                }
            }
            "sign" => self.math1(scope, expr, name, args, state, Type::Int, Type::Int),
            _ if crate::math::lookup(name).is_some() => {
                let f = crate::math::resolve(name, args.len()).unwrap();
                let result = if f.predicate { Type::Bool } else { Type::Float };
                if f.arity == 1 {
                    self.math1(scope, expr, name, args, state, result.clone(), result)
                } else if self.arity(line, name, args, f.arity..=f.arity, &[]) {
                    for i in 0..args.len() {
                        let (arg, ty) = self.arg(scope, args, i, state);
                        self.numeric_element(arg.line, &ty);
                    }
                    result
                } else {
                    Type::Error
                }
            }
            "sqrt" => self.math1(scope, expr, name, args, state, Type::Float, Type::Float),
            "floor" | "ceil" | "round" => {
                self.math1(scope, expr, name, args, state, Type::Int, Type::Int)
            }
            "gcd" => {
                if !self.arity(line, name, args, 2..=2, &[]) {
                    Type::Error
                } else {
                    for index in 0..2 {
                        let (arg_expr, ty) = self.arg(scope, args, index, state);
                        self.integer_index(&arg_expr, &ty);
                    }
                    Type::Int
                }
            }
            "lcm" => match self.element_arg(line, name, args, state, scope).1 {
                Some(item) => {
                    self.unify(line, &Type::Int, &item);
                    Type::Int
                }
                None => Type::Error,
            },
            _ => return self.geom_builtin(scope, expr, name, args, state),
        })
    }

    /// Запоминает, что встроенной функции понадобился тип элемента: если он не выяснится,
    /// в конце прохода сообщается об этом (например, `sum(xs)` для пустого списка).
    pub(super) fn need_element(&mut self, line: u32, item: &Type, function: &str) {
        self.element_uses
            .push((line, item.clone(), function.to_string()));
    }

    /// Единственный аргумент-список после проверки числа аргументов: выражение и тип элемента.
    fn element_arg(
        &mut self,
        line: u32,
        name: &str,
        args: &[Arg],
        state: &FlowState,
        scope: &Scope,
    ) -> (Expr, Option<Type>) {
        if !self.arity(line, name, args, 1..=1, &[]) {
            return (dummy_expr(), None);
        }
        let (arg_expr, ty) = self.arg(scope, args, 0, state);
        let item = self.seq_element(line, name, &arg_expr, &ty);
        (arg_expr, item)
    }
}

fn pat_covers_null(pat: &MatchPat) -> bool {
    match pat {
        MatchPat::Null | MatchPat::Wild => true,
        MatchPat::Or(alts) => alts.iter().any(pat_covers_null),
        _ => false,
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

fn template_capture_type(parts: &[crate::template::TemplatePart]) -> Option<Type> {
    let caps = crate::template::captures(parts);
    match caps.as_slice() {
        [] => None,
        [only] => Some(placeholder_type(*only)),
        many => Some(Type::Tuple(
            many.iter().copied().map(placeholder_type).collect(),
        )),
    }
}

/// Заполнитель выражения для сообщений там, где аргумента нет.
fn dummy_expr() -> Expr {
    Expr {
        id: usize::MAX,
        line: 0,
        col: 0,
        kind: ExprKind::Null,
    }
}

/// Подсказка при опечатке в имени метода.
pub(super) fn suggest_method(owner: &Type, method: &str) -> String {
    let owner = owner_name(owner);
    let Some((_, names)) = METHODS.iter().find(|(name, _)| *name == owner) else {
        return String::new();
    };
    best_of(names.iter().copied(), method)
        .map(|m| format!("; может, «{m}»?"))
        .unwrap_or_default()
}
fn best_of<'x>(candidates: impl Iterator<Item = &'x str>, target: &str) -> Option<&'x str> {
    candidates
        .filter(|c| edit_distance(c, target) <= 2)
        .min_by_key(|c| edit_distance(c, target))
}
