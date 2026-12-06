//! Типы языка и их унификация.
//!
//! Тип каждой переменной выводится решением ограничений: всякое использование переменной добавляет
//! равенство типов, а `TypeTable` связывает их унификацией. Два расширения против классической схемы:
//!
//! * **подвижные литералы** — переменная типа, созданная литералом, помечается: `1` может стать
//!   дробным, `"a"` — символом; пометка снимается, когда тип стал конкретным;
//! * **`null`** — сам является типом, а при встрече с другим типом превращает переменную в «может
//!   отсутствовать».

/// Номер переменной типа в таблице.
pub type TVar = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    Char,
    Str,
    Grid,
    RectIndex,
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
    Func(Vec<Type>, Box<Type>),
    /// «Может отсутствовать»: либо `T`, либо `null`.
    Opt(Box<Type>),
    Var(TVar),
}

/// Подвижность переменной типа, созданной литералом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flex {
    None,
    /// Целочисленный литерал: по умолчанию целое, может стать дробным.
    IntLit,
    /// Строковый литерал из одного символа: по умолчанию строка, может стать символом.
    CharLit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifyError(pub String);

#[derive(Debug, Default, Clone)]
pub struct TypeTable {
    /// `None` — свободная переменная; `Some(Var(j))` — ссылка на другую переменную; `Some(t)` — конкретный тип.
    links: Vec<Option<Type>>,
    flex: Vec<Flex>,
}

impl TypeTable {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, flex: Flex) -> Type {
        let var = self.links.len();
        self.links.push(None);
        self.flex.push(flex);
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
            Type::Func(ps, r) => Type::Func(ps.iter().map(resolve).collect(), Box::new(resolve(r))),
            Type::Opt(x) => Type::Opt(Box::new(resolve(x))),
            _ => t.clone(),
        }
    }

    /// Связывает переменные, которые так и остались свободными, с типом литерала по умолчанию.
    pub fn realize_defaults(&mut self) {
        for i in 0..self.links.len() {
            if self.links[i].is_none() && self.flex[i] != Flex::None {
                self.links[i] = Some(Self::default_type(self.flex[i]));
            }
        }
    }

    fn default_type(flex: Flex) -> Type {
        match flex {
            Flex::IntLit => Type::Int,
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
            (Flex::None, other) | (other, Flex::None) => other,
            (Flex::IntLit, Flex::IntLit) => Flex::IntLit,
            (Flex::CharLit, Flex::CharLit) => Flex::CharLit,
            _ => return Err(UnifyError("число и строка".to_string())),
        };
        self.links[b] = Some(Type::Var(a));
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
        if let Type::Opt(inner) = &t
            && self.flex[var] != Flex::None
        {
            // литерал встретил «может отсутствовать»: он принимает тип по умолчанию и становится таким же
            let default = Self::default_type(self.flex[var]);
            self.links[var] = Some(Type::Opt(Box::new(default.clone())));
            return self.unify(&default, inner);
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
            (Flex::IntLit | Flex::CharLit, Type::Error) => {}
            (Flex::IntLit, Type::Int | Type::Float) => {}
            (Flex::IntLit, _) => {
                return Err(UnifyError(format!(
                    "числовой литерал не может быть {}",
                    name(&self.resolve_default(&t))
                )));
            }
            (Flex::CharLit, Type::Char | Type::Str) => {}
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
        let rebind = |this: &mut Self, var: Option<TVar>, t: Type| {
            if let Some(var) = var {
                this.links[var] = Some(t);
            }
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
            (Null, _) => {
                // «может отсутствовать» не вкладывается: готовый Opt не заворачивается ещё раз
                let optional = match b {
                    Opt(_) => b.clone(),
                    _ => Opt(Box::new(b.clone())),
                };
                // Null может быть литералом без переменной: тогда перевязывается переменная другой стороны
                rebind(self, var_a.or(var_b), optional);
                Ok(())
            }
            (_, Null) => {
                let optional = match a {
                    Opt(_) => a.clone(),
                    _ => Opt(Box::new(a.clone())),
                };
                // Null может быть литералом без переменной: тогда перевязывается переменная другой стороны
                rebind(self, var_b.or(var_a), optional);
                Ok(())
            }
            (Opt(x), Opt(y)) => self.unify(x, y),
            (Opt(x), _) => {
                self.unify(x, b)?;
                let inner = self.resolve(x);
                rebind(self, var_b, Opt(Box::new(inner)));
                Ok(())
            }
            (_, Opt(y)) => {
                self.unify(a, y)?;
                let inner = self.resolve(y);
                rebind(self, var_a, Opt(Box::new(inner)));
                Ok(())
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
            (Func(p1, r1), Func(p2, r2)) if p1.len() == p2.len() => {
                for (x, y) in p1.iter().zip(p2.iter()) {
                    self.unify(x, y)?;
                }
                self.unify(r1, r2)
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
        match t {
            Type::Var(v) => self.root_index(*v) == self.root_index(var),
            Type::List(x) | Type::Set(x) | Type::Opt(x) => self.occurs(x, var),
            Type::Tuple(xs) => xs.iter().any(|x| self.occurs(x, var)),
            Type::Dict(k, v) => self.occurs(k, var) || self.occurs(v, var),
            Type::Func(ps, r) => ps.iter().any(|p| self.occurs(p, var)) || self.occurs(r, var),
            _ => false,
        }
    }
}

/// Название типа для сообщений об ошибках.
pub fn name(t: &Type) -> String {
    use Type::*;
    match t {
        Int => "целое число".to_string(),
        Float => "дробное число".to_string(),
        Bool => "логическое значение".to_string(),
        Char => "символ".to_string(),
        Str => "строка".to_string(),
        Grid => "сетка".to_string(),
        RectIndex => "индекс точек".to_string(),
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
        Func(ps, r) => format!(
            "функция ({}) -> {}",
            ps.iter().map(name).collect::<Vec<_>>().join(", "),
            name(r)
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
        let lit = t.fresh_flex(Flex::IntLit);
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
        let int = t.fresh_flex(Flex::IntLit);
        let one_char = t.fresh_flex(Flex::CharLit);
        t.realize_defaults();
        assert_eq!(resolved(&t, &int), Type::Int);
        assert_eq!(resolved(&t, &one_char), Type::Str);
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
        let int = t.fresh_flex(Flex::IntLit);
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
        let lit = t.fresh_flex(Flex::IntLit);
        t.unify(&x, &lit).unwrap();
        assert_eq!(resolved(&t, &x), Type::Opt(Box::new(Type::Int)));

        // y = 5; y = null
        let y = t.fresh();
        let lit = t.fresh_flex(Flex::IntLit);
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
        let lit = t.fresh_flex(Flex::IntLit);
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
    fn structural_types() {
        let mut t = TypeTable::new();
        let e = t.fresh();
        t.unify(
            &Type::List(Box::new(e.clone())),
            &Type::List(Box::new(Type::Int)),
        )
        .unwrap();
        assert_eq!(resolved(&t, &e), Type::Int);

        let mut t = TypeTable::new();
        let err = t
            .unify(
                &Type::List(Box::new(Type::Int)),
                &Type::List(Box::new(Type::Str)),
            )
            .unwrap_err();
        assert_eq!(err.0, "целое число и строка");

        let mut t = TypeTable::new();
        let err = t
            .unify(
                &Type::Tuple(vec![Type::Int, Type::Int]),
                &Type::Tuple(vec![Type::Int]),
            )
            .unwrap_err();
        assert_eq!(
            err.0,
            "кортеж из целое число, целое число и кортеж из целое число"
        );
    }

    #[test]
    fn function_arity_must_match() {
        let mut t = TypeTable::new();
        let one = Type::Func(vec![Type::Int], Box::new(Type::Int));
        let two = Type::Func(vec![Type::Int, Type::Int], Box::new(Type::Int));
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
        let lit = t.fresh_flex(Flex::IntLit);
        t.unify(&res, &lit).unwrap();
        t.unify(&res, &Type::Never).unwrap();
        t.unify(&res, &Type::Float).unwrap();
        assert_eq!(resolved(&t, &res), Type::Float);
        assert_eq!(resolved(&t, &lit), Type::Float);

        // (fail("x") if cond else 1) * 0.5
        let mut t = TypeTable::new();
        let res = t.fresh();
        let lit = t.fresh_flex(Flex::IntLit);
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
        let elem = t.fresh_flex(Flex::IntLit);
        let list = Type::List(Box::new(elem));
        let lit = t.fresh_flex(Flex::IntLit);
        let err = t.unify(&lit, &list).unwrap_err();
        assert_eq!(
            err.0,
            "числовой литерал не может быть список из целое число"
        );
    }
}
