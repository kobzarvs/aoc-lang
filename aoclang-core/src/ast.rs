//! Синтаксическое дерево языка.

use std::collections::{BTreeMap, HashSet};

use crate::types::FuncTier;

#[derive(Clone, Debug, PartialEq)]
pub struct PipeBind {
    pub input: Expr,
    pub optional: bool,
    pub var: String,
    pub internal: String,
    pub body: Expr,
}

pub fn int_lit_to_i64(neg: bool, mag: u128) -> Option<i64> {
    if neg {
        if mag == (i64::MAX as u128) + 1 {
            Some(i64::MIN)
        } else {
            i64::try_from(mag).ok().map(|v| -v)
        }
    } else {
        i64::try_from(mag).ok()
    }
}

pub fn int_lit_to_i128(neg: bool, mag: u128) -> Option<i128> {
    if neg {
        if mag == (1u128 << 127) {
            Some(i128::MIN)
        } else {
            i128::try_from(mag).ok().map(|v| -v)
        }
    } else {
        i128::try_from(mag).ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// Уникальный номер: по нему вывод типов хранит тип каждого выражения.
    pub id: usize,
    pub line: u32,
    pub col: u32,
    pub kind: ExprKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Int {
        neg: bool,
        mag: u128,
    },
    Float(f64),
    Str(String),
    /// A braced argument can denote a template only after receiver resolution.
    TemplateArg {
        literal: Box<Expr>,
        ordinary: Box<Expr>,
        error: Option<Box<crate::diag::CompileError>>,
    },
    Bool(bool),
    Null,
    Name(String),
    /// Квалифицированный путь к элементу модуля: `math::add`, `std::aoc::Grid`.
    Path(Vec<String>),
    /// Литерал структуры: `Point { x: 1, y: 2 }` или `m::Point { x: 1, y: 2 }`.
    StructLit {
        path: Vec<String>,
        fields: Vec<(String, Expr)>,
    },
    /// Обращение к полю без скобок: `g.w`, `g.rows`.
    Attr {
        recv: Box<Expr>,
        name: String,
    },
    Tuple(Vec<Expr>),
    List(Vec<Expr>),
    Dict(Vec<(Expr, Expr)>),
    Set(Vec<Expr>),
    Unary {
        op: UnOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Цепочка сравнений: `0 <= x < n` — `first`, затем пары «оператор, операнд».
    Compare {
        first: Box<Expr>,
        rest: Vec<(CmpOp, Expr)>,
    },
    Boolean {
        op: BoolOp,
        operands: Vec<Expr>,
    },
    Not(Box<Expr>),
    Call {
        func: Box<Expr>,
        args: Vec<Arg>,
    },
    Method {
        recv: Box<Expr>,
        name: String,
        args: Vec<Arg>,
    },
    /// `a[i]`; для `a[i, j]` в `index` лежит кортеж.
    Index {
        recv: Box<Expr>,
        index: Box<Expr>,
    },
    /// `m[k, default=expr]`: чтение по ключу со значением по умолчанию.
    IndexDefault {
        recv: Box<Expr>,
        index: Box<Expr>,
        default: Box<Expr>,
    },
    Slice {
        recv: Box<Expr>,
        start: Option<Box<Expr>>,
        stop: Option<Box<Expr>>,
        step: Option<Box<Expr>>,
    },
    /// Диапазон `start..stop` или `start..=stop`.
    Range {
        start: Box<Expr>,
        stop: Box<Expr>,
        inclusive: bool,
    },
    /// Постфиксный `!`: извлечение значения из `Option`.
    Unwrap(Box<Expr>),
    /// Постфиксный `?`: распространение ошибки/null из `Result<T, E>` или `Opt<T>`.
    Try(Box<Expr>),
    /// Значение по умолчанию для `Option`: `a ?? b`.
    Coalesce {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Ключевое слово `it` — текущее значение шага конвейера.
    It,
    /// Конвейер: `lhs |> rhs`, `lhs |?> rhs`, `lhs |>> rhs`, `lhs |?>> rhs`.
    Pipe {
        op: PipeOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        rhs_paren: bool,
    },
    /// Пониженное связывание конвейера (создаётся на этапе вывода типов для шагов с `it` и `|?>`).
    PipeBind(Box<PipeBind>),
    Lambda {
        params: Vec<String>,
        body: Box<Expr>,
    },
    IfExp {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
    },
    /// Выражение сопоставления с образцом: `match expr { pat => expr, ... }`.
    Match {
        subject: Box<Expr>,
        arms: Vec<MatchExprArm>,
    },
    /// Списковое включение: `[expr for pat in iter [if cond] ...]`.
    Comprehension {
        expr: Box<Expr>,
        clauses: Vec<CompClause>,
    },
    /// Включение множества: `{expr for pat in iter [if cond] ...}`.
    SetComp {
        expr: Box<Expr>,
        clauses: Vec<CompClause>,
    },
    /// Словарное включение: `{key: value for pat in iter [if cond] ...}`.
    DictComp {
        key: Box<Expr>,
        value: Box<Expr>,
        clauses: Vec<CompClause>,
    },
    /// Блок-выражение: `do { stmt; ...; [expr] }` (однострочное или многострочное).
    DoBlock {
        stmts: Vec<Stmt>,
        result: Option<Box<Expr>>,
    },
    /// Небезопасный блок-выражение: `unsafe { ... }` / `unsafe: ...`.
    UnsafeBlock {
        stmts: Vec<Stmt>,
        result: Option<Box<Expr>>,
    },
    /// Асинхронный блок: `async { ... }` / `async move { ... }`.
    AsyncBlock {
        is_move: bool,
        stmts: Vec<Stmt>,
        result: Option<Box<Expr>>,
    },
    /// Ожидание Future: `expr.await`.
    Await(Box<Expr>),
    /// Явное приведение типа: `expr as Type`.
    Cast {
        expr: Box<Expr>,
        ty: TypeExpr,
    },
    /// Вызов Rust-макроса: `println!(...)`, `serde_json::json!(...)`.
    MacroCall {
        path: Vec<String>,
        raw_args: String,
    },
}

impl ExprKind {
    pub(crate) fn for_each_child(&self, visit: &mut impl FnMut(&Expr)) {
        match self {
            ExprKind::TemplateArg {
                literal, ordinary, ..
            } => {
                visit(literal);
                visit(ordinary);
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Try(operand)
            | ExprKind::Await(operand)
            | ExprKind::Cast { expr: operand, .. } => visit(operand),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Coalesce { lhs, rhs }
            | ExprKind::Pipe { lhs, rhs, .. } => {
                visit(lhs);
                visit(rhs);
            }
            ExprKind::PipeBind(pb) => {
                visit(&pb.input);
                visit(&pb.body);
            }
            ExprKind::Range { start, stop, .. } => {
                visit(start);
                visit(stop);
            }
            ExprKind::Compare { first, rest } => {
                visit(first);
                rest.iter().for_each(|(_, e)| visit(e));
            }
            ExprKind::Boolean { operands, .. } => operands.iter().for_each(&mut *visit),
            ExprKind::Call { func, args } => {
                visit(func);
                args.iter().for_each(|a| visit(&a.value));
            }
            ExprKind::Method { recv, args, .. } => {
                visit(recv);
                args.iter().for_each(|a| visit(&a.value));
            }
            ExprKind::Index { recv, index } => {
                visit(recv);
                visit(index);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                visit(recv);
                visit(index);
                visit(default);
            }
            ExprKind::Attr { recv, .. } => visit(recv),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                visit(recv);
                start.iter().for_each(|e| visit(e));
                stop.iter().for_each(|e| visit(e));
                step.iter().for_each(|e| visit(e));
            }
            ExprKind::List(items) | ExprKind::Set(items) | ExprKind::Tuple(items) => {
                items.iter().for_each(&mut *visit);
            }
            ExprKind::Dict(pairs) => pairs.iter().for_each(|(k, v)| {
                visit(k);
                visit(v);
            }),
            ExprKind::Lambda { body, .. } => visit(body),
            ExprKind::Comprehension { expr, clauses } | ExprKind::SetComp { expr, clauses } => {
                visit(expr);
                for clause in clauses {
                    visit(&clause.iter);
                    clause.cond.iter().for_each(&mut *visit);
                }
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                visit(key);
                visit(value);
                for clause in clauses {
                    visit(&clause.iter);
                    clause.cond.iter().for_each(&mut *visit);
                }
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                visit(cond);
                visit(then);
                visit(otherwise);
            }
            ExprKind::Match { subject, arms } => {
                visit(subject);
                for arm in arms {
                    arm.guard.iter().for_each(&mut *visit);
                    visit(&arm.body);
                }
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                for stmt in stmts {
                    stmt.for_each_expr(&mut *visit);
                }
                if let Some(res) = result {
                    visit(res);
                }
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, val) in fields {
                    visit(val);
                }
            }
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::It
            | ExprKind::Name(_)
            | ExprKind::Path(_)
            | ExprKind::MacroCall { .. } => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompClause {
    pub pattern: Pattern,
    pub iter: Expr,
    pub cond: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatchPat {
    Wild,
    Name(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Null,
    Tuple(Vec<MatchPat>),
    List {
        prefix: Vec<MatchPat>,
        rest: Option<Box<MatchPat>>,
    },
    Range {
        lo: i64,
        hi: i64,
        inclusive: bool,
    },
    Or(Vec<MatchPat>),
    Parse {
        template: String,
        parts: Vec<crate::template::TemplatePart>,
        inner: Option<Box<MatchPat>>,
    },
    Variant {
        path: Vec<String>,
        args: Vec<MatchPat>,
    },
    Struct {
        path: Vec<String>,
        fields: Vec<(String, MatchPat)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchExprArm {
    pub line: u32,
    pub pat: MatchPat,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchStmtArm {
    pub line: u32,
    pub pat: MatchPat,
    pub guard: Option<Expr>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arg {
    /// Имя для аргумента вида `key=…`; у позиционных — `None`.
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipeOp {
    /// `|>` — применить шаг к значению.
    Value,
    /// `|?>` — применить шаг к необязательному значению (пропуск при `null`).
    OptValue,
    /// `|>>` — применить шаг к каждому элементу списка (`map`).
    Map,
    /// `|?>>` — применить шаг к каждому элементу списка, пропуская `null` (`filter_map`).
    FilterMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Concat,
    Exclude,
    Intersect,
    Union,
    SymDiff,
    Shl,
    Shr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    And,
    Or,
}

/// Имена в цикле `for` и включениях. Поле `paren` отличает `for a, b in xs` от `for (a, b) in xs`:
/// в скобках — всегда разбор элемента на части, без скобок — по типу элемента.
#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    Wild,
    Name(String),
    Tuple { parts: Vec<Pattern>, paren: bool },
}

/// Условие в `if`, `elif` и `while`: обычное выражение или распаковка `pat = opt_expr`.
#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    Expr(Expr),
    Let { pattern: Pattern, value: Expr },
}

impl Cond {
    pub fn expr(&self) -> &Expr {
        match self {
            Self::Expr(e) | Self::Let { value: e, .. } => e,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    /// Уникальный номер оператора в программе.
    pub id: usize,
    pub line: u32,
    pub kind: StmtKind,
}

impl Stmt {
    pub(crate) fn for_each_expr(&self, visit: &mut impl FnMut(&Expr)) {
        match &self.kind {
            StmtKind::Assign { targets, value } => {
                targets.iter().for_each(&mut *visit);
                visit(value);
            }
            StmtKind::TypedAssign { value, .. } => visit(value),
            StmtKind::AugAssign { target, value, .. } => {
                visit(target);
                visit(value);
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => visit(e),
            StmtKind::Return(opt) => {
                if let Some(e) = opt {
                    visit(e);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    visit(cond.expr());
                    for s in body {
                        s.for_each_expr(&mut *visit);
                    }
                }
                if let Some(body) = otherwise {
                    for s in body {
                        s.for_each_expr(&mut *visit);
                    }
                }
            }
            StmtKind::Match { subject, arms } => {
                visit(subject);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        visit(g);
                    }
                    for s in &arm.body {
                        s.for_each_expr(&mut *visit);
                    }
                }
            }
            StmtKind::While { cond, body } => {
                visit(cond.expr());
                for s in body {
                    s.for_each_expr(&mut *visit);
                }
            }
            StmtKind::For { iter, body, .. } => {
                visit(iter);
                for s in body {
                    s.for_each_expr(&mut *visit);
                }
            }
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                for s in body {
                    s.for_each_expr(&mut *visit);
                }
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                for s in body {
                    s.for_each_expr(&mut *visit);
                }
                if let Some(alt) = otherwise {
                    for s in alt {
                        s.for_each_expr(&mut *visit);
                    }
                }
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    /// `targets` — несколько имён для `x, y = …`; вложенный кортеж остаётся одним элементом.
    Assign {
        targets: Vec<Expr>,
        value: Expr,
    },
    /// Явное связывание с опциональной аннотацией типа: `let x = 1`, `x: u8 = 1`, `let x: u8 = -1`.
    TypedAssign {
        name: String,
        is_let: bool,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    AugAssign {
        target: Expr,
        op: BinOp,
        value: Expr,
    },
    Expr(Expr),
    If {
        arms: Vec<(Cond, Vec<Stmt>)>,
        otherwise: Option<Vec<Stmt>>,
    },
    Match {
        subject: Expr,
        arms: Vec<MatchStmtArm>,
    },
    While {
        cond: Cond,
        body: Vec<Stmt>,
    },
    For {
        pattern: Pattern,
        iter: Expr,
        body: Vec<Stmt>,
    },
    FnDef {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    Pass,
    Assert(Expr),
    Unsafe {
        body: Vec<Stmt>,
    },
    When {
        is_cfg: bool,
        cond: WhenCond,
        body: Vec<Stmt>,
        otherwise: Option<Vec<Stmt>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Const,
    Common,
    Part1,
    Part2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub kind: SectionKind,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportRoot {
    /// Локальный путь `./...` или `../...`.
    Local(String),
    /// Имя пакета: `std`, `rust`, `c`, `cpp` или зависимость из `aoclang.toml`.
    Package(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportSpec {
    /// `import ./math` или `import ./math as m` или `import std::aoc::Grid`.
    Module { alias: Option<String> },
    /// `import std::aoc::*`.
    Glob,
    /// `import ./graph.{bfs_grid, shortest_path as sp}`.
    Items(Vec<ImportItem>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportItem {
    pub path: Vec<String>,
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDecl {
    pub line: u32,
    pub col: u32,
    pub is_pub: bool,
    pub root: ImportRoot,
    pub sub_path: Vec<String>,
    pub spec: ImportSpec,
}

/// Атрибут `@repr(C)`, `@derive(Clone, Debug)`, `@sync`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub line: u32,
    pub name: String,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OwnershipMode {
    #[default]
    Default,
    Mut,
    Own,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericParam {
    pub name: String,
    pub bounds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeExpr {
    Named {
        path: Vec<String>,
        args: Vec<TypeExpr>,
    },
    Opt(Box<TypeExpr>),
    Tuple(Vec<TypeExpr>),
    Slice {
        elem: Box<TypeExpr>,
        mutable: bool,
    },
    StrSlice,
    Array {
        elem: Box<TypeExpr>,
        len: usize,
    },
    FnPtr {
        tier: FuncTier,
        params: Vec<TypeExpr>,
        ret: Option<Box<TypeExpr>>,
    },
    Ptr {
        mutable: bool,
        inner: Box<TypeExpr>,
    },
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamAnnot {
    pub name: String,
    pub ownership: OwnershipMode,
    pub ty: Option<TypeExpr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FnSig {
    pub attrs: Vec<Attr>,
    pub generics: Vec<GenericParam>,
    pub params: Vec<ParamAnnot>,
    pub ret: Option<TypeExpr>,
    pub tier: Option<FuncTier>,
    pub is_unsafe: bool,
    pub is_async: bool,
    pub extern_abi: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDecl {
    pub line: u32,
    pub is_pub: bool,
    pub name: String,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructDecl {
    pub id: usize,
    pub line: u32,
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnumVariantKind {
    Unit,
    Tuple(Vec<TypeExpr>),
    Struct(Vec<FieldDecl>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariant {
    pub line: u32,
    pub name: String,
    pub kind: EnumVariantKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDecl {
    pub id: usize,
    pub line: u32,
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<EnumVariant>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImplBlock {
    pub id: usize,
    pub line: u32,
    pub generics: Vec<GenericParam>,
    pub target: String,
    pub type_args: Vec<TypeExpr>,
    pub methods: Vec<(bool, Stmt)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeAliasDecl {
    pub id: usize,
    pub line: u32,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub target: TypeExpr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstDecl {
    pub id: usize,
    pub line: u32,
    pub is_pub: bool,
    pub name: String,
    pub ty_hint: Option<String>,
    pub ty_expr: Option<TypeExpr>,
    pub value: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TestDecl {
    pub id: usize,
    pub line: u32,
    pub desc: String,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhenCond {
    KeyVal { key: String, value: String },
    Flag(String),
    All(Vec<WhenCond>),
    Any(Vec<WhenCond>),
    Not(Box<WhenCond>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WhenItem {
    pub id: usize,
    pub line: u32,
    pub is_cfg: bool,
    pub cond: WhenCond,
    pub then_imports: Vec<ImportDecl>,
    pub then_items: Vec<TopItem>,
    pub else_imports: Vec<ImportDecl>,
    pub else_items: Vec<TopItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExternFnDecl {
    pub id: usize,
    pub line: u32,
    pub name: String,
    pub sig: FnSig,
    pub is_variadic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExternItem {
    Fn(ExternFnDecl),
    Static {
        line: u32,
        name: String,
        mutable: bool,
        ty: TypeExpr,
    },
    Type {
        line: u32,
        name: String,
        is_opaque: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExternBlock {
    pub id: usize,
    pub line: u32,
    pub abi: String,
    pub items: Vec<ExternItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnionDecl {
    pub id: usize,
    pub line: u32,
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitfieldField {
    pub line: u32,
    pub name: String,
    pub bits: u8,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitfieldDecl {
    pub id: usize,
    pub line: u32,
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    pub name: String,
    pub backing: TypeExpr,
    pub fields: Vec<BitfieldField>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TopItem {
    Const(ConstDecl),
    Fn { is_pub: bool, stmt: Stmt },
    Struct(StructDecl),
    Enum(EnumDecl),
    Impl(ImplBlock),
    TypeAlias(TypeAliasDecl),
    Test(TestDecl),
    Union(UnionDecl),
    Bitfield(BitfieldDecl),
    Extern(ExternBlock),
    When(WhenItem),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub imports: Vec<ImportDecl>,
    pub sections: Vec<Section>,
    pub items: Vec<TopItem>,
    /// Явные сигнатуры функций (`pub fn`, методы `impl`, аннотированные `fn`) по `Stmt::id`.
    pub fn_sigs: BTreeMap<usize, FnSig>,
    /// `Stmt::id` и `Expr::id`, находящиеся внутри активной ветки `when target(pointer_width = "64")`.
    pub ptr64_ids: HashSet<usize>,
}

impl Program {
    pub fn section(&self, kind: SectionKind) -> Option<&Section> {
        self.sections.iter().find(|s| s.kind == kind)
    }

    /// Возвращает `(next_expr_id, next_stmt_id)` строго больше всех `id` в этом AST.
    pub fn next_free_ids(&self) -> (usize, usize) {
        fn visit_expr(e: &Expr, next_expr: &mut usize, next_stmt: &mut usize) {
            *next_expr = (*next_expr).max(e.id + 1);
            if let ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } = &e.kind
            {
                for s in stmts {
                    visit_stmt(s, next_expr, next_stmt);
                }
                if let Some(res) = result {
                    visit_expr(res, next_expr, next_stmt);
                }
                return;
            }
            e.kind
                .for_each_child(&mut |child| visit_expr(child, next_expr, next_stmt));
        }

        fn visit_stmt(s: &Stmt, next_expr: &mut usize, next_stmt: &mut usize) {
            *next_stmt = (*next_stmt).max(s.id + 1);
            s.for_each_expr(&mut |e| visit_expr(e, next_expr, next_stmt));
            match &s.kind {
                StmtKind::If { arms, otherwise } => {
                    for (_, body) in arms {
                        for inner in body {
                            visit_stmt(inner, next_expr, next_stmt);
                        }
                    }
                    if let Some(body) = otherwise {
                        for inner in body {
                            visit_stmt(inner, next_expr, next_stmt);
                        }
                    }
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        for inner in &arm.body {
                            visit_stmt(inner, next_expr, next_stmt);
                        }
                    }
                }
                StmtKind::While { body, .. }
                | StmtKind::For { body, .. }
                | StmtKind::FnDef { body, .. }
                | StmtKind::Unsafe { body } => {
                    for inner in body {
                        visit_stmt(inner, next_expr, next_stmt);
                    }
                }
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    for inner in body {
                        visit_stmt(inner, next_expr, next_stmt);
                    }
                    if let Some(alt) = otherwise {
                        for inner in alt {
                            visit_stmt(inner, next_expr, next_stmt);
                        }
                    }
                }
                StmtKind::Assign { .. }
                | StmtKind::TypedAssign { .. }
                | StmtKind::AugAssign { .. }
                | StmtKind::Expr(_)
                | StmtKind::Assert(_)
                | StmtKind::Return(_)
                | StmtKind::Break
                | StmtKind::Continue
                | StmtKind::Pass => {}
            }
        }

        let (mut next_expr, mut next_stmt) = (0usize, 0usize);
        for section in &self.sections {
            for stmt in &section.body {
                visit_stmt(stmt, &mut next_expr, &mut next_stmt);
            }
        }
        for item in &self.items {
            match item {
                TopItem::Const(c) => {
                    next_stmt = next_stmt.max(c.id + 1);
                    visit_expr(&c.value, &mut next_expr, &mut next_stmt);
                }
                TopItem::Fn { stmt, .. } => {
                    visit_stmt(stmt, &mut next_expr, &mut next_stmt);
                }
                TopItem::Struct(s) => {
                    next_stmt = next_stmt.max(s.id + 1);
                }
                TopItem::Enum(e) => {
                    next_stmt = next_stmt.max(e.id + 1);
                }
                TopItem::Impl(imp) => {
                    next_stmt = next_stmt.max(imp.id + 1);
                    for (_, stmt) in &imp.methods {
                        visit_stmt(stmt, &mut next_expr, &mut next_stmt);
                    }
                }
                TopItem::TypeAlias(a) => {
                    next_stmt = next_stmt.max(a.id + 1);
                }
                TopItem::Test(t) => {
                    next_stmt = next_stmt.max(t.id + 1);
                    for stmt in &t.body {
                        visit_stmt(stmt, &mut next_expr, &mut next_stmt);
                    }
                }
                TopItem::Union(u) => {
                    next_stmt = next_stmt.max(u.id + 1);
                }
                TopItem::Bitfield(b) => {
                    next_stmt = next_stmt.max(b.id + 1);
                }
                TopItem::Extern(eb) => {
                    next_stmt = next_stmt.max(eb.id + 1);
                    for it in &eb.items {
                        if let ExternItem::Fn(ef) = it {
                            next_stmt = next_stmt.max(ef.id + 1);
                        }
                    }
                }
                TopItem::When(w) => {
                    next_stmt = next_stmt.max(w.id + 1);
                    fn visit_top_vec(
                        items: &[TopItem],
                        next_expr: &mut usize,
                        next_stmt: &mut usize,
                    ) {
                        for it in items {
                            match it {
                                TopItem::Const(c) => {
                                    *next_stmt = (*next_stmt).max(c.id + 1);
                                    visit_expr(&c.value, next_expr, next_stmt);
                                }
                                TopItem::Fn { stmt, .. } => visit_stmt(stmt, next_expr, next_stmt),
                                TopItem::Struct(s) => *next_stmt = (*next_stmt).max(s.id + 1),
                                TopItem::Enum(e) => *next_stmt = (*next_stmt).max(e.id + 1),
                                TopItem::Impl(imp) => {
                                    *next_stmt = (*next_stmt).max(imp.id + 1);
                                    for (_, stmt) in &imp.methods {
                                        visit_stmt(stmt, next_expr, next_stmt);
                                    }
                                }
                                TopItem::TypeAlias(a) => *next_stmt = (*next_stmt).max(a.id + 1),
                                TopItem::Test(t) => {
                                    *next_stmt = (*next_stmt).max(t.id + 1);
                                    for stmt in &t.body {
                                        visit_stmt(stmt, next_expr, next_stmt);
                                    }
                                }
                                TopItem::Union(u) => *next_stmt = (*next_stmt).max(u.id + 1),
                                TopItem::Bitfield(b) => *next_stmt = (*next_stmt).max(b.id + 1),
                                TopItem::Extern(eb) => {
                                    *next_stmt = (*next_stmt).max(eb.id + 1);
                                    for it in &eb.items {
                                        if let ExternItem::Fn(ef) = it {
                                            *next_stmt = (*next_stmt).max(ef.id + 1);
                                        }
                                    }
                                }
                                TopItem::When(w2) => {
                                    *next_stmt = (*next_stmt).max(w2.id + 1);
                                    visit_top_vec(&w2.then_items, next_expr, next_stmt);
                                    visit_top_vec(&w2.else_items, next_expr, next_stmt);
                                }
                            }
                        }
                    }
                    visit_top_vec(&w.then_items, &mut next_expr, &mut next_stmt);
                    visit_top_vec(&w.else_items, &mut next_expr, &mut next_stmt);
                }
            }
        }
        (next_expr, next_stmt)
    }
}

/// Internal call target that cannot be spelled by a source identifier.
pub(crate) const INTERPOLATION_STR: &str = "<interpolation:str>";
