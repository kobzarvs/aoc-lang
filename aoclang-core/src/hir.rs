//! Лёгкий MIR-подобный слой HIR между выводом типов (`infer`/`params`) и кодогенерацией.
//!
//! В Phase 0 `lower_program` строит детерминированное типизированное представление программы
//! со спанами (`SpanInfo`) для последующей модульной компиляции, проверки ограничений доменов
//! и генерации карт соответствия `.aocmap`.

use std::collections::BTreeMap;

use crate::ast::{
    self, BinOp, BoolOp, CmpOp, Expr, ExprKind, MatchPat, Pattern, PipeOp, SectionKind, Stmt,
    StmtKind, TopItem, UnOp,
};
use crate::infer::{Analysis, ParamMode, Scope};
use crate::params::ParamAnalysis;
use crate::types::{Type, TypeTable};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SpanInfo {
    pub file_id: u32,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirType {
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
    Float,
    F32,
    Bool,
    Char,
    Str,
    Bytes,
    StrSlice,
    Slice {
        elem: Box<HirType>,
        mutable: bool,
    },
    Array {
        elem: Box<HirType>,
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
    Never,
    Null,
    Error,
    List(Box<HirType>),
    Tuple(Vec<HirType>),
    Dict(Box<HirType>, Box<HirType>),
    Set(Box<HirType>),
    Struct {
        id: crate::types::TypeId,
        args: Vec<HirType>,
    },
    Enum {
        id: crate::types::TypeId,
        args: Vec<HirType>,
    },
    Result(Box<HirType>, Box<HirType>),
    Generic(String),
    Func {
        tier: crate::types::FuncTier,
        params: Vec<HirType>,
        ret: Box<HirType>,
    },
    Ptr {
        mutable: bool,
        inner: Box<HirType>,
    },
    NonNull(Box<HirType>),
    CStr,
    CString,
    Opaque(crate::types::TypeId),
    ForeignRust {
        path: String,
        args: Vec<HirType>,
        copy: bool,
        send_sync: bool,
    },
    Future(Box<HirType>),
    Opt(Box<HirType>),
    UnknownVar(usize),
}

impl HirType {
    pub fn contains_local_func(&self) -> bool {
        match self {
            Self::Func {
                tier: crate::types::FuncTier::Local,
                ..
            } => true,
            Self::Func { params, ret, .. } => {
                params.iter().any(Self::contains_local_func) || ret.contains_local_func()
            }
            Self::List(t)
            | Self::Set(t)
            | Self::Opt(t)
            | Self::Slice { elem: t, .. }
            | Self::Array { elem: t, .. }
            | Self::Ptr { inner: t, .. }
            | Self::NonNull(t)
            | Self::Future(t) => t.contains_local_func(),
            Self::Tuple(ts) => ts.iter().any(Self::contains_local_func),
            Self::Dict(k, v) | Self::Result(k, v) => {
                k.contains_local_func() || v.contains_local_func()
            }
            Self::Struct { args, .. }
            | Self::Enum { args, .. }
            | Self::ForeignRust { args, .. } => args.iter().any(Self::contains_local_func),
            _ => false,
        }
    }

    pub fn is_scoped_borrow(&self) -> bool {
        match self {
            Self::Slice { .. } | Self::StrSlice | Self::CStr => true,
            Self::Opt(inner)
            | Self::List(inner)
            | Self::Set(inner)
            | Self::Array { elem: inner, .. }
            | Self::Future(inner) => inner.is_scoped_borrow(),
            Self::Tuple(items) => items.iter().any(Self::is_scoped_borrow),
            Self::Dict(k, v) | Self::Result(k, v) => k.is_scoped_borrow() || v.is_scoped_borrow(),
            Self::Struct { args, .. } | Self::Enum { args, .. } => {
                args.iter().any(Self::is_scoped_borrow)
            }
            Self::ForeignRust { path, args, .. } => {
                path.ends_with("MutexGuard")
                    || path.ends_with("RwLockReadGuard")
                    || path.ends_with("RwLockWriteGuard")
                    || path.ends_with("Ref")
                    || path.ends_with("RefMut")
                    || args.iter().any(Self::is_scoped_borrow)
            }
            _ => false,
        }
    }

    pub fn from_type(ty: &Type, table: &TypeTable) -> Self {
        let resolved = table.resolve_default(ty);
        Self::from_resolved(&resolved)
    }

    fn from_resolved(ty: &Type) -> Self {
        match ty {
            Type::Int => Self::Int,
            Type::I8 => Self::I8,
            Type::I16 => Self::I16,
            Type::I32 => Self::I32,
            Type::I128 => Self::I128,
            Type::Isize => Self::Isize,
            Type::U8 => Self::U8,
            Type::U16 => Self::U16,
            Type::U32 => Self::U32,
            Type::U64 => Self::U64,
            Type::U128 => Self::U128,
            Type::Usize => Self::Usize,
            Type::Float => Self::Float,
            Type::F32 => Self::F32,
            Type::Bool => Self::Bool,
            Type::Char => Self::Char,
            Type::Str => Self::Str,
            Type::Bytes => Self::Bytes,
            Type::StrSlice => Self::StrSlice,
            Type::Slice { elem, mutable } => Self::Slice {
                elem: Box::new(Self::from_resolved(elem)),
                mutable: *mutable,
            },
            Type::Array { elem, len } => Self::Array {
                elem: Box::new(Self::from_resolved(elem)),
                len: *len,
            },
            Type::Grid => Self::Grid,
            Type::RectIndex => Self::RectIndex,
            Type::Bits => Self::Bits,
            Type::VisScene => Self::VisScene,
            Type::AABox(d) => Self::AABox(*d),
            Type::Segment(d) => Self::Segment(*d),
            Type::Ray(d) => Self::Ray(*d),
            Type::Line(d) => Self::Line(*d),
            Type::Ball(d) => Self::Ball(*d),
            Type::Unit => Self::Unit,
            Type::Never => Self::Never,
            Type::Null => Self::Null,
            Type::Error => Self::Error,
            Type::List(inner) => Self::List(Box::new(Self::from_resolved(inner))),
            Type::Tuple(items) => Self::Tuple(items.iter().map(Self::from_resolved).collect()),
            Type::Dict(k, v) => Self::Dict(
                Box::new(Self::from_resolved(k)),
                Box::new(Self::from_resolved(v)),
            ),
            Type::Set(inner) => Self::Set(Box::new(Self::from_resolved(inner))),
            Type::Struct { id, args } => Self::Struct {
                id: *id,
                args: args.iter().map(Self::from_resolved).collect(),
            },
            Type::Enum { id, args } => Self::Enum {
                id: *id,
                args: args.iter().map(Self::from_resolved).collect(),
            },
            Type::Result(ok, err) => Self::Result(
                Box::new(Self::from_resolved(ok)),
                Box::new(Self::from_resolved(err)),
            ),
            Type::Generic(n) => Self::Generic(n.clone()),
            Type::Func { tier, params, ret } => Self::Func {
                tier: *tier,
                params: params.iter().map(Self::from_resolved).collect(),
                ret: Box::new(Self::from_resolved(ret)),
            },
            Type::Ptr { mutable, inner } => Self::Ptr {
                mutable: *mutable,
                inner: Box::new(Self::from_resolved(inner)),
            },
            Type::NonNull(inner) => Self::NonNull(Box::new(Self::from_resolved(inner))),
            Type::CStr => Self::CStr,
            Type::CString => Self::CString,
            Type::Opaque(id) => Self::Opaque(*id),
            Type::ForeignRust {
                path,
                args,
                copy,
                send_sync,
            } => Self::ForeignRust {
                path: path.clone(),
                args: args.iter().map(Self::from_resolved).collect(),
                copy: *copy,
                send_sync: *send_sync,
            },
            Type::Future(inner) => Self::Future(Box::new(Self::from_resolved(inner))),
            Type::Opt(inner) => Self::Opt(Box::new(Self::from_resolved(inner))),
            Type::Var(id) => Self::UnknownVar(*id),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirProgram {
    pub modules: Vec<HirModule>,
    pub entry_module: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirModule {
    pub file_id: u32,
    pub name: String,
    pub constants: Vec<String>,
    pub const_body: Option<HirBody>,
    pub common_vars: Vec<(String, HirType)>,
    pub common_body: Option<HirBody>,
    pub functions: Vec<HirFn>,
    pub part1: Option<HirBody>,
    pub part2: Option<HirBody>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirParam {
    pub name: String,
    pub ty: HirType,
    pub mode: ParamMode,
    pub span: SpanInfo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirFn {
    pub owner: Scope,
    pub name: String,
    pub params: Vec<HirParam>,
    pub ret: HirType,
    pub may_return_null: bool,
    pub common_reads: Vec<String>,
    pub is_isr: bool,
    pub irql_level: Option<u32>,
    pub is_extern_c: bool,
    pub body: HirBody,
    pub span: SpanInfo,
}

/// Разбирает значение атрибута `@irql(level)` в числовой уровень IRQL.
pub fn parse_irql_level(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if let Ok(n) = trimmed.parse::<u32>() {
        return Some(n);
    }
    match trimmed.to_ascii_uppercase().as_str() {
        "PASSIVE_LEVEL" | "PASSIVE" => Some(0),
        "APC_LEVEL" | "APC" => Some(1),
        "DISPATCH_LEVEL" | "DISPATCH" => Some(2),
        "DIRQL" | "DEVICE_LEVEL" | "ISR" => Some(3),
        "HIGH_LEVEL" | "HIGH" => Some(31),
        _ => None,
    }
}

/// Извлекает флаги `@isr` и `@irql(...)` из списка атрибутов.
pub fn extract_isr_and_irql(attrs: &[ast::Attr]) -> (bool, Option<u32>) {
    let mut is_isr = false;
    let mut irql = None;
    for attr in attrs {
        match attr.name.as_str() {
            "isr" => is_isr = true,
            "irql" => {
                if let Some(arg) = attr.args.first()
                    && let Some(lvl) = parse_irql_level(arg)
                {
                    irql = Some(lvl);
                }
            }
            _ => {}
        }
    }
    (is_isr, irql)
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirLocal {
    pub name: String,
    pub ty: HirType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirBody {
    pub locals: Vec<HirLocal>,
    pub stmts: Vec<HirStmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HirPlace {
    Local {
        name: String,
        resolved_name: String,
        ty: HirType,
        span: SpanInfo,
    },
    Index {
        base: Box<HirPlace>,
        index: Box<HirExpr>,
        ty: HirType,
        span: SpanInfo,
    },
    TupleField {
        base: Box<HirPlace>,
        index: usize,
        ty: HirType,
        span: SpanInfo,
    },
    Attr {
        base: Box<HirPlace>,
        name: String,
        ty: HirType,
        span: SpanInfo,
    },
    DerefExpr {
        expr: Box<HirExpr>,
        span: SpanInfo,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirStmt {
    pub id: usize,
    pub span: SpanInfo,
    pub kind: HirStmtKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HirCond {
    Expr(HirExpr),
    Let {
        pattern: Pattern,
        bound_vars: Vec<String>,
        payload_ty: HirType,
        value: HirExpr,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirMatchStmtArm {
    pub span: SpanInfo,
    pub pat: MatchPat,
    pub guard: Option<HirExpr>,
    pub body: Vec<HirStmt>,
    pub var_map: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirMatchExprArm {
    pub span: SpanInfo,
    pub pat: MatchPat,
    pub guard: Option<HirExpr>,
    pub body: HirExpr,
    pub var_map: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HirStmtKind {
    Assign {
        targets: Vec<HirPlace>,
        value: HirExpr,
    },
    TypedAssign {
        name: String,
        ty: HirType,
        value: HirExpr,
    },
    AugAssign {
        target: HirPlace,
        op: BinOp,
        value: HirExpr,
    },
    Expr(HirExpr),
    If {
        arms: Vec<(HirCond, Vec<HirStmt>)>,
        otherwise: Option<Vec<HirStmt>>,
    },
    Match {
        subject: HirExpr,
        arms: Vec<HirMatchStmtArm>,
    },
    While {
        cond: HirCond,
        body: Vec<HirStmt>,
    },
    For {
        pattern: Pattern,
        loop_vars: Vec<String>,
        elem_ty: HirType,
        iter: HirExpr,
        body: Vec<HirStmt>,
    },
    FnDecl {
        name: String,
    },
    Return(Option<HirExpr>),
    Break,
    Continue,
    Pass,
    Assert(HirExpr),
    Unsafe {
        body: Vec<HirStmt>,
    },
    When {
        body: Vec<HirStmt>,
        otherwise: Option<Vec<HirStmt>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirArg {
    pub name: Option<String>,
    pub value: HirExpr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirCompClause {
    pub pattern: Pattern,
    pub bound_vars: Vec<String>,
    pub elem_ty: HirType,
    pub iter: HirExpr,
    pub cond: Option<HirExpr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HirExpr {
    pub id: usize,
    pub ty: HirType,
    pub span: SpanInfo,
    pub kind: HirExprKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HirExprKind {
    Int {
        neg: bool,
        mag: u128,
    },
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    It,
    Name {
        name: String,
        resolved_name: String,
    },
    Attr {
        recv: Box<HirExpr>,
        name: String,
    },
    Tuple(Vec<HirExpr>),
    List(Vec<HirExpr>),
    Dict(Vec<(HirExpr, HirExpr)>),
    Set(Vec<HirExpr>),
    Unary {
        op: UnOp,
        operand: Box<HirExpr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<HirExpr>,
        rhs: Box<HirExpr>,
    },
    Compare {
        first: Box<HirExpr>,
        rest: Vec<(CmpOp, HirExpr)>,
    },
    Boolean {
        op: BoolOp,
        operands: Vec<HirExpr>,
    },
    Not(Box<HirExpr>),
    Call {
        func: Box<HirExpr>,
        args: Vec<HirArg>,
    },
    Method {
        recv: Box<HirExpr>,
        name: String,
        args: Vec<HirArg>,
    },
    Index {
        recv: Box<HirExpr>,
        index: Box<HirExpr>,
    },
    IndexDefault {
        recv: Box<HirExpr>,
        index: Box<HirExpr>,
        default: Box<HirExpr>,
    },
    Slice {
        recv: Box<HirExpr>,
        start: Option<Box<HirExpr>>,
        stop: Option<Box<HirExpr>>,
        step: Option<Box<HirExpr>>,
    },
    Range {
        start: Box<HirExpr>,
        stop: Box<HirExpr>,
        inclusive: bool,
    },
    Unwrap(Box<HirExpr>),
    Try(Box<HirExpr>),
    StructLit {
        path: Vec<String>,
        fields: Vec<(String, HirExpr)>,
    },
    Coalesce {
        lhs: Box<HirExpr>,
        rhs: Box<HirExpr>,
    },
    Pipe {
        op: PipeOp,
        lhs: Box<HirExpr>,
        rhs: Box<HirExpr>,
        rhs_paren: bool,
    },
    PipeBind {
        input: Box<HirExpr>,
        optional: bool,
        var: String,
        internal: String,
        body: Box<HirExpr>,
    },
    Lambda {
        params: Vec<String>,
        body: Box<HirExpr>,
        is_stored: bool,
        is_tuple_unpack: bool,
    },
    IfExp {
        cond: Box<HirExpr>,
        then: Box<HirExpr>,
        otherwise: Box<HirExpr>,
    },
    Match {
        subject: Box<HirExpr>,
        arms: Vec<HirMatchExprArm>,
    },
    Comprehension {
        expr: Box<HirExpr>,
        clauses: Vec<HirCompClause>,
    },
    SetComp {
        expr: Box<HirExpr>,
        clauses: Vec<HirCompClause>,
    },
    DictComp {
        key: Box<HirExpr>,
        value: Box<HirExpr>,
        clauses: Vec<HirCompClause>,
    },
    DoBlock {
        stmts: Vec<HirStmt>,
        result: Option<Box<HirExpr>>,
        local_names: Vec<String>,
    },
    UnsafeBlock {
        stmts: Vec<HirStmt>,
        result: Option<Box<HirExpr>>,
        local_names: Vec<String>,
    },
    AsyncBlock {
        is_move: bool,
        stmts: Vec<HirStmt>,
        result: Option<Box<HirExpr>>,
        local_names: Vec<String>,
    },
    Await(Box<HirExpr>),
    Cast {
        expr: Box<HirExpr>,
        target_ty: HirType,
    },
    MacroCall {
        path: Vec<String>,
        raw_args: String,
    },
}

struct Lowerer<'a> {
    analysis: &'a Analysis,
    params: &'a ParamAnalysis,
    file_id: u32,
    active_lowered: Vec<usize>,
}

impl<'a> Lowerer<'a> {
    fn new(analysis: &'a Analysis, params: &'a ParamAnalysis, file_id: u32) -> Self {
        Self {
            analysis,
            params,
            file_id,
            active_lowered: Vec::new(),
        }
    }

    fn span(&self, line: u32, col: u32) -> SpanInfo {
        SpanInfo {
            file_id: self.file_id,
            line,
            col,
        }
    }

    fn locals_for(&self, scope: &Scope) -> Vec<HirLocal> {
        let mut locals: Vec<HirLocal> = self
            .analysis
            .vars
            .iter()
            .filter(|((owner, _), _)| owner == scope)
            .map(|((_, name), ty)| HirLocal {
                name: name.clone(),
                ty: HirType::from_type(ty, &self.analysis.table),
            })
            .collect();
        locals.sort_by(|a, b| a.name.cmp(&b.name));
        locals
    }

    fn expr_ty(&self, expr: &Expr) -> HirType {
        self.analysis
            .expr_types
            .get(&expr.id)
            .map_or(HirType::Error, |ty| {
                HirType::from_type(ty, &self.analysis.table)
            })
    }

    fn lower_body(&mut self, scope: &Scope, stmts: &[Stmt]) -> HirBody {
        HirBody {
            locals: self.locals_for(scope),
            stmts: self.lower_stmts(stmts),
        }
    }

    fn lower_stmts(&mut self, stmts: &[Stmt]) -> Vec<HirStmt> {
        stmts.iter().map(|s| self.lower_stmt(s)).collect()
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> HirStmt {
        let span = self.span(stmt.line, 1);
        let kind = match &stmt.kind {
            StmtKind::Assign { targets, value } => HirStmtKind::Assign {
                targets: targets.iter().map(|t| self.lower_place(t)).collect(),
                value: self.lower_expr(value),
            },
            StmtKind::TypedAssign { name, value, .. } => HirStmtKind::TypedAssign {
                name: name.clone(),
                ty: self.expr_ty(value),
                value: self.lower_expr(value),
            },
            StmtKind::AugAssign { target, op, value } => HirStmtKind::AugAssign {
                target: self.lower_place(target),
                op: *op,
                value: self.lower_expr(value),
            },
            StmtKind::Expr(expr) => HirStmtKind::Expr(self.lower_expr(expr)),
            StmtKind::If { arms, otherwise } => HirStmtKind::If {
                arms: arms
                    .iter()
                    .enumerate()
                    .map(|(arm_idx, (cond, body))| {
                        (
                            self.lower_cond(stmt.id, arm_idx, cond),
                            self.lower_stmts(body),
                        )
                    })
                    .collect(),
                otherwise: otherwise.as_ref().map(|b| self.lower_stmts(b)),
            },
            StmtKind::Match { subject, arms } => HirStmtKind::Match {
                subject: self.lower_expr(subject),
                arms: arms
                    .iter()
                    .enumerate()
                    .map(|(arm_idx, arm)| {
                        let var_map = self
                            .analysis
                            .match_stmt_vars
                            .get(&(stmt.id, arm_idx))
                            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                            .unwrap_or_default();
                        HirMatchStmtArm {
                            span: self.span(arm.line, 1),
                            pat: arm.pat.clone(),
                            guard: arm.guard.as_ref().map(|g| self.lower_expr(g)),
                            body: self.lower_stmts(&arm.body),
                            var_map,
                        }
                    })
                    .collect(),
            },
            StmtKind::While { cond, body } => HirStmtKind::While {
                cond: self.lower_cond(stmt.id, 0, cond),
                body: self.lower_stmts(body),
            },
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                let loop_vars = self
                    .analysis
                    .loop_vars
                    .get(&stmt.id)
                    .cloned()
                    .unwrap_or_default();
                let elem_ty = self
                    .analysis
                    .loop_elements
                    .get(&stmt.id)
                    .map_or(HirType::Error, |ty| {
                        HirType::from_type(ty, &self.analysis.table)
                    });
                HirStmtKind::For {
                    pattern: pattern.clone(),
                    loop_vars,
                    elem_ty,
                    iter: self.lower_expr(iter),
                    body: self.lower_stmts(body),
                }
            }
            StmtKind::FnDef { name, .. } => HirStmtKind::FnDecl { name: name.clone() },
            StmtKind::Return(opt) => HirStmtKind::Return(opt.as_ref().map(|e| self.lower_expr(e))),
            StmtKind::Break => HirStmtKind::Break,
            StmtKind::Continue => HirStmtKind::Continue,
            StmtKind::Pass => HirStmtKind::Pass,
            StmtKind::Assert(expr) => HirStmtKind::Assert(self.lower_expr(expr)),
            StmtKind::Unsafe { body } => HirStmtKind::Unsafe {
                body: self.lower_stmts(body),
            },
            StmtKind::When {
                body, otherwise, ..
            } => HirStmtKind::When {
                body: self.lower_stmts(body),
                otherwise: otherwise.as_ref().map(|b| self.lower_stmts(b)),
            },
        };
        HirStmt {
            id: stmt.id,
            span,
            kind,
        }
    }

    fn lower_cond(&mut self, stmt_id: usize, arm_idx: usize, cond: &ast::Cond) -> HirCond {
        match cond {
            ast::Cond::Expr(expr) => HirCond::Expr(self.lower_expr(expr)),
            ast::Cond::Let { pattern, value } => {
                let bound_vars = self
                    .analysis
                    .cond_vars
                    .get(&(stmt_id, arm_idx))
                    .cloned()
                    .unwrap_or_default();
                let payload_ty = self
                    .analysis
                    .cond_payloads
                    .get(&(stmt_id, arm_idx))
                    .map_or(HirType::Error, |ty| {
                        HirType::from_type(ty, &self.analysis.table)
                    });
                HirCond::Let {
                    pattern: pattern.clone(),
                    bound_vars,
                    payload_ty,
                    value: self.lower_expr(value),
                }
            }
        }
    }

    fn lower_place(&mut self, expr: &Expr) -> HirPlace {
        let span = self.span(expr.line, expr.col);
        let ty = self.expr_ty(expr);
        match &expr.kind {
            ExprKind::Name(name) => {
                let resolved_name = self
                    .analysis
                    .names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_else(|| name.clone());
                HirPlace::Local {
                    name: name.clone(),
                    resolved_name,
                    ty,
                    span,
                }
            }
            ExprKind::Index { recv, index } => {
                let base = Box::new(self.lower_place(recv));
                if let HirType::Tuple(_) = self.expr_ty(recv)
                    && let ExprKind::Int { neg: false, mag } = index.kind
                    && let Ok(tuple_idx) = usize::try_from(mag)
                {
                    return HirPlace::TupleField {
                        base,
                        index: tuple_idx,
                        ty,
                        span,
                    };
                }
                HirPlace::Index {
                    base,
                    index: Box::new(self.lower_expr(index)),
                    ty,
                    span,
                }
            }
            ExprKind::Attr { recv, name } => HirPlace::Attr {
                base: Box::new(self.lower_place(recv)),
                name: name.clone(),
                ty,
                span,
            },
            _ => HirPlace::DerefExpr {
                expr: Box::new(self.lower_expr(expr)),
                span,
            },
        }
    }

    fn lower_args(&mut self, args: &[ast::Arg]) -> Vec<HirArg> {
        args.iter()
            .map(|a| HirArg {
                name: a.name.clone(),
                value: self.lower_expr(&a.value),
            })
            .collect()
    }

    fn lower_clauses(&mut self, expr_id: usize, clauses: &[ast::CompClause]) -> Vec<HirCompClause> {
        let info = self.analysis.comp_clauses.get(&expr_id);
        clauses
            .iter()
            .enumerate()
            .map(|(idx, clause)| {
                let (bound_vars, elem_ty) = info
                    .and_then(|list| list.get(idx))
                    .map(|(vars, ty)| (vars.clone(), HirType::from_type(ty, &self.analysis.table)))
                    .unwrap_or_else(|| (Vec::new(), HirType::Error));
                HirCompClause {
                    pattern: clause.pattern.clone(),
                    bound_vars,
                    elem_ty,
                    iter: self.lower_expr(&clause.iter),
                    cond: clause.cond.as_ref().map(|c| self.lower_expr(c)),
                }
            })
            .collect()
    }

    fn lower_expr(&mut self, expr: &Expr) -> HirExpr {
        if let Some(lowered) = self.analysis.lowered.get(&expr.id)
            && !self.active_lowered.contains(&expr.id)
        {
            self.active_lowered.push(expr.id);
            let out = self.lower_expr(lowered);
            self.active_lowered.pop();
            return out;
        }

        let span = self.span(expr.line, expr.col);
        let ty = self.expr_ty(expr);
        let kind = match &expr.kind {
            ExprKind::Int { neg, mag } => HirExprKind::Int {
                neg: *neg,
                mag: *mag,
            },
            ExprKind::Float(v) => HirExprKind::Float(*v),
            ExprKind::TemplateArg { literal, .. } => {
                if let ExprKind::Str(v) = &literal.kind {
                    return HirExpr {
                        id: expr.id,
                        ty: if ty == HirType::Error {
                            HirType::Str
                        } else {
                            ty
                        },
                        span,
                        kind: HirExprKind::Str(v.clone()),
                    };
                }
                return self.lower_expr(literal);
            }
            ExprKind::Str(v) => HirExprKind::Str(v.clone()),
            ExprKind::Bool(v) => HirExprKind::Bool(*v),
            ExprKind::Null => HirExprKind::Null,
            ExprKind::It => HirExprKind::It,
            ExprKind::Name(name) => {
                let resolved_name = self
                    .analysis
                    .names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_else(|| name.clone());
                HirExprKind::Name {
                    name: name.clone(),
                    resolved_name,
                }
            }
            ExprKind::Path(segs) => {
                let joined = segs.join("::");
                let resolved_name = self
                    .analysis
                    .names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_else(|| joined.clone());
                HirExprKind::Name {
                    name: joined,
                    resolved_name,
                }
            }
            ExprKind::Attr { recv, name } if name == "await" => {
                HirExprKind::Await(Box::new(self.lower_expr(recv)))
            }
            ExprKind::Attr { recv, name } => HirExprKind::Attr {
                recv: Box::new(self.lower_expr(recv)),
                name: name.clone(),
            },
            ExprKind::Tuple(items) => {
                HirExprKind::Tuple(items.iter().map(|e| self.lower_expr(e)).collect())
            }
            ExprKind::List(items) => {
                HirExprKind::List(items.iter().map(|e| self.lower_expr(e)).collect())
            }
            ExprKind::Dict(pairs) => HirExprKind::Dict(
                pairs
                    .iter()
                    .map(|(k, v)| (self.lower_expr(k), self.lower_expr(v)))
                    .collect(),
            ),
            ExprKind::Set(items) => {
                HirExprKind::Set(items.iter().map(|e| self.lower_expr(e)).collect())
            }
            ExprKind::Unary { op, operand } => HirExprKind::Unary {
                op: *op,
                operand: Box::new(self.lower_expr(operand)),
            },
            ExprKind::Binary { op, lhs, rhs } => HirExprKind::Binary {
                op: *op,
                lhs: Box::new(self.lower_expr(lhs)),
                rhs: Box::new(self.lower_expr(rhs)),
            },
            ExprKind::Compare { first, rest } => HirExprKind::Compare {
                first: Box::new(self.lower_expr(first)),
                rest: rest
                    .iter()
                    .map(|(op, e)| (*op, self.lower_expr(e)))
                    .collect(),
            },
            ExprKind::Boolean { op, operands } => HirExprKind::Boolean {
                op: *op,
                operands: operands.iter().map(|e| self.lower_expr(e)).collect(),
            },
            ExprKind::Not(inner) => HirExprKind::Not(Box::new(self.lower_expr(inner))),
            ExprKind::Call { func, args } => HirExprKind::Call {
                func: Box::new(self.lower_expr(func)),
                args: self.lower_args(args),
            },
            ExprKind::Method { recv, name, args } => HirExprKind::Method {
                recv: Box::new(self.lower_expr(recv)),
                name: name.clone(),
                args: self.lower_args(args),
            },
            ExprKind::Index { recv, index } => HirExprKind::Index {
                recv: Box::new(self.lower_expr(recv)),
                index: Box::new(self.lower_expr(index)),
            },
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => HirExprKind::IndexDefault {
                recv: Box::new(self.lower_expr(recv)),
                index: Box::new(self.lower_expr(index)),
                default: Box::new(self.lower_expr(default)),
            },
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => HirExprKind::Slice {
                recv: Box::new(self.lower_expr(recv)),
                start: start.as_ref().map(|e| Box::new(self.lower_expr(e))),
                stop: stop.as_ref().map(|e| Box::new(self.lower_expr(e))),
                step: step.as_ref().map(|e| Box::new(self.lower_expr(e))),
            },
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => HirExprKind::Range {
                start: Box::new(self.lower_expr(start)),
                stop: Box::new(self.lower_expr(stop)),
                inclusive: *inclusive,
            },
            ExprKind::Unwrap(inner) => HirExprKind::Unwrap(Box::new(self.lower_expr(inner))),
            ExprKind::Try(inner) => HirExprKind::Try(Box::new(self.lower_expr(inner))),
            ExprKind::StructLit { path, fields } => HirExprKind::StructLit {
                path: path.clone(),
                fields: fields
                    .iter()
                    .map(|(n, v)| (n.clone(), self.lower_expr(v)))
                    .collect(),
            },
            ExprKind::Coalesce { lhs, rhs } => HirExprKind::Coalesce {
                lhs: Box::new(self.lower_expr(lhs)),
                rhs: Box::new(self.lower_expr(rhs)),
            },
            ExprKind::Pipe {
                op,
                lhs,
                rhs,
                rhs_paren,
            } => HirExprKind::Pipe {
                op: *op,
                lhs: Box::new(self.lower_expr(lhs)),
                rhs: Box::new(self.lower_expr(rhs)),
                rhs_paren: *rhs_paren,
            },
            ExprKind::PipeBind(pb) => HirExprKind::PipeBind {
                input: Box::new(self.lower_expr(&pb.input)),
                optional: pb.optional,
                var: pb.var.clone(),
                internal: pb.internal.clone(),
                body: Box::new(self.lower_expr(&pb.body)),
            },
            ExprKind::Lambda { params, body } => HirExprKind::Lambda {
                params: params.clone(),
                body: Box::new(self.lower_expr(body)),
                is_stored: self.analysis.stored_lambdas.contains(&expr.id),
                is_tuple_unpack: self.analysis.tuple_lambdas.contains(&expr.id),
            },
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => HirExprKind::IfExp {
                cond: Box::new(self.lower_expr(cond)),
                then: Box::new(self.lower_expr(then)),
                otherwise: Box::new(self.lower_expr(otherwise)),
            },
            ExprKind::Match { subject, arms } => HirExprKind::Match {
                subject: Box::new(self.lower_expr(subject)),
                arms: arms
                    .iter()
                    .enumerate()
                    .map(|(arm_idx, arm)| {
                        let var_map = self
                            .analysis
                            .match_expr_vars
                            .get(&(expr.id, arm_idx))
                            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                            .unwrap_or_default();
                        HirMatchExprArm {
                            span: self.span(arm.line, 1),
                            pat: arm.pat.clone(),
                            guard: arm.guard.as_ref().map(|g| self.lower_expr(g)),
                            body: self.lower_expr(&arm.body),
                            var_map,
                        }
                    })
                    .collect(),
            },
            ExprKind::Comprehension {
                expr: body,
                clauses,
            } => HirExprKind::Comprehension {
                expr: Box::new(self.lower_expr(body)),
                clauses: self.lower_clauses(expr.id, clauses),
            },
            ExprKind::SetComp {
                expr: body,
                clauses,
            } => HirExprKind::SetComp {
                expr: Box::new(self.lower_expr(body)),
                clauses: self.lower_clauses(expr.id, clauses),
            },
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => HirExprKind::DictComp {
                key: Box::new(self.lower_expr(key)),
                value: Box::new(self.lower_expr(value)),
                clauses: self.lower_clauses(expr.id, clauses),
            },
            ExprKind::DoBlock { stmts, result } => HirExprKind::DoBlock {
                stmts: self.lower_stmts(stmts),
                result: result.as_ref().map(|r| Box::new(self.lower_expr(r))),
                local_names: self
                    .analysis
                    .do_local_names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_default(),
            },
            ExprKind::UnsafeBlock { stmts, result } => HirExprKind::UnsafeBlock {
                stmts: self.lower_stmts(stmts),
                result: result.as_ref().map(|r| Box::new(self.lower_expr(r))),
                local_names: self
                    .analysis
                    .do_local_names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_default(),
            },
            ExprKind::AsyncBlock {
                is_move,
                stmts,
                result,
            } => HirExprKind::AsyncBlock {
                is_move: *is_move,
                stmts: self.lower_stmts(stmts),
                result: result.as_ref().map(|r| Box::new(self.lower_expr(r))),
                local_names: self
                    .analysis
                    .do_local_names
                    .get(&expr.id)
                    .cloned()
                    .unwrap_or_default(),
            },
            ExprKind::Await(inner) => HirExprKind::Await(Box::new(self.lower_expr(inner))),
            ExprKind::Cast { expr: inner, .. } => HirExprKind::Cast {
                expr: Box::new(self.lower_expr(inner)),
                target_ty: ty.clone(),
            },
            ExprKind::MacroCall { path, raw_args } => HirExprKind::MacroCall {
                path: path.clone(),
                raw_args: raw_args.clone(),
            },
        };
        HirExpr {
            id: expr.id,
            ty,
            span,
            kind,
        }
    }

    fn lower_fn(&mut self, section_kind: SectionKind, stmt: &Stmt) -> Option<HirFn> {
        let StmtKind::FnDef {
            name,
            params: param_names,
            body,
        } = &stmt.kind
        else {
            return None;
        };
        let owner = match section_kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        };
        let fn_key = (owner.clone(), name.clone());
        let fn_scope = Scope::Fn {
            section: section_kind,
            name: name.clone(),
        };
        let info = self.analysis.functions.get(&fn_key)?;
        let modes = self.params.get(&fn_key).map(Vec::as_slice).unwrap_or(&[]);
        let params = param_names
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let ty = info.params.get(i).map_or(HirType::Error, |t| {
                    HirType::from_type(t, &self.analysis.table)
                });
                let mode = modes.get(i).copied().unwrap_or(ParamMode::Value);
                HirParam {
                    name: p.clone(),
                    ty,
                    mode,
                    span: self.span(stmt.line, 1),
                }
            })
            .collect();
        let common_reads = self
            .analysis
            .common_reads
            .get(&fn_scope)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        Some(HirFn {
            owner,
            name: name.clone(),
            params,
            ret: HirType::from_type(&info.ret, &self.analysis.table),
            may_return_null: info.may_return_null,
            common_reads,
            is_isr: false,
            irql_level: None,
            is_extern_c: false,
            body: self.lower_body(&fn_scope, body),
            span: self.span(stmt.line, 1),
        })
    }
}

/// Детерминированно понижает `ast::Program` + результаты `infer` и `params` в `HirProgram`.
pub fn lower_program(
    program: &ast::Program,
    analysis: &Analysis,
    params: &ParamAnalysis,
) -> HirProgram {
    lower_program_with_modules(program, &[], analysis, params)
}

pub fn lower_program_with_modules(
    program: &ast::Program,
    modules: &[crate::module_graph::LoadedModule],
    analysis: &Analysis,
    params: &ParamAnalysis,
) -> HirProgram {
    let mut hir_modules = Vec::with_capacity(1 + modules.len());
    hir_modules.push(lower_single_module(
        crate::infer::ROOT_MODULE_ID,
        0,
        "main".to_string(),
        program,
        analysis,
        params,
    ));
    for m in modules {
        hir_modules.push(lower_single_module(
            m.id,
            (m.id + 1) as u32,
            m.rust_ident.clone(),
            &m.program,
            analysis,
            params,
        ));
    }
    HirProgram {
        modules: hir_modules,
        entry_module: 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_fn_item(
    lowerer: &mut Lowerer<'_>,
    analysis: &Analysis,
    params: &ParamAnalysis,
    module_id: usize,
    fn_key_name: &str,
    param_names: &[String],
    body: &[ast::Stmt],
    line: u32,
) -> Option<HirFn> {
    let owner = Scope::Module(module_id);
    let fn_key = (owner.clone(), fn_key_name.to_string());
    let fn_scope = Scope::ModFn {
        module_id,
        name: fn_key_name.to_string(),
    };
    let info = analysis.functions.get(&fn_key)?;
    let modes = params.get(&fn_key).map(Vec::as_slice).unwrap_or(&[]);
    let hparams = param_names
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let ty = info
                .params
                .get(i)
                .map_or(HirType::Error, |t| HirType::from_type(t, &analysis.table));
            let mode = modes.get(i).copied().unwrap_or(ParamMode::Value);
            HirParam {
                name: p.clone(),
                ty,
                mode,
                span: lowerer.span(line, 1),
            }
        })
        .collect();
    let (is_isr, irql_level, is_extern_c) = analysis
        .fn_sigs
        .get(&fn_key)
        .map(|rs| {
            let (isr, irql) = extract_isr_and_irql(&rs.sig.attrs);
            (isr, irql, rs.sig.extern_abi.is_some())
        })
        .unwrap_or((false, None, false));
    Some(HirFn {
        owner,
        name: fn_key_name.to_string(),
        params: hparams,
        ret: HirType::from_type(&info.ret, &analysis.table),
        may_return_null: info.may_return_null,
        common_reads: Vec::new(),
        is_isr,
        irql_level,
        is_extern_c,
        body: lowerer.lower_body(&fn_scope, body),
        span: lowerer.span(line, 1),
    })
}

fn lower_single_module(
    module_id: usize,
    file_id: u32,
    name: String,
    program: &ast::Program,
    analysis: &Analysis,
    params: &ParamAnalysis,
) -> HirModule {
    let mut lowerer = Lowerer::new(analysis, params, file_id);
    let constants: Vec<String> = if module_id == crate::infer::ROOT_MODULE_ID {
        analysis.constants.iter().cloned().collect()
    } else {
        analysis
            .module_constants
            .iter()
            .filter(|(mid, _)| *mid == module_id)
            .map(|(_, cname)| cname.clone())
            .collect()
    };

    let mut common_vars: Vec<(String, HirType)> = if module_id == crate::infer::ROOT_MODULE_ID {
        analysis
            .vars
            .iter()
            .filter(|((owner, vname), _)| {
                *owner == Scope::Common
                    && !vname.contains('#')
                    && !analysis.constants.contains(vname)
            })
            .map(|((_, vname), ty)| (vname.clone(), HirType::from_type(ty, &analysis.table)))
            .collect()
    } else {
        Vec::new()
    };
    common_vars.sort_by(|a, b| a.0.cmp(&b.0));

    let const_body = program
        .section(SectionKind::Const)
        .map(|sec| lowerer.lower_body(&Scope::Common, &sec.body));
    let common_body = program
        .section(SectionKind::Common)
        .map(|sec| lowerer.lower_body(&Scope::Common, &sec.body));

    let mut functions = Vec::new();
    for section in &program.sections {
        for stmt in &section.body {
            if let Some(hf) = lowerer.lower_fn(section.kind, stmt) {
                functions.push(hf);
            }
        }
    }
    for item in &program.items {
        match item {
            TopItem::Fn { stmt, .. } => {
                if let StmtKind::FnDef {
                    name: fn_name,
                    params: param_names,
                    body,
                } = &stmt.kind
                    && let Some(hf) = lower_fn_item(
                        &mut lowerer,
                        analysis,
                        params,
                        module_id,
                        fn_name,
                        param_names,
                        body,
                        stmt.line,
                    )
                {
                    functions.push(hf);
                }
            }
            TopItem::Impl(imp) => {
                for (_, m_stmt) in &imp.methods {
                    if let StmtKind::FnDef {
                        name: mname,
                        params: param_names,
                        body,
                    } = &m_stmt.kind
                    {
                        let tid_opt = analysis
                            .impl_methods
                            .iter()
                            .find_map(|((tid, mn), (sc, internal))| {
                                (mn == mname
                                    && *sc == Scope::Module(module_id)
                                    && *internal == format!("__impl_{tid}_{mname}")
                                    && (analysis
                                        .struct_defs
                                        .get(tid)
                                        .is_some_and(|s| s.name == imp.target)
                                        || analysis
                                            .enum_defs
                                            .get(tid)
                                            .is_some_and(|e| e.name == imp.target)))
                                .then_some(*tid)
                            })
                            .or_else(|| {
                                analysis
                                    .struct_defs
                                    .values()
                                    .find(|s| s.module_id == module_id && s.name == imp.target)
                                    .map(|s| s.id)
                                    .or_else(|| {
                                        analysis
                                            .enum_defs
                                            .values()
                                            .find(|e| {
                                                e.module_id == module_id && e.name == imp.target
                                            })
                                            .map(|e| e.id)
                                    })
                            });
                        if let Some(tid) = tid_opt {
                            let internal = format!("__impl_{tid}_{mname}");
                            if let Some(hf) = lower_fn_item(
                                &mut lowerer,
                                analysis,
                                params,
                                module_id,
                                &internal,
                                param_names,
                                body,
                                m_stmt.line,
                            ) {
                                functions.push(hf);
                            }
                        }
                    }
                }
            }
            TopItem::Test(t) if module_id == crate::infer::ROOT_MODULE_ID => {
                let test_scope = Scope::Test(t.id);
                functions.push(HirFn {
                    owner: test_scope.clone(),
                    name: t.desc.clone(),
                    params: Vec::new(),
                    ret: HirType::Unit,
                    may_return_null: false,
                    common_reads: Vec::new(),
                    is_isr: false,
                    irql_level: None,
                    is_extern_c: false,
                    body: lowerer.lower_body(&test_scope, &t.body),
                    span: lowerer.span(t.line, 1),
                });
            }
            _ => {}
        }
    }

    let part1 = program
        .section(SectionKind::Part1)
        .map(|sec| lowerer.lower_body(&Scope::Part(SectionKind::Part1), &sec.body));
    let part2 = program
        .section(SectionKind::Part2)
        .map(|sec| lowerer.lower_body(&Scope::Part(SectionKind::Part2), &sec.body));

    HirModule {
        file_id,
        name,
        constants,
        const_body,
        common_vars,
        common_body,
        functions,
        part1,
        part2,
    }
}

pub fn verify_hir_ffi_and_lifetimes(
    program: &ast::Program,
    hir: &HirProgram,
    analysis: &Analysis,
    opts: &crate::CompileOptions,
) -> Result<(), Vec<crate::diag::CompileError>> {
    verify_hir_ffi_and_lifetimes_with_modules(program, &[], hir, analysis, opts)
}

pub fn verify_hir_ffi_and_lifetimes_with_modules(
    program: &ast::Program,
    modules: &[crate::module_graph::LoadedModule],
    hir: &HirProgram,
    analysis: &Analysis,
    opts: &crate::CompileOptions,
) -> Result<(), Vec<crate::diag::CompileError>> {
    use crate::diag::CompileError;
    let mut errors = Vec::new();

    // 1. ScopedBorrow escape check across root + imported modules
    for (mod_id, prog) in std::iter::once((crate::infer::ROOT_MODULE_ID, program))
        .chain(modules.iter().map(|m| (m.id, &m.program)))
    {
        for item in &prog.items {
            match item {
                TopItem::Struct(s) => {
                    if let Some(meta) = analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == mod_id && sd.name == s.name)
                    {
                        for f in &s.fields {
                            if let Some((_, _, fty)) =
                                meta.fields.iter().find(|(n, _, _)| n == &f.name)
                            {
                                let hty = HirType::from_type(fty, &analysis.table);
                                if hty.is_scoped_borrow() {
                                    errors.push(CompileError::new(
                                        f.line,
                                        format!(
                                            "E_SCOPED_BORROW_ESCAPE: нельзя хранить заимствованный тип ({}) в поле «{}» структуры «{}»",
                                            crate::types::name(fty),
                                            f.name,
                                            s.name
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                }
                TopItem::Union(u) => {
                    if let Some(meta) = analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == mod_id && sd.name == u.name)
                    {
                        for f in &u.fields {
                            if let Some((_, _, fty)) =
                                meta.fields.iter().find(|(n, _, _)| n == &f.name)
                            {
                                let hty = HirType::from_type(fty, &analysis.table);
                                if hty.is_scoped_borrow() {
                                    errors.push(CompileError::new(
                                        f.line,
                                        format!(
                                            "E_SCOPED_BORROW_ESCAPE: нельзя хранить заимствованный тип ({}) в поле «{}» union «{}»",
                                            crate::types::name(fty),
                                            f.name,
                                            u.name
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                }
                TopItem::Enum(e) => {
                    if let Some(meta) = analysis
                        .enum_defs
                        .values()
                        .find(|ed| ed.module_id == mod_id && ed.name == e.name)
                    {
                        for v in &e.variants {
                            let Some((_, ev_info)) =
                                meta.variants.iter().find(|(vn, _)| vn == &v.name)
                            else {
                                continue;
                            };
                            match ev_info {
                                crate::infer::EnumVariantInfo::Unit => {}
                                crate::infer::EnumVariantInfo::Tuple(tys) => {
                                    for ty in tys {
                                        let hty = HirType::from_type(ty, &analysis.table);
                                        if hty.is_scoped_borrow() {
                                            errors.push(CompileError::new(
                                                v.line,
                                                format!(
                                                    "E_SCOPED_BORROW_ESCAPE: нельзя хранить заимствованный тип ({}) в варианте «{}» перечисления «{}»",
                                                    crate::types::name(ty),
                                                    v.name,
                                                    e.name
                                                ),
                                            ));
                                        }
                                    }
                                }
                                crate::infer::EnumVariantInfo::Struct(fields) => {
                                    for (fname, _, fty) in fields {
                                        let hty = HirType::from_type(fty, &analysis.table);
                                        if hty.is_scoped_borrow() {
                                            let fline = match &v.kind {
                                                crate::ast::EnumVariantKind::Struct(flds) => flds
                                                    .iter()
                                                    .find(|fd| &fd.name == fname)
                                                    .map_or(v.line, |fd| fd.line),
                                                _ => v.line,
                                            };
                                            errors.push(CompileError::new(
                                                fline,
                                                format!(
                                                    "E_SCOPED_BORROW_ESCAPE: нельзя хранить заимствованный тип ({}) в поле «{}» варианта «{}» перечисления «{}»",
                                                    crate::types::name(fty),
                                                    fname,
                                                    v.name,
                                                    e.name
                                                ),
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for m in &hir.modules {
        for f in &m.functions {
            if f.ret.is_scoped_borrow() {
                let has_borrow_param = f.params.iter().any(|p| p.ty.is_scoped_borrow());
                if !has_borrow_param {
                    errors.push(CompileError::new(
                        f.span.line,
                        format!(
                            "E_SCOPED_BORROW_ESCAPE: функция «{}» не может возвращать заимствованный тип без явного входного заимствования",
                            f.name
                        ),
                    ));
                }
            }
        }
    }

    // 2. Pinned struct check (@pinned -> !Unpin, !Clone): reject value moves across all bodies
    let pinned_types: std::collections::HashSet<crate::types::TypeId> = analysis
        .struct_defs
        .values()
        .filter(|td| td.attrs_pinned)
        .map(|td| td.id)
        .collect();
    if !pinned_types.is_empty() {
        for m in &hir.modules {
            for b in [&m.const_body, &m.common_body, &m.part1, &m.part2]
                .into_iter()
                .flatten()
            {
                for s in &b.stmts {
                    check_pinned_stmt(s, &pinned_types, analysis, &mut errors);
                }
            }
            for f in &m.functions {
                for s in &f.body.stmts {
                    check_pinned_stmt(s, &pinned_types, analysis, &mut errors);
                }
            }
        }
    }

    // 3. Unsafe enforcement in Core / NoStd profiles across root + imported modules
    if opts.profile != crate::CompileProfile::Aoc {
        for (_, prog) in std::iter::once((crate::infer::ROOT_MODULE_ID, program))
            .chain(modules.iter().map(|m| (m.id, &m.program)))
        {
            for item in &prog.items {
                match item {
                    TopItem::Const(c) => {
                        check_unsafe_expr(&c.value, analysis, false, &c.name, &mut errors, opts);
                        if opts.forbid_unsafe_in_app && opts.profile == crate::CompileProfile::Core
                        {
                            check_forbid_unsafe_expr(&c.value, &mut errors, opts);
                        }
                    }
                    TopItem::Fn { stmt, .. } => {
                        if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                            let in_unsafe_fn =
                                prog.fn_sigs.get(&stmt.id).is_some_and(|s| s.is_unsafe);
                            if opts.forbid_unsafe_in_app
                                && opts.profile == crate::CompileProfile::Core
                                && in_unsafe_fn
                            {
                                errors.push(CompileError::new(
                                    stmt.line,
                                    format!(
                                        "E_UNSAFE_FORBIDDEN_IN_APP: `unsafe fn {name}` запрещена при forbid_unsafe_in_app = true"
                                    ),
                                ));
                            }
                            check_unsafe_stmts(
                                body,
                                analysis,
                                in_unsafe_fn,
                                name,
                                &mut errors,
                                opts,
                            );
                            if opts.forbid_unsafe_in_app
                                && opts.profile == crate::CompileProfile::Core
                            {
                                check_forbid_unsafe_stmts(body, &mut errors, opts);
                            }
                        }
                    }
                    TopItem::Impl(imp) => {
                        for (_, m_stmt) in &imp.methods {
                            if let StmtKind::FnDef { name, body, .. } = &m_stmt.kind {
                                let in_unsafe_fn =
                                    prog.fn_sigs.get(&m_stmt.id).is_some_and(|s| s.is_unsafe);
                                if opts.forbid_unsafe_in_app
                                    && opts.profile == crate::CompileProfile::Core
                                    && in_unsafe_fn
                                {
                                    errors.push(CompileError::new(
                                        m_stmt.line,
                                        format!(
                                            "E_UNSAFE_FORBIDDEN_IN_APP: `unsafe fn {name}` запрещена при forbid_unsafe_in_app = true"
                                        ),
                                    ));
                                }
                                check_unsafe_stmts(
                                    body,
                                    analysis,
                                    in_unsafe_fn,
                                    name,
                                    &mut errors,
                                    opts,
                                );
                                if opts.forbid_unsafe_in_app
                                    && opts.profile == crate::CompileProfile::Core
                                {
                                    check_forbid_unsafe_stmts(body, &mut errors, opts);
                                }
                            }
                        }
                    }
                    TopItem::Test(t) => {
                        check_unsafe_stmts(&t.body, analysis, false, &t.desc, &mut errors, opts);
                        if opts.forbid_unsafe_in_app && opts.profile == crate::CompileProfile::Core
                        {
                            check_forbid_unsafe_stmts(&t.body, &mut errors, opts);
                        }
                    }
                    TopItem::Extern(eb)
                        if opts.forbid_unsafe_in_app
                            && opts.profile == crate::CompileProfile::Core =>
                    {
                        errors.push(CompileError::new(
                            eb.line,
                            "E_UNSAFE_FORBIDDEN_IN_APP: блок `extern` запрещён при forbid_unsafe_in_app = true",
                        ));
                    }
                    _ => {}
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn is_pinned_type(ty: &HirType, pinned: &std::collections::HashSet<crate::types::TypeId>) -> bool {
    match ty {
        HirType::Struct { id, .. } => pinned.contains(id),
        _ => false,
    }
}

fn check_pinned_expr(
    expr: &HirExpr,
    pinned: &std::collections::HashSet<crate::types::TypeId>,
    analysis: &Analysis,
    errors: &mut Vec<crate::diag::CompileError>,
) {
    match &expr.kind {
        HirExprKind::StructLit { fields, .. } => {
            for (_, val) in fields {
                if matches!(
                    val.kind,
                    HirExprKind::Name { .. } | HirExprKind::Attr { .. }
                ) && is_pinned_type(&val.ty, pinned)
                {
                    errors.push(crate::diag::CompileError::new(
                        expr.span.line,
                        "E_PINNED_MOVE: нельзя перемещать значение типа с @pinned в поле структуры",
                    ));
                }
                check_pinned_expr(val, pinned, analysis, errors);
            }
        }
        HirExprKind::Call { func, args } => {
            if let Some(target_key) = analysis.resolved_call_targets.get(&func.id)
                && let Some(modes) = analysis.param_modes.get(target_key)
            {
                for (arg, mode) in args.iter().filter(|a| a.name.is_none()).zip(modes) {
                    if *mode == ParamMode::Value
                        && matches!(
                            arg.value.kind,
                            HirExprKind::Name { .. } | HirExprKind::Attr { .. }
                        )
                        && is_pinned_type(&arg.value.ty, pinned)
                    {
                        errors.push(crate::diag::CompileError::new(
                            arg.value.span.line,
                            "E_PINNED_MOVE: нельзя передавать значение типа с @pinned по значению",
                        ));
                    }
                }
            }
            check_pinned_expr(func, pinned, analysis, errors);
            for arg in args {
                check_pinned_expr(&arg.value, pinned, analysis, errors);
            }
        }
        HirExprKind::Method { recv, args, .. } => {
            if let Some(target_key) = analysis.resolved_call_targets.get(&expr.id)
                && let Some(modes) = analysis.param_modes.get(target_key)
            {
                if modes.first().copied() == Some(ParamMode::Value)
                    && matches!(
                        recv.kind,
                        HirExprKind::Name { .. } | HirExprKind::Attr { .. }
                    )
                    && is_pinned_type(&recv.ty, pinned)
                {
                    errors.push(crate::diag::CompileError::new(
                        recv.span.line,
                        "E_PINNED_MOVE: нельзя передавать self типа с @pinned по значению",
                    ));
                }
                for (arg, mode) in args
                    .iter()
                    .filter(|a| a.name.is_none())
                    .zip(modes.iter().skip(1))
                {
                    if *mode == ParamMode::Value
                        && matches!(
                            arg.value.kind,
                            HirExprKind::Name { .. } | HirExprKind::Attr { .. }
                        )
                        && is_pinned_type(&arg.value.ty, pinned)
                    {
                        errors.push(crate::diag::CompileError::new(
                            arg.value.span.line,
                            "E_PINNED_MOVE: нельзя передавать значение типа с @pinned по значению",
                        ));
                    }
                }
            }
            check_pinned_expr(recv, pinned, analysis, errors);
            for arg in args {
                check_pinned_expr(&arg.value, pinned, analysis, errors);
            }
        }
        HirExprKind::Match { subject, arms } => {
            check_pinned_expr(subject, pinned, analysis, errors);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    check_pinned_expr(g, pinned, analysis, errors);
                }
                check_pinned_expr(&arm.body, pinned, analysis, errors);
            }
        }
        HirExprKind::DoBlock { stmts, result, .. }
        | HirExprKind::UnsafeBlock { stmts, result, .. }
        | HirExprKind::AsyncBlock { stmts, result, .. } => {
            for s in stmts {
                check_pinned_stmt(s, pinned, analysis, errors);
            }
            if let Some(r) = result {
                check_pinned_expr(r, pinned, analysis, errors);
            }
        }
        HirExprKind::Unary { operand, .. }
        | HirExprKind::Not(operand)
        | HirExprKind::Unwrap(operand)
        | HirExprKind::Try(operand)
        | HirExprKind::Await(operand)
        | HirExprKind::Attr { recv: operand, .. }
        | HirExprKind::Lambda { body: operand, .. } => {
            check_pinned_expr(operand, pinned, analysis, errors);
        }
        HirExprKind::Binary { lhs, rhs, .. } | HirExprKind::Coalesce { lhs, rhs } => {
            check_pinned_expr(lhs, pinned, analysis, errors);
            check_pinned_expr(rhs, pinned, analysis, errors);
        }
        HirExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => {
            check_pinned_expr(cond, pinned, analysis, errors);
            check_pinned_expr(then, pinned, analysis, errors);
            check_pinned_expr(otherwise, pinned, analysis, errors);
        }
        HirExprKind::Tuple(items) | HirExprKind::List(items) | HirExprKind::Set(items) => {
            for item in items {
                check_pinned_expr(item, pinned, analysis, errors);
            }
        }
        HirExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                check_pinned_expr(k, pinned, analysis, errors);
                check_pinned_expr(v, pinned, analysis, errors);
            }
        }
        HirExprKind::Index { recv, index } => {
            check_pinned_expr(recv, pinned, analysis, errors);
            check_pinned_expr(index, pinned, analysis, errors);
        }
        HirExprKind::IndexDefault {
            recv,
            index,
            default,
        } => {
            check_pinned_expr(recv, pinned, analysis, errors);
            check_pinned_expr(index, pinned, analysis, errors);
            check_pinned_expr(default, pinned, analysis, errors);
        }
        HirExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => {
            check_pinned_expr(recv, pinned, analysis, errors);
            if let Some(s) = start {
                check_pinned_expr(s, pinned, analysis, errors);
            }
            if let Some(e) = stop {
                check_pinned_expr(e, pinned, analysis, errors);
            }
            if let Some(st) = step {
                check_pinned_expr(st, pinned, analysis, errors);
            }
        }
        HirExprKind::Range { start, stop, .. } => {
            check_pinned_expr(start, pinned, analysis, errors);
            check_pinned_expr(stop, pinned, analysis, errors);
        }
        HirExprKind::Compare { first, rest } => {
            check_pinned_expr(first, pinned, analysis, errors);
            for (_, r) in rest {
                check_pinned_expr(r, pinned, analysis, errors);
            }
        }
        HirExprKind::Boolean { operands, .. } => {
            for op in operands {
                check_pinned_expr(op, pinned, analysis, errors);
            }
        }
        HirExprKind::Pipe { lhs, rhs, .. } => {
            check_pinned_expr(lhs, pinned, analysis, errors);
            check_pinned_expr(rhs, pinned, analysis, errors);
        }
        HirExprKind::PipeBind { input, body, .. } => {
            check_pinned_expr(input, pinned, analysis, errors);
            check_pinned_expr(body, pinned, analysis, errors);
        }
        HirExprKind::Comprehension {
            expr: body,
            clauses,
        }
        | HirExprKind::SetComp {
            expr: body,
            clauses,
        } => {
            for c in clauses {
                check_pinned_expr(&c.iter, pinned, analysis, errors);
                if let Some(cond) = &c.cond {
                    check_pinned_expr(cond, pinned, analysis, errors);
                }
            }
            check_pinned_expr(body, pinned, analysis, errors);
        }
        HirExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            for c in clauses {
                check_pinned_expr(&c.iter, pinned, analysis, errors);
                if let Some(cond) = &c.cond {
                    check_pinned_expr(cond, pinned, analysis, errors);
                }
            }
            check_pinned_expr(key, pinned, analysis, errors);
            check_pinned_expr(value, pinned, analysis, errors);
        }
        HirExprKind::Cast {
            expr: inner,
            target_ty,
        } => {
            if matches!(
                inner.kind,
                HirExprKind::Name { .. } | HirExprKind::Attr { .. }
            ) && (is_pinned_type(&inner.ty, pinned) || is_pinned_type(target_ty, pinned))
            {
                errors.push(crate::diag::CompileError::new(
                    expr.span.line,
                    "E_PINNED_MOVE: нельзя перемещать значение типа с @pinned при приведении типа",
                ));
            }
            check_pinned_expr(inner, pinned, analysis, errors);
        }
        _ => {}
    }
}

fn check_pinned_place(
    place: &HirPlace,
    pinned: &std::collections::HashSet<crate::types::TypeId>,
    analysis: &Analysis,
    errors: &mut Vec<crate::diag::CompileError>,
) {
    match place {
        HirPlace::Local { .. } => {}
        HirPlace::Index { base, index, .. } => {
            check_pinned_place(base, pinned, analysis, errors);
            check_pinned_expr(index, pinned, analysis, errors);
        }
        HirPlace::TupleField { base, .. } | HirPlace::Attr { base, .. } => {
            check_pinned_place(base, pinned, analysis, errors);
        }
        HirPlace::DerefExpr { expr, .. } => {
            check_pinned_expr(expr, pinned, analysis, errors);
        }
    }
}

fn check_pinned_stmt(
    stmt: &HirStmt,
    pinned: &std::collections::HashSet<crate::types::TypeId>,
    analysis: &Analysis,
    errors: &mut Vec<crate::diag::CompileError>,
) {
    match &stmt.kind {
        HirStmtKind::Assign { targets, value } => {
            for target in targets {
                check_pinned_place(target, pinned, analysis, errors);
            }
            if matches!(
                value.kind,
                HirExprKind::Name { .. } | HirExprKind::Attr { .. }
            ) && is_pinned_type(&value.ty, pinned)
            {
                errors.push(crate::diag::CompileError::new(
                    stmt.span.line,
                    "E_PINNED_MOVE: нельзя перемещать значение типа с @pinned (используйте Pin или передачу по ссылке)",
                ));
            }
            check_pinned_expr(value, pinned, analysis, errors);
        }
        HirStmtKind::TypedAssign { value, .. } => {
            if matches!(
                value.kind,
                HirExprKind::Name { .. } | HirExprKind::Attr { .. }
            ) && is_pinned_type(&value.ty, pinned)
            {
                errors.push(crate::diag::CompileError::new(
                    stmt.span.line,
                    "E_PINNED_MOVE: нельзя перемещать значение типа с @pinned (используйте Pin или передачу по ссылке)",
                ));
            }
            check_pinned_expr(value, pinned, analysis, errors);
        }
        HirStmtKind::AugAssign { target, value, .. } => {
            check_pinned_place(target, pinned, analysis, errors);
            check_pinned_expr(value, pinned, analysis, errors);
        }
        HirStmtKind::Expr(e) | HirStmtKind::Assert(e) => {
            check_pinned_expr(e, pinned, analysis, errors);
        }
        HirStmtKind::Return(Some(value)) => {
            if matches!(
                value.kind,
                HirExprKind::Name { .. } | HirExprKind::Attr { .. }
            ) && is_pinned_type(&value.ty, pinned)
            {
                errors.push(crate::diag::CompileError::new(
                    stmt.span.line,
                    "E_PINNED_MOVE: нельзя возвращать перемещённое значение типа с @pinned",
                ));
            }
            check_pinned_expr(value, pinned, analysis, errors);
        }
        HirStmtKind::If { arms, otherwise } => {
            for (cond, body) in arms {
                match cond {
                    HirCond::Expr(e) | HirCond::Let { value: e, .. } => {
                        check_pinned_expr(e, pinned, analysis, errors);
                    }
                }
                for s in body {
                    check_pinned_stmt(s, pinned, analysis, errors);
                }
            }
            if let Some(alt) = otherwise {
                for s in alt {
                    check_pinned_stmt(s, pinned, analysis, errors);
                }
            }
        }
        HirStmtKind::Match { subject, arms } => {
            check_pinned_expr(subject, pinned, analysis, errors);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    check_pinned_expr(g, pinned, analysis, errors);
                }
                for s in &arm.body {
                    check_pinned_stmt(s, pinned, analysis, errors);
                }
            }
        }
        HirStmtKind::While { cond, body } => {
            match cond {
                HirCond::Expr(e) | HirCond::Let { value: e, .. } => {
                    check_pinned_expr(e, pinned, analysis, errors);
                }
            }
            for s in body {
                check_pinned_stmt(s, pinned, analysis, errors);
            }
        }
        HirStmtKind::For { iter, body, .. } => {
            check_pinned_expr(iter, pinned, analysis, errors);
            for s in body {
                check_pinned_stmt(s, pinned, analysis, errors);
            }
        }
        HirStmtKind::Unsafe { body } => {
            for s in body {
                check_pinned_stmt(s, pinned, analysis, errors);
            }
        }
        HirStmtKind::When { body, otherwise } => {
            for s in body {
                check_pinned_stmt(s, pinned, analysis, errors);
            }
            if let Some(alt) = otherwise {
                for s in alt {
                    check_pinned_stmt(s, pinned, analysis, errors);
                }
            }
        }
        _ => {}
    }
}

fn check_unsafe_stmts(
    stmts: &[Stmt],
    analysis: &Analysis,
    in_unsafe: bool,
    fn_name: &str,
    errors: &mut Vec<crate::diag::CompileError>,
    opts: &crate::CompileOptions,
) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Unsafe { .. } => {}
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    check_unsafe_expr(t, analysis, in_unsafe, fn_name, errors, opts);
                }
                check_unsafe_expr(value, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::TypedAssign { value, .. }
            | StmtKind::Expr(value)
            | StmtKind::Assert(value) => {
                check_unsafe_expr(value, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::AugAssign { target, value, .. } => {
                check_unsafe_expr(target, analysis, in_unsafe, fn_name, errors, opts);
                check_unsafe_expr(value, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::Return(Some(e)) => {
                check_unsafe_expr(e, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::If { arms, otherwise } => {
                for (c, b) in arms {
                    check_unsafe_expr(c.expr(), analysis, in_unsafe, fn_name, errors, opts);
                    check_unsafe_stmts(b, analysis, in_unsafe, fn_name, errors, opts);
                }
                if let Some(b) = otherwise {
                    check_unsafe_stmts(b, analysis, in_unsafe, fn_name, errors, opts);
                }
            }
            StmtKind::Match { subject, arms } => {
                check_unsafe_expr(subject, analysis, in_unsafe, fn_name, errors, opts);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        check_unsafe_expr(g, analysis, in_unsafe, fn_name, errors, opts);
                    }
                    check_unsafe_stmts(&arm.body, analysis, in_unsafe, fn_name, errors, opts);
                }
            }
            StmtKind::While { cond, body } => {
                check_unsafe_expr(cond.expr(), analysis, in_unsafe, fn_name, errors, opts);
                check_unsafe_stmts(body, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::For { iter, body, .. } => {
                check_unsafe_expr(iter, analysis, in_unsafe, fn_name, errors, opts);
                check_unsafe_stmts(body, analysis, in_unsafe, fn_name, errors, opts);
            }
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => {
                if crate::module_graph::eval_when_cond(cond, opts) {
                    check_unsafe_stmts(body, analysis, in_unsafe, fn_name, errors, opts);
                } else if let Some(b) = otherwise {
                    check_unsafe_stmts(b, analysis, in_unsafe, fn_name, errors, opts);
                }
            }
            _ => {}
        }
    }
}

fn check_unsafe_expr(
    expr: &Expr,
    analysis: &Analysis,
    in_unsafe: bool,
    fn_name: &str,
    errors: &mut Vec<crate::diag::CompileError>,
    opts: &crate::CompileOptions,
) {
    if matches!(expr.kind, ExprKind::UnsafeBlock { .. }) {
        return;
    }
    if !in_unsafe {
        if let ExprKind::Attr { recv, .. } = &expr.kind
            && let Some(rty) = analysis.expr_types.get(&recv.id)
        {
            let resolved = analysis.table.resolve_default(rty);
            if let Type::Struct { id, .. } = resolved
                && analysis.struct_defs.get(&id).is_some_and(|td| td.is_union)
            {
                errors.push(crate::diag::CompileError::with_col(
                    expr.line,
                    expr.col,
                    format!(
                        "E_UNSAFE_REQUIRED: чтение поля union внутри безопасной функции «{fn_name}» требует блока unsafe"
                    ),
                ));
            }
        }
        let is_unsafe_op = match &expr.kind {
            ExprKind::Call { func, .. } => {
                analysis.unsafe_calls.contains(&expr.id) || analysis.unsafe_calls.contains(&func.id)
            }
            ExprKind::Method { .. } => analysis.unsafe_calls.contains(&expr.id),
            _ => false,
        };
        if is_unsafe_op {
            errors.push(crate::diag::CompileError::with_col(
                expr.line,
                expr.col,
                format!(
                    "E_UNSAFE_REQUIRED: вызов unsafe/extern \"C\" функции внутри «{fn_name}» требует блока unsafe"
                ),
            ));
        }
    }
    match &expr.kind {
        ExprKind::DoBlock { stmts, result } | ExprKind::AsyncBlock { stmts, result, .. } => {
            check_unsafe_stmts(stmts, analysis, in_unsafe, fn_name, errors, opts);
            if let Some(r) = result {
                check_unsafe_expr(r, analysis, in_unsafe, fn_name, errors, opts);
            }
        }
        _ => {
            expr.kind.for_each_child(&mut |child| {
                check_unsafe_expr(child, analysis, in_unsafe, fn_name, errors, opts)
            });
        }
    }
}

fn check_forbid_unsafe_stmts(
    stmts: &[Stmt],
    errors: &mut Vec<crate::diag::CompileError>,
    opts: &crate::CompileOptions,
) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Unsafe { .. } => {
                errors.push(crate::diag::CompileError::new(
                    stmt.line,
                    "E_UNSAFE_FORBIDDEN_IN_APP: блок `unsafe` запрещён при forbid_unsafe_in_app = true",
                ));
            }
            StmtKind::If { arms, otherwise } => {
                for (c, b) in arms {
                    check_forbid_unsafe_expr(c.expr(), errors, opts);
                    check_forbid_unsafe_stmts(b, errors, opts);
                }
                if let Some(b) = otherwise {
                    check_forbid_unsafe_stmts(b, errors, opts);
                }
            }
            StmtKind::Match { subject, arms } => {
                check_forbid_unsafe_expr(subject, errors, opts);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        check_forbid_unsafe_expr(g, errors, opts);
                    }
                    check_forbid_unsafe_stmts(&arm.body, errors, opts);
                }
            }
            StmtKind::While { cond, body } => {
                check_forbid_unsafe_expr(cond.expr(), errors, opts);
                check_forbid_unsafe_stmts(body, errors, opts);
            }
            StmtKind::For { iter, body, .. } => {
                check_forbid_unsafe_expr(iter, errors, opts);
                check_forbid_unsafe_stmts(body, errors, opts);
            }
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => {
                if crate::module_graph::eval_when_cond(cond, opts) {
                    check_forbid_unsafe_stmts(body, errors, opts);
                } else if let Some(b) = otherwise {
                    check_forbid_unsafe_stmts(b, errors, opts);
                }
            }
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    check_forbid_unsafe_expr(t, errors, opts);
                }
                check_forbid_unsafe_expr(value, errors, opts);
            }
            StmtKind::TypedAssign { value, .. }
            | StmtKind::Expr(value)
            | StmtKind::Assert(value) => check_forbid_unsafe_expr(value, errors, opts),
            StmtKind::AugAssign { target, value, .. } => {
                check_forbid_unsafe_expr(target, errors, opts);
                check_forbid_unsafe_expr(value, errors, opts);
            }
            StmtKind::Return(Some(e)) => check_forbid_unsafe_expr(e, errors, opts),
            _ => {}
        }
    }
}

fn check_forbid_unsafe_expr(
    expr: &Expr,
    errors: &mut Vec<crate::diag::CompileError>,
    opts: &crate::CompileOptions,
) {
    if matches!(expr.kind, ExprKind::UnsafeBlock { .. }) {
        errors.push(crate::diag::CompileError::with_col(
            expr.line,
            expr.col,
            "E_UNSAFE_FORBIDDEN_IN_APP: выражение `unsafe { ... }` запрещено при forbid_unsafe_in_app = true",
        ));
        return;
    }
    match &expr.kind {
        ExprKind::DoBlock { stmts, result } | ExprKind::AsyncBlock { stmts, result, .. } => {
            check_forbid_unsafe_stmts(stmts, errors, opts);
            if let Some(r) = result {
                check_forbid_unsafe_expr(r, errors, opts);
            }
        }
        _ => {
            expr.kind
                .for_each_child(&mut |child| check_forbid_unsafe_expr(child, errors, opts));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{infer, lexer, parser};

    fn lower(source: &str) -> HirProgram {
        let tokens = lexer::lex(source).expect("lex ok");
        let program = parser::parse(&tokens).expect("parse ok");
        let analysis = infer::analyze(&program).expect("infer ok");
        lower_program(&program, &analysis, &analysis.param_modes)
    }

    #[test]
    fn lowers_sections_functions_and_param_modes_deterministically() {
        let src = "\
const:
    LIMIT = 10

common:
    items = [1, 2, 3]
    fn push_and_sum(xs, add):
        xs.append(add)
        return sum(xs) + LIMIT

part1:
    local = items
    print(push_and_sum(local, 4))

part2:
    res = items |>> it * 2 |> sum
    print(res)
";
        let hir_a = lower(src);
        let hir_b = lower(src);
        assert_eq!(hir_a, hir_b);
        assert_eq!(hir_a.entry_module, 0);
        let m = &hir_a.modules[0];
        assert_eq!(m.constants, vec!["LIMIT".to_string()]);
        assert!(m.const_body.is_some());
        assert!(m.common_body.is_some());
        assert!(m.part1.is_some());
        assert!(m.part2.is_some());
        assert_eq!(
            m.common_vars,
            vec![("items".to_string(), HirType::List(Box::new(HirType::Int)))]
        );
        assert_eq!(m.functions.len(), 1);
        let f = &m.functions[0];
        assert_eq!(f.name, "push_and_sum");
        assert_eq!(f.params[0].mode, ParamMode::Mutate);
        assert_eq!(f.params[1].mode, ParamMode::Value);
        assert_eq!(f.ret, HirType::Int);
        assert_eq!(f.common_reads, vec!["LIMIT".to_string()]);
    }

    #[test]
    fn lowers_match_if_let_comprehensions_and_do_blocks() {
        let src = "\
part1:
    fn maybe(x):
        if x > 0:
            return x
        return null
    if v = maybe(5):
        ys = [k * 2 for k in 0..v if k % 2 == 0]
        z = do {
            a = len(ys)
            a + 1
        }
        match z:
            1..=5 => print(z)
            _ => print(0)
";
        let hir = lower(src);
        let m = &hir.modules[0];
        assert_eq!(m.functions.len(), 1);
        assert!(m.functions[0].may_return_null);
        assert_eq!(m.functions[0].ret, HirType::Int);
        let p1 = m.part1.as_ref().unwrap();
        assert_eq!(p1.stmts.len(), 2);
        assert!(matches!(p1.stmts[1].kind, HirStmtKind::If { .. }));
    }
}
