// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::rc::Rc;

use aoclang_core::ast::{Expr, SectionKind};

use crate::bits::Bits;
use crate::geom::GeomValue;
use crate::rect::RectIndex;

pub const MAX_SINGLE_ALLOC_BYTES: usize = 1024 * 1024 * 1024;
pub const MAX_PART_ALLOC_BYTES: usize = 2usize * 1024 * 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CALL_DEPTH: u32 = 500;
const MAX_DEBUG_KEY_BYTES: usize = 512;

#[derive(Clone, Debug)]
pub enum EvalError {
    Runtime(Box<(u32, String)>),
    StepLimit { max_steps: u32 },
    BreakSignal,
    ContinueSignal,
    ReturnSignal,
}

impl EvalError {
    pub fn runtime(line: u32, message: impl Into<String>) -> Self {
        Self::Runtime(Box::new((line, message.into())))
    }

    pub fn adjusted_line(&self, line_offset: u32) -> Option<u32> {
        match self {
            Self::Runtime(inner) if inner.0 > 0 => Some(inner.0 + line_offset),
            _ => None,
        }
    }

    pub fn format_with_name(&self, name: &str, line_offset: u32) -> String {
        match self {
            Self::Runtime(inner) => {
                let (line, message) = &**inner;
                let adj = if *line > 0 { line + line_offset } else { 0 };
                if adj > 0 {
                    format!("aoc! {name}, строка {adj}: {message}")
                } else {
                    format!("aoc! {name}: {message}")
                }
            }
            Self::StepLimit { max_steps } => {
                format!(
                    "aoc! {name}: превышен лимит шагов выполнения ({max_steps}) — возможен бесконечный цикл"
                )
            }
            Self::BreakSignal | Self::ContinueSignal | Self::ReturnSignal => {
                format!("aoc! {name}: неожиданный выход из блока управления")
            }
        }
    }
}

pub type EvalResult<T> = Result<T, EvalError>;

#[inline]
pub fn check_single_alloc(bytes: usize, op: &str, line: u32) -> EvalResult<()> {
    if bytes > MAX_SINGLE_ALLOC_BYTES {
        return Err(EvalError::runtime(
            line,
            format!("{op}: превышен лимит памяти (1 ГиБ)"),
        ));
    }
    Ok(())
}

#[inline]
pub fn push_str_bounded(out: &mut String, s: &str, line: u32) -> EvalResult<()> {
    if out.len().saturating_add(s.len()) > MAX_OUTPUT_BYTES {
        return Err(EvalError::runtime(
            line,
            "превышен лимит объёма вывода (8 МиБ)",
        ));
    }
    out.push_str(s);
    Ok(())
}

#[inline]
pub fn push_char_bounded(out: &mut String, ch: char, line: u32) -> EvalResult<()> {
    if out.len().saturating_add(ch.len_utf8()) > MAX_OUTPUT_BYTES {
        return Err(EvalError::runtime(
            line,
            "превышен лимит объёма вывода (8 МиБ)",
        ));
    }
    out.push(ch);
    Ok(())
}

pub type SharedEnv = Rc<RefCell<HashMap<String, Value>>>;

thread_local! {
    static LIVE_STATEFUL_CLOSURES: Cell<usize> = const { Cell::new(0) };
}

#[inline]
pub fn has_any_live_stateful_closure() -> bool {
    LIVE_STATEFUL_CLOSURES.with(|c| c.get() > 0)
}

#[derive(Debug)]
struct StatefulClosureToken(bool);

impl StatefulClosureToken {
    #[inline]
    fn new(is_stateful: bool) -> Self {
        if is_stateful {
            LIVE_STATEFUL_CLOSURES.with(|c| c.set(c.get().saturating_add(1)));
        }
        Self(is_stateful)
    }
}

impl Clone for StatefulClosureToken {
    #[inline]
    fn clone(&self) -> Self {
        Self::new(self.0)
    }
}

impl Drop for StatefulClosureToken {
    #[inline]
    fn drop(&mut self) {
        if self.0 {
            LIVE_STATEFUL_CLOSURES.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
}

#[derive(Clone, Debug)]
pub struct Closure {
    pub expr_id: usize,
    pub params: Rc<[String]>,
    pub body: Rc<Expr>,
    pub is_stored: bool,
    pub captured_locals: Option<SharedEnv>,
    pub captured_common: Option<SharedEnv>,
    pub owner_section: SectionKind,
    pub module_id: Option<usize>,
    stateful_token: StatefulClosureToken,
}

impl Closure {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        expr_id: usize,
        params: Rc<[String]>,
        body: Rc<Expr>,
        is_stored: bool,
        captured_locals: Option<SharedEnv>,
        captured_common: Option<SharedEnv>,
        owner_section: SectionKind,
        module_id: Option<usize>,
    ) -> Self {
        let is_stateful = is_stored && (captured_locals.is_some() || captured_common.is_some());
        Self {
            expr_id,
            params,
            body,
            is_stored,
            captured_locals,
            captured_common,
            owner_section,
            module_id,
            stateful_token: StatefulClosureToken::new(is_stateful),
        }
    }

    #[inline]
    pub fn is_stateful(&self) -> bool {
        self.stateful_token.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Grid {
    pub cells: Vec<char>,
    pub w: usize,
    pub h: usize,
}

impl Grid {
    pub fn from_str_lines(lines: &[impl AsRef<str>], line: u32) -> EvalResult<Self> {
        let w = lines
            .first()
            .map(|l| l.as_ref().chars().count())
            .unwrap_or(0);
        let h = lines.len();
        for item in lines {
            let row_len = item.as_ref().chars().count();
            if row_len != w {
                return Err(EvalError::runtime(
                    line,
                    format!(
                        "сетка не прямоугольна: строка из {row_len} символов там, где остальные по {w}"
                    ),
                ));
            }
        }
        let total = w
            .checked_mul(h)
            .ok_or_else(|| EvalError::runtime(line, "размер сетки слишком велик"))?;
        let bytes = total.saturating_mul(size_of::<char>());
        check_single_alloc(bytes, "Grid", line)?;
        let mut cells = Vec::with_capacity(total);
        for item in lines {
            cells.extend(item.as_ref().chars());
        }
        Ok(Self { cells, w, h })
    }

    pub fn from_text(text: &str, line: u32) -> EvalResult<Self> {
        let lines: Vec<&str> = text.lines().collect();
        Self::from_str_lines(&lines, line)
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    #[inline]
    pub fn coords(&self, x: i64, y: i64) -> Option<(usize, usize)> {
        let ux = usize::try_from(x).ok()?;
        let uy = usize::try_from(y).ok()?;
        (ux < self.w && uy < self.h).then_some((ux, uy))
    }

    pub fn index(&self, x: i64, y: i64, line: u32) -> EvalResult<usize> {
        let Some((ux, uy)) = self.coords(x, y) else {
            return Err(EvalError::runtime(
                line,
                format!("координаты ({x}, {y}) вне сетки {}×{}", self.w, self.h),
            ));
        };
        Ok(uy * self.w + ux)
    }

    pub fn get(&self, x: i64, y: i64, line: u32) -> EvalResult<char> {
        let idx = self.index(x, y, line)?;
        Ok(self.cells[idx])
    }

    pub fn has(&self, x: i64, y: i64) -> bool {
        self.coords(x, y).is_some()
    }

    pub fn at(&self, x: i64, y: i64) -> char {
        match self.coords(x, y) {
            Some((ux, uy)) => self.cells[uy * self.w + ux],
            None => ' ',
        }
    }

    pub fn get_or(&self, x: i64, y: i64, default: char) -> char {
        match self.coords(x, y) {
            Some((ux, uy)) => self.cells[uy * self.w + ux],
            None => default,
        }
    }

    pub fn only(&self, value: char, line: u32) -> EvalResult<(i64, i64)> {
        let mut found: Option<(i64, i64)> = None;
        let mut count = 0usize;
        for (i, &c) in self.cells.iter().enumerate() {
            if c == value {
                count += 1;
                if found.is_none() {
                    found = Some(((i % self.w) as i64, (i / self.w) as i64));
                }
            }
        }
        match (found, count) {
            (Some(pos), 1) => Ok(pos),
            (_, 0) => Err(EvalError::runtime(
                line,
                format!("в сетке нет символа «{value}»"),
            )),
            (_, n) => Err(EvalError::runtime(
                line,
                format!("в сетке {n} вхождений символа «{value}», ожидалось ровно одно"),
            )),
        }
    }

    pub fn find(&self, value: char) -> Option<(i64, i64)> {
        self.cells
            .iter()
            .enumerate()
            .find(|&(_, &c)| c == value)
            .map(|(i, _)| ((i % self.w) as i64, (i / self.w) as i64))
    }

    pub fn find_all(&self, value: char) -> Vec<(i64, i64)> {
        self.cells
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c == value)
            .map(|(i, _)| ((i % self.w) as i64, (i / self.w) as i64))
            .collect()
    }

    pub fn count(&self, value: char) -> i64 {
        self.cells.iter().filter(|&&c| c == value).count() as i64
    }

    pub fn positions(&self) -> Vec<(i64, i64)> {
        (0..self.h as i64)
            .flat_map(|y| (0..self.w as i64).map(move |x| (x, y)))
            .collect()
    }

    pub fn neighbors(&self, p: (i64, i64), diag: bool) -> Vec<(i64, i64)> {
        let (x, y) = p;
        let dirs: &[(i64, i64)] = if diag { &DIRS8 } else { &DIRS4 };
        dirs.iter()
            .filter_map(|&(dx, dy)| {
                let nx = x.checked_add(dx)?;
                let ny = y.checked_add(dy)?;
                self.has(nx, ny).then_some((nx, ny))
            })
            .collect()
    }

    pub fn rows(&self) -> Vec<String> {
        (0..self.h)
            .map(|y| self.cells[y * self.w..(y + 1) * self.w].iter().collect())
            .collect()
    }

    pub fn cols(&self) -> Vec<String> {
        self.transpose().rows()
    }

    pub fn rotate(&self) -> Self {
        if self.w == 0 || self.h == 0 {
            return Self::default();
        }
        let mut cells = Vec::with_capacity(self.cells.len());
        for x in 0..self.w {
            for y in (0..self.h).rev() {
                cells.push(self.cells[y * self.w + x]);
            }
        }
        Self {
            cells,
            w: self.h,
            h: self.w,
        }
    }

    pub fn flip(&self) -> Self {
        if self.h == 0 {
            return Self::default();
        }
        if self.w == 0 {
            return Self {
                cells: Vec::new(),
                w: 0,
                h: self.h,
            };
        }
        let mut cells = Vec::with_capacity(self.cells.len());
        for y in (0..self.h).rev() {
            cells.extend_from_slice(&self.cells[y * self.w..(y + 1) * self.w]);
        }
        Self {
            cells,
            w: self.w,
            h: self.h,
        }
    }

    pub fn transpose(&self) -> Self {
        if self.w == 0 || self.h == 0 {
            return Self::default();
        }
        let mut cells = Vec::with_capacity(self.cells.len());
        for x in 0..self.w {
            for y in 0..self.h {
                cells.push(self.cells[y * self.w + x]);
            }
        }
        Self {
            cells,
            w: self.h,
            h: self.w,
        }
    }

    pub fn regions(&self, diag: bool) -> Vec<Vec<(i64, i64)>> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for p in self.positions() {
            if seen.contains(&p) {
                continue;
            }
            let value = self.at(p.0, p.1);
            let mut region = Vec::new();
            let mut queue = VecDeque::from([p]);
            seen.insert(p);
            while let Some(q) = queue.pop_front() {
                region.push(q);
                for r in self.neighbors(q, diag) {
                    if !seen.contains(&r) && self.at(r.0, r.1) == value {
                        seen.insert(r);
                        queue.push_back(r);
                    }
                }
            }
            out.push(region);
        }
        out
    }
}

pub const DIRS4: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
pub const DIRS8: [(i64, i64); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SizedIntKind {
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
}

impl SizedIntKind {
    pub fn is_unsigned(self) -> bool {
        matches!(
            self,
            Self::U8 | Self::U16 | Self::U32 | Self::U64 | Self::U128 | Self::Usize
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SizedIntVal {
    Signed(SizedIntKind, i128),
    Unsigned(SizedIntKind, u128),
}

impl SizedIntVal {
    pub fn from_lit(kind: SizedIntKind, neg: bool, mag: u128) -> Self {
        if kind.is_unsigned() {
            let raw = if neg { mag.wrapping_neg() } else { mag };
            Self::wrap_unsigned(kind, raw)
        } else {
            let signed = if neg {
                if mag == (1u128 << 127) {
                    i128::MIN
                } else {
                    -(mag as i128)
                }
            } else {
                mag as i128
            };
            Self::wrap_signed(kind, signed)
        }
    }

    pub fn wrap_signed(kind: SizedIntKind, v: i128) -> Self {
        let clamped = match kind {
            SizedIntKind::I8 => (v as i8) as i128,
            SizedIntKind::I16 => (v as i16) as i128,
            SizedIntKind::I32 => (v as i32) as i128,
            SizedIntKind::I128 => v,
            SizedIntKind::Isize => (v as isize) as i128,
            _ => v,
        };
        Self::Signed(kind, clamped)
    }

    pub fn wrap_unsigned(kind: SizedIntKind, v: u128) -> Self {
        let clamped = match kind {
            SizedIntKind::U8 => (v as u8) as u128,
            SizedIntKind::U16 => (v as u16) as u128,
            SizedIntKind::U32 => (v as u32) as u128,
            SizedIntKind::U64 => (v as u64) as u128,
            SizedIntKind::U128 => v,
            SizedIntKind::Usize => (v as usize) as u128,
            _ => v,
        };
        Self::Unsigned(kind, clamped)
    }

    pub fn kind(&self) -> SizedIntKind {
        match self {
            Self::Signed(k, _) | Self::Unsigned(k, _) => *k,
        }
    }

    pub fn zero(kind: SizedIntKind) -> Self {
        if kind.is_unsigned() {
            Self::Unsigned(kind, 0)
        } else {
            Self::Signed(kind, 0)
        }
    }

    pub fn one(kind: SizedIntKind) -> Self {
        if kind.is_unsigned() {
            Self::Unsigned(kind, 1)
        } else {
            Self::Signed(kind, 1)
        }
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Self::Signed(_, v) => *v == 0,
            Self::Unsigned(_, v) => *v == 0,
        }
    }

    pub fn to_i128_lossy(&self) -> i128 {
        match self {
            Self::Signed(_, v) => *v,
            Self::Unsigned(_, v) => *v as i128,
        }
    }

    pub fn to_f64(&self) -> f64 {
        match self {
            Self::Signed(_, v) => *v as f64,
            Self::Unsigned(_, v) => *v as f64,
        }
    }

    pub fn cmp_num(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Signed(_, a), Self::Signed(_, b)) => a.cmp(b),
            (Self::Unsigned(_, a), Self::Unsigned(_, b)) => a.cmp(b),
            (Self::Signed(_, a), Self::Unsigned(_, b)) => {
                if *a < 0 {
                    Ordering::Less
                } else {
                    (*a as u128).cmp(b)
                }
            }
            (Self::Unsigned(_, a), Self::Signed(_, b)) => {
                if *b < 0 {
                    Ordering::Greater
                } else {
                    a.cmp(&(*b as u128))
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct StructValue {
    pub module_id: usize,
    pub name: String,
    pub fields: Vec<(String, Value)>,
    pub may_have_stateful_closure: bool,
}

#[derive(Clone, Debug)]
pub struct EnumValue {
    pub module_id: usize,
    pub type_name: String,
    pub variant: String,
    pub variant_idx: usize,
    pub args: Vec<Value>,
    pub fields: Vec<(String, Value)>,
    pub may_have_stateful_closure: bool,
}

#[derive(Clone, Debug)]
pub enum Value {
    Unit,
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    F32(f32),
    Char(char),
    Str(Rc<String>),
    Bytes(Rc<Vec<u8>>),
    Tuple(Rc<Vec<Value>>),
    List(Rc<Vec<Value>>),
    Dict(Rc<BTreeMap<OrdValue, Value>>),
    Set(Rc<BTreeSet<OrdValue>>),
    Grid(Rc<Grid>),
    RectIndex(Rc<RectIndex>),
    Bits(Rc<Bits>),
    Geom(Rc<GeomValue>),
    Closure(Rc<Closure>),
    SizedInt(Rc<SizedIntVal>),
    Result(Rc<Result<Value, Value>>),
    Struct(Rc<StructValue>),
    Enum(Rc<EnumValue>),
    VisScene(u32),
}

impl Value {
    #[inline]
    pub fn str(s: impl Into<String>) -> Self {
        Self::Str(Rc::new(s.into()))
    }

    #[inline]
    pub fn bytes(b: Vec<u8>) -> Self {
        Self::Bytes(Rc::new(b))
    }

    #[inline]
    pub fn tuple(xs: Vec<Value>) -> Self {
        Self::Tuple(Rc::new(xs))
    }

    #[inline]
    pub fn list(xs: Vec<Value>) -> Self {
        Self::List(Rc::new(xs))
    }

    #[inline]
    pub fn dict(m: BTreeMap<OrdValue, Value>) -> Self {
        Self::Dict(Rc::new(m))
    }

    #[inline]
    pub fn set(s: BTreeSet<OrdValue>) -> Self {
        Self::Set(Rc::new(s))
    }

    #[inline]
    pub fn grid(g: Grid) -> Self {
        Self::Grid(Rc::new(g))
    }

    #[inline]
    pub fn rect_index(r: RectIndex) -> Self {
        Self::RectIndex(Rc::new(r))
    }

    pub fn bits(b: Bits) -> Self {
        Self::Bits(Rc::new(b))
    }

    #[inline]
    pub fn geom(g: GeomValue) -> Self {
        Self::Geom(Rc::new(g))
    }

    #[inline]
    pub fn closure(c: Closure) -> Self {
        Self::Closure(Rc::new(c))
    }

    #[inline]
    pub fn sized_int(s: SizedIntVal) -> Self {
        Self::SizedInt(Rc::new(s))
    }

    #[inline]
    pub fn result_val(r: Result<Value, Value>) -> Self {
        Self::Result(Rc::new(r))
    }

    #[inline]
    pub fn struct_val(
        module_id: usize,
        name: impl Into<String>,
        fields: Vec<(String, Value)>,
    ) -> Self {
        let may_have_stateful_closure =
            has_any_live_stateful_closure() && fields.iter().any(|(_, v)| v.has_stateful_closure());
        Self::Struct(Rc::new(StructValue {
            module_id,
            name: name.into(),
            fields,
            may_have_stateful_closure,
        }))
    }

    #[inline]
    pub fn enum_val(
        module_id: usize,
        type_name: impl Into<String>,
        variant: impl Into<String>,
        variant_idx: usize,
        args: Vec<Value>,
    ) -> Self {
        let may_have_stateful_closure =
            has_any_live_stateful_closure() && args.iter().any(Value::has_stateful_closure);
        Self::Enum(Rc::new(EnumValue {
            module_id,
            type_name: type_name.into(),
            variant: variant.into(),
            variant_idx,
            args,
            fields: Vec::new(),
            may_have_stateful_closure,
        }))
    }

    #[inline]
    pub fn enum_struct_val(
        module_id: usize,
        type_name: impl Into<String>,
        variant: impl Into<String>,
        variant_idx: usize,
        fields: Vec<(String, Value)>,
    ) -> Self {
        let may_have_stateful_closure =
            has_any_live_stateful_closure() && fields.iter().any(|(_, v)| v.has_stateful_closure());
        Self::Enum(Rc::new(EnumValue {
            module_id,
            type_name: type_name.into(),
            variant: variant.into(),
            variant_idx,
            args: Vec::new(),
            fields,
            may_have_stateful_closure,
        }))
    }

    pub fn has_stateful_closure(&self) -> bool {
        if !has_any_live_stateful_closure() {
            return false;
        }
        match self {
            Value::Closure(rc) => return rc.is_stateful(),
            Value::Struct(rc) if !rc.may_have_stateful_closure => return false,
            Value::Enum(rc) if !rc.may_have_stateful_closure => return false,
            Value::List(_)
            | Value::Tuple(_)
            | Value::Dict(_)
            | Value::Result(_)
            | Value::Struct(_)
            | Value::Enum(_) => {}
            _ => return false,
        }
        let mut stack: Vec<&Value> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        let mut cur = self;
        loop {
            match cur {
                Value::Closure(rc) => {
                    if rc.is_stateful() {
                        return true;
                    }
                }
                Value::List(rc) | Value::Tuple(rc) => {
                    if seen.insert(Rc::as_ptr(rc) as usize) {
                        stack.extend(rc.iter());
                    }
                }
                Value::Dict(rc) => {
                    if seen.insert(Rc::as_ptr(rc) as usize) {
                        stack.extend(rc.values());
                    }
                }
                Value::Result(rc) => {
                    if seen.insert(Rc::as_ptr(rc) as usize) {
                        match rc.as_ref() {
                            Ok(v) | Err(v) => {
                                cur = v;
                                continue;
                            }
                        }
                    }
                }
                Value::Struct(rc) => {
                    if rc.may_have_stateful_closure && seen.insert(Rc::as_ptr(rc) as usize) {
                        stack.extend(rc.fields.iter().map(|(_, v)| v));
                    }
                }
                Value::Enum(rc)
                    if rc.may_have_stateful_closure && seen.insert(Rc::as_ptr(rc) as usize) =>
                {
                    stack.extend(rc.args.iter());
                    stack.extend(rc.fields.iter().map(|(_, v)| v));
                }
                _ => {}
            }
            match stack.pop() {
                Some(next) => cur = next,
                None => return false,
            }
        }
    }

    /// Approximate live heap footprint reachable from `self`, deduplicating shared `Rc` nodes.
    pub fn live_bytes(&self, seen: &mut HashSet<usize>) -> usize {
        let mut total = 0usize;
        let mut stack: Vec<Value> = vec![self.clone()];
        while let Some(cur) = stack.pop() {
            match cur {
                Value::Unit
                | Value::Null
                | Value::Bool(_)
                | Value::Int(_)
                | Value::Float(_)
                | Value::F32(_)
                | Value::Char(_)
                | Value::VisScene(_) => {}
                Value::Str(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total =
                            total.saturating_add(size_of::<String>().saturating_add(rc.capacity()));
                    }
                }
                Value::Bytes(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total
                            .saturating_add(size_of::<Vec<u8>>().saturating_add(rc.capacity()));
                    }
                }
                Value::Tuple(rc) | Value::List(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(
                            size_of::<Vec<Value>>()
                                .saturating_add(rc.capacity().saturating_mul(size_of::<Value>())),
                        );
                        stack.extend(rc.iter().cloned());
                    }
                }
                Value::Dict(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(rc.len().saturating_mul(64));
                        for (k, v) in rc.iter() {
                            stack.push(k.0.clone());
                            stack.push(v.clone());
                        }
                    }
                }
                Value::Set(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(rc.len().saturating_mul(48));
                        for item in rc.iter() {
                            stack.push(item.0.clone());
                        }
                    }
                }
                Value::Grid(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total
                            .saturating_add(rc.cells.capacity().saturating_mul(size_of::<char>()));
                    }
                }
                Value::RectIndex(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(rc.estimated_bytes());
                    }
                }
                Value::Bits(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(rc.estimated_bytes());
                    }
                }
                Value::Geom(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<GeomValue>());
                    }
                }
                Value::Closure(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<Closure>());
                        for env in [&rc.captured_locals, &rc.captured_common]
                            .into_iter()
                            .flatten()
                        {
                            if seen.insert(Rc::as_ptr(env) as usize)
                                && let Ok(map) = env.try_borrow()
                            {
                                stack.extend(map.values().cloned());
                            }
                        }
                    }
                }
                Value::SizedInt(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<SizedIntVal>());
                    }
                }
                Value::Result(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<Result<Value, Value>>());
                        match rc.as_ref() {
                            Ok(v) | Err(v) => stack.push(v.clone()),
                        }
                    }
                }
                Value::Struct(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<StructValue>());
                        for (_, v) in &rc.fields {
                            stack.push(v.clone());
                        }
                    }
                }
                Value::Enum(rc) => {
                    if seen.insert(Rc::as_ptr(&rc) as usize) {
                        total = total.saturating_add(size_of::<EnumValue>());
                        stack.extend(rc.args.iter().cloned());
                        for (_, v) in &rc.fields {
                            stack.push(v.clone());
                        }
                    }
                }
            }
        }
        total
    }

    /// Deep-forks any stored closures holding captured state (matching native `FuncN::clone()`).
    #[inline]
    pub fn fork_closures(self) -> Self {
        if !has_any_live_stateful_closure() {
            return self;
        }
        if !self.has_stateful_closure() {
            return self;
        }
        fork_closures_iter(self)
    }

    /// Forks stateful closures only when shared (`strong_count > 1`), avoiding extra work on fresh rvalues.
    #[inline]
    pub fn fork_if_shared(self) -> Self {
        if !has_any_live_stateful_closure() {
            return self;
        }
        let is_shared_or_container = match &self {
            Value::Closure(rc) => Rc::strong_count(rc) > 1 && rc.is_stateful(),
            Value::List(_)
            | Value::Tuple(_)
            | Value::Dict(_)
            | Value::Result(_)
            | Value::Struct(_)
            | Value::Enum(_) => true,
            _ => false,
        };
        if !is_shared_or_container || !self.has_stateful_closure() {
            return self;
        }
        fork_closures_iter(self)
    }

    fn tag(&self) -> u8 {
        match self {
            Value::Null => 0,
            Value::Unit => 1,
            Value::Bool(_) => 2,
            Value::Int(_) => 3,
            Value::Float(_) => 4,
            Value::F32(_) => 5,
            Value::Char(_) => 6,
            Value::Str(_) => 7,
            Value::Bytes(_) => 8,
            Value::Tuple(_) => 9,
            Value::List(_) => 10,
            Value::Dict(_) => 11,
            Value::Set(_) => 12,
            Value::Grid(_) => 13,
            Value::RectIndex(_) => 14,
            Value::Geom(_) => 15,
            Value::Closure(_) => 16,
            Value::SizedInt(_) => 17,
            Value::Result(_) => 18,
            Value::Struct(_) => 19,
            Value::Enum(_) => 20,
            Value::VisScene(_) => 21,
            Value::Bits(_) => 22,
        }
    }

    /// Total ordering matching `aoclang::seq::AocCmp`.
    #[inline]
    pub fn aoc_cmp(&self, other: &Self) -> Ordering {
        self.aoc_cmp_depth(other, 0)
    }

    fn aoc_cmp_depth(&self, other: &Self, depth: usize) -> Ordering {
        if depth >= CMP_FAST_DEPTH {
            return aoc_cmp_iter(self, other);
        }
        match (self, other) {
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.aoc_cmp_depth(y, depth + 1) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                a.len().cmp(&b.len())
            }
            (Value::Set(a), Value::Set(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.0.aoc_cmp_depth(&y.0, depth + 1) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                a.len().cmp(&b.len())
            }
            (Value::Dict(a), Value::Dict(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                for ((k1, v1), (k2, v2)) in a.iter().zip(b.iter()) {
                    match k1
                        .0
                        .aoc_cmp_depth(&k2.0, depth + 1)
                        .then_with(|| v1.aoc_cmp_depth(v2, depth + 1))
                    {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                a.len().cmp(&b.len())
            }
            (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                (Ok(x), Ok(y)) => x.aoc_cmp_depth(y, depth + 1),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(x), Err(y)) => x.aoc_cmp_depth(y, depth + 1),
            },
            (Value::Struct(a), Value::Struct(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                let mut ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.name.cmp(&b.name));
                if !ord.is_eq() {
                    return ord;
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    ord = k1.cmp(k2).then_with(|| v1.aoc_cmp_depth(v2, depth + 1));
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                a.fields.len().cmp(&b.fields.len())
            }
            (Value::Enum(a), Value::Enum(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                let mut ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.type_name.cmp(&b.type_name))
                    .then_with(|| a.variant_idx.cmp(&b.variant_idx))
                    .then_with(|| a.variant.cmp(&b.variant));
                if !ord.is_eq() {
                    return ord;
                }
                for (x, y) in a.args.iter().zip(b.args.iter()) {
                    ord = x.aoc_cmp_depth(y, depth + 1);
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                ord = a.args.len().cmp(&b.args.len());
                if !ord.is_eq() {
                    return ord;
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    ord = k1.cmp(k2).then_with(|| v1.aoc_cmp_depth(v2, depth + 1));
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                a.fields.len().cmp(&b.fields.len())
            }
            _ => aoc_cmp_leaf(self, other),
        }
    }

    /// Standard equality matching Rust / aoclang semantics.
    /// Note: `List`/`Tuple`/`Dict` deliberately do NOT short-circuit on `Rc::ptr_eq`
    /// because `Float(NaN)` requires `[NaN] == [NaN]` to evaluate to `false`.
    #[inline]
    pub fn aoc_eq(&self, other: &Self) -> bool {
        self.aoc_eq_depth(other, 0)
    }

    fn aoc_eq_depth(&self, other: &Self, depth: usize) -> bool {
        if depth >= CMP_FAST_DEPTH {
            return aoc_eq_iter(self, other);
        }
        match (self, other) {
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|(x, y)| x.aoc_eq_depth(y, depth + 1))
            }
            (Value::Set(a), Value::Set(b)) => {
                Rc::ptr_eq(a, b)
                    || (a.len() == b.len()
                        && a.iter()
                            .zip(b.iter())
                            .all(|(x, y)| x.0.aoc_cmp_depth(&y.0, depth + 1).is_eq()))
            }
            (Value::Dict(a), Value::Dict(b)) => {
                a.len() == b.len()
                    && a.iter().zip(b.iter()).all(|((k1, v1), (k2, v2))| {
                        k1.0.aoc_cmp_depth(&k2.0, depth + 1).is_eq()
                            && v1.aoc_eq_depth(v2, depth + 1)
                    })
            }
            (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                (Ok(x), Ok(y)) | (Err(x), Err(y)) => x.aoc_eq_depth(y, depth + 1),
                _ => false,
            },
            (Value::Struct(a), Value::Struct(b)) => {
                a.module_id == b.module_id
                    && a.name == b.name
                    && a.fields.len() == b.fields.len()
                    && a.fields
                        .iter()
                        .zip(b.fields.iter())
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.aoc_eq_depth(v2, depth + 1))
            }
            (Value::Enum(a), Value::Enum(b)) => {
                a.module_id == b.module_id
                    && a.type_name == b.type_name
                    && a.variant == b.variant
                    && a.args.len() == b.args.len()
                    && a.args
                        .iter()
                        .zip(b.args.iter())
                        .all(|(x, y)| x.aoc_eq_depth(y, depth + 1))
                    && a.fields.len() == b.fields.len()
                    && a.fields
                        .iter()
                        .zip(b.fields.iter())
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.aoc_eq_depth(v2, depth + 1))
            }
            _ => aoc_eq_leaf(self, other),
        }
    }

    /// Standard `<` / `<=` / `>` / `>=` comparison matching Rust `PartialOrd`.
    #[inline]
    pub fn aoc_partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.aoc_partial_cmp_depth(other, 0)
    }

    fn aoc_partial_cmp_depth(&self, other: &Self, depth: usize) -> Option<Ordering> {
        if depth >= CMP_FAST_DEPTH {
            return aoc_partial_cmp_iter(self, other);
        }
        match (self, other) {
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.aoc_partial_cmp_depth(y, depth + 1)? {
                        Ordering::Equal => continue,
                        ord => return Some(ord),
                    }
                }
                Some(a.len().cmp(&b.len()))
            }
            (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                (Ok(x), Ok(y)) | (Err(x), Err(y)) => x.aoc_partial_cmp_depth(y, depth + 1),
                (Ok(_), Err(_)) => Some(Ordering::Less),
                (Err(_), Ok(_)) => Some(Ordering::Greater),
            },
            (Value::Struct(a), Value::Struct(b)) => {
                let ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.name.cmp(&b.name));
                if !ord.is_eq() {
                    return Some(ord);
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    match k1.cmp(k2) {
                        Ordering::Equal => match v1.aoc_partial_cmp_depth(v2, depth + 1)? {
                            Ordering::Equal => continue,
                            ord => return Some(ord),
                        },
                        ord => return Some(ord),
                    }
                }
                Some(a.fields.len().cmp(&b.fields.len()))
            }
            (Value::Enum(a), Value::Enum(b)) => {
                let ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.type_name.cmp(&b.type_name))
                    .then_with(|| a.variant_idx.cmp(&b.variant_idx))
                    .then_with(|| a.variant.cmp(&b.variant));
                if !ord.is_eq() {
                    return Some(ord);
                }
                for (x, y) in a.args.iter().zip(b.args.iter()) {
                    match x.aoc_partial_cmp_depth(y, depth + 1)? {
                        Ordering::Equal => continue,
                        ord => return Some(ord),
                    }
                }
                let args_len = a.args.len().cmp(&b.args.len());
                if !args_len.is_eq() {
                    return Some(args_len);
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    match k1.cmp(k2) {
                        Ordering::Equal => match v1.aoc_partial_cmp_depth(v2, depth + 1)? {
                            Ordering::Equal => continue,
                            ord => return Some(ord),
                        },
                        ord => return Some(ord),
                    }
                }
                Some(a.fields.len().cmp(&b.fields.len()))
            }
            (Value::Dict(a), Value::Dict(b)) => {
                for ((k1, v1), (k2, v2)) in a.iter().zip(b.iter()) {
                    match k1.0.aoc_partial_cmp_depth(&k2.0, depth + 1)? {
                        Ordering::Equal => match v1.aoc_partial_cmp_depth(v2, depth + 1)? {
                            Ordering::Equal => continue,
                            ord => return Some(ord),
                        },
                        ord => return Some(ord),
                    }
                }
                Some(a.len().cmp(&b.len()))
            }
            (Value::Set(a), Value::Set(b)) => {
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.0.aoc_partial_cmp_depth(&y.0, depth + 1)? {
                        Ordering::Equal => continue,
                        ord => return Some(ord),
                    }
                }
                Some(a.len().cmp(&b.len()))
            }
            _ => aoc_partial_cmp_leaf(self, other),
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::SizedInt(s) => !s.is_zero(),
            Value::Float(x) => *x != 0.0,
            Value::F32(x) => *x != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Bytes(b) => !b.is_empty(),
            Value::List(xs) => !xs.is_empty(),
            Value::Dict(m) => !m.is_empty(),
            Value::Set(s) => !s.is_empty(),
            Value::Grid(g) => !g.is_empty(),
            Value::RectIndex(r) => !r.is_empty(),
            Value::Bits(b) => !b.is_empty(),
            Value::Geom(g) => match g.as_ref() {
                GeomValue::Box2(b) => !b.is_empty(),
                GeomValue::Box3(b) => !b.is_empty(),
                _ => true,
            },
            Value::Unit
            | Value::Char(_)
            | Value::Tuple(_)
            | Value::Closure(_)
            | Value::Result(_)
            | Value::Struct(_)
            | Value::Enum(_)
            | Value::VisScene(_) => true,
        }
    }

    pub fn as_index(&self, line: u32) -> EvalResult<i64> {
        self.as_int(line)
            .map_err(|_| EvalError::runtime(line, "индекс за пределами диапазона"))
    }

    pub fn as_int(&self, line: u32) -> EvalResult<i64> {
        match self {
            Value::Int(n) => Ok(*n),
            Value::SizedInt(s) => match s.as_ref() {
                SizedIntVal::Signed(_, v) => i64::try_from(*v),
                SizedIntVal::Unsigned(_, v) => i64::try_from(*v),
            }
            .map_err(|_| EvalError::runtime(line, "целое число не помещается в i64")),
            _ => Err(EvalError::runtime(line, "ожидалось целое число")),
        }
    }

    pub fn as_float(&self, line: u32) -> EvalResult<f64> {
        match self {
            Value::Float(x) => Ok(*x),
            Value::F32(x) => Ok(f64::from(*x)),
            Value::Int(n) => Ok(*n as f64),
            Value::SizedInt(s) => Ok(s.to_f64()),
            _ => Err(EvalError::runtime(line, "ожидалось число")),
        }
    }

    pub fn as_bool(&self, line: u32) -> EvalResult<bool> {
        match self {
            Value::Bool(b) => Ok(*b),
            _ => Err(EvalError::runtime(line, "ожидалось логическое значение")),
        }
    }

    pub fn as_char(&self, line: u32) -> EvalResult<char> {
        match self {
            Value::Char(c) => Ok(*c),
            Value::Str(s) => s
                .chars()
                .next()
                .ok_or_else(|| EvalError::runtime(line, "у пустой строки нет символа")),
            _ => Err(EvalError::runtime(line, "ожидался символ")),
        }
    }

    pub fn as_str(&self, line: u32) -> EvalResult<&str> {
        match self {
            Value::Str(s) => Ok(s.as_str()),
            _ => Err(EvalError::runtime(line, "ожидалась строка")),
        }
    }

    pub fn as_pair_i64(&self, line: u32) -> EvalResult<(i64, i64)> {
        match self {
            Value::Tuple(items) if items.len() == 2 => {
                Ok((items[0].as_int(line)?, items[1].as_int(line)?))
            }
            _ => Err(EvalError::runtime(line, "ожидалась пара целых чисел")),
        }
    }

    pub fn as_triple_i64(&self, line: u32) -> EvalResult<(i64, i64, i64)> {
        match self {
            Value::Tuple(items) if items.len() == 3 => Ok((
                items[0].as_int(line)?,
                items[1].as_int(line)?,
                items[2].as_int(line)?,
            )),
            _ => Err(EvalError::runtime(line, "ожидалась тройка целых чисел")),
        }
    }

    /// Bounded representation inside containers (matching `aoclang::show::Show::show`).
    pub fn try_show(&self, out: &mut String, limit: usize, line: u32) -> EvalResult<()> {
        enum ShowTask<'a> {
            Val(&'a Value),
            Lit(&'static str),
            Seq {
                items: &'a [Value],
                idx: usize,
                close: &'static str,
                single_tuple: bool,
            },
            Dict {
                iter: std::collections::btree_map::Iter<'a, OrdValue, Value>,
                first: bool,
            },
            Set {
                iter: std::collections::btree_set::Iter<'a, OrdValue>,
                first: bool,
            },
            Fields {
                fields: &'a [(String, Value)],
                idx: usize,
                close: &'static str,
            },
        }

        let ensure = |out: &String, add: usize| -> EvalResult<()> {
            if out.len().saturating_add(add) > limit {
                return Err(EvalError::runtime(
                    line,
                    "превышен лимит объёма вывода (8 МиБ)",
                ));
            }
            Ok(())
        };

        let mut stack: Vec<ShowTask<'_>> = vec![ShowTask::Val(self)];
        while let Some(task) = stack.pop() {
            match task {
                ShowTask::Lit(s) => {
                    ensure(out, s.len())?;
                    out.push_str(s);
                }
                ShowTask::Seq {
                    items,
                    idx,
                    close,
                    single_tuple,
                } => {
                    if idx < items.len() {
                        if idx > 0 {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        stack.push(ShowTask::Seq {
                            items,
                            idx: idx + 1,
                            close,
                            single_tuple,
                        });
                        stack.push(ShowTask::Val(&items[idx]));
                    } else {
                        if single_tuple {
                            ensure(out, 1)?;
                            out.push(',');
                        }
                        ensure(out, close.len())?;
                        out.push_str(close);
                    }
                }
                ShowTask::Dict { mut iter, first } => {
                    if let Some((k, v)) = iter.next() {
                        if !first {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        stack.push(ShowTask::Dict { iter, first: false });
                        stack.push(ShowTask::Val(v));
                        stack.push(ShowTask::Lit(": "));
                        stack.push(ShowTask::Val(&k.0));
                    } else {
                        ensure(out, 1)?;
                        out.push('}');
                    }
                }
                ShowTask::Set { mut iter, first } => {
                    if let Some(item) = iter.next() {
                        if !first {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        stack.push(ShowTask::Set { iter, first: false });
                        stack.push(ShowTask::Val(&item.0));
                    } else {
                        ensure(out, 1)?;
                        out.push('}');
                    }
                }
                ShowTask::Fields { fields, idx, close } => {
                    if idx < fields.len() {
                        let (k, v) = &fields[idx];
                        ensure(out, k.len() + 4)?;
                        if idx > 0 {
                            out.push(',');
                        }
                        out.push(' ');
                        out.push_str(k);
                        out.push_str(": ");
                        stack.push(ShowTask::Fields {
                            fields,
                            idx: idx + 1,
                            close,
                        });
                        stack.push(ShowTask::Val(v));
                    } else {
                        ensure(out, close.len())?;
                        out.push_str(close);
                    }
                }
                ShowTask::Val(val) => match val {
                    Value::Int(n) => {
                        ensure(out, 24)?;
                        let _ = write!(out, "{n}");
                    }
                    Value::Float(x) => {
                        ensure(out, 32)?;
                        if x.is_finite() {
                            let _ = write!(out, "{x:?}");
                        } else if x.is_nan() {
                            out.push_str("nan");
                        } else if *x > 0.0 {
                            out.push_str("inf");
                        } else {
                            out.push_str("-inf");
                        }
                    }
                    Value::F32(x) => {
                        ensure(out, 32)?;
                        if x.is_finite() {
                            let _ = write!(out, "{x:?}");
                        } else if x.is_nan() {
                            out.push_str("nan");
                        } else if *x > 0.0 {
                            out.push_str("inf");
                        } else {
                            out.push_str("-inf");
                        }
                    }
                    Value::Bool(b) => {
                        let s = if *b { "true" } else { "false" };
                        ensure(out, s.len())?;
                        out.push_str(s);
                    }
                    Value::Char(c) => {
                        let mut buf = [0u8; 4];
                        quoted_bounded(c.encode_utf8(&mut buf), '\'', out, limit, line)?;
                    }
                    Value::Str(s) => quoted_bounded(s, '"', out, limit, line)?,
                    Value::Bytes(bs) => {
                        ensure(out, 2)?;
                        out.push('[');
                        for (i, b) in bs.iter().enumerate() {
                            if i > 0 {
                                ensure(out, 2)?;
                                out.push_str(", ");
                            }
                            ensure(out, 4)?;
                            let _ = write!(out, "{b}");
                        }
                        ensure(out, 1)?;
                        out.push(']');
                    }
                    Value::Unit => {
                        ensure(out, 2)?;
                        out.push_str("()");
                    }
                    Value::Null => {
                        ensure(out, 4)?;
                        out.push_str("null");
                    }
                    Value::List(xs) => {
                        ensure(out, 1)?;
                        out.push('[');
                        stack.push(ShowTask::Seq {
                            items: xs,
                            idx: 0,
                            close: "]",
                            single_tuple: false,
                        });
                    }
                    Value::Tuple(xs) => {
                        ensure(out, 1)?;
                        out.push('(');
                        stack.push(ShowTask::Seq {
                            items: xs,
                            idx: 0,
                            close: ")",
                            single_tuple: xs.len() == 1,
                        });
                    }
                    Value::Dict(map) => {
                        ensure(out, 1)?;
                        out.push('{');
                        stack.push(ShowTask::Dict {
                            iter: map.iter(),
                            first: true,
                        });
                    }
                    Value::Set(set) => {
                        ensure(out, 1)?;
                        out.push('{');
                        stack.push(ShowTask::Set {
                            iter: set.iter(),
                            first: true,
                        });
                    }
                    Value::Grid(g) => {
                        let needed = g.cells.len().saturating_add(g.h);
                        ensure(out, needed)?;
                        for y in 0..g.h {
                            if y > 0 {
                                out.push('\n');
                            }
                            for &ch in &g.cells[y * g.w..(y + 1) * g.w] {
                                ensure(out, ch.len_utf8())?;
                                out.push(ch);
                            }
                        }
                    }
                    Value::RectIndex(r) => {
                        let text = format!("RectIndex({})", r.len());
                        ensure(out, text.len())?;
                        out.push_str(&text);
                    }
                    Value::Bits(b) => {
                        ensure(out, 6)?;
                        out.push_str("Bits([");
                        let mut first = true;
                        for (wi, &word_init) in b.words().iter().enumerate() {
                            let mut word = word_init;
                            let base = (wi << 6) as u64;
                            while word != 0 {
                                let bit = base + u64::from(word.trailing_zeros());
                                word &= word - 1;
                                let sep_len = if first { 0 } else { 2 };
                                let digits = if bit == 0 {
                                    1
                                } else {
                                    (bit.ilog10() as usize) + 1
                                };
                                ensure(out, sep_len + digits)?;
                                if !first {
                                    out.push_str(", ");
                                }
                                first = false;
                                let _ = write!(out, "{bit}");
                            }
                        }
                        ensure(out, 2)?;
                        out.push_str("])");
                    }
                    Value::Geom(g) => {
                        let text = g.show_string();
                        ensure(out, text.len())?;
                        out.push_str(&text);
                    }
                    Value::Closure(_) => {
                        ensure(out, 4)?;
                        out.push_str("<fn>");
                    }
                    Value::SizedInt(s) => {
                        ensure(out, 42)?;
                        match s.as_ref() {
                            SizedIntVal::Signed(_, v) => {
                                let _ = write!(out, "{v}");
                            }
                            SizedIntVal::Unsigned(_, v) => {
                                let _ = write!(out, "{v}");
                            }
                        }
                    }
                    Value::Result(res) => match res.as_ref() {
                        Ok(v) => {
                            ensure(out, 3)?;
                            out.push_str("Ok(");
                            stack.push(ShowTask::Lit(")"));
                            stack.push(ShowTask::Val(v));
                        }
                        Err(e) => {
                            ensure(out, 4)?;
                            out.push_str("Err(");
                            stack.push(ShowTask::Lit(")"));
                            stack.push(ShowTask::Val(e));
                        }
                    },
                    Value::Struct(s) => {
                        ensure(out, s.name.len() + 2)?;
                        out.push_str(&s.name);
                        out.push_str(" {");
                        let close = if s.fields.is_empty() { "}" } else { " }" };
                        stack.push(ShowTask::Fields {
                            fields: &s.fields,
                            idx: 0,
                            close,
                        });
                    }
                    Value::Enum(e) => {
                        ensure(out, e.variant.len())?;
                        out.push_str(&e.variant);
                        if !e.args.is_empty() {
                            ensure(out, 1)?;
                            out.push('(');
                            stack.push(ShowTask::Seq {
                                items: &e.args,
                                idx: 0,
                                close: ")",
                                single_tuple: false,
                            });
                        } else if !e.fields.is_empty() {
                            ensure(out, 2)?;
                            out.push_str(" {");
                            stack.push(ShowTask::Fields {
                                fields: &e.fields,
                                idx: 0,
                                close: " }",
                            });
                        }
                    }
                    Value::VisScene(id) => {
                        let text = format!("VisScene({id})");
                        ensure(out, text.len())?;
                        out.push_str(&text);
                    }
                },
            }
        }
        Ok(())
    }

    /// Top-level representation (matching `aoclang::show::Show::show_top`).
    pub fn try_show_top(&self, out: &mut String, line: u32) -> EvalResult<()> {
        match self {
            Value::Char(c) => push_char_bounded(out, *c, line),
            Value::Str(s) => push_str_bounded(out, s, line),
            other => other.try_show(out, MAX_OUTPUT_BYTES, line),
        }
    }

    pub fn try_to_str(&self, line: u32) -> EvalResult<String> {
        let mut out = String::new();
        self.try_show_top(&mut out, line)?;
        Ok(out)
    }

    pub fn to_debug_key(&self) -> String {
        let mut out = String::new();
        if self.try_show(&mut out, MAX_DEBUG_KEY_BYTES, 0).is_err() {
            out.push_str("...");
        }
        out
    }
}

const CMP_FAST_DEPTH: usize = 32;

fn aoc_cmp_leaf(lhs: &Value, rhs: &Value) -> Ordering {
    match (lhs, rhs) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Unit, Value::Unit) => Ordering::Equal,
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::SizedInt(a), Value::SizedInt(b)) => a.cmp_num(b),
        (Value::SizedInt(a), Value::Int(b)) => {
            a.cmp_num(&SizedIntVal::Signed(SizedIntKind::I128, i128::from(*b)))
        }
        (Value::Int(a), Value::SizedInt(b)) => {
            SizedIntVal::Signed(SizedIntKind::I128, i128::from(*a)).cmp_num(b)
        }
        (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
        (Value::F32(a), Value::F32(b)) => a.total_cmp(b),
        (Value::F32(a), Value::Float(b)) => f64::from(*a).total_cmp(b),
        (Value::Float(a), Value::F32(b)) => a.total_cmp(&f64::from(*b)),
        (Value::Int(a), Value::Float(b)) => (*a as f64).total_cmp(b),
        (Value::Float(a), Value::Int(b)) => a.total_cmp(&(*b as f64)),
        (Value::Int(a), Value::F32(b)) => (*a as f32).total_cmp(b),
        (Value::F32(a), Value::Int(b)) => a.total_cmp(&(*b as f32)),
        (Value::SizedInt(a), Value::Float(b)) => a.to_f64().total_cmp(b),
        (Value::Float(a), Value::SizedInt(b)) => a.total_cmp(&b.to_f64()),
        (Value::SizedInt(a), Value::F32(b)) => (a.to_f64() as f32).total_cmp(b),
        (Value::F32(a), Value::SizedInt(b)) => a.total_cmp(&(b.to_f64() as f32)),
        (Value::Char(a), Value::Char(b)) => a.cmp(b),
        (Value::Str(a), Value::Str(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::Bytes(a), Value::Bytes(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::Char(a), Value::Str(b)) => {
            let mut buf = [0u8; 4];
            (*a.encode_utf8(&mut buf)).cmp(b.as_str())
        }
        (Value::Str(a), Value::Char(b)) => {
            let mut buf = [0u8; 4];
            a.as_str().cmp(&*b.encode_utf8(&mut buf))
        }
        (Value::Grid(a), Value::Grid(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::RectIndex(a), Value::RectIndex(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::Bits(a), Value::Bits(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::Geom(a), Value::Geom(b)) => {
            if Rc::ptr_eq(a, b) {
                Ordering::Equal
            } else {
                a.cmp(b)
            }
        }
        (Value::Closure(a), Value::Closure(b)) => a.expr_id.cmp(&b.expr_id),
        (Value::VisScene(a), Value::VisScene(b)) => a.cmp(b),
        (a, b) => a.tag().cmp(&b.tag()),
    }
}

fn aoc_cmp_iter(root_a: &Value, root_b: &Value) -> Ordering {
    enum CmpCursor<'a> {
        Slice {
            a: &'a [Value],
            b: &'a [Value],
            idx: usize,
        },
        Fields {
            a: &'a [(String, Value)],
            b: &'a [(String, Value)],
            idx: usize,
        },
        Set {
            a: std::collections::btree_set::Iter<'a, OrdValue>,
            b: std::collections::btree_set::Iter<'a, OrdValue>,
            len_cmp: Ordering,
        },
        Dict {
            a: std::collections::btree_map::Iter<'a, OrdValue, Value>,
            b: std::collections::btree_map::Iter<'a, OrdValue, Value>,
            pending_val: Option<(&'a Value, &'a Value)>,
            len_cmp: Ordering,
        },
    }

    let mut stack: Vec<CmpCursor<'_>> = Vec::new();
    let mut cur = Some((root_a, root_b));

    loop {
        if let Some((lhs, rhs)) = cur.take() {
            match (lhs, rhs) {
                (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        stack.push(CmpCursor::Slice { a, b, idx: 0 });
                    }
                }
                (Value::Set(a), Value::Set(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        stack.push(CmpCursor::Set {
                            a: a.iter(),
                            b: b.iter(),
                            len_cmp: a.len().cmp(&b.len()),
                        });
                    }
                }
                (Value::Dict(a), Value::Dict(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        stack.push(CmpCursor::Dict {
                            a: a.iter(),
                            b: b.iter(),
                            pending_val: None,
                            len_cmp: a.len().cmp(&b.len()),
                        });
                    }
                }
                (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                    (Ok(x), Ok(y)) | (Err(x), Err(y)) => {
                        cur = Some((x, y));
                        continue;
                    }
                    (Ok(_), Err(_)) => return Ordering::Less,
                    (Err(_), Ok(_)) => return Ordering::Greater,
                },
                (Value::Struct(a), Value::Struct(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        let ord = a
                            .module_id
                            .cmp(&b.module_id)
                            .then_with(|| a.name.cmp(&b.name));
                        if !ord.is_eq() {
                            return ord;
                        }
                        stack.push(CmpCursor::Fields {
                            a: &a.fields,
                            b: &b.fields,
                            idx: 0,
                        });
                    }
                }
                (Value::Enum(a), Value::Enum(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        let ord = a
                            .module_id
                            .cmp(&b.module_id)
                            .then_with(|| a.type_name.cmp(&b.type_name))
                            .then_with(|| a.variant_idx.cmp(&b.variant_idx))
                            .then_with(|| a.variant.cmp(&b.variant));
                        if !ord.is_eq() {
                            return ord;
                        }
                        stack.push(CmpCursor::Fields {
                            a: &a.fields,
                            b: &b.fields,
                            idx: 0,
                        });
                        stack.push(CmpCursor::Slice {
                            a: &a.args,
                            b: &b.args,
                            idx: 0,
                        });
                    }
                }
                _ => {
                    let ord = aoc_cmp_leaf(lhs, rhs);
                    if !ord.is_eq() {
                        return ord;
                    }
                }
            }
            continue;
        }

        let Some(top) = stack.last_mut() else {
            return Ordering::Equal;
        };
        match top {
            CmpCursor::Slice { a, b, idx } => {
                if *idx < a.len() && *idx < b.len() {
                    let i = *idx;
                    *idx += 1;
                    cur = Some((&a[i], &b[i]));
                } else {
                    let ord = a.len().cmp(&b.len());
                    if !ord.is_eq() {
                        return ord;
                    }
                    stack.pop();
                }
            }
            CmpCursor::Fields { a, b, idx } => {
                if *idx < a.len() && *idx < b.len() {
                    let i = *idx;
                    *idx += 1;
                    let k_ord = a[i].0.cmp(&b[i].0);
                    if !k_ord.is_eq() {
                        return k_ord;
                    }
                    cur = Some((&a[i].1, &b[i].1));
                } else {
                    let ord = a.len().cmp(&b.len());
                    if !ord.is_eq() {
                        return ord;
                    }
                    stack.pop();
                }
            }
            CmpCursor::Set { a, b, len_cmp } => match (a.next(), b.next()) {
                (Some(x), Some(y)) => {
                    cur = Some((&x.0, &y.0));
                }
                _ => {
                    let ord = *len_cmp;
                    if !ord.is_eq() {
                        return ord;
                    }
                    stack.pop();
                }
            },
            CmpCursor::Dict {
                a,
                b,
                pending_val,
                len_cmp,
            } => {
                if let Some((v1, v2)) = pending_val.take() {
                    cur = Some((v1, v2));
                } else {
                    match (a.next(), b.next()) {
                        (Some((k1, v1)), Some((k2, v2))) => {
                            *pending_val = Some((v1, v2));
                            cur = Some((&k1.0, &k2.0));
                        }
                        _ => {
                            let ord = *len_cmp;
                            if !ord.is_eq() {
                                return ord;
                            }
                            stack.pop();
                        }
                    }
                }
            }
        }
    }
}

fn aoc_eq_leaf(lhs: &Value, rhs: &Value) -> bool {
    match (lhs, rhs) {
        (Value::Null, Value::Null) => true,
        (Value::Null, _) | (_, Value::Null) => false,
        (Value::Unit, Value::Unit) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::SizedInt(a), Value::SizedInt(b)) => a.cmp_num(b).is_eq(),
        (Value::SizedInt(a), Value::Int(b)) => a
            .cmp_num(&SizedIntVal::Signed(SizedIntKind::I128, i128::from(*b)))
            .is_eq(),
        (Value::Int(a), Value::SizedInt(b)) => {
            SizedIntVal::Signed(SizedIntKind::I128, i128::from(*a))
                .cmp_num(b)
                .is_eq()
        }
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::F32(a), Value::F32(b)) => a == b,
        (Value::F32(a), Value::Float(b)) => f64::from(*a) == *b,
        (Value::Float(a), Value::F32(b)) => *a == f64::from(*b),
        (Value::Int(a), Value::Float(b)) => (*a as f64) == *b,
        (Value::Float(a), Value::Int(b)) => *a == (*b as f64),
        (Value::Int(a), Value::F32(b)) => (*a as f32) == *b,
        (Value::F32(a), Value::Int(b)) => *a == (*b as f32),
        (Value::SizedInt(a), Value::Float(b)) => a.to_f64() == *b,
        (Value::Float(a), Value::SizedInt(b)) => *a == b.to_f64(),
        (Value::SizedInt(a), Value::F32(b)) => (a.to_f64() as f32) == *b,
        (Value::F32(a), Value::SizedInt(b)) => *a == (b.to_f64() as f32),
        (Value::Char(a), Value::Char(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => Rc::ptr_eq(a, b) || a == b,
        (Value::Bytes(a), Value::Bytes(b)) => Rc::ptr_eq(a, b) || a == b,
        (Value::Char(a), Value::Str(b)) => b.len() == a.len_utf8() && b.starts_with(*a),
        (Value::Str(a), Value::Char(b)) => a.len() == b.len_utf8() && a.starts_with(*b),
        (Value::Grid(a), Value::Grid(b)) => Rc::ptr_eq(a, b) || a == b,
        (Value::RectIndex(a), Value::RectIndex(b)) => Rc::ptr_eq(a, b) || a == b,
        (Value::Bits(a), Value::Bits(b)) => Rc::ptr_eq(a, b) || a == b,
        (Value::Geom(a), Value::Geom(b)) => a.geom_eq(b),
        (Value::VisScene(a), Value::VisScene(b)) => a == b,
        _ => false,
    }
}

fn aoc_eq_iter(root_a: &Value, root_b: &Value) -> bool {
    enum EqCursor<'a> {
        Slice {
            a: &'a [Value],
            b: &'a [Value],
            idx: usize,
        },
        Fields {
            a: &'a [(String, Value)],
            b: &'a [(String, Value)],
            idx: usize,
        },
        Dict {
            a: std::collections::btree_map::Iter<'a, OrdValue, Value>,
            b: std::collections::btree_map::Iter<'a, OrdValue, Value>,
        },
    }

    let mut stack: Vec<EqCursor<'_>> = Vec::new();
    let mut cur = Some((root_a, root_b));

    loop {
        if let Some((lhs, rhs)) = cur.take() {
            match (lhs, rhs) {
                (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                    if a.len() != b.len() {
                        return false;
                    }
                    stack.push(EqCursor::Slice { a, b, idx: 0 });
                }
                (Value::Set(a), Value::Set(b)) => {
                    if !Rc::ptr_eq(a, b) {
                        if a.len() != b.len() {
                            return false;
                        }
                        for (x, y) in a.iter().zip(b.iter()) {
                            if !aoc_cmp_iter(&x.0, &y.0).is_eq() {
                                return false;
                            }
                        }
                    }
                }
                (Value::Dict(a), Value::Dict(b)) => {
                    if a.len() != b.len() {
                        return false;
                    }
                    stack.push(EqCursor::Dict {
                        a: a.iter(),
                        b: b.iter(),
                    });
                }
                (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                    (Ok(x), Ok(y)) | (Err(x), Err(y)) => {
                        cur = Some((x, y));
                        continue;
                    }
                    _ => return false,
                },
                (Value::Struct(a), Value::Struct(b)) => {
                    if a.module_id != b.module_id
                        || a.name != b.name
                        || a.fields.len() != b.fields.len()
                    {
                        return false;
                    }
                    stack.push(EqCursor::Fields {
                        a: &a.fields,
                        b: &b.fields,
                        idx: 0,
                    });
                }
                (Value::Enum(a), Value::Enum(b)) => {
                    if a.module_id != b.module_id
                        || a.type_name != b.type_name
                        || a.variant != b.variant
                        || a.args.len() != b.args.len()
                        || a.fields.len() != b.fields.len()
                    {
                        return false;
                    }
                    stack.push(EqCursor::Fields {
                        a: &a.fields,
                        b: &b.fields,
                        idx: 0,
                    });
                    stack.push(EqCursor::Slice {
                        a: &a.args,
                        b: &b.args,
                        idx: 0,
                    });
                }
                _ => {
                    if !aoc_eq_leaf(lhs, rhs) {
                        return false;
                    }
                }
            }
            continue;
        }

        let Some(top) = stack.last_mut() else {
            return true;
        };
        match top {
            EqCursor::Slice { a, b, idx } => {
                if *idx < a.len() {
                    let i = *idx;
                    *idx += 1;
                    cur = Some((&a[i], &b[i]));
                } else {
                    stack.pop();
                }
            }
            EqCursor::Fields { a, b, idx } => {
                if *idx < a.len() {
                    let i = *idx;
                    *idx += 1;
                    if a[i].0 != b[i].0 {
                        return false;
                    }
                    cur = Some((&a[i].1, &b[i].1));
                } else {
                    stack.pop();
                }
            }
            EqCursor::Dict { a, b } => match (a.next(), b.next()) {
                (Some((k1, v1)), Some((k2, v2))) => {
                    if !aoc_cmp_iter(&k1.0, &k2.0).is_eq() {
                        return false;
                    }
                    cur = Some((v1, v2));
                }
                _ => {
                    stack.pop();
                }
            },
        }
    }
}

fn aoc_partial_cmp_leaf(lhs: &Value, rhs: &Value) -> Option<Ordering> {
    match (lhs, rhs) {
        (Value::Null, Value::Null) => Some(Ordering::Equal),
        (Value::Int(a), Value::Int(b)) => a.partial_cmp(b),
        (Value::SizedInt(a), Value::SizedInt(b)) => Some(a.cmp_num(b)),
        (Value::SizedInt(a), Value::Int(b)) => {
            Some(a.cmp_num(&SizedIntVal::Signed(SizedIntKind::I128, i128::from(*b))))
        }
        (Value::Int(a), Value::SizedInt(b)) => {
            Some(SizedIntVal::Signed(SizedIntKind::I128, i128::from(*a)).cmp_num(b))
        }
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
        (Value::F32(a), Value::F32(b)) => a.partial_cmp(b),
        (Value::F32(a), Value::Float(b)) => f64::from(*a).partial_cmp(b),
        (Value::Float(a), Value::F32(b)) => a.partial_cmp(&f64::from(*b)),
        (Value::Int(a), Value::Float(b)) => (*a as f64).partial_cmp(b),
        (Value::Float(a), Value::Int(b)) => a.partial_cmp(&(*b as f64)),
        (Value::Int(a), Value::F32(b)) => (*a as f32).partial_cmp(b),
        (Value::F32(a), Value::Int(b)) => a.partial_cmp(&(*b as f32)),
        (Value::SizedInt(a), Value::Float(b)) => a.to_f64().partial_cmp(b),
        (Value::Float(a), Value::SizedInt(b)) => a.partial_cmp(&b.to_f64()),
        (Value::SizedInt(a), Value::F32(b)) => (a.to_f64() as f32).partial_cmp(b),
        (Value::F32(a), Value::SizedInt(b)) => a.partial_cmp(&(b.to_f64() as f32)),
        (Value::Bool(a), Value::Bool(b)) => a.partial_cmp(b),
        (Value::Char(a), Value::Char(b)) => a.partial_cmp(b),
        (Value::Str(a), Value::Str(b)) => a.partial_cmp(b),
        (Value::Bytes(a), Value::Bytes(b)) => a.partial_cmp(b),
        (Value::Char(a), Value::Str(b)) => {
            let mut buf = [0u8; 4];
            (*a.encode_utf8(&mut buf)).partial_cmp(b.as_str())
        }
        (Value::Str(a), Value::Char(b)) => {
            let mut buf = [0u8; 4];
            a.as_str().partial_cmp(&*b.encode_utf8(&mut buf))
        }
        (Value::Grid(a), Value::Grid(b)) => a.partial_cmp(b),
        (Value::RectIndex(a), Value::RectIndex(b)) => a.partial_cmp(b),
        (Value::Bits(a), Value::Bits(b)) => a.partial_cmp(b),
        (Value::Geom(a), Value::Geom(b)) => a.partial_cmp(b),
        (Value::Closure(a), Value::Closure(b)) => Some(a.expr_id.cmp(&b.expr_id)),
        (Value::VisScene(a), Value::VisScene(b)) => Some(a.cmp(b)),
        (a, b) if a.tag() != b.tag() => Some(a.tag().cmp(&b.tag())),
        _ => None,
    }
}

fn aoc_partial_cmp_iter(root_a: &Value, root_b: &Value) -> Option<Ordering> {
    enum PartialCmpCursor<'a> {
        Slice {
            a: &'a [Value],
            b: &'a [Value],
            idx: usize,
        },
        Fields {
            a: &'a [(String, Value)],
            b: &'a [(String, Value)],
            idx: usize,
        },
        Set {
            a: std::collections::btree_set::Iter<'a, OrdValue>,
            b: std::collections::btree_set::Iter<'a, OrdValue>,
            len_cmp: Ordering,
        },
        Dict {
            a: std::collections::btree_map::Iter<'a, OrdValue, Value>,
            b: std::collections::btree_map::Iter<'a, OrdValue, Value>,
            pending_val: Option<(&'a Value, &'a Value)>,
            len_cmp: Ordering,
        },
    }

    let mut stack: Vec<PartialCmpCursor<'_>> = Vec::new();
    let mut cur = Some((root_a, root_b));

    loop {
        if let Some((lhs, rhs)) = cur.take() {
            match (lhs, rhs) {
                (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                    stack.push(PartialCmpCursor::Slice {
                        a: a.as_slice(),
                        b: b.as_slice(),
                        idx: 0,
                    });
                }
                (Value::Set(a), Value::Set(b)) => {
                    stack.push(PartialCmpCursor::Set {
                        a: a.iter(),
                        b: b.iter(),
                        len_cmp: a.len().cmp(&b.len()),
                    });
                }
                (Value::Dict(a), Value::Dict(b)) => {
                    stack.push(PartialCmpCursor::Dict {
                        a: a.iter(),
                        b: b.iter(),
                        pending_val: None,
                        len_cmp: a.len().cmp(&b.len()),
                    });
                }
                (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                    (Ok(x), Ok(y)) | (Err(x), Err(y)) => {
                        cur = Some((x, y));
                        continue;
                    }
                    (Ok(_), Err(_)) => return Some(Ordering::Less),
                    (Err(_), Ok(_)) => return Some(Ordering::Greater),
                },
                (Value::Struct(a), Value::Struct(b)) => {
                    let ord = a
                        .module_id
                        .cmp(&b.module_id)
                        .then_with(|| a.name.cmp(&b.name));
                    if !ord.is_eq() {
                        return Some(ord);
                    }
                    stack.push(PartialCmpCursor::Fields {
                        a: &a.fields,
                        b: &b.fields,
                        idx: 0,
                    });
                }
                (Value::Enum(a), Value::Enum(b)) => {
                    let ord = a
                        .module_id
                        .cmp(&b.module_id)
                        .then_with(|| a.type_name.cmp(&b.type_name))
                        .then_with(|| a.variant_idx.cmp(&b.variant_idx))
                        .then_with(|| a.variant.cmp(&b.variant));
                    if !ord.is_eq() {
                        return Some(ord);
                    }
                    stack.push(PartialCmpCursor::Fields {
                        a: &a.fields,
                        b: &b.fields,
                        idx: 0,
                    });
                    stack.push(PartialCmpCursor::Slice {
                        a: &a.args,
                        b: &b.args,
                        idx: 0,
                    });
                }
                _ => {
                    let ord = aoc_partial_cmp_leaf(lhs, rhs)?;
                    if !ord.is_eq() {
                        return Some(ord);
                    }
                }
            }
            continue;
        }

        let Some(frame) = stack.last_mut() else {
            return Some(Ordering::Equal);
        };
        match frame {
            PartialCmpCursor::Slice { a, b, idx } => {
                if *idx < a.len() && *idx < b.len() {
                    let i = *idx;
                    *idx += 1;
                    cur = Some((&a[i], &b[i]));
                } else {
                    let ord = a.len().cmp(&b.len());
                    if !ord.is_eq() {
                        return Some(ord);
                    }
                    stack.pop();
                }
            }
            PartialCmpCursor::Fields { a, b, idx } => {
                if *idx < a.len() && *idx < b.len() {
                    let i = *idx;
                    *idx += 1;
                    let kord = a[i].0.cmp(&b[i].0);
                    if !kord.is_eq() {
                        return Some(kord);
                    }
                    cur = Some((&a[i].1, &b[i].1));
                } else {
                    let ord = a.len().cmp(&b.len());
                    if !ord.is_eq() {
                        return Some(ord);
                    }
                    stack.pop();
                }
            }
            PartialCmpCursor::Set { a, b, len_cmp } => {
                if let (Some(x), Some(y)) = (a.next(), b.next()) {
                    cur = Some((&x.0, &y.0));
                } else {
                    if !len_cmp.is_eq() {
                        return Some(*len_cmp);
                    }
                    stack.pop();
                }
            }
            PartialCmpCursor::Dict {
                a,
                b,
                pending_val,
                len_cmp,
            } => {
                if let Some((va, vb)) = pending_val.take() {
                    cur = Some((va, vb));
                } else if let (Some((ka, va)), Some((kb, vb))) = (a.next(), b.next()) {
                    *pending_val = Some((va, vb));
                    cur = Some((&ka.0, &kb.0));
                } else {
                    if !len_cmp.is_eq() {
                        return Some(*len_cmp);
                    }
                    stack.pop();
                }
            }
        }
    }
}

fn container_rc_ptr(val: &Value) -> Option<usize> {
    match val {
        Value::List(rc) | Value::Tuple(rc) => Some(Rc::as_ptr(rc) as usize),
        Value::Dict(rc) => Some(Rc::as_ptr(rc) as usize),
        Value::Result(rc) => Some(Rc::as_ptr(rc) as usize),
        Value::Struct(rc) => Some(Rc::as_ptr(rc) as usize),
        Value::Enum(rc) => Some(Rc::as_ptr(rc) as usize),
        _ => None,
    }
}

fn contains_stateful_memo(root: &Value, memo: &mut HashMap<usize, bool>) -> bool {
    match root {
        Value::Closure(rc) => return rc.is_stateful(),
        _ => {
            if let Some(ptr) = container_rc_ptr(root) {
                if let Some(&cached) = memo.get(&ptr) {
                    return cached;
                }
            } else {
                return false;
            }
        }
    }

    enum PostTask<'a> {
        Enter(&'a Value),
        Exit { ptr: usize, children: usize },
    }

    let mut stack: Vec<PostTask<'_>> = vec![PostTask::Enter(root)];
    let mut results: Vec<bool> = Vec::new();

    while let Some(task) = stack.pop() {
        match task {
            PostTask::Enter(v) => match v {
                Value::Closure(rc) => results.push(rc.is_stateful()),
                Value::List(rc) | Value::Tuple(rc) => {
                    let ptr = Rc::as_ptr(rc) as usize;
                    if let Some(&cached) = memo.get(&ptr) {
                        results.push(cached);
                    } else {
                        stack.push(PostTask::Exit {
                            ptr,
                            children: rc.len(),
                        });
                        for item in rc.iter() {
                            stack.push(PostTask::Enter(item));
                        }
                    }
                }
                Value::Dict(rc) => {
                    let ptr = Rc::as_ptr(rc) as usize;
                    if let Some(&cached) = memo.get(&ptr) {
                        results.push(cached);
                    } else {
                        stack.push(PostTask::Exit {
                            ptr,
                            children: rc.len(),
                        });
                        for val in rc.values() {
                            stack.push(PostTask::Enter(val));
                        }
                    }
                }
                Value::Result(rc) => {
                    let ptr = Rc::as_ptr(rc) as usize;
                    if let Some(&cached) = memo.get(&ptr) {
                        results.push(cached);
                    } else {
                        stack.push(PostTask::Exit { ptr, children: 1 });
                        match rc.as_ref() {
                            Ok(inner) | Err(inner) => stack.push(PostTask::Enter(inner)),
                        }
                    }
                }
                Value::Struct(rc) => {
                    if !rc.may_have_stateful_closure {
                        results.push(false);
                        continue;
                    }
                    let ptr = Rc::as_ptr(rc) as usize;
                    if let Some(&cached) = memo.get(&ptr) {
                        results.push(cached);
                    } else {
                        stack.push(PostTask::Exit {
                            ptr,
                            children: rc.fields.len(),
                        });
                        for (_, fv) in &rc.fields {
                            stack.push(PostTask::Enter(fv));
                        }
                    }
                }
                Value::Enum(rc) => {
                    if !rc.may_have_stateful_closure {
                        results.push(false);
                        continue;
                    }
                    let ptr = Rc::as_ptr(rc) as usize;
                    if let Some(&cached) = memo.get(&ptr) {
                        results.push(cached);
                    } else {
                        stack.push(PostTask::Exit {
                            ptr,
                            children: rc.args.len() + rc.fields.len(),
                        });
                        for arg in &rc.args {
                            stack.push(PostTask::Enter(arg));
                        }
                        for (_, fv) in &rc.fields {
                            stack.push(PostTask::Enter(fv));
                        }
                    }
                }
                _ => results.push(false),
            },
            PostTask::Exit { ptr, children } => {
                let start = results.len() - children;
                let any = results.drain(start..).any(|b| b);
                memo.insert(ptr, any);
                results.push(any);
            }
        }
    }

    results.pop().unwrap_or(false)
}

fn fork_closures_iter(root: Value) -> Value {
    enum ForkTask {
        Eval(Value),
        BuildList(usize),
        BuildTuple(usize),
        BuildDict(Vec<OrdValue>),
        BuildResult {
            is_ok: bool,
        },
        BuildStruct {
            module_id: usize,
            name: String,
            keys: Vec<String>,
        },
        BuildEnum {
            module_id: usize,
            type_name: String,
            variant: String,
            variant_idx: usize,
            arg_count: usize,
            field_keys: Vec<String>,
        },
        BuildClosure {
            expr_id: usize,
            params: Rc<[String]>,
            body: Rc<Expr>,
            is_stored: bool,
            owner_section: SectionKind,
            module_id: Option<usize>,
            local_keys: Option<Vec<String>>,
            common_keys: Option<Vec<String>>,
        },
    }

    let mut memo: HashMap<usize, bool> = HashMap::new();
    let mut tasks: Vec<ForkTask> = vec![ForkTask::Eval(root)];
    let mut results: Vec<Value> = Vec::new();

    while let Some(task) = tasks.pop() {
        match task {
            ForkTask::Eval(val) => {
                if !contains_stateful_memo(&val, &mut memo) {
                    results.push(val);
                    continue;
                }
                match val {
                    Value::Closure(rc) => {
                        let mut local_keys = None;
                        let mut local_vals = Vec::new();
                        if let Some(env) = &rc.captured_locals {
                            let borrow = env.borrow();
                            let mut keys = Vec::with_capacity(borrow.len());
                            for (k, v) in borrow.iter() {
                                keys.push(k.clone());
                                local_vals.push(v.clone());
                            }
                            local_keys = Some(keys);
                        }
                        let mut common_keys = None;
                        let mut common_vals = Vec::new();
                        if let Some(env) = &rc.captured_common {
                            let borrow = env.borrow();
                            let mut keys = Vec::with_capacity(borrow.len());
                            for (k, v) in borrow.iter() {
                                keys.push(k.clone());
                                common_vals.push(v.clone());
                            }
                            common_keys = Some(keys);
                        }
                        tasks.push(ForkTask::BuildClosure {
                            expr_id: rc.expr_id,
                            params: Rc::clone(&rc.params),
                            body: Rc::clone(&rc.body),
                            is_stored: rc.is_stored,
                            owner_section: rc.owner_section,
                            module_id: rc.module_id,
                            local_keys,
                            common_keys,
                        });
                        for v in common_vals.into_iter().rev() {
                            tasks.push(ForkTask::Eval(v));
                        }
                        for v in local_vals.into_iter().rev() {
                            tasks.push(ForkTask::Eval(v));
                        }
                    }
                    Value::List(rc) => {
                        tasks.push(ForkTask::BuildList(rc.len()));
                        for item in rc.iter().rev() {
                            tasks.push(ForkTask::Eval(item.clone()));
                        }
                    }
                    Value::Tuple(rc) => {
                        tasks.push(ForkTask::BuildTuple(rc.len()));
                        for item in rc.iter().rev() {
                            tasks.push(ForkTask::Eval(item.clone()));
                        }
                    }
                    Value::Dict(rc) => {
                        let keys: Vec<OrdValue> = rc.keys().cloned().collect();
                        tasks.push(ForkTask::BuildDict(keys));
                        for v in rc.values().rev() {
                            tasks.push(ForkTask::Eval(v.clone()));
                        }
                    }
                    Value::Result(rc) => match rc.as_ref() {
                        Ok(v) => {
                            tasks.push(ForkTask::BuildResult { is_ok: true });
                            tasks.push(ForkTask::Eval(v.clone()));
                        }
                        Err(e) => {
                            tasks.push(ForkTask::BuildResult { is_ok: false });
                            tasks.push(ForkTask::Eval(e.clone()));
                        }
                    },
                    Value::Struct(rc) => {
                        let keys: Vec<String> = rc.fields.iter().map(|(k, _)| k.clone()).collect();
                        tasks.push(ForkTask::BuildStruct {
                            module_id: rc.module_id,
                            name: rc.name.clone(),
                            keys,
                        });
                        for (_, v) in rc.fields.iter().rev() {
                            tasks.push(ForkTask::Eval(v.clone()));
                        }
                    }
                    Value::Enum(rc) => {
                        let field_keys: Vec<String> =
                            rc.fields.iter().map(|(k, _)| k.clone()).collect();
                        tasks.push(ForkTask::BuildEnum {
                            module_id: rc.module_id,
                            type_name: rc.type_name.clone(),
                            variant: rc.variant.clone(),
                            variant_idx: rc.variant_idx,
                            arg_count: rc.args.len(),
                            field_keys,
                        });
                        for (_, v) in rc.fields.iter().rev() {
                            tasks.push(ForkTask::Eval(v.clone()));
                        }
                        for arg in rc.args.iter().rev() {
                            tasks.push(ForkTask::Eval(arg.clone()));
                        }
                    }
                    other => results.push(other),
                }
            }
            ForkTask::BuildList(n) => {
                let start = results.len() - n;
                let items: Vec<Value> = results.drain(start..).collect();
                results.push(Value::list(items));
            }
            ForkTask::BuildTuple(n) => {
                let start = results.len() - n;
                let items: Vec<Value> = results.drain(start..).collect();
                results.push(Value::tuple(items));
            }
            ForkTask::BuildDict(keys) => {
                let start = results.len() - keys.len();
                let map: BTreeMap<OrdValue, Value> =
                    keys.into_iter().zip(results.drain(start..)).collect();
                results.push(Value::dict(map));
            }
            ForkTask::BuildResult { is_ok } => {
                let inner = results.pop().expect("result value on fork stack");
                let res = if is_ok { Ok(inner) } else { Err(inner) };
                results.push(Value::result_val(res));
            }
            ForkTask::BuildStruct {
                module_id,
                name,
                keys,
            } => {
                let start = results.len() - keys.len();
                let fields: Vec<(String, Value)> =
                    keys.into_iter().zip(results.drain(start..)).collect();
                results.push(Value::Struct(Rc::new(StructValue {
                    module_id,
                    name,
                    fields,
                    may_have_stateful_closure: true,
                })));
            }
            ForkTask::BuildEnum {
                module_id,
                type_name,
                variant,
                variant_idx,
                arg_count,
                field_keys,
            } => {
                let f_start = results.len() - field_keys.len();
                let fields: Vec<(String, Value)> = field_keys
                    .into_iter()
                    .zip(results.drain(f_start..))
                    .collect();
                let a_start = results.len() - arg_count;
                let args: Vec<Value> = results.drain(a_start..).collect();
                results.push(Value::Enum(Rc::new(EnumValue {
                    module_id,
                    type_name,
                    variant,
                    variant_idx,
                    args,
                    fields,
                    may_have_stateful_closure: true,
                })));
            }
            ForkTask::BuildClosure {
                expr_id,
                params,
                body,
                is_stored,
                owner_section,
                module_id,
                local_keys,
                common_keys,
            } => {
                let captured_common = common_keys.map(|keys| {
                    let start = results.len() - keys.len();
                    let map: HashMap<String, Value> =
                        keys.into_iter().zip(results.drain(start..)).collect();
                    Rc::new(RefCell::new(map))
                });
                let captured_locals = local_keys.map(|keys| {
                    let start = results.len() - keys.len();
                    let map: HashMap<String, Value> =
                        keys.into_iter().zip(results.drain(start..)).collect();
                    Rc::new(RefCell::new(map))
                });
                results.push(Value::closure(Closure::new(
                    expr_id,
                    params,
                    body,
                    is_stored,
                    captured_locals,
                    captured_common,
                    owner_section,
                    module_id,
                )));
            }
        }
    }

    results.pop().expect("root value on fork stack")
}

#[inline]
fn is_unique_container(val: &Value) -> bool {
    match val {
        Value::Tuple(rc) | Value::List(rc) => Rc::strong_count(rc) == 1 && !rc.is_empty(),
        Value::Dict(rc) => Rc::strong_count(rc) == 1 && !rc.is_empty(),
        Value::Set(rc) => Rc::strong_count(rc) == 1 && !rc.is_empty(),
        Value::Result(rc) => Rc::strong_count(rc) == 1 && !matches!(rc.as_ref(), Ok(Value::Unit)),
        Value::Struct(rc) => Rc::strong_count(rc) == 1 && !rc.fields.is_empty(),
        Value::Enum(rc) => {
            Rc::strong_count(rc) == 1 && (!rc.args.is_empty() || !rc.fields.is_empty())
        }
        Value::Closure(rc) => {
            Rc::strong_count(rc) == 1
                && (rc
                    .captured_locals
                    .as_ref()
                    .is_some_and(|e| Rc::strong_count(e) == 1)
                    || rc
                        .captured_common
                        .as_ref()
                        .is_some_and(|e| Rc::strong_count(e) == 1))
        }
        _ => false,
    }
}

fn drain_unique_children(val: &mut Value, stack: &mut Vec<Value>) {
    match val {
        Value::Tuple(rc) | Value::List(rc) => {
            if let Some(vec) = Rc::get_mut(rc) {
                for item in vec.drain(..) {
                    if is_unique_container(&item) {
                        stack.push(item);
                    }
                }
            }
        }
        Value::Dict(rc) => {
            if let Some(map) = Rc::get_mut(rc) {
                let old = std::mem::take(map);
                for (k, v) in old {
                    if is_unique_container(&k.0) {
                        stack.push(k.0);
                    }
                    if is_unique_container(&v) {
                        stack.push(v);
                    }
                }
            }
        }
        Value::Set(rc) => {
            if let Some(set) = Rc::get_mut(rc) {
                let old = std::mem::take(set);
                for item in old {
                    if is_unique_container(&item.0) {
                        stack.push(item.0);
                    }
                }
            }
        }
        Value::Result(rc) => {
            if let Some(res) = Rc::get_mut(rc) {
                let prev = std::mem::replace(res, Ok(Value::Unit));
                let inner = match prev {
                    Ok(v) | Err(v) => v,
                };
                if is_unique_container(&inner) {
                    stack.push(inner);
                }
            }
        }
        Value::Struct(rc) => {
            if let Some(st) = Rc::get_mut(rc) {
                for (_, v) in st.fields.drain(..) {
                    if is_unique_container(&v) {
                        stack.push(v);
                    }
                }
            }
        }
        Value::Enum(rc) => {
            if let Some(en) = Rc::get_mut(rc) {
                for v in en.args.drain(..) {
                    if is_unique_container(&v) {
                        stack.push(v);
                    }
                }
                for (_, v) in en.fields.drain(..) {
                    if is_unique_container(&v) {
                        stack.push(v);
                    }
                }
            }
        }
        Value::Closure(rc) => {
            if let Some(cl) = Rc::get_mut(rc) {
                for env_opt in [&mut cl.captured_locals, &mut cl.captured_common] {
                    if let Some(env_rc) = env_opt.take()
                        && Rc::strong_count(&env_rc) == 1
                        && let Ok(mut map) = env_rc.try_borrow_mut()
                    {
                        for (_, v) in map.drain() {
                            if is_unique_container(&v) {
                                stack.push(v);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn drop_iteratively_from_slice(items: impl IntoIterator<Item = Value>) {
    thread_local! {
        static IN_ITERATIVE_DROP: Cell<bool> = const { Cell::new(false) };
        static DROP_QUEUE: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    }

    DROP_QUEUE.with(|q| {
        let mut queue = q.borrow_mut();
        for v in items {
            if is_unique_container(&v) {
                queue.push(v);
            }
        }
    });

    let already_running = IN_ITERATIVE_DROP.with(|flag| {
        if flag.get() {
            true
        } else {
            flag.set(true);
            false
        }
    });
    if already_running {
        return;
    }

    struct ResetDropFlag;
    impl Drop for ResetDropFlag {
        fn drop(&mut self) {
            IN_ITERATIVE_DROP.with(|flag| flag.set(false));
        }
    }
    let _reset = ResetDropFlag;

    loop {
        let next = DROP_QUEUE.with(|q| q.borrow_mut().pop());
        let Some(mut val) = next else {
            break;
        };
        let mut children = Vec::new();
        drain_unique_children(&mut val, &mut children);
        if !children.is_empty() {
            DROP_QUEUE.with(|q| q.borrow_mut().extend(children));
        }
    }
}

impl Drop for StructValue {
    fn drop(&mut self) {
        if self.fields.is_empty() {
            return;
        }
        let fields = std::mem::take(&mut self.fields);
        drop_iteratively_from_slice(fields.into_iter().map(|(_, v)| v));
    }
}

impl Drop for EnumValue {
    fn drop(&mut self) {
        if self.args.is_empty() && self.fields.is_empty() {
            return;
        }
        let args = std::mem::take(&mut self.args);
        let fields = std::mem::take(&mut self.fields);
        drop_iteratively_from_slice(args.into_iter().chain(fields.into_iter().map(|(_, v)| v)));
    }
}

impl Drop for Closure {
    fn drop(&mut self) {
        let mut drained = Vec::new();
        for env_opt in [&mut self.captured_locals, &mut self.captured_common] {
            if let Some(env_rc) = env_opt.take()
                && Rc::strong_count(&env_rc) == 1
                && let Ok(mut map) = env_rc.try_borrow_mut()
            {
                for (_, v) in map.drain() {
                    if is_unique_container(&v) {
                        drained.push(v);
                    }
                }
            }
        }
        if !drained.is_empty() {
            drop_iteratively_from_slice(drained);
        }
    }
}

fn quoted_bounded(
    text: &str,
    quote: char,
    out: &mut String,
    limit: usize,
    line: u32,
) -> EvalResult<()> {
    if out.len().saturating_add(text.len()).saturating_add(2) > limit {
        return Err(EvalError::runtime(
            line,
            "превышен лимит объёма вывода (8 МиБ)",
        ));
    }
    out.push(quote);
    for c in text.chars() {
        let esc = match c {
            '\\' => Some("\\\\"),
            '"' if quote == '"' => Some("\\\""),
            '\'' if quote == '\'' => Some("\\'"),
            '\n' => Some("\\n"),
            '\t' => Some("\\t"),
            '\r' => Some("\\r"),
            _ => None,
        };
        if let Some(s) = esc {
            if out.len().saturating_add(s.len()).saturating_add(1) > limit {
                return Err(EvalError::runtime(
                    line,
                    "превышен лимит объёма вывода (8 МиБ)",
                ));
            }
            out.push_str(s);
        } else {
            if out.len().saturating_add(c.len_utf8()).saturating_add(1) > limit {
                return Err(EvalError::runtime(
                    line,
                    "превышен лимит объёма вывода (8 МиБ)",
                ));
            }
            out.push(c);
        }
    }
    out.push(quote);
    Ok(())
}

/// Wrapper providing `Ord` / `Eq` over `Value` via `Value::aoc_cmp`.
#[derive(Clone, Debug)]
pub struct OrdValue(pub Value);

impl PartialEq for OrdValue {
    fn eq(&self, other: &Self) -> bool {
        self.0.aoc_cmp(&other.0).is_eq()
    }
}

impl Eq for OrdValue {}

impl PartialOrd for OrdValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrdValue {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.aoc_cmp(&other.0)
    }
}

pub fn pair_val(a: i64, b: i64) -> Value {
    Value::tuple(vec![Value::Int(a), Value::Int(b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_is_at_most_16_bytes() {
        assert!(
            size_of::<Value>() <= 16,
            "expected size_of::<Value>() <= 16, got {}",
            size_of::<Value>()
        );
    }

    #[test]
    fn deep_value_operations_and_drop_are_stack_safe() {
        const DEPTH: usize = 60_000;
        let build_chain = |leaf: Value| {
            let mut cur = leaf;
            for _ in 0..DEPTH {
                cur = Value::struct_val(
                    0,
                    "Node",
                    vec![("children".to_string(), Value::list(vec![cur]))],
                );
            }
            cur
        };

        let a = build_chain(Value::Int(1));
        let b = build_chain(Value::Int(2));
        let a2 = build_chain(Value::Int(1));
        let nan_chain = build_chain(Value::Float(f64::NAN));

        assert!(!has_any_live_stateful_closure());
        assert!(!a.has_stateful_closure());
        assert_eq!(a.aoc_cmp(&a2), Ordering::Equal);
        assert_eq!(a.aoc_cmp(&b), Ordering::Less);
        assert_eq!(b.aoc_cmp(&a), Ordering::Greater);
        assert!(a.aoc_eq(&a2));
        assert!(!a.aoc_eq(&b));
        // NaN semantics preserved even at arbitrary depth.
        assert!(!nan_chain.aoc_eq(&nan_chain));

        // BTreeMap / BTreeSet keyed by 60k-deep OrdValue are stack-safe too.
        let mut deep_map = BTreeMap::new();
        deep_map.insert(OrdValue(a.clone()), Value::Int(10));
        deep_map.insert(OrdValue(b.clone()), Value::Int(20));
        assert_eq!(deep_map.len(), 2);
        assert!(deep_map[&OrdValue(a2.clone())].aoc_eq(&Value::Int(10)));
        let mut deep_set = BTreeSet::new();
        deep_set.insert(OrdValue(a.clone()));
        deep_set.insert(OrdValue(a2.clone()));
        deep_set.insert(OrdValue(b.clone()));
        assert_eq!(deep_set.len(), 2);
        assert!(deep_set.contains(&OrdValue(a2.clone())));
        let deep_dict_val = Value::dict(deep_map);
        let deep_set_val = Value::set(deep_set);
        assert!(deep_dict_val.aoc_eq(&deep_dict_val));
        assert!(deep_set_val.aoc_eq(&deep_set_val));
        drop(deep_dict_val);
        drop(deep_set_val);

        // Deep List partial_cmp preserves None on NaN (depth > CMP_FAST_DEPTH exercises iterative fallback).
        let mut l_nan = Value::Float(f64::NAN);
        let mut l_one = Value::Int(1);
        let mut l_two = Value::Int(2);
        for _ in 0..128 {
            l_nan = Value::list(vec![l_nan]);
            l_one = Value::list(vec![l_one]);
            l_two = Value::list(vec![l_two]);
        }
        assert_eq!(l_nan.aoc_partial_cmp(&l_nan), None);
        assert_eq!(l_one.aoc_partial_cmp(&l_two), Some(Ordering::Less));

        // live_bytes walks 60k nesting without overflowing stack.
        let mut seen = HashSet::new();
        assert!(a.live_bytes(&mut seen) > DEPTH * size_of::<StructValue>());

        // try_show hits output limit cleanly without overflowing stack.
        let mut out = String::new();
        let err = a
            .try_show(&mut out, 4096, 1)
            .expect_err("hits 4096 byte limit");
        assert!(err.format_with_name("t", 0).contains("лимит объёма вывода"));

        // Explicit drops tear down 60k-deep chains iteratively without overflowing stack.
        drop(a);
        drop(b);
        drop(a2);
        drop(nan_chain);
        drop(l_nan);
        drop(l_one);
        drop(l_two);
    }

    #[test]
    fn bits_try_show_streams_without_exceeding_limit() {
        let huge = Value::bits(
            Bits::empty()
                .invert(crate::bits::MAX_BIT_INDEX as i64, 1)
                .expect("valid MAX_BIT_INDEX width"),
        );

        let mut out = String::new();
        let err = huge
            .try_show(&mut out, MAX_OUTPUT_BYTES, 1)
            .expect_err("16M-bit mask must hit 8 MiB output limit");
        assert!(
            err.format_with_name("bits", 0)
                .contains("превышен лимит объёма вывода (8 МиБ)"),
            "unexpected error: {}",
            err.format_with_name("bits", 0)
        );
        assert!(out.len() <= MAX_OUTPUT_BYTES);
        assert!(out.starts_with("Bits([0, 1, 2, "));

        let key = huge.to_debug_key();
        assert!(key.starts_with("Bits([0, 1, 2, "));
        assert!(key.ends_with("..."));
        assert!(key.len() <= MAX_DEBUG_KEY_BYTES + 3);
    }
}
