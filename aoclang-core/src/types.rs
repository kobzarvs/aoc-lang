//! Типы языка и их унификация.
//!
//! Тип каждой переменной выводится решением ограничений: всякое использование переменной добавляет
//! равенство типов, а `TypeTable` связывает их унификацией. Два расширения против классической схемы:
//!
//! * **подвижные литералы** — переменная типа, созданная литералом, помечается: `1` может стать
//!   размерным целым или дробным, `"a"` — символом; пометка снимается, когда тип стал конкретным;
//! * **`null`** — сам является типом, а при встрече с другим типом превращает переменную в «может
//!   отсутствовать».

/// Номер переменной типа в таблице.
pub type TVar = usize;

/// Идентификатор номинального типа (`struct` / `enum`).
pub type TypeId = usize;

/// Уровень замыкания / вызываемого типа (4-уровневая модель).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FuncTier {
    /// Указатель на функцию без захватов (`fn(...) -> R`).
    FnPtr,
    /// Однопоточное замыкание (`Rc<dyn Fn(...) -> R>`).
    #[default]
    Local,
    /// Потокобезопасное замыкание (`Arc<dyn Fn(...) -> R + Send + Sync>`).
    Sync,
    /// C ABI коллбэк (`extern "C" fn(...) -> R`).
    ExternC,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    /// Стандартное целое AoC и Core по умолчанию (`i64`).
    Int,
    I8,
    I16,
    I32,
    I128,
    Isize,
    U8,
    U16,
    U32,
    U64,
    U128,
    Usize,
    /// Стандартное дробное (`f64`).
    Float,
    F32,
    Bool,
    Char,
    Str,
    Bytes,
    Slice {
        elem: Box<Type>,
        mutable: bool,
    },
    StrSlice,
    Array {
        elem: Box<Type>,
        len: usize,
    },
    Grid,
    RectIndex,
    Bits,
    VisScene,
    AABox(u8),
    Segment(u8),
    Ray(u8),
    Line(u8),
    Ball(u8),
    Unit,
    /// Тип расходящегося выражения (например, `fail(...)`): сочетается с любым ожидаемым типом.
    Never,
    /// Тип значения `null`, пока неизвестно, чего именно не оказалось.
    Null,
    /// Значение, в котором уже найдена ошибка: сочетается с чем угодно, чтобы не сыпать сообщениями дальше.
    Error,
    List(Box<Type>),
    Tuple(Vec<Type>),
    Dict(Box<Type>, Box<Type>),
    Set(Box<Type>),
    Struct {
        id: TypeId,
        args: Vec<Type>,
    },
    Enum {
        id: TypeId,
        args: Vec<Type>,
    },
    Result(Box<Type>, Box<Type>),
    Ptr {
        mutable: bool,
        inner: Box<Type>,
    },
    NonNull(Box<Type>),
    CStr,
    CString,
    Opaque(TypeId),
    ForeignRust {
        path: String,
        args: Vec<Type>,
        copy: bool,
        send_sync: bool,
    },
    Future(Box<Type>),
    Generic(String),
    Func {
        tier: FuncTier,
        params: Vec<Type>,
        ret: Box<Type>,
    },
    /// «Может отсутствовать»: либо `T`, либо `null`.
    Opt(Box<Type>),
    Var(TVar),
}

impl Type {
    pub fn is_signed_int(&self) -> bool {
        matches!(
            self,
            Self::Int | Self::I8 | Self::I16 | Self::I32 | Self::I128 | Self::Isize
        )
    }

    pub fn is_unsigned_int(&self) -> bool {
        matches!(
            self,
            Self::U8 | Self::U16 | Self::U32 | Self::U64 | Self::U128 | Self::Usize
        )
    }

    pub fn is_int(&self) -> bool {
        self.is_signed_int() || self.is_unsigned_int()
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float | Self::F32)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }
}

/// Подвижность переменной типа, созданной литералом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flex {
    None,
    /// Целочисленный литерал со знаком и модулем (вплоть до `u128::MAX` и `i128::MIN`).
    IntLit {
        neg: bool,
        mag: u128,
    },
    /// Строковый литерал из одного символа: по умолчанию строка, может стать символом.
    CharLit,
}

impl Flex {
    pub fn int_i64(n: i64) -> Self {
        Self::IntLit {
            neg: n < 0,
            mag: u128::from(n.unsigned_abs()),
        }
    }

    pub fn is_int_lit(&self) -> bool {
        matches!(self, Self::IntLit { .. })
    }
}

pub fn fits_int_literal(neg: bool, mag: u128, target: &Type, ptr_width_64: bool) -> bool {
    match target {
        Type::I8 => {
            if neg {
                mag <= 128
            } else {
                mag <= i8::MAX as u128
            }
        }
        Type::I16 => {
            if neg {
                mag <= 32768
            } else {
                mag <= i16::MAX as u128
            }
        }
        Type::I32 => {
            if neg {
                mag <= (i32::MAX as u128) + 1
            } else {
                mag <= i32::MAX as u128
            }
        }
        Type::Int => {
            if neg {
                mag <= (i64::MAX as u128) + 1
            } else {
                mag <= i64::MAX as u128
            }
        }
        Type::I128 => {
            if neg {
                mag <= (1u128 << 127)
            } else {
                mag <= i128::MAX as u128
            }
        }
        Type::Isize => {
            if ptr_width_64 {
                if neg {
                    mag <= (i64::MAX as u128) + 1
                } else {
                    mag <= i64::MAX as u128
                }
            } else if neg {
                mag <= (i32::MAX as u128) + 1
            } else {
                mag <= i32::MAX as u128
            }
        }
        Type::U8 => !neg && mag <= u8::MAX as u128,
        Type::U16 => !neg && mag <= u16::MAX as u128,
        Type::U32 => !neg && mag <= u32::MAX as u128,
        Type::U64 => !neg && mag <= u64::MAX as u128,
        Type::U128 => !neg,
        Type::Usize => {
            if ptr_width_64 {
                !neg && mag <= u64::MAX as u128
            } else {
                !neg && mag <= u32::MAX as u128
            }
        }
        _ => false,
    }
}

pub fn format_int_literal(neg: bool, mag: u128) -> String {
    if neg && mag > 0 {
        format!("-{mag}")
    } else {
        mag.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifyError(pub String);

#[derive(Debug, Default, Clone)]
pub struct TypeTable {
    /// `None` — свободная переменная; `Some(Var(j))` — ссылка на другую переменную; `Some(t)` — конкретный тип.
    links: Vec<Option<Type>>,
    flex: Vec<Flex>,
    /// Дополнительные целочисленные литералы, склеенные через `link`, чтобы все ветви проверялись по границам типа.
    extra_lits: Vec<Vec<(bool, u128)>>,
    pub pointer_width_64: bool,
}

impl TypeTable {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, flex: Flex) -> Type {
        let var = self.links.len();
        self.links.push(None);
        self.flex.push(flex);
        self.extra_lits.push(Vec::new());
        Type::Var(var)
    }

    pub fn fresh(&mut self) -> Type {
        self.push(Flex::None)
    }

    /// Переменная типа для литерала.
    pub fn fresh_flex(&mut self, flex: Flex) -> Type {
        self.push(flex)
    }

    /// Корень цепочки ссылок: переменная, в которую упирается тип, и её конкретный тип, если он уже есть.
    /// Для типа без переменных возвращает `(None, Some(t))`.
    fn root(&self, t: &Type) -> (Option<TVar>, Option<Type>) {
        let mut i = match t {
            Type::Var(i) => *i,
            _ => return (None, Some(t.clone())),
        };
        loop {
            match &self.links[i] {
                None => return (Some(i), None),
                Some(Type::Var(j)) => i = *j,
                Some(concrete) => return (Some(i), Some(concrete.clone())),
            }
        }
    }

    /// Тип с подставленными всеми известными ответами; нерешённые переменные остаются переменными.
    pub fn resolve(&self, t: &Type) -> Type {
        self.resolve_inner(t, false)
    }

    pub fn resolve_default(&self, t: &Type) -> Type {
        self.resolve_inner(t, true)
    }

    fn resolve_inner(&self, t: &Type, defaults: bool) -> Type {
        let resolve = |ty: &Type| self.resolve_inner(ty, defaults);
        match t {
            Type::Var(_) => match self.root(t) {
                (_, Some(concrete)) => resolve(&concrete),
                (Some(i), None) if defaults && self.flex[i] != Flex::None => {
                    Self::default_type(self.flex[i])
                }
                _ => t.clone(),
            },
            Type::List(x) => Type::List(Box::new(resolve(x))),
            Type::Tuple(xs) => Type::Tuple(xs.iter().map(resolve).collect()),
            Type::Dict(k, v) => Type::Dict(Box::new(resolve(k)), Box::new(resolve(v))),
            Type::Set(x) => Type::Set(Box::new(resolve(x))),
            Type::Slice { elem, mutable } => Type::Slice {
                elem: Box::new(resolve(elem)),
                mutable: *mutable,
            },
            Type::Array { elem, len } => Type::Array {
                elem: Box::new(resolve(elem)),
                len: *len,
            },
            Type::Struct { id, args } => Type::Struct {
                id: *id,
                args: args.iter().map(resolve).collect(),
            },
            Type::Enum { id, args } => Type::Enum {
                id: *id,
                args: args.iter().map(resolve).collect(),
            },
            Type::Result(ok, err) => Type::Result(Box::new(resolve(ok)), Box::new(resolve(err))),
            Type::Ptr { mutable, inner } => Type::Ptr {
                mutable: *mutable,
                inner: Box::new(resolve(inner)),
            },
            Type::NonNull(inner) => Type::NonNull(Box::new(resolve(inner))),
            Type::ForeignRust {
                path,
                args,
                copy,
                send_sync,
            } => Type::ForeignRust {
                path: path.clone(),
                args: args.iter().map(resolve).collect(),
                copy: *copy,
                send_sync: *send_sync,
            },
            Type::Future(inner) => Type::Future(Box::new(resolve(inner))),
            Type::Func { tier, params, ret } => Type::Func {
                tier: *tier,
                params: params.iter().map(resolve).collect(),
                ret: Box::new(resolve(ret)),
            },
            Type::Opt(x) => Type::Opt(Box::new(resolve(x))),
            _ => t.clone(),
        }
    }

    /// Связывает переменные, которые так и остались свободными, с типом литерала по умолчанию.
    pub fn realize_defaults(&mut self) {
        for i in 0..self.links.len() {
            if self.links[i].is_none() && self.flex[i] != Flex::None {
                let default = Self::default_type(self.flex[i]);
                self.links[i] = Some(default);
            }
        }
    }

    fn default_type(flex: Flex) -> Type {
        match flex {
            Flex::IntLit { .. } => Type::Int,
            Flex::CharLit => Type::Str,
            Flex::None => Type::Unit,
        }
    }

    pub fn unify(&mut self, a: &Type, b: &Type) -> Result<(), UnifyError> {
        let (var_a, type_a) = self.root(a);
        let (var_b, type_b) = self.root(b);
        // Переменная, равная null, ведёт себя как свободная: y = x не превращает y в «чистый null»,
        // а связывает его с x. Только когда обе стороны — переменные.
        if let (Some(x), Some(y)) = (var_a, var_b) {
            let free = |this: &Self, var: TVar, ty: &Option<Type>| {
                ty.is_none() && this.flex[var] == Flex::None
            };
            let null_a = type_a == Some(Type::Null);
            let null_b = type_b == Some(Type::Null);
            let never_a = type_a == Some(Type::Never);
            let never_b = type_b == Some(Type::Never);
            if never_a && never_b {
                if x != y {
                    self.links[y] = Some(Type::Var(x));
                }
                return Ok(());
            }
            if never_a && type_b.is_none() {
                self.links[x] = Some(Type::Var(y));
                return Ok(());
            }
            if never_b && type_a.is_none() {
                self.links[y] = Some(Type::Var(x));
                return Ok(());
            }
            if never_a && null_b {
                self.links[x] = Some(Type::Var(y));
                return Ok(());
            }
            if never_b && null_a {
                self.links[y] = Some(Type::Var(x));
                return Ok(());
            }
            // корнем остаётся переменная, равная null: её связь с null не должна потеряться
            if null_a && null_b {
                return self.link(x, y);
            }
            if null_a && free(self, y, &type_b) {
                return self.link(x, y);
            }
            if null_b && free(self, x, &type_a) {
                return self.link(y, x);
            }
        }
        match (type_a, type_b) {
            (None, None) => self.link(
                var_a.expect("свободный тип — всегда переменная"),
                var_b.expect("свободный тип — всегда переменная"),
            ),
            (None, Some(t)) => {
                // заглушка ошибки не связывает переменную: в следующем проходе тип может стать известен
                if t == Type::Error {
                    return Ok(());
                }
                let var = var_a.expect("свободный тип — всегда переменная");
                if t == Type::Null && self.flex[var] != Flex::None {
                    return self.optional_from_literal(var, var_b, t);
                }
                self.bind(var, t)
            }
            (Some(t), None) => {
                if t == Type::Error {
                    return Ok(());
                }
                let var = var_b.expect("свободный тип — всегда переменная");
                if t == Type::Null && self.flex[var] != Flex::None {
                    return self.optional_from_literal(var, var_a, t);
                }
                self.bind(var, t)
            }
            (Some(ta), Some(tb)) => self.unify_concrete(var_a, var_b, &ta, &tb),
        }
    }

    /// Две свободные переменные становятся одной; подвижность объединяется.
    fn link(&mut self, a: TVar, b: TVar) -> Result<(), UnifyError> {
        if a == b {
            return Ok(());
        }
        self.flex[a] = match (self.flex[a], self.flex[b]) {
            (Flex::None, other) | (other, Flex::None) => {
                let mut extra = core::mem::take(&mut self.extra_lits[b]);
                self.extra_lits[a].append(&mut extra);
                other
            }
            (lit_a @ Flex::IntLit { neg: n1, mag: m1 }, Flex::IntLit { neg: n2, mag: m2 }) => {
                self.extra_lits[a].push((n2, m2));
                let mut extra = core::mem::take(&mut self.extra_lits[b]);
                self.extra_lits[a].append(&mut extra);
                let _ = (n1, m1);
                lit_a
            }
            (Flex::CharLit, Flex::CharLit) => Flex::CharLit,
            _ => return Err(UnifyError("число и строка".to_string())),
        };
        self.links[b] = Some(Type::Var(a));
        Ok(())
    }

    fn check_int_lit_bounds(
        &self,
        var: TVar,
        neg: bool,
        mag: u128,
        target: &Type,
    ) -> Result<(), UnifyError> {
        if !fits_int_literal(neg, mag, target, self.pointer_width_64) {
            return Err(UnifyError(format!(
                "литерал {} не помещается в {}",
                format_int_literal(neg, mag),
                name(target)
            )));
        }
        for &(eneg, emag) in &self.extra_lits[var] {
            if !fits_int_literal(eneg, emag, target, self.pointer_width_64) {
                return Err(UnifyError(format!(
                    "литерал {} не помещается в {}",
                    format_int_literal(eneg, emag),
                    name(target)
                )));
            }
        }
        Ok(())
    }

    /// Подвижный литерал встретил `null`: он принимает свой тип по умолчанию, а обе переменные
    /// становятся «может отсутствовать». `other` — переменная, которая уже равна `null` (если она есть).
    fn optional_from_literal(
        &mut self,
        var: TVar,
        other: Option<TVar>,
        null: Type,
    ) -> Result<(), UnifyError> {
        let default = Self::default_type(self.flex[var]);
        if let Flex::IntLit { neg, mag } = self.flex[var] {
            self.check_int_lit_bounds(var, neg, mag, &default)?;
        }
        match other {
            // рядом есть переменная, равная null: она и станет «может отсутствовать»
            Some(other) => {
                self.links[var] = Some(default.clone());
                self.unify_concrete(Some(other), Some(var), &null, &default)
            }
            // null пришёл сам по себе: «может отсутствовать» становится сам литерал
            None => {
                self.links[var] = Some(Type::Opt(Box::new(default)));
                Ok(())
            }
        }
    }

    /// Свободная переменная получает конкретный тип.
    fn bind(&mut self, var: TVar, t: Type) -> Result<(), UnifyError> {
        if self.occurs(&t, var) {
            return Err(UnifyError("бесконечный тип".to_string()));
        }
        if let Type::Opt(inner) = &t
            && self.flex[var] != Flex::None
        {
            let resolved_inner = self.resolve(inner);
            if resolved_inner == Type::Error {
                return Ok(());
            }
            match self.flex[var] {
                Flex::IntLit { neg, mag } => {
                    if resolved_inner.is_int() || resolved_inner.is_float() {
                        if resolved_inner.is_int() {
                            self.check_int_lit_bounds(var, neg, mag, &resolved_inner)?;
                        }
                        self.links[var] = Some(Type::Opt(Box::new(resolved_inner.clone())));
                        return self.unify(&resolved_inner, inner);
                    }
                    let default = Self::default_type(self.flex[var]);
                    self.check_int_lit_bounds(var, neg, mag, &default)?;
                    self.links[var] = Some(Type::Opt(Box::new(default.clone())));
                    return self.unify(&default, inner);
                }
                Flex::CharLit => {
                    if matches!(resolved_inner, Type::Char | Type::Str | Type::StrSlice) {
                        self.links[var] = Some(Type::Opt(Box::new(resolved_inner.clone())));
                        return self.unify(&resolved_inner, inner);
                    }
                    let default = Self::default_type(self.flex[var]);
                    self.links[var] = Some(Type::Opt(Box::new(default.clone())));
                    return self.unify(&default, inner);
                }
                Flex::None => {}
            }
        }
        if t == Type::Never {
            if self.flex[var] != Flex::None {
                return Ok(());
            }
            self.links[var] = Some(Type::Never);
            return Ok(());
        }
        if t == Type::Null {
            if self.flex[var] != Flex::None {
                return self.optional_from_literal(var, None, t);
            }
            self.links[var] = Some(Type::Null);
            return Ok(());
        }
        match (self.flex[var], &t) {
            // заглушка ошибки сочетается с любым литералом: она сама — следствие найденной ошибки
            (Flex::IntLit { .. } | Flex::CharLit, Type::Error) => {}
            (Flex::IntLit { .. }, Type::Float | Type::F32) => {}
            (Flex::IntLit { neg, mag }, other) if other.is_int() => {
                self.check_int_lit_bounds(var, neg, mag, other)?;
            }
            (Flex::IntLit { .. }, _) => {
                return Err(UnifyError(format!(
                    "числовой литерал не может быть {}",
                    name(&self.resolve_default(&t))
                )));
            }
            (Flex::CharLit, Type::Char | Type::Str | Type::StrSlice) => {}
            (Flex::CharLit, _) => {
                return Err(UnifyError(format!(
                    "строковый литерал не может быть {}",
                    name(&self.resolve_default(&t))
                )));
            }
            (Flex::None, _) => {}
        }
        if self.occurs(&t, var) {
            return Err(UnifyError("бесконечный тип".to_string()));
        }
        self.links[var] = Some(t);
        Ok(())
    }

    fn unify_concrete(
        &mut self,
        var_a: Option<TVar>,
        var_b: Option<TVar>,
        a: &Type,
        b: &Type,
    ) -> Result<(), UnifyError> {
        use Type::*;
        let rebind =
            |this: &mut Self, var: Option<TVar>, t: Type| -> core::result::Result<(), UnifyError> {
                if let Some(var) = var {
                    let root = this.root_index(var);
                    if this.occurs(&t, root) {
                        return Err(UnifyError("бесконечный тип".to_string()));
                    }
                    this.links[root] = Some(t);
                }
                Ok(())
            };
        match (a, b) {
            (Error, _) | (_, Error) => Ok(()),
            (Never, Never) => Ok(()),
            (Never, other) => {
                if let Some(v) = var_a {
                    if self.occurs(other, v) {
                        return Err(UnifyError("бесконечный тип".to_string()));
                    }
                    let target = match var_b {
                        Some(vb) if vb != v => Type::Var(vb),
                        _ => other.clone(),
                    };
                    self.links[v] = Some(target);
                }
                Ok(())
            }
            (other, Never) => {
                if let Some(v) = var_b {
                    if self.occurs(other, v) {
                        return Err(UnifyError("бесконечный тип".to_string()));
                    }
                    let target = match var_a {
                        Some(va) if va != v => Type::Var(va),
                        _ => other.clone(),
                    };
                    self.links[v] = Some(target);
                }
                Ok(())
            }
            (Null, Null) => Ok(()),
            (Null, Opt(_)) => rebind(self, var_a, b.clone()),
            (Opt(_), Null) => rebind(self, var_b, a.clone()),
            (Null, _) => {
                if var_a.is_none() && var_b.is_none() {
                    return Err(UnifyError(format!(
                        "{} и {}",
                        name(&self.resolve_default(a)),
                        name(&self.resolve_default(b))
                    )));
                }
                // «может отсутствовать» не вкладывается: готовый Opt не заворачивается ещё раз
                let optional = match b {
                    Opt(_) => b.clone(),
                    _ => Opt(Box::new(b.clone())),
                };
                // Null может быть литералом без переменной: тогда перевязывается переменная другой стороны
                rebind(self, var_a.or(var_b), optional)
            }
            (_, Null) => {
                if var_a.is_none() && var_b.is_none() {
                    return Err(UnifyError(format!(
                        "{} и {}",
                        name(&self.resolve_default(a)),
                        name(&self.resolve_default(b))
                    )));
                }
                let optional = match a {
                    Opt(_) => a.clone(),
                    _ => Opt(Box::new(a.clone())),
                };
                // Null может быть литералом без переменной: тогда перевязывается переменная другой стороны
                rebind(self, var_b.or(var_a), optional)
            }
            (Opt(x), Opt(y)) => self.unify(x, y),
            (Opt(x), _) => {
                self.unify(x, b)?;
                let inner = self.resolve(x);
                rebind(self, var_b, Opt(Box::new(inner)))
            }
            (_, Opt(y)) => {
                self.unify(a, y)?;
                let inner = self.resolve(y);
                rebind(self, var_a, Opt(Box::new(inner)))
            }
            (List(x), List(y)) => self.unify(x, y),
            (Tuple(xs), Tuple(ys)) if xs.len() == ys.len() => {
                for (x, y) in xs.iter().zip(ys.iter()) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (Dict(k1, v1), Dict(k2, v2)) => {
                self.unify(k1, k2)?;
                self.unify(v1, v2)
            }
            (Set(x), Set(y)) => self.unify(x, y),
            (
                Slice {
                    elem: e1,
                    mutable: m1,
                },
                Slice {
                    elem: e2,
                    mutable: m2,
                },
            ) if m1 == m2 => self.unify(e1, e2),
            (Array { elem: e1, len: l1 }, Array { elem: e2, len: l2 }) if l1 == l2 => {
                self.unify(e1, e2)
            }
            (Struct { id: id1, args: a1 }, Struct { id: id2, args: a2 })
                if id1 == id2 && a1.len() == a2.len() =>
            {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (Enum { id: id1, args: a1 }, Enum { id: id2, args: a2 })
                if id1 == id2 && a1.len() == a2.len() =>
            {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (Result(ok1, err1), Result(ok2, err2)) => {
                self.unify(ok1, ok2)?;
                self.unify(err1, err2)
            }
            (
                Ptr {
                    mutable: m1,
                    inner: i1,
                },
                Ptr {
                    mutable: m2,
                    inner: i2,
                },
            ) if m1 == m2 => self.unify(i1, i2),
            (NonNull(i1), NonNull(i2)) | (Future(i1), Future(i2)) => self.unify(i1, i2),
            (
                ForeignRust {
                    path: p1, args: a1, ..
                },
                ForeignRust {
                    path: p2, args: a2, ..
                },
            ) if p1 == p2 && a1.len() == a2.len() => {
                for (x, y) in a1.iter().zip(a2.iter()) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (
                Func {
                    tier: t1,
                    params: p1,
                    ret: r1,
                },
                Func {
                    tier: t2,
                    params: p2,
                    ret: r2,
                },
            ) if p1.len() == p2.len() && tiers_compatible(*t1, *t2) => {
                for (x, y) in p1.iter().zip(p2.iter()) {
                    self.unify(x, y)?;
                }
                self.unify(r1, r2)?;
                let promoted = if *t1 == FuncTier::FnPtr { *t2 } else { *t1 };
                if *t1 != promoted {
                    rebind(
                        self,
                        var_a,
                        Func {
                            tier: promoted,
                            params: p1.iter().map(|x| self.resolve(x)).collect(),
                            ret: Box::new(self.resolve(r1)),
                        },
                    )?;
                }
                if *t2 != promoted {
                    rebind(
                        self,
                        var_b,
                        Func {
                            tier: promoted,
                            params: p2.iter().map(|y| self.resolve(y)).collect(),
                            ret: Box::new(self.resolve(r2)),
                        },
                    )?;
                }
                Ok(())
            }
            (x, y) if x == y => Ok(()),
            (x, y) => Err(UnifyError(format!(
                "{} и {}",
                name(&self.resolve_default(x)),
                name(&self.resolve_default(y))
            ))),
        }
    }

    /// Ещё не решённая переменная (без конкретного типа).
    pub fn is_free(&self, t: &Type) -> bool {
        match t {
            Type::Var(i) => self.links[self.root_index(*i)].is_none(),
            _ => false,
        }
    }

    /// Подвижность ещё не решённой переменной типа.
    pub fn flex_of(&self, t: &Type) -> Option<Flex> {
        match t {
            Type::Var(i) => {
                let root = self.root_index(*i);
                (self.links[root].is_none()).then(|| self.flex[root])
            }
            _ => None,
        }
    }

    /// Новая переменная типа — по номеру.
    pub fn fresh_index(&mut self) -> TVar {
        let var = self.links.len();
        self.links.push(None);
        self.flex.push(Flex::None);
        self.extra_lits.push(Vec::new());
        var
    }

    /// Переменная, которой присвоили только `null` (её корень связан с `Null`).
    pub fn is_null_bound(&self, t: &Type) -> bool {
        match t {
            Type::Var(i) => matches!(&self.links[self.root_index(*i)], Some(Type::Null)),
            _ => false,
        }
    }

    /// Тип значения под «может отсутствовать», если тип — `Opt`.
    pub fn optional_inner(&self, t: &Type) -> Option<Type> {
        match self.resolve(t) {
            Type::Opt(inner) => Some(*inner),
            _ => None,
        }
    }

    /// Переменная становится «может отсутствовать» со значением нового типа.
    pub fn rebind_optional(&mut self, t: &Type, inner: TVar) {
        if let Type::Var(i) = t {
            let root = self.root_index(*i);
            self.links[root] = Some(Type::Opt(Box::new(Type::Var(inner))));
        }
    }

    /// Ещё не решённая переменная подвижного литерала (`1`, `"a"`).
    pub fn is_flex_literal(&self, t: &Type) -> bool {
        match t {
            Type::Var(i) => {
                let root = self.root_index(*i);
                self.links[root].is_none() && self.flex[root] != Flex::None
            }
            _ => false,
        }
    }

    /// Одна ли это переменная типа (с учётом сделанных связей).
    pub fn same_variable(&self, a: TVar, b: TVar) -> bool {
        self.root_index(a) == self.root_index(b)
    }

    /// Корневая переменная цепочки ссылок (сама переменная, если ссылок нет).
    fn root_index(&self, mut i: TVar) -> TVar {
        while let Some(Type::Var(j)) = &self.links[i] {
            i = *j;
        }
        i
    }

    /// Встречается ли переменная `var` внутри типа — с учётом уже сделанных связей.
    /// Без этого `x ≡ y; x ≡ «y или null»» создало бы цикл, и `resolve` не завершился бы.
    fn occurs(&self, t: &Type, var: TVar) -> bool {
        let target = self.root_index(var);
        match t {
            Type::Var(v) => {
                let root = self.root_index(*v);
                if root == target {
                    return true;
                }
                if let Some(linked) = &self.links[root] {
                    return self.occurs(linked, target);
                }
                false
            }
            Type::List(x)
            | Type::Set(x)
            | Type::Opt(x)
            | Type::Slice { elem: x, .. }
            | Type::Array { elem: x, .. }
            | Type::Ptr { inner: x, .. }
            | Type::NonNull(x)
            | Type::Future(x) => self.occurs(x, var),
            Type::Tuple(xs) => xs.iter().any(|x| self.occurs(x, var)),
            Type::Dict(k, v) | Type::Result(k, v) => self.occurs(k, var) || self.occurs(v, var),
            Type::Struct { args, .. }
            | Type::Enum { args, .. }
            | Type::ForeignRust { args, .. } => args.iter().any(|a| self.occurs(a, var)),
            Type::Func { params, ret, .. } => {
                params.iter().any(|p| self.occurs(p, var)) || self.occurs(ret, var)
            }
            _ => false,
        }
    }
}

/// Совместимость уровней замыканий при унификации.
/// Более строгая проверка (`Local` не уходит в `Sync`/`FnPtr`) выполняется в `infer`/`hir`.
fn tiers_compatible(a: FuncTier, b: FuncTier) -> bool {
    if a == b {
        return true;
    }
    matches!(
        (a, b),
        (
            FuncTier::FnPtr,
            FuncTier::Local | FuncTier::Sync | FuncTier::ExternC
        ) | (
            FuncTier::Local | FuncTier::Sync | FuncTier::ExternC,
            FuncTier::FnPtr
        )
    )
}

/// Можно ли передать замыкание уровня `from` туда, где ожидается `to`.
pub fn can_coerce_func_tier(from: FuncTier, to: FuncTier) -> bool {
    if from == to {
        return true;
    }
    matches!(
        (from, to),
        (
            FuncTier::FnPtr,
            FuncTier::Local | FuncTier::Sync | FuncTier::ExternC
        )
    )
}

/// Название типа для сообщений об ошибках.
pub fn name(t: &Type) -> String {
    use Type::*;
    match t {
        Int => "целое число".to_string(),
        I8 => "i8".to_string(),
        I16 => "i16".to_string(),
        I32 => "i32".to_string(),
        I128 => "i128".to_string(),
        Isize => "isize".to_string(),
        U8 => "u8".to_string(),
        U16 => "u16".to_string(),
        U32 => "u32".to_string(),
        U64 => "u64".to_string(),
        U128 => "u128".to_string(),
        Usize => "usize".to_string(),
        Float => "дробное число".to_string(),
        F32 => "f32".to_string(),
        Bool => "логическое значение".to_string(),
        Char => "символ".to_string(),
        Str => "строка".to_string(),
        Bytes => "Bytes".to_string(),
        Slice { elem, mutable } => {
            if *mutable {
                format!("&mut [{}]", name(elem))
            } else {
                format!("&[{}]", name(elem))
            }
        }
        StrSlice => "&str".to_string(),
        Array { elem, len } => format!("[{}; {len}]", name(elem)),
        Grid => "сетка".to_string(),
        RectIndex => "индекс точек".to_string(),
        Bits => "Bits".to_string(),
        VisScene => "VisScene".to_string(),
        AABox(2) => "прямоугольник".to_string(),
        AABox(3) => "параллелепипед".to_string(),
        AABox(d) => format!("{d}D-параллелепипед"),
        Segment(2) => "отрезок".to_string(),
        Segment(d) => format!("{d}D-отрезок"),
        Ray(2) => "луч".to_string(),
        Ray(d) => format!("{d}D-луч"),
        Line(2) => "прямая".to_string(),
        Line(d) => format!("{d}D-прямая"),
        Ball(2) => "окружность".to_string(),
        Ball(3) => "сфера".to_string(),
        Ball(d) => format!("{d}D-шар"),
        Unit => "отсутствие значения".to_string(),
        Never => "расходящееся выражение".to_string(),
        Error => "значение с ошибкой".to_string(),
        Null => "null".to_string(),
        List(x) => format!("список из {}", name(x)),
        Tuple(xs) => format!(
            "кортеж из {}",
            xs.iter().map(name).collect::<Vec<_>>().join(", ")
        ),
        Dict(k, v) => format!("словарь «{} — {}»", name(k), name(v)),
        Set(x) => format!("множество из {}", name(x)),
        Struct { id, args } => {
            if args.is_empty() {
                format!("структура #{id}")
            } else {
                format!(
                    "структура #{id}<{}>",
                    args.iter().map(name).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Enum { id, args } => {
            if args.is_empty() {
                format!("перечисление #{id}")
            } else {
                format!(
                    "перечисление #{id}<{}>",
                    args.iter().map(name).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Result(ok, err) => format!("Result<{}, {}>", name(ok), name(err)),
        Ptr { mutable, inner } => {
            if *mutable {
                format!("*mut {}", name(inner))
            } else {
                format!("*const {}", name(inner))
            }
        }
        NonNull(inner) => format!("NonNull<{}>", name(inner)),
        CStr => "CStr".to_string(),
        CString => "CString".to_string(),
        Opaque(id) => format!("Opaque#{id}"),
        ForeignRust { path, args, .. } => {
            if args.is_empty() {
                path.clone()
            } else {
                format!(
                    "{path}<{}>",
                    args.iter().map(name).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Future(inner) => format!("Future<{}>", name(inner)),
        Generic(n) => n.clone(),
        Func { params, ret, .. } => format!(
            "функция ({}) -> {}",
            params.iter().map(name).collect::<Vec<_>>().join(", "),
            name(ret)
        ),
        Opt(x) => format!("{} или null", name(x)),
        Var(_) => "тип, который не удалось вывести".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(table: &TypeTable, t: &Type) -> Type {
        table.resolve(t)
    }

    #[test]
    fn variables_are_linked() {
        let mut t = TypeTable::new();
        let a = t.fresh();
        let b = t.fresh();
        t.unify(&a, &b).unwrap();
        t.unify(&b, &Type::Int).unwrap();
        assert_eq!(resolved(&t, &a), Type::Int);
    }

    #[test]
    fn integer_literal_becomes_float_when_needed() {
        let mut t = TypeTable::new();
        let lit = t.fresh_flex(Flex::int_i64(1));
        let n = t.fresh();
        t.unify(&n, &lit).unwrap(); // n = 1
        let ratio = t.fresh();
        t.unify(&ratio, &Type::Float).unwrap();
        t.unify(&n, &ratio).unwrap(); // n участвует в дробной арифметике
        assert_eq!(resolved(&t, &n), Type::Float);
    }

    #[test]
    fn literal_defaults() {
        let mut t = TypeTable::new();
        let int = t.fresh_flex(Flex::int_i64(1));
        let one_char = t.fresh_flex(Flex::CharLit);
        t.realize_defaults();
        assert_eq!(resolved(&t, &int), Type::Int);
        assert_eq!(resolved(&t, &one_char), Type::Str);
    }

    #[test]
    fn sized_integer_bounds_and_negative_u8_rejected() {
        let mut t = TypeTable::new();
        let neg_one = t.fresh_flex(Flex::IntLit { neg: true, mag: 1 });
        let err = t.unify(&neg_one, &Type::U8).unwrap_err();
        assert!(err.0.contains("-1"), "{}", err.0);
        assert!(err.0.contains("u8"), "{}", err.0);

        let mut t2 = TypeTable::new();
        let huge = t2.fresh_flex(Flex::IntLit {
            neg: false,
            mag: u128::MAX,
        });
        assert!(t2.unify(&huge, &Type::U128).is_ok());

        let mut t3 = TypeTable::new();
        let min_i128 = t3.fresh_flex(Flex::IntLit {
            neg: true,
            mag: 1u128 << 127,
        });
        assert!(t3.unify(&min_i128, &Type::I128).is_ok());

        // Портативный предел usize/isize без 64-битного target = 32 бита
        let mut t4 = TypeTable::new();
        let too_big_usize = t4.fresh_flex(Flex::IntLit {
            neg: false,
            mag: 1u128 << 32,
        });
        assert!(t4.unify(&too_big_usize, &Type::Usize).is_err());

        let mut t5 = TypeTable::new();
        t5.pointer_width_64 = true;
        let big_usize = t5.fresh_flex(Flex::IntLit {
            neg: false,
            mag: 1u128 << 32,
        });
        assert!(t5.unify(&big_usize, &Type::Usize).is_ok());
    }

    #[test]
    fn one_char_string_becomes_char() {
        let mut t = TypeTable::new();
        let lit = t.fresh_flex(Flex::CharLit);
        t.unify(&lit, &Type::Char).unwrap();
        assert_eq!(resolved(&t, &lit), Type::Char);
    }

    #[test]
    fn literal_mismatch_messages() {
        let mut t = TypeTable::new();
        let int = t.fresh_flex(Flex::int_i64(1));
        assert_eq!(
            t.unify(&int, &Type::Str).unwrap_err().0,
            "числовой литерал не может быть строка"
        );
        let text = t.fresh_flex(Flex::CharLit);
        assert_eq!(
            t.unify(&text, &Type::Int).unwrap_err().0,
            "строковый литерал не может быть целое число"
        );
    }

    #[test]
    fn null_makes_a_variable_optional() {
        // x = null; x = 5
        let mut t = TypeTable::new();
        let x = t.fresh();
        t.unify(&x, &Type::Null).unwrap();
        let lit = t.fresh_flex(Flex::int_i64(5));
        t.unify(&x, &lit).unwrap();
        assert_eq!(resolved(&t, &x), Type::Opt(Box::new(Type::Int)));

        // y = 5; y = null
        let y = t.fresh();
        let lit = t.fresh_flex(Flex::int_i64(5));
        t.unify(&y, &lit).unwrap();
        t.unify(&y, &Type::Null).unwrap();
        assert_eq!(resolved(&t, &y), Type::Opt(Box::new(Type::Int)));

        // z = null и больше ничего
        let z = t.fresh();
        t.unify(&z, &Type::Null).unwrap();
        assert_eq!(resolved(&t, &z), Type::Null);

        // w = null; w = "abc"
        let w = t.fresh();
        t.unify(&w, &Type::Null).unwrap();
        t.unify(&w, &Type::Str).unwrap();
        assert_eq!(resolved(&t, &w), Type::Opt(Box::new(Type::Str)));
    }

    #[test]
    fn a_variable_equal_to_null_follows_the_other_variable() {
        // x = null; y = x; x = 5  ->  оба «целое или null»
        let mut t = TypeTable::new();
        let x = t.fresh();
        let y = t.fresh();
        t.unify(&x, &Type::Null).unwrap();
        t.unify(&y, &x).unwrap();
        let lit = t.fresh_flex(Flex::int_i64(5));
        t.unify(&x, &lit).unwrap();
        assert_eq!(resolved(&t, &x), Type::Opt(Box::new(Type::Int)));
        assert_eq!(resolved(&t, &y), Type::Opt(Box::new(Type::Int)));
    }

    #[test]
    fn null_does_not_nest() {
        // x = null; x = f(5), где f может вернуть null -> «целое или null», а не дважды «или null»
        let mut t = TypeTable::new();
        let x = t.fresh();
        t.unify(&x, &Type::Null).unwrap();
        t.unify(&x, &Type::Opt(Box::new(Type::Int))).unwrap();
        assert_eq!(resolved(&t, &x), Type::Opt(Box::new(Type::Int)));
    }

    #[test]
    fn null_after_a_concrete_type_makes_the_variable_optional() {
        // x = 2.5; x = null  ->  «дробное или null»
        let mut t = TypeTable::new();
        let x = t.fresh();
        t.unify(&x, &Type::Float).unwrap();
        t.unify(&x, &Type::Null).unwrap();
        assert_eq!(resolved(&t, &x), Type::Opt(Box::new(Type::Float)));
        // и в другом порядке операндов: x = "ab"; null сравнили с x
        let y = t.fresh();
        t.unify(&y, &Type::Str).unwrap();
        t.unify(&Type::Null, &y).unwrap();
        assert_eq!(resolved(&t, &y), Type::Opt(Box::new(Type::Str)));
    }

    #[test]
    fn occurs_check_follows_links() {
        // x ≡ y; затем x ≡ «y или null» — бесконечный тип, а не зацикливание
        let mut t = TypeTable::new();
        let x = t.fresh();
        let y = t.fresh();
        t.unify(&x, &y).unwrap();
        let err = t.unify(&x, &Type::Opt(Box::new(y))).unwrap_err();
        assert_eq!(err.0, "бесконечный тип");
    }

    #[test]
    fn optional_unifies_with_its_type() {
        let mut t = TypeTable::new();
        let a = t.fresh();
        t.unify(&a, &Type::Opt(Box::new(Type::Int))).unwrap();
        let b = t.fresh();
        t.unify(&b, &Type::Int).unwrap();
        t.unify(&a, &b).unwrap(); // переменная «может отсутствовать» получает целое
        assert_eq!(resolved(&t, &b), Type::Opt(Box::new(Type::Int)));
        assert_eq!(resolved(&t, &a), Type::Opt(Box::new(Type::Int)));
    }

    #[test]
    fn structural_types_and_nominal_unification() {
        let mut t = TypeTable::new();
        let e = t.fresh();
        t.unify(
            &Type::List(Box::new(e.clone())),
            &Type::List(Box::new(Type::Int)),
        )
        .unwrap();
        assert_eq!(resolved(&t, &e), Type::Int);

        let mut t = TypeTable::new();
        let s1 = Type::Struct {
            id: 0,
            args: vec![t.fresh()],
        };
        let s2 = Type::Struct {
            id: 0,
            args: vec![Type::U32],
        };
        t.unify(&s1, &s2).unwrap();
        assert_eq!(
            resolved(&t, &s1),
            Type::Struct {
                id: 0,
                args: vec![Type::U32]
            }
        );

        let s_other = Type::Struct {
            id: 1,
            args: vec![Type::U32],
        };
        assert!(t.unify(&s2, &s_other).is_err());

        // Null не превращает Result без Option
        let r = Type::Result(Box::new(Type::Int), Box::new(Type::Str));
        let mut t2 = TypeTable::new();
        let v = t2.fresh();
        t2.unify(&v, &Type::Null).unwrap();
        t2.unify(&v, &r).unwrap();
        assert_eq!(resolved(&t2, &v), Type::Opt(Box::new(r)));
    }

    #[test]
    fn function_arity_must_match() {
        let mut t = TypeTable::new();
        let one = Type::Func {
            tier: FuncTier::Local,
            params: vec![Type::Int],
            ret: Box::new(Type::Int),
        };
        let two = Type::Func {
            tier: FuncTier::Local,
            params: vec![Type::Int, Type::Int],
            ret: Box::new(Type::Int),
        };
        let err = t.unify(&one, &two).unwrap_err();
        assert_eq!(
            err.0,
            "функция (целое число) -> целое число и функция (целое число, целое число) -> целое число"
        );
    }

    #[test]
    fn infinite_type_is_rejected() {
        let mut t = TypeTable::new();
        let a = t.fresh();
        let err = t.unify(&a, &Type::List(Box::new(a.clone()))).unwrap_err();
        assert_eq!(err.0, "бесконечный тип");
    }

    #[test]
    fn never_joins_as_bottom_and_preserves_literal_flex() {
        // (1 if cond else fail("x")) * 0.5
        let mut t = TypeTable::new();
        let res = t.fresh();
        let lit = t.fresh_flex(Flex::int_i64(1));
        t.unify(&res, &lit).unwrap();
        t.unify(&res, &Type::Never).unwrap();
        t.unify(&res, &Type::Float).unwrap();
        assert_eq!(resolved(&t, &res), Type::Float);
        assert_eq!(resolved(&t, &lit), Type::Float);

        // (fail("x") if cond else 1) * 0.5
        let mut t = TypeTable::new();
        let res = t.fresh();
        let lit = t.fresh_flex(Flex::int_i64(1));
        t.unify(&res, &Type::Never).unwrap();
        t.unify(&res, &lit).unwrap();
        t.unify(&res, &Type::Float).unwrap();
        assert_eq!(resolved(&t, &res), Type::Float);
        assert_eq!(resolved(&t, &lit), Type::Float);

        // Never unified with Null stays Null (not Opt(Never))
        let mut t = TypeTable::new();
        let res = t.fresh();
        t.unify(&res, &Type::Never).unwrap();
        t.unify(&res, &Type::Null).unwrap();
        assert_eq!(resolved(&t, &res), Type::Null);
    }

    #[test]
    fn mismatch_formats_flex_defaults() {
        let mut t = TypeTable::new();
        let elem = t.fresh_flex(Flex::int_i64(1));
        let list = Type::List(Box::new(elem));
        let lit = t.fresh_flex(Flex::int_i64(1));
        let err = t.unify(&lit, &list).unwrap_err();
        assert_eq!(
            err.0,
            "числовой литерал не может быть список из целое число"
        );
    }
}
