use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::CompileError;
use crate::types::{Flex, Type, TypeTable, name};

mod collections;
mod dataset;
mod geom;
mod pipe;
#[cfg(test)]
mod tests_collections;

/// Область видимости: секция или функция.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Common,
    Part(SectionKind),
    /// Тело функции: секция, в которой функция определена, и её имя.
    Fn {
        section: SectionKind,
        name: String,
    },
}

impl Scope {
    fn from_section(kind: SectionKind) -> Scope {
        match kind {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        }
    }
}

/// Состояние потока выполнения в текущей точке.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowState {
    pub defined: HashSet<String>,
    pub nonnull: HashSet<String>,
    /// Поля common, уже инициализированные на этом пути, независимо от затеняющих имён.
    initialized_common: HashSet<String>,
    /// Факты `nonnull`, установленные внутри текущего выражения (`if..else`, `match`, `and`/`or`, включение).
    pub(super) local_nonnull: HashSet<String>,
}

impl FlowState {
    /// Состояние после ветвления, когда обе ветки ведут дальше: верно только то, что верно в обеих.
    fn merge(a: &FlowState, b: &FlowState) -> FlowState {
        FlowState {
            defined: a.defined.intersection(&b.defined).cloned().collect(),
            nonnull: a.nonnull.intersection(&b.nonnull).cloned().collect(),
            initialized_common: a
                .initialized_common
                .intersection(&b.initialized_common)
                .cloned()
                .collect(),
            local_nonnull: a
                .local_nonnull
                .intersection(&b.local_nonnull)
                .cloned()
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FnInfo {
    pub params: Vec<Type>,
    pub ret: Type,
    /// В функции есть `return null`: вызов даёт «может отсутствовать».
    pub may_return_null: bool,
}

/// Результат анализа программы; все типы в нём уже решены.
#[derive(Debug)]
pub struct Analysis {
    pub table: TypeTable,
    /// Тип выражения по номеру `Expr::id`.
    pub expr_types: HashMap<usize, Type>,
    /// Тип переменной по области видимости и имени.
    pub vars: HashMap<(Scope, String), Type>,
    /// Ключ — секция, в которой функция определена, и имя.
    pub functions: HashMap<(Scope, String), FnInfo>,
    /// Номера выражений-имён, стоящих после проверки на `null`.
    pub unwrapped: HashSet<usize>,
    /// Общие переменные, которые читает функция: по области видимости функции.
    pub common_reads: HashMap<Scope, BTreeSet<String>>,
    /// Тип значения после проверки на `null` у переменных, которым присваивали только `null`:
    /// по области видимости и имени. Без этого генерация не знала бы, чего не оказалось.
    pub null_inner: HashMap<(Scope, String), Type>,
    /// Внутреннее имя переменной по номеру выражения-имени: переменные цикла, включения и
    /// параметров стрелочной функции затеняют внешние и получают собственное внутреннее имя (`x#3`).
    pub names: HashMap<usize, String>,
    /// Постоянные циклы без достижимого break, по идентификатору оператора.
    pub diverging_loops: HashSet<usize>,
    /// Внутренние имена переменных цикла в порядке образца.
    pub loop_vars: HashMap<usize, Vec<String>>,
    /// Тип элемента перебора в цикле `for` по идентификатору оператора (для словаря — пара «ключ, значение»).
    pub loop_elements: HashMap<usize, Type>,
    /// По номеру выражения включения (`Comprehension`, `SetComp`, `DictComp`):
    /// для каждого предложения `(внутренние_имена_образца, тип_элемента)`.
    pub comp_clauses: HashMap<usize, Vec<(Vec<String>, Type)>>,
    /// Для привязок `if pat = expr` / `elif pat = expr` / `while pat = expr` по `(stmt.id, arm_index)`:
    /// внутренние имена листьев образца (для `_` — `"_"`).
    pub cond_vars: HashMap<(usize, usize), Vec<String>>,
    /// Распакованный тип значения правой части `Cond::Let` по `(stmt.id, arm_index)`.
    pub cond_payloads: HashMap<(usize, usize), Type>,
    /// Для оператора `match` по `(stmt.id, arm_index)`: отображение имени переменной образца во внутреннее имя (`x#N`).
    pub match_stmt_vars: HashMap<(usize, usize), HashMap<String, String>>,
    /// Для выражения `match` по `(expr.id, arm_index)`: отображение имени переменной образца во внутреннее имя (`x#N`).
    pub match_expr_vars: HashMap<(usize, usize), HashMap<String, String>>,
    /// Разобранные шаблоны для вызовов `s.parse("...")`, `s.scan("...")`, `s.matches("...")` по `expr.id`.
    pub parsed_templates: HashMap<usize, Vec<crate::template::TemplatePart>>,
    /// Переменные, которые меняются на месте (по области видимости и внутреннему имени).
    pub mutated: HashSet<(Scope, String)>,
    /// Выражения-имена, непосредственно подвергаемые мутации на месте (`expr.id` → внутреннее имя).
    pub mutated_exprs: HashMap<usize, String>,
    /// Где меняют переменную: область, в которой стоит изменение (в том числе стрелочная функция).
    pub mutated_where: HashMap<Scope, BTreeSet<String>>,
    /// Общие переменные, изменяемые на месте внутри какой-либо пользовательской функции.
    pub common_modified_by_fns: HashSet<String>,
    /// Область, в которой записана стрелочная функция (без других стрелочных функций между ними).
    pub lambda_roots: HashMap<Scope, Scope>,
    /// Сохранённые стрелочные функции — по номеру выражения.
    pub stored_lambdas: std::collections::HashSet<usize>,
    /// Способ передачи параметров функции пользователя: по области определения и имени.
    pub param_modes: HashMap<(Scope, String), Vec<ParamMode>>,
    /// Имена констант, объявленных в секции `const`.
    pub constants: BTreeSet<String>,
    /// Пониженные выражения для конвейеров (`Pipe`) и UFCS-коллбэков — по исходному `Expr::id`.
    pub lowered: HashMap<usize, Expr>,
    /// Номера `ExprKind::Lambda`, принимающих один кортеж и автоматически распаковывающих его в параметры.
    pub tuple_lambdas: HashSet<usize>,
    /// Исходные имена блочно-локальных переменных внутри каждого `ExprKind::DoBlock` по `expr.id`.
    pub do_local_names: HashMap<usize, Vec<String>>,
    /// Параметры стрелочных функций, которым присваивается новое значение внутри `do { ... }`.
    pub mutated_lambda_params: HashSet<(Scope, String)>,
    /// Нефатальные предупреждения компилятора (например, неявное дробное деление переменной из целого литерала).
    pub warnings: Vec<CompileError>,
}

/// Как функция пользователя получает параметр.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    /// По значению: копируемые типы, а также контейнеры, которым функция присваивает новое значение.
    Value,
    /// По неизменяемой ссылке: контейнер только читается.
    Read,
    /// По изменяемой ссылке: функция меняет контейнер на месте.
    Mutate,
}

/// Анализ идёт в три прохода. Первый выводит типы, но ещё не знает, какие значения «могут
/// отсутствовать», и из-за этого связывает их типы с типами других переменных. Второй проход знает
/// это из первого и уже не связывает непроверенные значения — его типы чисты. Третий перепроверяет
/// поток по чистым типам; возвращаются его ошибки.
pub fn analyze(program: &Program) -> Result<Analysis, Vec<CompileError>> {
    let (first, _) = run(program, None);
    let (second, _) = run(program, Some(&first));
    let (third, errors) = run(program, Some(&second));
    if errors.is_empty() {
        Ok(third)
    } else {
        Err(errors)
    }
}

fn run(program: &Program, previous: Option<&Analysis>) -> (Analysis, Vec<CompileError>) {
    let synth_base = pipe::max_expr_id_in_program(program) + 16;
    Infer {
        program,
        table: TypeTable::new(),
        previous,
        errors: Vec::new(),
        expr_types: HashMap::new(),
        vars: HashMap::new(),
        var_lines: HashMap::new(),
        functions: HashMap::new(),
        fn_lines: HashMap::new(),
        fn_locals: HashMap::new(),
        fn_params: HashMap::new(),
        constants: BTreeSet::new(),
        const_declarations: HashMap::new(),
        building_const: false,
        unwrapped: Vec::new(),
        common_reads: HashMap::new(),
        call_edges: HashSet::new(),
        common_calls: HashMap::new(),
        null_inner: HashMap::new(),
        names: HashMap::new(),
        diverging_loops: HashSet::new(),
        loop_vars: HashMap::new(),
        loop_elements: HashMap::new(),
        comp_clauses: HashMap::new(),
        cond_vars: HashMap::new(),
        cond_payloads: HashMap::new(),
        match_stmt_vars: HashMap::new(),
        match_expr_vars: HashMap::new(),
        parsed_templates: HashMap::new(),
        mutated: HashSet::new(),
        mutated_exprs: HashMap::new(),
        mutated_where: HashMap::new(),
        lambda_roots: HashMap::new(),
        shadow_counter: 0,
        element_uses: Vec::new(),
        loop_bindings: Vec::new(),
        pending_args: Vec::new(),
        break_states: Vec::new(),
        continue_states: Vec::new(),
        lambda_captures: HashMap::new(),
        lambda_of_var: HashMap::new(),
        stored_lambdas: std::collections::HashSet::new(),
        null_handled_uses: HashSet::new(),
        bindings: HashMap::new(),
        lambda_parents: HashMap::new(),
        key_sites: Vec::new(),
        cmp_sites: Vec::new(),
        join_sites: Vec::new(),
        value_returns: HashSet::new(),
        pending_strip: Vec::new(),
        loop_depth: 0,
        block_depth: 0,
        synth_base,
        pre_inferred: HashMap::new(),
        lowered: HashMap::new(),
        tuple_lambdas: HashSet::new(),
        do_local_names: HashMap::new(),
        lambda_params: HashMap::new(),
        mutated_lambda_params: HashSet::new(),
        int_lit_vars: HashSet::new(),
        div_var_uses: Vec::new(),
    }
    .whole_program()
}

const BUILTINS: &[&str] = &[
    "print",
    "dbg",
    "tap",
    "input",
    "abs",
    "min",
    "max",
    "str",
    "int",
    "float",
    "range",
    "len",
    "sum",
    "prod",
    "sorted",
    "sorted!",
    "reversed",
    "zip",
    "pairs",
    "triples",
    "count_by",
    "group_by",
    "unique",
    "transpose",
    "flatten",
    "repeat",
    "set",
    "list",
    "find",
    "all",
    "any",
    "mean",
    "median",
    "cumsum",
    "diff",
    "sign",
    "sqrt",
    "floor",
    "ceil",
    "round",
    "gcd",
    "lcm",
    "Grid",
    "RectIndex",
    "in_rect",
    "count_in_rect",
    "dot",
    "cross",
    "ccw",
    "perp",
    "is_parallel",
    "is_perp",
    "unit_step",
    "dist",
    "dist2",
    "Rectangle",
    "Rect",
    "Box",
    "bbox",
    "Segment",
    "Ray",
    "ray_through",
    "Line",
    "Circle",
    "Sphere",
    "intersects",
    "intersect",
    "bfs",
    "dfs",
    "path",
    "dijkstra",
    "components",
    "toposort",
    "fixpoint",
    "cycle",
    "crt",
    "solve",
    "extrapolate",
    "DIRS4",
    "DIRS8",
    "NORTH",
    "EAST",
    "SOUTH",
    "WEST",
    "LEFT",
    "RIGHT",
    "FORWARD",
    "BACK",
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
    "divisors",
    "permutations",
    "combinations",
    "comb_rep",
    "product",
    "choices",
    "subsets",
    "all_pairs",
    "choose",
    "factorial",
    "bfs_multi",
    "dijkstra_path",
    "dijkstra_best",
    "astar",
    "graph",
    "digraph",
    "wgraph",
    "wdigraph",
    "count_paths",
    "max_clique",
    "bsearch",
    "merge_intervals",
    "subtract_intervals",
    "covered_len",
    "turn_left",
    "turn_right",
    "turn_back",
    "manhattan",
    "mod_pow",
    "mod_inv",
    "digits",
    "from_digits",
    "isqrt",
    "divmod",
    "clamp",
    "shoelace",
    "shoelace2",
    "fail",
    "windows",
    "chunks",
    "take",
    "drop",
    "enumerate",
    "rle",
    "count",
    "most_common",
    "least_common",
];

struct Infer<'a> {
    program: &'a Program,
    table: TypeTable,
    /// Результат предыдущего прохода: в первом проходе его нет.
    previous: Option<&'a Analysis>,
    errors: Vec<CompileError>,
    expr_types: HashMap<usize, Type>,
    vars: HashMap<(Scope, String), Type>,
    var_lines: HashMap<(Scope, String), u32>,
    functions: HashMap<(Scope, String), FnInfo>,
    fn_lines: HashMap<(Scope, String), u32>,
    /// Имена, которым функция присваивает: они локальны, даже если есть такая общая переменная.
    fn_locals: HashMap<Scope, HashSet<String>>,
    /// Параметры функций пользователя (для проверки затенения констант).
    fn_params: HashMap<Scope, HashSet<String>>,
    /// Константы, объявленные в секции `const`.
    pub(super) constants: BTreeSet<String>,
    /// Первое объявление каждой константы, включая повторные посещения при анализе циклов.
    const_declarations: HashMap<String, usize>,
    /// Идёт разбор тела секции `const`.
    pub(super) building_const: bool,
    unwrapped: Vec<usize>,
    common_reads: HashMap<Scope, BTreeSet<String>>,
    call_edges: HashSet<(Scope, Scope)>,
    common_calls: HashMap<usize, (u32, Scope, HashSet<String>)>,
    null_inner: HashMap<(Scope, String), Type>,
    names: HashMap<usize, String>,
    diverging_loops: HashSet<usize>,
    loop_vars: HashMap<usize, Vec<String>>,
    loop_elements: HashMap<usize, Type>,
    comp_clauses: HashMap<usize, Vec<(Vec<String>, Type)>>,
    cond_vars: HashMap<(usize, usize), Vec<String>>,
    cond_payloads: HashMap<(usize, usize), Type>,
    match_stmt_vars: HashMap<(usize, usize), HashMap<String, String>>,
    match_expr_vars: HashMap<(usize, usize), HashMap<String, String>>,
    parsed_templates: HashMap<usize, Vec<crate::template::TemplatePart>>,
    mutated: HashSet<(Scope, String)>,
    mutated_exprs: HashMap<usize, String>,
    mutated_where: HashMap<Scope, BTreeSet<String>>,
    lambda_roots: HashMap<Scope, Scope>,
    /// Счётчик затеняющих связываний.
    shadow_counter: usize,
    /// Использования типа элемента списка встроенной функцией: строка, тип элемента, имя функции.
    element_uses: Vec<(u32, Type, String)>,
    /// Первый проход: аргумент-имя связывается с параметром в конце прохода, когда его тип решён
    /// (и «может отсутствовать» снято: проверку уточнят следующие проходы).
    pending_args: Vec<(Type, Type, u32, Option<u32>)>,
    /// Переменные цикла `for`: тип переменной и тип элемента связываются в конце прохода,
    /// причём присваивание внутри тела (`x = f(x)`) делает необязательной переменную, а не элемент.
    loop_bindings: Vec<(Type, Type, u32)>,
    /// Состояния на входе в `break` для каждого вложенного цикла.
    break_states: Vec<Vec<FlowState>>,
    /// Состояния на входе в `continue` для каждого вложенного цикла.
    continue_states: Vec<Vec<FlowState>>,
    /// Захваченные «может отсутствовать» имена стрелочной функции — по номеру выражения.
    lambda_captures: HashMap<usize, BTreeSet<String>>,
    /// Стрелочные функции, присвоенные переменной: по области и имени.
    lambda_of_var: HashMap<(Scope, String), BTreeSet<usize>>,
    /// Сохранённые стрелочные функции (по номеру выражения): захватывают копии внешних переменных.
    stored_lambdas: std::collections::HashSet<usize>,
    /// Номера выражений-имён, где опциональное значение обрабатывается как `Option` (`!`, `??`, `match`).
    null_handled_uses: HashSet<usize>,
    /// Действующие затеняющие связывания: по области видимости и имени источника — стек внутренних имён.
    bindings: HashMap<(Scope, String), Vec<String>>,
    /// Область, в которой записана стрелочная функция: по её собственной области.
    lambda_parents: HashMap<Scope, Scope>,
    /// Места, где тип должен подходить на роль ключа словаря или элемента множества.
    key_sites: Vec<(u32, Type)>,
    /// Места, где значения типа сравниваются на равенство или порядок.
    pub(super) cmp_sites: Vec<(u32, Type)>,
    /// Элементы списков в вызовах `join`: при `strict = true` (`sep.join(xs)`) допустимы только `Str` и `Char`,
    /// при `strict = false` (`xs.join([sep])`) допустимы любые отображаемые типы (кроме функций); пустой список по умолчанию `Str`.
    pub(super) join_sites: Vec<(u32, Type, bool)>,
    /// Функции, в которых есть `return` со значением: остальные возвращают «отсутствие значения».
    value_returns: HashSet<(Scope, String)>,
    /// Отложенные ограничения «тип использования равен типу без „может отсутствовать"».
    pending_strip: Vec<(Type, Type, u32)>,
    loop_depth: usize,
    /// Вложенность блоков: функция определяется только при вложенности 0.
    block_depth: usize,
    /// База для детерминированных синтетических `Expr::id` (выше всех исходных узлов AST).
    synth_base: usize,
    /// Уже выведенные типы левых операндов `Pipe`, чтобы избежать повторного обхода при понижении.
    pre_inferred: HashMap<usize, Type>,
    /// Пониженные выражения конвейеров и UFCS-коллбэков.
    pub(super) lowered: HashMap<usize, Expr>,
    /// Номера лямбд с автораспаковкой кортежа в одноаргументном слоте.
    pub(super) tuple_lambdas: HashSet<usize>,
    /// Переменные, которым хотя бы раз присваивался чистый целый литерал (`Flex::IntLit`).
    int_lit_vars: HashSet<(Scope, String)>,
    /// Использование переменных в `/` или `%` без явного дробного операнда (для предупреждения Б7).
    pub(super) div_var_uses: Vec<DivVarUse>,
    pub(super) do_local_names: HashMap<usize, Vec<String>>,
    pub(super) lambda_params: HashMap<Scope, HashSet<String>>,
    pub(super) mutated_lambda_params: HashSet<(Scope, String)>,
}

pub(super) struct DivVarUse {
    key: (Scope, String),
    shown: String,
    op: BinOp,
    line: u32,
    col: Option<u32>,
}

fn is_pure_int_lit(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Int(_)),
        _ => false,
    }
}

fn is_explicit_float_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Float(_) => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Float(_)),
        ExprKind::Call { func, .. } => {
            matches!(&func.kind, ExprKind::Name(n) if n == "float")
        }
        _ => false,
    }
}

/// Переменная, упомянутая в сообщении о типах.
struct Variable {
    name: String,
    /// Строка, где переменная получила тип.
    defined: u32,
    ty: String,
    /// Параметр функции пользователя или стрелочной функции: имя владельца.
    parameter: Option<String>,
}

/// Условие всегда истинно: `while true:` или `while 1:` — выход только по `break`.
pub(crate) fn always_true(cond: &Cond) -> bool {
    match cond {
        Cond::Expr(expr) => match &expr.kind {
            ExprKind::Bool(true) => true,
            ExprKind::Int(n) => *n != 0,
            _ => false,
        },
        Cond::Let { .. } => false,
    }
}

/// Имя переменной для сообщений: без суффикса затеняющего связывания.
fn shown_name(internal: &str) -> &str {
    internal.split('#').next().unwrap_or(internal)
}

/// Внутреннее имя в Rust: затенённое `x#3` становится `scoped_3_x`.
pub fn rust_ident(internal: &str) -> String {
    match internal.split_once('#') {
        Some((base, number)) => format!("scoped_{number}_{base}"),
        None => format!("v_{internal}"),
    }
}

/// Область стрелочной функции: имя начинается с «λ», такое имя пользователь дать не может.
pub fn is_lambda(scope: &Scope) -> bool {
    matches!(scope, Scope::Fn { name, .. } if name.starts_with('λ'))
}

fn section_name(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::Const => "const",
        SectionKind::Common => "common",
        SectionKind::Part1 => "part1",
        SectionKind::Part2 => "part2",
    }
}

fn check_sections(program: &Program) -> Result<(), String> {
    let mut seen = HashSet::new();
    for section in &program.sections {
        if !seen.insert(section.kind) {
            return Err(format!("секция {} повторяется", section_name(section.kind)));
        }
    }
    let has_const = program.section(SectionKind::Const).is_some();
    let const_first = program.sections.first().map(|s| s.kind) == Some(SectionKind::Const);
    if has_const && !const_first {
        return Err("секция const должна стоять первой".to_string());
    }
    if let Some(common_pos) = program
        .sections
        .iter()
        .position(|s| s.kind == SectionKind::Common)
    {
        let expected = usize::from(has_const);
        if common_pos != expected {
            return Err(if has_const {
                "секция common должна стоять сразу после const".to_string()
            } else {
                "секция common должна стоять первой".to_string()
            });
        }
    }
    if program.section(SectionKind::Part1).is_none()
        && program.section(SectionKind::Part2).is_none()
    {
        return Err("нужна хотя бы одна секция part1 или part2".to_string());
    }
    Ok(())
}

/// Имена, которым присваивается внутри тела: для функции это её локальные переменные.
pub(crate) fn assigned_names(stmts: &[Stmt]) -> HashSet<String> {
    fn pattern_names(pattern: &Pattern, out: &mut HashSet<String>) {
        match pattern {
            Pattern::Wild => {}
            Pattern::Name(n) => {
                out.insert(n.clone());
            }
            Pattern::Tuple { parts, .. } => parts.iter().for_each(|p| pattern_names(p, out)),
        }
    }
    fn match_pat_names(pat: &MatchPat, out: &mut HashSet<String>) {
        match pat {
            MatchPat::Name(n) => {
                out.insert(n.clone());
            }
            MatchPat::Tuple(ps) | MatchPat::Or(ps) => {
                ps.iter().for_each(|p| match_pat_names(p, out))
            }
            MatchPat::List { prefix, rest } => {
                prefix.iter().for_each(|p| match_pat_names(p, out));
                if let Some(r) = rest {
                    match_pat_names(r, out);
                }
            }
            MatchPat::Parse { inner, .. } => {
                if let Some(p) = inner {
                    match_pat_names(p, out);
                }
            }
            MatchPat::Wild
            | MatchPat::Int(_)
            | MatchPat::Float(_)
            | MatchPat::Bool(_)
            | MatchPat::Str(_)
            | MatchPat::Null
            | MatchPat::Range { .. } => {}
        }
    }
    fn target_names(expr: &Expr, out: &mut HashSet<String>) {
        match &expr.kind {
            ExprKind::Name(n) if n != "_" => {
                out.insert(n.clone());
            }
            ExprKind::Tuple(parts) => parts.iter().for_each(|p| target_names(p, out)),
            _ => {}
        }
    }
    fn walk(stmts: &[Stmt], out: &mut HashSet<String>) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, .. } => {
                    targets.iter().for_each(|t| target_names(t, out))
                }
                StmtKind::AugAssign { target, .. } => target_names(target, out),
                StmtKind::For { pattern, body, .. } => {
                    let mut bound = HashSet::new();
                    pattern_names(pattern, &mut bound);
                    let mut assigned = HashSet::new();
                    walk(body, &mut assigned);
                    out.extend(assigned.difference(&bound).cloned());
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        match cond {
                            Cond::Expr(_) => walk(body, out),
                            Cond::Let { pattern, .. } => {
                                let mut bound = HashSet::new();
                                pattern_names(pattern, &mut bound);
                                let mut assigned = HashSet::new();
                                walk(body, &mut assigned);
                                out.extend(assigned.difference(&bound).cloned());
                            }
                        }
                    }
                    otherwise.iter().for_each(|body| walk(body, out));
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        let mut pat_bound = HashSet::new();
                        match_pat_names(&arm.pat, &mut pat_bound);
                        let mut arm_assigned = HashSet::new();
                        walk(&arm.body, &mut arm_assigned);
                        for name in arm_assigned {
                            if !pat_bound.contains(&name) {
                                out.insert(name);
                            }
                        }
                    }
                }
                StmtKind::While { cond, body } => match cond {
                    Cond::Expr(_) => walk(body, out),
                    Cond::Let { pattern, .. } => {
                        let mut bound = HashSet::new();
                        pattern_names(pattern, &mut bound);
                        let mut assigned = HashSet::new();
                        walk(body, &mut assigned);
                        out.extend(assigned.difference(&bound).cloned());
                    }
                },
                StmtKind::FnDef { body, .. } => walk(body, out),
                _ => {}
            }
        }
    }
    let mut names = HashSet::new();
    walk(stmts, &mut names);
    names
}

/// Присваивания вида `x = y` (одно имя другому): область видимости, куда и откуда.
fn alias_assignments(program: &Program) -> Vec<(Scope, String, String)> {
    fn walk(scope: &Scope, stmts: &[Stmt], out: &mut Vec<(Scope, String, String)>) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, value } => {
                    if let [target] = targets.as_slice()
                        && let (ExprKind::Name(to), ExprKind::Name(from)) =
                            (&target.kind, &value.kind)
                        && to != "_"
                    {
                        out.push((scope.clone(), to.clone(), from.clone()));
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (_, body) in arms {
                        walk(scope, body, out);
                    }
                    otherwise.iter().for_each(|body| walk(scope, body, out));
                }
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        walk(scope, &arm.body, out);
                    }
                }
                StmtKind::While { body, .. } | StmtKind::For { body, .. } => walk(scope, body, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for section in &program.sections {
        let scope = Scope::from_section(section.kind);
        walk(&scope, &section.body, &mut out);
        for stmt in &section.body {
            if let StmtKind::FnDef { name, body, .. } = &stmt.kind {
                walk(
                    &Scope::Fn {
                        section: section.kind,
                        name: name.clone(),
                    },
                    body,
                    &mut out,
                );
            }
        }
    }
    out
}

/// Расстояние между словами — для подсказки «может, …?».
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let replace = previous[j] + usize::from(ca != *cb);
            current.push(replace.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}

/// Переводит внутреннее сообщение унификации в подсказку для решающего.
/// Встречается ли функция-значение внутри типа.
pub(super) fn contains_func(ty: &Type) -> bool {
    match ty {
        Type::Func(..) => true,
        Type::List(item) | Type::Set(item) | Type::Opt(item) => contains_func(item),
        Type::Dict(key, value) => contains_func(key) || contains_func(value),
        Type::Tuple(items) => items.iter().any(contains_func),
        _ => false,
    }
}

fn collect_free_tvars(ty: &Type, out: &mut HashSet<crate::types::TVar>) {
    match ty {
        Type::Var(v) => {
            out.insert(*v);
        }
        Type::List(item) | Type::Set(item) | Type::Opt(item) => {
            collect_free_tvars(item, out);
        }
        Type::Dict(k, v) => {
            collect_free_tvars(k, out);
            collect_free_tvars(v, out);
        }
        Type::Tuple(items) => {
            for item in items {
                collect_free_tvars(item, out);
            }
        }
        Type::Func(ps, r) => {
            for p in ps {
                collect_free_tvars(p, out);
            }
            collect_free_tvars(r, out);
        }
        _ => {}
    }
}

fn unresolved_func_sig(ty: &Type) -> bool {
    let mut vars = HashSet::new();
    collect_free_tvars(ty, &mut vars);
    !vars.is_empty()
}

fn friendly(message: &str) -> String {
    if message.contains(" или null") {
        "значение может оказаться null: проверьте его на null до использования".to_string()
    } else {
        message.to_string()
    }
}

impl<'a> Infer<'a> {
    // ---------------------------------------------------------------- программа

    fn whole_program(mut self) -> (Analysis, Vec<CompileError>) {
        if let Err(message) = check_sections(self.program) {
            self.errors.push(CompileError::new(1, message));
            return self.finish();
        }
        for section in &self.program.sections {
            for stmt in &section.body {
                if let StmtKind::FnDef { name, params, .. } = &stmt.kind {
                    if section.kind == SectionKind::Const {
                        self.errors.push(CompileError::new(
                            stmt.line,
                            "функции нельзя объявлять в секции const: перенесите в common, part1 или part2",
                        ));
                        continue;
                    }
                    let key = (Scope::from_section(section.kind), name.clone());
                    let types = (0..params.len()).map(|_| self.table.fresh()).collect();
                    let ret = self.table.fresh();
                    let info = FnInfo {
                        params: types,
                        ret,
                        may_return_null: false,
                    };
                    if self.functions.insert(key.clone(), info).is_some() {
                        let where_ = section_name(section.kind);
                        self.errors.push(CompileError::new(
                            stmt.line,
                            format!("функция «{name}» уже определена в секции {where_}"),
                        ));
                    }
                    self.fn_lines.insert(key, stmt.line);
                }
            }
        }
        let mut common_state = FlowState::default();
        if let Some(consts) = self.program.section(SectionKind::Const) {
            self.building_const = true;
            self.block_inner(&Scope::Common, &consts.body, &mut common_state);
            self.building_const = false;
        }
        if let Some(common) = self.program.section(SectionKind::Common) {
            self.block_inner(&Scope::Common, &common.body, &mut common_state);
        }
        for (owner, index) in self.function_defs() {
            self.function_body(&owner, index, &common_state);
        }
        for kind in [SectionKind::Part1, SectionKind::Part2] {
            if let Some(part) = self.program.section(kind) {
                let scope = Scope::Part(kind);
                let mut state = FlowState::default();
                for common in self.common_names() {
                    if !common_state.defined.contains(&common) {
                        continue;
                    }
                    if !self.common_is_optional(&common) || common_state.nonnull.contains(&common) {
                        state.nonnull.insert(common.clone());
                    }
                    state.defined.insert(common);
                }
                self.block_inner(&scope, &part.body, &mut state);
            }
        }
        self.finish()
    }

    /// Определения функций в порядке следования: в какой секции и с каким номером оператора.
    fn function_defs(&self) -> Vec<(Scope, usize)> {
        let mut defs = Vec::new();
        for section in &self.program.sections {
            if section.kind == SectionKind::Const {
                continue;
            }
            for (index, stmt) in section.body.iter().enumerate() {
                if matches!(stmt.kind, StmtKind::FnDef { .. }) {
                    defs.push((Scope::from_section(section.kind), index));
                }
            }
        }
        defs
    }

    fn function_body(&mut self, owner: &Scope, index: usize, common_state: &FlowState) {
        let section = self
            .program
            .sections
            .iter()
            .find(|s| s.kind != SectionKind::Const && Scope::from_section(s.kind) == *owner)
            .expect("секция функции существует");
        let StmtKind::FnDef {
            name, params, body, ..
        } = &section.body[index].kind
        else {
            unreachable!("индекс указывает на определение функции");
        };
        let scope = Scope::Fn {
            section: section.kind,
            name: name.clone(),
        };
        let fn_line = section.body[index].line;
        let key = (owner.clone(), name.clone());
        let mut state = FlowState::default();
        // типы параметров известны только из предыдущего прохода: параметр «может отсутствовать»
        // не считается проверенным
        let known = self.previous.and_then(|p| p.functions.get(&key).cloned());
        let params_with_types = params
            .iter()
            .cloned()
            .zip(self.functions[&key].params.clone());
        for (position, (param, ty)) in params_with_types.enumerate() {
            self.var_lines
                .insert((scope.clone(), param.clone()), fn_line);
            self.vars.insert((scope.clone(), param.clone()), ty);
            state.defined.insert(param.clone());
            let nonnull = known.as_ref().is_none_or(|info| {
                !matches!(info.params.get(position), Some(Type::Opt(_) | Type::Null))
            });
            if nonnull {
                state.nonnull.insert(param.clone());
            }
        }
        for common in self.common_names() {
            if params.contains(&common) || !common_state.defined.contains(&common) {
                continue;
            }
            if !self.common_is_optional(&common) {
                state.nonnull.insert(common.clone());
            }
            state.defined.insert(common);
        }
        let param_set: HashSet<String> = params.iter().cloned().collect();
        self.fn_params.insert(scope.clone(), param_set.clone());
        let mut locals = assigned_names(body);
        for c in &self.constants {
            if !param_set.contains(c) {
                locals.remove(c);
            }
        }
        self.fn_locals.insert(scope.clone(), locals);
        self.block_inner(&scope, body, &mut state);
    }

    /// Общие переменные в алфавитном порядке: результат не зависит от порядка хэш-таблицы.
    fn common_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .vars
            .keys()
            .filter(|(scope, _)| *scope == Scope::Common)
            .map(|(_, name)| name.clone())
            .collect();
        names.sort();
        names
    }

    /// Тип общей переменной «может отсутствовать»? Во время первого прохода неизвестно — считаем, что нет.
    fn common_is_optional(&self, name: &str) -> bool {
        self.previous.is_some_and(|p| {
            matches!(
                p.vars.get(&(Scope::Common, name.to_string())),
                Some(Type::Opt(_) | Type::Null)
            )
        })
    }

    fn finish(mut self) -> (Analysis, Vec<CompileError>) {
        let program = self.program;
        // тип проверенного значения может выясниться позже (например, best = i в конце тела цикла):
        // доводим отложенные ограничения до неподвижной точки, пока есть прогресс
        let mut pending = std::mem::take(&mut self.pending_strip);
        loop {
            let mut stuck = Vec::new();
            let mut progress = false;
            for (inner, source, line) in pending.drain(..) {
                match self.table.resolve(&source) {
                    // тип неизвестен или переменная бывает только null: внутреннему типу ничего
                    // не известно — он возьмёт тип из контекста, как пустой список
                    Type::Var(_) | Type::Null => stuck.push((inner, source, line)),
                    Type::Opt(x) => {
                        self.unify(line, &inner, &x);
                        progress = true;
                    }
                    other => {
                        self.unify(line, &inner, &other);
                        progress = true;
                    }
                }
            }
            if !progress {
                break;
            }
            pending = stuck;
        }
        // переменная цикла получает элементы последовательности: её тип совместим с типом элемента
        for (var, element, line) in std::mem::take(&mut self.loop_bindings) {
            match self.table.resolve(&var) {
                Type::Opt(inner) => self.unify(line, &inner, &element),
                Type::Null => {
                    // x = null внутри тела: элемент последовательности — всё равно числа
                    let index = self.table.fresh_index();
                    self.table.rebind_optional(&var, index);
                    let Type::Opt(inner) = self.table.resolve(&var) else {
                        unreachable!("только что сделали «может отсутствовать»")
                    };
                    self.unify(line, &inner, &element);
                }
                _ => self.unify(line, &var, &element),
            }
        }
        for (param, arg, line, col) in std::mem::take(&mut self.pending_args) {
            let arg_clean = match self.table.resolve(&arg) {
                Type::Opt(inner) => *inner,
                Type::Null | Type::Error => continue,
                other => other,
            };
            match self.table.resolve(&param) {
                Type::Opt(p_inner) => self.unify_at(line, col, &p_inner, &arg_clean),
                Type::Null => {
                    let idx = self.table.fresh_index();
                    self.table.rebind_optional(&param, idx);
                    self.unify_at(line, col, &Type::Var(idx), &arg_clean);
                }
                _ => self.unify_at(line, col, &param, &arg_clean),
            }
        }
        self.table.realize_defaults();
        let mut join_errors = Vec::new();
        for (line, item, strict) in std::mem::take(&mut self.join_sites) {
            if strict {
                match self.table.resolve(&item) {
                    Type::Var(_) => {
                        let _ = self.table.unify(&item, &Type::Str);
                    }
                    Type::Str | Type::Char | Type::Never | Type::Error => {}
                    other => {
                        join_errors.push(CompileError::new(
                            line,
                            format!(
                                "в join(…) ожидается список строк или символов, а здесь список {}",
                                name(&other)
                            ),
                        ));
                    }
                }
            } else {
                let resolved = self.table.resolve_default(&item);
                if matches!(resolved, Type::Var(_)) {
                    let _ = self.table.unify(&item, &Type::Str);
                } else if contains_func(&resolved) {
                    join_errors.push(CompileError::new(
                        line,
                        "функцию-значение нельзя преобразовать в строку в join",
                    ));
                }
            }
        }
        let mut null_inner = HashMap::new();
        for (key, inner) in &self.null_inner {
            null_inner.insert(key.clone(), self.table.resolve(inner));
        }
        // x = y переносит и «чего не оказалось»: тип значения y подходит и для x
        let aliases = alias_assignments(self.program);
        loop {
            let mut progress = false;
            for (scope, target, source) in &aliases {
                let from = (scope.clone(), source.clone());
                if let Some(inner) = null_inner.get(&from).cloned() {
                    let to = (scope.clone(), target.clone());
                    if let Entry::Vacant(slot) = null_inner.entry(to) {
                        slot.insert(inner);
                        progress = true;
                    }
                }
            }
            if !progress {
                break;
            }
        }
        // «не удалось вывести тип» почти всегда следствие другой ошибки: такие сообщения
        // показываются, только когда больше ничего не найдено
        let mut unresolved = Vec::new();
        let mut vars = HashMap::new();
        let mut reported_lambda_tvars = HashSet::new();
        for (key, ty) in &self.vars {
            let resolved = self.table.resolve(ty);
            let line = *self.var_lines.get(key).unwrap_or(&1);
            if let Scope::Fn { name: owner, .. } = &key.0
                && owner.starts_with('λ')
                && !key.1.contains('#')
                && unresolved_func_sig(&resolved)
            {
                collect_free_tvars(&resolved, &mut reported_lambda_tvars);
                let message = if key.1 == crate::parser::IMPLICIT_MATCH_ARG {
                    "не удалось вывести тип аргумента выражения match".to_string()
                } else if key.1.starts_with("__pipe_el_λ") || key.1.starts_with("__ufcs_λ") {
                    "не удалось вывести тип элемента".to_string()
                } else {
                    format!(
                        "не удалось вывести тип параметра «{}» стрелочной функции",
                        shown_name(&key.1)
                    )
                };
                unresolved.push(CompileError::new(line, message));
            }
            vars.insert(key.clone(), resolved);
        }
        for (key, resolved) in &vars {
            let line = *self.var_lines.get(key).unwrap_or(&1);
            if let Scope::Fn { name: owner, .. } = &key.0 {
                if owner.starts_with('λ')
                    && key.1.contains('#')
                    && let Type::Var(v) = resolved
                    && !reported_lambda_tvars.contains(v)
                {
                    let message = if key.1.starts_with(pipe::PIPE_VAR_SOURCE) {
                        "не удалось вывести тип значения в конвейере".to_string()
                    } else {
                        format!("не удалось вывести тип переменной «{}»", shown_name(&key.1))
                    };
                    unresolved.push(CompileError::new(line, message));
                }
            } else if matches!(resolved, Type::Var(_)) {
                let message = if key.1.starts_with(pipe::PIPE_VAR_SOURCE) {
                    "не удалось вывести тип значения в конвейере".to_string()
                } else {
                    format!("не удалось вывести тип переменной «{}»", shown_name(&key.1))
                };
                unresolved.push(CompileError::new(line, message));
            }
        }
        let mut expr_types = HashMap::new();
        for (id, ty) in &self.expr_types {
            expr_types.insert(*id, self.table.resolve(ty));
        }
        // элемент списка понадобился встроенной функции, а тип его так и не выяснился (список пуст)
        let mut element_errors = Vec::new();
        for (line, item, function) in std::mem::take(&mut self.element_uses) {
            if matches!(self.table.resolve(&item), Type::Var(_)) {
                element_errors.push(CompileError::new(
                    line,
                    format!("не удалось вывести тип элемента списка в {function}: список пуст или элементы не заданы"),
                ));
            }
        }
        let mut key_errors = Vec::new();
        for (line, key) in &self.key_sites {
            let resolved = self.table.resolve(key);
            if !matches!(resolved, Type::Var(_) | Type::Error)
                && !crate::infer::collections::is_key_type(&resolved)
            {
                key_errors.push(CompileError::new(*line, format!("ключом словаря и элементом множества может быть число, строка, символ, логическое значение или кортеж из них, а здесь {resolved}", resolved = name(&resolved))));
            }
        }
        let mut cmp_errors = Vec::new();
        for (line, item) in &self.cmp_sites {
            let resolved = self.table.resolve(item);
            if contains_func(&resolved) {
                cmp_errors.push(CompileError::new(
                    *line,
                    "функцию-значение нельзя сравнивать",
                ));
            }
        }
        let mut functions = HashMap::new();
        for (key, info) in &self.functions {
            let name = &key.1;
            let params: Vec<Type> = info.params.iter().map(|p| self.table.resolve(p)).collect();
            let mut ret = self.table.resolve(&info.ret);
            let line = *self.fn_lines.get(key).unwrap_or(&1);
            let has_unreported = params.iter().any(|p| {
                let mut p_vars = HashSet::new();
                collect_free_tvars(p, &mut p_vars);
                matches!(p, Type::Var(_))
                    || p_vars.iter().any(|v| !reported_lambda_tvars.contains(v))
            });
            if has_unreported {
                let message = format!(
                    "не удалось вывести типы аргументов функции «{name}»: она ни разу не вызвана"
                );
                unresolved.push(CompileError::new(line, message));
            } else if matches!(ret, Type::Var(_)) {
                if self.value_returns.contains(key) {
                    // что именно не удалось вывести — аргументы или результат — решающий должен понять из текста
                    let message = if info.may_return_null {
                        format!(
                            "не удалось вывести тип результата функции «{name}»: она возвращает только null"
                        )
                    } else {
                        format!("не удалось вывести тип результата функции «{name}»")
                    };
                    unresolved.push(CompileError::new(line, message));
                } else {
                    // процедура: без return со значением возвращается отсутствие значения
                    ret = Type::Unit;
                }
            }
            let may_return_null = info.may_return_null;
            functions.insert(
                key.clone(),
                FnInfo {
                    params,
                    ret,
                    may_return_null,
                },
            );
        }
        crate::params::propagate_access(&mut self.common_reads, &self.call_edges);
        for (line, callee, initialized) in self.common_calls.values() {
            if let Scope::Fn { name, .. } = callee
                && let Some(reads) = self.common_reads.get(callee)
            {
                for field in reads.iter().filter(|n| !initialized.contains(*n)) {
                    self.errors.push(CompileError::new(*line, format!(
                        "функция «{name}» использует общую переменную «{field}» до её присваивания"
                    )));
                }
            }
        }
        let mut errors = std::mem::take(&mut self.errors);
        errors.append(&mut key_errors);
        errors.append(&mut element_errors);
        errors.append(&mut cmp_errors);
        errors.append(&mut join_errors);
        // одно нарушение типа может проявиться в нескольких ограничениях: оставляем одно сообщение
        // (при совпадении строки и текста предпочитаем запись с точной колонкой)
        errors.sort_by_key(|e| (e.line, e.message.clone(), e.col.is_none()));
        errors.dedup_by(|a, b| a.line == b.line && a.message == b.message);
        if errors.is_empty() {
            unresolved.sort_by_key(|e| (e.line, e.message.clone(), e.col.is_none()));
            unresolved.dedup_by(|a, b| a.line == b.line && a.message == b.message);
            errors = unresolved;
        }
        // способ передачи параметров зависит от всех функций сразу — считается отдельно
        let param_modes = if errors.is_empty() {
            crate::params::analyze(
                program,
                &functions,
                &self.mutated,
                &self.names,
                &self.lowered,
            )
        } else {
            HashMap::new()
        };
        // косвенные изменения общих переменных (через передачу в изменяющий параметр)
        if errors.is_empty() {
            crate::params::record_indirect_common_mutations(
                program,
                &functions,
                &param_modes,
                &vars,
                &self.names,
                &self.lowered,
                &mut self.mutated_where,
            );
            // одному контейнеру нельзя занимать два аргумента вызова по ссылке
            // либо передаваться параметром функции, которая сама обращается к той же общей переменной
            errors = crate::params::aliasing_errors(
                program,
                &functions,
                &param_modes,
                &vars,
                &expr_types,
                &self.names,
                &self.lowered,
                &self.common_reads,
                &self.mutated_where,
                &self.lambda_roots,
                &self.constants,
                &self.stored_lambdas,
            );
        }
        let loop_elements = self
            .loop_elements
            .into_iter()
            .map(|(id, ty)| (id, self.table.resolve(&ty)))
            .collect();
        let comp_clauses = self
            .comp_clauses
            .into_iter()
            .map(|(id, clauses)| {
                let resolved = clauses
                    .into_iter()
                    .map(|(vars, ty)| (vars, self.table.resolve(&ty)))
                    .collect();
                (id, resolved)
            })
            .collect();
        let cond_payloads = self
            .cond_payloads
            .into_iter()
            .map(|(k, ty)| (k, self.table.resolve(&ty)))
            .collect();
        let common_modified_by_fns: HashSet<String> = self
            .mutated_where
            .iter()
            .filter(|(scope, _)| matches!(scope, Scope::Fn { .. }))
            .flat_map(|(_, names)| names.iter().cloned())
            .collect();
        let mut warnings = Vec::new();
        if errors.is_empty() {
            for DivVarUse {
                key,
                shown,
                op,
                line,
                col,
            } in std::mem::take(&mut self.div_var_uses)
            {
                if self.int_lit_vars.contains(&key) && vars.get(&key) == Some(&Type::Float) {
                    let op_str = if op == BinOp::Div { "/" } else { "%" };
                    let message = format!(
                        "переменная «{shown}» выведена как Float во всей секции, поэтому «{op_str}» здесь выполняет дробное деление; чтобы сохранить целое «{shown}», используйте float({shown}) в дробном выражении"
                    );
                    let warn = match col.filter(|&c| c > 0) {
                        Some(c) => CompileError::with_col(line, c, message),
                        None => CompileError::new(line, message),
                    };
                    warnings.push(warn);
                }
            }
            warnings.sort_by_key(|w| (w.line, w.message.clone(), w.col.is_none()));
            warnings.dedup_by(|a, b| a.line == b.line && a.message == b.message);
        }
        let analysis = Analysis {
            table: self.table,
            expr_types,
            vars,
            functions,
            unwrapped: self.unwrapped.iter().copied().collect(),
            common_reads: self.common_reads,
            null_inner,
            names: self.names,
            diverging_loops: self.diverging_loops,
            loop_vars: self.loop_vars,
            loop_elements,
            comp_clauses,
            cond_vars: self.cond_vars,
            cond_payloads,
            match_stmt_vars: self.match_stmt_vars,
            match_expr_vars: self.match_expr_vars,
            parsed_templates: self.parsed_templates,
            mutated: self.mutated,
            mutated_exprs: self.mutated_exprs,
            mutated_where: self.mutated_where,
            common_modified_by_fns,
            lambda_roots: self.lambda_roots,
            stored_lambdas: self.stored_lambdas,
            param_modes,
            constants: self.constants,
            lowered: self.lowered,
            tuple_lambdas: self.tuple_lambdas,
            do_local_names: self.do_local_names,
            mutated_lambda_params: self.mutated_lambda_params,
            warnings,
        };
        (analysis, errors)
    }

    // ---------------------------------------------------------------- служебное

    /// Сообщает об ошибке и возвращает тип-заглушку, который сочетается с чем угодно.
    fn error(&mut self, line: u32, message: impl Into<String>) -> Type {
        self.error_at(line, None, message)
    }

    pub(super) fn error_at(
        &mut self,
        line: u32,
        col: Option<u32>,
        message: impl Into<String>,
    ) -> Type {
        let err = match col.filter(|&c| c > 0) {
            Some(c) => CompileError::with_col(line, c, message.into()),
            None => CompileError::new(line, message.into()),
        };
        self.errors.push(err);
        Type::Error
    }

    pub(super) fn error_expr(&mut self, expr: &Expr, message: impl Into<String>) -> Type {
        self.error_at(expr.line, (expr.col > 0).then_some(expr.col), message)
    }

    /// Аргумент `print` или `str`: у функции-значения нет текста.
    fn text_argument(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        let ty = self.expr(scope, expr, state);
        if contains_func(&self.resolved(&ty, Some(expr))) {
            self.error_expr(expr, "функцию-значение нельзя напечатать");
        }
        ty
    }

    fn unify(&mut self, line: u32, a: &Type, b: &Type) {
        self.unify_at(line, None, a, b);
    }

    pub(super) fn unify_at(&mut self, line: u32, col: Option<u32>, a: &Type, b: &Type) {
        if let Err(e) = self.table.unify(a, b) {
            let message = self.mismatch_message(line, a, b, e.0);
            self.error_at(line, col, friendly(&message));
        }
    }

    pub(super) fn unify_expr(&mut self, expr: &Expr, a: &Type, b: &Type) {
        self.unify_at(expr.line, (expr.col > 0).then_some(expr.col), a, b);
    }

    pub(super) fn unify_at_expr(&mut self, line: u32, expr: &Expr, a: &Type, b: &Type) {
        let col = (line == expr.line && expr.col > 0).then_some(expr.col);
        self.unify_at(line, col, a, b);
    }

    /// Первый проход: операнд — ещё неизвестный параметр функции, а второй — подвижный литерал.
    /// Такое ограничение откладывается: пусть тип параметра определит вызов (`xs * 2` может быть
    /// и числом, и списком), иначе параметр связывался бы с числом навсегда.
    fn defer_unknown(&self, left: &Type, right: &Type) -> bool {
        if self.previous.is_some() {
            return false;
        }
        let unknown = |t: &Type| self.table.is_free(t) && !self.table.is_flex_literal(t);
        (unknown(left) && self.table.is_flex_literal(right))
            || (unknown(right) && self.table.is_flex_literal(left))
    }

    /// Сообщение о несовпадении типов называет переменную и место, где она получила тип:
    /// `«xs» здесь используется как строка, но в строке 5 это список чисел`.
    fn mismatch_message(&self, line: u32, a: &Type, b: &Type, fallback: String) -> String {
        // переменная с именем, чей тип участвует в несовпадении
        let variable = |t: &Type| -> Option<Variable> {
            let Type::Var(index) = t else {
                return None;
            };
            let mut found: Vec<_> = self
                .vars
                .iter()
                .filter(|((_, _), ty)| matches!(ty, Type::Var(other) if self.table.same_variable(*other, *index)))
                .collect();
            // место, где переменная получила тип: не строка самой ошибки, сначала — общая секция
            let line_of = |entry: &(&(Scope, String), &Type)| {
                *self
                    .var_lines
                    .get(&((entry.0).0.clone(), (entry.0).1.clone()))
                    .unwrap_or(&line)
            };
            found.sort_by_key(|entry| {
                let defined = line_of(entry);
                (
                    defined == line,
                    !matches!((entry.0).0, Scope::Common),
                    defined,
                    (entry.0).1.clone(),
                )
            });
            let ((scope, name), _) = found.first()?;
            let defined = line_of(&found[0]);
            let shown = shown_name(name).to_string();
            let ty = self.type_name(t);
            // параметр функции пользователя или стрелочной функции
            let parameter = match scope {
                Scope::Fn { name: owner, .. } if owner.starts_with('λ') => Some(owner.clone()),
                Scope::Fn {
                    section,
                    name: owner,
                } => {
                    let key = (Scope::from_section(*section), owner.clone());
                    (self.fn_lines.get(&key) == Some(&defined)).then(|| owner.clone())
                }
                _ => None,
            };
            Some(Variable {
                name: shown,
                defined,
                ty,
                parameter,
            })
        };
        let left = variable(a);
        let right = variable(b);
        let kind = |t: &Type| self.type_name(t);
        let known = |text: &String| !text.contains("не удалось");
        match (&left, &right) {
            // параметр нужен с разными типами: функции пользователя имеют один набор типов
            (Some(var), None) | (None, Some(var)) if var.parameter.is_some() => {
                let (var_ty, other_ty) = if left.is_some() { (a, b) } else { (b, a) };
                let other = kind(other_ty);
                let owner = var.parameter.clone().expect("проверено");
                if matches!(self.table.resolve_default(var_ty), Type::Func(..))
                    && !matches!(self.table.resolve_default(other_ty), Type::Func(..))
                    && known(&other)
                {
                    return if owner.starts_with('λ') {
                        format!(
                            "параметр «{}» стрелочной функции ожидает функцию, а передано {other}",
                            var.name
                        )
                    } else {
                        format!(
                            "параметр «{}» функции «{owner}» ожидает функцию, а передано {other}",
                            var.name
                        )
                    };
                }
                if !known(&other) || !known(&var.ty) {
                    return fallback;
                }
                if owner.starts_with('λ') {
                    let is_stored = owner
                        .strip_prefix('λ')
                        .and_then(|s| s.parse::<usize>().ok())
                        .is_some_and(|id| self.stored_lambdas.contains(&id));
                    if !is_stored {
                        return fallback;
                    }
                    format!(
                        "параметр «{}» стрелочной функции нужен с разными типами: {} и {other}: \
                         стрелочные функции имеют один набор типов, сохраните её под другим именем",
                        var.name, var.ty
                    )
                } else {
                    format!(
                        "параметр «{}» функции «{owner}» нужен с разными типами: {} и {other}: \
                         функция имеет один набор типов, дайте функции с другими типами второе имя",
                        var.name, var.ty
                    )
                }
            }
            (Some(var), None) | (None, Some(var))
                if matches!(
                    (self.table.resolve_default(a), self.table.resolve_default(b)),
                    (Type::Func(p1, _), Type::Func(p2, _)) if p1.len() != p2.len()
                ) =>
            {
                let (var_ty, other_ty) = if left.is_some() { (a, b) } else { (b, a) };
                if let (Type::Func(p1, _), Type::Func(p2, _)) = (
                    self.table.resolve_default(var_ty),
                    self.table.resolve_default(other_ty),
                ) {
                    format!(
                        "«{}» в строке {} принимает {}, а здесь — {}",
                        var.name,
                        var.defined,
                        crate::infer::collections::plural(
                            p1.len(),
                            "аргумент",
                            "аргумента",
                            "аргументов"
                        ),
                        crate::infer::collections::plural(
                            p2.len(),
                            "аргумент",
                            "аргумента",
                            "аргументов"
                        ),
                    )
                } else {
                    fallback
                }
            }
            (Some(var), None) if known(&kind(b)) && known(&var.ty) => {
                let other = kind(b);
                format!(
                    "«{}» здесь используется как {other}, но в строке {} это {}",
                    var.name, var.defined, var.ty
                )
            }
            (None, Some(var)) if known(&kind(a)) && known(&var.ty) => {
                let other = kind(a);
                format!(
                    "«{}» здесь используется как {other}, но в строке {} это {}",
                    var.name, var.defined, var.ty
                )
            }
            // две переменные: сообщение не зависит от порядка операндов
            (Some(x), Some(y)) if known(&x.ty) && known(&y.ty) => {
                let (first, second) = if x.defined <= y.defined {
                    (x, y)
                } else {
                    (y, x)
                };
                format!(
                    "«{}» (строка {}) — {}, а «{}» (строка {}) — {}",
                    first.name, first.defined, first.ty, second.name, second.defined, second.ty
                )
            }
            _ => fallback,
        }
    }

    /// Решённый тип выражения: во втором проходе берётся из первого, где типы уже известны.
    fn resolved(&self, ty: &Type, expr: Option<&Expr>) -> Type {
        let current = self.table.resolve(ty);
        if !matches!(current, Type::Var(_)) {
            return current;
        }
        // имя после проверки на null обозначает само значение: его тип станет известен позже,
        // а в первом проходе эта проверка ещё не делалась
        if expr.is_some_and(|e| self.unwrapped.contains(&e.id)) {
            return current;
        }
        // тип-заглушка ошибки прошлого прохода ничего не говорит о типе: он не переносится
        // подвижный литерал, взявший в прошлом проходе тип по умолчанию, остаётся подвижным:
        // `"."` рядом с символом сетки должен стать символом, а не держаться за строку
        let literal = expr.is_some_and(|e| matches!(e.kind, ExprKind::Int(_) | ExprKind::Str(_)));
        if literal
            && let Some(flex) = self.table.flex_of(ty)
            && let Some(known) = self
                .previous
                .filter(|_| expr.is_some())
                .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
        {
            let default = match flex {
                Flex::IntLit => Type::Int,
                _ => Type::Str,
            };
            if *known == default {
                return current;
            }
        }
        // тип-заглушка ошибки прошлого прохода ничего не говорит о типе: он не переносится;
        // «может отсутствовать» для выражения, не являющегося именем, — следствие того, что в
        // прошлом проходе его операнд стал необязательным позже: здесь важен только тип значения
        if let Some(known) = self
            .previous
            .filter(|_| expr.is_some())
            .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
            && !matches!(known, Type::Error)
        {
            let is_name = expr.is_some_and(|e| matches!(e.kind, ExprKind::Name(_)));
            return match (&known, is_name) {
                (Type::Opt(inner), false) => (**inner).clone(),
                _ => known.clone(),
            };
        }
        current
    }

    /// Как `resolved`, но не снимает `Opt` у не-имён из предыдущего прохода — нужно для `!`, `??` и `match`.
    pub(super) fn resolved_preserving_opt(&self, ty: &Type, expr: Option<&Expr>) -> Type {
        let current = self.table.resolve(ty);
        if !matches!(current, Type::Var(_)) {
            return current;
        }
        if expr.is_some_and(|e| self.unwrapped.contains(&e.id)) {
            return current;
        }
        if let Some(known) = self
            .previous
            .filter(|_| expr.is_some())
            .and_then(|previous| previous.expr_types.get(&expr.expect("выражение есть").id))
            && !matches!(known, Type::Error)
        {
            return known.clone();
        }
        current
    }

    /// Является ли выражение вызовом встроенной функции `fail(...)` (всегда завершает выполнение).
    fn is_fail_call(&self, scope: &Scope, expr: &Expr) -> bool {
        matches!(
            &expr.kind,
            ExprKind::Call { func, .. }
                if matches!(&func.kind, ExprKind::Name(n) if n == "fail")
                    && self.function_key(scope, "fail").is_none()
                    && self.find_var(scope, "fail").is_none()
        )
    }

    fn is_optional(&self, ty: &Type, expr: Option<&Expr>) -> bool {
        // литерал не бывает null, даже если его переменная типа связана с необязательной переменной
        if expr.is_some_and(|e| {
            matches!(
                e.kind,
                ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
            )
        }) {
            return false;
        }
        matches!(self.resolved(ty, expr), Type::Opt(_) | Type::Null)
    }

    /// Проверяет, что операнд — проверенное число. `false` — ошибка уже записана.
    fn numeric(&mut self, expr: &Expr, ty: &Type) -> bool {
        if self.is_optional(ty, Some(expr)) {
            self.error_expr(expr, friendly(" или null"));
            return false;
        }
        match self.resolved(ty, Some(expr)) {
            Type::Int | Type::Float | Type::Var(_) | Type::Never | Type::Error => true,
            other => {
                let message = format!("ожидалось число, а получено {}", name(&other));
                self.error_expr(expr, message);
                false
            }
        }
    }

    /// Операнд `not`, `and`, `or`: логическое значение или то, что приводится к нему по истинности.
    fn require_bool(&mut self, expr: &Expr, ty: &Type) {
        match self.resolved(ty, Some(expr)) {
            Type::List(item) if matches!(*item, Type::Bool) => {
                self.error_expr(
                    expr,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Opt(inner) if matches!(&*inner, Type::List(item) if matches!(**item, Type::Bool)) =>
            {
                self.error_expr(
                    expr,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Bool
            | Type::Int
            | Type::Float
            | Type::Str
            | Type::List(_)
            | Type::Dict(..)
            | Type::Set(_)
            | Type::Grid
            | Type::RectIndex
            | Type::AABox(_)
            | Type::Opt(_)
            | Type::Null
            | Type::Never
            | Type::Var(_)
            | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                let message = format!("ожидалось логическое значение, а получено {what}");
                self.error_expr(expr, message);
            }
        }
    }

    fn unknown_name(&mut self, expr: &Expr, scope: &Scope, name: &str) -> Type {
        // встроенная функция без скобок: `print(bfs)` вместо `print(bfs(…))`
        if BUILTINS.contains(&name) {
            return self.error_expr(
                expr,
                format!("«{name}» — встроенная функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        let message = match self.closest_name(scope, name) {
            Some(candidate) => format!("неизвестное имя «{name}»; может, «{candidate}»?"),
            None => format!("неизвестное имя «{name}»"),
        };
        self.error_expr(expr, message)
    }

    /// Ближайшее по написанию имя среди встроенных функций, видимых функций пользователя
    /// и переменных области. На расстоянии 2 подсказываем только длинное имя с той же первой
    /// буквой: «cnt» — «count», но «best» — не «set» и не «bfs». Имя с той же первой буквой
    /// предпочитается более близкому с другой, а имя пользователя — встроенному:
    /// «cnt» — «count», а не «int» и не «crt».
    fn closest_name(&self, scope: &Scope, name: &str) -> Option<String> {
        let mut candidates: Vec<(String, bool)> =
            BUILTINS.iter().map(|s| (s.to_string(), true)).collect();
        let own = Self::section_scope(scope);
        candidates.extend(
            self.functions
                .keys()
                .filter(|(s, _)| *s == own || *s == Scope::Common)
                .map(|(_, n)| (n.clone(), false)),
        );
        candidates.extend(
            self.vars
                .iter()
                .filter(|((s, _), _)| s == scope)
                .map(|((_, n), _)| (n.clone(), false)),
        );
        candidates.extend(self.common_names().into_iter().map(|n| (n, false)));
        candidates.retain(|(c, _)| c != name);
        let first = name.chars().next();
        candidates
            .iter()
            .filter(|(c, _)| {
                let distance = edit_distance(c, name);
                distance <= 1
                    || (distance <= 2
                        && c.chars().next() == first
                        && first.is_some()
                        && c.chars().count() >= 4)
            })
            .min_by_key(|(c, builtin)| {
                (c.chars().next() != first, *builtin, edit_distance(c, name))
            })
            .map(|(c, _)| c.clone())
    }

    // ---------------------------------------------------------------- операторы

    /// Выводит типы в блоке; `true` — блок заканчивается выходом (`return`, `break`, `continue`).
    fn block(&mut self, scope: &Scope, stmts: &[Stmt], state: &mut FlowState) -> bool {
        self.block_depth += 1;
        let result = self.block_inner(scope, stmts, state);
        self.block_depth -= 1;
        result
    }

    fn block_inner(&mut self, scope: &Scope, stmts: &[Stmt], state: &mut FlowState) -> bool {
        let mut diverges = false;
        for stmt in stmts {
            if diverges {
                break; // после выхода код недостижим
            }
            diverges = self.stmt(scope, stmt, state);
        }
        diverges
    }

    fn stmt(&mut self, scope: &Scope, stmt: &Stmt, state: &mut FlowState) -> bool {
        match &stmt.kind {
            StmtKind::Pass => false,
            StmtKind::Expr(expr) => {
                let ty = self.expr(scope, expr, state);
                self.is_fail_call(scope, expr) || self.table.resolve(&ty) == Type::Never
            }
            StmtKind::Assert(expr) => {
                self.condition(scope, expr, state);
                false
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        stmt.line,
                        format!("«{word}» может стоять только внутри цикла"),
                    );
                } else {
                    match stmt.kind {
                        StmtKind::Break => {
                            if let Some(exits) = self.break_states.last_mut() {
                                // после цикла верно и то, что было верно на входе в break
                                exits.push(state.clone());
                            }
                        }
                        StmtKind::Continue => {
                            if let Some(continues) = self.continue_states.last_mut() {
                                // на следующей итерации верно только то, что верно и на входе в continue
                                continues.push(state.clone());
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                true
            }
            StmtKind::Return(value) => {
                if is_lambda(scope) {
                    self.error(
                        stmt.line,
                        "return недопустим внутри стрелочной функции: укажите результат последним выражением блока «do { ... }»",
                    );
                    return true;
                }
                if *scope == Scope::Common {
                    self.error(
                        stmt.line,
                        "return допустим только внутри функции или части задачи (part1, part2)",
                    );
                    return true;
                }
                match (value, scope) {
                    (None, _) => {}
                    (
                        Some(expr),
                        Scope::Fn {
                            section,
                            name: fname,
                        },
                    ) => {
                        let key = (Scope::from_section(*section), fname.clone());
                        let ty = self.expr(scope, expr, state);
                        if let ExprKind::Name(ret_name) = &expr.kind {
                            self.check_stored_lambda_use(stmt.line, scope, ret_name, state);
                        }
                        let resolved = self.resolved(&ty, Some(expr));
                        if resolved == Type::Never {
                            return true;
                        }
                        if resolved == Type::Unit {
                            self.error_expr(
                                expr,
                                "вызов не возвращает значения: используйте отдельный вызов и пустой return",
                            );
                            return true;
                        }
                        self.value_returns.insert(key.clone());
                        let may_return_null = if matches!(expr.kind, ExprKind::Null) {
                            // null не участвует в унификации, иначе необязательным стал бы тип параметра
                            true
                        } else if let Type::Opt(inner) = resolved {
                            // возвращается значение «может отсутствовать»: null-ность уходит во флаг,
                            // а тип результата связывается с самим значением — иначе рекурсивный вызов
                            // дал бы «результат или null» внутри типа результата
                            let ret = self.functions[&key].ret.clone();
                            self.unify(expr.line, &ret, &inner);
                            true
                        } else {
                            let ret = self.functions[&key].ret.clone();
                            self.unify(expr.line, &ret, &ty);
                            false
                        };
                        if may_return_null {
                            self.functions
                                .get_mut(&key)
                                .expect("функция зарегистрирована")
                                .may_return_null = true;
                        }
                    }
                    (Some(_), _) => {
                        self.error(
                            stmt.line,
                            "return со значением допустим только внутри функции",
                        );
                    }
                }
                true
            }
            StmtKind::Assign { targets, value } => {
                let ty = self.expr(scope, value, state);
                match targets.as_slice() {
                    [target] => self.bind_target(scope, target, &ty, value, state),
                    // несколько имён: распаковка `x, y = …`
                    parts => self.unpack(scope, stmt.line, parts, &ty, value, state),
                }
                false
            }
            StmtKind::AugAssign { target, op, value } => {
                let current = self.expr(scope, target, state);
                let rhs = self.expr(scope, value, state);
                self.record_div_var_use(scope, *op, target.line, target.col, target, value);
                let ty = self.binary_type(target.line, *op, &current, target, &rhs, value);
                if let ExprKind::IndexDefault { recv, .. } = &target.kind {
                    self.unify(target.line, &current, &ty);
                    self.mark_mutated(scope, recv);
                } else {
                    self.bind_target(scope, target, &ty, target, state);
                }
                false
            }
            StmtKind::Match { subject, arms } => self.match_stmt(scope, stmt, subject, arms, state),
            StmtKind::If { arms, otherwise } => {
                let entry = state.clone();
                let mut outcomes = Vec::new();
                let mut on_false = entry.clone(); // состояние при условии, что все прошлые условия ложны
                for (arm_idx, (cond, body)) in arms.iter().enumerate() {
                    match cond {
                        Cond::Expr(expr) => {
                            let (then_facts, else_facts) = self.condition(scope, expr, &on_false);
                            let mut then_state = on_false.clone();
                            for n in then_facts {
                                then_state.nonnull.insert(n);
                            }
                            if !self.block(scope, body, &mut then_state) {
                                outcomes.push(then_state);
                            }
                            for n in else_facts {
                                on_false.nonnull.insert(n);
                            }
                        }
                        Cond::Let { pattern, value } => {
                            let mut leaves = Vec::new();
                            self.alloc_cond_pattern_names(pattern, &mut leaves);
                            self.cond_vars.insert(
                                (stmt.id, arm_idx),
                                leaves
                                    .iter()
                                    .map(|(_, internal)| internal.clone())
                                    .collect(),
                            );
                            let payload_ty = self.unwrap_cond_let(scope, value, &on_false);
                            self.cond_payloads
                                .insert((stmt.id, arm_idx), payload_ty.clone());
                            let mut then_state = on_false.clone();
                            let diverged = self.run_cond_let_body(
                                scope,
                                pattern,
                                value,
                                &payload_ty,
                                &leaves,
                                body,
                                &mut then_state,
                            );
                            if !diverged {
                                outcomes.push(then_state);
                            }
                        }
                    }
                }
                let mut else_state = on_false;
                let else_closed = match otherwise {
                    Some(body) => self.block(scope, body, &mut else_state),
                    None => false,
                };
                if !else_closed {
                    outcomes.push(else_state);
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
            StmtKind::While { cond, body } => {
                let entry = state.clone();
                self.loop_depth += 1;
                self.break_states.push(Vec::new());
                let let_leaves = match cond {
                    Cond::Expr(_) => Vec::new(),
                    Cond::Let { pattern, .. } => {
                        let mut leaves = Vec::new();
                        self.alloc_cond_pattern_names(pattern, &mut leaves);
                        self.cond_vars.insert(
                            (stmt.id, 0),
                            leaves
                                .iter()
                                .map(|(_, internal)| internal.clone())
                                .collect(),
                        );
                        leaves
                    }
                };
                // условие и тело выполняются много раз: на входе в очередную итерацию верно только
                // то, что верно и до цикла, и в конце предыдущей итерации. Анализ идёт до
                // неподвижной точки, иначе `p = null` в конце тела не мешало бы использовать p
                // в условии и в начале следующей итерации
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
                    self.continue_states.push(Vec::new());
                    let diverged = match cond {
                        Cond::Expr(expr) => {
                            let (then, _) = self.condition(scope, expr, &current);
                            for n in then {
                                probe.nonnull.insert(n);
                            }
                            self.block(scope, body, &mut probe)
                        }
                        Cond::Let { pattern, value } => {
                            let payload_ty = self.unwrap_cond_let(scope, value, &current);
                            self.run_cond_let_body(
                                scope,
                                pattern,
                                value,
                                &payload_ty,
                                &let_leaves,
                                body,
                                &mut probe,
                            )
                        }
                    };
                    let continues = self.continue_states.pop().unwrap_or_default();
                    if let Some(exits) = self.break_states.last_mut() {
                        exits.clear();
                    }
                    // пробы не оставляют следов: пометки проверки и отложенные ограничения тоже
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
                let else_facts = match cond {
                    Cond::Expr(expr) => {
                        let (then_facts, else_facts) = self.condition(scope, expr, &current);
                        for n in &then_facts {
                            body_state.nonnull.insert(n.clone());
                        }
                        self.continue_states.push(Vec::new());
                        let _ = self.block(scope, body, &mut body_state);
                        let _ = self.continue_states.pop();
                        else_facts
                    }
                    Cond::Let { pattern, value } => {
                        let payload_ty = self.unwrap_cond_let(scope, value, &current);
                        self.cond_payloads.insert((stmt.id, 0), payload_ty.clone());
                        self.continue_states.push(Vec::new());
                        let _ = self.run_cond_let_body(
                            scope,
                            pattern,
                            value,
                            &payload_ty,
                            &let_leaves,
                            body,
                            &mut body_state,
                        );
                        let _ = self.continue_states.pop();
                        Vec::new()
                    }
                };
                self.loop_depth -= 1;
                let exits = self.break_states.pop().unwrap_or_default();
                let endless = always_true(cond);
                if endless && exits.is_empty() {
                    self.diverging_loops.insert(stmt.id);
                    return true;
                }
                self.diverging_loops.remove(&stmt.id);
                // `while true` выходит только по break; для обычного while факты ложности
                // условия верны только на нормальном выходе, но не на путях через break
                let mut after = if endless {
                    exits[0].clone()
                } else {
                    let mut normal = current.clone();
                    for n in &else_facts {
                        normal.nonnull.insert(n.clone());
                    }
                    normal
                };
                for exit in &exits[if endless { 1 } else { 0 }..] {
                    after = FlowState::merge(&after, exit);
                }
                *state = after;
                false
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                self.for_statement(scope, stmt, pattern, iter, body, state);
                false // имена цикла видны только внутри тела
            }
            StmtKind::FnDef { .. } => {
                // функции определяются только на верхнем уровне секции: не в функции и не в ветке
                if self.block_depth > 0 || matches!(scope, Scope::Fn { .. }) {
                    self.error(
                        stmt.line,
                        "функция определяется только на верхнем уровне секции",
                    );
                }
                false
            }
        }
    }

    fn bind_target(
        &mut self,
        scope: &Scope,
        target: &Expr,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        match &target.kind {
            ExprKind::Name(name) if name == "_" => {
                // пропуск значения: не создаём переменную «_» и не пишем её в FlowState
                let discard = self.table.fresh();
                self.unify(target.line, &discard, value);
            }
            ExprKind::Name(name) => {
                // генерации нужно внутреннее имя и для цели присваивания
                let internal = self.bind_key(scope, name);
                if self.building_const && *scope == Scope::Common && internal == *name {
                    let declaration = self
                        .const_declarations
                        .entry(name.clone())
                        .or_insert(target.id);
                    if *declaration != target.id {
                        self.error(target.line, format!("константа «{name}» уже определена"));
                    } else {
                        self.constants.insert(name.to_string());
                    }
                } else if internal == *name
                    && self.constants.contains(name)
                    && !self
                        .fn_params
                        .get(&self.lambda_root(scope))
                        .is_some_and(|ps| ps.contains(name))
                    && !self
                        .lambda_params
                        .get(scope)
                        .is_some_and(|ps| ps.contains(name))
                {
                    self.error(
                        target.line,
                        format!(
                            "константу «{name}» нельзя изменять — скопируйте её в другую переменную"
                        ),
                    );
                }
                // Внутри стрелочной функции присваивание уже существующей внешней переменной
                // меняет именно её (а не создаёт скрытую локальную копию с тем же именем).
                if is_lambda(scope)
                    && internal == *name
                    && !self.vars.contains_key(&(scope.clone(), internal.clone()))
                    && let Some((owner, owner_internal, _)) = self.find_var(scope, name)
                    && (owner != Scope::Common
                        || !matches!(self.lambda_root(scope), Scope::Fn { .. }))
                {
                    if owner == Scope::Common {
                        self.mutated.insert((Scope::Common, owner_internal.clone()));
                        self.mutated_where
                            .entry(scope.clone())
                            .or_default()
                            .insert(owner_internal.clone());
                    }
                    self.names.insert(target.id, owner_internal.clone());
                    return self.define_internal(
                        &owner,
                        name,
                        &owner_internal,
                        value,
                        value_expr,
                        state,
                    );
                }
                if is_lambda(scope)
                    && internal == *name
                    && self
                        .lambda_params
                        .get(scope)
                        .is_some_and(|ps| ps.contains(name))
                {
                    self.mutated_lambda_params
                        .insert((scope.clone(), name.to_string()));
                }
                self.names.insert(target.id, internal);
                self.define(scope, name, value, value_expr, state)
            }
            ExprKind::Index { recv, index } => {
                self.assign_index(scope, target, recv, index, value, value_expr, state)
            }
            ExprKind::Tuple(parts) => {
                self.unpack(scope, target.line, parts, value, value_expr, state)
            }
            ExprKind::Attr { .. } => {
                self.error(target.line, "запись в поле пока не поддерживается");
            }
            _ => {
                self.error(
                    target.line,
                    "слева от «=» может стоять только имя или элемент контейнера",
                );
            }
        }
    }

    /// Переменная получает или сверяет тип и считается заданной; запоминает, точно ли она не `null`.
    /// Переменная цикла `for`: свежая переменная типа, совместимая с элементом последовательности;
    /// связывание откладывается до конца прохода.
    fn define_loop_var(
        &mut self,
        scope: &Scope,
        name: &str,
        internal: &str,
        element: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        let key = (scope.clone(), internal.to_string());
        if !self.vars.contains_key(&key) {
            let var = self.table.fresh();
            self.vars.insert(key.clone(), var.clone());
            self.var_lines.insert(key, value_expr.line);
            self.loop_bindings
                .push((var, element.clone(), value_expr.line));
        }
        state.defined.insert(name.to_string());
        if matches!(self.table.resolve(element), Type::Opt(_) | Type::Null) {
            state.nonnull.remove(name);
        } else {
            state.nonnull.insert(name.to_string());
        }
    }

    // ---------------------------------------------------------------- выражения

    fn define(
        &mut self,
        scope: &Scope,
        name: &str,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        let internal = self.bind_key(scope, name);
        self.define_internal(scope, name, &internal, value, value_expr, state);
    }

    /// Внутреннее имя переменной с учётом действующего затенения.
    fn bind_key(&self, scope: &Scope, name: &str) -> String {
        self.bindings
            .get(&(scope.clone(), name.to_string()))
            .and_then(|stack| stack.last())
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    /// Имя цикла, включения или параметр стрелочной функции затеняет внешнее имя до конца тела.
    fn push_binding(&mut self, scope: &Scope, name: &str) -> String {
        self.shadow_counter += 1;
        let internal = format!("{name}#{}", self.shadow_counter);
        self.bindings
            .entry((scope.clone(), name.to_string()))
            .or_default()
            .push(internal.clone());
        internal
    }

    fn pop_binding(&mut self, scope: &Scope, name: &str) {
        self.bindings
            .get_mut(&(scope.clone(), name.to_string()))
            .and_then(|stack| stack.pop());
    }

    fn alloc_cond_pattern_names(&mut self, pattern: &Pattern, out: &mut Vec<(String, String)>) {
        match pattern {
            Pattern::Wild => out.push(("_".to_string(), "_".to_string())),
            Pattern::Name(n) => {
                self.shadow_counter += 1;
                out.push((n.clone(), format!("{n}#{}", self.shadow_counter)));
            }
            Pattern::Tuple { parts, .. } => {
                for part in parts {
                    self.alloc_cond_pattern_names(part, out);
                }
            }
        }
    }

    pub(super) fn freshen_opt_inner(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        inner: &Type,
        line: u32,
    ) {
        if !matches!(self.table.resolve(inner), Type::Var(_)) {
            return;
        }
        let known = self
            .previous
            .and_then(|p| p.expr_types.get(&expr.id))
            .cloned()
            .or_else(|| {
                if let ExprKind::Name(n) = &expr.kind {
                    self.previous_var(scope, n)
                } else {
                    None
                }
            });
        if let Some(Type::Opt(known_inner)) = known
            && !matches!(&*known_inner, Type::Var(_) | Type::Error | Type::Null)
        {
            let shape = self.freshen_shape(&known_inner);
            self.unify(line, inner, &shape);
        }
    }

    fn unwrap_cond_let(&mut self, scope: &Scope, value: &Expr, state: &FlowState) -> Type {
        self.null_handled_uses.insert(value.id);
        let raw_ty = if let ExprKind::Name(n) = &value.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, value, &raw_state)
        } else {
            self.expr(scope, value, state)
        };
        let is_literal = matches!(
            value.kind,
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            let what = self.type_name(&raw_ty);
            return self.error(
                value.line,
                format!(
                    "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                ),
            );
        }
        match self.table.resolve(&raw_ty) {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, value, &x, value.line);
                *x
            }
            Type::Null => {
                let res = self.inner_type(&raw_ty, value.line);
                if let ExprKind::Name(n) = &value.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), res.clone());
                }
                res
            }
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&raw_ty, Some(value)) {
                Type::Opt(known) => {
                    let inner = self.inner_type(&raw_ty, value.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(value.line, &inner, &shape);
                    }
                    inner
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&raw_ty, value.line),
                Type::Never => Type::Never,
                other => {
                    let what = self.type_name(&other);
                    self.error(
                        value.line,
                        format!(
                            "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                        ),
                    )
                }
            },
            other => {
                let what = self.type_name(&other);
                self.error(
                    value.line,
                    format!(
                        "«=» в условии распаковывает значение, которое может быть null (а здесь {what}); для сравнения используйте «==»"
                    ),
                )
            }
        }
    }

    fn bind_cond_pattern(
        &mut self,
        line: u32,
        pattern: &Pattern,
        payload_ty: &Type,
        leaves: &mut &[(String, String)],
        bound: &mut Vec<(String, String, Type)>,
    ) {
        match pattern {
            Pattern::Wild | Pattern::Name(_) => {
                let (src, internal) = leaves[0].clone();
                *leaves = &leaves[1..];
                bound.push((src, internal, payload_ty.clone()));
            }
            Pattern::Tuple { parts, .. } => {
                let resolved = self.table.resolve(payload_ty);
                match resolved {
                    Type::Tuple(items) if items.len() == parts.len() => {
                        for (p, item_ty) in parts.iter().zip(&items) {
                            self.bind_cond_pattern(line, p, item_ty, leaves, bound);
                        }
                    }
                    Type::Tuple(items) => {
                        self.error(
                            line,
                            format!(
                                "кортеж из {} нельзя разобрать на {}",
                                items.len(),
                                parts.len()
                            ),
                        );
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                    Type::List(item) => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &item, leaves, bound);
                        }
                    }
                    Type::Var(_) => {
                        let elem_tys: Vec<Type> =
                            (0..parts.len()).map(|_| self.table.fresh()).collect();
                        if self.previous.is_some() {
                            self.unify(line, payload_ty, &Type::Tuple(elem_tys.clone()));
                        }
                        for (p, e_ty) in parts.iter().zip(&elem_tys) {
                            self.bind_cond_pattern(line, p, e_ty, leaves, bound);
                        }
                    }
                    Type::Never => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Never, leaves, bound);
                        }
                    }
                    Type::Error => {
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                    other => {
                        let what = self.type_name(&other);
                        self.error(
                            line,
                            format!(
                                "значение типа {what} нельзя разобрать на {} части",
                                parts.len()
                            ),
                        );
                        for p in parts {
                            self.bind_cond_pattern(line, p, &Type::Error, leaves, bound);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_cond_let_body(
        &mut self,
        scope: &Scope,
        pattern: &Pattern,
        value: &Expr,
        payload_ty: &Type,
        leaves: &[(String, String)],
        body: &[Stmt],
        body_state: &mut FlowState,
    ) -> bool {
        let mut cursor = leaves;
        let mut bound = Vec::new();
        self.bind_cond_pattern(value.line, pattern, payload_ty, &mut cursor, &mut bound);
        let saved: Vec<(String, bool, bool)> = bound
            .iter()
            .filter(|(_, internal, _)| internal != "_")
            .map(|(source, _, _)| {
                (
                    source.clone(),
                    body_state.defined.contains(source),
                    body_state.nonnull.contains(source),
                )
            })
            .collect();
        if let ExprKind::Name(src_name) = &value.kind
            && !bound.iter().any(|(s, _, _)| s == src_name)
        {
            body_state.nonnull.insert(src_name.clone());
        }
        for (source, internal, ty) in &bound {
            if internal != "_" {
                self.bindings
                    .entry((scope.clone(), source.clone()))
                    .or_default()
                    .push(internal.clone());
                self.define_loop_var(scope, source, internal, ty, value, body_state);
            }
        }
        let break_mark = self.break_states.last().map_or(0, Vec::len);
        let cont_mark = self.continue_states.last().map_or(0, Vec::len);
        let diverged = self.block(scope, body, body_state);
        if let Some(exits) = self.break_states.last_mut() {
            for exit in &mut exits[break_mark..] {
                for (source, defined, nonnull) in &saved {
                    if *defined {
                        exit.defined.insert(source.clone());
                    } else {
                        exit.defined.remove(source);
                    }
                    if *nonnull {
                        exit.nonnull.insert(source.clone());
                    } else {
                        exit.nonnull.remove(source);
                    }
                }
            }
        }
        if let Some(continues) = self.continue_states.last_mut() {
            for cont in &mut continues[cont_mark..] {
                for (source, defined, nonnull) in &saved {
                    if *defined {
                        cont.defined.insert(source.clone());
                    } else {
                        cont.defined.remove(source);
                    }
                    if *nonnull {
                        cont.nonnull.insert(source.clone());
                    } else {
                        cont.nonnull.remove(source);
                    }
                }
            }
        }
        for (source, defined, nonnull) in saved {
            if defined {
                body_state.defined.insert(source.clone());
            } else {
                body_state.defined.remove(&source);
            }
            if nonnull {
                body_state.nonnull.insert(source);
            } else {
                body_state.nonnull.remove(&source);
            }
        }
        for (source, internal, _) in bound.into_iter().rev() {
            if internal != "_" {
                self.pop_binding(scope, &source);
            }
        }
        diverged
    }

    /// Область, которой принадлежит стрелочная функция (сама функция пользователя или секция).
    fn lambda_root(&self, scope: &Scope) -> Scope {
        let mut current = scope.clone();
        while let Some(parent) = self.lambda_parents.get(&current) {
            current = parent.clone();
        }
        current
    }

    /// Переменная `name`, видимая из области `scope`: где найдена, внутреннее имя и тип.
    /// Стрелочная функция видит переменные объемлющей области; функция пользователя и секция — общие.
    fn find_var(&self, scope: &Scope, name: &str) -> Option<(Scope, String, Type)> {
        let mut current = scope.clone();
        loop {
            let internal = self.bind_key(&current, name);
            if let Some(ty) = self.vars.get(&(current.clone(), internal.clone())) {
                return Some((current, internal, ty.clone()));
            }
            // имя, которому функция присваивает, локально и не может обозначать общую переменную
            let assigned_here = matches!(current, Scope::Fn { .. })
                && !is_lambda(&current)
                && self
                    .fn_locals
                    .get(&current)
                    .is_some_and(|l| l.contains(name));
            if !is_lambda(&current) {
                if assigned_here {
                    return None;
                }
                return self
                    .vars
                    .get(&(Scope::Common, name.to_string()))
                    .map(|ty| (Scope::Common, name.to_string(), ty.clone()));
            }
            current = self.lambda_parents.get(&current)?.clone();
        }
    }

    /// То же по результату предыдущего прохода.
    fn previous_var(&self, scope: &Scope, name: &str) -> Option<Type> {
        let previous = self.previous?;
        let mut current = scope.clone();
        loop {
            let internal = self.bind_key(&current, name);
            if let Some(ty) = previous.vars.get(&(current.clone(), internal)) {
                return Some(ty.clone());
            }
            if !is_lambda(&current) {
                return previous
                    .vars
                    .get(&(Scope::Common, name.to_string()))
                    .cloned();
            }
            current = self.lambda_parents.get(&current)?.clone();
        }
    }

    fn define_internal(
        &mut self,
        scope: &Scope,
        name: &str,
        internal: &str,
        value: &Type,
        value_expr: &Expr,
        state: &mut FlowState,
    ) {
        if let ExprKind::Lambda { .. } = &value_expr.kind {
            self.stored_lambdas.insert(value_expr.id);
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .insert(value_expr.id);
        } else if let ExprKind::Name(src) = &value_expr.kind
            && let Some((owner, src_internal, _)) = self.find_var(scope, src)
            && let Some(ids) = self.lambda_of_var.get(&(owner, src_internal)).cloned()
        {
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .extend(ids);
        } else if let ExprKind::Call { func, .. } = &value_expr.kind
            && let ExprKind::Name(src) = &func.kind
            && let Some((owner, src_internal, _)) = self.find_var(scope, src)
            && let Some(ids) = self.lambda_of_var.get(&(owner, src_internal)).cloned()
        {
            self.lambda_of_var
                .entry((scope.clone(), internal.to_string()))
                .or_default()
                .extend(ids);
        }
        let key = (scope.clone(), internal.to_string());
        let var = match self.vars.get(&key) {
            Some(ty) => ty.clone(),
            None => {
                // в секции-части незатенённое имя общей переменной обозначает её копию — тип тот же
                let inherited = match scope {
                    Scope::Part(_) if internal == name => {
                        self.vars.get(&(Scope::Common, name.to_string())).cloned()
                    }
                    _ => None,
                };
                let var = inherited.unwrap_or_else(|| self.table.fresh());
                self.vars.insert(key.clone(), var.clone());
                self.var_lines.insert(key.clone(), value_expr.line);
                var
            }
        };
        if is_pure_int_lit(value_expr)
            || (matches!(scope, Scope::Part(_))
                && internal == name
                && self
                    .int_lit_vars
                    .contains(&(Scope::Common, name.to_string())))
        {
            self.int_lit_vars.insert(key);
        }
        // присваивание имени другого имени направлено: подстраивается цель, а не источник.
        // Иначе `best = null; best = i` (или `p = q` с необязательным p) сделало бы необязательной
        // переменную i (q) и всё, что с ней связано
        let from_name = matches!(value_expr.kind, ExprKind::Name(_));
        if from_name && self.table.is_null_bound(&var) {
            let Type::Var(index) = self.table.fresh() else {
                unreachable!("fresh создаёт переменную")
            };
            self.table.rebind_optional(&var, index);
            self.pending_strip
                .push((Type::Var(index), value.clone(), value_expr.line));
        } else if from_name && let Some(inner) = self.table.optional_inner(&var) {
            self.unify(value_expr.line, &inner, value);
        } else {
            self.unify(value_expr.line, &var, value);
        }
        state.defined.insert(name.to_string());
        if *scope == Scope::Common && name == internal {
            state.initialized_common.insert(name.to_string());
        }
        if self.is_optional(value, Some(value_expr)) {
            state.nonnull.remove(name);
        } else {
            state.nonnull.insert(name.to_string());
        }
    }

    // ---------------------------------------------------------------- выражения

    fn expr(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        if let Some(ty) = self.pre_inferred.remove(&expr.id) {
            return ty;
        }
        let ty = self.expr_inner(scope, expr, state);
        self.expr_types.insert(expr.id, ty.clone());
        ty
    }

    fn expr_inner(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => self.table.fresh_flex(Flex::IntLit),
            ExprKind::Float(_) => Type::Float,
            ExprKind::Str(text) => {
                if text.chars().count() == 1 {
                    self.table.fresh_flex(Flex::CharLit)
                } else {
                    Type::Str
                }
            }
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Null => Type::Null,
            ExprKind::Name(_) => self.name_use(scope, expr, state),
            ExprKind::Unary { operand, .. } => {
                let ty = self.expr(scope, operand, state);
                if self.unchecked(operand, &ty) {
                    Type::Error
                } else {
                    match self.resolved_fresh(expr.line, &ty, Some(operand)) {
                        Type::Never => Type::Never,
                        Type::Tuple(items) if items.len() == 2 || items.len() == 3 => {
                            let elem = self.table.fresh();
                            let mut ok = true;
                            for item in &items {
                                if !self.numeric_element(operand.line, item) {
                                    ok = false;
                                } else {
                                    self.unify(operand.line, &elem, item);
                                }
                            }
                            if ok {
                                Type::Tuple(vec![elem; items.len()])
                            } else {
                                Type::Error
                            }
                        }
                        _ if self.numeric(operand, &ty) => ty,
                        _ => Type::Error,
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let left = self.expr(scope, lhs, state);
                let right = self.expr(scope, rhs, state);
                self.record_div_var_use(scope, *op, expr.line, expr.col, lhs, rhs);
                self.binary_type(expr.line, *op, &left, lhs, &right, rhs)
            }
            ExprKind::Compare { first, rest } => self.compare(scope, expr, first, rest, state),
            ExprKind::Boolean { op, operands } => {
                // в `p != null and f(p)` и `p and f(p)` правая часть знает, что p проверено;
                // в `p == null or f(p)` правая часть выполняется, только когда p не null
                let mut current = state.clone();
                for operand in operands {
                    if matches!(operand.kind, ExprKind::Name(_)) {
                        self.null_handled_uses.insert(operand.id);
                    }
                    let ty = self.expr(scope, operand, &current);
                    self.require_bool(operand, &ty);
                    let (then, otherwise) = self.null_facts(scope, operand, &current);
                    let facts = if matches!(op, BoolOp::Or) {
                        otherwise
                    } else {
                        then
                    };
                    for name in facts {
                        current.nonnull.insert(name.clone());
                        current.local_nonnull.insert(name);
                    }
                }
                Type::Bool
            }
            ExprKind::Not(operand) => {
                if matches!(operand.kind, ExprKind::Name(_)) {
                    self.null_handled_uses.insert(operand.id);
                }
                let ty = self.expr(scope, operand, state);
                self.require_bool(operand, &ty);
                Type::Bool
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                // факты условия действуют в соответствующей ветке: `0 if p == null else p + 1`
                let (then_facts, else_facts) = self.condition(scope, cond, state);
                let mut left_state = state.clone();
                for n in then_facts {
                    left_state.nonnull.insert(n.clone());
                    left_state.local_nonnull.insert(n);
                }
                let mut right_state = state.clone();
                for n in else_facts {
                    right_state.nonnull.insert(n.clone());
                    right_state.local_nonnull.insert(n);
                }
                let left = self.expr(scope, then, &left_state);
                let right = self.expr(scope, otherwise, &right_state);
                let left_null = matches!(then.kind, ExprKind::Null);
                let right_null = matches!(otherwise.kind, ExprKind::Null);
                let left_opt = self.is_optional(&left, Some(then));
                let right_opt = self.is_optional(&right, Some(otherwise));
                let rebind_null = |this: &mut Self, ty: &Type, inner: &Type| {
                    if this.table.is_null_bound(ty) {
                        let Type::Var(index) = this.table.fresh() else {
                            unreachable!("fresh создаёт переменную")
                        };
                        this.table.rebind_optional(ty, index);
                        this.unify(expr.line, &Type::Var(index), inner);
                    }
                };
                match (left_null, right_null, left_opt, right_opt) {
                    (true, true, _, _) => Type::Null,
                    (true, false, _, false) => {
                        if self.resolved(&right, Some(otherwise)) == Type::Never {
                            Type::Null
                        } else {
                            Type::Opt(Box::new(right))
                        }
                    }
                    (false, true, false, _) => {
                        if self.resolved(&left, Some(then)) == Type::Never {
                            Type::Null
                        } else {
                            Type::Opt(Box::new(left))
                        }
                    }
                    (true, false, _, true) => {
                        if self.resolved(&right, Some(otherwise)) == Type::Null {
                            Type::Null
                        } else {
                            let inner = self.inner_type(&right, expr.line);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, true, true, _) => {
                        if self.resolved(&left, Some(then)) == Type::Null {
                            Type::Null
                        } else {
                            let inner = self.inner_type(&left, expr.line);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, false, true, false) => {
                        let inner = self.inner_type(&left, expr.line);
                        self.unify(expr.line, &inner, &right);
                        rebind_null(self, &left, &inner);
                        Type::Opt(Box::new(inner))
                    }
                    (false, false, false, true) => {
                        let inner = self.inner_type(&right, expr.line);
                        self.unify(expr.line, &left, &inner);
                        rebind_null(self, &right, &inner);
                        Type::Opt(Box::new(inner))
                    }
                    (false, false, true, true) => {
                        if self.resolved(&left, Some(then)) == Type::Null
                            && self.resolved(&right, Some(otherwise)) == Type::Null
                        {
                            Type::Null
                        } else {
                            let inner = self.table.fresh();
                            let l_inner = self.inner_type(&left, expr.line);
                            let r_inner = self.inner_type(&right, expr.line);
                            self.unify(expr.line, &inner, &l_inner);
                            self.unify(expr.line, &inner, &r_inner);
                            rebind_null(self, &left, &inner);
                            rebind_null(self, &right, &inner);
                            Type::Opt(Box::new(inner))
                        }
                    }
                    (false, false, false, false) => {
                        let result = self.table.fresh();
                        self.unify(expr.line, &result, &left);
                        self.unify(expr.line, &result, &right);
                        result
                    }
                }
            }
            ExprKind::Call { func, args } => self.call(scope, expr, func, args, state),
            ExprKind::List(items) => self.list_literal(scope, expr, items, state),
            ExprKind::Dict(pairs) => self.dict_literal(scope, expr, pairs, state),
            ExprKind::Set(items) => self.set_literal(scope, expr, items, state),
            ExprKind::Tuple(items) => self.tuple_literal(scope, expr, items, state),
            ExprKind::Index { recv, index } => self.index(scope, expr, recv, index, state),
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => self.index_default(scope, expr, recv, index, default, state),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => self.slice_of(
                scope,
                expr,
                recv,
                start.as_deref(),
                stop.as_deref(),
                step.as_deref(),
                state,
            ),
            ExprKind::Range { start, stop, .. } => {
                let s_ty = self.expr(scope, start, state);
                self.expect_int(start.line, start, &s_ty);
                let e_ty = self.expr(scope, stop, state);
                self.expect_int(stop.line, stop, &e_ty);
                Type::List(Box::new(Type::Int))
            }
            ExprKind::Unwrap(inner) => self.unwrap_expr(scope, expr, inner, state),
            ExprKind::Coalesce { lhs, rhs } => self.coalesce_expr(scope, expr, lhs, rhs, state),
            ExprKind::It => self.error_expr(
                expr,
                "«it» можно использовать только в правой части конвейера «|>»",
            ),
            ExprKind::Pipe {
                op,
                lhs,
                rhs,
                rhs_paren,
            } => self.pipe_expr(scope, expr, *op, lhs, rhs, *rhs_paren, state),
            ExprKind::PipeBind(pb) => self.pipe_bind(
                scope,
                expr,
                &pb.input,
                pb.optional,
                &pb.var,
                &pb.internal,
                &pb.body,
                state,
            ),
            ExprKind::Match { subject, arms } => self.match_expr(scope, expr, subject, arms, state),
            ExprKind::Method { recv, name, args } => {
                self.method(scope, expr, recv, name, args, state)
            }
            ExprKind::Attr { recv, name } => self.attr(scope, expr, recv, name, state),
            ExprKind::Lambda { params, body } => self.lambda(scope, expr, params, body, state),
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => self.comprehension(scope, expr, item, clauses, state),
            ExprKind::SetComp {
                expr: item,
                clauses,
            } => self.set_comp(scope, expr, item, clauses, state),
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => self.dict_comp(scope, expr, key, value, clauses, state),
            ExprKind::DoBlock { stmts, result } => {
                self.do_block(scope, expr, stmts, result.as_deref(), state)
            }
        }
    }

    fn do_block(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        stmts: &[Stmt],
        result: Option<&Expr>,
        state: &FlowState,
    ) -> Type {
        let mut candidates: Vec<String> = assigned_names(stmts).into_iter().collect();
        candidates.sort();
        let mut local_names = Vec::new();
        let in_user_fn = matches!(self.lambda_root(scope), Scope::Fn { .. });
        for name in candidates {
            let has_writable_outer = self
                .find_var(scope, &name)
                .is_some_and(|(owner, _, _)| owner != Scope::Common || !in_user_fn);
            if !state.defined.contains(&name)
                && !has_writable_outer
                && !self.constants.contains(&name)
            {
                self.push_binding(scope, &name);
                local_names.push(name);
            }
        }
        if !local_names.is_empty() {
            self.do_local_names.insert(expr.id, local_names.clone());
        }
        let mut body_state = state.clone();
        let diverged = self.block(scope, stmts, &mut body_state);
        for outer in &state.nonnull {
            if !local_names.contains(outer) && !body_state.nonnull.contains(outer) {
                self.error(
                    expr.line,
                    format!(
                        "нельзя присваивать null проверенной внешней переменной «{outer}» внутри выражения «do {{ ... }}»"
                    ),
                );
            }
        }
        let res_ty = match result {
            Some(tail) => self.expr(scope, tail, &body_state),
            None => Type::Unit,
        };
        for name in local_names.iter().rev() {
            self.pop_binding(scope, name);
        }
        if diverged { Type::Never } else { res_ty }
    }

    fn unwrap_expr(&mut self, scope: &Scope, expr: &Expr, inner: &Expr, state: &FlowState) -> Type {
        self.null_handled_uses.insert(inner.id);
        let inner_ty = if let ExprKind::Name(n) = &inner.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, inner, &raw_state)
        } else {
            self.expr(scope, inner, state)
        };
        let is_literal = matches!(
            inner.kind,
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            return self.error(
                expr.line,
                "«!» применяется к значению, которое может быть null",
            );
        }
        match self.table.resolve(&inner_ty) {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, inner, &x, expr.line);
                *x
            }
            Type::Null => {
                let res = self.inner_type(&inner_ty, expr.line);
                if let ExprKind::Name(n) = &inner.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), res.clone());
                }
                res
            }
            Type::Never => Type::Never,
            Type::Error => Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&inner_ty, Some(inner)) {
                Type::Opt(known) => {
                    let res = self.inner_type(&inner_ty, expr.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &res, &shape);
                    }
                    res
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&inner_ty, expr.line),
                Type::Never => Type::Never,
                _ => self.error(
                    expr.line,
                    "«!» применяется к значению, которое может быть null",
                ),
            },
            _ => self.error(
                expr.line,
                "«!» применяется к значению, которое может быть null",
            ),
        }
    }

    fn coalesce_expr(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        lhs: &Expr,
        rhs: &Expr,
        state: &FlowState,
    ) -> Type {
        self.null_handled_uses.insert(lhs.id);
        let lhs_ty = if let ExprKind::Name(n) = &lhs.kind
            && self.name_is_optional(scope, n, state)
            && state.nonnull.contains(n)
        {
            let mut raw_state = state.clone();
            raw_state.nonnull.remove(n);
            self.expr(scope, lhs, &raw_state)
        } else {
            self.expr(scope, lhs, state)
        };
        // rhs вычисляется только когда lhs == null: lhs внутри rhs не считается не-null
        let rhs_ty = self.expr(scope, rhs, state);

        let is_literal = matches!(
            lhs.kind,
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_)
        );
        if is_literal {
            return self.error(
                expr.line,
                "«??» применяется к значению, которое может быть null",
            );
        }
        let lhs_resolved = self.table.resolve(&lhs_ty);
        let lhs_inner = match lhs_resolved {
            Type::Opt(x) => {
                self.freshen_opt_inner(scope, lhs, &x, lhs.line);
                *x
            }
            Type::Null => {
                let inner = self.inner_type(&lhs_ty, lhs.line);
                if let ExprKind::Name(n) = &lhs.kind
                    && let Some((owner, internal, _)) = self.find_var(scope, n)
                {
                    self.null_inner.insert((owner, internal), inner.clone());
                }
                inner
            }
            Type::Never => return Type::Never,
            Type::Error => return Type::Error,
            Type::Var(_) => match self.resolved_preserving_opt(&lhs_ty, Some(lhs)) {
                Type::Opt(known) => {
                    let inner = self.inner_type(&lhs_ty, lhs.line);
                    if !matches!(&*known, Type::Var(_) | Type::Error | Type::Null) {
                        let shape = self.freshen_shape(&known);
                        self.unify(lhs.line, &inner, &shape);
                    }
                    inner
                }
                Type::Null | Type::Var(_) | Type::Error => self.inner_type(&lhs_ty, lhs.line),
                Type::Never => return Type::Never,
                _ => {
                    return self.error(
                        expr.line,
                        "«??» применяется к значению, которое может быть null",
                    );
                }
            },
            _ => {
                return self.error(
                    expr.line,
                    "«??» применяется к значению, которое может быть null",
                );
            }
        };

        let lhs_only_null = matches!(lhs.kind, ExprKind::Null)
            || self.resolved_preserving_opt(&lhs_ty, Some(lhs)) == Type::Null;
        let rhs_null = matches!(rhs.kind, ExprKind::Null);
        let rhs_opt = !rhs_null && self.is_optional(&rhs_ty, Some(rhs));

        if rhs_null {
            if lhs_only_null {
                Type::Null
            } else {
                Type::Opt(Box::new(lhs_inner))
            }
        } else if rhs_opt {
            if self.resolved_preserving_opt(&rhs_ty, Some(rhs)) == Type::Null {
                if lhs_only_null {
                    Type::Null
                } else {
                    if self.table.is_null_bound(&rhs_ty) {
                        let Type::Var(index) = self.table.fresh() else {
                            unreachable!("fresh создаёт переменную")
                        };
                        self.table.rebind_optional(&rhs_ty, index);
                        self.unify(expr.line, &Type::Var(index), &lhs_inner);
                    }
                    Type::Opt(Box::new(lhs_inner))
                }
            } else {
                let rhs_inner = self.inner_type(&rhs_ty, rhs.line);
                self.unify(expr.line, &lhs_inner, &rhs_inner);
                Type::Opt(Box::new(lhs_inner))
            }
        } else {
            self.unify(expr.line, &lhs_inner, &rhs_ty);
            lhs_inner
        }
    }

    fn binary_type(
        &mut self,
        line: u32,
        op: BinOp,
        left: &Type,
        lhs: &Expr,
        right: &Type,
        rhs: &Expr,
    ) -> Type {
        // непроверенное значение нельзя связывать с другим операндом: его тип «может отсутствовать»
        // не должен перейти на чужую переменную
        if self.is_optional(left, Some(lhs)) || self.is_optional(right, Some(rhs)) {
            let expr = if self.is_optional(left, Some(lhs)) {
                lhs
            } else {
                rhs
            };
            return self.error_expr(expr, friendly(" или null"));
        }
        // подвижный литерал показывается типом по умолчанию, пока не связан: `"a" * 3` — текст
        let left_kind = self.resolved_fresh(line, left, Some(lhs));
        let right_kind = self.resolved_fresh(line, right, Some(rhs));
        if left_kind == Type::Never || right_kind == Type::Never {
            return Type::Never;
        }
        // битовые сдвиги: только целые числа
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            self.unify_expr(lhs, &Type::Int, left);
            self.unify_expr(rhs, &Type::Int, right);
            return Type::Int;
        }
        let text = matches!(left_kind, Type::Str | Type::Char)
            || matches!(right_kind, Type::Str | Type::Char);
        if text {
            return self.text_type(line, op, left, lhs, right, rhs);
        }
        // наборы данных: список или множество хотя бы с одной стороны
        if matches!(left_kind, Type::List(_) | Type::Set(_))
            || matches!(right_kind, Type::List(_) | Type::Set(_))
        {
            let left_kind = self.resolved_fresh(line, left, Some(lhs));
            let right_kind = self.resolved_fresh(line, right, Some(rhs));
            return self.dataset_binary(line, op, &left_kind, &right_kind, left, right);
        }
        // операции над прямоугольниками и параллелепипедами (+, -, &)
        if matches!(left_kind, Type::AABox(_)) || matches!(right_kind, Type::AABox(_)) {
            return self.aabox_binary(line, op, &left_kind, &right_kind, left, lhs, right, rhs);
        }
        // координатная арифметика для пар и троек чисел (Int и Float)
        if matches!(left_kind, Type::Tuple(_)) || matches!(right_kind, Type::Tuple(_)) {
            return self.tuple_binary(line, op, &left_kind, &right_kind, left, lhs, right, rhs);
        }
        // побитовые операции над целыми числами (списки и множества уже обработаны выше)
        if matches!(op, BinOp::Intersect | BinOp::Union | BinOp::SymDiff) {
            return match (&left_kind, &right_kind) {
                (Type::Int, Type::Int) | (Type::Int, Type::Var(_)) | (Type::Var(_), Type::Int) => {
                    self.unify_expr(lhs, &Type::Int, left);
                    self.unify_expr(rhs, &Type::Int, right);
                    Type::Int
                }
                (Type::Var(_), Type::Var(_)) => self.silent(),
                _ => self.error(
                    line,
                    "операции & | ^ определены для целых чисел, списков и множеств",
                ),
            };
        }
        if matches!(op, BinOp::Concat | BinOp::Exclude) {
            if matches!(left_kind, Type::Var(_)) && matches!(right_kind, Type::Var(_)) {
                return self.silent();
            }
            return self.error(
                line,
                "операции ++ -- & | ^ определены для списков, множеств и строк",
            );
        }
        if !(self.numeric(lhs, left) & self.numeric(rhs, right)) {
            return Type::Error;
        }
        if !self.defer_unknown(left, right) {
            self.unify(line, left, right);
        }
        left.clone()
    }

    /// Координатная арифметика для кортежей: 2D и 3D кортежи чисел (`Int` или `Float`) с `+`, `-`, `*`, `/`.
    #[allow(clippy::too_many_arguments)]
    fn tuple_binary(
        &mut self,
        line: u32,
        op: BinOp,
        left_kind: &Type,
        right_kind: &Type,
        raw_left: &Type,
        lhs: &Expr,
        raw_right: &Type,
        rhs: &Expr,
    ) -> Type {
        match op {
            BinOp::Add | BinOp::Sub => match (left_kind, right_kind) {
                (Type::Tuple(a), Type::Tuple(b))
                    if a.len() == b.len() && (a.len() == 2 || a.len() == 3) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if ok {
                        Type::Tuple(vec![scalar; a.len()])
                    } else {
                        Type::Error
                    }
                }
                (Type::Tuple(a), Type::Var(_)) if a.len() == 2 || a.len() == 3 => {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    let pt = Type::Tuple(vec![scalar; a.len()]);
                    self.unify(rhs.line, raw_right, &pt);
                    pt
                }
                (Type::Var(_), Type::Tuple(b)) if b.len() == 2 || b.len() == 3 => {
                    let scalar = self.table.fresh();
                    let mut ok = true;
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    let pt = Type::Tuple(vec![scalar; b.len()]);
                    self.unify(lhs.line, raw_left, &pt);
                    pt
                }
                _ => self.error(
                    line,
                    "сложение и вычитание кортежей определены для пар и троек чисел одинаковой длины",
                ),
            },
            BinOp::Mul => match (left_kind, right_kind) {
                (Type::Tuple(a), other)
                    if (a.len() == 2 || a.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(rhs, raw_right);
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(rhs.line, &scalar, raw_right);
                    Type::Tuple(vec![scalar; a.len()])
                }
                (other, Type::Tuple(b))
                    if (b.len() == 2 || b.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(lhs, raw_left);
                    for item in b {
                        if !self.numeric_element(rhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(rhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(lhs.line, &scalar, raw_left);
                    Type::Tuple(vec![scalar; b.len()])
                }
                _ => self.error(
                    line,
                    "умножение кортежа определено для пары или тройки чисел и скаляра",
                ),
            },
            BinOp::Div => match (left_kind, right_kind) {
                (Type::Tuple(a), other)
                    if (a.len() == 2 || a.len() == 3) && !matches!(other, Type::Tuple(_)) =>
                {
                    let scalar = self.table.fresh();
                    let mut ok = self.numeric(rhs, raw_right);
                    for item in a {
                        if !self.numeric_element(lhs.line, item) {
                            ok = false;
                        } else {
                            self.unify(lhs.line, &scalar, item);
                        }
                    }
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(rhs.line, &scalar, raw_right);
                    Type::Tuple(vec![scalar; a.len()])
                }
                _ => self.error(
                    line,
                    "деление кортежа определено для пары или тройки чисел и скаляра (v / k)",
                ),
            },
            _ => self.error(
                line,
                "для кортежей определены сложение (+), вычитание (-), умножение (*) и деление (/) на число",
            ),
        }
    }

    /// Переменная цикла `for`, чей элемент последовательности уже известен как `Char`.
    fn is_char_loop_var(&self, ty: &Type) -> bool {
        let Type::Var(v) = ty else {
            return false;
        };
        self.loop_bindings.iter().any(|(lv, elem, _)| {
            matches!(lv, Type::Var(l) if self.table.same_variable(*l, *v))
                && matches!(self.table.resolve(elem), Type::Char)
        })
    }

    /// Тип строковой операции: сложение и сцепка соединяют, умножение на целое повторяет.
    /// Символ со строкой даёт строку; символ с символом не складывается.
    fn text_type(
        &mut self,
        line: u32,
        op: BinOp,
        left: &Type,
        lhs: &Expr,
        right: &Type,
        rhs: &Expr,
    ) -> Type {
        let left_kind = if self.is_char_loop_var(left) {
            Type::Char
        } else {
            self.resolved(left, Some(lhs))
        };
        let right_kind = if self.is_char_loop_var(right) {
            Type::Char
        } else {
            self.resolved(right, Some(rhs))
        };
        let left_char_lit = self.table.flex_of(left) == Some(Flex::CharLit);
        let right_char_lit = self.table.flex_of(right) == Some(Flex::CharLit);
        let text_like = |ty: &Type| matches!(ty, Type::Str | Type::Char | Type::Var(_));
        match op {
            BinOp::Add | BinOp::Concat => match (left_kind, right_kind) {
                (Type::Char, _) if right_char_lit => {
                    self.unify(rhs.line, right, &Type::Str);
                    Type::Str
                }
                (_, Type::Char) if left_char_lit => {
                    self.unify(lhs.line, left, &Type::Str);
                    Type::Str
                }
                (Type::Char, Type::Char) => self.error(
                    line,
                    "сложение двух символов не определено: сделайте один из них строкой — str(…)",
                ),
                (Type::Char, Type::Str) | (Type::Str, Type::Char) => Type::Str,
                (Type::Str, Type::Var(_)) if self.table.flex_of(right) != Some(Flex::IntLit) => {
                    Type::Str
                }
                (Type::Var(_), Type::Str) if self.table.flex_of(left) != Some(Flex::IntLit) => {
                    Type::Str
                }
                _ => {
                    self.unify(line, left, right);
                    self.resolved(left, Some(lhs))
                }
            },
            BinOp::Mul => {
                let valid = (text_like(&left_kind)
                    && matches!(right_kind, Type::Int | Type::Var(_)))
                    || (text_like(&right_kind) && matches!(left_kind, Type::Int | Type::Var(_)));
                if !valid {
                    return self
                        .error(line, "строку можно умножить только на целое число повторов");
                }
                Type::Str
            }
            _ => self.error(
                line,
                "для строк определены сложение, сцепка (++), повтор (* n) и сравнение",
            ),
        }
    }

    /// Условие ветвления или цикла: проверяет тип и возвращает факты о `null` для веток «истина» и «ложь».
    fn condition(
        &mut self,
        scope: &Scope,
        cond: &Expr,
        state: &FlowState,
    ) -> (Vec<String>, Vec<String>) {
        if matches!(cond.kind, ExprKind::Name(_)) {
            self.null_handled_uses.insert(cond.id);
        }
        let ty = self.expr(scope, cond, state);
        // null в роли условия законен: он ложен
        match self.resolved(&ty, Some(cond)) {
            // маска — не логическое значение (раздел 9)
            Type::List(item) if matches!(*item, Type::Bool) => {
                self.error_expr(
                    cond,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Opt(inner) if matches!(&*inner, Type::List(item) if matches!(**item, Type::Bool)) =>
            {
                self.error_expr(
                    cond,
                    "маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
                );
            }
            Type::Bool
            | Type::Int
            | Type::Float
            | Type::Str
            | Type::List(_)
            | Type::Dict(..)
            | Type::Set(_)
            | Type::Grid
            | Type::RectIndex
            | Type::AABox(_)
            | Type::Opt(_)
            | Type::Null
            | Type::Never
            | Type::Var(_)
            | Type::Error => {}
            other => {
                let what = self.type_name(&other);
                let message = format!("в условии ожидалось логическое значение, а получено {what}");
                self.error_expr(cond, message);
            }
        }
        self.null_facts(scope, cond, state)
    }

    /// Из условия: имена, которые в ветке «истина» точно не `null`, и имена, которые не `null` в ветке «ложь».
    fn null_facts(
        &self,
        scope: &Scope,
        cond: &Expr,
        state: &FlowState,
    ) -> (Vec<String>, Vec<String>) {
        // имя «может отсутствовать» в роли условия: в ветке «истина» оно точно не null
        let checked_name = |expr: &Expr| -> Option<String> {
            match &expr.kind {
                ExprKind::Name(name) if self.name_is_optional(scope, name, state) => {
                    Some(name.clone())
                }
                _ => None,
            }
        };
        match &cond.kind {
            ExprKind::Compare { first, rest } if rest.len() == 1 => {
                let (op, rhs) = &rest[0];
                let name = match (&first.kind, &rhs.kind) {
                    (ExprKind::Name(name), ExprKind::Null) => Some(name.clone()),
                    (ExprKind::Null, ExprKind::Name(name)) => Some(name.clone()),
                    _ => None,
                };
                match (op, name) {
                    (CmpOp::Ne, Some(name)) => (vec![name], Vec::new()),
                    (CmpOp::Eq, Some(name)) => (Vec::new(), vec![name]),
                    _ => (Vec::new(), Vec::new()),
                }
            }
            ExprKind::Boolean {
                op: BoolOp::And,
                operands,
            } => {
                let mut facts = Vec::new();
                for operand in operands {
                    facts.extend(self.null_facts(scope, operand, state).0);
                }
                (facts, Vec::new())
            }
            ExprKind::Boolean {
                op: BoolOp::Or,
                operands,
            } => {
                let mut facts = Vec::new();
                for operand in operands {
                    facts.extend(self.null_facts(scope, operand, state).1);
                }
                (Vec::new(), facts)
            }
            ExprKind::Not(operand) => {
                let (then, otherwise) = self.null_facts(scope, operand, state);
                (otherwise, then)
            }
            _ => (checked_name(cond).into_iter().collect(), Vec::new()),
        }
    }

    /// Тип имени «может отсутствовать»? Во втором проходе — по решённым типам первого.
    fn name_is_optional(&self, scope: &Scope, name: &str, _state: &FlowState) -> bool {
        matches!(
            self.previous_var(scope, name),
            Some(Type::Opt(_) | Type::Null)
        )
    }

    /// Секция, к которой относится область видимости: сама секция или секция определения функции.
    fn section_scope(scope: &Scope) -> Scope {
        match scope {
            Scope::Fn { section, .. } => Scope::from_section(*section),
            other => other.clone(),
        }
    }

    /// Ключ функции, видимой из области видимости: сначала своя секция, затем common.
    pub(super) fn function_key(&self, scope: &Scope, name: &str) -> Option<(Scope, String)> {
        let own = (Self::section_scope(scope), name.to_string());
        if self.functions.contains_key(&own) {
            return Some(own);
        }
        if own.0 != Scope::Common {
            let shared = (Scope::Common, name.to_string());
            if self.functions.contains_key(&shared) {
                return Some(shared);
            }
        }
        None
    }

    /// Тип значения без «может отсутствовать». Если внутренний тип ещё не известен,
    /// ограничение откладывается и разрешается в конце прохода.
    fn inner_type(&mut self, ty: &Type, line: u32) -> Type {
        let inner = self.table.fresh();
        match self.table.resolve(ty) {
            Type::Opt(x) => self.unify(line, &inner, &x),
            Type::Var(_) | Type::Null => self.pending_strip.push((inner.clone(), ty.clone(), line)),
            _ => {}
        }
        inner
    }

    fn name_use(&mut self, scope: &Scope, expr: &Expr, state: &FlowState) -> Type {
        let ExprKind::Name(name) = &expr.kind else {
            unreachable!("name_use вызывается только для имени");
        };
        let Some((owner, internal, ty)) = self.find_var(scope, name) else {
            return self.unknown_var(scope, expr, name);
        };
        if owner == Scope::Common && internal == *name {
            // функция, читающая общую переменную, получает скрытый параметр — запоминаем это
            // для генерации (стрелочная функция — и для той функции, в которой она записана)
            self.common_reads
                .entry(scope.clone())
                .or_default()
                .insert(name.clone());
            let root = self.lambda_root(scope);
            if root != *scope {
                self.common_reads
                    .entry(root)
                    .or_default()
                    .insert(name.clone());
            }
        }
        self.names.insert(expr.id, internal.clone());
        if !state.defined.contains(name) {
            let message = format!("переменная «{name}» может быть не задана в этом месте");
            return self.error_expr(expr, message);
        }
        let key = (owner, internal);
        if self.name_is_optional(scope, name, state) {
            if !state.nonnull.contains(name) {
                return ty; // тип «может отсутствовать» уходит дальше: его проверят на месте использования
            }
            // после проверки на null имя обозначает само значение
            if state.local_nonnull.contains(name) {
                self.null_handled_uses.insert(expr.id);
            }
            if !self.unwrapped.contains(&expr.id) {
                self.unwrapped.push(expr.id);
            }
            let inner = self.table.fresh();
            match self.table.resolve(&ty) {
                Type::Opt(x) => {
                    if matches!(self.table.resolve(&x), Type::Var(_))
                        && let Some(Type::Opt(known)) = self.previous_var(scope, name)
                        && !matches!(&*known, Type::Var(_) | Type::Error | Type::Null)
                    {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &x, &shape);
                    }
                    self.unify(expr.line, &inner, &x);
                }
                // тип переменной ещё не известен или известен только как null: вспомним в конце прохода
                Type::Var(_) | Type::Null => {
                    if self.table.resolve(&ty) == Type::Null {
                        // переменная бывает только null: её тип значения подскажет это использование
                        self.null_inner.insert(key.clone(), inner.clone());
                    }
                    if let Some(Type::Opt(known)) = self.previous_var(scope, name) {
                        let shape = self.freshen_shape(&known);
                        self.unify(expr.line, &inner, &shape);
                    }
                    self.pending_strip.push((inner.clone(), ty, expr.line))
                }
                concrete => self.unify(expr.line, &inner, &concrete),
            }
            return inner;
        }
        ty
    }

    fn record_div_var_use(
        &mut self,
        scope: &Scope,
        op: BinOp,
        line: u32,
        col: u32,
        lhs: &Expr,
        rhs: &Expr,
    ) {
        if !matches!(op, BinOp::Div | BinOp::Mod) {
            return;
        }
        if is_explicit_float_expr(lhs) || is_explicit_float_expr(rhs) {
            return;
        }
        let col = (col > 0).then_some(col);
        for side in [lhs, rhs] {
            if let ExprKind::Name(vname) = &side.kind
                && let Some((owner, internal, _)) = self.find_var(scope, vname)
            {
                self.div_var_uses.push(DivVarUse {
                    key: (owner, internal),
                    shown: vname.clone(),
                    op,
                    line,
                    col: col.or_else(|| (side.col > 0).then_some(side.col)),
                });
            }
        }
    }

    pub(super) fn unify_arg_to_param(&mut self, arg_expr: &Expr, param: &Type, arg_ty: &Type) {
        if self.is_optional(arg_ty, Some(arg_expr)) {
            let inner = self.inner_type(arg_ty, arg_expr.line);
            self.unify_expr(arg_expr, param, &Type::Opt(Box::new(inner)));
            return;
        }
        match self.table.resolve(param) {
            Type::Opt(p_inner) => self.unify_expr(arg_expr, &p_inner, arg_ty),
            Type::Null => {
                let idx = self.table.fresh_index();
                self.table.rebind_optional(param, idx);
                self.unify_expr(arg_expr, &Type::Var(idx), arg_ty);
            }
            Type::Var(_)
                if self.previous.is_none()
                    || matches!(self.table.resolve(arg_ty), Type::Var(_)) =>
            {
                self.pending_args.push((
                    param.clone(),
                    arg_ty.clone(),
                    arg_expr.line,
                    (arg_expr.col > 0).then_some(arg_expr.col),
                ));
            }
            _ => self.unify_expr(arg_expr, param, arg_ty),
        }
    }

    /// Имя не обозначает переменную: объясняем, почему.
    fn unknown_var(&mut self, scope: &Scope, expr: &Expr, name: &str) -> Type {
        if name == "_" {
            return self.error_expr(
                expr,
                "«_» нельзя использовать как значение: оно служит только для пропуска",
            );
        }
        if self.function_key(scope, name).is_some()
            && matches!(
                name,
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
            )
        {
            return self.error_expr(
                expr,
                format!("«{name}» — функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        // встроенные константы-смещения
        if matches!(name, "DIRS4" | "DIRS8") {
            self.names.insert(expr.id, name.to_string());
            return Type::List(Box::new(Type::Tuple(vec![Type::Int, Type::Int])));
        }
        if matches!(name, "NORTH" | "EAST" | "SOUTH" | "WEST") {
            self.names.insert(expr.id, name.to_string());
            return Type::Tuple(vec![Type::Int, Type::Int]);
        }
        if matches!(name, "LEFT" | "RIGHT" | "FORWARD" | "BACK") {
            self.names.insert(expr.id, name.to_string());
            return Type::Int;
        }
        // имя ветви match, условия if/while, включения или цикла видно только внутри тела
        let scoped = self.previous.and_then(|p| {
            p.vars
                .keys()
                .find(|(s, n)| s == scope && n.contains('#') && n.split('#').next() == Some(name))
                .map(|(_, n)| (p, n.as_str()))
        });
        if let Some((p, internal)) = scoped {
            let origin = if p
                .match_stmt_vars
                .values()
                .any(|m| m.values().any(|v| v == internal))
                || p.match_expr_vars
                    .values()
                    .any(|m| m.values().any(|v| v == internal))
            {
                "ветви match"
            } else if p
                .cond_vars
                .values()
                .any(|vs| vs.iter().any(|v| v == internal))
            {
                "условию if/while"
            } else if p
                .comp_clauses
                .values()
                .any(|cs| cs.iter().any(|(vs, _)| vs.iter().any(|v| v == internal)))
            {
                "включению"
            } else if !p
                .loop_vars
                .values()
                .any(|vs| vs.iter().any(|v| v == internal))
                && p.do_local_names
                    .values()
                    .any(|vs| vs.iter().any(|v| v == name))
            {
                "блоку «do { ... }»"
            } else {
                "циклу for"
            };
            let message = format!("имя «{name}» принадлежит {origin}: снаружи оно не видно");
            return self.error_expr(expr, message);
        }
        let key = (scope.clone(), self.bind_key(scope, name));
        // переменная появится ниже по тексту: говорим «до присваивания», а не «неизвестное имя»
        let assigned_later = self.previous.is_some_and(|p| {
            p.vars.contains_key(&key)
                || p.vars.contains_key(&(Scope::Common, name.to_string()))
                    && matches!(scope, Scope::Part(_))
        });
        let assigned_in_function = matches!(scope, Scope::Fn { .. })
            && !is_lambda(scope)
            && self.fn_locals.get(scope).is_some_and(|l| l.contains(name));
        if assigned_in_function || assigned_later {
            let message = format!("переменная «{name}» используется до присваивания");
            return self.error_expr(expr, message);
        }
        if self.function_key(scope, name).is_some() {
            return self.error_expr(
                expr,
                format!("«{name}» — функция: для вызова нужны скобки, {name}(…)"),
            );
        }
        if let Scope::Fn { name: owner, .. } = scope
            && !is_lambda(scope)
        {
            // части задачи выводятся после функций: во втором проходе имена берутся из первого
            let in_part_now = self
                .vars
                .keys()
                .any(|(s, n)| matches!(s, Scope::Part(_)) && n == name);
            let in_part_before = self.previous.is_some_and(|p| {
                p.vars
                    .keys()
                    .any(|(s, n)| matches!(s, Scope::Part(_)) && n == name)
            });
            if in_part_now || in_part_before {
                let message = format!(
                    "функция «{owner}» не видит переменную «{name}» из части задачи: передайте её параметром"
                );
                return self.error_expr(expr, message);
            }
        }
        self.unknown_name(expr, scope, name)
    }

    fn call(
        &mut self,
        scope: &Scope,
        expr: &Expr,
        func: &Expr,
        args: &[Arg],
        state: &FlowState,
    ) -> Type {
        let ExprKind::Name(fname) = &func.kind else {
            // (x => x * 2)(3), p |> (a, b) => a + b, f(2)(3), fs[0](1): вызов выражения-функции
            let ty = if matches!(func.kind, ExprKind::Lambda { .. })
                && args.len() == 1
                && args[0].name.is_none()
                && let Some(in_ty) = self.pre_inferred.get(&args[0].value.id).cloned()
            {
                self.eval_func_arg_expr(scope, func, &[in_ty], state)
            } else {
                self.expr(scope, func, state)
            };
            if matches!(func.kind, ExprKind::Lambda { .. }) {
                self.stored_lambdas.remove(&func.id);
            }
            if self.unchecked(func, &ty) {
                return Type::Error;
            }
            return self.call_value(expr, func, &ty, args, scope, state);
        };
        let key = self.function_key(scope, fname);
        // переменная или параметр, в котором хранится функция-значение: f = x => x * 2; f(3)
        let stored = match self.find_var(scope, fname) {
            Some((_, _, ty)) => {
                if self.name_is_optional(scope, fname, state) && !state.nonnull.contains(fname) {
                    return self.error_expr(func, friendly(" или null"));
                }
                let resolved = match self.table.resolve_default(&ty) {
                    Type::Opt(inner) if state.nonnull.contains(fname) => *inner,
                    other => other,
                };
                match resolved {
                    Type::Func(..) | Type::Var(_) => true,
                    Type::Never => {
                        for arg in args {
                            self.expr(scope, &arg.value, state);
                        }
                        return Type::Never;
                    }
                    Type::Error => return Type::Error,
                    other => {
                        let what = name(&other);
                        return self.error_expr(
                            func,
                            format!("«{fname}» — это {what}, а не функция: вызвать его нельзя"),
                        );
                    }
                }
            }
            None => false,
        };
        if (key.is_some() || stored)
            && let Some(arg) = args.iter().find(|arg| arg.name.is_some())
        {
            return self.error_expr(
                &arg.value,
                "именованные аргументы допустимы только у встроенных функций",
            );
        }
        if stored {
            // сохранённая стрелочная функция видит внешние переменные: захваченные значения
            // «может отсутствовать» должны быть проверены в месте вызова
            self.check_stored_lambda_use(func.line, scope, fname, state);
            let ty = self.expr(scope, func, state);
            return self.call_value(expr, func, &ty, args, scope, state);
        }
        if let Some(key) = key {
            if self.building_const {
                return self.error_expr(
                    expr,
                    format!("в секции const нельзя вызывать пользовательскую функцию «{fname}»"),
                );
            }
            let callee = Scope::Fn {
                section: Self::owner_section(&key.0),
                name: key.1.clone(),
            };
            let caller = self.lambda_root(scope);
            if caller == Scope::Common {
                self.common_calls.insert(
                    expr.id,
                    (expr.line, callee, state.initialized_common.clone()),
                );
            } else if matches!(caller, Scope::Fn { .. }) {
                self.call_edges.insert((caller, callee));
            }
            let info = self.functions[&key].clone();
            if args.len() != info.params.len() {
                let word = match info.params.len() {
                    1 => "аргумент",
                    2..=4 => "аргумента",
                    _ => "аргументов",
                };
                return self.error_expr(
                    expr,
                    format!(
                        "функция «{fname}» принимает {} {word}, а передано {}",
                        info.params.len(),
                        args.len()
                    ),
                );
            }
            for (arg, param) in args.iter().zip(&info.params) {
                let ty = self.expr(scope, &arg.value, state);
                if let ExprKind::Name(arg_name) = &arg.value.kind {
                    self.check_stored_lambda_use(arg.value.line, scope, arg_name, state);
                }
                self.unify_arg_to_param(&arg.value, param, &ty);
            }
            // тип результата мог стать известен только в первом проходе (функция определена позже);
            // процедура (без return со значением) возвращает отсутствие значения
            let ret = match self.table.resolve(&info.ret) {
                Type::Var(_) => self
                    .previous
                    .and_then(|p| p.functions.get(&key))
                    .map(|f| f.ret.clone())
                    // тип-заглушка ошибки первого прохода не переносится
                    .filter(|ret| !matches!(ret, Type::Var(_) | Type::Error))
                    .unwrap_or(info.ret.clone()),
                known => known,
            };
            let info = FnInfo { ret, ..info };
            let may_return_null = info.may_return_null
                || self
                    .previous
                    .is_some_and(|p| p.functions.get(&key).is_some_and(|f| f.may_return_null));
            if may_return_null && !matches!(info.ret, Type::Opt(_)) {
                return Type::Opt(Box::new(info.ret));
            }
            return info.ret;
        }

        if matches!(
            fname.as_str(),
            "print" | "dbg" | "str" | "int" | "float" | "abs" | "fail" | "len" | "reversed"
        ) && !self.check_named(fname, args, &[])
        {
            return Type::Error;
        }
        let one = |this: &mut Self| -> Type {
            match args.len() {
                1 => this.expr(scope, &args[0].value, state),
                _ => this.error_expr(expr, format!("«{fname}» принимает один аргумент")),
            }
        };
        // аргумент, который превращается в текст
        let one_text = |this: &mut Self| -> Type {
            match args.len() {
                1 => this.text_argument(scope, &args[0].value, state),
                _ => this.error_expr(expr, format!("«{fname}» принимает один аргумент")),
            }
        };
        match fname.as_str() {
            "print" => {
                for arg in args {
                    self.text_argument(scope, &arg.value, state);
                }
                Type::Unit
            }
            "dbg" => {
                if args.is_empty() {
                    return self.error_expr(expr, "«dbg» требует хотя бы один аргумент");
                }
                if args.len() == 1 {
                    let val_ty = self.text_argument(scope, &args[0].value, state);
                    if self.resolved(&val_ty, Some(&args[0].value)) == Type::Unit {
                        return self.error_expr(
                            &args[0].value,
                            "нельзя передать отсутствие значения в dbg",
                        );
                    }
                    val_ty
                } else {
                    let mut any_never = false;
                    for arg in args {
                        let arg_ty = self.text_argument(scope, &arg.value, state);
                        let res = self.resolved(&arg_ty, Some(&arg.value));
                        if res == Type::Unit {
                            return self.error_expr(
                                &arg.value,
                                "нельзя передать отсутствие значения в dbg",
                            );
                        }
                        if res == Type::Never {
                            any_never = true;
                        }
                    }
                    if any_never { Type::Never } else { Type::Str }
                }
            }
            "tap" => {
                if !self.arity(expr.line, "tap", args, 2..=2, &[]) {
                    return Type::Error;
                }
                let (val_expr, val_ty) = self.arg(scope, args, 0, state);
                if self.resolved(&val_ty, Some(&val_expr)) == Type::Unit {
                    return self.error_expr(&val_expr, "нельзя передать отсутствие значения в tap");
                }
                let cb_ret = self.table.fresh();
                self.func_arg(scope, &args[1].value, vec![val_ty.clone()], cb_ret, state);
                val_ty
            }
            "input" => {
                if self.arity(expr.line, "input", args, 0..=2, &[]) {
                    match args.len() {
                        0 => {}
                        1 => {
                            let (arg_expr, arg_ty) = self.arg(scope, args, 0, state);
                            if !self.unchecked(&arg_expr, &arg_ty) {
                                match self.resolved_fresh(arg_expr.line, &arg_ty, Some(&arg_expr)) {
                                    Type::Int => self.expect_int(arg_expr.line, &arg_expr, &arg_ty),
                                    Type::Str => self.expect_str(arg_expr.line, &arg_expr, &arg_ty),
                                    Type::Var(_) | Type::Never | Type::Error => {}
                                    other => {
                                        self.error(
                                            arg_expr.line,
                                            format!(
                                                "input(…) ожидает год (целое число) или путь к файлу (строку), а это {}",
                                                self.type_name(&other)
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                        2 => {
                            let (year_expr, year_ty) = self.arg(scope, args, 0, state);
                            self.expect_int(year_expr.line, &year_expr, &year_ty);
                            let (file_expr, file_ty) = self.arg(scope, args, 1, state);
                            self.expect_str(file_expr.line, &file_expr, &file_ty);
                        }
                        _ => unreachable!(),
                    }
                }
                Type::Str
            }
            "abs" => {
                let ty = one(self);
                match args.first() {
                    // список: модуль каждого элемента
                    Some(arg) => {
                        if self.unchecked(&arg.value, &ty) {
                            Type::Error
                        } else {
                            match self.resolved_fresh(expr.line, &ty, Some(&arg.value)) {
                                Type::Never => Type::Never,
                                Type::List(item) | Type::Set(item) => {
                                    if self.numeric_element(arg.value.line, &item) {
                                        self.need_element(expr.line, &item, fname);
                                        ty
                                    } else {
                                        Type::Error
                                    }
                                }
                                _ if !self.numeric(&arg.value, &ty) => Type::Error,
                                _ => ty,
                            }
                        }
                    }
                    None => ty,
                }
            }
            "min" | "max" => {
                if !self.check_named(fname, args, &["key"]) {
                    return Type::Error;
                }
                if args.is_empty() {
                    return self.error(
                        expr.line,
                        format!("«{fname}» нуждается хотя бы в одном аргументе"),
                    );
                }
                // min(xs, key=f): элемент с наименьшим ключом
                if let Some(key_arg) = args.iter().find(|arg| arg.name.as_deref() == Some("key")) {
                    if !self.arity(expr.line, fname, args, 1..=1, &["key"]) {
                        return Type::Error;
                    }
                    let (list_expr, ty) = self.arg(scope, args, 0, state);
                    let item = self.seq_element(expr.line, fname, &list_expr, &ty);
                    let key_type = self.table.fresh();
                    if let Some(item) = item {
                        self.func_arg(
                            scope,
                            &key_arg.value,
                            vec![item.clone()],
                            key_type.clone(),
                            state,
                        );
                        self.cmp_sites.push((key_arg.value.line, key_type));
                        return item;
                    }
                    return Type::Error;
                }
                let kinds: Vec<Type> = args
                    .iter()
                    .map(|arg| self.expr(scope, &arg.value, state))
                    .collect();
                // один аргумент — список или множество: минимум или максимум его элементов
                if let ([arg], [ty]) = (args, kinds.as_slice()) {
                    if self.unchecked(&arg.value, ty) {
                        return Type::Error;
                    }
                    match self.resolved_fresh(expr.line, ty, Some(&arg.value)) {
                        Type::Never => return Type::Never,
                        Type::List(item) | Type::Set(item) => {
                            self.need_element(expr.line, &item, fname);
                            self.cmp_sites.push((expr.line, (*item).clone()));
                            return *item;
                        }
                        Type::Error => return Type::Error,
                        _ => {}
                    }
                }
                // список/множество и число: минимум или максимум каждого элемента с числом
                if let [left, right] = kinds.as_slice() {
                    let left_kind = self.resolved_fresh(expr.line, left, Some(&args[0].value));
                    let right_kind = self.resolved_fresh(expr.line, right, Some(&args[1].value));
                    if left_kind == Type::Never || right_kind == Type::Never {
                        return Type::Never;
                    }
                    let numeric = |t: &Type| matches!(t, Type::Int | Type::Float | Type::Var(_));
                    let pair = match (&left_kind, &right_kind) {
                        (Type::List(item), other) if numeric(other) => {
                            Some((item.clone(), 0, false))
                        }
                        (other, Type::List(item)) if numeric(other) => {
                            Some((item.clone(), 1, false))
                        }
                        (Type::Set(item), other) if numeric(other) => Some((item.clone(), 0, true)),
                        (other, Type::Set(item)) if numeric(other) => Some((item.clone(), 1, true)),
                        _ => None,
                    };
                    if pair.is_none()
                        && !matches!(left_kind, Type::Error)
                        && !matches!(right_kind, Type::Error)
                        && (matches!(left_kind, Type::List(_) | Type::Set(_))
                            || matches!(right_kind, Type::List(_) | Type::Set(_)))
                    {
                        let what =
                            self.type_name(if matches!(left_kind, Type::List(_) | Type::Set(_)) {
                                right
                            } else {
                                left
                            });
                        return self.error(
                            expr.line,
                            format!(
                                "«{fname}» со списком принимает вторым аргументом число, а здесь {what}"
                            ),
                        );
                    }
                    if let Some((item, list_at, is_set)) = pair {
                        if self.unchecked(&args[0].value, left)
                            || self.unchecked(&args[1].value, right)
                        {
                            return Type::Error;
                        }
                        let line = args[list_at].value.line;
                        if !self.numeric_element(line, &item) {
                            return Type::Error;
                        }
                        let scalar = if list_at == 0 { right } else { left };
                        self.unify(line, &item, scalar);
                        if is_set {
                            self.key_sites.push((line, (*item).clone()));
                            return Type::Set(item);
                        }
                        return Type::List(item);
                    }
                }
                let mut first = None;
                for (arg, ty) in args.iter().zip(&kinds) {
                    if !self.numeric(&arg.value, ty) {
                        continue;
                    }
                    if let Some(previous) = &first {
                        self.unify(arg.value.line, previous, ty);
                    } else {
                        first = Some(ty.clone());
                    }
                }
                first.unwrap_or_else(|| self.table.fresh())
            }
            "str" => {
                one_text(self);
                Type::Str
            }
            "int" => {
                one(self);
                Type::Int
            }
            "float" => {
                one(self);
                Type::Float
            }
            "fail" => {
                if self.arity(expr.line, "fail", args, 1..=1, &[]) {
                    let (arg_expr, ty) = self.arg(scope, args, 0, state);
                    self.expect_str(arg_expr.line, &arg_expr, &ty);
                }
                Type::Never
            }
            "range" => self.error_expr(expr, "range используется только в заголовке цикла for"),
            other => {
                if let Some(ty) = self.collection_builtin(scope, expr, other, args, state) {
                    return ty;
                }
                // функция есть, но в другой части задачи
                let caller = Self::section_scope(scope);
                let elsewhere = self
                    .functions
                    .keys()
                    .find(|(s, n)| *n == other && matches!(s, Scope::Part(_)) && *s != caller);
                if let Some((Scope::Part(where_), _)) = elsewhere {
                    let here = match caller {
                        Scope::Part(kind) => section_name(kind),
                        _ => "common",
                    };
                    let message = format!(
                        "функция «{other}» определена в {} и не видна в {here}",
                        section_name(*where_)
                    );
                    return self.error_expr(func, message);
                }
                let hint = self
                    .closest_name(scope, other)
                    .map(|candidate| format!("; может, «{candidate}»?"))
                    .unwrap_or_default();
                self.error_expr(func, format!("неизвестная функция «{other}»{hint}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;

    fn analyze_src(text: &str) -> Result<Analysis, Vec<CompileError>> {
        let tokens = lex(text).expect("лексика без ошибок");
        let program = parse(&tokens).expect("разбор без синтаксических ошибок");
        analyze(&program)
    }

    /// Строки и тексты сообщений — в порядке следования.
    fn messages(text: &str) -> Vec<(u32, String)> {
        analyze_src(text)
            .expect_err("ожидалась ошибка компиляции")
            .into_iter()
            .map(|e| (e.line, e.message))
            .collect()
    }

    /// Функция, определённая в part1.
    fn f<'a>(analysis: &'a Analysis, name: &str) -> &'a FnInfo {
        &analysis.functions[&(Scope::Part(SectionKind::Part1), name.to_string())]
    }

    fn var(analysis: &Analysis, scope: Scope, name: &str) -> Type {
        analysis.vars[&(scope, name.to_string())].clone()
    }

    fn opt(ty: Type) -> Type {
        Type::Opt(Box::new(ty))
    }

    #[test]
    fn scalars_are_inferred() {
        let text = "part1:\n    n = 5\n    x = n * 2 + 1\n    name = \"ab\" + \"c\"\n    flag = n > 3 and not (x == 0)\n    text = str(x) + name\n    print(text)\n    print(flag)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "n"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "x"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "name"), Type::Str);
        assert_eq!(var(&analysis, scope.clone(), "flag"), Type::Bool);
        assert_eq!(var(&analysis, scope, "text"), Type::Str);
    }

    #[test]
    fn integer_literal_becomes_float() {
        let text = "part1:\n    n = 5\n    y = n * 1.5\n    print(y)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "n"), Type::Float);
        assert_eq!(var(&analysis, scope, "y"), Type::Float);
    }

    #[test]
    fn mismatched_types() {
        assert_eq!(
            messages("part1:\n    x = 1\n    x = \"a\"\n"),
            // сообщение называет переменную и место, где она получила тип
            vec![(
                3,
                "«x» здесь используется как строка, но в строке 2 это целое число".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    x = \"abc\"\n    y = x + 1\n"),
            vec![(
                3,
                "«x» здесь используется как целое число, но в строке 2 это строка".to_string()
            )]
        );
    }

    #[test]
    fn condition_types() {
        assert_eq!(
            messages("part1:\n    if print(1):\n        pass\n"),
            vec![(
                2,
                "в условии ожидалось логическое значение, а получено отсутствие значения"
                    .to_string()
            )]
        );
        // истинность числа и строки разрешена
        assert!(
            analyze_src("part1:\n    if \"abc\":\n        pass\n    if 5:\n        pass\n").is_ok()
        );
    }

    #[test]
    fn a_variable_must_be_assigned_before_use() {
        assert_eq!(
            messages("part1:\n    print(a)\n    a = 1\n"),
            vec![(2, "переменная «a» используется до присваивания".to_string())]
        );
        assert_eq!(
            messages("part1:\n    total = 0\n    print(tota1)\n"),
            vec![(3, "неизвестное имя «tota1»; может, «total»?".to_string())]
        );
        assert_eq!(
            messages("part1:\n    print(zzz)\n"),
            vec![(2, "неизвестное имя «zzz»".to_string())]
        );
        assert_eq!(
            messages("part1:\n    x = 1\n    if x > 0:\n        best = 1\n    print(best)\n"),
            vec![(
                5,
                "переменная «best» может быть не задана в этом месте".to_string()
            )]
        );
        let both = "part1:\n    x = 1\n    if x > 0:\n        best = 1\n    else:\n        best = 2\n    print(best)\n";
        assert!(analyze_src(both).is_ok());
        assert_eq!(
            messages("part1:\n    for i in range(3):\n        best = i\n    print(best)\n"),
            vec![(
                4,
                "переменная «best» может быть не задана в этом месте".to_string()
            )]
        );
        assert!(
            analyze_src(
                "part1:\n    best = 0\n    for i in range(3):\n        best = i\n    print(best)\n"
            )
            .is_ok()
        );
        assert_eq!(
            messages("part1:\n    for i in range(3):\n        pass\n    print(i)\n"),
            vec![(
                4,
                "имя «i» принадлежит циклу for: снаружи оно не видно".to_string()
            )]
        );
    }

    const MAYBE_NULL: &str =
        "значение может оказаться null: проверьте его на null до использования";

    #[test]
    fn null_is_checked_by_flow() {
        let scope = Scope::Part(SectionKind::Part1);
        let assigned_in_branch =
            "part1:\n    x = null\n    if x == null:\n        x = 0\n    print(x + 1)\n";
        let analysis = analyze_src(assigned_in_branch).expect("без ошибок");
        assert_eq!(var(&analysis, scope.clone(), "x"), opt(Type::Int));

        assert_eq!(
            messages("part1:\n    x = null\n    print(x + 1)\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
        assert!(
            analyze_src("part1:\n    x = null\n    if x != null:\n        print(x + 1)\n").is_ok()
        );
        assert!(analyze_src("part1:\n    x = null\n    if x:\n        print(x + 1)\n").is_ok());
    }

    /// Функция, определённая ниже по тексту, возвращает null: первый проход об этом ещё не знает.
    const FIND_LATER: &str = "part1:\n    x = find(5)\n    print(x * 2)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";

    #[test]
    fn a_later_function_may_return_null() {
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(messages(FIND_LATER), vec![(3, MAYBE_NULL.to_string())]);

        let checked = "part1:\n    x = find(5)\n    if x == null:\n        print(\"нет\")\n    else:\n        print(x * 2)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        let analysis = analyze_src(checked).expect("без ошибок");
        assert_eq!(var(&analysis, scope, "x"), opt(Type::Int));
        // тип результата — тип возвращаемого значения, а признак «может вернуть null» хранится рядом
        assert_eq!(f(&analysis, "find").ret, Type::Int);
        assert!(f(&analysis, "find").may_return_null);
    }

    #[test]
    fn a_loop_condition_checks_null_for_its_body() {
        let text = "part1:\n    q = find(3)\n    while q != null:\n        print(q + 1)\n        q = find(q - 1)\n    print(q)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));

        // после цикла q снова может быть null: только печать
        let text = "part1:\n    q = find(3)\n    while q != null:\n        q = find(q - 1)\n    print(q + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(text), vec![(5, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn an_unchecked_value_does_not_pollute_other_types() {
        // непроверенное значение уходит в функцию: её параметр не должен стать «может отсутствовать»
        let text = "part1:\n    q = find(3)\n    print(find(q - 1))\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        let errors = analyze_src(text).expect_err("есть ошибки");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].line, 3);
        assert_eq!(errors[0].message, MAYBE_NULL);
        let analysis = analyze_src("part1:\n    q = find(3)\n    if q != null:\n        print(find(q - 1))\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n").expect("без ошибок");
        assert_eq!(f(&analysis, "find").params, vec![Type::Int]);
    }

    #[test]
    fn comparing_an_unchecked_value_is_an_error() {
        let text = "part1:\n    q = null\n    if q == null:\n        q = 3\n    if q > 0:\n        print(q)\n    r = null\n    while r > 0:\n        r = r - 1\n";
        assert_eq!(
            messages(text),
            vec![(8, MAYBE_NULL.to_string()), (9, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn a_recursive_search_that_returns_null() {
        let text = "part1:\n    x = f(3)\n    if x != null:\n        print(x)\n    fn f(v):\n        if v <= 0:\n            return null\n        if v == 2:\n            return v * 10\n        return f(v - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(
            var(&analysis, Scope::Part(SectionKind::Part1), "x"),
            opt(Type::Int)
        );
        assert_eq!(f(&analysis, "f").ret, Type::Int);
        assert!(f(&analysis, "f").may_return_null);
    }

    #[test]
    fn mutually_recursive_search_with_null() {
        let text = "part1:\n    print(a(4))\n    fn a(v):\n        if v <= 0:\n            return null\n        if v == 2:\n            return v\n        return b(v - 1)\n    fn b(v):\n        return a(v - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(f(&analysis, "a").ret, Type::Int);
        assert!(f(&analysis, "a").may_return_null);
        assert!(f(&analysis, "b").may_return_null);
    }

    #[test]
    fn a_function_that_only_returns_null_gets_a_clear_message() {
        let text = "part1:\n    print(f(3))\n    fn f(v):\n        if v <= 0:\n            return null\n        return f(v - 1)\n";
        assert_eq!(
            messages(text),
            vec![(
                3,
                "не удалось вывести тип результата функции «f»: она возвращает только null"
                    .to_string()
            )]
        );
    }

    #[test]
    fn a_checked_value_gets_its_type_later() {
        // тип best выясняется только в конце тела цикла (best = i), а используется после проверки раньше
        let text = "part1:\n    best = null\n    for i in range(3):\n        if best != null:\n            prev = best\n            d = prev\n            print(d)\n        best = i\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        assert_eq!(var(&analysis, scope.clone(), "best"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "prev"), Type::Int);
        assert_eq!(var(&analysis, scope, "d"), Type::Int);
    }

    #[test]
    fn string_operations() {
        let message = "для строк определены сложение, сцепка (++), повтор (* n) и сравнение";
        assert_eq!(
            messages("part1:\n    a = \"ab\" - \"cd\"\n"),
            vec![(2, message.to_string())]
        );
        assert_eq!(
            messages("part1:\n    a = \"ab\" % 2\n"),
            vec![(2, message.to_string())]
        );
        assert_eq!(
            messages("part1:\n    a = \"ab\" * \"cd\"\n"),
            vec![(
                2,
                "строку можно умножить только на целое число повторов".to_string()
            )]
        );
        // повтор и сцепка дают строку
        let text = "part1:\n    a = \"ab\" * 2\n    b = \"ab\" ++ \"cd\"\n    c = (\"a\" * 3) + b\n    print(a + c)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        let scope = Scope::Part(SectionKind::Part1);
        for name in ["a", "b", "c"] {
            assert_eq!(var(&analysis, scope.clone(), name), Type::Str);
        }
    }

    #[test]
    fn early_return_removes_the_need_to_check() {
        let text = "part1:\n    x = null\n    if x == null:\n        print(\"нет\")\n        return\n    print(x + 1)\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));
    }

    #[test]
    fn functions() {
        let text = "part1:\n    print(twice(21))\n    print(fact(5))\n    fn twice(x):\n        return x * 2\n    fn fact(n):\n        if n <= 1:\n            return 1\n        return n * fact(n - 1)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(f(&analysis, "twice").params, vec![Type::Int]);
        assert_eq!(f(&analysis, "twice").ret, Type::Int);
        assert_eq!(f(&analysis, "fact").ret, Type::Int);

        assert_eq!(
            messages("part1:\n    fn add(a, b):\n        return a + b\n    print(add(1))\n"),
            vec![(
                4,
                "функция «add» принимает 2 аргумента, а передано 1".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    print(f())\n    fn f(x):\n        return x\n"),
            vec![(
                2,
                "функция «f» принимает 1 аргумент, а передано 0".to_string()
            )]
        );
        assert_eq!(
            messages("part1:\n    fn f(x):\n        return x\n    pass\n"),
            vec![(
                2,
                "не удалось вывести типы аргументов функции «f»: она ни разу не вызвана"
                    .to_string()
            )]
        );
        // процедура возвращает отсутствие значения: в арифметике его использовать нельзя
        assert_eq!(
            messages("part1:\n    x = f(1) + 1\n    fn f(x):\n        print(x)\n"),
            vec![(
                2,
                "ожидалось число, а получено отсутствие значения".to_string()
            )]
        );
        assert!(analyze_src("part1:\n    f(1)\n    fn f(x):\n        print(x)\n").is_ok());
        assert_eq!(
            messages("part1:\n    fn f():\n        return 1\n    print(f)\n"),
            vec![(
                4,
                "«f» — функция: для вызова нужны скобки, f(…)".to_string()
            )]
        );
        assert_eq!(
            messages(
                "part1:\n    fn f():\n        fn g():\n            return 1\n        return 2\n"
            ),
            vec![(
                3,
                "функция определяется только на верхнем уровне секции".to_string()
            )]
        );
    }

    #[test]
    fn function_sees_common_but_not_part_variables() {
        let text =
            "common:\n    k = 3\n\npart1:\n    print(f(1))\n    fn f(x):\n        return x + k\n";
        assert!(analyze_src(text).is_ok(), "{:?}", messages(text));

        // присваивание внутри функции делает имя локальным, общая переменная не меняется
        let local = "common:\n    k = 3\n\npart1:\n    print(f())\n    fn f():\n        k = 5\n        return k\n";
        assert!(analyze_src(local).is_ok(), "{:?}", messages(local));

        let text = "common:\n    k = 3\n\npart1:\n    fn g():\n        print(k)\n        k = 5\n        return k\n    print(g())\n";
        assert_eq!(
            messages(text),
            vec![(6, "переменная «k» используется до присваивания".to_string())]
        );

        let text = "part1:\n    n = 1\n    print(f())\n    fn f():\n        return n\n";
        assert_eq!(
            messages(text),
            vec![(
                5,
                "функция «f» не видит переменную «n» из части задачи: передайте её параметром"
                    .to_string()
            )]
        );
    }

    #[test]
    fn an_unchecked_argument_makes_the_parameter_optional() {
        // спецификация, раздел 6: передачу в другую функцию разрешает без проверки;
        // параметр становится «может отсутствовать», и использовать его без проверки уже нельзя
        let text = "part1:\n    x = null\n    if x == null:\n        pass\n    print(twice(x))\n    fn twice(v):\n        return v * 2\n";
        assert_eq!(messages(text), vec![(7, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn functions_are_visible_in_their_section_and_from_common() {
        // функция из part1 не видна в part2
        assert_eq!(
            messages(
                "part1:\n    fn helper(x):\n        return x * 2\n\npart2:\n    print(helper(3))\n"
            ),
            vec![(
                6,
                "функция «helper» определена в part1 и не видна в part2".to_string()
            )]
        );
        // одноимённые функции в разных секциях — разные функции
        let text = "part1:\n    print(f(1))\n    fn f(x):\n        return x + 1\n\npart2:\n    print(f(1))\n    fn f(x):\n        return x + 2\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(analysis.functions.len(), 2);
        // функция из common видна из части и из другой функции части
        assert!(analyze_src("common:\n    fn twice(x):\n        return x * 2\n\npart1:\n    print(triple(2))\n    fn triple(x):\n        return twice(x) + twice(x) / 2\n").is_ok());
        // функция из part не видна из common
        assert_eq!(
            messages("common:\n    print(g(1))\n\npart1:\n    fn g(x):\n        return x\n"),
            vec![(
                2,
                "функция «g» определена в part1 и не видна в common".to_string()
            )]
        );
    }

    #[test]
    fn sections_are_validated() {
        assert_eq!(
            messages("common:\n    pass\n"),
            vec![(1, "нужна хотя бы одна секция part1 или part2".to_string())]
        );
        assert_eq!(
            messages("part1:\n    pass\npart2:\n    pass\ncommon:\n    pass\n"),
            vec![(1, "секция common должна стоять первой".to_string())]
        );
        assert_eq!(
            messages("part1:\n    pass\npart1:\n    pass\n"),
            vec![(1, "секция part1 повторяется".to_string())]
        );
    }

    #[test]
    fn parts_get_copies_of_common_variables() {
        let text =
            "common:\n    n = 1\n\npart1:\n    n = 2\n    print(n)\n\npart2:\n    print(n)\n";
        let analysis = analyze_src(text).expect("без ошибок");
        assert_eq!(
            var(&analysis, Scope::Part(SectionKind::Part1), "n"),
            Type::Int
        );
        assert_eq!(var(&analysis, Scope::Common, "n"), Type::Int);
        assert_eq!(
            messages("common:\n    n = 1\n\npart2:\n    n = \"a\"\n"),
            vec![(
                5,
                "«n» здесь используется как строка, но в строке 2 это целое число".to_string()
            )]
        );
    }

    #[test]
    fn small_rules() {
        assert_eq!(
            messages("part1:\n    break\n"),
            vec![(2, "«break» может стоять только внутри цикла".to_string())]
        );
        assert_eq!(
            messages("part1:\n    return 1\n"),
            vec![(
                2,
                "return со значением допустим только внутри функции".to_string()
            )]
        );
    }

    #[test]
    fn common_section_flow_and_return() {
        // переменная, заданная только в условной ветке common, может быть не задана в части и функции
        assert_eq!(
            messages("common:\n    if false:\n        answer = 42\n\npart1:\n    print(answer)\n"),
            vec![(
                6,
                "переменная «answer» может быть не задана в этом месте".to_string()
            )]
        );
        assert_eq!(
            messages(
                "common:\n    if false:\n        answer = 42\n\npart1:\n    fn f():\n        return answer\n    print(f())\n"
            ),
            vec![(
                7,
                "переменная «answer» может быть не задана в этом месте".to_string()
            )]
        );
        // проверенная к концу common опциональная переменная проверена на входе в part1,
        // но не внутри функции (часть могла записать null до вызова)
        let ok_in_part =
            "common:\n    x = null\n    if x == null:\n        x = 1\n\npart1:\n    print(x + 1)\n";
        assert!(
            analyze_src(ok_in_part).is_ok(),
            "{:?}",
            messages(ok_in_part)
        );
        assert_eq!(
            messages(
                "common:\n    x = null\n    if x == null:\n        x = 1\n\npart1:\n    fn f():\n        return x + 1\n    print(f())\n"
            ),
            vec![(8, MAYBE_NULL.to_string())]
        );
        // return (в том числе без значения) запрещён в самой секции common, но разрешён в её функциях
        let common_return = "return допустим только внутри функции или части задачи (part1, part2)";
        assert_eq!(
            messages("common:\n    return\n\npart1:\n    pass\n"),
            vec![(2, common_return.to_string())]
        );
        assert_eq!(
            messages("common:\n    return 1\n\npart1:\n    pass\n"),
            vec![(2, common_return.to_string())]
        );
        assert!(
            analyze_src("common:\n    fn f():\n        return 1\n\npart1:\n    print(f())\n")
                .is_ok()
        );
    }

    #[test]
    fn while_break_does_not_apply_else_facts() {
        // выход по break из `while p == null` не доказывает, что p != null
        let text = "part1:\n    p = find(0)\n    while p == null:\n        break\n    print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(text), vec![(5, MAYBE_NULL.to_string())]);

        let grid_text = "part1:\n    g = Grid(\"ab\")\n    p = g.find(\"Z\")\n    while p == null:\n        break\n    print(p[0])\n";
        assert_eq!(messages(grid_text), vec![(6, MAYBE_NULL.to_string())]);

        // нормальный выход из `while p == null` (без break) по-прежнему доказывает p != null
        let normal = "part1:\n    p = null\n    i = 0\n    while p == null:\n        p = find(i)\n        i += 1\n    print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(normal).is_ok(), "{:?}", messages(normal));

        // `while true` с break по-прежнему передаёт факты из break
        let endless = "part1:\n    while true:\n        q = find(1)\n        if q != null:\n            break\n    print(q + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert!(analyze_src(endless).is_ok(), "{:?}", messages(endless));

        // `while` с обнулением перед break: внутри тела до break p проверено, после цикла — нет
        let break_null = "part1:\n    p = find(1)\n    if p != null:\n        while p > 0:\n            print(p + 1)\n            p = null\n            break\n        print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(break_null), vec![(8, MAYBE_NULL.to_string())]);
    }

    #[test]
    fn continue_updates_loop_fixed_point() {
        // `for` с `p = null; continue` теряет проверку p на следующей итерации
        let for_cont = "part1:\n    p = find(1)\n    if p != null:\n        for i in range(2):\n            print(p + 1)\n            if i == 0:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(for_cont), vec![(5, MAYBE_NULL.to_string())]);

        // и после цикла `for` p тоже может оказаться null
        let for_cont_after = "part1:\n    p = find(1)\n    if p != null:\n        for i in range(2):\n            if i == 0:\n                p = null\n                continue\n        print(p + 1)\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(for_cont_after), vec![(8, MAYBE_NULL.to_string())]);

        // `while` с `p = null; continue` теряет проверку p на следующей итерации и в условии
        let while_cont = "part1:\n    p = find(1)\n    i = 0\n    if p != null:\n        while i < 2:\n            print(p + 1)\n            i += 1\n            if i == 1:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(messages(while_cont), vec![(6, MAYBE_NULL.to_string())]);

        let while_cont_cond = "part1:\n    p = find(1)\n    if p != null:\n        while p > 0:\n            if p == 1:\n                p = null\n                continue\n    fn find(i):\n        if i > 0:\n            return i\n        return null\n";
        assert_eq!(
            messages(while_cont_cond),
            vec![(4, MAYBE_NULL.to_string()), (5, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn if_exp_with_null_and_optional_branches() {
        let scope = Scope::Part(SectionKind::Part1);
        let text = concat!(
            "part1:\n",
            "    x = 10\n",
            "    p = 1 if true else null\n",
            "    q = null if false else \"ok\"\n",
            "    r = \"ok\" if true else null\n",
            "    s = x if true else null\n",
            "    t = find(1) if true else 0\n",
            "    u = find(1) if true else null\n",
            "    print(x + 1, p, q, r, s, t, u)\n",
            "    fn find(i):\n",
            "        if i > 0:\n",
            "            return i\n",
            "        return null\n",
        );
        let analysis = analyze_src(text).expect("без ошибок");
        // исходная переменная `x` не становится опциональной от `x if true else null`
        assert_eq!(var(&analysis, scope.clone(), "x"), Type::Int);
        assert_eq!(var(&analysis, scope.clone(), "p"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "q"), opt(Type::Str));
        assert_eq!(var(&analysis, scope.clone(), "r"), opt(Type::Str));
        assert_eq!(var(&analysis, scope.clone(), "s"), opt(Type::Int));
        assert_eq!(var(&analysis, scope.clone(), "t"), opt(Type::Int));
        assert_eq!(var(&analysis, scope, "u"), opt(Type::Int));

        // результат условного выражения с null требует проверки перед использованием
        assert_eq!(
            messages("part1:\n    p = 1 if true else null\n    print(p + 1)\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
        assert_eq!(
            messages("part1:\n    q = null if false else \"ok\"\n    print(q + \"!\")\n"),
            vec![(3, MAYBE_NULL.to_string())]
        );
    }

    #[test]
    fn b7_warns_when_int_lit_var_becomes_float_and_is_divided() {
        // n из целого литерала становится Float из-за `n * 0.5`, поэтому `n / 2` выполняет дробное деление.
        let src = "part1:\n    n = 7\n    print(n / 2)\n    print(n * 0.5)\n";
        let analysis = analyze_src(src).expect("предупреждение Б7 нефатально");
        assert_eq!(
            analysis.warnings.len(),
            1,
            "warnings: {:?}",
            analysis.warnings
        );
        assert_eq!(analysis.warnings[0].line, 3);
        assert!(
            analysis.warnings[0]
                .message
                .contains("переменная «n» выведена как Float во всей секции")
                && analysis.warnings[0].message.contains("float(n)"),
            "текст предупреждения: {}",
            analysis.warnings[0].message
        );

        // С `%` тоже выдаётся предупреждение.
        let mod_src = "part1:\n    n = 7\n    print(n % 2)\n    print(n * 0.5)\n";
        let mod_analysis = analyze_src(mod_src).expect("нефатально");
        assert_eq!(mod_analysis.warnings.len(), 1);
        assert!(mod_analysis.warnings[0].message.contains("«%»"));

        // Идиома `float(n) * 0.5` оставляет `n` целым — предупреждений нет.
        let clean = "part1:\n    n = 7\n    print(n / 2)\n    print(float(n) * 0.5)\n";
        assert!(analyze_src(clean).unwrap().warnings.is_empty());

        // Явный дробный литерал или явный дробный делитель — предупреждений нет.
        let explicit_var = "part1:\n    n = 7.0\n    print(n / 2)\n";
        assert!(analyze_src(explicit_var).unwrap().warnings.is_empty());

        let explicit_div = "part1:\n    n = 7\n    print(n / 2.0)\n    print(n * 0.5)\n";
        assert!(analyze_src(explicit_div).unwrap().warnings.is_empty());

        // Общая переменная из common также предупреждается.
        let common_src = "common:\n    n = 7\npart1:\n    print(n / 2)\n    print(n * 0.5)\n";
        let common_analysis = analyze_src(common_src).expect("нефатально");
        assert_eq!(common_analysis.warnings.len(), 1);
        assert_eq!(common_analysis.warnings[0].line, 4);
    }

    #[test]
    fn p3_diagnostics_single_error_col_and_no_duplicate_unresolved() {
        // NEW-C8: abs(["a"]) выдаёт ровно одну ошибку, а не дубль.
        let abs_errs = analyze_src("part1:\n    print(abs([\"a\"]))\n").unwrap_err();
        assert_eq!(abs_errs.len(), 1, "ошибки: {abs_errs:?}");

        // P3: неизвестная функция сохраняет колонку вызова.
        let unk_errs = analyze_src("part1:\n    print(sroted([1, 2]))\n").unwrap_err();
        assert_eq!(unk_errs.len(), 1);
        assert_eq!(unk_errs[0].line, 2);
        assert_eq!(unk_errs[0].col, Some(11));

        // P3: невыведенный параметр лямбды не дублируется.
        let lam_errs = analyze_src("part1:\n    f = x => x\n").unwrap_err();
        assert_eq!(lam_errs.len(), 1, "ошибки: {lam_errs:?}");
    }
}
