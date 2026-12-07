// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::rc::Rc;

use aoclang_core::ast::{Expr, SectionKind};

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
}

impl Closure {
    pub fn fork_state(&self) -> Self {
        let fork_map = |rc: &SharedEnv| -> SharedEnv {
            let cloned: HashMap<String, Value> = rc
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                .collect();
            Rc::new(RefCell::new(cloned))
        };
        Self {
            expr_id: self.expr_id,
            params: Rc::clone(&self.params),
            body: Rc::clone(&self.body),
            is_stored: self.is_stored,
            captured_locals: self.captured_locals.as_ref().map(fork_map),
            captured_common: self.captured_common.as_ref().map(fork_map),
            owner_section: self.owner_section,
            module_id: self.module_id,
        }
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
}

#[derive(Clone, Debug)]
pub struct EnumValue {
    pub module_id: usize,
    pub type_name: String,
    pub variant: String,
    pub args: Vec<Value>,
    pub fields: Vec<(String, Value)>,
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
    Geom(Rc<GeomValue>),
    Closure(Rc<Closure>),
    SizedInt(Rc<SizedIntVal>),
    Result(Rc<Result<Value, Value>>),
    Struct(Rc<StructValue>),
    Enum(Rc<EnumValue>),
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
        Self::Struct(Rc::new(StructValue {
            module_id,
            name: name.into(),
            fields,
        }))
    }

    #[inline]
    pub fn enum_val(
        module_id: usize,
        type_name: impl Into<String>,
        variant: impl Into<String>,
        args: Vec<Value>,
    ) -> Self {
        Self::Enum(Rc::new(EnumValue {
            module_id,
            type_name: type_name.into(),
            variant: variant.into(),
            args,
            fields: Vec::new(),
        }))
    }

    #[inline]
    pub fn enum_struct_val(
        module_id: usize,
        type_name: impl Into<String>,
        variant: impl Into<String>,
        fields: Vec<(String, Value)>,
    ) -> Self {
        Self::Enum(Rc::new(EnumValue {
            module_id,
            type_name: type_name.into(),
            variant: variant.into(),
            args: Vec::new(),
            fields,
        }))
    }

    pub fn has_stateful_closure(&self) -> bool {
        match self {
            Value::Closure(rc) => {
                rc.is_stored && (rc.captured_locals.is_some() || rc.captured_common.is_some())
            }
            Value::List(rc) | Value::Tuple(rc) => rc.iter().any(Value::has_stateful_closure),
            Value::Dict(rc) => rc.values().any(Value::has_stateful_closure),
            Value::Result(rc) => match rc.as_ref() {
                Ok(v) | Err(v) => v.has_stateful_closure(),
            },
            Value::Struct(rc) => rc.fields.iter().any(|(_, v)| v.has_stateful_closure()),
            Value::Enum(rc) => {
                rc.args.iter().any(Value::has_stateful_closure)
                    || rc.fields.iter().any(|(_, v)| v.has_stateful_closure())
            }
            _ => false,
        }
    }

    /// Approximate live heap footprint reachable from `self`, deduplicating shared `Rc` nodes.
    pub fn live_bytes(&self, seen: &mut HashSet<usize>) -> usize {
        match self {
            Value::Unit
            | Value::Null
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::F32(_)
            | Value::Char(_) => 0,
            Value::Str(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                size_of::<String>().saturating_add(rc.capacity())
            }
            Value::Bytes(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                size_of::<Vec<u8>>().saturating_add(rc.capacity())
            }
            Value::Tuple(rc) | Value::List(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = size_of::<Vec<Value>>()
                    .saturating_add(rc.capacity().saturating_mul(size_of::<Value>()));
                for item in rc.iter() {
                    total = total.saturating_add(item.live_bytes(seen));
                }
                total
            }
            Value::Dict(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = rc.len().saturating_mul(64);
                for (k, v) in rc.iter() {
                    total = total
                        .saturating_add(k.0.live_bytes(seen))
                        .saturating_add(v.live_bytes(seen));
                }
                total
            }
            Value::Set(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = rc.len().saturating_mul(48);
                for item in rc.iter() {
                    total = total.saturating_add(item.0.live_bytes(seen));
                }
                total
            }
            Value::Grid(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                rc.cells.capacity().saturating_mul(size_of::<char>())
            }
            Value::RectIndex(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                rc.estimated_bytes()
            }
            Value::Geom(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                size_of::<GeomValue>()
            }
            Value::Closure(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = size_of::<Closure>();
                for env in [&rc.captured_locals, &rc.captured_common]
                    .into_iter()
                    .flatten()
                {
                    if seen.insert(Rc::as_ptr(env) as usize) {
                        for v in env.borrow().values() {
                            total = total.saturating_add(v.live_bytes(seen));
                        }
                    }
                }
                total
            }
            Value::SizedInt(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                size_of::<SizedIntVal>()
            }
            Value::Result(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                match rc.as_ref() {
                    Ok(v) | Err(v) => {
                        size_of::<Result<Value, Value>>().saturating_add(v.live_bytes(seen))
                    }
                }
            }
            Value::Struct(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = size_of::<StructValue>();
                for (_, v) in &rc.fields {
                    total = total.saturating_add(v.live_bytes(seen));
                }
                total
            }
            Value::Enum(rc) => {
                if !seen.insert(Rc::as_ptr(rc) as usize) {
                    return 0;
                }
                let mut total = size_of::<EnumValue>();
                for v in &rc.args {
                    total = total.saturating_add(v.live_bytes(seen));
                }
                for (_, v) in &rc.fields {
                    total = total.saturating_add(v.live_bytes(seen));
                }
                total
            }
        }
    }

    /// Deep-forks any stored closures holding captured state (matching native `FuncN::clone()`).
    pub fn fork_closures(self) -> Self {
        match self {
            Value::Closure(rc)
                if rc.is_stored
                    && (rc.captured_locals.is_some() || rc.captured_common.is_some()) =>
            {
                Value::Closure(Rc::new(rc.fork_state()))
            }
            Value::List(rc) if rc.iter().any(Value::has_stateful_closure) => {
                Value::list(rc.iter().cloned().map(Value::fork_closures).collect())
            }
            Value::Tuple(rc) if rc.iter().any(Value::has_stateful_closure) => {
                Value::tuple(rc.iter().cloned().map(Value::fork_closures).collect())
            }
            Value::Dict(rc) if rc.values().any(Value::has_stateful_closure) => Value::dict(
                rc.iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect(),
            ),
            Value::Result(rc)
                if rc
                    .as_ref()
                    .as_ref()
                    .map_or_else(Value::has_stateful_closure, Value::has_stateful_closure) =>
            {
                let mapped = match rc.as_ref() {
                    Ok(v) => Ok(v.clone().fork_closures()),
                    Err(e) => Err(e.clone().fork_closures()),
                };
                Value::result_val(mapped)
            }
            Value::Struct(rc) if rc.fields.iter().any(|(_, v)| v.has_stateful_closure()) => {
                let fields = rc
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect();
                Value::struct_val(rc.module_id, rc.name.clone(), fields)
            }
            Value::Enum(rc)
                if rc.args.iter().any(Value::has_stateful_closure)
                    || rc.fields.iter().any(|(_, v)| v.has_stateful_closure()) =>
            {
                let args = rc.args.iter().cloned().map(Value::fork_closures).collect();
                let fields = rc
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect();
                Value::Enum(Rc::new(EnumValue {
                    module_id: rc.module_id,
                    type_name: rc.type_name.clone(),
                    variant: rc.variant.clone(),
                    args,
                    fields,
                }))
            }
            other => other,
        }
    }

    /// Forks stateful closures only when shared (`strong_count > 1`), avoiding extra work on fresh rvalues.
    #[inline]
    pub fn fork_if_shared(self) -> Self {
        match self {
            Value::Closure(rc)
                if rc.is_stored
                    && Rc::strong_count(&rc) > 1
                    && (rc.captured_locals.is_some() || rc.captured_common.is_some()) =>
            {
                Value::Closure(Rc::new(rc.fork_state()))
            }
            Value::List(rc)
                if Rc::strong_count(&rc) > 1 && rc.iter().any(Value::has_stateful_closure) =>
            {
                Value::list(rc.iter().cloned().map(Value::fork_closures).collect())
            }
            Value::Tuple(rc)
                if Rc::strong_count(&rc) > 1 && rc.iter().any(Value::has_stateful_closure) =>
            {
                Value::tuple(rc.iter().cloned().map(Value::fork_closures).collect())
            }
            Value::Dict(rc)
                if Rc::strong_count(&rc) > 1 && rc.values().any(Value::has_stateful_closure) =>
            {
                Value::dict(
                    rc.iter()
                        .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                        .collect(),
                )
            }
            Value::Result(rc)
                if Rc::strong_count(&rc) > 1
                    && rc
                        .as_ref()
                        .as_ref()
                        .map_or_else(Value::has_stateful_closure, Value::has_stateful_closure) =>
            {
                let mapped = match rc.as_ref() {
                    Ok(v) => Ok(v.clone().fork_closures()),
                    Err(e) => Err(e.clone().fork_closures()),
                };
                Value::result_val(mapped)
            }
            Value::Struct(rc)
                if Rc::strong_count(&rc) > 1
                    && rc.fields.iter().any(|(_, v)| v.has_stateful_closure()) =>
            {
                let fields = rc
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect();
                Value::struct_val(rc.module_id, rc.name.clone(), fields)
            }
            Value::Enum(rc)
                if Rc::strong_count(&rc) > 1
                    && (rc.args.iter().any(Value::has_stateful_closure)
                        || rc.fields.iter().any(|(_, v)| v.has_stateful_closure())) =>
            {
                let args = rc.args.iter().cloned().map(Value::fork_closures).collect();
                let fields = rc
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect();
                Value::Enum(Rc::new(EnumValue {
                    module_id: rc.module_id,
                    type_name: rc.type_name.clone(),
                    variant: rc.variant.clone(),
                    args,
                    fields,
                }))
            }
            other => other,
        }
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
        }
    }

    /// Total ordering matching `aoclang::seq::AocCmp`.
    pub fn aoc_cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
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
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                if Rc::ptr_eq(a, b) {
                    return Ordering::Equal;
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.aoc_cmp(y) {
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
                    match x.cmp(y) {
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
                    match k1.cmp(k2).then_with(|| v1.aoc_cmp(v2)) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                a.len().cmp(&b.len())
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
            (Value::Geom(a), Value::Geom(b)) => {
                if Rc::ptr_eq(a, b) {
                    Ordering::Equal
                } else {
                    a.cmp(b)
                }
            }
            (Value::Closure(a), Value::Closure(b)) => a.expr_id.cmp(&b.expr_id),
            (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                (Ok(x), Ok(y)) => x.aoc_cmp(y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(x), Err(y)) => x.aoc_cmp(y),
            },
            (Value::Struct(a), Value::Struct(b)) => {
                let mut ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.name.cmp(&b.name));
                if !ord.is_eq() {
                    return ord;
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    ord = k1.cmp(k2).then_with(|| v1.aoc_cmp(v2));
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                a.fields.len().cmp(&b.fields.len())
            }
            (Value::Enum(a), Value::Enum(b)) => {
                let mut ord = a
                    .module_id
                    .cmp(&b.module_id)
                    .then_with(|| a.type_name.cmp(&b.type_name))
                    .then_with(|| a.variant.cmp(&b.variant));
                if !ord.is_eq() {
                    return ord;
                }
                for (x, y) in a.args.iter().zip(b.args.iter()) {
                    ord = x.aoc_cmp(y);
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                ord = a.args.len().cmp(&b.args.len());
                if !ord.is_eq() {
                    return ord;
                }
                for ((k1, v1), (k2, v2)) in a.fields.iter().zip(b.fields.iter()) {
                    ord = k1.cmp(k2).then_with(|| v1.aoc_cmp(v2));
                    if !ord.is_eq() {
                        return ord;
                    }
                }
                a.fields.len().cmp(&b.fields.len())
            }
            (a, b) => a.tag().cmp(&b.tag()),
        }
    }

    /// Standard equality matching Rust / aoclang semantics.
    /// Note: `List`/`Tuple`/`Dict` deliberately do NOT short-circuit on `Rc::ptr_eq`
    /// because `Float(NaN)` requires `[NaN] == [NaN]` to evaluate to `false`.
    pub fn aoc_eq(&self, other: &Self) -> bool {
        match (self, other) {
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
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.aoc_eq(y))
            }
            (Value::Set(a), Value::Set(b)) => Rc::ptr_eq(a, b) || a == b,
            (Value::Dict(a), Value::Dict(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.aoc_eq(v2))
            }
            (Value::Grid(a), Value::Grid(b)) => Rc::ptr_eq(a, b) || a == b,
            (Value::RectIndex(a), Value::RectIndex(b)) => Rc::ptr_eq(a, b) || a == b,
            (Value::Geom(a), Value::Geom(b)) => a.geom_eq(b),
            (Value::Result(a), Value::Result(b)) => match (a.as_ref(), b.as_ref()) {
                (Ok(x), Ok(y)) | (Err(x), Err(y)) => x.aoc_eq(y),
                _ => false,
            },
            (Value::Struct(a), Value::Struct(b)) => {
                a.module_id == b.module_id
                    && a.name == b.name
                    && a.fields.len() == b.fields.len()
                    && a.fields
                        .iter()
                        .zip(b.fields.iter())
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.aoc_eq(v2))
            }
            (Value::Enum(a), Value::Enum(b)) => {
                a.module_id == b.module_id
                    && a.type_name == b.type_name
                    && a.variant == b.variant
                    && a.args.len() == b.args.len()
                    && a.args.iter().zip(b.args.iter()).all(|(x, y)| x.aoc_eq(y))
                    && a.fields.len() == b.fields.len()
                    && a.fields
                        .iter()
                        .zip(b.fields.iter())
                        .all(|((k1, v1), (k2, v2))| k1 == k2 && v1.aoc_eq(v2))
            }
            _ => false,
        }
    }

    /// Standard `<` / `<=` / `>` / `>=` comparison matching Rust `PartialOrd`.
    pub fn aoc_partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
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
            (Value::Tuple(a), Value::Tuple(b)) | (Value::List(a), Value::List(b)) => {
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.aoc_partial_cmp(y)? {
                        Ordering::Equal => continue,
                        ord => return Some(ord),
                    }
                }
                a.len().partial_cmp(&b.len())
            }
            (Value::Grid(a), Value::Grid(b)) => a.partial_cmp(b),
            (Value::RectIndex(a), Value::RectIndex(b)) => a.partial_cmp(b),
            (Value::Geom(a), Value::Geom(b)) => a.partial_cmp(b),
            _ => Some(self.aoc_cmp(other)),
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
            | Value::Enum(_) => true,
        }
    }

    pub fn as_int(&self, line: u32) -> EvalResult<i64> {
        match self {
            Value::Int(n) => Ok(*n),
            Value::SizedInt(s) => i64::try_from(s.to_i128_lossy())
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
        let ensure = |out: &String, add: usize| -> EvalResult<()> {
            if out.len().saturating_add(add) > limit {
                return Err(EvalError::runtime(
                    line,
                    "превышен лимит объёма вывода (8 МиБ)",
                ));
            }
            Ok(())
        };
        match self {
            Value::Int(n) => {
                ensure(out, 24)?;
                let _ = write!(out, "{n}");
                Ok(())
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
                Ok(())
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
                Ok(())
            }
            Value::Bool(b) => {
                let s = if *b { "true" } else { "false" };
                ensure(out, s.len())?;
                out.push_str(s);
                Ok(())
            }
            Value::Char(c) => {
                let mut buf = [0u8; 4];
                quoted_bounded(c.encode_utf8(&mut buf), '\'', out, limit, line)
            }
            Value::Str(s) => quoted_bounded(s, '"', out, limit, line),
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
                Ok(())
            }
            Value::Unit => {
                ensure(out, 2)?;
                out.push_str("()");
                Ok(())
            }
            Value::Null => {
                ensure(out, 4)?;
                out.push_str("null");
                Ok(())
            }
            Value::List(xs) => {
                ensure(out, 2)?;
                out.push('[');
                for (i, item) in xs.iter().enumerate() {
                    if i > 0 {
                        ensure(out, 2)?;
                        out.push_str(", ");
                    }
                    item.try_show(out, limit, line)?;
                }
                ensure(out, 1)?;
                out.push(']');
                Ok(())
            }
            Value::Tuple(xs) => {
                ensure(out, 2)?;
                out.push('(');
                for (i, item) in xs.iter().enumerate() {
                    if i > 0 {
                        ensure(out, 2)?;
                        out.push_str(", ");
                    }
                    item.try_show(out, limit, line)?;
                }
                if xs.len() == 1 {
                    ensure(out, 1)?;
                    out.push(',');
                }
                ensure(out, 1)?;
                out.push(')');
                Ok(())
            }
            Value::Dict(map) => {
                ensure(out, 2)?;
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        ensure(out, 2)?;
                        out.push_str(", ");
                    }
                    k.0.try_show(out, limit, line)?;
                    ensure(out, 2)?;
                    out.push_str(": ");
                    v.try_show(out, limit, line)?;
                }
                ensure(out, 1)?;
                out.push('}');
                Ok(())
            }
            Value::Set(set) => {
                ensure(out, 2)?;
                out.push('{');
                for (i, item) in set.iter().enumerate() {
                    if i > 0 {
                        ensure(out, 2)?;
                        out.push_str(", ");
                    }
                    item.0.try_show(out, limit, line)?;
                }
                ensure(out, 1)?;
                out.push('}');
                Ok(())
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
                Ok(())
            }
            Value::RectIndex(r) => {
                let text = format!("RectIndex({})", r.len());
                ensure(out, text.len())?;
                out.push_str(&text);
                Ok(())
            }
            Value::Geom(g) => {
                let text = g.show_string();
                ensure(out, text.len())?;
                out.push_str(&text);
                Ok(())
            }
            Value::Closure(_) => {
                ensure(out, 4)?;
                out.push_str("<fn>");
                Ok(())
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
                Ok(())
            }
            Value::Result(res) => match res.as_ref() {
                Ok(v) => {
                    ensure(out, 4)?;
                    out.push_str("Ok(");
                    v.try_show(out, limit, line)?;
                    ensure(out, 1)?;
                    out.push(')');
                    Ok(())
                }
                Err(e) => {
                    ensure(out, 5)?;
                    out.push_str("Err(");
                    e.try_show(out, limit, line)?;
                    ensure(out, 1)?;
                    out.push(')');
                    Ok(())
                }
            },
            Value::Struct(s) => {
                ensure(out, s.name.len() + 3)?;
                out.push_str(&s.name);
                out.push_str(" {");
                for (i, (k, v)) in s.fields.iter().enumerate() {
                    ensure(out, k.len() + 4)?;
                    if i > 0 {
                        out.push(',');
                    }
                    out.push(' ');
                    out.push_str(k);
                    out.push_str(": ");
                    v.try_show(out, limit, line)?;
                }
                ensure(out, 2)?;
                if !s.fields.is_empty() {
                    out.push(' ');
                }
                out.push('}');
                Ok(())
            }
            Value::Enum(e) => {
                ensure(out, e.variant.len() + 2)?;
                out.push_str(&e.variant);
                if !e.args.is_empty() {
                    out.push('(');
                    for (i, a) in e.args.iter().enumerate() {
                        if i > 0 {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        a.try_show(out, limit, line)?;
                    }
                    ensure(out, 1)?;
                    out.push(')');
                } else if !e.fields.is_empty() {
                    out.push_str(" {");
                    for (i, (k, v)) in e.fields.iter().enumerate() {
                        ensure(out, k.len() + 4)?;
                        if i > 0 {
                            out.push(',');
                        }
                        out.push(' ');
                        out.push_str(k);
                        out.push_str(": ");
                        v.try_show(out, limit, line)?;
                    }
                    ensure(out, 2)?;
                    out.push_str(" }");
                }
                Ok(())
            }
        }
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
}
