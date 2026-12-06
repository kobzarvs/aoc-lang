//! Синтаксическое дерево языка.

#[derive(Clone, Debug, PartialEq)]
pub struct PipeBind {
    pub input: Expr,
    pub optional: bool,
    pub var: String,
    pub internal: String,
    pub body: Expr,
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
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    Name(String),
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
}

impl ExprKind {
    pub(crate) fn for_each_child(&self, visit: &mut impl FnMut(&Expr)) {
        match self {
            ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand) => visit(operand),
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
            ExprKind::DoBlock { stmts, result } => {
                for stmt in stmts {
                    stmt.for_each_expr(&mut *visit);
                }
                if let Some(res) = result {
                    visit(res);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::It
            | ExprKind::Name(_) => {}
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
            StmtKind::FnDef { body, .. } => {
                for s in body {
                    s.for_each_expr(&mut *visit);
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

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub sections: Vec<Section>,
}

impl Program {
    pub fn section(&self, kind: SectionKind) -> Option<&Section> {
        self.sections.iter().find(|s| s.kind == kind)
    }
}
