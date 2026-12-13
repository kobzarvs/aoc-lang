//! In-browser AST evaluator for `aoclang`, guided by `aoclang_core::infer::Analysis`.
// `OrdValue::cmp` deliberately orders `Closure` by immutable `expr_id` and ignores its `RefCell`
// capture environment (closures are also never valid map/set keys after typechecking).
#![allow(clippy::mutable_key_type)]

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use aoclang_core::ast::*;
use aoclang_core::infer::{Analysis, ParamMode, ROOT_MODULE_ID, ResolvedRef, Scope};
use aoclang_core::module_graph::LoadedModule;
use aoclang_core::template::TemplatePart;
use aoclang_core::types::{Type, TypeId};
use aoclang_core::{CompileOptions, CompileProfile, OverflowPolicy};

use crate::geom::GeomValue;
use crate::rect::{
    RectIndex, count_in_rect_point, count_in_rect_values_list, count_in_rect_values_set,
    in_rect_point, in_rect_values_list, in_rect_values_set,
};
use crate::stdlib;
use crate::template::{parse_template_value, scan_template_values};
use crate::value::{
    Closure, DIRS4, DIRS8, EvalError, EvalResult, Grid, MAX_CALL_DEPTH, MAX_PART_ALLOC_BYTES,
    OrdValue, SharedEnv, SizedIntKind, SizedIntVal, Value, check_single_alloc, pair_val,
    push_char_bounded, push_str_bounded,
};

const DEFAULT_MAX_STEPS: u32 = 5_000_000;
const BTREE_SET_ENTRY_BYTES: usize = 48;
const BTREE_MAP_ENTRY_BYTES: usize = 64;

#[derive(Clone, Debug)]
struct FnDefEntry {
    execution_error: Option<&'static str>,
    owner_section: SectionKind,
    module_id: Option<usize>,
    analysis_key: (Scope, String),
    name: String,
    def_line: u32,
    params: Vec<String>,
    explicit_muts: Vec<bool>,
    body: Vec<Stmt>,
}

impl FnDefEntry {
    fn from_fn_sigs(prog: &Program, stmt_id: usize) -> Vec<bool> {
        prog.fn_sigs
            .get(&stmt_id)
            .map(|sig| {
                sig.params
                    .iter()
                    .map(|p| p.ownership == OwnershipMode::Mut)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn is_param_mutate(&self, analysis: &Analysis, idx: usize) -> bool {
        if self.explicit_muts.get(idx).copied().unwrap_or(false) {
            return true;
        }
        analysis
            .param_modes
            .get(&self.analysis_key)
            .and_then(|ms| ms.get(idx).copied())
            .is_some_and(|m| m == ParamMode::Mutate)
    }
}

// Drop receiver/argument temporaries before entering a user callback.
enum PreparedMethod {
    Immediate(Value),
    ListCallback(Rc<Vec<Value>>, Vec<Value>),
}

#[derive(Clone, Debug)]
enum Control {
    None,
    Break,
    Continue,
    Return { value: Option<Value>, line: u32 },
}

#[derive(Clone, Debug)]
struct CallFrame {
    owner_section: SectionKind,
    module_id: Option<usize>,
    is_function: bool,
    scopes: Vec<HashMap<String, Value>>,
    /// Direct free variables captured by a stored lambda (not inherited across `call_user_fn`).
    captured_locals: Option<SharedEnv>,
    /// Frozen/mutable `common` snapshot captured by a stored lambda when calling `common`-reading fns.
    captured_common: Option<SharedEnv>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PlaceRoot {
    FrameScope {
        frame_idx: usize,
        scope_idx: usize,
        name: String,
    },
    CapturedLocal {
        frame_idx: usize,
        name: String,
    },
    CapturedCommon {
        frame_idx: usize,
        name: String,
    },
    Common {
        name: String,
    },
}

#[derive(Clone, Debug)]
enum PlaceStep {
    Index(Value, u32),
    Attr(String, u32, Option<u8>),
    Unwrap(u32),
}

#[derive(Clone, Debug)]
struct ResolvedPlace {
    root: PlaceRoot,
    steps: Vec<PlaceStep>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatcherRoot {
    FrameScope { frame_idx: usize, scope_idx: usize },
    CapturedLocal { frame_idx: usize },
    CapturedCommon { frame_idx: usize },
    Common,
}

/// Active loop source watcher: if a variable being iterated over is reassigned inside the loop,
/// we snapshot its pre-assignment container so the loop continues iterating the original container.
struct LoopSourceWatcher {
    root: WatcherRoot,
    name: String,
    saved: Option<Value>,
}

struct SortOpts {
    key_fn: Option<Rc<Closure>>,
    reverse: bool,
    first_n: Option<i64>,
}

enum WasmRectCache {
    SeenOnce,
    Ready(Rc<RectIndex>),
}

struct RectLoopFrame {
    frame_depth: usize,
    scope_depth: usize,
    iteration_names: Vec<String>,
    modified: Rc<HashSet<String>>,
    caches: HashMap<String, WasmRectCache>,
}

#[inline]
fn in_flight_value_bytes(v: &Value) -> usize {
    match v {
        Value::Unit
        | Value::Null
        | Value::Bool(_)
        | Value::Int(_)
        | Value::Float(_)
        | Value::Char(_) => 0,
        Value::Bits(rc) => {
            if Rc::strong_count(rc) == 1 {
                rc.estimated_bytes()
            } else {
                0
            }
        }
        Value::Str(rc) => {
            if Rc::strong_count(rc) == 1 {
                rc.len()
            } else {
                0
            }
        }
        Value::Grid(rc) => {
            if Rc::strong_count(rc) == 1 {
                rc.cells.capacity().saturating_mul(size_of::<char>())
            } else {
                0
            }
        }
        Value::RectIndex(rc) => {
            if Rc::strong_count(rc) == 1 {
                rc.estimated_bytes()
            } else {
                0
            }
        }
        Value::SizedInt(rc) => {
            if Rc::strong_count(rc) == 1 {
                size_of::<SizedIntVal>()
            } else {
                0
            }
        }
        _ => {
            let mut seen = HashSet::new();
            v.live_bytes(&mut seen)
        }
    }
}

pub struct PartRun {
    pub output: String,
    pub ms: f64,
    pub interrupted: bool,
}

pub struct RunOutcome {
    pub setup_ms: f64,
    pub setup_output: Option<String>,
    pub part1: Option<PartRun>,
    pub part2: Option<PartRun>,
    pub runtime_error: Option<String>,
    pub runtime_error_line: Option<u32>,
    pub vis: Option<crate::vis::VisTrace>,
}

pub struct Evaluator<'a> {
    loop_depth: usize,
    host: Option<&'a dyn crate::HostModule>,
    host_modules: HashSet<usize>,
    analysis: &'a Analysis,
    has_lowered: bool,
    profile: CompileProfile,
    overflow: OverflowPolicy,
    forbid_implicit_panics: bool,
    input_text: &'a str,
    max_steps: u32,
    steps: u32,
    alloc_bytes: usize,
    in_flight_comp_bytes: usize,
    call_depth: u32,
    const_vars: HashMap<String, Value>,
    module_consts: HashMap<(usize, String), Value>,
    common_vars: HashMap<String, Value>,
    functions: HashMap<(SectionKind, String), Rc<FnDefEntry>>,
    scoped_fns: HashMap<(Scope, String), Rc<FnDefEntry>>,
    impl_methods: HashMap<(usize, String, String), Rc<FnDefEntry>>,
    custom_show_methods: HashMap<(usize, String), Rc<FnDefEntry>>,
    enum_names: HashMap<TypeId, (usize, String)>,
    struct_names: HashMap<TypeId, (usize, String)>,
    lambda_cache: HashMap<usize, (Rc<[String]>, Rc<Expr>)>,
    frames: Vec<CallFrame>,
    scope_pool: Vec<HashMap<String, Value>>,
    loop_watchers: Vec<LoopSourceWatcher>,
    rect_loop_frames: Vec<RectLoopFrame>,
    loop_mod_cache: HashMap<usize, Rc<HashSet<String>>>,
    pending_return: Option<(Option<Value>, u32)>,
    stdout: String,
    vis: Option<crate::vis::VisCollector>,
    current_vis_section: &'static str,
}

impl<'a> Evaluator<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn execute(
        program: &'a Program,
        analysis: &'a Analysis,
        prog_name: &str,
        line_offset: u32,
        input_text: &'a str,
        part_filter: Option<u8>,
        max_steps: u32,
        now_ms: impl Fn() -> f64,
    ) -> RunOutcome {
        Self::execute_project(
            program,
            &[],
            analysis,
            prog_name,
            line_offset,
            input_text,
            part_filter,
            max_steps,
            now_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn execute_project(
        program: &'a Program,
        modules: &'a [LoadedModule],
        analysis: &'a Analysis,
        prog_name: &str,
        line_offset: u32,
        input_text: &'a str,
        part_filter: Option<u8>,
        max_steps: u32,
        now_ms: impl Fn() -> f64,
    ) -> RunOutcome {
        let opts = CompileOptions::for_profile(analysis.profile);
        Self::execute_project_with_options(
            program,
            modules,
            analysis,
            prog_name,
            line_offset,
            input_text,
            part_filter,
            max_steps,
            opts.overflow,
            opts.forbid_implicit_panics,
            None,
            HashSet::new(),
            now_ms,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn execute_project_with_overflow(
        program: &'a Program,
        modules: &'a [LoadedModule],
        analysis: &'a Analysis,
        prog_name: &str,
        line_offset: u32,
        input_text: &'a str,
        part_filter: Option<u8>,
        max_steps: u32,
        overflow: OverflowPolicy,
        host: Option<&'a dyn crate::HostModule>,
        host_modules: HashSet<usize>,
        now_ms: impl Fn() -> f64,
    ) -> RunOutcome {
        Self::execute_project_with_options(
            program,
            modules,
            analysis,
            prog_name,
            line_offset,
            input_text,
            part_filter,
            max_steps,
            overflow,
            false,
            host,
            host_modules,
            now_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn execute_project_with_options(
        program: &'a Program,
        modules: &'a [LoadedModule],
        analysis: &'a Analysis,
        prog_name: &str,
        line_offset: u32,
        input_text: &'a str,
        part_filter: Option<u8>,
        max_steps: u32,
        overflow: OverflowPolicy,
        forbid_implicit_panics: bool,
        host: Option<&'a dyn crate::HostModule>,
        host_modules: HashSet<usize>,
        now_ms: impl Fn() -> f64,
    ) -> RunOutcome {
        let input_text = input_text.strip_prefix('\u{feff}').unwrap_or(input_text);
        let profile = analysis.profile;
        let mut ev = Evaluator {
            loop_depth: 0,
            host,
            host_modules,
            analysis,
            has_lowered: !analysis.lowered.is_empty(),
            profile,
            overflow,
            forbid_implicit_panics,
            input_text,
            max_steps: if max_steps == 0 {
                DEFAULT_MAX_STEPS
            } else {
                max_steps
            },
            steps: 0,
            alloc_bytes: 0,
            in_flight_comp_bytes: 0,
            call_depth: 0,
            const_vars: HashMap::new(),
            module_consts: HashMap::new(),
            common_vars: HashMap::new(),
            functions: HashMap::new(),
            scoped_fns: HashMap::new(),
            impl_methods: HashMap::new(),
            custom_show_methods: HashMap::new(),
            enum_names: HashMap::new(),
            struct_names: HashMap::new(),
            lambda_cache: HashMap::new(),
            frames: Vec::new(),
            scope_pool: Vec::new(),
            loop_watchers: Vec::new(),
            rect_loop_frames: Vec::new(),
            loop_mod_cache: HashMap::new(),
            pending_return: None,
            stdout: String::new(),
            vis: None,
            current_vis_section: if profile == CompileProfile::Aoc {
                "common"
            } else {
                "main"
            },
        };

        for (id, info) in &analysis.struct_defs {
            ev.struct_names
                .insert(*id, (info.module_id, info.name.clone()));
        }
        for (id, info) in &analysis.enum_defs {
            ev.enum_names
                .insert(*id, (info.module_id, info.name.clone()));
        }

        let register_module_program =
            |ev: &mut Evaluator<'a>, mod_id: usize, prog: &'a Program, path: Option<&str>| {
                let is_root = mod_id == ROOT_MODULE_ID;
                for item in &prog.items {
                    match item {
                        TopItem::Fn { stmt, .. } => {
                            if let StmtKind::FnDef { name, params, body } = &stmt.kind {
                                let scope_key = (Scope::Module(mod_id), name.clone());
                                let entry = Rc::new(FnDefEntry {
                                    execution_error: host
                                        .and_then(|h| h.execution_error(path, name)),
                                    owner_section: SectionKind::Common,
                                    module_id: Some(mod_id),
                                    analysis_key: scope_key.clone(),
                                    name: name.clone(),
                                    def_line: stmt.line,
                                    params: params.clone(),
                                    explicit_muts: FnDefEntry::from_fn_sigs(prog, stmt.id),
                                    body: body.clone(),
                                });
                                ev.scoped_fns.insert(scope_key, Rc::clone(&entry));
                                if is_root {
                                    ev.functions
                                        .insert((SectionKind::Common, name.clone()), entry);
                                }
                            }
                        }
                        TopItem::Impl(imp) => {
                            let target = imp.target.clone();
                            for (_, m) in &imp.methods {
                                if let StmtKind::FnDef { name, params, body } = &m.kind {
                                    // Match exact `(Scope::Module(mod_id), "__impl_<id>_<name>")` key in analysis.
                                    let matched_key = analysis
                                        .impl_methods
                                        .iter()
                                        .find(|((tid, mn), (sc, _))| {
                                            mn == name
                                                && *sc == Scope::Module(mod_id)
                                                && analysis
                                                    .type_names
                                                    .get(tid)
                                                    .is_none_or(|tn| tn == &target)
                                        })
                                        .map(|(_, k)| k.clone())
                                        .unwrap_or_else(|| (Scope::Module(mod_id), name.clone()));
                                    let entry = Rc::new(FnDefEntry {
                                        execution_error: host
                                            .and_then(|h| h.execution_error(path, name)),
                                        owner_section: SectionKind::Common,
                                        module_id: Some(mod_id),
                                        analysis_key: matched_key.clone(),
                                        name: name.clone(),
                                        def_line: m.line,
                                        params: params.clone(),
                                        explicit_muts: FnDefEntry::from_fn_sigs(prog, m.id),
                                        body: body.clone(),
                                    });
                                    ev.scoped_fns.insert(matched_key, Rc::clone(&entry));
                                    ev.impl_methods
                                        .insert((mod_id, target.clone(), name.clone()), entry);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            };

        for m in modules {
            register_module_program(&mut ev, m.id, &m.program, m.path.to_str());
        }
        register_module_program(&mut ev, ROOT_MODULE_ID, program, None);

        for &tid in analysis.struct_defs.keys().chain(analysis.enum_defs.keys()) {
            if let Some((_, fn_key, _)) = aoclang_core::infer::find_custom_show_method(
                tid,
                true,
                &analysis.functions,
                &analysis.impl_methods,
                &analysis.fn_sigs,
                |t| t.clone(),
            ) && let Some(def) = ev.scoped_fns.get(&fn_key).cloned()
            {
                let target_key = analysis
                    .struct_defs
                    .get(&tid)
                    .map(|sd| (sd.module_id, sd.name.clone()))
                    .or_else(|| {
                        analysis
                            .enum_defs
                            .get(&tid)
                            .map(|ed| (ed.module_id, ed.name.clone()))
                    });
                if let Some(tk) = target_key {
                    ev.custom_show_methods.insert(tk, def);
                }
            }
        }

        // Register all user function definitions by section (wrapped in Rc to avoid AST clones).
        for section in &program.sections {
            for stmt in &section.body {
                if let StmtKind::FnDef { name, params, body } = &stmt.kind {
                    let scope_key = (
                        match section.kind {
                            SectionKind::Const | SectionKind::Common => Scope::Common,
                            other => Scope::Part(other),
                        },
                        name.clone(),
                    );
                    let entry = Rc::new(FnDefEntry {
                        execution_error: host.and_then(|h| h.execution_error(None, name)),
                        owner_section: section.kind,
                        module_id: None,
                        analysis_key: scope_key.clone(),
                        name: name.clone(),
                        def_line: stmt.line,
                        params: params.clone(),
                        explicit_muts: FnDefEntry::from_fn_sigs(program, stmt.id),
                        body: body.clone(),
                    });
                    ev.scoped_fns.insert(scope_key, Rc::clone(&entry));
                    ev.functions.insert((section.kind, name.clone()), entry);
                }
            }
        }

        let setup_t0 = now_ms();

        // Evaluate top-level `const NAME = expr` declarations across imported modules and root.
        for (mod_id, prog) in modules
            .iter()
            .map(|m| (m.id, &m.program))
            .chain(std::iter::once((ROOT_MODULE_ID, program)))
        {
            ev.frames.push(CallFrame {
                owner_section: SectionKind::Const,
                module_id: Some(mod_id),
                is_function: false,
                scopes: vec![HashMap::new()],
                captured_locals: None,
                captured_common: None,
            });
            for item in &prog.items {
                if let TopItem::Const(c) = item {
                    match ev.eval_expr(&c.value) {
                        Ok(val) => {
                            ev.module_consts
                                .insert((mod_id, c.name.clone()), val.clone());
                            if let Some(frame) = ev.frames.last_mut() {
                                frame.scopes[0].insert(c.name.clone(), val);
                            }
                        }
                        Err(err) => {
                            let setup_ms = (now_ms() - setup_t0).max(0.0);
                            let setup_output =
                                (!ev.stdout.is_empty()).then(|| std::mem::take(&mut ev.stdout));
                            return RunOutcome {
                                setup_ms,
                                setup_output,
                                part1: None,
                                part2: None,
                                runtime_error: Some(err.format_with_name(prog_name, line_offset)),
                                runtime_error_line: err.adjusted_line(line_offset),
                                vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                            };
                        }
                    }
                }
            }
            ev.frames.pop();
        }

        if profile != CompileProfile::Aoc {
            let setup_ms = (now_ms() - setup_t0).max(0.0);
            ev.current_vis_section = "main";
            ev.steps = 0;
            ev.alloc_bytes = 0;
            ev.in_flight_comp_bytes = 0;
            ev.call_depth = 0;
            ev.stdout.clear();
            ev.frames.clear();
            ev.loop_watchers.clear();

            let t0 = now_ms();
            let main_key = (Scope::Module(ROOT_MODULE_ID), "main".to_string());
            let exec_res: EvalResult<()> =
                if let Some(main_def) = ev.scoped_fns.get(&main_key).cloned() {
                    ev.call_user_fn(main_def, None, &[], 1).map(|_| ())
                } else {
                    // Optional `test "...": ...` execution when `fn main()` is absent.
                    let mut test_res = Ok(());
                    for item in &program.items {
                        if let TopItem::Test(t) = item {
                            ev.frames.push(CallFrame {
                                owner_section: SectionKind::Common,
                                module_id: Some(ROOT_MODULE_ID),
                                is_function: true,
                                scopes: vec![HashMap::new()],
                                captured_locals: None,
                                captured_common: None,
                            });
                            let res = ev.exec_stmts(&t.body);
                            ev.frames.pop();
                            if let Err(err) = res {
                                test_res = Err(err);
                                break;
                            }
                        }
                    }
                    test_res
                };
            let elapsed = (now_ms() - t0).max(0.0);
            ev.frames.clear();
            ev.loop_watchers.clear();

            return match exec_res {
                Ok(()) => RunOutcome {
                    setup_ms,
                    setup_output: None,
                    part1: Some(PartRun {
                        output: std::mem::take(&mut ev.stdout),
                        ms: elapsed,
                        interrupted: false,
                    }),
                    part2: None,
                    runtime_error: None,
                    runtime_error_line: None,
                    vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                },
                Err(err) => {
                    let partial = (!ev.stdout.is_empty()).then(|| PartRun {
                        output: std::mem::take(&mut ev.stdout),
                        ms: elapsed,
                        interrupted: true,
                    });
                    RunOutcome {
                        setup_ms,
                        setup_output: None,
                        part1: partial,
                        part2: None,
                        runtime_error: Some(err.format_with_name(prog_name, line_offset)),
                        runtime_error_line: err.adjusted_line(line_offset),
                        vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                    }
                }
            };
        }

        // Run `const` section once (stays in `scopes[0]` during init so const container init works).
        if let Some(consts) = program.section(SectionKind::Const) {
            ev.frames.push(CallFrame {
                owner_section: SectionKind::Const,
                module_id: None,
                is_function: false,
                scopes: vec![HashMap::new()],
                captured_locals: None,
                captured_common: None,
            });
            if let Err(err) = ev.exec_stmts(&consts.body) {
                let setup_ms = (now_ms() - setup_t0).max(0.0);
                let setup_output = (!ev.stdout.is_empty()).then(|| std::mem::take(&mut ev.stdout));
                return RunOutcome {
                    setup_ms,
                    setup_output,
                    part1: None,
                    part2: None,
                    runtime_error: Some(err.format_with_name(prog_name, line_offset)),
                    runtime_error_line: err.adjusted_line(line_offset),
                    vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                };
            }
            if let Some(frame) = ev.frames.pop() {
                ev.const_vars = frame.scopes.into_iter().next().unwrap_or_default();
            }
        }

        // Run `common` section once (`assign_var` writes directly to `ev.common_vars` during init).
        if let Some(common) = program.section(SectionKind::Common) {
            ev.frames.push(CallFrame {
                owner_section: SectionKind::Common,
                module_id: None,
                is_function: false,
                scopes: vec![HashMap::new()],
                captured_locals: None,
                captured_common: None,
            });
            if let Err(err) = ev.exec_stmts(&common.body) {
                let setup_ms = (now_ms() - setup_t0).max(0.0);
                let setup_output = (!ev.stdout.is_empty()).then(|| std::mem::take(&mut ev.stdout));
                return RunOutcome {
                    setup_ms,
                    setup_output,
                    part1: None,
                    part2: None,
                    runtime_error: Some(err.format_with_name(prog_name, line_offset)),
                    runtime_error_line: err.adjusted_line(line_offset),
                    vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                };
            }
            ev.frames.pop();
        }

        let setup_ms = (now_ms() - setup_t0).max(0.0);

        let mut common_snapshot = ev.common_vars.clone();
        let mut common_stdout = std::mem::take(&mut ev.stdout);

        let active_kinds: Vec<SectionKind> = [SectionKind::Part1, SectionKind::Part2]
            .into_iter()
            .filter(|&kind| {
                let allowed = match part_filter {
                    None => true,
                    Some(1) => kind == SectionKind::Part1,
                    Some(2) => kind == SectionKind::Part2,
                    Some(_) => false,
                };
                allowed && program.section(kind).is_some()
            })
            .collect();

        let mut part1 = None;
        let mut part2 = None;

        for (idx, kind) in active_kinds.iter().copied().enumerate() {
            let Some(sec) = program.section(kind) else {
                continue;
            };
            let is_last = idx + 1 == active_kinds.len();
            ev.common_vars = if is_last {
                std::mem::take(&mut common_snapshot)
            } else {
                common_snapshot
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect()
            };
            ev.current_vis_section = match kind {
                SectionKind::Part1 => "part1",
                SectionKind::Part2 => "part2",
                SectionKind::Const | SectionKind::Common => "common",
            };
            ev.steps = 0;
            ev.alloc_bytes = 0;
            ev.in_flight_comp_bytes = 0;
            ev.call_depth = 0;
            ev.stdout = std::mem::take(&mut common_stdout);
            ev.frames.clear();
            ev.loop_watchers.clear();
            ev.frames.push(CallFrame {
                owner_section: kind,
                module_id: None,
                is_function: false,
                scopes: vec![HashMap::new()],
                captured_locals: None,
                captured_common: None,
            });

            let t0 = now_ms();
            let res = match ev.exec_stmts(&sec.body) {
                Err(EvalError::ReturnSignal) => {
                    ev.pending_return = None;
                    Ok(Control::None)
                }
                other => other,
            };
            let elapsed = (now_ms() - t0).max(0.0);

            ev.frames.clear();
            ev.loop_watchers.clear();

            match res {
                Ok(_) => {
                    let run = PartRun {
                        output: std::mem::take(&mut ev.stdout),
                        ms: elapsed,
                        interrupted: false,
                    };
                    if kind == SectionKind::Part1 {
                        part1 = Some(run);
                    } else {
                        part2 = Some(run);
                    }
                }
                Err(err) => {
                    if !ev.stdout.is_empty() {
                        let partial = PartRun {
                            output: std::mem::take(&mut ev.stdout),
                            ms: elapsed,
                            interrupted: true,
                        };
                        if kind == SectionKind::Part1 {
                            part1 = Some(partial);
                        } else {
                            part2 = Some(partial);
                        }
                    }
                    return RunOutcome {
                        setup_ms,
                        setup_output: None,
                        part1,
                        part2,
                        runtime_error: Some(err.format_with_name(prog_name, line_offset)),
                        runtime_error_line: err.adjusted_line(line_offset),
                        vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
                    };
                }
            }
        }

        RunOutcome {
            setup_ms,
            setup_output: (!common_stdout.is_empty()).then_some(common_stdout),
            part1,
            part2,
            runtime_error: None,
            runtime_error_line: None,
            vis: ev.vis.take().map(crate::vis::VisCollector::finalize),
        }
    }

    #[inline]
    fn tick(&mut self) -> EvalResult<()> {
        self.tick_n(1)
    }

    #[inline]
    fn tick_n(&mut self, n: u32) -> EvalResult<()> {
        // An explicitly unmetered worker still yields to the embedding application's controls.
        if self.max_steps == u32::MAX {
            if let Some(host) = self.host {
                host.checkpoint();
            }
            return Ok(());
        }
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.max_steps {
            return Err(EvalError::StepLimit {
                max_steps: self.max_steps,
            });
        }
        Ok(())
    }

    #[inline]
    fn reserve_bytes(&mut self, bytes: usize, op: &str, line: u32) -> EvalResult<()> {
        check_single_alloc(bytes, op, line)?;
        self.alloc_bytes = self.alloc_bytes.saturating_add(bytes);
        if self.alloc_bytes > MAX_PART_ALLOC_BYTES {
            self.alloc_bytes = self.recount_live_bytes().saturating_add(bytes);
            if self.alloc_bytes > MAX_PART_ALLOC_BYTES {
                return Err(EvalError::runtime(
                    line,
                    "превышен лимит памяти выполнения (2 ГиБ)",
                ));
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn recount_live_bytes(&self) -> usize {
        let mut seen = HashSet::new();
        let mut total = 0usize;
        for v in self.const_vars.values().chain(self.common_vars.values()) {
            total = total.saturating_add(v.live_bytes(&mut seen));
        }
        for frame in &self.frames {
            for scope in &frame.scopes {
                for v in scope.values() {
                    total = total.saturating_add(v.live_bytes(&mut seen));
                }
            }
            for env in [&frame.captured_locals, &frame.captured_common]
                .into_iter()
                .flatten()
            {
                if seen.insert(Rc::as_ptr(env) as usize) {
                    for v in env.borrow().values() {
                        total = total.saturating_add(v.live_bytes(&mut seen));
                    }
                }
            }
        }
        for watcher in &self.loop_watchers {
            if let Some(v) = &watcher.saved {
                total = total.saturating_add(v.live_bytes(&mut seen));
            }
        }
        for rf in &self.rect_loop_frames {
            for cache in rf.caches.values() {
                if let WasmRectCache::Ready(rc) = cache
                    && seen.insert(Rc::as_ptr(rc) as usize)
                {
                    total = total.saturating_add(rc.estimated_bytes());
                }
            }
        }
        if let Some(vis) = &self.vis {
            total = total.saturating_add(vis.used_bytes());
        }
        total = total.saturating_add(self.in_flight_comp_bytes);
        total
    }

    fn expr_type(&self, expr: &Expr) -> Type {
        self.analysis
            .expr_types
            .get(&expr.id)
            .map(|t| self.analysis.table.resolve_default(t))
            .unwrap_or(Type::Unit)
    }

    fn effective_type(&self, expr: &Expr) -> Type {
        let ty = self.expr_type(expr);
        if self.analysis.unwrapped.contains(&expr.id)
            && let Type::Opt(inner) = ty
        {
            return *inner;
        }
        ty
    }

    #[inline]
    fn frame_is_root(frame: &CallFrame) -> bool {
        matches!(frame.module_id, None | Some(ROOT_MODULE_ID))
    }

    #[inline]
    fn current_frame_is_root(&self) -> bool {
        self.frames.last().is_none_or(Self::frame_is_root)
    }

    fn current_owner_section(&self) -> SectionKind {
        self.frames
            .last()
            .map(|f| f.owner_section)
            .unwrap_or(SectionKind::Common)
    }

    fn lookup_var(&self, name: &str, line: u32) -> EvalResult<Value> {
        let is_root = self.current_frame_is_root();
        if let Some(frame) = self.frames.last() {
            for scope in frame.scopes.iter().rev() {
                if let Some(val) = scope.get(name) {
                    return Ok(val.clone());
                }
            }
            if let Some(locals_rc) = &frame.captured_locals
                && let Some(val) = locals_rc.borrow().get(name).cloned()
            {
                return Ok(val);
            }
            if is_root {
                if let Some(common_rc) = &frame.captured_common {
                    if let Some(val) = common_rc.borrow().get(name).cloned() {
                        return Ok(val);
                    }
                } else if let Some(val) = self.common_vars.get(name) {
                    return Ok(val.clone());
                }
            }
        } else if let Some(val) = self.common_vars.get(name) {
            return Ok(val.clone());
        }
        if let Some(mod_id) = self.frames.last().and_then(|f| f.module_id)
            && let Some(val) = self.module_consts.get(&(mod_id, name.to_string()))
        {
            return Ok(val.clone());
        }
        if is_root && let Some(val) = self.const_vars.get(name) {
            return Ok(val.clone());
        }
        if let Some(val) = builtin_const(name) {
            return Ok(val);
        }
        Err(EvalError::runtime(
            line,
            format!("неизвестное имя «{name}»"),
        ))
    }

    fn try_lookup_local_var(&self, name: &str) -> Option<Value> {
        if let Some(frame) = self.frames.last() {
            for scope in frame.scopes.iter().rev() {
                if let Some(val) = scope.get(name) {
                    return Some(val.clone());
                }
            }
            if let Some(locals_rc) = &frame.captured_locals
                && let Some(val) = locals_rc.borrow().get(name).cloned()
            {
                return Some(val);
            }
        }
        None
    }

    fn try_lookup_non_const_var(&self, name: &str) -> Option<Value> {
        if let Some(val) = self.try_lookup_local_var(name) {
            return Some(val);
        }
        let is_root = self.current_frame_is_root();
        if is_root
            && let Some(frame) = self.frames.last()
            && let Some(common_rc) = &frame.captured_common
        {
            return common_rc.borrow().get(name).cloned();
        }
        if is_root {
            self.common_vars.get(name).cloned()
        } else {
            None
        }
    }

    /// Collects free variables directly referenced in a stored lambda's body and determines
    /// whether any called user function transitively reads/mutates `common`.
    fn capture_stored_lambda(
        &self,
        params: &[String],
        body: &Expr,
        owner_section: SectionKind,
    ) -> (Option<SharedEnv>, Option<SharedEnv>) {
        let mut bound: Vec<String> = params.to_vec();
        let mut free_names: Vec<String> = Vec::new();
        let mut uses_common_fn = false;
        self.walk_free_captures(
            body,
            owner_section,
            &mut bound,
            &mut free_names,
            &mut uses_common_fn,
        );

        let capture_common = uses_common_fn && self.current_frame_is_root();
        let mut locals_map = HashMap::new();
        for var_name in free_names {
            let val_opt = if capture_common {
                self.try_lookup_local_var(&var_name)
            } else {
                self.try_lookup_non_const_var(&var_name)
            };
            if let Some(val) = val_opt {
                locals_map.insert(var_name, val.fork_closures());
            }
        }
        let captured_locals = if locals_map.is_empty() {
            None
        } else {
            Some(Rc::new(RefCell::new(locals_map)))
        };

        let captured_common = if capture_common {
            let active_common: HashMap<String, Value> = if let Some(frame) = self.frames.last()
                && let Some(cc) = &frame.captured_common
            {
                cc.borrow()
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect()
            } else {
                self.common_vars
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_closures()))
                    .collect()
            };
            if active_common.is_empty() {
                None
            } else {
                Some(Rc::new(RefCell::new(active_common)))
            }
        } else {
            None
        };

        (captured_locals, captured_common)
    }

    fn walk_free_captures(
        &self,
        expr: &Expr,
        owner_section: SectionKind,
        bound: &mut Vec<String>,
        free_names: &mut Vec<String>,
        uses_common_fn: &mut bool,
    ) {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            self.walk_free_captures(low, owner_section, bound, free_names, uses_common_fn);
            return;
        }
        match &expr.kind {
            ExprKind::Name(name) => {
                if !bound.contains(name) && !free_names.contains(name) {
                    free_names.push(name.clone());
                }
            }
            ExprKind::TemplateArg {
                ordinary: operand, ..
            }
            | ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Attr { recv: operand, .. } => {
                self.walk_free_captures(operand, owner_section, bound, free_names, uses_common_fn);
            }
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Coalesce { lhs, rhs }
            | ExprKind::Range {
                start: lhs,
                stop: rhs,
                ..
            }
            | ExprKind::Index {
                recv: lhs,
                index: rhs,
            } => {
                self.walk_free_captures(lhs, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(rhs, owner_section, bound, free_names, uses_common_fn);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                self.walk_free_captures(recv, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(index, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(default, owner_section, bound, free_names, uses_common_fn);
            }
            ExprKind::Compare { first, rest } => {
                self.walk_free_captures(first, owner_section, bound, free_names, uses_common_fn);
                for (_, rhs) in rest {
                    self.walk_free_captures(rhs, owner_section, bound, free_names, uses_common_fn);
                }
            }
            ExprKind::Boolean { operands, .. }
            | ExprKind::List(operands)
            | ExprKind::Set(operands)
            | ExprKind::Tuple(operands) => {
                for item in operands {
                    self.walk_free_captures(item, owner_section, bound, free_names, uses_common_fn);
                }
            }
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    self.walk_free_captures(k, owner_section, bound, free_names, uses_common_fn);
                    self.walk_free_captures(v, owner_section, bound, free_names, uses_common_fn);
                }
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                self.walk_free_captures(recv, owner_section, bound, free_names, uses_common_fn);
                if let Some(s) = start {
                    self.walk_free_captures(s, owner_section, bound, free_names, uses_common_fn);
                }
                if let Some(e) = stop {
                    self.walk_free_captures(e, owner_section, bound, free_names, uses_common_fn);
                }
                if let Some(st) = step {
                    self.walk_free_captures(st, owner_section, bound, free_names, uses_common_fn);
                }
            }
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                self.walk_free_captures(cond, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(then, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(
                    otherwise,
                    owner_section,
                    bound,
                    free_names,
                    uses_common_fn,
                );
            }
            ExprKind::Call { func, args } => {
                if self.current_frame_is_root()
                    && let ExprKind::Name(fn_name) = &func.kind
                    && !bound.contains(fn_name)
                    && !self.analysis.names.contains_key(&func.id)
                    && let Some(def) = self.resolve_user_fn_in(owner_section, fn_name)
                {
                    let fn_scope = Scope::Fn {
                        section: def.owner_section,
                        name: def.name.clone(),
                    };
                    if self
                        .analysis
                        .common_reads
                        .get(&fn_scope)
                        .is_some_and(|s| !s.is_empty())
                    {
                        *uses_common_fn = true;
                    }
                } else {
                    self.walk_free_captures(func, owner_section, bound, free_names, uses_common_fn);
                }
                for arg in args {
                    self.walk_free_captures(
                        &arg.value,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
            }
            ExprKind::Method { recv, args, .. } => {
                self.walk_free_captures(recv, owner_section, bound, free_names, uses_common_fn);
                for arg in args {
                    self.walk_free_captures(
                        &arg.value,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
            }
            ExprKind::Lambda {
                params: inner_params,
                body: inner_body,
            } => {
                let saved = bound.len();
                bound.extend(inner_params.iter().cloned());
                self.walk_free_captures(
                    inner_body,
                    owner_section,
                    bound,
                    free_names,
                    uses_common_fn,
                );
                bound.truncate(saved);
            }
            ExprKind::Match { subject, arms } => {
                self.walk_free_captures(subject, owner_section, bound, free_names, uses_common_fn);
                for (arm_idx, arm) in arms.iter().enumerate() {
                    let saved = bound.len();
                    let arm_vars = self.analysis.match_expr_vars.get(&(expr.id, arm_idx));
                    collect_match_pat_names(&arm.pat, arm_vars, bound);
                    if let Some(g) = &arm.guard {
                        self.walk_free_captures(
                            g,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                    self.walk_free_captures(
                        &arm.body,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    bound.truncate(saved);
                }
            }
            ExprKind::Comprehension {
                expr: item,
                clauses,
            }
            | ExprKind::SetComp {
                expr: item,
                clauses,
            } => {
                let saved = bound.len();
                for clause in clauses {
                    self.walk_free_captures(
                        &clause.iter,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    collect_pattern_names(&clause.pattern, bound);
                    if let Some(c) = &clause.cond {
                        self.walk_free_captures(
                            c,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                }
                self.walk_free_captures(item, owner_section, bound, free_names, uses_common_fn);
                bound.truncate(saved);
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                let saved = bound.len();
                for clause in clauses {
                    self.walk_free_captures(
                        &clause.iter,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    collect_pattern_names(&clause.pattern, bound);
                    if let Some(c) = &clause.cond {
                        self.walk_free_captures(
                            c,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                }
                self.walk_free_captures(key, owner_section, bound, free_names, uses_common_fn);
                self.walk_free_captures(value, owner_section, bound, free_names, uses_common_fn);
                bound.truncate(saved);
            }
            ExprKind::PipeBind(pb) => {
                self.walk_free_captures(
                    &pb.input,
                    owner_section,
                    bound,
                    free_names,
                    uses_common_fn,
                );
                let saved = bound.len();
                bound.push(pb.var.clone());
                self.walk_free_captures(&pb.body, owner_section, bound, free_names, uses_common_fn);
                bound.truncate(saved);
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                let saved = bound.len();
                if let Some(locals) = self.analysis.do_local_names.get(&expr.id) {
                    bound.extend(locals.iter().cloned());
                }
                self.walk_free_captures_stmts(
                    stmts,
                    owner_section,
                    bound,
                    free_names,
                    uses_common_fn,
                );
                if let Some(res) = result {
                    self.walk_free_captures(res, owner_section, bound, free_names, uses_common_fn);
                }
                bound.truncate(saved);
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.walk_free_captures(v, owner_section, bound, free_names, uses_common_fn);
                }
            }
            ExprKind::Try(inner) | ExprKind::Await(inner) | ExprKind::Cast { expr: inner, .. } => {
                self.walk_free_captures(inner, owner_section, bound, free_names, uses_common_fn);
            }
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::It
            | ExprKind::Path(_)
            | ExprKind::Pipe { .. }
            | ExprKind::MacroCall { .. } => {}
        }
    }

    fn walk_free_captures_stmts(
        &self,
        stmts: &[Stmt],
        owner_section: SectionKind,
        bound: &mut Vec<String>,
        free_names: &mut Vec<String>,
        uses_common_fn: &mut bool,
    ) {
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::Assign { targets, value } => {
                    for t in targets {
                        self.walk_free_captures(
                            t,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                    self.walk_free_captures(
                        value,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
                StmtKind::TypedAssign { name, value, .. } => {
                    let _ = name;
                    self.walk_free_captures(
                        value,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
                StmtKind::AugAssign { target, value, .. } => {
                    self.walk_free_captures(
                        target,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    self.walk_free_captures(
                        value,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
                StmtKind::Expr(e) | StmtKind::Assert(e) => {
                    self.walk_free_captures(e, owner_section, bound, free_names, uses_common_fn);
                }
                StmtKind::Return(opt) => {
                    if let Some(e) = opt {
                        self.walk_free_captures(
                            e,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                }
                StmtKind::If { arms, otherwise } => {
                    for (cond, body) in arms {
                        self.walk_free_captures(
                            cond.expr(),
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                        let saved = bound.len();
                        if let Cond::Let { pattern, .. } = cond {
                            collect_pattern_names(pattern, bound);
                        }
                        self.walk_free_captures_stmts(
                            body,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                        bound.truncate(saved);
                    }
                    if let Some(body) = otherwise {
                        self.walk_free_captures_stmts(
                            body,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                }
                StmtKind::Match { subject, arms } => {
                    self.walk_free_captures(
                        subject,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    for (arm_idx, arm) in arms.iter().enumerate() {
                        let saved = bound.len();
                        let arm_vars = self.analysis.match_stmt_vars.get(&(stmt.id, arm_idx));
                        collect_match_pat_names(&arm.pat, arm_vars, bound);
                        if let Some(g) = &arm.guard {
                            self.walk_free_captures(
                                g,
                                owner_section,
                                bound,
                                free_names,
                                uses_common_fn,
                            );
                        }
                        self.walk_free_captures_stmts(
                            &arm.body,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                        bound.truncate(saved);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.walk_free_captures(
                        cond.expr(),
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    let saved = bound.len();
                    if let Cond::Let { pattern, .. } = cond {
                        collect_pattern_names(pattern, bound);
                    }
                    self.walk_free_captures_stmts(
                        body,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    bound.truncate(saved);
                }
                StmtKind::For {
                    pattern,
                    iter,
                    body,
                } => {
                    self.walk_free_captures(iter, owner_section, bound, free_names, uses_common_fn);
                    let saved = bound.len();
                    collect_pattern_names(pattern, bound);
                    self.walk_free_captures_stmts(
                        body,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    bound.truncate(saved);
                }
                StmtKind::Unsafe { body } => {
                    self.walk_free_captures_stmts(
                        body,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                }
                StmtKind::When {
                    body, otherwise, ..
                } => {
                    self.walk_free_captures_stmts(
                        body,
                        owner_section,
                        bound,
                        free_names,
                        uses_common_fn,
                    );
                    if let Some(alt) = otherwise {
                        self.walk_free_captures_stmts(
                            alt,
                            owner_section,
                            bound,
                            free_names,
                            uses_common_fn,
                        );
                    }
                }
                StmtKind::FnDef { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
            }
        }
    }

    fn watcher_roots_match(&self, w: WatcherRoot, target: WatcherRoot) -> bool {
        match (w, target) {
            (
                WatcherRoot::FrameScope {
                    frame_idx: f1,
                    scope_idx: s1,
                },
                WatcherRoot::FrameScope {
                    frame_idx: f2,
                    scope_idx: s2,
                },
            ) => f1 == f2 && s1 == s2,
            (
                WatcherRoot::CapturedLocal { frame_idx: f1 },
                WatcherRoot::CapturedLocal { frame_idx: f2 },
            ) => {
                f1 == f2
                    || matches!(
                        (
                            &self.frames[f1].captured_locals,
                            &self.frames[f2].captured_locals
                        ),
                        (Some(a), Some(b)) if Rc::ptr_eq(a, b)
                    )
            }
            (
                WatcherRoot::CapturedCommon { frame_idx: f1 },
                WatcherRoot::CapturedCommon { frame_idx: f2 },
            ) => {
                f1 == f2
                    || matches!(
                        (
                            &self.frames[f1].captured_common,
                            &self.frames[f2].captured_common
                        ),
                        (Some(a), Some(b)) if Rc::ptr_eq(a, b)
                    )
            }
            (WatcherRoot::Common, WatcherRoot::Common) => true,
            _ => false,
        }
    }

    fn notify_rebind(&mut self, root: WatcherRoot, name: &str) {
        let old_val = match root {
            WatcherRoot::FrameScope {
                frame_idx,
                scope_idx,
            } => self.frames[frame_idx].scopes[scope_idx].get(name).cloned(),
            WatcherRoot::CapturedLocal { frame_idx } => self.frames[frame_idx]
                .captured_locals
                .as_ref()
                .and_then(|rc| rc.borrow().get(name).cloned()),
            WatcherRoot::CapturedCommon { frame_idx } => self.frames[frame_idx]
                .captured_common
                .as_ref()
                .and_then(|rc| rc.borrow().get(name).cloned()),
            WatcherRoot::Common => self.common_vars.get(name).cloned(),
        };
        if let Some(val) = old_val {
            for idx in (0..self.loop_watchers.len()).rev() {
                let matches = self.loop_watchers[idx].saved.is_none()
                    && self.loop_watchers[idx].name == name
                    && self.watcher_roots_match(self.loop_watchers[idx].root, root);
                if matches {
                    self.loop_watchers[idx].saved = Some(val.clone());
                }
            }
        }
    }

    fn assign_var(&mut self, name: &str, value: Value) {
        if name == "_" {
            return;
        }
        let value = value.fork_if_shared();
        let frame_idx = self.frames.len() - 1;
        // 1. Check inner lexical scopes (loop/match/comp/lambda/do-block) top-down.
        for si in (1..self.frames[frame_idx].scopes.len()).rev() {
            if self.frames[frame_idx].scopes[si].contains_key(name) {
                self.notify_rebind(
                    WatcherRoot::FrameScope {
                        frame_idx,
                        scope_idx: si,
                    },
                    name,
                );
                self.frames[frame_idx].scopes[si].insert(name.to_string(), value);
                return;
            }
        }
        // 1b. Stored lambda captured locals (`move` snapshot).
        if let Some(locals_rc) = self.frames[frame_idx].captured_locals.clone()
            && locals_rc.borrow().contains_key(name)
        {
            self.notify_rebind(WatcherRoot::CapturedLocal { frame_idx }, name);
            locals_rc.borrow_mut().insert(name.to_string(), value);
            return;
        }
        // 2. If in `common` (not a function), OR in `part1`/`part2` (not a function) where `name`
        //    already exists in `common_vars` and not in part's base scope, write to `common_vars`.
        let is_fn = self.frames[frame_idx].is_function;
        let owner = self.frames[frame_idx].owner_section;
        if Self::frame_is_root(&self.frames[frame_idx])
            && !is_fn
            && (owner == SectionKind::Common
                || (matches!(owner, SectionKind::Part1 | SectionKind::Part2)
                    && !self.frames[frame_idx].scopes[0].contains_key(name)
                    && self.common_vars.contains_key(name)))
        {
            self.notify_rebind(WatcherRoot::Common, name);
            self.common_vars.insert(name.to_string(), value);
            return;
        }
        // 3. Otherwise write into frame's base scope (scopes[0]).
        self.notify_rebind(
            WatcherRoot::FrameScope {
                frame_idx,
                scope_idx: 0,
            },
            name,
        );
        self.frames[frame_idx].scopes[0].insert(name.to_string(), value);
    }

    fn define_let_var(&mut self, name: &str, value: Value) {
        if name == "_" {
            return;
        }
        let value = value.fork_if_shared();
        let frame_idx = self.frames.len() - 1;
        let scopes_len = self.frames[frame_idx].scopes.len();
        if scopes_len == 1
            && Self::frame_is_root(&self.frames[frame_idx])
            && !self.frames[frame_idx].is_function
            && self.frames[frame_idx].owner_section == SectionKind::Common
        {
            if self.common_vars.contains_key(name) {
                self.notify_rebind(WatcherRoot::Common, name);
            }
            self.common_vars.insert(name.to_string(), value);
            return;
        }
        let scope_idx = scopes_len - 1;
        if self.frames[frame_idx].scopes[scope_idx].contains_key(name) {
            self.notify_rebind(
                WatcherRoot::FrameScope {
                    frame_idx,
                    scope_idx,
                },
                name,
            );
        }
        self.frames[frame_idx].scopes[scope_idx].insert(name.to_string(), value);
    }

    fn take_empty_scope(&mut self) -> HashMap<String, Value> {
        let mut scope = self.scope_pool.pop().unwrap_or_default();
        scope.clear();
        scope
    }

    fn push_block_scope(&mut self, scope: HashMap<String, Value>) {
        self.frames.last_mut().unwrap().scopes.push(scope);
    }

    fn pop_block_scope(&mut self) {
        if let Some(popped) = self.frames.last_mut().unwrap().scopes.pop() {
            self.recycle_scope(popped);
        }
    }

    /// Write target for compound assignments (`+=`, `-=`, etc.): updates the existing binding
    /// in the same lexical/common order as `lookup_var` (so `fn` can mutate `common:` variables).
    fn assign_aug_var(&mut self, name: &str, value: Value) {
        if name == "_" {
            return;
        }
        let value = value.fork_if_shared();
        let frame_idx = self.frames.len() - 1;
        for si in (0..self.frames[frame_idx].scopes.len()).rev() {
            if self.frames[frame_idx].scopes[si].contains_key(name) {
                self.notify_rebind(
                    WatcherRoot::FrameScope {
                        frame_idx,
                        scope_idx: si,
                    },
                    name,
                );
                self.frames[frame_idx].scopes[si].insert(name.to_string(), value);
                return;
            }
        }
        if let Some(locals_rc) = self.frames[frame_idx].captured_locals.clone()
            && locals_rc.borrow().contains_key(name)
        {
            self.notify_rebind(WatcherRoot::CapturedLocal { frame_idx }, name);
            locals_rc.borrow_mut().insert(name.to_string(), value);
            return;
        }
        if Self::frame_is_root(&self.frames[frame_idx]) {
            if let Some(common_rc) = self.frames[frame_idx].captured_common.clone()
                && common_rc.borrow().contains_key(name)
            {
                self.notify_rebind(WatcherRoot::CapturedCommon { frame_idx }, name);
                common_rc.borrow_mut().insert(name.to_string(), value);
                return;
            }
            if self.common_vars.contains_key(name) {
                self.notify_rebind(WatcherRoot::Common, name);
                self.common_vars.insert(name.to_string(), value);
                return;
            }
        }
        self.assign_var(name, value);
    }

    fn resolve_place_root(&self, name: &str, line: u32) -> EvalResult<PlaceRoot> {
        let frame_idx = self.frames.len() - 1;
        let frame = &self.frames[frame_idx];
        for (si, scope) in frame.scopes.iter().enumerate().rev() {
            if scope.contains_key(name) {
                return Ok(PlaceRoot::FrameScope {
                    frame_idx,
                    scope_idx: si,
                    name: name.to_string(),
                });
            }
        }
        if let Some(locals_rc) = &frame.captured_locals
            && locals_rc.borrow().contains_key(name)
        {
            return Ok(PlaceRoot::CapturedLocal {
                frame_idx,
                name: name.to_string(),
            });
        }
        if Self::frame_is_root(frame) {
            if let Some(common_rc) = &frame.captured_common {
                if common_rc.borrow().contains_key(name) {
                    return Ok(PlaceRoot::CapturedCommon {
                        frame_idx,
                        name: name.to_string(),
                    });
                }
            } else if self.common_vars.contains_key(name) {
                return Ok(PlaceRoot::Common {
                    name: name.to_string(),
                });
            }
        }
        Err(EvalError::runtime(
            line,
            format!("переменная «{name}» не найдена для изменения"),
        ))
    }

    fn resolve_place(&mut self, expr: &Expr) -> EvalResult<Option<ResolvedPlace>> {
        if let Some(low) = self.analysis.lowered.get(&expr.id) {
            return self.resolve_place(low);
        }
        match &expr.kind {
            ExprKind::Name(name) => Ok(Some(ResolvedPlace {
                root: self.resolve_place_root(name, expr.line)?,
                steps: Vec::new(),
            })),
            ExprKind::Index { recv, index } => {
                let Some(mut base) = self.resolve_place(recv)? else {
                    return Ok(None);
                };
                let idx_val = self.eval_expr(index)?;
                base.steps.push(PlaceStep::Index(idx_val, expr.line));
                Ok(Some(base))
            }
            ExprKind::Attr { recv, name } => {
                let Some(mut base) = self.resolve_place(recv)? else {
                    return Ok(None);
                };
                let bits = match self.expr_type(recv) {
                    Type::Struct { id, .. } => self
                        .analysis
                        .struct_defs
                        .get(&id)
                        .and_then(|s| s.bitfield_fields.iter().find(|(n, _, _)| n == name))
                        .map(|(_, bits, _)| *bits),
                    _ => None,
                };
                base.steps
                    .push(PlaceStep::Attr(name.clone(), expr.line, bits));
                Ok(Some(base))
            }
            ExprKind::Unwrap(inner) => {
                let Some(mut base) = self.resolve_place(inner)? else {
                    return Ok(None);
                };
                base.steps.push(PlaceStep::Unwrap(expr.line));
                Ok(Some(base))
            }
            _ => Ok(None),
        }
    }

    /// Non-mutating read of a resolved place (never triggers `Rc::make_mut` CoW clones).
    fn read_place(&mut self, place: &ResolvedPlace) -> EvalResult<Value> {
        let mut cur: Value = match &place.root {
            PlaceRoot::FrameScope {
                frame_idx,
                scope_idx,
                name,
            } => self.frames[*frame_idx].scopes[*scope_idx]
                .get(name)
                .cloned()
                .ok_or_else(|| EvalError::runtime(0, format!("переменная «{name}» не найдена")))?,
            PlaceRoot::CapturedLocal { frame_idx, name } => self.frames[*frame_idx]
                .captured_locals
                .as_ref()
                .and_then(|rc| rc.borrow().get(name).cloned())
                .ok_or_else(|| EvalError::runtime(0, format!("переменная «{name}» не найдена")))?,
            PlaceRoot::CapturedCommon { frame_idx, name } => self.frames[*frame_idx]
                .captured_common
                .as_ref()
                .and_then(|rc| rc.borrow().get(name).cloned())
                .ok_or_else(|| EvalError::runtime(0, format!("переменная «{name}» не найдена")))?,
            PlaceRoot::Common { name } => {
                self.common_vars.get(name).cloned().ok_or_else(|| {
                    EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                })?
            }
        };

        for step in &place.steps {
            match step {
                PlaceStep::Unwrap(line) => {
                    if matches!(cur, Value::Null) {
                        return Err(EvalError::runtime(*line, "разыменование null через «!»"));
                    }
                }
                PlaceStep::Index(idx_val, line) => {
                    cur = self.eval_index(cur, idx_val.clone(), *line)?;
                }
                PlaceStep::Attr(field, line, _) => match cur {
                    Value::Struct(s) => {
                        if let Some(host) = self.host
                            && self.host_modules.contains(&s.module_id)
                        {
                            cur = host
                                .call_in(s.module_id, &format!("get:{field}"), &[Value::Struct(s)])
                                .map_err(|e| EvalError::runtime(*line, e))?;
                        } else {
                            cur = s
                                .fields
                                .iter()
                                .find(|(k, _)| k == field)
                                .map(|(_, v)| v.clone())
                                .ok_or_else(|| {
                                    EvalError::runtime(*line, format!("неизвестное поле «{field}»"))
                                })?;
                        }
                    }
                    Value::Grid(g) => {
                        cur = match field.as_str() {
                            "w" => Value::Int(g.w as i64),
                            "h" => Value::Int(g.h as i64),
                            "rows" => {
                                let bytes =
                                    g.h.saturating_mul(size_of::<Value>().saturating_add(g.w));
                                check_single_alloc(bytes, "rows", *line)?;
                                self.reserve_bytes(bytes, "rows", *line)?;
                                Value::list(g.rows().into_iter().map(Value::str).collect())
                            }
                            "cols" => {
                                let bytes =
                                    g.w.saturating_mul(size_of::<Value>().saturating_add(g.h));
                                check_single_alloc(bytes, "cols", *line)?;
                                self.reserve_bytes(bytes, "cols", *line)?;
                                Value::list(g.cols().into_iter().map(Value::str).collect())
                            }
                            _ => {
                                return Err(EvalError::runtime(
                                    *line,
                                    format!("неизвестное поле «{field}»"),
                                ));
                            }
                        };
                    }
                    Value::Bits(b) => {
                        cur = match field.as_str() {
                            "empty" => Value::Bool(b.is_empty()),
                            _ => {
                                return Err(EvalError::runtime(
                                    *line,
                                    format!("неизвестное поле «{field}»"),
                                ));
                            }
                        };
                    }
                    Value::Geom(g) => {
                        cur = crate::geom::eval_geom_attr(&g, field, *line)?;
                    }
                    _ => {
                        return Err(EvalError::runtime(
                            *line,
                            format!("неизвестное поле «{field}»"),
                        ));
                    }
                },
            }
        }
        Ok(cur)
    }

    fn with_place_mut<R>(
        &mut self,
        place: &ResolvedPlace,
        f: impl FnOnce(&mut Value) -> EvalResult<R>,
    ) -> EvalResult<R> {
        match &place.root {
            PlaceRoot::FrameScope {
                frame_idx,
                scope_idx,
                name,
            } => {
                let root = self.frames[*frame_idx].scopes[*scope_idx]
                    .get_mut(name)
                    .ok_or_else(|| {
                        EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                    })?;
                let target = traverse_steps_mut(root, &place.steps)?;
                f(target)
            }
            PlaceRoot::Common { name } => {
                let root = self.common_vars.get_mut(name).ok_or_else(|| {
                    EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                })?;
                let target = traverse_steps_mut(root, &place.steps)?;
                f(target)
            }
            PlaceRoot::CapturedLocal { frame_idx, name } => {
                let env_rc = self.frames[*frame_idx]
                    .captured_locals
                    .as_ref()
                    .map(Rc::clone)
                    .ok_or_else(|| {
                        EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                    })?;
                let mut guard = env_rc.borrow_mut();
                let root = guard.get_mut(name).ok_or_else(|| {
                    EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                })?;
                let target = traverse_steps_mut(root, &place.steps)?;
                f(target)
            }
            PlaceRoot::CapturedCommon { frame_idx, name } => {
                let env_rc = self.frames[*frame_idx]
                    .captured_common
                    .as_ref()
                    .map(Rc::clone)
                    .ok_or_else(|| {
                        EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                    })?;
                let mut guard = env_rc.borrow_mut();
                let root = guard.get_mut(name).ok_or_else(|| {
                    EvalError::runtime(0, format!("переменная «{name}» не найдена"))
                })?;
                let target = traverse_steps_mut(root, &place.steps)?;
                f(target)
            }
        }
    }

    fn write_place(&mut self, place: &ResolvedPlace, value: Value) -> EvalResult<()> {
        let value = value.fork_if_shared();
        if let Some((PlaceStep::Index(last_idx, line), parent_steps)) = place.steps.split_last() {
            let parent = ResolvedPlace {
                root: place.root.clone(),
                steps: parent_steps.to_vec(),
            };
            let idx = last_idx.clone();
            let line = *line;
            let mut new_dict_entry = false;
            self.with_place_mut(&parent, |container| match container {
                Value::List(rc) => {
                    let pos = stdlib::usize_at(rc.len(), idx.as_index(line)?, line)?;
                    Rc::make_mut(rc)[pos] = value;
                    Ok(())
                }
                Value::Dict(rc) => {
                    let key = OrdValue(idx);
                    let is_new = !rc.contains_key(&key);
                    if is_new {
                        let new_bytes =
                            (rc.len().saturating_add(1)).saturating_mul(BTREE_MAP_ENTRY_BYTES);
                        check_single_alloc(new_bytes, "dict", line)?;
                        new_dict_entry = true;
                    }
                    Rc::make_mut(rc).insert(key, value);
                    Ok(())
                }
                Value::Grid(rc) => {
                    let (x, y) = idx.as_pair_i64(line)?;
                    let ch = value.as_char(line)?;
                    let cell_idx = rc.index(x, y, line)?;
                    Rc::make_mut(rc).cells[cell_idx] = ch;
                    Ok(())
                }
                Value::Bytes(rc) => {
                    let pos = stdlib::bytes_at(rc.len(), idx.as_index(line)?, line)?;
                    let byte = match &value {
                        Value::SizedInt(s) => s.to_i128_lossy() as u8,
                        Value::Int(n) => *n as u8,
                        _ => value.as_int(line)? as u8,
                    };
                    Rc::make_mut(rc)[pos] = byte;
                    Ok(())
                }
                _ => Err(EvalError::runtime(
                    line,
                    "запись по индексу не поддерживается",
                )),
            })?;
            if new_dict_entry {
                self.reserve_bytes(BTREE_MAP_ENTRY_BYTES, "dict", line)?;
            }
            return Ok(());
        }
        if let Some((PlaceStep::Attr(field, line, bits), parent_steps)) = place.steps.split_last() {
            let parent = ResolvedPlace {
                root: place.root.clone(),
                steps: parent_steps.to_vec(),
            };
            let field = field.clone();
            let line = *line;
            let mut value = value;
            if let Some(bits) = bits {
                narrow_bitfield(&mut value, *bits);
            }
            if let Some(host) = self.host {
                let parent_val = self.read_place(&parent)?;
                if let Value::Struct(obj) = &parent_val
                    && self.host_modules.contains(&obj.module_id)
                {
                    host.call_in(obj.module_id, &format!("set:{field}"), &[parent_val, value])
                        .map_err(|e| EvalError::runtime(line, e))?;
                    return Ok(());
                }
            }
            return self.with_place_mut(&parent, |container| match container {
                Value::Struct(rc) => {
                    let sv = Rc::make_mut(rc);
                    if value.has_stateful_closure() {
                        sv.may_have_stateful_closure = true;
                    }
                    if let Some((_, slot)) = sv.fields.iter_mut().find(|(k, _)| k == &field) {
                        *slot = value;
                        Ok(())
                    } else {
                        Err(EvalError::runtime(
                            line,
                            format!("неизвестное поле «{field}»"),
                        ))
                    }
                }
                _ => Err(EvalError::runtime(
                    line,
                    format!("запись в поле «{field}» не поддерживается"),
                )),
            });
        }
        self.with_place_mut(place, |slot| {
            *slot = value;
            Ok(())
        })
    }

    // -----------------------------------------------------------------------
    // Statements
    // -----------------------------------------------------------------------

    #[inline]
    fn catch_loop_signal(res: EvalResult<Control>) -> EvalResult<Control> {
        match res {
            Err(EvalError::BreakSignal) => Ok(Control::Break),
            Err(EvalError::ContinueSignal) => Ok(Control::Continue),
            other => other,
        }
    }

    #[inline]
    fn exec_stmts(&mut self, stmts: &[Stmt]) -> EvalResult<Control> {
        for stmt in stmts {
            let ctrl = self.exec_stmt(stmt)?;
            if !matches!(ctrl, Control::None) {
                return Ok(ctrl);
            }
        }
        Ok(Control::None)
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> EvalResult<Control> {
        self.tick()?;
        match &stmt.kind {
            StmtKind::Pass | StmtKind::FnDef { .. } => Ok(Control::None),
            StmtKind::Break => Ok(Control::Break),
            StmtKind::Continue => Ok(Control::Continue),
            StmtKind::Return(Some(e)) => self.eval_expr(e).map(|v| Control::Return {
                value: Some(v),
                line: stmt.line,
            }),
            StmtKind::Return(None) => Ok(Control::Return {
                value: None,
                line: stmt.line,
            }),
            StmtKind::Expr(expr) => self.eval_expr(expr).map(|_| Control::None),
            StmtKind::Assign { targets, value } => self.exec_assign(targets, value, stmt.line),
            StmtKind::TypedAssign {
                name,
                is_let,
                value,
                ..
            } => {
                let val = self.eval_expr(value)?;
                if *is_let {
                    self.define_let_var(name, val);
                } else {
                    self.assign_var(name, val);
                }
                Ok(Control::None)
            }
            StmtKind::AugAssign { target, op, value } => self
                .exec_aug_assign(target, *op, value, stmt.line)
                .map(|_| Control::None),
            StmtKind::If { arms, otherwise } => self.exec_if(arms, otherwise.as_deref()),
            StmtKind::While { cond, body } => self.exec_while(stmt.id, cond, body),
            StmtKind::For {
                pattern,
                iter,
                body,
            } => self.exec_for(stmt, pattern, iter, body),
            StmtKind::Match { subject, arms } => {
                self.exec_match_stmt(stmt.id, stmt.line, subject, arms)
            }
            StmtKind::Assert(expr) => self.exec_assert(expr, stmt.line).map(|_| Control::None),
            StmtKind::Unsafe { .. } => Self::exec_unsafe_err(stmt.line),
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => self.exec_when(cond, body, otherwise.as_deref()),
        }
    }

    #[inline(never)]
    fn exec_unsafe_err(line: u32) -> EvalResult<Control> {
        Err(EvalError::runtime(
            line,
            "E_WASM_NATIVE_FFI: блок unsafe недоступен в WASM — используйте нативную компиляцию (aoclangc)",
        ))
    }

    #[inline(never)]
    fn exec_when(
        &mut self,
        cond: &WhenCond,
        body: &[Stmt],
        otherwise: Option<&[Stmt]>,
    ) -> EvalResult<Control> {
        let opts = aoclang_core::CompileOptions::for_profile(self.profile);
        if aoclang_core::module_graph::eval_when_cond(cond, &opts) {
            self.exec_stmts(body)
        } else if let Some(alt) = otherwise {
            self.exec_stmts(alt)
        } else {
            Ok(Control::None)
        }
    }

    #[inline(never)]
    fn exec_assign(&mut self, targets: &[Expr], value: &Expr, line: u32) -> EvalResult<Control> {
        let val = self.eval_expr(value)?;
        if targets.len() == 1 {
            self.assign_target(&targets[0], val, line)?;
        } else {
            self.assign_tuple_targets(targets, val, line)?;
        }
        Ok(Control::None)
    }

    #[inline(never)]
    fn exec_if(
        &mut self,
        arms: &[(Cond, Vec<Stmt>)],
        otherwise: Option<&[Stmt]>,
    ) -> EvalResult<Control> {
        for (cond, body) in arms {
            match cond {
                Cond::Expr(expr) => {
                    if self.eval_truth(expr)? {
                        let scope = self.take_empty_scope();
                        self.push_block_scope(scope);
                        let res = self.exec_stmts(body);
                        self.pop_block_scope();
                        return res;
                    }
                }
                Cond::Let { pattern, value } => {
                    let val = self.eval_expr(value)?;
                    if !matches!(val, Value::Null) {
                        let mut scope = self.take_empty_scope();
                        bind_simple_pattern(pattern, val.fork_if_shared(), &mut scope, value.line)?;
                        self.push_block_scope(scope);
                        let res = self.exec_stmts(body);
                        self.pop_block_scope();
                        return res;
                    }
                }
            }
        }
        if let Some(body) = otherwise {
            let scope = self.take_empty_scope();
            self.push_block_scope(scope);
            let res = self.exec_stmts(body);
            self.pop_block_scope();
            return res;
        }
        Ok(Control::None)
    }

    fn current_owner_scope(&self) -> Scope {
        let sec = self
            .frames
            .last()
            .map(|f| f.owner_section)
            .unwrap_or(SectionKind::Common);
        match sec {
            SectionKind::Const | SectionKind::Common => Scope::Common,
            other => Scope::Part(other),
        }
    }

    fn with_rect_loop<T>(
        &mut self,
        node_id: usize,
        stmts: &[Stmt],
        extra_exprs: &[&Expr],
        iteration_names: Vec<String>,
        run: impl FnOnce(&mut Self) -> EvalResult<T>,
    ) -> EvalResult<T> {
        let modified = if let Some(cached) = self.loop_mod_cache.get(&node_id) {
            Rc::clone(cached)
        } else {
            let owner = self.current_owner_scope();
            let computed = Rc::new(aoclang_core::params::loop_modified_vars(
                self.analysis,
                &owner,
                stmts,
                extra_exprs,
            ));
            self.loop_mod_cache.insert(node_id, Rc::clone(&computed));
            computed
        };
        let frame_depth = self.frames.len();
        let scope_depth = self.frames.last().map(|f| f.scopes.len()).unwrap_or(0);
        self.rect_loop_frames.push(RectLoopFrame {
            frame_depth,
            scope_depth,
            iteration_names,
            modified,
            caches: HashMap::new(),
        });
        let res = run(self);
        self.rect_loop_frames.pop();
        res
    }

    fn find_rect_loop_slot(&self, call_expr: &Expr) -> Option<(usize, String)> {
        let call_expr = self
            .analysis
            .lowered
            .get(&call_expr.id)
            .unwrap_or(call_expr);
        let ExprKind::Call { args, .. } = &call_expr.kind else {
            return None;
        };
        let first_pos = args.iter().find(|a| a.name.is_none())?;
        let ExprKind::Name(source) = &first_pos.value.kind else {
            return None;
        };
        let key = self
            .analysis
            .names
            .get(&first_pos.value.id)
            .cloned()
            .unwrap_or_else(|| source.clone());
        let resolved_scope_idx = self.frames.last().and_then(|f| {
            f.scopes
                .iter()
                .enumerate()
                .rev()
                .find_map(|(si, s)| s.contains_key(source).then_some(si))
        });
        let depth_now = self.frames.len();
        let mut target_depth = None;
        for (depth, frame) in self.rect_loop_frames.iter().enumerate().rev() {
            if frame.frame_depth != depth_now {
                break;
            }
            if resolved_scope_idx.is_some_and(|si| si >= frame.scope_depth) {
                break;
            }
            if frame.iteration_names.contains(&key) || frame.modified.contains(&key) {
                break;
            }
            target_depth = Some(depth);
        }
        target_depth.map(|d| (d, key))
    }

    #[inline(never)]
    fn exec_while(&mut self, stmt_id: usize, cond: &Cond, body: &[Stmt]) -> EvalResult<Control> {
        let iter_names = self
            .analysis
            .cond_vars
            .get(&(stmt_id, 0))
            .cloned()
            .unwrap_or_default();
        self.with_rect_loop(stmt_id, body, &[cond.expr()], iter_names, |ev| match cond {
            Cond::Expr(expr) => {
                while ev.eval_truth(expr)? {
                    ev.tick()?;
                    let scope = ev.take_empty_scope();
                    ev.push_block_scope(scope);
                    let step = Self::catch_loop_signal(ev.exec_stmts(body));
                    ev.pop_block_scope();
                    match step? {
                        Control::None | Control::Continue => {}
                        Control::Break => break,
                        ctrl @ Control::Return { .. } => return Ok(ctrl),
                    }
                }
                Ok(Control::None)
            }
            Cond::Let { pattern, value } => {
                loop {
                    let val = ev.eval_expr(value)?;
                    if matches!(val, Value::Null) {
                        break;
                    }
                    ev.tick()?;
                    let mut scope = ev.take_empty_scope();
                    bind_simple_pattern(pattern, val.fork_if_shared(), &mut scope, value.line)?;
                    ev.push_block_scope(scope);
                    let step = Self::catch_loop_signal(ev.exec_stmts(body));
                    ev.pop_block_scope();
                    match step? {
                        Control::None | Control::Continue => {}
                        Control::Break => break,
                        ctrl @ Control::Return { .. } => return Ok(ctrl),
                    }
                }
                Ok(Control::None)
            }
        })
    }

    #[inline(never)]
    fn exec_match_stmt(
        &mut self,
        stmt_id: usize,
        line: u32,
        subject: &Expr,
        arms: &[MatchStmtArm],
    ) -> EvalResult<Control> {
        let subj_val = self.eval_expr(subject)?;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let mut bindings = self.take_empty_scope();
            let arm_vars = self.analysis.match_stmt_vars.get(&(stmt_id, arm_idx));
            if self.match_pat(&arm.pat, arm_vars, &subj_val, &mut bindings, arm.line)? {
                self.push_block_scope(bindings);
                let guard_res = match &arm.guard {
                    Some(g) => self.eval_truth(g),
                    None => Ok(true),
                };
                match guard_res {
                    Ok(true) => {
                        let res = self.exec_stmts(&arm.body);
                        self.pop_block_scope();
                        return res;
                    }
                    Ok(false) => {
                        self.pop_block_scope();
                    }
                    Err(e) => {
                        self.pop_block_scope();
                        return Err(e);
                    }
                }
            } else {
                self.recycle_scope(bindings);
            }
        }
        Err(EvalError::runtime(line, "ни один вариант match не подошёл"))
    }

    #[inline(never)]
    fn exec_assert(&mut self, expr: &Expr, line: u32) -> EvalResult<()> {
        if let ExprKind::Compare { first, rest } = &expr.kind
            && let [(op, rhs)] = rest.as_slice()
        {
            if matches!(op, CmpOp::In | CmpOp::NotIn) {
                let negated = *op == CmpOp::NotIn;
                let op_str = if negated { "not in" } else { "in" };
                let item = self.eval_expr(first)?;
                if let ExprKind::Range {
                    start,
                    stop,
                    inclusive,
                } = &rhs.kind
                {
                    let a = ordinal(&self.eval_expr(start)?, line)?;
                    let b = ordinal(&self.eval_expr(stop)?, line)?;
                    let x = ordinal(&item, line)?;
                    let inside = stdlib::in_range(x, a, b, *inclusive);
                    let ok = if negated { !inside } else { inside };
                    if !ok {
                        let dots = if *inclusive { "..=" } else { ".." };
                        return Err(EvalError::runtime(
                            line,
                            format!("assert не выполнено: {x} {op_str} {a}{dots}{b}"),
                        ));
                    }
                    return Ok(());
                }
                let container = self.eval_expr(rhs)?;
                let inside = self.eval_contains(&item, &container, line)?;
                let ok = if negated { !inside } else { inside };
                if !ok {
                    let item_s = self.eval_to_str(&item, line)?;
                    let cont_s = self.eval_to_str(&container, line)?;
                    return Err(EvalError::runtime(
                        line,
                        format!("assert не выполнено: {item_s} {op_str} {cont_s}"),
                    ));
                }
                return Ok(());
            }
            let left = self.eval_expr(first)?;
            let right = self.eval_expr(rhs)?;
            let ok = self.eval_scalar_cmp(*op, &left, &right, line)?;
            if !ok {
                let op_str = match op {
                    CmpOp::Eq => "==",
                    CmpOp::Ne => "!=",
                    CmpOp::Lt => "<",
                    CmpOp::Le => "<=",
                    CmpOp::Gt => ">",
                    CmpOp::Ge => ">=",
                    _ => unreachable!(),
                };
                let left_s = self.eval_to_str(&left, line)?;
                let right_s = self.eval_to_str(&right, line)?;
                return Err(EvalError::runtime(
                    line,
                    format!("assert не выполнено: {left_s} {op_str} {right_s}"),
                ));
            }
            return Ok(());
        }
        if !self.eval_truth(expr)? {
            return Err(EvalError::runtime(line, "assert не выполнено"));
        }
        Ok(())
    }

    fn assign_target(&mut self, target: &Expr, value: Value, line: u32) -> EvalResult<()> {
        if let ExprKind::Attr { recv, name } = &target.kind
            && let Some(host) = self.host
            && let Type::Struct { id, .. } = self.effective_type(recv)
            && let Some(&(module, _)) = self.struct_names.get(&id)
            && self.host_modules.contains(&module)
        {
            let receiver = self.eval_expr(recv)?;
            host.call_in(module, &format!("set:{name}"), &[receiver, value])
                .map_err(|e| EvalError::runtime(line, e))?;
            return Ok(());
        }
        match &target.kind {
            ExprKind::Name(name) => {
                self.assign_var(name, value);
                Ok(())
            }
            ExprKind::Tuple(parts) => self.assign_tuple_targets(parts, value, line),
            ExprKind::Index { .. } | ExprKind::Attr { .. } | ExprKind::Unwrap(_) => {
                let place = self
                    .resolve_place(target)?
                    .ok_or_else(|| EvalError::runtime(line, "недопустимая цель присваивания"))?;
                self.write_place(&place, value)
            }
            _ => Err(EvalError::runtime(line, "недопустимая цель присваивания")),
        }
    }

    fn assign_tuple_targets(
        &mut self,
        targets: &[Expr],
        value: Value,
        line: u32,
    ) -> EvalResult<()> {
        let items: Vec<Value> = match value {
            Value::Tuple(rc) => Rc::unwrap_or_clone(rc),
            Value::List(rc) => {
                if rc.len() != targets.len() {
                    return Err(EvalError::runtime(
                        line,
                        format!(
                            "список нельзя разобрать на {} части: в нём {}",
                            targets.len(),
                            rc.len()
                        ),
                    ));
                }
                Rc::unwrap_or_clone(rc)
            }
            _ => {
                return Err(EvalError::runtime(
                    line,
                    "значение нельзя распаковать в кортеж",
                ));
            }
        };
        for (t, v) in targets.iter().zip(items) {
            self.assign_target(t, v, line)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn exec_aug_assign(
        &mut self,
        target: &Expr,
        op: BinOp,
        value: &Expr,
        line: u32,
    ) -> EvalResult<()> {
        let res_ty = self.expr_type(target);

        // 1. Plain variable `x += rhs`: read old value BEFORE evaluating `rhs`, then `assign_var`
        //    (preserving `notify_rebind` for active `for` loop source watchers!).
        if let ExprKind::Name(name) = &target.kind {
            let cur_val = self.lookup_var(name, target.line)?;
            let rhs_val = self.eval_expr(value)?;
            let new_val = self.apply_binop(op, cur_val, rhs_val, &res_ty, line)?;
            self.assign_aug_var(name, new_val);
            return Ok(());
        }

        // 2. Dict with lazy default `m[k, default=d] += rhs`:
        //    resolve `recv` -> eval `index` -> read `existing` -> lazy `default` -> THEN eval `rhs`.
        if let ExprKind::IndexDefault {
            recv,
            index,
            default,
        } = &target.kind
        {
            if let Some(place) = self.resolve_place(recv)? {
                let key_val = self.eval_expr(index)?;
                let key = OrdValue(key_val);
                let container = self.read_place(&place)?;
                let existing = match &container {
                    Value::Dict(map) => map.get(&key).cloned(),
                    _ => return Err(EvalError::runtime(line, "ожидался словарь")),
                };
                drop(container);
                let cur = match existing {
                    Some(v) => v,
                    None => self.eval_expr(default)?,
                };
                let rhs_val = self.eval_expr(value)?;
                let updated = self.apply_binop(op, cur, rhs_val, &res_ty, line)?;
                let mut new_dict_entry = false;
                self.with_place_mut(&place, |c| match c {
                    Value::Dict(rc) => {
                        if !rc.contains_key(&key) {
                            let new_bytes =
                                (rc.len().saturating_add(1)).saturating_mul(BTREE_MAP_ENTRY_BYTES);
                            check_single_alloc(new_bytes, "dict", line)?;
                            new_dict_entry = true;
                        }
                        Rc::make_mut(rc).insert(key, updated);
                        Ok(())
                    }
                    _ => Err(EvalError::runtime(line, "ожидался словарь")),
                })?;
                if new_dict_entry {
                    self.reserve_bytes(BTREE_MAP_ENTRY_BYTES, "dict", line)?;
                }
                return Ok(());
            } else {
                // Non-lvalue receiver (e.g. `{"a": 1}["a", default=0] += 1`)
                let recv_val = self.eval_expr(recv)?;
                let key_val = self.eval_expr(index)?;
                let key = OrdValue(key_val);
                let existing = match &recv_val {
                    Value::Dict(map) => map.get(&key).cloned(),
                    _ => return Err(EvalError::runtime(line, "ожидался словарь")),
                };
                let cur = match existing {
                    Some(v) => v,
                    None => self.eval_expr(default)?,
                };
                let rhs_val = self.eval_expr(value)?;
                let _updated = self.apply_binop(op, cur, rhs_val, &res_ty, line)?;
                return Ok(());
            }
        }

        // 3. Indexed/unwrapped place `xs[i] += rhs`, `m[k] += rhs`, `a[i][j] += rhs`, `q![i] += rhs`
        //    (including non-lvalue receivers like `[10, 20][0] += 1` or `[10][5] += step()`).
        if let Some(place) = self.resolve_place(target)? {
            let cur_val = self.read_place(&place)?;
            let rhs_val = self.eval_expr(value)?;
            let new_val = self.apply_binop(op, cur_val, rhs_val, &res_ty, line)?;
            return self.write_place(&place, new_val);
        }

        if let ExprKind::Index { recv, index } = &target.kind {
            let recv_val = self.eval_expr(recv)?;
            let idx_val = self.eval_expr(index)?;
            let cur_val = self.eval_index(recv_val, idx_val, target.line)?;
            let rhs_val = self.eval_expr(value)?;
            let _new_val = self.apply_binop(op, cur_val, rhs_val, &res_ty, line)?;
            return Ok(());
        }

        if let ExprKind::Attr { recv, name } = &target.kind {
            let recv_val = self.eval_expr(recv)?;
            if let Value::Struct(obj) = &recv_val
                && let Some(host) = self.host
                && self.host_modules.contains(&obj.module_id)
            {
                let cur_val = host
                    .call_in(
                        obj.module_id,
                        &format!("get:{name}"),
                        std::slice::from_ref(&recv_val),
                    )
                    .map_err(|e| EvalError::runtime(line, e))?;
                let rhs_val = self.eval_expr(value)?;
                let new_val = self.apply_binop(op, cur_val, rhs_val, &res_ty, line)?;
                host.call_in(obj.module_id, &format!("set:{name}"), &[recv_val, new_val])
                    .map_err(|e| EvalError::runtime(line, e))?;
                return Ok(());
            }
            let cur_val = match &recv_val {
                Value::Struct(s) => s
                    .fields
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
                    .ok_or_else(|| {
                        EvalError::runtime(line, format!("неизвестное поле «{name}»"))
                    })?,
                _ => {
                    return Err(EvalError::runtime(
                        line,
                        format!("неизвестное поле «{name}»"),
                    ));
                }
            };
            let rhs_val = self.eval_expr(value)?;
            let _new_val = self.apply_binop(op, cur_val, rhs_val, &res_ty, line)?;
            return Ok(());
        }

        Err(EvalError::runtime(line, "недопустимая цель присваивания"))
    }

    #[inline(never)]
    fn exec_for(
        &mut self,
        stmt: &Stmt,
        pattern: &Pattern,
        iter: &Expr,
        body: &[Stmt],
    ) -> EvalResult<Control> {
        let iter_names = self
            .analysis
            .loop_vars
            .get(&stmt.id)
            .cloned()
            .unwrap_or_default();
        self.loop_depth += 1;
        let result = self.with_rect_loop(stmt.id, body, &[iter], iter_names, |ev| {
            ev.exec_for_inner(stmt, pattern, iter, body)
        });
        self.loop_depth -= 1;
        if self.loop_depth == 0
            && self.max_steps == u32::MAX
            && let Some(host) = self.host
        {
            host.loop_progress(0, 0);
        }
        result
    }

    fn exec_for_inner(
        &mut self,
        stmt: &Stmt,
        pattern: &Pattern,
        iter: &Expr,
        body: &[Stmt],
    ) -> EvalResult<Control> {
        // Fast path: range `a..b`, `a..=b`, `range(n)`, `range(a, b[, step])`
        if let Some(LoopRange {
            start,
            stop,
            step,
            inclusive,
            chars,
        }) = self.try_eval_range_iter(iter)?
        {
            let mut idx: i64 = 0;
            let mut cur = i128::from(start);
            let stop128 = i128::from(stop);
            let step128 = i128::from(step);
            let progress = self
                .host
                .filter(|_| self.loop_depth == 1 && self.max_steps == u32::MAX);
            let span = start.abs_diff(stop);
            let stride = step.unsigned_abs().max(1);
            let total = if inclusive {
                (span / stride).saturating_add(1)
            } else {
                span.div_ceil(stride)
            };
            let two_names =
                matches!(pattern, Pattern::Tuple { parts, paren: false } if parts.len() == 2);
            loop {
                let cond = if inclusive {
                    cur <= stop128
                } else if step128 > 0 {
                    cur < stop128
                } else {
                    cur > stop128
                };
                if !cond {
                    break;
                }
                if let Some(host) = progress {
                    host.loop_progress(idx as u64, total);
                }
                self.tick()?;
                let cur_i64 = cur as i64;
                let mut scope = HashMap::new();
                if two_names {
                    if let Pattern::Tuple { parts, .. } = pattern {
                        bind_simple_pattern(&parts[0], Value::Int(idx), &mut scope, stmt.line)?;
                        bind_simple_pattern(
                            &parts[1],
                            range_item(cur_i64, chars),
                            &mut scope,
                            stmt.line,
                        )?;
                    }
                } else {
                    bind_simple_pattern(
                        pattern,
                        range_item(cur_i64, chars),
                        &mut scope,
                        stmt.line,
                    )?;
                }
                self.frames.last_mut().unwrap().scopes.push(scope);
                let ctrl = Self::catch_loop_signal(self.exec_stmts(body));
                self.frames.last_mut().unwrap().scopes.pop();
                match ctrl? {
                    Control::None | Control::Continue => {}
                    Control::Break => break,
                    ctrl @ Control::Return { .. } => return Ok(ctrl),
                }
                cur += step128;
                idx += 1;
            }
            return Ok(Control::None);
        }

        let iter_ty = self.effective_type(iter);
        let iter_is_bytes_or_slice = matches!(
            iter_ty,
            Type::Bytes | Type::Slice { .. } | Type::Array { .. }
        );
        let elem_ty = self
            .analysis
            .loop_elements
            .get(&stmt.id)
            .cloned()
            .unwrap_or(Type::Unit);

        // Check if `iter` is a variable name referring to a List or Dict (so live in-place
        // mutations are visible while rebinding continues iterating the original container).
        let live_source: Option<(WatcherRoot, String, bool)> =
            if let ExprKind::Name(name) = &iter.kind {
                if matches!(iter_ty, Type::List(_) | Type::Dict(..)) {
                    let frame_idx = self.frames.len() - 1;
                    let frame = &self.frames[frame_idx];
                    let mut root = None;
                    for (si, s) in frame.scopes.iter().enumerate().rev() {
                        if s.contains_key(name) {
                            root = Some(WatcherRoot::FrameScope {
                                frame_idx,
                                scope_idx: si,
                            });
                            break;
                        }
                    }
                    if root.is_none()
                        && let Some(cl) = &frame.captured_locals
                        && cl.borrow().contains_key(name)
                    {
                        root = Some(WatcherRoot::CapturedLocal { frame_idx });
                    }
                    if root.is_none() && Self::frame_is_root(frame) {
                        if let Some(cc) = &frame.captured_common {
                            if cc.borrow().contains_key(name) {
                                root = Some(WatcherRoot::CapturedCommon { frame_idx });
                            }
                        } else if self.common_vars.contains_key(name) {
                            root = Some(WatcherRoot::Common);
                        }
                    }
                    root.map(|r| (r, name.clone(), matches!(iter_ty, Type::Dict(..))))
                } else {
                    None
                }
            } else {
                None
            };

        if let Some((live_root, var_name, is_dict)) = live_source {
            let read_current = |ev: &Self, watcher_idx: usize| -> Option<Value> {
                if let Some(saved) = &ev.loop_watchers[watcher_idx].saved {
                    return Some(saved.clone());
                }
                match live_root {
                    WatcherRoot::FrameScope {
                        frame_idx,
                        scope_idx,
                    } => ev.frames[frame_idx].scopes[scope_idx]
                        .get(&var_name)
                        .cloned(),
                    WatcherRoot::CapturedLocal { frame_idx } => ev.frames[frame_idx]
                        .captured_locals
                        .as_ref()
                        .and_then(|cl| cl.borrow().get(&var_name).cloned()),
                    WatcherRoot::CapturedCommon { frame_idx } => ev.frames[frame_idx]
                        .captured_common
                        .as_ref()
                        .and_then(|cc| cc.borrow().get(&var_name).cloned()),
                    WatcherRoot::Common => ev.common_vars.get(&var_name).cloned(),
                }
            };

            let watcher_idx = self.loop_watchers.len();
            self.loop_watchers.push(LoopSourceWatcher {
                root: live_root,
                name: var_name.clone(),
                saved: None,
            });

            let dict_keys: Option<Vec<OrdValue>> = if is_dict {
                match read_current(self, watcher_idx) {
                    Some(Value::Dict(m)) => Some(m.keys().cloned().collect()),
                    _ => Some(Vec::new()),
                }
            } else {
                None
            };

            let mut idx = 0usize;
            let result = (|| -> EvalResult<Control> {
                loop {
                    self.tick()?;
                    let elem_opt = if let Some(keys) = &dict_keys {
                        if idx >= keys.len() {
                            None
                        } else {
                            let k = &keys[idx];
                            let val_opt = match read_current(self, watcher_idx) {
                                Some(Value::Dict(m)) => m.get(k).cloned(),
                                _ => None,
                            };
                            Some(IterItem::DictEntry {
                                key: k.0.clone(),
                                value: val_opt,
                            })
                        }
                    } else {
                        match read_current(self, watcher_idx) {
                            Some(Value::List(xs)) if idx < xs.len() => {
                                Some(IterItem::Elem(xs[idx].clone().fork_if_shared()))
                            }
                            _ => None,
                        }
                    };

                    let Some(item) = elem_opt else {
                        break;
                    };

                    let mut scope = HashMap::new();
                    bind_loop_pattern(
                        pattern,
                        &elem_ty,
                        iter_is_bytes_or_slice,
                        idx as i64,
                        item,
                        &mut scope,
                        stmt.line,
                    )?;
                    idx += 1;
                    self.frames.last_mut().unwrap().scopes.push(scope);
                    let ctrl = Self::catch_loop_signal(self.exec_stmts(body));
                    self.frames.last_mut().unwrap().scopes.pop();
                    match ctrl? {
                        Control::None | Control::Continue => {}
                        Control::Break => break,
                        ctrl @ Control::Return { .. } => return Ok(ctrl),
                    }
                }
                Ok(Control::None)
            })();
            self.loop_watchers.pop();
            return result;
        }

        // Standard evaluated iterable (List, Str, Dict, Set, Grid, Bits)
        let iter_val = self.eval_expr(iter)?;
        let items = self.collect_iter_items(iter_val, stmt.line)?;
        for (idx, item) in items.into_iter().enumerate() {
            self.tick()?;
            let mut scope = HashMap::new();
            bind_loop_pattern(
                pattern,
                &elem_ty,
                iter_is_bytes_or_slice,
                idx as i64,
                item,
                &mut scope,
                stmt.line,
            )?;
            self.frames.last_mut().unwrap().scopes.push(scope);
            let ctrl = Self::catch_loop_signal(self.exec_stmts(body));
            self.frames.last_mut().unwrap().scopes.pop();
            match ctrl? {
                Control::None | Control::Continue => {}
                Control::Break => break,
                ctrl @ Control::Return { .. } => return Ok(ctrl),
            }
        }
        Ok(Control::None)
    }

    fn try_eval_range_iter(&mut self, iter: &Expr) -> EvalResult<Option<LoopRange>> {
        let line = iter.line;
        let (start, stop, step, inclusive) = match &iter.kind {
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => (self.eval_expr(start)?, self.eval_expr(stop)?, 1, *inclusive),
            ExprKind::Call { func, args }
                if matches!(&func.kind,ExprKind::Name(n) if n=="range")
                    && !self.analysis.names.contains_key(&func.id)
                    && self.resolve_user_fn("range").is_none() =>
            {
                let (start, stop, step) = match args.as_slice() {
                    [stop] => (Value::Int(0), self.eval_expr(&stop.value)?, 1),
                    [start, stop] => (
                        self.eval_expr(&start.value)?,
                        self.eval_expr(&stop.value)?,
                        1,
                    ),
                    [start, stop, step] => (
                        self.eval_expr(&start.value)?,
                        self.eval_expr(&stop.value)?,
                        self.eval_expr(&step.value)?.as_int(line)?,
                    ),
                    _ => {
                        return Err(EvalError::runtime(
                            line,
                            "range принимает от 1 до 3 аргументов",
                        ));
                    }
                };
                if step == 0 {
                    return Err(EvalError::runtime(
                        line,
                        "range: шаг не может быть равен нулю",
                    ));
                }
                (start, stop, step, false)
            }
            _ => return Ok(None),
        };
        let chars = matches!(start, Value::Char(_));
        Ok(Some(LoopRange {
            start: ordinal(&start, line)?,
            stop: ordinal(&stop, line)?,
            step,
            inclusive,
            chars,
        }))
    }

    // -----------------------------------------------------------------------
    // Expressions
    // -----------------------------------------------------------------------

    fn eval_truth(&mut self, expr: &Expr) -> EvalResult<bool> {
        let val = self.eval_expr(expr)?;
        Ok(val.is_truthy())
    }

    #[inline(never)]
    fn resolve_lowered<'b>(analysis: &'b Analysis, mut expr: &'b Expr) -> &'b Expr {
        while let Some(low) = analysis.lowered.get(&expr.id) {
            expr = low;
        }
        expr
    }

    #[inline(never)]
    fn eval_arg_expr(&mut self, expr: &Expr) -> EvalResult<Value> {
        if self.has_lowered {
            let low = Self::resolve_lowered(self.analysis, expr);
            self.eval_expr(low)
        } else {
            self.eval_expr(expr)
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> EvalResult<Value> {
        let line = expr.line;
        match &expr.kind {
            ExprKind::Int { neg, mag } => Ok(self.eval_int_lit(expr.id, *neg, *mag)),
            ExprKind::Float(x) => Ok(self.eval_float_lit(expr.id, *x)),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Null => Ok(Value::Null),
            ExprKind::Name(name) => self.eval_name_expr(expr.id, name, line),
            ExprKind::Not(operand) => self.eval_truth(operand).map(|b| Value::Bool(!b)),
            ExprKind::Boolean { op, operands } => self.eval_boolean(*op, operands),
            ExprKind::Binary { op, lhs, rhs } => self.eval_binary(expr, *op, lhs, rhs),
            ExprKind::Compare { first, rest } => self.eval_compare(expr, first, rest),
            ExprKind::Unwrap(inner) => self.eval_unwrap(inner, line),
            ExprKind::Coalesce { lhs, rhs } => self.eval_coalesce(lhs, rhs),
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => self.eval_if_exp(cond, then, otherwise),
            ExprKind::Index { recv, index } => self.eval_index_expr(recv, index, line),
            ExprKind::Call { func, args } => self.eval_call(expr, func, args),
            ExprKind::Method { recv, name, args } => self.eval_method(expr, recv, name, args),
            _ => self.eval_expr_complex(expr),
        }
    }

    #[inline(never)]
    fn eval_float_lit(&self, expr_id: usize, x: f64) -> Value {
        let ty = self
            .analysis
            .expr_types
            .get(&expr_id)
            .map(|raw| self.analysis.table.resolve_default(raw));
        if matches!(ty, Some(Type::F32))
            || matches!(&ty, Some(Type::Opt(inner)) if **inner == Type::F32)
        {
            Value::F32(x as f32)
        } else {
            Value::Float(x)
        }
    }

    #[inline(never)]
    fn eval_name_expr(&self, expr_id: usize, name: &str, line: u32) -> EvalResult<Value> {
        if let Some(ResolvedRef::ModConst {
            module_id,
            name: cname,
        }) = self.analysis.resolved_refs.get(&expr_id)
        {
            return self
                .module_consts
                .get(&(*module_id, cname.clone()))
                .cloned()
                .ok_or_else(|| {
                    EvalError::runtime(line, format!("неизвестная константа «{cname}»"))
                });
        }
        self.lookup_var(name, line)
    }

    #[inline(never)]
    fn eval_int_lit(&self, expr_id: usize, neg: bool, mag: u128) -> Value {
        let ty = self
            .analysis
            .expr_types
            .get(&expr_id)
            .map(|raw| self.analysis.table.resolve_default(raw));
        let inner_ty = match &ty {
            Some(Type::Opt(inner)) => Some(inner.as_ref()),
            Some(other) => Some(other),
            None => None,
        };
        match inner_ty {
            Some(Type::Float) => {
                let f = if neg { -(mag as f64) } else { mag as f64 };
                Value::Float(f)
            }
            Some(Type::F32) => {
                let f = if neg { -(mag as f64) } else { mag as f64 };
                Value::F32(f as f32)
            }
            Some(Type::I8) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::I8, neg, mag)),
            Some(Type::I16) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::I16, neg, mag)),
            Some(Type::I32) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::I32, neg, mag)),
            Some(Type::I128) => {
                Value::sized_int(SizedIntVal::from_lit(SizedIntKind::I128, neg, mag))
            }
            Some(Type::Isize) => {
                Value::sized_int(SizedIntVal::from_lit(SizedIntKind::Isize, neg, mag))
            }
            Some(Type::U8) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::U8, neg, mag)),
            Some(Type::U16) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::U16, neg, mag)),
            Some(Type::U32) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::U32, neg, mag)),
            Some(Type::U64) => Value::sized_int(SizedIntVal::from_lit(SizedIntKind::U64, neg, mag)),
            Some(Type::U128) => {
                Value::sized_int(SizedIntVal::from_lit(SizedIntKind::U128, neg, mag))
            }
            Some(Type::Usize) => {
                Value::sized_int(SizedIntVal::from_lit(SizedIntKind::Usize, neg, mag))
            }
            _ => {
                let signed = if neg {
                    (mag as u64).wrapping_neg() as i64
                } else {
                    mag as i64
                };
                Value::Int(signed)
            }
        }
    }

    #[inline(never)]
    fn eval_boolean(&mut self, op: BoolOp, operands: &[Expr]) -> EvalResult<Value> {
        for operand in operands {
            let t = self.eval_truth(operand)?;
            match (op, t) {
                (BoolOp::And, false) => return Ok(Value::Bool(false)),
                (BoolOp::Or, true) => return Ok(Value::Bool(true)),
                _ => {}
            }
        }
        Ok(Value::Bool(matches!(op, BoolOp::And)))
    }

    fn eval_binary(&mut self, expr: &Expr, op: BinOp, lhs: &Expr, rhs: &Expr) -> EvalResult<Value> {
        let left = self.eval_expr(lhs)?;
        let right = self.eval_expr(rhs)?;
        self.eval_binary_op(expr, op, left, right)
    }

    #[inline(never)]
    fn eval_binary_op(
        &mut self,
        expr: &Expr,
        op: BinOp,
        left: Value,
        right: Value,
    ) -> EvalResult<Value> {
        let res_ty = self.expr_type(expr);
        self.apply_binop(op, left, right, &res_ty, expr.line)
    }

    fn eval_unwrap(&mut self, inner: &Expr, line: u32) -> EvalResult<Value> {
        let v = self.eval_expr(inner)?;
        if matches!(v, Value::Null) {
            return Err(EvalError::runtime(line, "разыменование null через «!»"));
        }
        Ok(v)
    }

    fn eval_coalesce(&mut self, lhs: &Expr, rhs: &Expr) -> EvalResult<Value> {
        let v = self.eval_expr(lhs)?;
        if matches!(v, Value::Null) {
            self.eval_expr(rhs)
        } else {
            Ok(v)
        }
    }

    fn eval_if_exp(&mut self, cond: &Expr, then: &Expr, otherwise: &Expr) -> EvalResult<Value> {
        if self.eval_truth(cond)? {
            self.eval_expr(then)
        } else {
            self.eval_expr(otherwise)
        }
    }

    fn eval_index_expr(&mut self, recv: &Expr, index: &Expr, line: u32) -> EvalResult<Value> {
        let r = self.eval_expr(recv)?;
        let idx = self.eval_expr(index)?;
        self.eval_index(r, idx, line)
    }

    #[inline(never)]
    fn eval_expr_complex(&mut self, expr: &Expr) -> EvalResult<Value> {
        let line = expr.line;
        match &expr.kind {
            ExprKind::TemplateArg { ordinary, .. } => {
                let value = self.analysis.lowered.get(&expr.id).unwrap_or(ordinary);
                self.eval_expr(value)
            }
            ExprKind::Str(s) => {
                let ty = self.expr_type(expr);
                if matches!(ty, Type::Char)
                    || matches!(&ty, Type::Opt(inner) if **inner == Type::Char)
                {
                    let c = s
                        .chars()
                        .next()
                        .ok_or_else(|| EvalError::runtime(line, "пустой символьный литерал"))?;
                    Ok(Value::Char(c))
                } else {
                    Ok(Value::str(s.clone()))
                }
            }
            ExprKind::Attr { recv, name } => {
                let r = self.eval_expr(recv)?;
                if let Value::Struct(obj) = &r
                    && let Some(host) = self.host
                    && self.host_modules.contains(&obj.module_id)
                {
                    return host
                        .call_in(obj.module_id, &format!("get:{name}"), &[r])
                        .map_err(|e| EvalError::runtime(line, e));
                }
                match (&r, name.as_str()) {
                    (Value::Grid(g), "w") => Ok(Value::Int(g.w as i64)),
                    (Value::Grid(g), "h") => Ok(Value::Int(g.h as i64)),
                    (Value::Grid(g), "rows") => {
                        let bytes = g.h.saturating_mul(size_of::<Value>().saturating_add(g.w));
                        check_single_alloc(bytes, "rows", line)?;
                        self.reserve_bytes(bytes, "rows", line)?;
                        Ok(Value::list(g.rows().into_iter().map(Value::str).collect()))
                    }
                    (Value::Grid(g), "cols") => {
                        let bytes = g.w.saturating_mul(size_of::<Value>().saturating_add(g.h));
                        check_single_alloc(bytes, "cols", line)?;
                        self.reserve_bytes(bytes, "cols", line)?;
                        Ok(Value::list(g.cols().into_iter().map(Value::str).collect()))
                    }
                    (Value::Bits(b), "empty") => Ok(Value::Bool(b.is_empty())),
                    (Value::Geom(g), field) => crate::geom::eval_geom_attr(g, field, line),
                    (Value::Struct(s), field) => s
                        .fields
                        .iter()
                        .find(|(k, _)| k == field)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| {
                            EvalError::runtime(line, format!("неизвестное поле «{name}»"))
                        }),
                    _ => Err(EvalError::runtime(
                        line,
                        format!("неизвестное поле «{name}»"),
                    )),
                }
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item)?.fork_if_shared());
                }
                Ok(Value::tuple(out))
            }
            ExprKind::List(items) => {
                self.reserve_bytes(items.len().saturating_mul(size_of::<Value>()), "list", line)?;
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item)?.fork_if_shared());
                }
                Ok(Value::list(out))
            }
            ExprKind::Set(items) => {
                self.reserve_bytes(
                    items.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                    "set",
                    line,
                )?;
                let mut out = BTreeSet::new();
                for item in items {
                    out.insert(OrdValue(self.eval_expr(item)?));
                }
                Ok(Value::set(out))
            }
            ExprKind::Dict(pairs) => {
                self.reserve_bytes(
                    pairs.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    "dict",
                    line,
                )?;
                let mut out = BTreeMap::new();
                for (k, v) in pairs {
                    let kv = self.eval_expr(k)?;
                    let vv = self.eval_expr(v)?.fork_if_shared();
                    out.insert(OrdValue(kv), vv);
                }
                Ok(Value::dict(out))
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => {
                if let ExprKind::Int { neg: false, mag } = &operand.kind {
                    return Ok(self.eval_int_lit(expr.id, true, *mag));
                }
                let v = self.eval_expr(operand)?;
                let overflow = self.overflow;
                let neg_elem = |item: &Value, label: &str| -> EvalResult<Value> {
                    match item {
                        Value::Int(n) => {
                            let neg = match overflow {
                                OverflowPolicy::Checked => n.checked_neg().ok_or_else(|| {
                                    EvalError::runtime(line, "переполнение при отрицании")
                                })?,
                                OverflowPolicy::Saturating => n.saturating_neg(),
                                OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => {
                                    n.wrapping_neg()
                                }
                            };
                            Ok(Value::Int(neg))
                        }
                        Value::SizedInt(s) => stdlib::sized_int_neg(s, overflow, line),
                        Value::Float(x) => Ok(Value::Float(-x)),
                        Value::F32(x) => Ok(Value::F32(-x)),
                        _ => Err(EvalError::runtime(line, label)),
                    }
                };
                match v {
                    Value::Int(n) => {
                        let neg = match self.overflow {
                            OverflowPolicy::Checked => n.checked_neg().ok_or_else(|| {
                                EvalError::runtime(line, "переполнение при отрицании")
                            })?,
                            OverflowPolicy::Saturating => n.saturating_neg(),
                            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => {
                                n.wrapping_neg()
                            }
                        };
                        Ok(Value::Int(neg))
                    }
                    Value::SizedInt(s) => stdlib::sized_int_neg(&s, self.overflow, line),
                    Value::Float(x) => Ok(Value::Float(-x)),
                    Value::F32(x) => Ok(Value::F32(-x)),
                    Value::Tuple(xs) if xs.len() == 2 || xs.len() == 3 => {
                        let mut out = Vec::with_capacity(xs.len());
                        for item in xs.iter() {
                            out.push(neg_elem(item, "унарный минус для нечислового кортежа")?);
                        }
                        Ok(Value::tuple(out))
                    }
                    Value::List(xs) => {
                        self.reserve_bytes(
                            xs.len().saturating_mul(size_of::<Value>()),
                            "neg",
                            line,
                        )?;
                        let mut out = Vec::with_capacity(xs.len());
                        for item in xs.iter() {
                            out.push(neg_elem(item, "унарный минус для нечислового списка")?);
                        }
                        Ok(Value::list(out))
                    }
                    _ => Err(EvalError::runtime(line, "унарный минус требует число")),
                }
            }
            ExprKind::Range {
                start,
                stop,
                inclusive,
            } => {
                let a = self.eval_expr(start)?;
                let b = self.eval_expr(stop)?;
                self.materialize_range(
                    ordinal(&a, line)?,
                    ordinal(&b, line)?,
                    *inclusive,
                    matches!(a, Value::Char(_)),
                    line,
                )
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                let r = self.eval_expr(recv)?;
                let idx = self.eval_expr(index)?;
                match r {
                    Value::Dict(map) => match map.get(&OrdValue(idx)) {
                        Some(v) => Ok(v.clone()),
                        None => self.eval_expr(default),
                    },
                    _ => Err(EvalError::runtime(
                        line,
                        "индексация с default= требует словарь",
                    )),
                }
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                let r = self.eval_expr(recv)?;
                let s = match start {
                    Some(e) => Some(self.eval_expr(e)?.as_int(line)?),
                    None => None,
                };
                let e = match stop {
                    Some(ex) => Some(self.eval_expr(ex)?.as_int(line)?),
                    None => None,
                };
                let st = match step {
                    Some(st_expr) => Some(self.eval_expr(st_expr)?.as_int(line)?),
                    None => None,
                };
                match r {
                    Value::List(xs) => match st {
                        None | Some(1) => {
                            let range = stdlib::slice_range(xs.len(), s, e);
                            self.reserve_bytes(
                                range.len().saturating_mul(size_of::<Value>()),
                                "slice",
                                line,
                            )?;
                            Ok(Value::list(
                                xs[range]
                                    .iter()
                                    .cloned()
                                    .map(Value::fork_if_shared)
                                    .collect(),
                            ))
                        }
                        Some(step_val) => {
                            let (mut cur, stride, count) =
                                stdlib::stepped_slice_bounds(xs.len(), s, e, step_val, line)?;
                            let bytes = count.saturating_mul(size_of::<Value>());
                            check_single_alloc(bytes, "slice", line)?;
                            self.reserve_bytes(bytes, "slice", line)?;
                            let mut out = Vec::with_capacity(count);
                            for _ in 0..count {
                                let idx = usize::try_from(cur)
                                    .expect("индекс пошагового среза помещается в usize");
                                out.push(xs[idx].clone().fork_if_shared());
                                cur += stride;
                            }
                            Ok(Value::list(out))
                        }
                    },
                    Value::Str(text) => {
                        let char_len = text.chars().count();
                        match st {
                            None | Some(1) => {
                                let range = stdlib::slice_range(char_len, s, e);
                                if range.is_empty() {
                                    Ok(Value::str(String::new()))
                                } else {
                                    let mut start_byte = text.len();
                                    let mut end_byte = text.len();
                                    for (ci, (bi, _)) in text.char_indices().enumerate() {
                                        if ci == range.start {
                                            start_byte = bi;
                                        }
                                        if ci == range.end {
                                            end_byte = bi;
                                            break;
                                        }
                                    }
                                    let byte_len = end_byte.saturating_sub(start_byte);
                                    check_single_alloc(byte_len, "slice", line)?;
                                    self.reserve_bytes(byte_len, "slice", line)?;
                                    Ok(Value::str(&text[start_byte..end_byte]))
                                }
                            }
                            Some(step_val) => {
                                let (cur, stride, count) =
                                    stdlib::stepped_slice_bounds(char_len, s, e, step_val, line)?;
                                let est_bytes = count.saturating_mul(4).min(text.len());
                                check_single_alloc(est_bytes, "slice", line)?;
                                self.reserve_bytes(est_bytes, "slice", line)?;
                                let mut sliced = String::with_capacity(est_bytes);
                                if count > 0 {
                                    if stride > 0 {
                                        let start_idx = usize::try_from(cur)
                                            .expect("индекс пошагового среза помещается в usize");
                                        let step_abs = usize::try_from(stride)
                                            .expect("шаг среза помещается в usize");
                                        let mut it = text.chars();
                                        if let Some(first) = it.nth(start_idx) {
                                            sliced.push(first);
                                            for _ in 1..count {
                                                if let Some(ch) = it.nth(step_abs - 1) {
                                                    sliced.push(ch);
                                                }
                                            }
                                        }
                                    } else {
                                        let start_idx = usize::try_from(cur)
                                            .expect("индекс пошагового среза помещается в usize");
                                        let step_abs = usize::try_from(-stride)
                                            .expect("шаг среза помещается в usize");
                                        let start_from_end = char_len - 1 - start_idx;
                                        let mut it = text.chars().rev();
                                        if let Some(first) = it.nth(start_from_end) {
                                            sliced.push(first);
                                            for _ in 1..count {
                                                if let Some(ch) = it.nth(step_abs - 1) {
                                                    sliced.push(ch);
                                                }
                                            }
                                        }
                                    }
                                }
                                Ok(Value::str(sliced))
                            }
                        }
                    }
                    Value::Bytes(bs) => match st {
                        None | Some(1) => {
                            let range = stdlib::slice_range(bs.len(), s, e);
                            self.reserve_bytes(range.len(), "slice", line)?;
                            Ok(Value::bytes(bs[range].to_vec()))
                        }
                        Some(step_val) => {
                            let (mut cur, stride, count) =
                                stdlib::stepped_slice_bounds(bs.len(), s, e, step_val, line)?;
                            check_single_alloc(count, "slice", line)?;
                            self.reserve_bytes(count, "slice", line)?;
                            let mut out = Vec::with_capacity(count);
                            for _ in 0..count {
                                let idx = usize::try_from(cur)
                                    .expect("индекс пошагового среза помещается в usize");
                                out.push(bs[idx]);
                                cur += stride;
                            }
                            Ok(Value::bytes(out))
                        }
                    },
                    _ => Err(EvalError::runtime(
                        line,
                        "срез возможен только для списка или строки",
                    )),
                }
            }
            ExprKind::Lambda { params, body } => {
                let (rc_params, rc_body) = match self.lambda_cache.get(&expr.id) {
                    Some((p, b)) => (Rc::clone(p), Rc::clone(b)),
                    None => {
                        let p: Rc<[String]> = Rc::from(params.as_slice());
                        let b: Rc<Expr> = Rc::new((**body).clone());
                        self.lambda_cache
                            .insert(expr.id, (Rc::clone(&p), Rc::clone(&b)));
                        (p, b)
                    }
                };
                let owner_section = self.current_owner_section();
                let is_stored = self.analysis.stored_lambdas.contains(&expr.id);
                let (captured_locals, captured_common) = if is_stored {
                    self.capture_stored_lambda(params, body, owner_section)
                } else {
                    (None, None)
                };
                Ok(Value::closure(Closure::new(
                    expr.id,
                    rc_params,
                    rc_body,
                    is_stored,
                    captured_locals,
                    captured_common,
                    owner_section,
                    self.frames.last().and_then(|f| f.module_id),
                )))
            }
            ExprKind::Match { subject, arms } => {
                let subj_val = self.eval_expr(subject)?;
                for (arm_idx, arm) in arms.iter().enumerate() {
                    let mut bindings = HashMap::new();
                    let arm_vars = self.analysis.match_expr_vars.get(&(expr.id, arm_idx));
                    if self.match_pat(&arm.pat, arm_vars, &subj_val, &mut bindings, arm.line)? {
                        let pushed = !bindings.is_empty();
                        if pushed {
                            self.frames.last_mut().unwrap().scopes.push(bindings);
                        }
                        let guard_res = match &arm.guard {
                            Some(g) => self.eval_truth(g),
                            None => Ok(true),
                        };
                        match guard_res {
                            Ok(true) => {
                                let res = self.eval_expr(&arm.body);
                                if pushed {
                                    self.frames.last_mut().unwrap().scopes.pop();
                                }
                                return res;
                            }
                            Ok(false) => {
                                if pushed {
                                    self.frames.last_mut().unwrap().scopes.pop();
                                }
                            }
                            Err(e) => {
                                if pushed {
                                    self.frames.last_mut().unwrap().scopes.pop();
                                }
                                return Err(e);
                            }
                        }
                    }
                }
                Err(EvalError::runtime(line, "ни один вариант match не подошёл"))
            }
            ExprKind::Comprehension {
                expr: item,
                clauses,
            } => self.eval_list_comp(expr.id, item, clauses, line),
            ExprKind::SetComp {
                expr: item,
                clauses,
            } => self.eval_set_comp(expr.id, item, clauses, line),
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => self.eval_dict_comp(expr.id, key, value, clauses, line),
            ExprKind::PipeBind(pb) => {
                self.eval_pipe_bind(expr, &pb.input, pb.optional, &pb.var, &pb.body)
            }
            ExprKind::DoBlock { stmts, result } => {
                self.eval_do_block(expr.id, stmts, result.as_deref())
            }
            ExprKind::Pipe { .. } => {
                let low = Self::resolve_lowered(self.analysis, expr);
                self.eval_expr(low)
            }
            ExprKind::StructLit { path, fields } => {
                let resolved = self.analysis.resolved_refs.get(&expr.id).cloned();
                let mut evaluated = Vec::with_capacity(fields.len());
                for (fname, fexpr) in fields {
                    evaluated.push((fname.clone(), self.eval_expr(fexpr)?.fork_if_shared()));
                }
                if let Some(ResolvedRef::EnumVariant { type_id, variant }) = resolved {
                    let (mod_id, type_name) =
                        self.enum_names.get(&type_id).cloned().unwrap_or_else(|| {
                            (ROOT_MODULE_ID, path.first().cloned().unwrap_or_default())
                        });
                    let (variant_idx, decl_order): (usize, Option<Vec<String>>) = self
                        .analysis
                        .enum_defs
                        .get(&type_id)
                        .and_then(|ed| {
                            ed.variants.iter().enumerate().find_map(|(i, (vn, vk))| {
                                if vn == &variant {
                                    let names = match vk {
                                        aoclang_core::infer::EnumVariantInfo::Struct(fs) => {
                                            Some(fs.iter().map(|(n, _, _)| n.clone()).collect())
                                        }
                                        _ => None,
                                    };
                                    Some((i, names))
                                } else {
                                    None
                                }
                            })
                        })
                        .unwrap_or((0, None));
                    let ordered = reorder_evaluated_fields(evaluated, decl_order.as_deref());
                    return Ok(Value::enum_struct_val(
                        mod_id,
                        type_name,
                        variant,
                        variant_idx,
                        ordered,
                    ));
                }
                let (mod_id, name, decl_order) = match resolved {
                    Some(ResolvedRef::StructCtor { type_id }) => {
                        let (m, n) =
                            self.struct_names.get(&type_id).cloned().unwrap_or_else(|| {
                                (ROOT_MODULE_ID, path.last().cloned().unwrap_or_default())
                            });
                        let order = self.analysis.struct_defs.get(&type_id).map(|sd| {
                            if sd.is_bitfield {
                                for (name, value) in &mut evaluated {
                                    if let Some((_, bits, _)) =
                                        sd.bitfield_fields.iter().find(|(n, _, _)| n == name)
                                    {
                                        narrow_bitfield(value, *bits);
                                    }
                                }
                            }
                            sd.fields
                                .iter()
                                .map(|(fnm, _, _)| fnm.clone())
                                .collect::<Vec<_>>()
                        });
                        (m, n, order)
                    }
                    _ => (
                        self.frames
                            .last()
                            .and_then(|f| f.module_id)
                            .unwrap_or(ROOT_MODULE_ID),
                        path.last().cloned().unwrap_or_default(),
                        None,
                    ),
                };
                let ordered = reorder_evaluated_fields(evaluated, decl_order.as_deref());
                Ok(Value::struct_val(mod_id, name, ordered))
            }
            ExprKind::Try(inner) => {
                let v = self.eval_expr(inner)?;
                match v {
                    Value::Result(res) => match res.as_ref() {
                        Ok(ok_val) => Ok(ok_val.clone()),
                        Err(err_val) => {
                            self.pending_return =
                                Some((Some(Value::result_val(Err(err_val.clone()))), line));
                            Err(EvalError::ReturnSignal)
                        }
                    },
                    Value::Null => {
                        self.pending_return = Some((Some(Value::Null), line));
                        Err(EvalError::ReturnSignal)
                    }
                    other => Ok(other),
                }
            }
            ExprKind::Path(segs) => self.eval_path(expr.id, segs, expr.line),
            ExprKind::UnsafeBlock { .. } => Err(EvalError::runtime(
                line,
                "E_WASM_NATIVE_FFI: блок unsafe недоступен в WASM — используйте нативную компиляцию (aoclangc)",
            )),
            ExprKind::AsyncBlock { .. } => Err(EvalError::runtime(
                line,
                "блоки async не поддерживаются интерпретатором WASM — используйте нативную компиляцию (aoclangc)",
            )),
            ExprKind::Await(_) => Err(EvalError::runtime(
                line,
                "операция .await не поддерживается интерпретатором WASM — используйте нативную компиляцию (aoclangc)",
            )),
            ExprKind::Cast { expr: inner, .. } => {
                let target_ty = self.expr_type(expr);
                let val = self.eval_expr(inner)?;
                stdlib::cast_value(val, &target_ty, line)
            }
            ExprKind::MacroCall { path, .. } => Err(EvalError::runtime(
                line,
                format!(
                    "E_WASM_NATIVE_FFI: вызов Rust-макроса «{}!» доступен только при нативной компиляции (aoclangc)",
                    path.join("::")
                ),
            )),
            ExprKind::It => {
                unreachable!("it должен быть понижен при проверке типов")
            }
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Name(_)
            | ExprKind::Not(_)
            | ExprKind::Boolean { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Compare { .. }
            | ExprKind::Unwrap(_)
            | ExprKind::Coalesce { .. }
            | ExprKind::IfExp { .. }
            | ExprKind::Index { .. }
            | ExprKind::Call { .. }
            | ExprKind::Method { .. } => unreachable!("выражение обработано в eval_expr"),
        }
    }

    #[inline(never)]
    fn eval_do_block(
        &mut self,
        expr_id: usize,
        stmts: &[Stmt],
        result: Option<&Expr>,
    ) -> EvalResult<Value> {
        let mut scope = self.take_empty_scope();
        if let Some(locals) = self.analysis.do_local_names.get(&expr_id) {
            for name in locals {
                scope.insert(name.clone(), Value::Null);
            }
        }
        self.push_block_scope(scope);
        let out = match self.exec_stmts(stmts) {
            Ok(Control::None) => match result {
                Some(tail) => self.eval_expr(tail),
                None => Ok(Value::Unit),
            },
            Ok(Control::Break) => Err(EvalError::BreakSignal),
            Ok(Control::Continue) => Err(EvalError::ContinueSignal),
            Ok(Control::Return { value, line }) => {
                self.pending_return = Some((value, line));
                Err(EvalError::ReturnSignal)
            }
            Err(e) => Err(e),
        };
        self.pop_block_scope();
        out
    }

    #[inline(never)]
    fn eval_pipe_bind(
        &mut self,
        expr: &Expr,
        input: &Expr,
        optional: bool,
        var: &str,
        body: &Expr,
    ) -> EvalResult<Value> {
        let val = self.eval_expr(input)?;
        if optional && matches!(val, Value::Null) {
            return Ok(if self.effective_type(expr) == Type::Unit {
                Value::Unit
            } else {
                Value::Null
            });
        }
        let mut scope = if let Some(mut pooled) = self.scope_pool.pop() {
            if pooled.len() == 1
                && let Some(slot) = pooled.get_mut(var)
            {
                *slot = val;
            } else {
                pooled.clear();
                pooled.insert(var.to_string(), val);
            }
            pooled
        } else {
            let mut s = HashMap::with_capacity(1);
            s.insert(var.to_string(), val);
            s
        };
        let _ = &mut scope;
        self.frames.last_mut().unwrap().scopes.push(scope);
        let res = self.eval_expr(body);
        if let Some(popped) = self.frames.last_mut().unwrap().scopes.pop() {
            self.recycle_scope(popped);
        }
        res
    }

    #[inline(never)]
    fn eval_list_comp(
        &mut self,
        expr_id: usize,
        item: &Expr,
        clauses: &[CompClause],
        line: u32,
    ) -> EvalResult<Value> {
        let meta: &[(Vec<String>, Type)] = self
            .analysis
            .comp_clauses
            .get(&expr_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut extra_exprs: Vec<&Expr> = vec![item];
        for clause in clauses {
            extra_exprs.push(&clause.iter);
            if let Some(c) = &clause.cond {
                extra_exprs.push(c);
            }
        }
        let iter_names: Vec<String> = meta
            .iter()
            .flat_map(|(names, _)| names.iter().cloned())
            .collect();
        let mut out = Vec::new();
        let mut added_comp_bytes = 0usize;
        let comp_res = self.with_rect_loop(expr_id, &[], &extra_exprs, iter_names, |ev| {
            ev.eval_comp_clauses(clauses, meta, 0, &mut |ev| {
                let v = ev.eval_expr(item)?;
                let next_bytes = (out.len().saturating_add(1)).saturating_mul(size_of::<Value>());
                check_single_alloc(next_bytes, "comprehension", line)?;
                let elem_bytes = size_of::<Value>().saturating_add(in_flight_value_bytes(&v));
                ev.in_flight_comp_bytes = ev.in_flight_comp_bytes.saturating_add(elem_bytes);
                added_comp_bytes = added_comp_bytes.saturating_add(elem_bytes);
                ev.reserve_bytes(size_of::<Value>(), "comprehension", line)?;
                out.push(v.fork_if_shared());
                Ok(())
            })
        });
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_comp_bytes);
        comp_res?;
        Ok(Value::list(out))
    }

    #[inline(never)]
    fn eval_set_comp(
        &mut self,
        expr_id: usize,
        item: &Expr,
        clauses: &[CompClause],
        line: u32,
    ) -> EvalResult<Value> {
        let meta: &[(Vec<String>, Type)] = self
            .analysis
            .comp_clauses
            .get(&expr_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut extra_exprs: Vec<&Expr> = vec![item];
        for clause in clauses {
            extra_exprs.push(&clause.iter);
            if let Some(c) = &clause.cond {
                extra_exprs.push(c);
            }
        }
        let iter_names: Vec<String> = meta
            .iter()
            .flat_map(|(names, _)| names.iter().cloned())
            .collect();
        let mut out = BTreeSet::new();
        let mut added_comp_bytes = 0usize;
        let comp_res = self.with_rect_loop(expr_id, &[], &extra_exprs, iter_names, |ev| {
            ev.eval_comp_clauses(clauses, meta, 0, &mut |ev| {
                let v = OrdValue(ev.eval_expr(item)?);
                if !out.contains(&v) {
                    let next_bytes =
                        (out.len().saturating_add(1)).saturating_mul(BTREE_SET_ENTRY_BYTES);
                    check_single_alloc(next_bytes, "set", line)?;
                    let elem_bytes =
                        BTREE_SET_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&v.0));
                    ev.in_flight_comp_bytes = ev.in_flight_comp_bytes.saturating_add(elem_bytes);
                    added_comp_bytes = added_comp_bytes.saturating_add(elem_bytes);
                    ev.reserve_bytes(BTREE_SET_ENTRY_BYTES, "set", line)?;
                    out.insert(v);
                }
                Ok(())
            })
        });
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_comp_bytes);
        comp_res?;
        Ok(Value::set(out))
    }

    #[inline(never)]
    fn eval_dict_comp(
        &mut self,
        expr_id: usize,
        key: &Expr,
        value: &Expr,
        clauses: &[CompClause],
        line: u32,
    ) -> EvalResult<Value> {
        let meta: &[(Vec<String>, Type)] = self
            .analysis
            .comp_clauses
            .get(&expr_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut extra_exprs: Vec<&Expr> = vec![key, value];
        for clause in clauses {
            extra_exprs.push(&clause.iter);
            if let Some(c) = &clause.cond {
                extra_exprs.push(c);
            }
        }
        let iter_names: Vec<String> = meta
            .iter()
            .flat_map(|(names, _)| names.iter().cloned())
            .collect();
        let mut out = BTreeMap::new();
        let mut added_comp_bytes = 0usize;
        let comp_res = self.with_rect_loop(expr_id, &[], &extra_exprs, iter_names, |ev| {
            ev.eval_comp_clauses(clauses, meta, 0, &mut |ev| {
                let k = OrdValue(ev.eval_expr(key)?);
                let v = ev.eval_expr(value)?;
                let val_bytes = in_flight_value_bytes(&v);
                if !out.contains_key(&k) {
                    let next_bytes =
                        (out.len().saturating_add(1)).saturating_mul(BTREE_MAP_ENTRY_BYTES);
                    check_single_alloc(next_bytes, "dict", line)?;
                    let entry_bytes = BTREE_MAP_ENTRY_BYTES
                        .saturating_add(in_flight_value_bytes(&k.0))
                        .saturating_add(val_bytes);
                    ev.in_flight_comp_bytes = ev.in_flight_comp_bytes.saturating_add(entry_bytes);
                    added_comp_bytes = added_comp_bytes.saturating_add(entry_bytes);
                    ev.reserve_bytes(BTREE_MAP_ENTRY_BYTES, "dict", line)?;
                } else {
                    ev.in_flight_comp_bytes = ev.in_flight_comp_bytes.saturating_add(val_bytes);
                    added_comp_bytes = added_comp_bytes.saturating_add(val_bytes);
                }
                if let Some(prev) = out.insert(k, v.fork_if_shared()) {
                    let prev_bytes = in_flight_value_bytes(&prev);
                    ev.in_flight_comp_bytes = ev.in_flight_comp_bytes.saturating_sub(prev_bytes);
                    added_comp_bytes = added_comp_bytes.saturating_sub(prev_bytes);
                }
                Ok(())
            })
        });
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_comp_bytes);
        comp_res?;
        Ok(Value::dict(out))
    }

    fn materialize_range(
        &mut self,
        a: i64,
        b: i64,
        inclusive: bool,
        chars: bool,
        line: u32,
    ) -> EvalResult<Value> {
        let len_128 = if inclusive {
            if a <= b {
                i128::from(b) - i128::from(a) + 1
            } else {
                0
            }
        } else if a < b {
            i128::from(b) - i128::from(a)
        } else {
            0
        };
        let count = usize::try_from(len_128).unwrap_or(usize::MAX);
        let bytes = count.saturating_mul(size_of::<Value>());
        check_single_alloc(bytes, "range", line)?;
        self.reserve_bytes(bytes, "range", line)?;
        let mut out = Vec::with_capacity(count);
        if inclusive {
            let mut x = a;
            while x <= b {
                self.tick()?;
                out.push(range_item(x, chars));
                if x == i64::MAX {
                    break;
                }
                x += 1;
            }
        } else {
            let mut x = a;
            while x < b {
                self.tick()?;
                out.push(range_item(x, chars));
                x += 1;
            }
        }
        Ok(Value::list(out))
    }

    fn materialize_step_range(
        &mut self,
        a: i64,
        b: i64,
        step: i64,
        line: u32,
    ) -> EvalResult<Value> {
        if step == 0 {
            return Err(EvalError::runtime(
                line,
                "range: шаг не может быть равен нулю",
            ));
        }
        let a128 = i128::from(a);
        let b128 = i128::from(b);
        let s128 = i128::from(step);
        let len_128 = if s128 > 0 {
            if a128 < b128 {
                (b128 - a128 - 1) / s128 + 1
            } else {
                0
            }
        } else if a128 > b128 {
            (a128 - b128 - 1) / (-s128) + 1
        } else {
            0
        };
        let count = usize::try_from(len_128).unwrap_or(usize::MAX);
        let bytes = count.saturating_mul(size_of::<Value>());
        check_single_alloc(bytes, "range", line)?;
        self.reserve_bytes(bytes, "range", line)?;
        let mut out = Vec::with_capacity(count);
        let mut cur = a128;
        for _ in 0..count {
            self.tick()?;
            out.push(Value::Int(cur as i64));
            cur += s128;
        }
        Ok(Value::list(out))
    }

    fn eval_comp_clauses(
        &mut self,
        clauses: &[CompClause],
        meta: &[(Vec<String>, Type)],
        depth: usize,
        emit: &mut impl FnMut(&mut Self) -> EvalResult<()>,
    ) -> EvalResult<()> {
        if depth == clauses.len() {
            return emit(self);
        }
        let clause = &clauses[depth];
        let elem_ty = meta
            .get(depth)
            .map(|(_, t)| t.clone())
            .unwrap_or(Type::Unit);

        if let Some(LoopRange {
            start,
            stop,
            step,
            inclusive,
            chars,
        }) = self.try_eval_range_iter(&clause.iter)?
        {
            let two_names = matches!(&clause.pattern, Pattern::Tuple { parts, paren: false } if parts.len() == 2);
            let mut idx: i64 = 0;
            let mut cur = i128::from(start);
            let stop128 = i128::from(stop);
            let step128 = i128::from(step);
            loop {
                let cond = if inclusive {
                    cur <= stop128
                } else if step128 > 0 {
                    cur < stop128
                } else {
                    cur > stop128
                };
                if !cond {
                    break;
                }
                self.tick()?;
                let cur_i64 = cur as i64;
                let mut scope = HashMap::new();
                if two_names {
                    if let Pattern::Tuple { parts, .. } = &clause.pattern {
                        bind_simple_pattern(
                            &parts[0],
                            Value::Int(idx),
                            &mut scope,
                            clause.iter.line,
                        )?;
                        bind_simple_pattern(
                            &parts[1],
                            range_item(cur_i64, chars),
                            &mut scope,
                            clause.iter.line,
                        )?;
                    }
                } else {
                    bind_simple_pattern(
                        &clause.pattern,
                        range_item(cur_i64, chars),
                        &mut scope,
                        clause.iter.line,
                    )?;
                }
                self.frames.last_mut().unwrap().scopes.push(scope);
                let ok = match &clause.cond {
                    Some(c) => self.eval_truth(c),
                    None => Ok(true),
                };
                let step_res = match ok {
                    Ok(true) => self.eval_comp_clauses(clauses, meta, depth + 1, emit),
                    Ok(false) => Ok(()),
                    Err(e) => Err(e),
                };
                self.frames.last_mut().unwrap().scopes.pop();
                step_res?;
                cur += step128;
                idx += 1;
            }
            return Ok(());
        }

        let iter_is_bytes_or_slice = matches!(
            self.effective_type(&clause.iter),
            Type::Bytes | Type::Slice { .. } | Type::Array { .. }
        );
        let iter_val = self.eval_expr(&clause.iter)?;
        // Fast path for `Value::List(rc)`: iterate directly without intermediate `Vec<IterItem>`.
        if let Value::List(xs) = iter_val {
            for (idx, elem) in xs.iter().enumerate() {
                self.tick()?;
                let mut scope = HashMap::new();
                bind_elem_pattern(
                    &clause.pattern,
                    &elem_ty,
                    iter_is_bytes_or_slice,
                    idx as i64,
                    elem.clone().fork_if_shared(),
                    &mut scope,
                    clause.iter.line,
                )?;
                self.frames.last_mut().unwrap().scopes.push(scope);
                let ok = match &clause.cond {
                    Some(c) => self.eval_truth(c),
                    None => Ok(true),
                };
                let step = match ok {
                    Ok(true) => self.eval_comp_clauses(clauses, meta, depth + 1, emit),
                    Ok(false) => Ok(()),
                    Err(e) => Err(e),
                };
                self.frames.last_mut().unwrap().scopes.pop();
                step?;
            }
            return Ok(());
        }

        let items = self.collect_iter_items(iter_val, clause.iter.line)?;
        for (idx, item) in items.into_iter().enumerate() {
            self.tick()?;
            let mut scope = HashMap::new();
            bind_loop_pattern(
                &clause.pattern,
                &elem_ty,
                iter_is_bytes_or_slice,
                idx as i64,
                item,
                &mut scope,
                clause.iter.line,
            )?;
            self.frames.last_mut().unwrap().scopes.push(scope);
            let ok = match &clause.cond {
                Some(c) => self.eval_truth(c),
                None => Ok(true),
            };
            let step = match ok {
                Ok(true) => self.eval_comp_clauses(clauses, meta, depth + 1, emit),
                Ok(false) => Ok(()),
                Err(e) => Err(e),
            };
            self.frames.last_mut().unwrap().scopes.pop();
            step?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Binary ops, comparisons, indexing, pattern matching
    // -----------------------------------------------------------------------

    #[inline(never)]
    fn apply_binop(
        &mut self,
        op: BinOp,
        left: Value,
        right: Value,
        res_ty: &Type,
        line: u32,
    ) -> EvalResult<Value> {
        // Set / List algebra & Octave elementwise ops
        match (&left, &right) {
            (Value::Set(a), Value::Set(b)) => {
                return match op {
                    BinOp::Exclude => {
                        let out: BTreeSet<OrdValue> = a.difference(b).cloned().collect();
                        self.reserve_bytes(
                            out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                            "--",
                            line,
                        )?;
                        Ok(Value::set(out))
                    }
                    BinOp::Intersect => {
                        let out: BTreeSet<OrdValue> = a.intersection(b).cloned().collect();
                        self.reserve_bytes(
                            out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                            "&",
                            line,
                        )?;
                        Ok(Value::set(out))
                    }
                    BinOp::Union => {
                        let est = a.len().saturating_add(b.len());
                        check_single_alloc(est.saturating_mul(BTREE_SET_ENTRY_BYTES), "|", line)?;
                        let out: BTreeSet<OrdValue> = a.union(b).cloned().collect();
                        self.reserve_bytes(
                            out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                            "|",
                            line,
                        )?;
                        Ok(Value::set(out))
                    }
                    BinOp::SymDiff => {
                        let est = a.len().saturating_add(b.len());
                        check_single_alloc(est.saturating_mul(BTREE_SET_ENTRY_BYTES), "^", line)?;
                        let out: BTreeSet<OrdValue> = a.symmetric_difference(b).cloned().collect();
                        self.reserve_bytes(
                            out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                            "^",
                            line,
                        )?;
                        Ok(Value::set(out))
                    }
                    _ => Err(EvalError::runtime(
                        line,
                        "недопустимая операция для множеств",
                    )),
                };
            }
            (Value::List(_) | Value::Set(_), Value::List(_) | Value::Set(_)) => {
                if op == BinOp::Concat
                    && let (Value::List(a_rc), Value::List(b_rc)) = (&left, &right)
                {
                    let total_len = a_rc.len().saturating_add(b_rc.len());
                    let total_bytes = total_len.saturating_mul(size_of::<Value>());
                    check_single_alloc(total_bytes, "++", line)?;
                    let b_clone = Rc::clone(b_rc);
                    let Value::List(a_owned_rc) = left else {
                        unreachable!()
                    };
                    drop(right);
                    let reused = Rc::strong_count(&a_owned_rc) == 1;
                    let charge = if reused {
                        b_clone.len().saturating_mul(size_of::<Value>())
                    } else {
                        total_bytes
                    };
                    self.reserve_bytes(charge, "++", line)?;
                    let mut v = Rc::unwrap_or_clone(a_owned_rc);
                    if !reused {
                        for elem in &mut v {
                            *elem = std::mem::replace(elem, Value::Unit).fork_if_shared();
                        }
                    }
                    v.extend(b_clone.iter().cloned().map(Value::fork_if_shared));
                    return Ok(Value::list(v));
                }

                let a_cow: Vec<Value>;
                let a_slice: &[Value] = match &left {
                    Value::List(xs) => xs.as_slice(),
                    Value::Set(s) => {
                        a_cow = s.iter().map(|o| o.0.clone()).collect();
                        a_cow.as_slice()
                    }
                    _ => unreachable!(),
                };
                let b_cow: Vec<Value>;
                let b_slice: &[Value] = match &right {
                    Value::List(xs) => xs.as_slice(),
                    Value::Set(s) => {
                        b_cow = s.iter().map(|o| o.0.clone()).collect();
                        b_cow.as_slice()
                    }
                    _ => unreachable!(),
                };

                let out = match op {
                    BinOp::Concat => {
                        let total_len = a_slice.len().saturating_add(b_slice.len());
                        self.reserve_bytes(
                            total_len.saturating_mul(size_of::<Value>()),
                            "++",
                            line,
                        )?;
                        let mut v = Vec::with_capacity(total_len);
                        v.extend(a_slice.iter().cloned().map(Value::fork_if_shared));
                        v.extend(b_slice.iter().cloned().map(Value::fork_if_shared));
                        v
                    }
                    BinOp::Exclude => {
                        let v = stdlib::list_exclude(a_slice, b_slice);
                        self.reserve_bytes(v.len().saturating_mul(size_of::<Value>()), "--", line)?;
                        v
                    }
                    BinOp::Intersect => {
                        let v = stdlib::list_intersect(a_slice, b_slice);
                        self.reserve_bytes(v.len().saturating_mul(size_of::<Value>()), "&", line)?;
                        v
                    }
                    BinOp::Union => {
                        let est = a_slice.len().saturating_add(b_slice.len());
                        check_single_alloc(est.saturating_mul(size_of::<Value>()), "|", line)?;
                        let mut seen = BTreeSet::new();
                        let mut v = Vec::new();
                        for x in a_slice.iter().chain(b_slice.iter()) {
                            if seen.insert(OrdValue(x.clone())) {
                                v.push(x.clone());
                            }
                        }
                        self.reserve_bytes(v.len().saturating_mul(size_of::<Value>()), "|", line)?;
                        v
                    }
                    BinOp::SymDiff => {
                        let v = stdlib::list_symdiff(a_slice, b_slice);
                        self.reserve_bytes(v.len().saturating_mul(size_of::<Value>()), "^", line)?;
                        v
                    }
                    _ => {
                        if a_slice.len() != b_slice.len() {
                            return Err(EvalError::runtime(
                                line,
                                format!(
                                    "длины списков в поэлементной операции не совпадают: {} и {}",
                                    a_slice.len(),
                                    b_slice.len()
                                ),
                            ));
                        }
                        self.reserve_bytes(
                            a_slice.len().saturating_mul(size_of::<Value>()),
                            "vec_op",
                            line,
                        )?;
                        let mut out = Vec::with_capacity(a_slice.len());
                        for (x, y) in a_slice.iter().zip(b_slice.iter()) {
                            out.push(self.apply_scalar_binop(op, x.clone(), y.clone(), line)?);
                        }
                        return Ok(Value::list(out));
                    }
                };
                return if matches!(res_ty, Type::Set(_)) {
                    Ok(Value::set(out.into_iter().map(OrdValue).collect()))
                } else {
                    Ok(Value::list(out))
                };
            }
            (Value::List(xs), _) => {
                self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "vec_op", line)?;
                let mut out = Vec::with_capacity(xs.len());
                for x in xs.iter() {
                    out.push(self.apply_scalar_binop(op, x.clone(), right.clone(), line)?);
                }
                return Ok(Value::list(out));
            }
            (_, Value::List(ys)) => {
                self.reserve_bytes(ys.len().saturating_mul(size_of::<Value>()), "vec_op", line)?;
                let mut out = Vec::with_capacity(ys.len());
                for y in ys.iter() {
                    out.push(self.apply_scalar_binop(op, left.clone(), y.clone(), line)?);
                }
                return Ok(Value::list(out));
            }
            _ => {}
        }

        // Bits operations (&, |, ^, --, <<, >>)
        if matches!(&left, Value::Bits(_)) || matches!(&right, Value::Bits(_)) {
            let shift_from_sized = |s: &SizedIntVal| -> i64 {
                match s {
                    SizedIntVal::Signed(_, v) => {
                        (*v).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
                    }
                    SizedIntVal::Unsigned(_, v) => i64::try_from(*v).unwrap_or(i64::MAX),
                }
            };
            return match (op, left, right) {
                (BinOp::Intersect, Value::Bits(a), Value::Bits(b)) => {
                    let words = a.words().len().min(b.words().len());
                    if words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(words),
                            "Bits.&",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.and(&b)))
                }
                (BinOp::Union, Value::Bits(a), Value::Bits(b)) => {
                    let words = a.words().len().max(b.words().len());
                    if words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(words),
                            "Bits.|",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.or(&b)))
                }
                (BinOp::SymDiff, Value::Bits(a), Value::Bits(b)) => {
                    let words = a.words().len().max(b.words().len());
                    if words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(words),
                            "Bits.^",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.xor(&b)))
                }
                (BinOp::Exclude, Value::Bits(a), Value::Bits(b)) => {
                    let words = a.words().len();
                    if words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(words),
                            "Bits.--",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.and_not(&b)))
                }
                (BinOp::Shl, Value::Bits(a), Value::Int(s)) => {
                    let out_words = a.estimate_shl_words(s, line)?;
                    if out_words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(out_words),
                            "Bits.<<",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.shl(s, line)?))
                }
                (BinOp::Shr, Value::Bits(a), Value::Int(s)) => {
                    let out_words = a.estimate_shr_words(s, line)?;
                    if out_words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(out_words),
                            "Bits.>>",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.shr(s, line)?))
                }
                (BinOp::Shl, Value::Bits(a), Value::SizedInt(s)) => {
                    let sh = shift_from_sized(s.as_ref());
                    let out_words = a.estimate_shl_words(sh, line)?;
                    if out_words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(out_words),
                            "Bits.<<",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.shl(sh, line)?))
                }
                (BinOp::Shr, Value::Bits(a), Value::SizedInt(s)) => {
                    let sh = shift_from_sized(s.as_ref());
                    let out_words = a.estimate_shr_words(sh, line)?;
                    if out_words > 0 {
                        self.reserve_bytes(
                            crate::bits::Bits::estimated_bytes_for_words(out_words),
                            "Bits.>>",
                            line,
                        )?;
                    }
                    Ok(Value::bits(a.shr(sh, line)?))
                }
                _ => Err(EvalError::runtime(
                    line,
                    "для Bits определены операции &, |, ^, --, << и >>",
                )),
            };
        }

        // Geometry box operations (+, -, &)
        if matches!(&left, Value::Geom(_)) || matches!(&right, Value::Geom(_)) {
            return crate::geom::eval_geom_binop(op, &left, &right, line);
        }

        // Coordinate tuple arithmetic: 2D and 3D (Int or Float)
        if matches!(&left, Value::Tuple(_)) || matches!(&right, Value::Tuple(_)) {
            return crate::geom::eval_tuple_binop(
                op,
                &left,
                &right,
                self.overflow,
                self.profile,
                line,
            );
        }

        // Strings and chars
        if matches!(&left, Value::Str(_) | Value::Char(_))
            || matches!(&right, Value::Str(_) | Value::Char(_))
        {
            return match op {
                BinOp::Add | BinOp::Concat => {
                    let a_len = match &left {
                        Value::Str(s) => s.len(),
                        Value::Char(c) => c.len_utf8(),
                        _ => return Err(EvalError::runtime(line, "ожидалась строка")),
                    };
                    let b_len = match &right {
                        Value::Str(s) => s.len(),
                        Value::Char(c) => c.len_utf8(),
                        _ => return Err(EvalError::runtime(line, "ожидалась строка")),
                    };
                    let total_len = a_len.saturating_add(b_len);
                    check_single_alloc(total_len, "+", line)?;
                    // Reuse `left`'s String buffer in-place if uniquely owned!
                    if matches!(&left, Value::Str(rc) if Rc::strong_count(rc) == 1) {
                        let Value::Str(a_rc) = left else {
                            unreachable!()
                        };
                        let mut s = Rc::unwrap_or_clone(a_rc);
                        let mut b_buf = [0u8; 4];
                        let b_ref: &str = match &right {
                            Value::Str(bs) => bs.as_str(),
                            Value::Char(c) => c.encode_utf8(&mut b_buf),
                            _ => unreachable!(),
                        };
                        self.reserve_bytes(b_len, "+", line)?;
                        s.push_str(b_ref);
                        return Ok(Value::str(s));
                    }
                    self.reserve_bytes(total_len, "+", line)?;
                    let mut a_buf = [0u8; 4];
                    let mut b_buf = [0u8; 4];
                    let a_str: &str = match &left {
                        Value::Str(s) => s.as_str(),
                        Value::Char(c) => c.encode_utf8(&mut a_buf),
                        _ => unreachable!(),
                    };
                    let b_str: &str = match &right {
                        Value::Str(s) => s.as_str(),
                        Value::Char(c) => c.encode_utf8(&mut b_buf),
                        _ => unreachable!(),
                    };
                    let mut out = String::with_capacity(total_len);
                    out.push_str(a_str);
                    out.push_str(b_str);
                    Ok(Value::str(out))
                }
                BinOp::Mul => {
                    let mut c_buf = [0u8; 4];
                    let (text, count): (&str, i64) = match (&left, &right) {
                        (Value::Str(s), Value::Int(n)) | (Value::Int(n), Value::Str(s)) => {
                            (s.as_str(), *n)
                        }
                        (Value::Char(c), Value::Int(n)) | (Value::Int(n), Value::Char(c)) => {
                            (c.encode_utf8(&mut c_buf), *n)
                        }
                        _ => {
                            return Err(EvalError::runtime(line, "умножение строки требует целое"));
                        }
                    };
                    if count <= 0 || text.is_empty() {
                        return Ok(Value::str(String::new()));
                    }
                    let total_bytes_u128 = (text.len() as u128).saturating_mul(count as u128);
                    let bytes = usize::try_from(total_bytes_u128).unwrap_or(usize::MAX);
                    check_single_alloc(bytes, "repeat", line)?;
                    self.reserve_bytes(bytes, "repeat", line)?;
                    let n = usize::try_from(count).map_err(|_| {
                        EvalError::runtime(line, "repeat: превышен лимит памяти (1 ГиБ)")
                    })?;
                    Ok(Value::str(text.repeat(n)))
                }
                _ => Err(EvalError::runtime(line, "недопустимая операция для строки")),
            };
        }

        self.apply_scalar_binop(op, left, right, line)
    }

    fn i64_add_overflow(&self, a: i64, b: i64, line: u32) -> EvalResult<i64> {
        match self.overflow {
            OverflowPolicy::Checked => a
                .checked_add(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_add(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_add(b)),
        }
    }

    fn i64_sub_overflow(&self, a: i64, b: i64, line: u32) -> EvalResult<i64> {
        match self.overflow {
            OverflowPolicy::Checked => a
                .checked_sub(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_sub(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_sub(b)),
        }
    }

    fn i64_mul_overflow(&self, a: i64, b: i64, line: u32) -> EvalResult<i64> {
        match self.overflow {
            OverflowPolicy::Checked => a
                .checked_mul(b)
                .ok_or_else(|| EvalError::runtime(line, "переполнение целого числа")),
            OverflowPolicy::Saturating => Ok(a.saturating_mul(b)),
            OverflowPolicy::Wrapping | OverflowPolicy::CargoDefault => Ok(a.wrapping_mul(b)),
        }
    }

    fn apply_scalar_binop(
        &self,
        op: BinOp,
        left: Value,
        right: Value,
        line: u32,
    ) -> EvalResult<Value> {
        match (left, right) {
            (Value::Int(a), Value::Int(b)) => {
                let v = match op {
                    BinOp::Add => self.i64_add_overflow(a, b, line)?,
                    BinOp::Sub => self.i64_sub_overflow(a, b, line)?,
                    BinOp::Mul => self.i64_mul_overflow(a, b, line)?,
                    BinOp::Div => stdlib::idiv(a, b, line)?,
                    BinOp::Mod => stdlib::imod(a, b, line)?,
                    BinOp::Pow => stdlib::ipow(a, b, line)?,
                    BinOp::Intersect => a & b,
                    BinOp::Union => a | b,
                    BinOp::SymDiff => a ^ b,
                    BinOp::Shl => stdlib::ishl(a, b, line)?,
                    BinOp::Shr => stdlib::ishr(a, b, line)?,
                    _ => return Err(EvalError::runtime(line, "недопустимая бинарная операция")),
                };
                Ok(Value::Int(v))
            }
            (Value::SizedInt(a), Value::SizedInt(b)) => {
                stdlib::sized_int_binop_with_policy(op, &a, &b, self.overflow, line)
            }
            (Value::SizedInt(a), Value::Int(b)) if matches!(op, BinOp::Shl | BinOp::Shr) => {
                stdlib::sized_int_shift_by_i64(op, &a, b, self.overflow, line)
            }
            (Value::Int(a), Value::SizedInt(b)) if matches!(op, BinOp::Shl | BinOp::Shr) => {
                let shift = match b.as_ref() {
                    SizedIntVal::Signed(_, v) => i64::try_from(*v).ok(),
                    SizedIntVal::Unsigned(_, v) => i64::try_from(*v).ok(),
                }
                .ok_or_else(|| EvalError::runtime(line, "сдвиг вне допустимого диапазона"))?;
                let v = match op {
                    BinOp::Shl => stdlib::ishl(a, shift, line)?,
                    BinOp::Shr => stdlib::ishr(a, shift, line)?,
                    _ => unreachable!(),
                };
                Ok(Value::Int(v))
            }
            (Value::Float(a), Value::Float(b)) => self.apply_float_binop(op, a, b, line),
            (Value::F32(a), Value::F32(b)) => self.apply_f32_binop(op, a, b, line),
            (Value::F32(a), Value::Float(b)) => self.apply_float_binop(op, f64::from(a), b, line),
            (Value::Float(a), Value::F32(b)) => self.apply_float_binop(op, a, f64::from(b), line),
            (Value::Int(a), Value::F32(b)) => self.apply_f32_binop(op, a as f32, b, line),
            (Value::F32(a), Value::Int(b)) => self.apply_f32_binop(op, a, b as f32, line),
            (Value::Int(a), Value::Float(b)) => self.apply_float_binop(op, a as f64, b, line),
            (Value::Float(a), Value::Int(b)) => self.apply_float_binop(op, a, b as f64, line),
            _ => Err(EvalError::runtime(line, "несовместимые типы в операции")),
        }
    }

    fn apply_float_binop(&self, op: BinOp, a: f64, b: f64, line: u32) -> EvalResult<Value> {
        let v = match op {
            BinOp::Add => a + b,
            BinOp::Sub => a - b,
            BinOp::Mul => a * b,
            BinOp::Div => {
                if self.profile == CompileProfile::NoStd {
                    a / b
                } else {
                    stdlib::fdiv(a, b, line)?
                }
            }
            BinOp::Mod => {
                if self.profile == CompileProfile::NoStd {
                    a % b
                } else {
                    stdlib::fmod(a, b, line)?
                }
            }
            BinOp::Pow => a.powf(b),
            _ => {
                return Err(EvalError::runtime(
                    line,
                    "недопустимая операция для дробных",
                ));
            }
        };
        Ok(Value::Float(v))
    }

    fn apply_f32_binop(&self, op: BinOp, a: f32, b: f32, line: u32) -> EvalResult<Value> {
        let v = match op {
            BinOp::Add => a + b,
            BinOp::Sub => a - b,
            BinOp::Mul => a * b,
            BinOp::Div => a / b,
            BinOp::Mod => a % b,
            BinOp::Pow => a.powf(b),
            _ => {
                return Err(EvalError::runtime(
                    line,
                    "недопустимая операция для дробных",
                ));
            }
        };
        Ok(Value::F32(v))
    }

    #[inline(never)]
    fn eval_compare(
        &mut self,
        expr: &Expr,
        first: &Expr,
        rest: &[(CmpOp, Expr)],
    ) -> EvalResult<Value> {
        let line = expr.line;
        if let [(op, rhs)] = rest {
            if matches!(op, CmpOp::In | CmpOp::NotIn) {
                let item = self.eval_expr(first)?;
                let inside = if let Some(LoopRange {
                    start: a,
                    stop: b,
                    step,
                    inclusive,
                    ..
                }) = self.try_eval_range_iter(rhs)?
                {
                    in_step_range(ordinal(&item, line)?, a, b, step, inclusive)
                } else {
                    let container = self.eval_expr(rhs)?;
                    self.eval_contains(&item, &container, line)?
                };
                return Ok(Value::Bool(if *op == CmpOp::NotIn {
                    !inside
                } else {
                    inside
                }));
            }
            let left = self.eval_expr(first)?;
            let right = self.eval_expr(rhs)?;
            let res_ty = self.expr_type(expr);
            // Octave mask comparison if result type is List<Bool>
            if matches!(res_ty, Type::List(_))
                && !matches!(left, Value::Null)
                && !matches!(right, Value::Null)
            {
                return match (&left, &right) {
                    (Value::List(a), Value::List(b)) => {
                        if a.len() != b.len() {
                            return Err(EvalError::runtime(
                                line,
                                format!(
                                    "длины списков в поэлементной операции не совпадают: {} и {}",
                                    a.len(),
                                    b.len()
                                ),
                            ));
                        }
                        self.reserve_bytes(
                            a.len().saturating_mul(size_of::<Value>()),
                            "mask",
                            line,
                        )?;
                        let mut out = Vec::with_capacity(a.len());
                        for (x, y) in a.iter().zip(b.iter()) {
                            out.push(Value::Bool(self.eval_scalar_cmp(*op, x, y, line)?));
                        }
                        Ok(Value::list(out))
                    }
                    (Value::List(xs), scalar) => {
                        self.reserve_bytes(
                            xs.len().saturating_mul(size_of::<Value>()),
                            "mask",
                            line,
                        )?;
                        let mut out = Vec::with_capacity(xs.len());
                        for x in xs.iter() {
                            out.push(Value::Bool(self.eval_scalar_cmp(*op, x, scalar, line)?));
                        }
                        Ok(Value::list(out))
                    }
                    (scalar, Value::List(ys)) => {
                        self.reserve_bytes(
                            ys.len().saturating_mul(size_of::<Value>()),
                            "mask",
                            line,
                        )?;
                        let mut out = Vec::with_capacity(ys.len());
                        for y in ys.iter() {
                            out.push(Value::Bool(self.eval_scalar_cmp(*op, scalar, y, line)?));
                        }
                        Ok(Value::list(out))
                    }
                    _ => Err(EvalError::runtime(line, "ожидался список для маски")),
                };
            }
            return Ok(Value::Bool(self.eval_scalar_cmp(*op, &left, &right, line)?));
        }

        // Chained comparisons: `a < b < c`
        let mut prev = self.eval_expr(first)?;
        for (i, (op, rhs)) in rest.iter().enumerate() {
            if matches!(op, CmpOp::In | CmpOp::NotIn) {
                let inside = if i + 1 == rest.len()
                    && let Some(LoopRange {
                        start: a,
                        stop: b,
                        step,
                        inclusive,
                        ..
                    }) = self.try_eval_range_iter(rhs)?
                {
                    in_step_range(ordinal(&prev, line)?, a, b, step, inclusive)
                } else {
                    let container = self.eval_expr(rhs)?;
                    let ok = self.eval_contains(&prev, &container, line)?;
                    prev = container;
                    ok
                };
                let pass = if *op == CmpOp::NotIn { !inside } else { inside };
                if !pass {
                    return Ok(Value::Bool(false));
                }
                continue;
            }
            let next = self.eval_expr(rhs)?;
            if !self.eval_scalar_cmp(*op, &prev, &next, line)? {
                return Ok(Value::Bool(false));
            }
            prev = next;
        }
        Ok(Value::Bool(true))
    }

    fn eval_scalar_cmp(&self, op: CmpOp, a: &Value, b: &Value, _line: u32) -> EvalResult<bool> {
        Ok(match op {
            CmpOp::Eq => a.aoc_eq(b),
            CmpOp::Ne => !a.aoc_eq(b),
            CmpOp::Lt => a.aoc_partial_cmp(b) == Some(std::cmp::Ordering::Less),
            CmpOp::Le => matches!(
                a.aoc_partial_cmp(b),
                Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
            ),
            CmpOp::Gt => a.aoc_partial_cmp(b) == Some(std::cmp::Ordering::Greater),
            CmpOp::Ge => matches!(
                a.aoc_partial_cmp(b),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            ),
            CmpOp::In | CmpOp::NotIn => unreachable!(),
        })
    }

    fn eval_contains(&self, item: &Value, container: &Value, line: u32) -> EvalResult<bool> {
        match container {
            Value::List(xs) => Ok(xs.iter().any(|x| x.aoc_eq(item))),
            Value::Set(s) => Ok(s.contains(&OrdValue(item.clone()))),
            Value::Dict(m) => Ok(m.contains_key(&OrdValue(item.clone()))),
            Value::Str(s) => match item {
                Value::Str(sub) => Ok(s.contains(sub.as_str())),
                Value::Char(c) => Ok(s.contains(*c)),
                _ => Err(EvalError::runtime(line, "ожидалась подстрока или символ")),
            },
            Value::Grid(g) => {
                let (x, y) = item.as_pair_i64(line)?;
                Ok(g.has(x, y))
            }
            Value::RectIndex(idx) => {
                let p = item.as_pair_i64(line)?;
                Ok(idx.contains(p))
            }
            Value::Bits(b) => Ok(b.contains(item.as_int(line)?)),
            Value::Geom(g) => crate::geom::eval_geom_contains(item, g, line),
            _ => Err(EvalError::runtime(line, "оператор in не поддерживается")),
        }
    }

    #[inline(never)]
    fn eval_index(&mut self, recv: Value, index: Value, line: u32) -> EvalResult<Value> {
        match recv {
            Value::List(xs) => match index {
                Value::Int(_) | Value::SizedInt(_) => {
                    let pos = stdlib::usize_at(xs.len(), index.as_index(line)?, line)?;
                    Ok(xs[pos].clone())
                }
                Value::List(mask) => {
                    if xs.len() != mask.len() {
                        return Err(EvalError::runtime(
                            line,
                            format!(
                                "длина маски не совпадает с длиной списка: {} и {}",
                                mask.len(),
                                xs.len()
                            ),
                        ));
                    }
                    self.tick()?;
                    let mut keep = 0usize;
                    for (i, m) in mask.iter().enumerate() {
                        if i & 1023 == 1023 {
                            self.tick()?;
                        }
                        if m.as_bool(line)? {
                            keep += 1;
                        }
                    }
                    let bytes = keep.saturating_mul(size_of::<Value>());
                    check_single_alloc(bytes, "index", line)?;
                    self.reserve_bytes(bytes, "index", line)?;
                    let mut out = Vec::with_capacity(keep);
                    for (x, m) in xs.iter().zip(mask.iter()) {
                        if m.as_bool(line)? {
                            out.push(x.clone().fork_if_shared());
                        }
                    }
                    Ok(Value::list(out))
                }
                _ => Err(EvalError::runtime(line, "недопустимый индекс списка")),
            },
            Value::Str(s) => Ok(Value::Char(stdlib::char_at(
                &s,
                index.as_index(line)?,
                line,
            )?)),
            Value::Bytes(bs) => {
                let pos = stdlib::bytes_at(bs.len(), index.as_index(line)?, line)?;
                Ok(Value::sized_int(SizedIntVal::Unsigned(
                    SizedIntKind::U8,
                    u128::from(bs[pos]),
                )))
            }
            Value::Dict(map) => {
                let key = OrdValue(index);
                map.get(&key).cloned().ok_or_else(|| {
                    EvalError::runtime(
                        line,
                        format!("в словаре нет ключа {}", key.0.to_debug_key()),
                    )
                })
            }
            Value::Grid(g) => {
                let (x, y) = index.as_pair_i64(line)?;
                Ok(Value::Char(g.get(x, y, line)?))
            }
            Value::Tuple(items) => {
                let pos = stdlib::usize_at(items.len(), index.as_index(line)?, line)?;
                Ok(items[pos].clone())
            }
            _ => Err(EvalError::runtime(line, "индексация не поддерживается")),
        }
    }

    fn is_unit_enum_variant(&self, module_id: usize, type_name: &str, variant: &str) -> bool {
        self.analysis.enum_defs.iter().any(|(tid, ed)| {
            ed.name == type_name
                && self
                    .enum_names
                    .get(tid)
                    .is_none_or(|(m, _)| *m == module_id)
                && ed.variants.iter().any(|(vn, vi)| {
                    vn == variant && matches!(vi, aoclang_core::infer::EnumVariantInfo::Unit)
                })
        })
    }

    fn match_pat(
        &self,
        pat: &MatchPat,
        arm_vars: Option<&HashMap<String, String>>,
        val: &Value,
        bindings: &mut HashMap<String, Value>,
        line: u32,
    ) -> EvalResult<bool> {
        if matches!(val, Value::Null) {
            return match pat {
                MatchPat::Wild | MatchPat::Null => Ok(true),
                MatchPat::Or(alts) => {
                    for alt in alts {
                        if self.match_pat(alt, arm_vars, val, bindings, line)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                _ => Ok(false),
            };
        }
        match pat {
            MatchPat::Wild => Ok(true),
            MatchPat::Null => Ok(false),
            MatchPat::Name(name) => {
                if arm_vars.is_some_and(|v| !v.contains_key(name)) {
                    return Ok(matches!(
                        val,
                        Value::Enum(ev)
                            if ev.variant == *name && ev.args.is_empty() && ev.fields.is_empty()
                    ));
                }
                if let Value::Enum(ev) = val
                    && self.is_unit_enum_variant(ev.module_id, &ev.type_name, name)
                {
                    return Ok(ev.variant == *name && ev.args.is_empty() && ev.fields.is_empty());
                }
                bindings.insert(name.clone(), val.clone().fork_if_shared());
                Ok(true)
            }
            MatchPat::Int(k) => match val {
                Value::Int(n) => Ok(*n == *k),
                Value::SizedInt(s) => Ok(s.to_i128_lossy() == i128::from(*k)),
                Value::Float(x) => Ok(*x == (*k as f64)),
                _ => Ok(false),
            },
            MatchPat::Float(f) => match val {
                Value::Float(x) => Ok(*x == *f),
                Value::Int(n) => Ok((*n as f64) == *f),
                Value::SizedInt(s) => Ok(s.to_f64() == *f),
                _ => Ok(false),
            },
            MatchPat::Bool(b) => Ok(matches!(val, Value::Bool(v) if v == b)),
            MatchPat::Str(s) => match val {
                Value::Str(v) => Ok(v.as_str() == s),
                Value::Char(c) => Ok(s.len() == c.len_utf8() && s.starts_with(*c)),
                _ => Ok(false),
            },
            MatchPat::Range { lo, hi, inclusive } => match val {
                Value::Int(n) => Ok(stdlib::in_range(*n, *lo, *hi, *inclusive)),
                Value::SizedInt(s) => Ok(i64::try_from(s.to_i128_lossy())
                    .is_ok_and(|n| stdlib::in_range(n, *lo, *hi, *inclusive))),
                _ => Ok(false),
            },
            MatchPat::Tuple(pats) => match val {
                Value::Tuple(vals) if vals.len() == pats.len() => {
                    for (p, v) in pats.iter().zip(vals.iter()) {
                        if !self.match_pat(p, arm_vars, v, bindings, line)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
                _ => Ok(false),
            },
            MatchPat::List { prefix, rest } => match val {
                Value::List(vals) => {
                    if rest.is_none() && vals.len() != prefix.len() {
                        return Ok(false);
                    }
                    if rest.is_some() && vals.len() < prefix.len() {
                        return Ok(false);
                    }
                    for (p, v) in prefix.iter().zip(vals.iter()) {
                        if !self.match_pat(p, arm_vars, v, bindings, line)? {
                            return Ok(false);
                        }
                    }
                    if let Some(rest_pat) = rest {
                        let tail = Value::list(vals[prefix.len()..].to_vec()).fork_if_shared();
                        if !self.match_pat(rest_pat, arm_vars, &tail, bindings, line)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
                _ => Ok(false),
            },
            MatchPat::Or(alts) => {
                for alt in alts {
                    let mut sub = HashMap::new();
                    if self.match_pat(alt, arm_vars, val, &mut sub, line)? {
                        bindings.extend(sub);
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            MatchPat::Parse { parts, inner, .. } => {
                let s = val.as_str(line)?;
                let Some(parsed) = parse_template_value(s, parts, line)? else {
                    return Ok(false);
                };
                match inner {
                    None => Ok(true),
                    Some(inner_pat) => self.match_pat(inner_pat, arm_vars, &parsed, bindings, line),
                }
            }
            MatchPat::Variant { path, args } => {
                let vname = path.last().map(String::as_str).unwrap_or("");
                match val {
                    Value::Result(res) => match (vname, res.as_ref()) {
                        ("Ok", Ok(inner)) if args.len() == 1 => {
                            self.match_pat(&args[0], arm_vars, inner, bindings, line)
                        }
                        ("Err", Err(inner)) if args.len() == 1 => {
                            self.match_pat(&args[0], arm_vars, inner, bindings, line)
                        }
                        _ => Ok(false),
                    },
                    Value::Enum(ev)
                        if ev.variant == vname
                            && ev.args.len() == args.len()
                            && ev.fields.is_empty() =>
                    {
                        for (p, a) in args.iter().zip(ev.args.iter()) {
                            if !self.match_pat(p, arm_vars, a, bindings, line)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            MatchPat::Struct { path, fields, .. } => {
                let sname = path.last().map(String::as_str).unwrap_or("");
                match val {
                    Value::Struct(sv) => {
                        if !sname.is_empty() && sv.name != sname {
                            return Ok(false);
                        }
                        for (fname, fpat) in fields {
                            let Some((_, fval)) = sv.fields.iter().find(|(k, _)| k == fname) else {
                                return Ok(false);
                            };
                            if !self.match_pat(fpat, arm_vars, fval, bindings, line)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    Value::Enum(ev) => {
                        if ev.variant != sname && ev.type_name != sname {
                            return Ok(false);
                        }
                        for (fname, fpat) in fields {
                            let Some((_, fval)) = ev.fields.iter().find(|(k, _)| k == fname) else {
                                return Ok(false);
                            };
                            if !self.match_pat(fpat, arm_vars, fval, bindings, line)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Closures & User Functions
    // -----------------------------------------------------------------------

    fn take_pooled_scope(&mut self, params: &[String], vals: &[Value]) -> HashMap<String, Value> {
        let non_wild = params.iter().filter(|p| p.as_str() != "_").count();
        if let Some(mut scope) = self.scope_pool.pop() {
            if vals.len() >= params.len()
                && scope.len() == non_wild
                && params
                    .iter()
                    .all(|p| p == "_" || scope.contains_key(p.as_str()))
            {
                for (p, v) in params.iter().zip(vals.iter()) {
                    if p != "_"
                        && let Some(slot) = scope.get_mut(p.as_str())
                    {
                        *slot = v.clone();
                    }
                }
                return scope;
            }
            scope.clear();
            for (p, v) in params.iter().zip(vals.iter()) {
                if p != "_" {
                    scope.insert(p.clone(), v.clone());
                }
            }
            return scope;
        }
        let mut scope = HashMap::with_capacity(non_wild);
        for (p, v) in params.iter().zip(vals.iter()) {
            if p != "_" {
                scope.insert(p.clone(), v.clone());
            }
        }
        scope
    }

    #[inline]
    fn recycle_scope(&mut self, mut scope: HashMap<String, Value>) {
        if self.scope_pool.len() < 16 {
            for v in scope.values_mut() {
                *v = Value::Unit;
            }
            self.scope_pool.push(scope);
        }
    }

    fn push_closure_frame(&mut self, closure: &Closure, args: &[Value]) {
        let param_scope = if args.len() == 1
            && self.analysis.tuple_lambdas.contains(&closure.expr_id)
            && let Value::Tuple(rc) = &args[0]
        {
            self.take_pooled_scope(&closure.params, rc.as_slice())
        } else {
            self.take_pooled_scope(&closure.params, args)
        };
        if closure.is_stored {
            self.frames.push(CallFrame {
                owner_section: closure.owner_section,
                module_id: closure.module_id,
                is_function: true,
                scopes: vec![param_scope],
                captured_locals: closure.captured_locals.as_ref().map(Rc::clone),
                captured_common: closure.captured_common.as_ref().map(Rc::clone),
            });
        } else {
            self.frames.last_mut().unwrap().scopes.push(param_scope);
        }
    }

    #[inline(never)]
    fn catch_closure_return(&mut self, res: EvalResult<Value>) -> EvalResult<Value> {
        if let Err(EvalError::ReturnSignal) = res {
            let (val, _ret_line) = self.pending_return.take().unwrap_or((None, 0));
            Ok(val.unwrap_or(Value::Unit))
        } else {
            res
        }
    }

    #[inline(never)]
    fn call_closure(&mut self, closure: &Closure, args: &[Value], line: u32) -> EvalResult<Value> {
        self.tick()?;
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(EvalError::runtime(
                line,
                format!("превышена максимальная глубина вызовов ({MAX_CALL_DEPTH})"),
            ));
        }
        let is_stored = closure.is_stored;
        self.push_closure_frame(closure, args);
        self.call_depth += 1;
        let raw_res = self.eval_expr(&closure.body);
        self.call_depth -= 1;
        self.finish_closure(is_stored, raw_res)
    }

    #[inline(never)]
    fn finish_closure(&mut self, is_stored: bool, raw_res: EvalResult<Value>) -> EvalResult<Value> {
        let popped = if is_stored {
            self.frames.pop().and_then(|mut f| f.scopes.pop())
        } else {
            self.frames.last_mut().unwrap().scopes.pop()
        };
        if let Some(s) = popped {
            self.recycle_scope(s);
        }
        if matches!(raw_res, Err(EvalError::ReturnSignal)) {
            self.catch_closure_return(raw_res)
        } else {
            raw_res
        }
    }

    fn resolve_user_fn_in(&self, owner: SectionKind, name: &str) -> Option<Rc<FnDefEntry>> {
        if let Some(f) = self.functions.get(&(owner, name.to_string())) {
            return Some(Rc::clone(f));
        }
        if owner != SectionKind::Common
            && let Some(f) = self.functions.get(&(SectionKind::Common, name.to_string()))
        {
            return Some(Rc::clone(f));
        }
        None
    }

    fn resolve_user_fn(&self, name: &str) -> Option<Rc<FnDefEntry>> {
        if !self.current_frame_is_root() {
            return None;
        }
        self.resolve_user_fn_in(self.current_owner_section(), name)
    }

    #[inline(never)]
    fn prepare_user_fn_frame(
        &mut self,
        def: &FnDefEntry,
        recv: Option<&Expr>,
        args: &[Arg],
    ) -> EvalResult<Vec<(String, ResolvedPlace)>> {
        enum PreparedArg {
            Value(Value),
            MutatePlace(ResolvedPlace),
        }

        // Pass 1: evaluate non-mutate args and resolve mutate targets left-to-right
        // without reading mutate slots yet so later args (e.g. `push_back(a, a.pop())`)
        // can mutate `a` before the callee receives its value.
        let mut prepared = Vec::with_capacity(args.len());
        let mut writebacks: Vec<(String, ResolvedPlace)> = Vec::new();

        for (i, arg) in recv
            .into_iter()
            .chain(args.iter().map(|a| &a.value))
            .enumerate()
        {
            if def.is_param_mutate(self.analysis, i)
                && let Some(place) = self.resolve_place(arg)?
            {
                if let Some(pname) = def.params.get(i) {
                    writebacks.push((pname.clone(), place.clone()));
                }
                prepared.push(PreparedArg::MutatePlace(place));
                continue;
            }
            prepared.push(PreparedArg::Value(if i == 0 && recv.is_some() {
                self.eval_expr(arg)?
            } else {
                self.eval_arg_expr(arg)?
            }));
        }

        // Pass 2: read resolved mutate places after all argument expressions finish.
        let mut arg_vals = Vec::with_capacity(args.len());
        for item in prepared {
            match item {
                PreparedArg::Value(v) => arg_vals.push(v),
                PreparedArg::MutatePlace(place) => arg_vals.push(self.read_place(&place)?),
            }
        }

        let mut base_scope = HashMap::with_capacity(def.params.len());
        for (p, v) in def.params.iter().zip(arg_vals) {
            if p != "_" {
                base_scope.insert(p.clone(), v.fork_if_shared());
            }
        }

        for (_, place) in &writebacks {
            if place.steps.is_empty()
                && let PlaceRoot::FrameScope {
                    frame_idx,
                    scope_idx,
                    name,
                } = &place.root
            {
                let count = writebacks
                    .iter()
                    .filter(|(_, p)| p.steps.is_empty() && p.root == place.root)
                    .count();
                if count == 1
                    && let Some(slot) = self.frames[*frame_idx].scopes[*scope_idx].get_mut(name)
                {
                    *slot = Value::Unit;
                }
            }
        }

        let inherited_common = if matches!(def.module_id, None | Some(ROOT_MODULE_ID)) {
            self.frames
                .last()
                .filter(|f| Self::frame_is_root(f))
                .and_then(|f| f.captured_common.as_ref().map(Rc::clone))
        } else {
            None
        };

        let frame = CallFrame {
            owner_section: def.owner_section,
            module_id: def.module_id,
            is_function: true,
            scopes: vec![base_scope],
            captured_locals: None,
            captured_common: inherited_common,
        };
        self.frames.push(frame);
        Ok(writebacks)
    }

    fn fn_returns_value(&self, def: &FnDefEntry) -> bool {
        self.analysis
            .functions
            .get(&def.analysis_key)
            .is_some_and(|f| {
                f.may_return_null
                    || !matches!(
                        self.analysis.table.resolve_default(&f.ret),
                        Type::Unit | Type::Var(_)
                    )
            })
    }

    #[inline(never)]
    fn finish_user_fn_call(
        &mut self,
        def: &FnDefEntry,
        writebacks: Vec<(String, ResolvedPlace)>,
        exec_res: EvalResult<Control>,
    ) -> EvalResult<Value> {
        let popped = self.frames.pop().expect("pushed frame");
        let exec_res = match exec_res {
            Err(EvalError::ReturnSignal) => {
                let (value, line) = self.pending_return.take().unwrap_or((None, 0));
                Ok(Control::Return { value, line })
            }
            other => other,
        };
        if exec_res.is_err() {
            for (pname, place) in &writebacks {
                if place.steps.is_empty()
                    && let PlaceRoot::FrameScope {
                        frame_idx,
                        scope_idx,
                        name,
                    } = &place.root
                    && let Some(updated) = popped.scopes[0].get(pname)
                    && let Some(slot) = self.frames[*frame_idx].scopes[*scope_idx].get_mut(name)
                {
                    *slot = updated.clone();
                }
            }
        }
        let ctrl = exec_res?;
        for (pname, place) in writebacks {
            if let Some(updated) = popped.scopes[0].get(&pname) {
                self.write_place(&place, updated.clone())?;
            }
        }

        match ctrl {
            Control::Return { value: Some(v), .. } => Ok(v),
            Control::Return {
                value: None,
                line: ret_line,
            } => {
                if !self.fn_returns_value(def) {
                    Ok(Value::Unit)
                } else {
                    Err(EvalError::runtime(
                        ret_line,
                        format!("функция «{}» закончилась, не вернув значение", def.name),
                    ))
                }
            }
            Control::None => {
                if !self.fn_returns_value(def) {
                    Ok(Value::Unit)
                } else {
                    Err(EvalError::runtime(
                        def.def_line,
                        format!("функция «{}» закончилась, не вернув значение", def.name),
                    ))
                }
            }
            Control::Break | Control::Continue => Ok(Value::Unit),
        }
    }

    #[inline(never)]
    fn check_call(&mut self, def: &FnDefEntry, line: u32) -> EvalResult<()> {
        self.tick()?;
        if let Some(reason) = def.execution_error {
            return Err(EvalError::runtime(line, format!("{}: {reason}", def.name)));
        }
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(EvalError::runtime(
                line,
                format!("превышена максимальная глубина вызовов ({MAX_CALL_DEPTH})"),
            ));
        }
        Ok(())
    }

    #[inline(never)]
    fn host_call(&mut self, def: &FnDefEntry, args: &[Arg], line: u32) -> EvalResult<Value> {
        let values = args
            .iter()
            .map(|a| self.eval_arg_expr(&a.value))
            .collect::<EvalResult<Vec<_>>>()?;
        self.host
            .expect("host")
            .call_in(def.module_id.expect("host module"), &def.name, &values)
            .map_err(|e| EvalError::runtime(line, e))
    }

    #[inline(never)]
    fn call_user_fn(
        &mut self,
        def: Rc<FnDefEntry>,
        recv: Option<&Expr>,
        args: &[Arg],
        line: u32,
    ) -> EvalResult<Value> {
        self.check_call(&def, line)?;
        if recv.is_none()
            && self.host.is_some()
            && def
                .module_id
                .is_some_and(|id| self.host_modules.contains(&id))
        {
            return self.host_call(&def, args, line);
        }
        let writebacks = self.prepare_user_fn_frame(&def, recv, args)?;
        self.call_depth += 1;
        let result = self.exec_stmts(&def.body);
        self.call_depth -= 1;
        self.finish_user_fn_call(&def, writebacks, result)
    }

    #[inline(never)]
    fn call_user_method_vals(
        &mut self,
        def: Rc<FnDefEntry>,
        recv_val: Value,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        self.check_call(&def, line)?;
        let mut all_vals = Vec::with_capacity(pos.len() + 1);
        all_vals.push(recv_val);
        all_vals.extend(pos);
        let scope = self.take_pooled_scope(&def.params, &all_vals);
        let inherited_common = if matches!(def.module_id, None | Some(ROOT_MODULE_ID)) {
            self.frames
                .last()
                .filter(|f| Self::frame_is_root(f))
                .and_then(|f| f.captured_common.as_ref().map(Rc::clone))
        } else {
            None
        };
        let frame = CallFrame {
            owner_section: def.owner_section,
            module_id: def.module_id,
            is_function: true,
            scopes: vec![scope],
            captured_locals: None,
            captured_common: inherited_common,
        };
        self.call_depth += 1;
        self.frames.push(frame);
        let exec_res = self.exec_stmts(&def.body);
        self.call_depth -= 1;
        self.finish_user_fn_call(&def, Vec::new(), exec_res)
    }

    // -----------------------------------------------------------------------
    // Function calls (built-in & user & closure values)
    // -----------------------------------------------------------------------

    #[inline(never)]
    fn resolve_direct_call_fn(&self, func: &Expr) -> Option<Rc<FnDefEntry>> {
        if let Some(target_key) = self.analysis.resolved_call_targets.get(&func.id)
            && let Some(def) = self.scoped_fns.get(target_key)
        {
            return Some(Rc::clone(def));
        }
        if let ExprKind::Name(name) = &func.kind
            && !(self.analysis.names.contains_key(&func.id)
                && matches!(self.effective_type(func), Type::Func { .. }))
        {
            return self.resolve_user_fn(name);
        }
        None
    }

    fn eval_call(&mut self, expr: &Expr, func: &Expr, args: &[Arg]) -> EvalResult<Value> {
        if let Some(def) = self.resolve_direct_call_fn(func) {
            return self.call_user_fn(def, None, args, expr.line);
        }
        self.eval_non_user_call(expr, func, args)
    }

    #[inline(never)]
    fn eval_non_user_call(&mut self, expr: &Expr, func: &Expr, args: &[Arg]) -> EvalResult<Value> {
        let line = expr.line;

        match self.analysis.resolved_refs.get(&func.id) {
            Some(ResolvedRef::Builtin(canonical)) => {
                return self.eval_resolved_builtin_call(expr, canonical, args);
            }
            Some(ResolvedRef::EnumVariant { type_id, variant }) => {
                let (mod_id, tname) = self
                    .enum_names
                    .get(type_id)
                    .cloned()
                    .unwrap_or_else(|| (ROOT_MODULE_ID, "Enum".to_string()));
                let vname = variant.clone();
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval_arg_expr(&a.value)?);
                }
                if tname == "Result" {
                    return match (vname.as_str(), vals.into_iter().next()) {
                        ("Ok", Some(v)) => Ok(Value::result_val(Ok(v.fork_if_shared()))),
                        ("Err", Some(e)) => Ok(Value::result_val(Err(e.fork_if_shared()))),
                        _ => Err(EvalError::runtime(line, "некорректный вызов Result")),
                    };
                }
                let variant_idx = self
                    .analysis
                    .enum_defs
                    .get(type_id)
                    .and_then(|ed| ed.variants.iter().position(|(vn, _)| vn == &vname))
                    .unwrap_or(0);
                let vals = vals.into_iter().map(Value::fork_if_shared).collect();
                return Ok(Value::enum_val(mod_id, tname, vname, variant_idx, vals));
            }
            Some(ResolvedRef::TypeMethod {
                type_id,
                name: mname,
            }) => {
                if let Some((mod_id, tname)) = self
                    .struct_names
                    .get(type_id)
                    .or_else(|| self.enum_names.get(type_id))
                    .cloned()
                    && let Some(def) = self
                        .impl_methods
                        .get(&(mod_id, tname, mname.clone()))
                        .cloned()
                {
                    return self.call_user_fn(def, None, args, line);
                }
            }
            _ => {}
        }
        let ExprKind::Name(name) = &func.kind else {
            let callee = self.eval_expr(func)?;
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(self.eval_arg_expr(&a.value)?);
            }
            return match callee {
                Value::Closure(cl) => self.call_closure(&cl, &vals, line),
                _ => Err(EvalError::runtime(line, "значение не является функцией")),
            };
        };

        // Variable holding a stored lambda
        if matches!(self.effective_type(func), Type::Func { .. }) {
            let callee = self.lookup_var(name, line)?;
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(self.eval_arg_expr(&a.value)?);
            }
            return match callee {
                Value::Closure(cl) => self.call_closure(&cl, &vals, line),
                _ => Err(EvalError::runtime(line, "значение не является функцией")),
            };
        }

        self.eval_builtin_call_named(expr, name, args)
    }

    #[inline(never)]
    fn eval_path(&self, expr_id: usize, segs: &[String], line: u32) -> EvalResult<Value> {
        match self.analysis.resolved_refs.get(&expr_id) {
            Some(ResolvedRef::AxisConst(v)) => Ok(Value::Int(*v)),
            Some(ResolvedRef::Builtin(bname)) => self.lookup_var(bname, line),
            Some(ResolvedRef::ModConst { module_id, name }) => self
                .module_consts
                .get(&(*module_id, name.clone()))
                .cloned()
                .ok_or_else(|| EvalError::runtime(line, format!("неизвестная константа «{name}»"))),
            Some(ResolvedRef::EnumVariant { type_id, variant }) => {
                let (mod_id, tname) = self
                    .enum_names
                    .get(type_id)
                    .cloned()
                    .unwrap_or_else(|| (ROOT_MODULE_ID, "Enum".to_string()));
                let variant_idx = self
                    .analysis
                    .enum_defs
                    .get(type_id)
                    .and_then(|ed| ed.variants.iter().position(|(vn, _)| vn == variant))
                    .unwrap_or(0);
                Ok(Value::enum_val(
                    mod_id,
                    tname,
                    variant.clone(),
                    variant_idx,
                    Vec::new(),
                ))
            }
            _ => Err(EvalError::runtime(
                line,
                format!("путь «{}» не поддерживается в WASM", segs.join("::")),
            )),
        }
    }

    #[inline(never)]
    fn eval_resolved_builtin_call(
        &mut self,
        expr: &Expr,
        canonical: &str,
        args: &[Arg],
    ) -> EvalResult<Value> {
        self.eval_builtin_call_named(expr, canonical, args)
    }

    fn eval_builtin_call_named(
        &mut self,
        expr: &Expr,
        builtin_name: &str,
        args: &[Arg],
    ) -> EvalResult<Value> {
        let line = expr.line;
        if let Some(vis_op) = aoclang_core::infer::vis::strip_vis_builtin(builtin_name) {
            return self.eval_vis_op(expr, vis_op, None, args);
        }
        // Mutating built-in functions (`rotate!`, `roll!`, `rotate_to!`, `roll_to!`, `sorted!`) and `tap`
        match builtin_name {
            "rotate!" | "roll!" => return self.eval_mut_rotate(args, line, false),
            "rotate_to!" | "roll_to!" => return self.eval_mut_rotate(args, line, true),
            "sorted!" => return self.eval_mut_sorted(args, line),
            "tap" => return self.eval_tap(args, line),
            _ => {}
        }

        // Evaluate positional + named arguments left-to-right
        let mut pos = Vec::new();
        let mut named: HashMap<String, Value> = HashMap::new();
        for a in args {
            let v = self.eval_arg_expr(&a.value)?;
            match &a.name {
                None => pos.push(v),
                Some(k) => {
                    named.insert(k.clone(), v);
                }
            }
        }

        self.eval_builtin(builtin_name, pos, named, expr)
    }

    #[inline(never)]
    fn eval_tap(&mut self, args: &[Arg], line: u32) -> EvalResult<Value> {
        let val = self.eval_expr(&args[0].value)?;
        let cb_val = self.eval_arg_expr(&args[1].value)?;
        let cl = expect_closure(cb_val, line)?;
        let _ = self.call_closure(&cl, std::slice::from_ref(&val), line)?;
        Ok(val)
    }

    fn eval_mut_rotate(&mut self, args: &[Arg], line: u32, to_target: bool) -> EvalResult<Value> {
        let mut first_place: Option<Option<ResolvedPlace>> = None;
        let mut first_temp: Option<Value> = None;
        let mut second_val: Option<Value> = None;
        let mut dir = stdlib::DIR_LEFT;
        for a in args {
            match a.name.as_deref() {
                None if first_place.is_none() => {
                    let resolved = self.resolve_place(&a.value)?;
                    if resolved.is_none() {
                        first_temp = Some(self.eval_expr(&a.value)?);
                    }
                    first_place = Some(resolved);
                }
                None => second_val = Some(self.eval_expr(&a.value)?),
                Some("dir") => dir = self.eval_expr(&a.value)?.as_int(line)?,
                _ => {
                    let _ = self.eval_expr(&a.value)?;
                }
            }
        }
        let resolved_opt =
            first_place.ok_or_else(|| EvalError::runtime(line, "не хватает аргументов"))?;
        let arg2 = second_val.ok_or_else(|| EvalError::runtime(line, "не хватает аргументов"))?;

        if let Some(place) = resolved_opt {
            if !to_target {
                let k = arg2.as_int(line)?;
                self.with_place_mut(&place, |val| stdlib::rotate_val_in_place(val, k, dir, line))
            } else {
                self.with_place_mut(&place, |val| {
                    stdlib::rotate_to_val_in_place(val, &arg2, dir, line)
                })
            }
        } else if let Some(mut temp) = first_temp {
            if !to_target {
                let k = arg2.as_int(line)?;
                stdlib::rotate_val_in_place(&mut temp, k, dir, line)
            } else {
                stdlib::rotate_to_val_in_place(&mut temp, &arg2, dir, line)
            }
        } else {
            Err(EvalError::runtime(line, "ожидалась изменяемая переменная"))
        }
    }

    fn eval_mut_sorted(&mut self, args: &[Arg], line: u32) -> EvalResult<Value> {
        let mut first_place: Option<Option<ResolvedPlace>> = None;
        let mut first_temp: Option<Value> = None;
        let mut named: HashMap<String, Value> = HashMap::new();
        for a in args {
            match &a.name {
                None if first_place.is_none() => {
                    let resolved = self.resolve_place(&a.value)?;
                    if resolved.is_none() {
                        first_temp = Some(self.eval_expr(&a.value)?);
                    }
                    first_place = Some(resolved);
                }
                Some(k) => {
                    named.insert(k.clone(), self.eval_arg_expr(&a.value)?);
                }
                None => {
                    let _ = self.eval_expr(&a.value)?;
                }
            }
        }
        let resolved_opt =
            first_place.ok_or_else(|| EvalError::runtime(line, "sorted! требует список"))?;
        let opts = parse_sort_opts(&named, true, line)?;

        if let Some(place) = resolved_opt {
            let cur = self.read_place(&place)?;
            let xs = expect_list_rc(cur, line)?;
            let out = self.sort_list(&xs, &opts, line)?;
            self.write_place(&place, Value::list(out))?;
            Ok(Value::Unit)
        } else if let Some(temp) = first_temp {
            let xs = expect_list_rc(temp, line)?;
            let _ = self.sort_list(&xs, &opts, line)?;
            Ok(Value::Unit)
        } else {
            Err(EvalError::runtime(line, "ожидалась изменяемая переменная"))
        }
    }

    fn sort_list(&mut self, xs: &[Value], opts: &SortOpts, line: u32) -> EvalResult<Vec<Value>> {
        if let Some(n) = opts.first_n {
            if n < 0 {
                return Err(EvalError::runtime(
                    line,
                    format!("sorted: число элементов не может быть отрицательным: {n}"),
                ));
            }
            if n == 0 || xs.is_empty() {
                return Ok(Vec::new());
            }
        }
        let mut keyed: Vec<(OrdValue, usize)> = Vec::with_capacity(xs.len());
        match &opts.key_fn {
            Some(kf) => {
                for (i, item) in xs.iter().enumerate() {
                    let k = self.call_closure(kf, std::slice::from_ref(item), line)?;
                    keyed.push((OrdValue(k), i));
                }
            }
            None => {
                for (i, item) in xs.iter().enumerate() {
                    keyed.push((OrdValue(item.clone()), i));
                }
            }
        }
        let reverse = opts.reverse;
        let cmp = |a: &(OrdValue, usize), b: &(OrdValue, usize)| {
            let ord = if reverse {
                b.0.cmp(&a.0)
            } else {
                a.0.cmp(&b.0)
            };
            ord.then_with(|| a.1.cmp(&b.1))
        };
        if let Some(n) = opts.first_n {
            let take = usize::try_from(n).unwrap_or(usize::MAX);
            if take < keyed.len() {
                keyed.select_nth_unstable_by(take, cmp);
                keyed.truncate(take);
            }
        }
        keyed.sort_unstable_by(cmp);
        Ok(keyed
            .into_iter()
            .map(|(_, i)| xs[i].clone().fork_if_shared())
            .collect())
    }

    #[inline(never)]
    fn eval_builtin(
        &mut self,
        name: &str,
        pos: Vec<Value>,
        named: HashMap<String, Value>,
        expr: &Expr,
    ) -> EvalResult<Value> {
        let line = expr.line;
        match name {
            "print" => {
                if self.custom_show_methods.is_empty() {
                    for (i, arg) in pos.iter().enumerate() {
                        if i > 0 {
                            push_char_bounded(&mut self.stdout, ' ', line)?;
                        }
                        arg.try_show_top(&mut self.stdout, line)?;
                    }
                    push_char_bounded(&mut self.stdout, '\n', line)?;
                } else {
                    let mut line_buf = String::new();
                    for (i, arg) in pos.iter().enumerate() {
                        if i > 0 {
                            push_char_bounded(&mut line_buf, ' ', line)?;
                        }
                        self.eval_show_top(arg, &mut line_buf, line)?;
                    }
                    push_char_bounded(&mut line_buf, '\n', line)?;
                    push_str_bounded(&mut self.stdout, &line_buf, line)?;
                }
                Ok(Value::Unit)
            }
            "dbg" => {
                if pos.len() == 1 {
                    let mut buf = String::new();
                    self.eval_show_top(&pos[0], &mut buf, line)?;
                    push_str_bounded(&mut self.stdout, &buf, line)?;
                    Ok(pos.into_iter().next().unwrap())
                } else {
                    let mut out = String::new();
                    for arg in &pos {
                        self.eval_show_top(arg, &mut out, line)?;
                        check_single_alloc(out.len(), "dbg", line)?;
                    }
                    self.reserve_bytes(out.len(), "dbg", line)?;
                    push_str_bounded(&mut self.stdout, &out, line)?;
                    Ok(Value::str(out))
                }
            }
            "Ok" => Ok(Value::result_val(Ok(pos
                .into_iter()
                .next()
                .unwrap_or(Value::Unit)))),
            "Err" => Ok(Value::result_val(Err(pos
                .into_iter()
                .next()
                .unwrap_or(Value::Unit)))),
            "input" => Ok(Value::str(self.input_text)),
            "fail" => {
                let msg = match pos.first() {
                    Some(v) => self.eval_to_str(v, line)?,
                    None => String::new(),
                };
                Err(EvalError::runtime(line, msg))
            }
            "str" => Ok(Value::str(self.eval_to_str(&pos[0], line)?)),
            "int" => match &pos[0] {
                Value::Int(n) => Ok(Value::Int(*n)),
                Value::SizedInt(s) => Ok(Value::Int(s.to_i128_lossy() as i64)),
                Value::Float(x) => Ok(Value::Int(*x as i64)),
                Value::F32(x) => Ok(Value::Int(*x as i64)),
                Value::Str(s) => Ok(Value::Int(stdlib::parse_int(s, line)?)),
                other => {
                    let s = self.eval_to_str(other, line)?;
                    Ok(Value::Int(stdlib::parse_int(&s, line)?))
                }
            },
            "float" => match &pos[0] {
                Value::Float(x) => Ok(Value::Float(*x)),
                Value::F32(x) => Ok(Value::Float(f64::from(*x))),
                Value::Int(n) => Ok(Value::Float(*n as f64)),
                Value::SizedInt(s) => Ok(Value::Float(s.to_f64())),
                Value::Str(s) => Ok(Value::Float(stdlib::parse_float(s, line)?)),
                other => {
                    let s = self.eval_to_str(other, line)?;
                    Ok(Value::Float(stdlib::parse_float(&s, line)?))
                }
            },
            "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
            | "u128" | "usize" | "f32" | "f64" => match &pos[0] {
                Value::Str(s) => stdlib::parse_sized_num(name, s, line),
                other => {
                    let target = match name {
                        "i8" => Type::I8,
                        "i16" => Type::I16,
                        "i32" => Type::I32,
                        "i64" => Type::Int,
                        "i128" => Type::I128,
                        "isize" => Type::Isize,
                        "u8" => Type::U8,
                        "u16" => Type::U16,
                        "u32" => Type::U32,
                        "u64" => Type::U64,
                        "u128" => Type::U128,
                        "usize" => Type::Usize,
                        "f32" => Type::F32,
                        "f64" => Type::Float,
                        _ => unreachable!(),
                    };
                    stdlib::cast_value(other.clone(), &target, line)
                }
            },
            "Bytes" => {
                if pos.is_empty() {
                    Ok(Value::bytes(Vec::new()))
                } else {
                    match &pos[0] {
                        Value::Bytes(bs) => Ok(Value::Bytes(bs.clone())),
                        Value::Str(s) => {
                            let bytes = s.as_bytes().to_vec();
                            self.reserve_bytes(bytes.len(), "Bytes", line)?;
                            Ok(Value::bytes(bytes))
                        }
                        Value::List(xs) => {
                            let mut bytes = Vec::with_capacity(xs.len());
                            for item in xs.iter() {
                                let b = match item {
                                    Value::SizedInt(s) => s.to_i128_lossy() as u8,
                                    Value::Int(n) => *n as u8,
                                    other => other.as_int(line)? as u8,
                                };
                                bytes.push(b);
                            }
                            self.reserve_bytes(bytes.len(), "Bytes", line)?;
                            Ok(Value::bytes(bytes))
                        }
                        _ => Err(EvalError::runtime(line, "недопустимый аргумент для Bytes")),
                    }
                }
            }
            "Bytes_from" => match &pos[0] {
                Value::Bytes(bs) => Ok(Value::Bytes(bs.clone())),
                Value::Str(s) => {
                    let bytes = s.as_bytes().to_vec();
                    self.reserve_bytes(bytes.len(), "Bytes::from", line)?;
                    Ok(Value::bytes(bytes))
                }
                Value::List(xs) => {
                    let mut bytes = Vec::with_capacity(xs.len());
                    for item in xs.iter() {
                        let b = match item {
                            Value::SizedInt(s) => s.to_i128_lossy() as u8,
                            Value::Int(n) => *n as u8,
                            other => other.as_int(line)? as u8,
                        };
                        bytes.push(b);
                    }
                    self.reserve_bytes(bytes.len(), "Bytes::from", line)?;
                    Ok(Value::bytes(bytes))
                }
                _ => Err(EvalError::runtime(
                    line,
                    "Bytes::from ожидает строку, список u8 или Bytes",
                )),
            },
            "Bytes_from_static" => match &pos[0] {
                Value::Bytes(bs) => Ok(Value::Bytes(bs.clone())),
                Value::Str(s) => {
                    let bytes = s.as_bytes().to_vec();
                    self.reserve_bytes(bytes.len(), "Bytes::from_static", line)?;
                    Ok(Value::bytes(bytes))
                }
                _ => Err(EvalError::runtime(
                    line,
                    "Bytes::from_static ожидает строковый литерал",
                )),
            },
            "range" => match pos.as_slice() {
                [stop] => self.materialize_range(0, stop.as_int(line)?, false, false, line),
                [start, stop] => self.materialize_range(
                    ordinal(start, line)?,
                    ordinal(stop, line)?,
                    false,
                    matches!(start, Value::Char(_)),
                    line,
                ),
                [start, stop, step] => self.materialize_step_range(
                    start.as_int(line)?,
                    stop.as_int(line)?,
                    step.as_int(line)?,
                    line,
                ),
                _ => Err(EvalError::runtime(
                    line,
                    "range принимает от 1 до 3 аргументов",
                )),
            },
            "len" => match &pos[0] {
                Value::List(xs) => Ok(Value::Int(xs.len() as i64)),
                Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
                Value::Bytes(bs) => Ok(Value::Int(bs.len() as i64)),
                Value::Dict(m) => Ok(Value::Int(m.len() as i64)),
                Value::Set(s) => Ok(Value::Int(s.len() as i64)),
                Value::Grid(g) => Ok(Value::Int((g.w * g.h) as i64)),
                Value::RectIndex(idx) => Ok(Value::Int(idx.len() as i64)),
                Value::Bits(b) => Ok(Value::Int(b.count())),
                Value::Geom(g) => match g.as_ref() {
                    GeomValue::Box2(r) => Ok(Value::Int(r.cells(line)?)),
                    GeomValue::Box3(b) => Ok(Value::Int(b.cells(line)?)),
                    _ => Err(EvalError::runtime(line, "len не поддерживается")),
                },
                Value::Tuple(t) => Ok(Value::Int(t.len() as i64)),
                _ => Err(EvalError::runtime(line, "len не поддерживается")),
            },
            "abs" | "sign" | "sqrt" | "floor" | "ceil" | "round" => {
                self.eval_math_unary(name, &pos[0], line, None)
            }
            "sum" => {
                let ty = self.expr_type(expr);
                let sized_kind = type_to_sized_int_kind(&ty);
                if let Value::Set(s) = &pos[0] {
                    let first = s.iter().next().map(|o| &o.0);
                    if ty == Type::F32
                        || (ty != Type::Float && matches!(first, Some(Value::F32(_))))
                    {
                        let mut total = 0.0f32;
                        for item in s.iter() {
                            total += match &item.0 {
                                Value::F32(f) => *f,
                                other => other.as_float(line)? as f32,
                            };
                        }
                        return Ok(Value::F32(total));
                    }
                    if ty == Type::Float || matches!(first, Some(Value::Float(_))) {
                        let mut total = 0.0f64;
                        for item in s.iter() {
                            total += item.0.as_float(line)?;
                        }
                        return Ok(Value::Float(total));
                    }
                    if let Some(kind) = sized_kind.or_else(|| match first {
                        Some(Value::SizedInt(sv)) => Some(sv.kind()),
                        _ => None,
                    }) {
                        let mut acc = SizedIntVal::zero(kind);
                        for item in s.iter() {
                            let Value::SizedInt(sv) = &item.0 else {
                                return Err(EvalError::runtime(
                                    line,
                                    "sum ожидает числа или маски",
                                ));
                            };
                            let Value::SizedInt(next) = stdlib::sized_int_binop_with_policy(
                                BinOp::Add,
                                &acc,
                                sv,
                                self.overflow,
                                line,
                            )?
                            else {
                                unreachable!()
                            };
                            acc = (*next).clone();
                        }
                        return Ok(Value::sized_int(acc));
                    }
                    let mut total = 0i64;
                    for item in s.iter() {
                        match &item.0 {
                            Value::Int(n) => total = self.i64_add_overflow(total, *n, line)?,
                            Value::Bool(b) => {
                                total = self.i64_add_overflow(total, i64::from(*b), line)?;
                            }
                            _ => {
                                return Err(EvalError::runtime(
                                    line,
                                    "sum ожидает числа или маски",
                                ));
                            }
                        }
                    }
                    return Ok(Value::Int(total));
                }
                let xs = expect_list_ref(&pos[0], line)?;
                let first = xs.first();
                if ty == Type::F32 || (ty != Type::Float && matches!(first, Some(Value::F32(_)))) {
                    let mut total = 0.0f32;
                    for x in xs {
                        total += match x {
                            Value::F32(f) => *f,
                            other => other.as_float(line)? as f32,
                        };
                    }
                    Ok(Value::F32(total))
                } else if ty == Type::Float || matches!(first, Some(Value::Float(_))) {
                    let mut total = 0.0f64;
                    for x in xs {
                        total += x.as_float(line)?;
                    }
                    Ok(Value::Float(total))
                } else if let Some(kind) = sized_kind.or_else(|| match first {
                    Some(Value::SizedInt(sv)) => Some(sv.kind()),
                    _ => None,
                }) {
                    let mut acc = SizedIntVal::zero(kind);
                    for x in xs {
                        let Value::SizedInt(sv) = x else {
                            return Err(EvalError::runtime(line, "sum ожидает числа или маски"));
                        };
                        let Value::SizedInt(next) = stdlib::sized_int_binop_with_policy(
                            BinOp::Add,
                            &acc,
                            sv,
                            self.overflow,
                            line,
                        )?
                        else {
                            unreachable!()
                        };
                        acc = (*next).clone();
                    }
                    Ok(Value::sized_int(acc))
                } else {
                    let mut total = 0i64;
                    for x in xs {
                        match x {
                            Value::Int(n) => total = self.i64_add_overflow(total, *n, line)?,
                            Value::Bool(b) => {
                                total = self.i64_add_overflow(total, i64::from(*b), line)?;
                            }
                            Value::Float(f) => {
                                return Ok(Value::Float(total as f64 + *f));
                            }
                            _ => {
                                return Err(EvalError::runtime(
                                    line,
                                    "sum ожидает числа или маски",
                                ));
                            }
                        }
                    }
                    Ok(Value::Int(total))
                }
            }
            "prod" => {
                let ty = self.expr_type(expr);
                let sized_kind = type_to_sized_int_kind(&ty);
                if let Value::Set(s) = &pos[0] {
                    let first = s.iter().next().map(|o| &o.0);
                    if ty == Type::F32 || matches!(first, Some(Value::F32(_))) {
                        let mut total = 1.0f32;
                        for item in s.iter() {
                            total *= item.0.as_float(line)? as f32;
                        }
                        return Ok(Value::F32(total));
                    }
                    if ty == Type::Float || matches!(first, Some(Value::Float(_))) {
                        let mut total = 1.0f64;
                        for item in s.iter() {
                            total *= item.0.as_float(line)?;
                        }
                        return Ok(Value::Float(total));
                    }
                    if let Some(kind) = sized_kind.or_else(|| match first {
                        Some(Value::SizedInt(sv)) => Some(sv.kind()),
                        _ => None,
                    }) {
                        let mut acc = SizedIntVal::one(kind);
                        for item in s.iter() {
                            let Value::SizedInt(sv) = &item.0 else {
                                return Err(EvalError::runtime(line, "prod ожидает числа"));
                            };
                            let Value::SizedInt(next) = stdlib::sized_int_binop_with_policy(
                                BinOp::Mul,
                                &acc,
                                sv,
                                self.overflow,
                                line,
                            )?
                            else {
                                unreachable!()
                            };
                            acc = (*next).clone();
                        }
                        return Ok(Value::sized_int(acc));
                    }
                    let mut total = 1i64;
                    for item in s.iter() {
                        total = self.i64_mul_overflow(total, item.0.as_int(line)?, line)?;
                    }
                    return Ok(Value::Int(total));
                }
                let xs = expect_list_ref(&pos[0], line)?;
                let first = xs.first();
                if ty == Type::F32 || (ty != Type::Float && matches!(first, Some(Value::F32(_)))) {
                    let mut total = 1.0f32;
                    for x in xs {
                        total *= match x {
                            Value::F32(f) => *f,
                            other => other.as_float(line)? as f32,
                        };
                    }
                    Ok(Value::F32(total))
                } else if ty == Type::Float || matches!(first, Some(Value::Float(_))) {
                    let mut total = 1.0f64;
                    for x in xs {
                        total *= x.as_float(line)?;
                    }
                    Ok(Value::Float(total))
                } else if let Some(kind) = sized_kind.or_else(|| match first {
                    Some(Value::SizedInt(sv)) => Some(sv.kind()),
                    _ => None,
                }) {
                    let mut acc = SizedIntVal::one(kind);
                    for x in xs {
                        let Value::SizedInt(sv) = x else {
                            return Err(EvalError::runtime(line, "prod ожидает числа"));
                        };
                        let Value::SizedInt(next) = stdlib::sized_int_binop_with_policy(
                            BinOp::Mul,
                            &acc,
                            sv,
                            self.overflow,
                            line,
                        )?
                        else {
                            unreachable!()
                        };
                        acc = (*next).clone();
                    }
                    Ok(Value::sized_int(acc))
                } else {
                    let mut total = 1i64;
                    for x in xs {
                        total = self.i64_mul_overflow(total, x.as_int(line)?, line)?;
                    }
                    Ok(Value::Int(total))
                }
            }
            "mean" => {
                let xs_cow = expect_seq_cow(&pos[0], line)?;
                let xs = xs_cow.as_ref();
                if xs.is_empty() {
                    return Err(EvalError::runtime(line, "среднее пустого списка"));
                }
                if matches!(xs[0], Value::Float(_) | Value::F32(_) | Value::SizedInt(_)) {
                    let mut total = 0.0f64;
                    for x in xs {
                        total += x.as_float(line)?;
                    }
                    Ok(Value::Float(total / xs.len() as f64))
                } else {
                    let mut total = 0i128;
                    for x in xs {
                        total += i128::from(x.as_int(line)?);
                    }
                    Ok(Value::Float(total as f64 / xs.len() as f64))
                }
            }
            "median" => {
                let xs_cow = expect_seq_cow(&pos[0], line)?;
                let xs = xs_cow.as_ref();
                if xs.is_empty() {
                    return Err(EvalError::runtime(line, "медиана пустого списка"));
                }
                if matches!(xs[0], Value::F32(_)) {
                    let mut fs: Vec<f32> = xs
                        .iter()
                        .map(|v| match v {
                            Value::F32(f) => Ok(*f),
                            other => other.as_float(line).map(|f| f as f32),
                        })
                        .collect::<EvalResult<_>>()?;
                    fs.sort_by(f32::total_cmp);
                    let n = fs.len();
                    if n % 2 == 1 {
                        Ok(Value::F32(fs[n / 2]))
                    } else {
                        Ok(Value::F32((fs[n / 2 - 1] + fs[n / 2]) / 2.0))
                    }
                } else if matches!(xs[0], Value::Float(_)) {
                    let mut fs: Vec<f64> = xs
                        .iter()
                        .map(|v| v.as_float(line))
                        .collect::<EvalResult<_>>()?;
                    fs.sort_by(f64::total_cmp);
                    let n = fs.len();
                    if n % 2 == 1 {
                        Ok(Value::Float(fs[n / 2]))
                    } else {
                        Ok(Value::Float((fs[n / 2 - 1] + fs[n / 2]) / 2.0))
                    }
                } else {
                    let mut sorted = xs.to_vec();
                    sorted.sort_by(|a, b| a.aoc_cmp(b));
                    Ok(sorted[(sorted.len() - 1) / 2].clone())
                }
            }
            "cumsum" => {
                let xs_cow = expect_seq_cow(&pos[0], line)?;
                let xs = xs_cow.as_ref();
                self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "cumsum", line)?;
                match xs.first() {
                    None => Ok(Value::list(Vec::new())),
                    Some(Value::F32(_)) => {
                        let mut total = 0.0f32;
                        Ok(Value::list(
                            xs.iter()
                                .map(|v| {
                                    total += match v {
                                        Value::F32(f) => *f,
                                        other => other.as_float(line)? as f32,
                                    };
                                    Ok(Value::F32(total))
                                })
                                .collect::<EvalResult<_>>()?,
                        ))
                    }
                    Some(Value::Float(_)) => {
                        let mut total = 0.0;
                        Ok(Value::list(
                            xs.iter()
                                .map(|v| {
                                    total += v.as_float(line)?;
                                    Ok(Value::Float(total))
                                })
                                .collect::<EvalResult<_>>()?,
                        ))
                    }
                    Some(Value::SizedInt(first)) => {
                        let mut acc = SizedIntVal::zero(first.kind());
                        let mut out = Vec::with_capacity(xs.len());
                        for v in xs {
                            let Value::SizedInt(sv) = v else {
                                return Err(EvalError::runtime(line, "cumsum ожидает числа"));
                            };
                            let Value::SizedInt(next) = stdlib::sized_int_binop_with_policy(
                                BinOp::Add,
                                &acc,
                                sv,
                                self.overflow,
                                line,
                            )?
                            else {
                                unreachable!()
                            };
                            acc = (*next).clone();
                            out.push(Value::SizedInt(next));
                        }
                        Ok(Value::list(out))
                    }
                    _ => {
                        let mut total = 0i64;
                        let mut out = Vec::with_capacity(xs.len());
                        for v in xs {
                            total = self.i64_add_overflow(total, v.as_int(line)?, line)?;
                            out.push(Value::Int(total));
                        }
                        Ok(Value::list(out))
                    }
                }
            }
            "diff" => {
                let xs_cow = expect_seq_cow(&pos[0], line)?;
                let xs = xs_cow.as_ref();
                if xs.len() < 2 {
                    return Ok(Value::list(Vec::new()));
                }
                self.reserve_bytes(
                    (xs.len() - 1).saturating_mul(size_of::<Value>()),
                    "diff",
                    line,
                )?;
                match &xs[0] {
                    Value::F32(_) => {
                        let mut out = Vec::with_capacity(xs.len() - 1);
                        for w in xs.windows(2) {
                            let a = match &w[0] {
                                Value::F32(f) => *f,
                                other => other.as_float(line)? as f32,
                            };
                            let b = match &w[1] {
                                Value::F32(f) => *f,
                                other => other.as_float(line)? as f32,
                            };
                            out.push(Value::F32(b - a));
                        }
                        Ok(Value::list(out))
                    }
                    Value::Float(_) => {
                        let mut out = Vec::with_capacity(xs.len() - 1);
                        for w in xs.windows(2) {
                            out.push(Value::Float(w[1].as_float(line)? - w[0].as_float(line)?));
                        }
                        Ok(Value::list(out))
                    }
                    Value::SizedInt(_) => {
                        let mut out = Vec::with_capacity(xs.len() - 1);
                        for w in xs.windows(2) {
                            let (Value::SizedInt(a), Value::SizedInt(b)) = (&w[0], &w[1]) else {
                                return Err(EvalError::runtime(line, "diff ожидает числа"));
                            };
                            out.push(stdlib::sized_int_binop_with_policy(
                                BinOp::Sub,
                                b,
                                a,
                                self.overflow,
                                line,
                            )?);
                        }
                        Ok(Value::list(out))
                    }
                    _ => {
                        let mut out = Vec::with_capacity(xs.len() - 1);
                        for w in xs.windows(2) {
                            let b = w[1].as_int(line)?;
                            let a = w[0].as_int(line)?;
                            out.push(Value::Int(self.i64_sub_overflow(b, a, line)?));
                        }
                        Ok(Value::list(out))
                    }
                }
            }
            "min" | "max" => {
                let is_min = name == "min";
                let key_cl = named
                    .get("key")
                    .cloned()
                    .map(|v| expect_closure(v, line))
                    .transpose()?;
                if pos.len() == 1
                    && let Value::Set(s) = &pos[0]
                {
                    if s.is_empty() {
                        let msg = if key_cl.is_some() {
                            format!("{name} от пустого списка")
                        } else {
                            format!("{name} от пустого множества")
                        };
                        return Err(EvalError::runtime(line, msg));
                    }
                    if let Some(kf) = key_cl {
                        let xs_rc = expect_seq_rc(pos[0].clone(), line)?;
                        let mut best_idx = 0;
                        let mut best_key =
                            self.call_closure(&kf, std::slice::from_ref(&xs_rc[0]), line)?;
                        for (i, item) in xs_rc.iter().enumerate().skip(1) {
                            let cand = self.call_closure(&kf, std::slice::from_ref(item), line)?;
                            let better = if is_min {
                                cand.aoc_cmp(&best_key).is_lt()
                            } else {
                                cand.aoc_cmp(&best_key).is_gt()
                            };
                            if better {
                                best_idx = i;
                                best_key = cand;
                            }
                        }
                        return Ok(xs_rc[best_idx].clone());
                    }
                    let chosen = if is_min {
                        s.iter().next()
                    } else {
                        s.iter().next_back()
                    };
                    return Ok(chosen.expect("non-empty").0.clone());
                }
                if pos.len() == 1
                    && let Value::List(xs) = &pos[0]
                {
                    if xs.is_empty() {
                        return Err(EvalError::runtime(
                            line,
                            format!("{name} от пустого списка"),
                        ));
                    }
                    if let Some(kf) = key_cl {
                        let xs_rc = Rc::clone(xs);
                        let mut best_idx = 0;
                        let mut best_key =
                            self.call_closure(&kf, std::slice::from_ref(&xs_rc[0]), line)?;
                        for (i, item) in xs_rc.iter().enumerate().skip(1) {
                            let cand = self.call_closure(&kf, std::slice::from_ref(item), line)?;
                            let better = if is_min {
                                cand.aoc_cmp(&best_key).is_lt()
                            } else {
                                cand.aoc_cmp(&best_key).is_gt()
                            };
                            if better {
                                best_idx = i;
                                best_key = cand;
                            }
                        }
                        return Ok(xs_rc[best_idx].clone());
                    }
                    let mut best = xs[0].clone();
                    for item in &xs[1..] {
                        let better = if is_min {
                            item.aoc_partial_cmp(&best) == Some(std::cmp::Ordering::Less)
                        } else {
                            item.aoc_partial_cmp(&best) == Some(std::cmp::Ordering::Greater)
                        };
                        if better {
                            best = item.clone();
                        }
                    }
                    return Ok(best);
                }
                if pos.len() == 2
                    && (matches!(pos[0], Value::Set(_)) || matches!(pos[1], Value::Set(_)))
                {
                    let (set, scalar) = match (&pos[0], &pos[1]) {
                        (Value::Set(s), sc) => (s, sc),
                        (sc, Value::Set(s)) => (s, sc),
                        _ => unreachable!(),
                    };
                    let mut out = BTreeSet::new();
                    for item in set.iter() {
                        let x = &item.0;
                        let pick_scalar = if is_min {
                            scalar.aoc_partial_cmp(x) == Some(std::cmp::Ordering::Less)
                        } else {
                            scalar.aoc_partial_cmp(x) == Some(std::cmp::Ordering::Greater)
                        };
                        out.insert(OrdValue(if pick_scalar {
                            scalar.clone()
                        } else {
                            x.clone()
                        }));
                    }
                    self.reserve_bytes(
                        out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                        name,
                        line,
                    )?;
                    return Ok(Value::set(out));
                }
                if pos.len() == 2
                    && (matches!(pos[0], Value::List(_)) || matches!(pos[1], Value::List(_)))
                {
                    let (xs, scalar) = match (&pos[0], &pos[1]) {
                        (Value::List(xs), s) => (xs, s),
                        (s, Value::List(xs)) => (xs, s),
                        _ => unreachable!(),
                    };
                    self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), name, line)?;
                    let out = xs
                        .iter()
                        .map(|x| {
                            let pick_scalar = if is_min {
                                scalar.aoc_partial_cmp(x) == Some(std::cmp::Ordering::Less)
                            } else {
                                scalar.aoc_partial_cmp(x) == Some(std::cmp::Ordering::Greater)
                            };
                            if pick_scalar {
                                scalar.clone()
                            } else {
                                x.clone()
                            }
                        })
                        .collect();
                    return Ok(Value::list(out));
                }
                let mut best = pos[0].clone();
                for item in &pos[1..] {
                    let better = if is_min {
                        item.aoc_partial_cmp(&best) == Some(std::cmp::Ordering::Less)
                    } else {
                        item.aoc_partial_cmp(&best) == Some(std::cmp::Ordering::Greater)
                    };
                    if better {
                        best = item.clone();
                    }
                }
                Ok(best)
            }
            "find" => {
                let xs = expect_list_ref(&pos[0], line)?;
                let mut out = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    if x.as_bool(line)? {
                        out.push(Value::Int(i as i64));
                    }
                }
                self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "find", line)?;
                Ok(Value::list(out))
            }
            "all" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                for x in xs.iter() {
                    if !x.as_bool(line)? {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(true))
            }
            "any" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                for x in xs.iter() {
                    if x.as_bool(line)? {
                        return Ok(Value::Bool(true));
                    }
                }
                Ok(Value::Bool(false))
            }
            "count" => {
                if pos.len() == 1 {
                    let xs = expect_seq_cow(&pos[0], line)?;
                    let mut n = 0i64;
                    for x in xs.iter() {
                        if x.as_bool(line)? {
                            n += 1;
                        }
                    }
                    Ok(Value::Int(n))
                } else {
                    let xs = expect_seq_rc(pos[0].clone(), line)?;
                    let pred = expect_closure(pos[1].clone(), line)?;
                    let mut n = 0i64;
                    for x in xs.iter() {
                        if self
                            .call_closure(&pred, std::slice::from_ref(x), line)?
                            .as_bool(line)?
                        {
                            n += 1;
                        }
                    }
                    Ok(Value::Int(n))
                }
            }
            "sorted" => {
                let xs = expect_seq_rc(pos.into_iter().next().unwrap(), line)?;
                let opts = parse_sort_opts(&named, true, line)?;
                let out = self.sort_list(&xs, &opts, line)?;
                self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "sorted", line)?;
                Ok(Value::list(out))
            }
            "reversed" => match pos.into_iter().next().unwrap() {
                Value::List(rc) => {
                    self.reserve_bytes(
                        rc.len().saturating_mul(size_of::<Value>()),
                        "reversed",
                        line,
                    )?;
                    let mut xs = Rc::unwrap_or_clone(rc);
                    xs.reverse();
                    Ok(Value::list(xs))
                }
                Value::Set(s) => {
                    self.reserve_bytes(
                        s.len().saturating_mul(size_of::<Value>()),
                        "reversed",
                        line,
                    )?;
                    Ok(Value::list(s.iter().rev().map(|o| o.0.clone()).collect()))
                }
                Value::Str(s) => {
                    self.reserve_bytes(s.len(), "reversed", line)?;
                    Ok(Value::str(s.chars().rev().collect::<String>()))
                }
                _ => Err(EvalError::runtime(
                    line,
                    "reversed требует список, множество или строку",
                )),
            },
            "repeat_to" => {
                let n = pos[1].as_int(line)?;
                self.eval_repeat_to(&pos[0], n, line)
            }
            "period_len" => self.eval_period_len(&pos[0], named.get("wild"), line),
            "period" => self.eval_period(&pos[0], named.get("wild"), named.get("fill"), line),
            "rotate" | "roll" => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                let k = pos[1].as_int(line)?;
                stdlib::rotate_val(pos.into_iter().next().unwrap(), k, dir, line)
            }
            "rotate_to" | "roll_to" => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                let mut it = pos.into_iter();
                let seq = it.next().unwrap();
                let target = it.next().unwrap();
                stdlib::rotate_to_val(seq, &target, dir, line)
            }
            "zip" => {
                let lists: Vec<std::borrow::Cow<'_, [Value]>> = pos
                    .iter()
                    .map(|v| expect_seq_cow(v, line))
                    .collect::<EvalResult<_>>()?;
                let min_len = lists.iter().map(|l| l.len()).min().unwrap_or(0);
                let tuple_cells = min_len
                    .saturating_mul(lists.len().saturating_add(1))
                    .saturating_mul(size_of::<Value>());
                self.reserve_bytes(tuple_cells, "zip", line)?;
                let mut out = Vec::with_capacity(min_len);
                for i in 0..min_len {
                    let tuple = lists.iter().map(|l| l[i].clone()).collect();
                    out.push(Value::tuple(tuple));
                }
                Ok(Value::list(out))
            }
            "pairs" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let n = xs.len().saturating_sub(1);
                self.reserve_bytes(n.saturating_mul(3 * size_of::<Value>()), "pairs", line)?;
                Ok(Value::list(
                    xs.windows(2)
                        .map(|w| Value::tuple(vec![w[0].clone(), w[1].clone()]))
                        .collect(),
                ))
            }
            "triples" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let n = xs.len().saturating_sub(2);
                self.reserve_bytes(n.saturating_mul(4 * size_of::<Value>()), "triples", line)?;
                Ok(Value::list(
                    xs.windows(3)
                        .map(|w| Value::tuple(vec![w[0].clone(), w[1].clone(), w[2].clone()]))
                        .collect(),
                ))
            }
            "windows" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos[1].as_int(line)?;
                self.list_windows(&xs, k, line)
            }
            "chunks" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos[1].as_int(line)?;
                self.list_chunks(&xs, k, line)
            }
            "take" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let n = pos[1].as_int(line)?;
                self.list_take(&xs, n, line)
            }
            "drop" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let n = pos[1].as_int(line)?;
                self.list_drop(&xs, n, line)
            }
            "enumerate" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                self.reserve_bytes(
                    xs.len().saturating_mul(3 * size_of::<Value>()),
                    "enumerate",
                    line,
                )?;
                Ok(Value::list(
                    xs.iter()
                        .enumerate()
                        .map(|(i, x)| Value::tuple(vec![Value::Int(i as i64), x.clone()]))
                        .collect(),
                ))
            }
            "rle" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let out = list_rle(&xs);
                self.reserve_bytes(
                    out.len().saturating_mul(3 * size_of::<Value>()),
                    "rle",
                    line,
                )?;
                Ok(Value::list(out))
            }
            "count_by" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let mut map: BTreeMap<OrdValue, i64> = BTreeMap::new();
                for x in xs.iter() {
                    *map.entry(OrdValue(x.clone())).or_insert(0) += 1;
                }
                self.reserve_bytes(
                    map.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    "count_by",
                    line,
                )?;
                Ok(Value::dict(
                    map.into_iter().map(|(k, c)| (k, Value::Int(c))).collect(),
                ))
            }
            "group_by" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let key_fn = expect_closure(pos[1].clone(), line)?;
                let mut groups: BTreeMap<OrdValue, Vec<Value>> = BTreeMap::new();
                for x in xs.iter() {
                    let k = self.call_closure(&key_fn, std::slice::from_ref(x), line)?;
                    groups.entry(OrdValue(k)).or_default().push(x.clone());
                }
                self.reserve_bytes(
                    xs.len().saturating_mul(size_of::<Value>())
                        + groups.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    "group_by",
                    line,
                )?;
                Ok(Value::dict(
                    groups
                        .into_iter()
                        .map(|(k, v)| (k, Value::list(v)))
                        .collect(),
                ))
            }
            "most_common" | "least_common" => {
                let desc = name == "most_common";
                let limit = pos.get(1).map(|v| v.as_int(line)).transpose()?;
                match &pos[0] {
                    Value::List(xs) => Ok(Value::list(stdlib::most_or_least_common_list(
                        xs, limit, desc, name, line,
                    )?)),
                    Value::Set(s) => {
                        let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                        Ok(Value::list(stdlib::most_or_least_common_list(
                            &xs, limit, desc, name, line,
                        )?))
                    }
                    Value::Dict(map) => Ok(Value::list(stdlib::most_or_least_common_dict(
                        map, limit, desc, name, line,
                    )?)),
                    _ => Err(EvalError::runtime(
                        line,
                        format!("{name} требует список, множество или словарь"),
                    )),
                }
            }
            "unique" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let out = stdlib::list_unique(&xs);
                self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "unique", line)?;
                Ok(Value::list(out))
            }
            "transpose" => {
                let rows = expect_list_rc(pos.into_iter().next().unwrap(), line)?;
                let mut width_opt: Option<usize> = None;
                for r in rows.iter() {
                    let row_slice = expect_list_ref(r, line)?;
                    if let Some(w) = width_opt {
                        if row_slice.len() != w {
                            return Err(EvalError::runtime(line, "transpose: строки разной длины"));
                        }
                    } else {
                        width_opt = Some(row_slice.len());
                    }
                }
                let width = width_opt.unwrap_or(0);
                let total_cells = rows
                    .len()
                    .checked_mul(width)
                    .and_then(|c| c.checked_add(width))
                    .and_then(|c| c.checked_mul(size_of::<Value>()))
                    .unwrap_or(usize::MAX);
                self.reserve_bytes(total_cells, "transpose", line)?;
                let mut out: Vec<Vec<Value>> =
                    (0..width).map(|_| Vec::with_capacity(rows.len())).collect();
                for r in rows.iter() {
                    self.tick()?;
                    let row_slice = expect_list_ref(r, line)?;
                    for (col, item) in row_slice.iter().enumerate() {
                        out[col].push(item.clone().fork_if_shared());
                    }
                }
                Ok(Value::list(out.into_iter().map(Value::list).collect()))
            }
            "flatten" => {
                let xss = expect_seq_rc(pos.into_iter().next().unwrap(), line)?;
                let mut total_len = 0usize;
                for xs in xss.iter() {
                    let sub_len = match xs {
                        Value::List(sub) => sub.len(),
                        Value::Set(sub) => sub.len(),
                        _ => {
                            return Err(EvalError::runtime(
                                line,
                                "flatten ожидает список или множество",
                            ));
                        }
                    };
                    total_len = total_len.saturating_add(sub_len);
                }
                let bytes = total_len.saturating_mul(size_of::<Value>());
                check_single_alloc(bytes, "flatten", line)?;
                self.reserve_bytes(bytes, "flatten", line)?;
                let mut out = Vec::with_capacity(total_len);
                for xs in xss.iter() {
                    self.tick()?;
                    match xs {
                        Value::List(sub) => {
                            out.extend(sub.iter().cloned().map(Value::fork_if_shared));
                        }
                        Value::Set(sub) => out.extend(sub.iter().map(|o| o.0.clone())),
                        _ => unreachable!(),
                    }
                }
                Ok(Value::list(out))
            }
            "repeat" => {
                if pos.len() == 3 {
                    let mut cur = pos[0].clone();
                    let step = expect_closure(pos[1].clone(), line)?;
                    let n = pos[2].as_int(line)?;
                    for _ in 0..n.max(0) {
                        self.tick()?;
                        cur = self.call_closure(&step, std::slice::from_ref(&cur), line)?;
                    }
                    Ok(cur)
                } else {
                    let raw_n = pos[1].as_int(line)?;
                    if raw_n <= 0 {
                        return Ok(Value::list(Vec::new()));
                    }
                    let bytes_u128 = (raw_n as u128).saturating_mul(size_of::<Value>() as u128);
                    let bytes = usize::try_from(bytes_u128).unwrap_or(usize::MAX);
                    check_single_alloc(bytes, "repeat", line)?;
                    self.reserve_bytes(bytes, "repeat", line)?;
                    let count = usize::try_from(raw_n).map_err(|_| {
                        EvalError::runtime(line, "repeat: превышен лимит памяти (1 ГиБ)")
                    })?;
                    let mut out = Vec::with_capacity(count);
                    for _ in 0..count {
                        out.push(pos[0].clone().fork_if_shared());
                    }
                    Ok(Value::list(out))
                }
            }
            "set" => {
                if pos.is_empty() {
                    Ok(Value::set(BTreeSet::new()))
                } else if let Value::Set(s) = &pos[0] {
                    Ok(Value::Set(Rc::clone(s)))
                } else {
                    let xs = expect_seq_cow(&pos[0], line)?;
                    let out: BTreeSet<OrdValue> = xs.iter().cloned().map(OrdValue).collect();
                    self.reserve_bytes(
                        out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                        "set",
                        line,
                    )?;
                    Ok(Value::set(out))
                }
            }
            "list" => {
                if pos.is_empty() {
                    Ok(Value::list(Vec::new()))
                } else {
                    match &pos[0] {
                        Value::List(xs) => Ok(Value::List(Rc::clone(xs))),
                        Value::Set(s) => {
                            self.reserve_bytes(
                                s.len().saturating_mul(size_of::<Value>()),
                                "list",
                                line,
                            )?;
                            Ok(Value::list(s.iter().map(|o| o.0.clone()).collect()))
                        }
                        Value::Str(st) => {
                            let chars: Vec<Value> = st.chars().map(Value::Char).collect();
                            self.reserve_bytes(
                                chars.len().saturating_mul(size_of::<Value>()),
                                "list",
                                line,
                            )?;
                            Ok(Value::list(chars))
                        }
                        _ => Err(EvalError::runtime(
                            line,
                            "list ожидает список, множество или строку",
                        )),
                    }
                }
            }
            // ---- Combinatorics
            "permutations" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos.get(1).map(|v| v.as_int(line)).transpose()?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::permutations(
                    &xs,
                    k,
                    line,
                    &mut || {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(1);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "combinations" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos[1].as_int(line)?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::combinations(
                    &xs,
                    k,
                    line,
                    &mut || {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(1);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "comb_rep" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos[1].as_int(line)?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::comb_rep(
                    &xs,
                    k,
                    line,
                    &mut || {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(1);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "product" => {
                if pos.len() == 2 {
                    let a = expect_seq_rc(pos[0].clone(), line)?;
                    let b = expect_seq_rc(pos[1].clone(), line)?;
                    let count = a.len().checked_mul(b.len());
                    let bytes = count
                        .and_then(|c| c.checked_mul(3 * size_of::<Value>()))
                        .unwrap_or(usize::MAX);
                    self.reserve_bytes(bytes, "product", line)?;
                    let mut out = Vec::with_capacity(count.unwrap_or(0));
                    for x in a.iter() {
                        for y in b.iter() {
                            self.tick()?;
                            out.push(Value::tuple(vec![
                                x.clone().fork_if_shared(),
                                y.clone().fork_if_shared(),
                            ]));
                        }
                    }
                    Ok(Value::list(out))
                } else {
                    let a = expect_seq_rc(pos[0].clone(), line)?;
                    let b = expect_seq_rc(pos[1].clone(), line)?;
                    let c = expect_seq_rc(pos[2].clone(), line)?;
                    let count = a
                        .len()
                        .checked_mul(b.len())
                        .and_then(|ab| ab.checked_mul(c.len()));
                    let bytes = count
                        .and_then(|n| n.checked_mul(4 * size_of::<Value>()))
                        .unwrap_or(usize::MAX);
                    self.reserve_bytes(bytes, "product", line)?;
                    let mut out = Vec::with_capacity(count.unwrap_or(0));
                    for x in a.iter() {
                        for y in b.iter() {
                            for z in c.iter() {
                                self.tick()?;
                                out.push(Value::tuple(vec![
                                    x.clone().fork_if_shared(),
                                    y.clone().fork_if_shared(),
                                    z.clone().fork_if_shared(),
                                ]));
                            }
                        }
                    }
                    Ok(Value::list(out))
                }
            }
            "choices" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let k = pos[1].as_int(line)?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::choices(
                    &xs,
                    k,
                    line,
                    &mut || {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(1);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "subsets" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::subsets(
                    &xs,
                    line,
                    &mut || {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(1);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "all_pairs" => {
                let xs = expect_seq_rc(pos[0].clone(), line)?;
                let n = xs.len();
                let count = n.checked_mul(n.saturating_sub(1)).map(|p| p / 2);
                let bytes = count
                    .and_then(|c| c.checked_mul(3 * size_of::<Value>()))
                    .unwrap_or(usize::MAX);
                self.reserve_bytes(bytes, "all_pairs", line)?;
                let mut out = Vec::with_capacity(count.unwrap_or(0));
                for i in 0..n {
                    for j in (i + 1)..n {
                        self.tick()?;
                        out.push(Value::tuple(vec![
                            xs[i].clone().fork_if_shared(),
                            xs[j].clone().fork_if_shared(),
                        ]));
                    }
                }
                Ok(Value::list(out))
            }
            "choose" => Ok(Value::Int(stdlib::choose(
                pos[0].as_int(line)?,
                pos[1].as_int(line)?,
                line,
            )?)),
            "factorial" => Ok(Value::Int(stdlib::factorial(pos[0].as_int(line)?, line)?)),
            // ---- Number theory & geometry & directions
            "gcd" => Ok(Value::Int(stdlib::gcd(
                pos[0].as_int(line)?,
                pos[1].as_int(line)?,
                line,
            )?)),
            "lcm" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let nums: Vec<i64> = xs
                    .iter()
                    .map(|v| v.as_int(line))
                    .collect::<EvalResult<_>>()?;
                Ok(Value::Int(stdlib::lcm(&nums, line)?))
            }
            "mod_pow" => Ok(Value::Int(stdlib::mod_pow(
                pos[0].as_int(line)?,
                pos[1].as_int(line)?,
                pos[2].as_int(line)?,
                line,
            )?)),
            "mod_inv" => match stdlib::mod_inv(pos[0].as_int(line)?, pos[1].as_int(line)?) {
                Some(v) => Ok(Value::Int(v)),
                None => Ok(Value::Null),
            },
            "crt" => match stdlib::crt(
                pos[0].as_int(line)?,
                pos[1].as_int(line)?,
                pos[2].as_int(line)?,
                pos[3].as_int(line)?,
            ) {
                Some((r, m)) => Ok(pair_val(r, m)),
                None => Ok(Value::Null),
            },
            "digits" => {
                let n = pos[0].as_int(line)?;
                let base = pos
                    .get(1)
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(10);
                Ok(Value::list(
                    stdlib::digits(n, base, line)?
                        .into_iter()
                        .map(Value::Int)
                        .collect(),
                ))
            }
            "from_digits" => {
                let ds: Vec<i64> = expect_list_ref(&pos[0], line)?
                    .iter()
                    .map(|v| v.as_int(line))
                    .collect::<EvalResult<_>>()?;
                let base = pos
                    .get(1)
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(10);
                Ok(Value::Int(stdlib::from_digits(&ds, base, line)?))
            }
            "isqrt" => Ok(Value::Int(stdlib::isqrt(pos[0].as_int(line)?, line)?)),
            "divisors" => {
                let n = pos[0].as_int(line)?;
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let res = stdlib::divisors(n, line, &mut |delta| {
                    if max_steps == u32::MAX {
                        if let Some(host) = host {
                            host.checkpoint();
                        }
                        return Ok(());
                    }
                    steps = steps.saturating_add(delta);
                    if steps > max_steps {
                        Err(EvalError::StepLimit { max_steps })
                    } else {
                        Ok(())
                    }
                });
                self.steps = steps;
                let ds = res?;
                let bytes = ds.len().saturating_mul(size_of::<Value>());
                check_single_alloc(bytes, "divisors", line)?;
                self.reserve_bytes(bytes, "divisors", line)?;
                Ok(Value::list(ds.into_iter().map(Value::Int).collect()))
            }
            "divmod" => {
                let a = pos[0].as_int(line)?;
                let b = pos[1].as_int(line)?;
                Ok(pair_val(
                    stdlib::idiv(a, b, line)?,
                    stdlib::imod(a, b, line)?,
                ))
            }
            "clamp" => {
                let ty = self.expr_type(expr);
                if ty == Type::F32 || (ty != Type::Float && matches!(pos[0], Value::F32(_))) {
                    let as_f32 = |v: &Value| -> EvalResult<f32> {
                        match v {
                            Value::F32(f) => Ok(*f),
                            other => other.as_float(line).map(|f| f as f32),
                        }
                    };
                    Ok(Value::F32(stdlib::clamp_f32(
                        as_f32(&pos[0])?,
                        as_f32(&pos[1])?,
                        as_f32(&pos[2])?,
                        line,
                    )?))
                } else if ty == Type::Float || matches!(pos[0], Value::Float(_)) {
                    Ok(Value::Float(stdlib::clamp_float(
                        pos[0].as_float(line)?,
                        pos[1].as_float(line)?,
                        pos[2].as_float(line)?,
                        line,
                    )?))
                } else if type_to_sized_int_kind(&ty).is_some()
                    || matches!(pos[0], Value::SizedInt(_))
                {
                    let (Value::SizedInt(x), Value::SizedInt(lo), Value::SizedInt(hi)) =
                        (&pos[0], &pos[1], &pos[2])
                    else {
                        return Err(EvalError::runtime(
                            line,
                            "ожидалось целое число того же типа",
                        ));
                    };
                    stdlib::clamp_sized_int(x, lo, hi, line)
                } else {
                    Ok(Value::Int(stdlib::clamp_int(
                        pos[0].as_int(line)?,
                        pos[1].as_int(line)?,
                        pos[2].as_int(line)?,
                        line,
                    )?))
                }
            }
            "solve" => {
                let rows = expect_list_ref(&pos[0], line)?;
                let mut a = Vec::with_capacity(rows.len());
                for r in rows {
                    let row = expect_list_ref(r, line)?;
                    a.push(
                        row.iter()
                            .map(|v| v.as_float(line))
                            .collect::<EvalResult<Vec<f64>>>()?,
                    );
                }
                let b: Vec<f64> = expect_list_ref(&pos[1], line)?
                    .iter()
                    .map(|v| v.as_float(line))
                    .collect::<EvalResult<_>>()?;
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::solve(
                    &a,
                    &b,
                    line,
                    &mut |delta| {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(delta);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                match res? {
                    Some(sol) => {
                        self.reserve_bytes(
                            sol.len().saturating_mul(size_of::<Value>()),
                            "solve",
                            line,
                        )?;
                        Ok(Value::list(sol.into_iter().map(Value::Float).collect()))
                    }
                    None => Ok(Value::Null),
                }
            }
            "extrapolate" => {
                let ys: Vec<f64> = expect_list_ref(&pos[0], line)?
                    .iter()
                    .map(|v| v.as_float(line))
                    .collect::<EvalResult<_>>()?;
                let x = pos[1].as_float(line)?;
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let res = stdlib::extrapolate(&ys, x, &mut |delta| {
                    if max_steps == u32::MAX {
                        if let Some(host) = host {
                            host.checkpoint();
                        }
                        return Ok(());
                    }
                    steps = steps.saturating_add(delta);
                    if steps > max_steps {
                        Err(EvalError::StepLimit { max_steps })
                    } else {
                        Ok(())
                    }
                });
                self.steps = steps;
                Ok(Value::Float(res?))
            }
            "shoelace" => {
                let pts = expect_pairs_i64(&pos[0], line)?;
                Ok(Value::Float(stdlib::shoelace(&pts)))
            }
            "shoelace2" => {
                let pts = expect_pairs_i64(&pos[0], line)?;
                Ok(Value::Int(stdlib::shoelace2(&pts, line)?))
            }
            "turn_left" => {
                let (dx, dy) = pos[0].as_pair_i64(line)?;
                Ok(pair_val(dy, dx.wrapping_neg()))
            }
            "turn_right" => {
                let (dx, dy) = pos[0].as_pair_i64(line)?;
                Ok(pair_val(dy.wrapping_neg(), dx))
            }
            "turn_back" => {
                let (dx, dy) = pos[0].as_pair_i64(line)?;
                Ok(pair_val(dx.wrapping_neg(), dy.wrapping_neg()))
            }
            "manhattan" => match (&pos[0], &pos[1]) {
                (Value::Tuple(a), Value::Tuple(b)) if a.len() == 3 && b.len() == 3 => {
                    let p = pos[0].as_triple_i64(line)?;
                    let q = pos[1].as_triple_i64(line)?;
                    Ok(Value::Int(stdlib::manhattan3(p, q, line)?))
                }
                _ => {
                    let p = pos[0].as_pair_i64(line)?;
                    let q = pos[1].as_pair_i64(line)?;
                    Ok(Value::Int(stdlib::manhattan2(p, q, line)?))
                }
            },
            // ---- Grid constructor
            "Grid" => match &pos[0] {
                Value::Str(text) => {
                    let g = Grid::from_text(text, line)?;
                    self.reserve_bytes(
                        g.cells.len().saturating_mul(size_of::<char>()),
                        "Grid",
                        line,
                    )?;
                    Ok(Value::grid(g))
                }
                Value::List(xs) => {
                    let refs: Vec<&str> = xs
                        .iter()
                        .map(|v| v.as_str(line))
                        .collect::<EvalResult<_>>()?;
                    let g = Grid::from_str_lines(&refs, line)?;
                    self.reserve_bytes(
                        g.cells.len().saturating_mul(size_of::<char>()),
                        "Grid",
                        line,
                    )?;
                    Ok(Value::grid(g))
                }
                _ => Err(EvalError::runtime(
                    line,
                    "Grid принимает текст или список строк",
                )),
            },
            "Bits" => {
                if pos.is_empty() {
                    Ok(Value::bits(crate::bits::Bits::empty()))
                } else {
                    match &pos[0] {
                        Value::List(xs) => {
                            let mut max_bi = 0usize;
                            let mut any = false;
                            for x in xs.iter() {
                                let bi = crate::bits::Bits::check_idx(x.as_int(line)?, line)?;
                                max_bi = max_bi.max(bi);
                                any = true;
                            }
                            if !any {
                                return Ok(Value::bits(crate::bits::Bits::empty()));
                            }
                            let words_len = (max_bi >> 6) + 1;
                            self.reserve_bytes(
                                crate::bits::Bits::estimated_bytes_for_words(words_len),
                                "Bits",
                                line,
                            )?;
                            let b = crate::bits::Bits::from_validated_indices(
                                words_len,
                                xs.iter().map(|x| {
                                    usize::try_from(x.as_int(line).expect("validated int"))
                                        .expect("validated bit index")
                                }),
                            );
                            Ok(Value::bits(b))
                        }
                        Value::Set(set) => {
                            let mut max_bi = 0usize;
                            let mut any = false;
                            for x in set.iter() {
                                let bi = crate::bits::Bits::check_idx(x.0.as_int(line)?, line)?;
                                max_bi = max_bi.max(bi);
                                any = true;
                            }
                            if !any {
                                return Ok(Value::bits(crate::bits::Bits::empty()));
                            }
                            let words_len = (max_bi >> 6) + 1;
                            self.reserve_bytes(
                                crate::bits::Bits::estimated_bytes_for_words(words_len),
                                "Bits",
                                line,
                            )?;
                            let b = crate::bits::Bits::from_validated_indices(
                                words_len,
                                set.iter().map(|x| {
                                    usize::try_from(x.0.as_int(line).expect("validated int"))
                                        .expect("validated bit index")
                                }),
                            );
                            Ok(Value::bits(b))
                        }
                        _ => Err(EvalError::runtime(
                            line,
                            "Bits принимает список или множество целых индексов",
                        )),
                    }
                }
            }
            "RectIndex" => self.eval_rect_index_ctor(&pos[0], line),
            "in_rect" | "count_in_rect" => self.eval_rect_query(name, &pos, &named, expr),
            "dot" | "cross" | "ccw" | "perp" | "is_parallel" | "is_perp" | "unit_step" | "dist"
            | "dist2" | "Rectangle" | "Rect" | "Box" | "bbox" | "Segment" | "Ray"
            | "ray_through" | "Line" | "Circle" | "Sphere" | "intersects" | "intersect" => {
                let res_ty = self.expr_type(expr);
                crate::geom::eval_geom_builtin(name, &pos, &named, &res_ty, line)
            }
            // ---- Graphs, search, intervals, simulation
            "graph" | "digraph" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let mut edges = Vec::with_capacity(xs.len());
                for e in xs.iter() {
                    match e {
                        Value::Tuple(t) if t.len() == 2 => {
                            edges.push((OrdValue(t[0].clone()), OrdValue(t[1].clone())));
                        }
                        _ => return Err(EvalError::runtime(line, "ожидалась пара вершин (u, v)")),
                    }
                }
                let built = stdlib::build_graph(&edges, name == "digraph");
                self.reserve_bytes(
                    built.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    name,
                    line,
                )?;
                Ok(Value::dict(built))
            }
            "wgraph" | "wdigraph" => {
                let xs = expect_seq_cow(&pos[0], line)?;
                let mut edges = Vec::with_capacity(xs.len());
                for e in xs.iter() {
                    match e {
                        Value::Tuple(t) if t.len() == 3 => {
                            let w = t[2].as_int(line)?;
                            edges.push((OrdValue(t[0].clone()), OrdValue(t[1].clone()), w));
                        }
                        _ => {
                            return Err(EvalError::runtime(line, "ожидалась тройка (u, v, w)"));
                        }
                    }
                }
                let built = stdlib::build_wgraph(&edges, name == "wdigraph");
                self.reserve_bytes(
                    built.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    name,
                    line,
                )?;
                Ok(Value::dict(built))
            }
            "bfs" => {
                let start = OrdValue(pos[0].clone());
                let nb_cl = expect_closure(pos[1].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&start.0)),
                        "bfs",
                        line,
                    )?;
                    let mut dist: BTreeMap<OrdValue, i64> = BTreeMap::from([(start.clone(), 0)]);
                    let mut queue = VecDeque::from([start]);
                    while let Some(v) = queue.pop_front() {
                        self.tick()?;
                        let d = dist[&v];
                        let nbs = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for w in nbs.iter() {
                            let wk = OrdValue(w.clone());
                            if !dist.contains_key(&wk) {
                                let eb = BTREE_MAP_ENTRY_BYTES
                                    .saturating_add(in_flight_value_bytes(&wk.0));
                                self.track_in_flight(&mut added_bytes, eb, "bfs", line)?;
                                dist.insert(wk.clone(), d + 1);
                                queue.push_back(wk);
                            }
                        }
                    }
                    Ok(Value::dict(
                        dist.into_iter().map(|(k, d)| (k, Value::Int(d))).collect(),
                    ))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "bfs_multi" => {
                let starts = expect_seq_cow(&pos[0], line)?;
                let nb_cl = expect_closure(pos[1].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    let mut dist: BTreeMap<OrdValue, i64> = BTreeMap::new();
                    let mut queue = VecDeque::new();
                    for s in starts.iter() {
                        let sk = OrdValue(s.clone());
                        if !dist.contains_key(&sk) {
                            let eb =
                                BTREE_MAP_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&sk.0));
                            self.track_in_flight(&mut added_bytes, eb, "bfs_multi", line)?;
                            dist.insert(sk.clone(), 0);
                            queue.push_back(sk);
                        }
                    }
                    while let Some(v) = queue.pop_front() {
                        self.tick()?;
                        let d = dist[&v];
                        let nbs = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for w in nbs.iter() {
                            let wk = OrdValue(w.clone());
                            if !dist.contains_key(&wk) {
                                let eb = BTREE_MAP_ENTRY_BYTES
                                    .saturating_add(in_flight_value_bytes(&wk.0));
                                self.track_in_flight(&mut added_bytes, eb, "bfs_multi", line)?;
                                dist.insert(wk.clone(), d + 1);
                                queue.push_back(wk);
                            }
                        }
                    }
                    Ok(Value::dict(
                        dist.into_iter().map(|(k, d)| (k, Value::Int(d))).collect(),
                    ))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "dfs" => {
                let start = OrdValue(pos[0].clone());
                let nb_cl = expect_closure(pos[1].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    let mut seen = BTreeSet::new();
                    let mut stack = vec![start];
                    let mut out = Vec::new();
                    while let Some(v) = stack.pop() {
                        self.tick()?;
                        if !seen.insert(v.clone()) {
                            continue;
                        }
                        let eb = BTREE_SET_ENTRY_BYTES
                            .saturating_add(size_of::<Value>())
                            .saturating_add(in_flight_value_bytes(&v.0));
                        self.track_in_flight(&mut added_bytes, eb, "dfs", line)?;
                        out.push(v.0.clone());
                        let nbs = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for w in nbs.iter().rev() {
                            let wk = OrdValue(w.clone());
                            if !seen.contains(&wk) {
                                stack.push(wk);
                            }
                        }
                    }
                    Ok(Value::list(out))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "path" => {
                let start = OrdValue(pos[0].clone());
                let goal = pos[1].clone();
                let nb_cl = expect_closure(pos[2].clone(), line)?;
                let check_goal = |ev: &mut Self, v: &Value| -> EvalResult<bool> {
                    match &goal {
                        Value::Closure(cl) => ev
                            .call_closure(cl, std::slice::from_ref(v), line)?
                            .as_bool(line),
                        val => Ok(v.aoc_eq(val)),
                    }
                };
                if check_goal(self, &start.0)? {
                    return Ok(Value::list(vec![start.0]));
                }
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_SET_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&start.0)),
                        "path",
                        line,
                    )?;
                    let mut prev: BTreeMap<OrdValue, OrdValue> = BTreeMap::new();
                    let mut seen = BTreeSet::from([start.clone()]);
                    let mut queue = VecDeque::from([start]);
                    while let Some(v) = queue.pop_front() {
                        self.tick()?;
                        let nbs = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for w in nbs.iter() {
                            let wk = OrdValue(w.clone());
                            if !seen.insert(wk.clone()) {
                                continue;
                            }
                            let eb = BTREE_SET_ENTRY_BYTES
                                .saturating_add(BTREE_MAP_ENTRY_BYTES)
                                .saturating_add(in_flight_value_bytes(&wk.0));
                            self.track_in_flight(&mut added_bytes, eb, "path", line)?;
                            prev.insert(wk.clone(), v.clone());
                            if check_goal(self, &wk.0)? {
                                let mut route = vec![wk];
                                while let Some(before) = prev.get(route.last().expect("non-empty"))
                                {
                                    route.push(before.clone());
                                }
                                route.reverse();
                                self.reserve_bytes(
                                    route.len().saturating_mul(size_of::<Value>()),
                                    "path",
                                    line,
                                )?;
                                return Ok(Value::list(route.into_iter().map(|o| o.0).collect()));
                            }
                            queue.push_back(wk);
                        }
                    }
                    Ok(Value::Null)
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "dijkstra" => {
                let start = OrdValue(pos[0].clone());
                let nb_cl = expect_closure(pos[1].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&start.0)),
                        "dijkstra",
                        line,
                    )?;
                    let mut dist = BTreeMap::from([(start.clone(), 0i128)]);
                    let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
                    while let Some(Reverse((d, v))) = queue.pop() {
                        self.tick()?;
                        if dist.get(&v).is_some_and(|&cur| d > cur) {
                            continue;
                        }
                        let raw = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for edge in raw.iter() {
                            let (w, weight) = expect_weighted_edge(edge, line)?;
                            if weight < 0 {
                                return Err(EvalError::runtime(
                                    line,
                                    format!("dijkstra: отрицательный вес ребра {weight}"),
                                ));
                            }
                            let wk = OrdValue(w);
                            let cand = d + i128::from(weight);
                            if dist.get(&wk).is_none_or(|&cur| cand < cur) {
                                if !dist.contains_key(&wk) {
                                    let eb = BTREE_MAP_ENTRY_BYTES
                                        .saturating_add(in_flight_value_bytes(&wk.0));
                                    self.track_in_flight(&mut added_bytes, eb, "dijkstra", line)?;
                                }
                                dist.insert(wk.clone(), cand);
                                queue.push(Reverse((cand, wk)));
                            }
                        }
                    }
                    Ok(Value::dict(stdlib::result_distances(
                        dist, "dijkstra", line,
                    )?))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "dijkstra_path" => {
                let start = OrdValue(pos[0].clone());
                let goal = pos[1].clone();
                let nb_cl = expect_closure(pos[2].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES
                            .saturating_add(size_of::<OrdValue>())
                            .saturating_add(size_of::<i128>())
                            .saturating_add(size_of::<u32>())
                            .saturating_add(in_flight_value_bytes(&start.0)),
                        "dijkstra_path",
                        line,
                    )?;
                    let mut ids: BTreeMap<OrdValue, u32> = BTreeMap::from([(start.clone(), 0u32)]);
                    let mut nodes: Vec<OrdValue> = vec![start];
                    let mut dist: Vec<i128> = vec![0];
                    let mut parent: Vec<u32> = vec![u32::MAX];
                    let mut queue: BinaryHeap<(Reverse<i128>, i128, Reverse<u32>)> =
                        BinaryHeap::from([(Reverse(0i128), 0i128, Reverse(0u32))]);
                    while let Some((Reverse(d), _, Reverse(vid))) = queue.pop() {
                        self.tick()?;
                        if d > dist[vid as usize] {
                            continue;
                        }
                        let v = nodes[vid as usize].0.clone();
                        let reached = match &goal {
                            Value::Closure(cl) => self
                                .call_closure(cl, std::slice::from_ref(&v), line)?
                                .as_bool(line)?,
                            val => v.aoc_eq(val),
                        };
                        if reached {
                            let mut route = Vec::new();
                            let mut cur = vid;
                            while cur != u32::MAX {
                                route.push(nodes[cur as usize].0.clone());
                                cur = parent[cur as usize];
                            }
                            route.reverse();
                            self.reserve_bytes(
                                route.len().saturating_mul(size_of::<Value>()),
                                "dijkstra_path",
                                line,
                            )?;
                            return Ok(Value::tuple(vec![
                                Value::Int(stdlib::result_cost(d, "dijkstra_path", line)?),
                                Value::list(route),
                            ]));
                        }
                        let raw = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v), line)?,
                            line,
                        )?;
                        for edge in raw.iter() {
                            let (w, weight) = expect_weighted_edge(edge, line)?;
                            if weight < 0 {
                                return Err(EvalError::runtime(
                                    line,
                                    format!("dijkstra_path: отрицательный вес ребра {weight}"),
                                ));
                            }
                            let wk = OrdValue(w);
                            let cand = d + i128::from(weight);
                            if let Some(&wid) = ids.get(&wk) {
                                if cand < dist[wid as usize] {
                                    dist[wid as usize] = cand;
                                    parent[wid as usize] = vid;
                                    queue.push((Reverse(cand), cand, Reverse(wid)));
                                }
                            } else {
                                let Ok(wid) = u32::try_from(nodes.len()) else {
                                    return Err(EvalError::runtime(
                                        line,
                                        "dijkstra_path: превышено максимальное число состояний",
                                    ));
                                };
                                if wid == u32::MAX {
                                    return Err(EvalError::runtime(
                                        line,
                                        "dijkstra_path: превышено максимальное число состояний",
                                    ));
                                }
                                let eb = BTREE_MAP_ENTRY_BYTES
                                    .saturating_add(size_of::<OrdValue>())
                                    .saturating_add(size_of::<i128>())
                                    .saturating_add(size_of::<u32>())
                                    .saturating_add(in_flight_value_bytes(&wk.0));
                                self.track_in_flight(&mut added_bytes, eb, "dijkstra_path", line)?;
                                ids.insert(wk.clone(), wid);
                                nodes.push(wk);
                                dist.push(cand);
                                parent.push(vid);
                                queue.push((Reverse(cand), cand, Reverse(wid)));
                            }
                        }
                    }
                    Ok(Value::Null)
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "dijkstra_best" => {
                let start = OrdValue(pos[0].clone());
                let goal = pos[1].clone();
                let nb_cl = expect_closure(pos[2].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES.saturating_add(in_flight_value_bytes(&start.0)),
                        "dijkstra_best",
                        line,
                    )?;
                    let mut dist: BTreeMap<OrdValue, i128> = BTreeMap::from([(start.clone(), 0)]);
                    let mut preds: BTreeMap<OrdValue, BTreeSet<OrdValue>> = BTreeMap::new();
                    let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
                    let mut best_cost: Option<i128> = None;
                    let mut goals: BTreeSet<OrdValue> = BTreeSet::new();

                    while let Some(Reverse((d, v))) = queue.pop() {
                        self.tick()?;
                        if best_cost.is_some_and(|best| d > best) {
                            break;
                        }
                        if dist.get(&v).is_some_and(|&cur| d > cur) {
                            continue;
                        }
                        let reached = match &goal {
                            Value::Closure(cl) => self
                                .call_closure(cl, std::slice::from_ref(&v.0), line)?
                                .as_bool(line)?,
                            val => v.0.aoc_eq(val),
                        };
                        if reached {
                            best_cost = Some(d);
                            goals.insert(v.clone());
                        }
                        let raw = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v.0), line)?,
                            line,
                        )?;
                        for edge in raw.iter() {
                            let (w, weight) = expect_weighted_edge(edge, line)?;
                            if weight < 0 {
                                return Err(EvalError::runtime(
                                    line,
                                    format!("dijkstra_best: отрицательный вес ребра {weight}"),
                                ));
                            }
                            let cand = d + i128::from(weight);
                            if best_cost.is_some_and(|best| cand > best) {
                                continue;
                            }
                            let wk = OrdValue(w);
                            match dist.get(&wk).copied() {
                                None => {
                                    let eb = BTREE_MAP_ENTRY_BYTES
                                        .saturating_mul(2)
                                        .saturating_add(BTREE_SET_ENTRY_BYTES)
                                        .saturating_add(in_flight_value_bytes(&wk.0));
                                    self.track_in_flight(
                                        &mut added_bytes,
                                        eb,
                                        "dijkstra_best",
                                        line,
                                    )?;
                                    dist.insert(wk.clone(), cand);
                                    preds.entry(wk.clone()).or_default().insert(v.clone());
                                    queue.push(Reverse((cand, wk)));
                                }
                                Some(cur) if cand < cur => {
                                    dist.insert(wk.clone(), cand);
                                    let set = preds.entry(wk.clone()).or_default();
                                    set.clear();
                                    set.insert(v.clone());
                                    queue.push(Reverse((cand, wk)));
                                }
                                Some(cur) if cand == cur => {
                                    if preds.entry(wk).or_default().insert(v.clone()) {
                                        self.track_in_flight(
                                            &mut added_bytes,
                                            BTREE_SET_ENTRY_BYTES,
                                            "dijkstra_best",
                                            line,
                                        )?;
                                    }
                                }
                                Some(_) => {}
                            }
                        }
                    }
                    let Some(cost) = best_cost else {
                        return Ok(Value::Null);
                    };
                    let mut on_best = goals.clone();
                    let mut back: VecDeque<OrdValue> = goals.into_iter().collect();
                    while let Some(cur) = back.pop_front() {
                        self.tick()?;
                        if let Some(ps) = preds.get(&cur) {
                            for p in ps {
                                if on_best.insert(p.clone()) {
                                    self.track_in_flight(
                                        &mut added_bytes,
                                        BTREE_SET_ENTRY_BYTES,
                                        "dijkstra_best",
                                        line,
                                    )?;
                                    back.push_back(p.clone());
                                }
                            }
                        }
                    }
                    Ok(Value::tuple(vec![
                        Value::Int(stdlib::result_cost(cost, "dijkstra_best", line)?),
                        Value::set(on_best),
                    ]))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "astar" => {
                let start = OrdValue(pos[0].clone());
                let goal = pos[1].clone();
                let nb_cl = expect_closure(pos[2].clone(), line)?;
                let h_cl = expect_closure(pos[3].clone(), line)?;
                let h0 = self
                    .call_closure(&h_cl, std::slice::from_ref(&start.0), line)?
                    .as_int(line)?;
                let f0 = i128::from(h0.max(0));
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES
                            .saturating_add(size_of::<OrdValue>())
                            .saturating_add(size_of::<i128>())
                            .saturating_add(size_of::<u32>())
                            .saturating_add(in_flight_value_bytes(&start.0)),
                        "astar",
                        line,
                    )?;
                    let mut ids: BTreeMap<OrdValue, u32> = BTreeMap::from([(start.clone(), 0u32)]);
                    let mut nodes: Vec<OrdValue> = vec![start];
                    let mut g_score: Vec<i128> = vec![0];
                    let mut parent: Vec<u32> = vec![u32::MAX];
                    let mut open: BinaryHeap<(Reverse<i128>, i128, Reverse<u32>)> =
                        BinaryHeap::from([(Reverse(f0), 0i128, Reverse(0u32))]);
                    while let Some((_, g, Reverse(vid))) = open.pop() {
                        self.tick()?;
                        if g > g_score[vid as usize] {
                            continue;
                        }
                        let v = nodes[vid as usize].0.clone();
                        let reached = match &goal {
                            Value::Closure(cl) => self
                                .call_closure(cl, std::slice::from_ref(&v), line)?
                                .as_bool(line)?,
                            val => v.aoc_eq(val),
                        };
                        if reached {
                            let mut route = Vec::new();
                            let mut cur = vid;
                            while cur != u32::MAX {
                                route.push(nodes[cur as usize].0.clone());
                                cur = parent[cur as usize];
                            }
                            route.reverse();
                            self.reserve_bytes(
                                route.len().saturating_mul(size_of::<Value>()),
                                "astar",
                                line,
                            )?;
                            return Ok(Value::tuple(vec![
                                Value::Int(stdlib::result_cost(g, "astar", line)?),
                                Value::list(route),
                            ]));
                        }
                        let raw = expect_list_rc(
                            self.call_closure(&nb_cl, std::slice::from_ref(&v), line)?,
                            line,
                        )?;
                        for edge in raw.iter() {
                            let (w, weight) = expect_weighted_edge(edge, line)?;
                            if weight < 0 {
                                return Err(EvalError::runtime(
                                    line,
                                    format!("astar: отрицательный вес ребра {weight}"),
                                ));
                            }
                            let tentative_g = g + i128::from(weight);
                            let wk = OrdValue(w);
                            if let Some(&wid) = ids.get(&wk) {
                                if tentative_g < g_score[wid as usize] {
                                    let hv = self
                                        .call_closure(
                                            &h_cl,
                                            std::slice::from_ref(&nodes[wid as usize].0),
                                            line,
                                        )?
                                        .as_int(line)?;
                                    let f = tentative_g + i128::from(hv.max(0));
                                    g_score[wid as usize] = tentative_g;
                                    parent[wid as usize] = vid;
                                    open.push((Reverse(f), tentative_g, Reverse(wid)));
                                }
                            } else {
                                let Ok(wid) = u32::try_from(nodes.len()) else {
                                    return Err(EvalError::runtime(
                                        line,
                                        "astar: превышено максимальное число состояний",
                                    ));
                                };
                                if wid == u32::MAX {
                                    return Err(EvalError::runtime(
                                        line,
                                        "astar: превышено максимальное число состояний",
                                    ));
                                }
                                let eb = BTREE_MAP_ENTRY_BYTES
                                    .saturating_add(size_of::<OrdValue>())
                                    .saturating_add(size_of::<i128>())
                                    .saturating_add(size_of::<u32>())
                                    .saturating_add(in_flight_value_bytes(&wk.0));
                                self.track_in_flight(&mut added_bytes, eb, "astar", line)?;
                                let hv = self
                                    .call_closure(&h_cl, std::slice::from_ref(&wk.0), line)?
                                    .as_int(line)?;
                                let f = tentative_g + i128::from(hv.max(0));
                                ids.insert(wk.clone(), wid);
                                nodes.push(wk);
                                g_score.push(tentative_g);
                                parent.push(vid);
                                open.push((Reverse(f), tentative_g, Reverse(wid)));
                            }
                        }
                    }
                    Ok(Value::Null)
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "components" => {
                let nodes_cow = expect_seq_cow(&pos[0], line)?;
                self.reserve_bytes(
                    nodes_cow.len().saturating_mul(size_of::<OrdValue>()),
                    "components",
                    line,
                )?;
                let nodes: Vec<OrdValue> = nodes_cow.iter().cloned().map(OrdValue).collect();
                let nb_cl = expect_closure(pos[1].clone(), line)?;
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    let mut seen = BTreeSet::new();
                    let mut out = Vec::new();
                    for v in nodes {
                        if seen.contains(&v) {
                            continue;
                        }
                        self.track_in_flight(
                            &mut added_bytes,
                            BTREE_SET_ENTRY_BYTES
                                .saturating_add(size_of::<Value>())
                                .saturating_add(in_flight_value_bytes(&v.0)),
                            "components",
                            line,
                        )?;
                        let mut group = Vec::new();
                        let mut queue = VecDeque::from([v.clone()]);
                        seen.insert(v);
                        while let Some(x) = queue.pop_front() {
                            self.tick()?;
                            group.push(x.0.clone());
                            let nbs = expect_list_rc(
                                self.call_closure(&nb_cl, std::slice::from_ref(&x.0), line)?,
                                line,
                            )?;
                            for w in nbs.iter() {
                                let wk = OrdValue(w.clone());
                                if seen.insert(wk.clone()) {
                                    let eb = BTREE_SET_ENTRY_BYTES
                                        .saturating_add(size_of::<Value>())
                                        .saturating_add(in_flight_value_bytes(&wk.0));
                                    self.track_in_flight(&mut added_bytes, eb, "components", line)?;
                                    queue.push_back(wk);
                                }
                            }
                        }
                        self.track_in_flight(
                            &mut added_bytes,
                            size_of::<Value>(),
                            "components",
                            line,
                        )?;
                        out.push(Value::list(group));
                    }
                    Ok(Value::list(out))
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "toposort" => {
                let nodes_ref = expect_list_ref(&pos[0], line)?;
                self.reserve_bytes(
                    nodes_ref.len().saturating_mul(size_of::<OrdValue>()),
                    "toposort",
                    line,
                )?;
                let nodes: Vec<OrdValue> = nodes_ref.iter().cloned().map(OrdValue).collect();
                let Value::Dict(raw_edges) = &pos[1] else {
                    return Err(EvalError::runtime(line, "toposort ожидает словарь рёбер"));
                };
                self.reserve_bytes(
                    raw_edges.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    "toposort",
                    line,
                )?;
                let mut edges = BTreeMap::new();
                for (k, v) in raw_edges.iter() {
                    let list = expect_list_ref(v, line)?;
                    self.reserve_bytes(
                        list.len().saturating_mul(size_of::<OrdValue>()),
                        "toposort",
                        line,
                    )?;
                    edges.insert(k.clone(), list.iter().cloned().map(OrdValue).collect());
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let res = stdlib::toposort(&nodes, &edges, &mut || {
                    if max_steps == u32::MAX {
                        if let Some(host) = host {
                            host.checkpoint();
                        }
                        return Ok(());
                    }
                    steps = steps.saturating_add(1);
                    if steps > max_steps {
                        Err(EvalError::StepLimit { max_steps })
                    } else {
                        Ok(())
                    }
                });
                self.steps = steps;
                match res? {
                    Some(order) => Ok(Value::list(order)),
                    None => Ok(Value::Null),
                }
            }
            "count_paths" => {
                let start = OrdValue(pos[0].clone());
                let goal = OrdValue(pos[1].clone());
                let nb_cl = expect_closure(pos[2].clone(), line)?;
                struct Frame {
                    vertex: OrdValue,
                    children: Rc<Vec<Value>>,
                    idx: usize,
                    paths: i64,
                }
                let make_frame = |vertex: OrdValue, children: Rc<Vec<Value>>| Frame {
                    paths: i64::from(vertex == goal),
                    vertex,
                    children,
                    idx: 0,
                };
                let mut added_bytes = 0usize;
                let res = (|| -> EvalResult<Value> {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_SET_ENTRY_BYTES.saturating_add(size_of::<Frame>()),
                        "count_paths",
                        line,
                    )?;
                    let mut active = BTreeSet::from([start.clone()]);
                    let mut memo: BTreeMap<OrdValue, i64> = BTreeMap::new();
                    let init_children = expect_list_rc(
                        self.call_closure(&nb_cl, std::slice::from_ref(&start.0), line)?,
                        line,
                    )?;
                    let mut stack = vec![make_frame(start, init_children)];
                    loop {
                        self.tick()?;
                        let top = stack.last_mut().expect("non-empty");
                        let next_child = if top.idx < top.children.len() {
                            let c = OrdValue(top.children[top.idx].clone());
                            top.idx += 1;
                            Some(c)
                        } else {
                            None
                        };
                        let paths = match next_child {
                            Some(child) => {
                                if let Some(&p) = memo.get(&child) {
                                    p
                                } else {
                                    if !active.insert(child.clone()) {
                                        return Err(EvalError::runtime(
                                            line,
                                            "count_paths: обнаружен цикл в графе",
                                        ));
                                    }
                                    self.track_in_flight(
                                        &mut added_bytes,
                                        BTREE_SET_ENTRY_BYTES.saturating_add(size_of::<Frame>()),
                                        "count_paths",
                                        line,
                                    )?;
                                    let ch = expect_list_rc(
                                        self.call_closure(
                                            &nb_cl,
                                            std::slice::from_ref(&child.0),
                                            line,
                                        )?,
                                        line,
                                    )?;
                                    stack.push(make_frame(child, ch));
                                    continue;
                                }
                            }
                            None => {
                                let finished = stack.pop().expect("finished");
                                active.remove(&finished.vertex);
                                if stack.is_empty() {
                                    return Ok(Value::Int(finished.paths));
                                }
                                self.track_in_flight(
                                    &mut added_bytes,
                                    BTREE_MAP_ENTRY_BYTES
                                        .saturating_add(in_flight_value_bytes(&finished.vertex.0)),
                                    "count_paths",
                                    line,
                                )?;
                                memo.insert(finished.vertex, finished.paths);
                                finished.paths
                            }
                        };
                        let parent = stack.last_mut().expect("parent");
                        parent.paths = parent.paths.checked_add(paths).ok_or_else(|| {
                            EvalError::runtime(line, "count_paths: переполнение i64")
                        })?;
                    }
                })();
                self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
                res
            }
            "max_clique" => {
                let Value::Dict(raw_adj) = &pos[0] else {
                    return Err(EvalError::runtime(
                        line,
                        "max_clique ожидает словарь смежности",
                    ));
                };
                self.reserve_bytes(
                    raw_adj.len().saturating_mul(BTREE_MAP_ENTRY_BYTES),
                    "max_clique",
                    line,
                )?;
                let mut adj = BTreeMap::new();
                for (k, v) in raw_adj.iter() {
                    let list = expect_list_ref(v, line)?;
                    self.reserve_bytes(
                        list.len().saturating_mul(size_of::<OrdValue>()),
                        "max_clique",
                        line,
                    )?;
                    adj.insert(k.clone(), list.iter().cloned().map(OrdValue).collect());
                }
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let host = self.host;
                let mut steps = self.steps;
                let max_steps = self.max_steps;
                let mut alloc_bytes = self.alloc_bytes;
                let res = stdlib::max_clique(
                    &adj,
                    line,
                    &mut |delta| {
                        if max_steps == u32::MAX {
                            if let Some(host) = host {
                                host.checkpoint();
                            }
                            return Ok(());
                        }
                        steps = steps.saturating_add(delta);
                        if steps > max_steps {
                            Err(EvalError::StepLimit { max_steps })
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes, op, ln| {
                        check_single_alloc(bytes, op, ln)?;
                        alloc_bytes = alloc_bytes.saturating_add(bytes);
                        if alloc_bytes > MAX_PART_ALLOC_BYTES {
                            return Err(EvalError::runtime(
                                ln,
                                "превышен лимит памяти выполнения (2 ГиБ)",
                            ));
                        }
                        Ok(())
                    },
                );
                self.steps = steps;
                self.alloc_bytes = alloc_bytes;
                Ok(Value::list(res?))
            }
            "bsearch" => {
                let mut lo = pos[0].as_int(line)?;
                let mut hi = pos[1].as_int(line)?;
                let pred = expect_closure(pos[2].clone(), line)?;
                while lo < hi {
                    self.tick()?;
                    let mid = (lo as i128 + (hi as i128 - lo as i128) / 2) as i64;
                    if self
                        .call_closure(&pred, &[Value::Int(mid)], line)?
                        .as_bool(line)?
                    {
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                Ok(Value::Int(lo))
            }
            "merge_intervals" => {
                let ivs = expect_pairs_i64(&pos[0], line)?;
                Ok(Value::list(
                    stdlib::merge_intervals(&ivs)
                        .into_iter()
                        .map(|(a, b)| pair_val(a, b))
                        .collect(),
                ))
            }
            "subtract_intervals" => {
                let from = expect_pairs_i64(&pos[0], line)?;
                let what = expect_pairs_i64(&pos[1], line)?;
                Ok(Value::list(
                    stdlib::subtract_intervals(&from, &what)
                        .into_iter()
                        .map(|(a, b)| pair_val(a, b))
                        .collect(),
                ))
            }
            "covered_len" => {
                let ivs = expect_pairs_i64(&pos[0], line)?;
                Ok(Value::Int(stdlib::covered_len(&ivs, line)?))
            }
            "fixpoint" => {
                let mut cur = pos[0].clone();
                let step = expect_closure(pos[1].clone(), line)?;
                let mut count = 0i64;
                loop {
                    self.tick()?;
                    let next = self.call_closure(&step, std::slice::from_ref(&cur), line)?;
                    if next.aoc_eq(&cur) {
                        return Ok(Value::tuple(vec![cur, Value::Int(count)]));
                    }
                    cur = next;
                    count += 1;
                }
            }
            "cycle" => {
                let mut cur = pos[0].clone();
                let step = expect_closure(pos[1].clone(), line)?;
                let mut seen: BTreeMap<OrdValue, i64> = BTreeMap::new();
                let mut idx = 0i64;
                loop {
                    self.tick()?;
                    let key = OrdValue(cur.clone());
                    if let Some(&first) = seen.get(&key) {
                        return Ok(pair_val(first, idx - first));
                    }
                    seen.insert(key, idx);
                    cur = self.call_closure(&step, std::slice::from_ref(&cur), line)?;
                    idx += 1;
                }
            }
            other => {
                let f = aoclang_core::math::resolve(other, pos.len()).ok_or_else(|| {
                    EvalError::runtime(line, format!("неизвестная функция «{other}»"))
                })?;
                if pos.len() != f.arity {
                    return Err(EvalError::runtime(
                        line,
                        format!("ожидалось {}", f.signature),
                    ));
                }
                if f.arity == 1 {
                    self.eval_math_unary(f.name, &pos[0], line, Some(f))
                } else {
                    let mut args = [0.0; 3];
                    for (dst, src) in args.iter_mut().zip(&pos) {
                        *dst = src.as_float(line)?;
                    }
                    Ok(math_result((f.eval)(args)))
                }
            }
        }
    }

    fn eval_math_unary(
        &mut self,
        name: &str,
        val: &Value,
        line: u32,
        math: Option<&aoclang_core::math::Function>,
    ) -> EvalResult<Value> {
        let forbid_implicit_panics = self.forbid_implicit_panics;
        let apply_scalar = |v: &Value| -> EvalResult<Value> {
            if let Some(f) = math {
                return Ok(math_result((f.eval)([v.as_float(line)?, 0.0, 0.0])));
            }
            match (name, v) {
                ("abs", Value::Int(n)) => Ok(Value::Int(stdlib::int_abs(
                    *n,
                    forbid_implicit_panics,
                    line,
                )?)),
                ("abs", Value::SizedInt(s)) => {
                    stdlib::sized_int_abs(s, forbid_implicit_panics, line)
                }
                ("abs", Value::Float(x)) => Ok(Value::Float(x.abs())),
                ("abs", Value::F32(x)) => Ok(Value::F32(x.abs())),
                ("sign", Value::Int(n)) => Ok(Value::Int(n.signum())),
                ("sign", Value::SizedInt(s)) => {
                    let res = match s.as_ref() {
                        SizedIntVal::Signed(kind, v) => SizedIntVal::wrap_signed(*kind, v.signum()),
                        SizedIntVal::Unsigned(kind, v) => {
                            SizedIntVal::wrap_unsigned(*kind, u128::from(*v > 0))
                        }
                    };
                    Ok(Value::sized_int(res))
                }
                ("sign", Value::Float(x)) => Ok(Value::Int(stdlib::sign_float(*x))),
                ("sign", Value::F32(x)) => Ok(Value::Int(stdlib::sign_float(f64::from(*x)))),
                ("sqrt", Value::Int(n)) => Ok(Value::Float((*n as f64).sqrt())),
                ("sqrt", Value::SizedInt(s)) => Ok(Value::Float(s.to_f64().sqrt())),
                ("sqrt", Value::Float(x)) => Ok(Value::Float(x.sqrt())),
                ("sqrt", Value::F32(x)) => Ok(Value::Float(f64::from(*x).sqrt())),
                ("floor", Value::Int(n)) => Ok(Value::Int(*n)),
                ("floor", Value::SizedInt(s)) => Ok(Value::SizedInt(Rc::clone(s))),
                ("floor", Value::Float(x)) => Ok(Value::Int(stdlib::rounded_int(x.floor(), line)?)),
                ("floor", Value::F32(x)) => {
                    Ok(Value::Int(stdlib::rounded_int(f64::from(x.floor()), line)?))
                }
                ("ceil", Value::Int(n)) => Ok(Value::Int(*n)),
                ("ceil", Value::SizedInt(s)) => Ok(Value::SizedInt(Rc::clone(s))),
                ("ceil", Value::Float(x)) => Ok(Value::Int(stdlib::rounded_int(x.ceil(), line)?)),
                ("ceil", Value::F32(x)) => {
                    Ok(Value::Int(stdlib::rounded_int(f64::from(x.ceil()), line)?))
                }
                ("round", Value::Int(n)) => Ok(Value::Int(*n)),
                ("round", Value::SizedInt(s)) => Ok(Value::SizedInt(Rc::clone(s))),
                ("round", Value::Float(x)) => Ok(Value::Int(stdlib::rounded_int(x.round(), line)?)),
                ("round", Value::F32(x)) => {
                    Ok(Value::Int(stdlib::rounded_int(f64::from(x.round()), line)?))
                }
                _ => Err(EvalError::runtime(
                    line,
                    format!("{name} требует число или список чисел"),
                )),
            }
        };
        let apply_item = |v: &Value| -> EvalResult<Value> {
            let result = apply_scalar(v)?;
            if matches!(name, "sign" | "floor" | "ceil" | "round")
                && let Value::SizedInt(n) = &result
            {
                return Ok(Value::Int(n.to_i128_lossy() as i64));
            }
            Ok(result)
        };
        match val {
            Value::List(xs) => {
                self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), name, line)?;
                Ok(Value::list(
                    xs.iter().map(apply_item).collect::<EvalResult<Vec<_>>>()?,
                ))
            }
            Value::Set(s) => {
                if name == "sqrt" || math.is_some() {
                    self.reserve_bytes(s.len().saturating_mul(size_of::<Value>()), name, line)?;
                    Ok(Value::list(
                        s.iter()
                            .map(|o| apply_item(&o.0))
                            .collect::<EvalResult<Vec<_>>>()?,
                    ))
                } else {
                    let mut out = BTreeSet::new();
                    for o in s.iter() {
                        out.insert(OrdValue(apply_item(&o.0)?));
                    }
                    self.reserve_bytes(
                        out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                        name,
                        line,
                    )?;
                    Ok(Value::set(out))
                }
            }
            scalar => apply_scalar(scalar),
        }
    }

    #[inline(never)]
    fn eval_rect_index_ctor(&mut self, arg: &Value, line: u32) -> EvalResult<Value> {
        match arg {
            Value::List(xs) => {
                let idx = RectIndex::from_list_values(xs, line)?;
                self.reserve_bytes(idx.estimated_bytes(), "RectIndex", line)?;
                Ok(Value::rect_index(idx))
            }
            Value::Set(set) => {
                let idx = RectIndex::from_set_values(set, line)?;
                self.reserve_bytes(idx.estimated_bytes(), "RectIndex", line)?;
                Ok(Value::rect_index(idx))
            }
            _ => Err(EvalError::runtime(
                line,
                "RectIndex принимает список или множество точек (x, y)",
            )),
        }
    }

    #[inline(never)]
    fn eval_rect_query(
        &mut self,
        name: &str,
        pos: &[Value],
        named: &HashMap<String, Value>,
        expr: &Expr,
    ) -> EvalResult<Value> {
        let line = expr.line;
        let is_count = name == "count_in_rect";
        let border = named
            .get("border")
            .map(|v| v.as_bool(line))
            .transpose()?
            .unwrap_or(true);
        let (a, b) = if pos.len() == 2 {
            let Value::Geom(g) = &pos[1] else {
                return Err(EvalError::runtime(line, "ожидался прямоугольник"));
            };
            let GeomValue::Box2(r) = g.as_ref() else {
                return Err(EvalError::runtime(line, "ожидался прямоугольник"));
            };
            if r.is_empty() {
                return Ok(if is_count {
                    Value::Int(0)
                } else {
                    Value::Bool(false)
                });
            }
            ((r.lo[0], r.lo[1]), (r.hi[0], r.hi[1]))
        } else {
            (pos[1].as_pair_i64(line)?, pos[2].as_pair_i64(line)?)
        };
        match &pos[0] {
            Value::Tuple(_) => {
                let p = pos[0].as_pair_i64(line)?;
                if is_count {
                    Ok(Value::Int(count_in_rect_point(p, a, b, border)))
                } else {
                    Ok(Value::Bool(in_rect_point(p, a, b, border)))
                }
            }
            Value::RectIndex(idx) => {
                if is_count {
                    Ok(Value::Int(idx.count(a, b, border)))
                } else {
                    Ok(Value::Bool(idx.any(a, b, border)))
                }
            }
            Value::List(xs) => {
                if let Some((depth, key)) = self.find_rect_loop_slot(expr) {
                    enum Action {
                        Query(Rc<RectIndex>),
                        Build,
                        ScanFirst,
                    }
                    let action = match self.rect_loop_frames[depth].caches.get(&key) {
                        Some(WasmRectCache::Ready(idx)) => Action::Query(Rc::clone(idx)),
                        Some(WasmRectCache::SeenOnce) => Action::Build,
                        None => Action::ScanFirst,
                    };
                    match action {
                        Action::Query(idx) => {
                            return Ok(if is_count {
                                Value::Int(idx.count(a, b, border))
                            } else {
                                Value::Bool(idx.any(a, b, border))
                            });
                        }
                        Action::Build => {
                            let idx = RectIndex::from_list_values(xs, line)?;
                            self.reserve_bytes(idx.estimated_bytes(), "RectIndex", line)?;
                            let rc = Rc::new(idx);
                            let out = if is_count {
                                Value::Int(rc.count(a, b, border))
                            } else {
                                Value::Bool(rc.any(a, b, border))
                            };
                            self.rect_loop_frames[depth]
                                .caches
                                .insert(key, WasmRectCache::Ready(rc));
                            return Ok(out);
                        }
                        Action::ScanFirst => {
                            self.rect_loop_frames[depth]
                                .caches
                                .insert(key, WasmRectCache::SeenOnce);
                        }
                    }
                }
                if is_count {
                    Ok(Value::Int(count_in_rect_values_list(
                        xs, a, b, border, line,
                    )?))
                } else {
                    Ok(Value::Bool(in_rect_values_list(xs, a, b, border, line)?))
                }
            }
            Value::Set(set) => {
                if let Some((depth, key)) = self.find_rect_loop_slot(expr) {
                    enum Action {
                        Query(Rc<RectIndex>),
                        Build,
                        ScanFirst,
                    }
                    let action = match self.rect_loop_frames[depth].caches.get(&key) {
                        Some(WasmRectCache::Ready(idx)) => Action::Query(Rc::clone(idx)),
                        Some(WasmRectCache::SeenOnce) => Action::Build,
                        None => Action::ScanFirst,
                    };
                    match action {
                        Action::Query(idx) => {
                            return Ok(if is_count {
                                Value::Int(idx.count(a, b, border))
                            } else {
                                Value::Bool(idx.any(a, b, border))
                            });
                        }
                        Action::Build => {
                            let idx = RectIndex::from_set_values(set, line)?;
                            self.reserve_bytes(idx.estimated_bytes(), "RectIndex", line)?;
                            let rc = Rc::new(idx);
                            let out = if is_count {
                                Value::Int(rc.count(a, b, border))
                            } else {
                                Value::Bool(rc.any(a, b, border))
                            };
                            self.rect_loop_frames[depth]
                                .caches
                                .insert(key, WasmRectCache::Ready(rc));
                            return Ok(out);
                        }
                        Action::ScanFirst => {
                            self.rect_loop_frames[depth]
                                .caches
                                .insert(key, WasmRectCache::SeenOnce);
                        }
                    }
                }
                if is_count {
                    Ok(Value::Int(count_in_rect_values_set(
                        set, a, b, border, line,
                    )?))
                } else {
                    Ok(Value::Bool(in_rect_values_set(set, a, b, border, line)?))
                }
            }
            _ => Err(EvalError::runtime(
                line,
                format!("«{name}» ожидает точку (x, y), список/множество точек или RectIndex"),
            )),
        }
    }

    // -----------------------------------------------------------------------
    // Methods
    // -----------------------------------------------------------------------

    #[inline(never)]
    fn eval_method(
        &mut self,
        expr: &Expr,
        recv: &Expr,
        name: &str,
        args: &[Arg],
    ) -> EvalResult<Value> {
        let line = expr.line;
        if self.has_lowered
            && let Some(low) = self.analysis.lowered.get(&expr.id)
        {
            return self.eval_expr(low);
        }
        if let Some(target_key) = self.analysis.resolved_call_targets.get(&expr.id)
            && let Some(def) = self.scoped_fns.get(target_key).cloned()
            && !def
                .module_id
                .is_some_and(|id| self.host_modules.contains(&id))
        {
            return self.call_user_fn(def, Some(recv), args, line);
        }
        match self.prepare_method(expr, recv, name, args)? {
            PreparedMethod::Immediate(value) => Ok(value),
            PreparedMethod::ListCallback(xs, pos) => self.eval_list_hof_method(xs, name, pos, line),
        }
    }

    #[inline(never)]
    fn prepare_method(
        &mut self,
        expr: &Expr,
        recv: &Expr,
        name: &str,
        args: &[Arg],
    ) -> EvalResult<PreparedMethod> {
        let line = expr.line;
        if let Some(host) = self.host
            && let Type::Struct { id, .. } = self.effective_type(recv)
            && let Some(&(module, _)) = self.struct_names.get(&id)
            && self.host_modules.contains(&module)
        {
            self.tick()?;
            let mut values = vec![self.eval_expr(recv)?];
            for arg in args {
                values.push(self.eval_arg_expr(&arg.value)?);
            }
            return host
                .call_in(module, name, &values)
                .map(PreparedMethod::Immediate)
                .map_err(|e| EvalError::runtime(line, e));
        }
        if self.effective_type(recv) == Type::VisScene {
            return self
                .eval_vis_op(expr, name, Some(recv), args)
                .map(PreparedMethod::Immediate);
        }
        if let ExprKind::Name(rname) = &recv.kind
            && rname == "Ray"
            && name == "through"
            && !self.analysis.names.contains_key(&recv.id)
            && self.resolve_user_fn("Ray").is_none()
        {
            let a = self.eval_expr(&args[0].value)?;
            let b = self.eval_expr(&args[1].value)?;
            return crate::geom::eval_ray_through_values(&a, &b, line)
                .map(PreparedMethod::Immediate);
        }
        if matches!(
            name,
            "append"
                | "push"
                | "clear"
                | "extend"
                | "pop"
                | "insert"
                | "remove"
                | "sort"
                | "sorted!"
                | "reverse"
                | "add"
                | "discard"
                | "update"
                | "rotate!"
                | "roll!"
                | "rotate_to!"
                | "roll_to!"
        ) {
            return self
                .eval_mut_method_call(recv, name, args, line)
                .map(PreparedMethod::Immediate);
        }

        let r = self.eval_expr(recv)?;
        if matches!(
            (&r, name),
            (
                Value::List(_),
                "map"
                    | "filter"
                    | "flat_map"
                    | "filter_map"
                    | "find"
                    | "reduce"
                    | "fold"
                    | "scan"
                    | "partition"
                    | "any"
                    | "all"
                    | "count_if"
                    | "count_distinct_by"
            )
        ) {
            let mut pos = Vec::with_capacity(args.len());
            for a in args {
                if a.name.is_none() {
                    pos.push(self.eval_arg_expr(&a.value)?);
                }
            }
            let Value::List(xs) = r else { unreachable!() };
            return Ok(PreparedMethod::ListCallback(xs, pos));
        }
        let mut pos = Vec::with_capacity(args.len());
        let mut named: HashMap<String, Value> = HashMap::new();
        for a in args {
            let v = self.eval_arg_expr(&a.value)?;
            match &a.name {
                None => pos.push(v),
                Some(k) => {
                    named.insert(k.clone(), v);
                }
            }
        }
        self.eval_non_hof_method(expr, r, name, pos, named, line)
            .map(PreparedMethod::Immediate)
    }

    #[inline(never)]
    fn eval_mut_method_call(
        &mut self,
        recv: &Expr,
        name: &str,
        args: &[Arg],
        line: u32,
    ) -> EvalResult<Value> {
        let place = self.resolve_place(recv)?;
        let mut temp_recv = if place.is_none() {
            Some(self.eval_expr(recv)?)
        } else {
            None
        };
        let mut pos = Vec::with_capacity(args.len());
        let mut named: HashMap<String, Value> = HashMap::new();
        for a in args {
            let v = self.eval_arg_expr(&a.value)?;
            match &a.name {
                None => pos.push(v),
                Some(k) => {
                    named.insert(k.clone(), v);
                }
            }
        }
        if let Some(place) = place {
            self.eval_mut_method_on_place(&place, name, pos, named, line)
        } else if let Some(ref mut temp) = temp_recv {
            self.eval_mut_method_on_val(temp, name, pos, named, line)
        } else {
            Ok(Value::Unit)
        }
    }

    #[inline(never)]
    fn eval_non_hof_method(
        &mut self,
        expr: &Expr,
        r: Value,
        name: &str,
        pos: Vec<Value>,
        named: HashMap<String, Value>,
        line: u32,
    ) -> EvalResult<Value> {
        match (r, name) {
            // ---- Str methods
            (Value::Str(s), "lines") => {
                self.reserve_bytes(s.len(), "lines", line)?;
                let out = self.push_str_items_reserved(s.lines(), "lines", line)?;
                Ok(Value::list(out))
            }
            (Value::Str(s), "words") => {
                self.reserve_bytes(s.len(), "words", line)?;
                let out = self.push_str_items_reserved(s.split_whitespace(), "words", line)?;
                Ok(Value::list(out))
            }
            (Value::Str(s), "chars") => {
                let char_count = s.chars().count();
                let bytes = char_count.saturating_mul(size_of::<Value>());
                check_single_alloc(bytes, "chars", line)?;
                self.reserve_bytes(bytes, "chars", line)?;
                let mut out = Vec::with_capacity(char_count);
                for ch in s.chars() {
                    out.push(Value::Char(ch));
                }
                Ok(Value::list(out))
            }
            (Value::Str(s), "nums") => {
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let mut alloc_bytes = self.alloc_bytes;
                let parsed = stdlib::nums(&s, line, &mut |bytes, op, ln| {
                    check_single_alloc(bytes, op, ln)?;
                    alloc_bytes = alloc_bytes.saturating_add(bytes);
                    if alloc_bytes > MAX_PART_ALLOC_BYTES {
                        return Err(EvalError::runtime(
                            ln,
                            "превышен лимит памяти выполнения (2 ГиБ)",
                        ));
                    }
                    Ok(())
                });
                self.alloc_bytes = alloc_bytes;
                let parsed = parsed?;
                self.reserve_bytes(
                    parsed.len().saturating_mul(size_of::<Value>()),
                    "nums",
                    line,
                )?;
                Ok(Value::list(parsed.into_iter().map(Value::Int).collect()))
            }
            (Value::Str(s), "blocks") => {
                self.reserve_bytes(s.len(), "blocks", line)?;
                let mut out: Vec<Value> = Vec::new();
                let mut cur: Vec<Value> = Vec::new();
                let mut reserved_outer = 0usize;
                let mut reserved_inner = 0usize;
                for (i, ln) in s.lines().enumerate() {
                    if i & 1023 == 1023 {
                        self.tick()?;
                    }
                    if ln.trim().is_empty() {
                        if !cur.is_empty() {
                            if out.len() >= reserved_outer {
                                let next_cap = reserved_outer.max(8).saturating_mul(2);
                                self.reserve_bytes(
                                    (next_cap - reserved_outer).saturating_mul(size_of::<Value>()),
                                    "blocks",
                                    line,
                                )?;
                                reserved_outer = next_cap;
                            }
                            out.push(Value::list(std::mem::take(&mut cur)));
                            reserved_inner = 0;
                        }
                    } else {
                        if cur.len() >= reserved_inner {
                            let next_cap = reserved_inner.max(8).saturating_mul(2);
                            self.reserve_bytes(
                                (next_cap - reserved_inner).saturating_mul(size_of::<Value>()),
                                "blocks",
                                line,
                            )?;
                            reserved_inner = next_cap;
                        }
                        cur.push(Value::str(ln));
                    }
                }
                if !cur.is_empty() {
                    self.reserve_bytes(size_of::<Value>(), "blocks", line)?;
                    out.push(Value::list(cur));
                }
                Ok(Value::list(out))
            }
            (Value::Str(s), "split") => {
                self.reserve_bytes(s.len(), "split", line)?;
                if pos.is_empty() {
                    let out = self.push_str_items_reserved(s.split_whitespace(), "split", line)?;
                    Ok(Value::list(out))
                } else {
                    let sep = pos[0].as_str(line)?.to_string();
                    let out = self.push_str_items_reserved(s.split(&sep), "split", line)?;
                    Ok(Value::list(out))
                }
            }
            (Value::Str(s), "int") => Ok(Value::Int(stdlib::parse_int(&s, line)?)),
            (Value::Str(s), "float") => Ok(Value::Float(stdlib::parse_float(&s, line)?)),
            (Value::Str(s), "strip") => Ok(Value::str(s.trim())),
            (Value::Str(s), "upper") => {
                let up = s.to_uppercase();
                self.reserve_bytes(up.len(), "upper", line)?;
                Ok(Value::str(up))
            }
            (Value::Str(s), "lower") => {
                let lo = s.to_lowercase();
                self.reserve_bytes(lo.len(), "lower", line)?;
                Ok(Value::str(lo))
            }
            (Value::Str(s), "replace") => {
                let a = pos[0].as_str(line)?;
                let b = pos[1].as_str(line)?;
                if a.is_empty() {
                    let n_ins = s.chars().count().saturating_add(1);
                    let est = n_ins
                        .checked_mul(b.len())
                        .and_then(|x| x.checked_add(s.len()))
                        .unwrap_or(usize::MAX);
                    self.reserve_bytes(est, "replace", line)?;
                } else if b.len() > a.len() {
                    let matches = s.matches(a).count();
                    let est = matches
                        .checked_mul(b.len() - a.len())
                        .and_then(|x| x.checked_add(s.len()))
                        .unwrap_or(usize::MAX);
                    self.reserve_bytes(est, "replace", line)?;
                } else {
                    self.reserve_bytes(s.len(), "replace", line)?;
                }
                Ok(Value::str(s.replace(a, b)))
            }
            (Value::Str(s), "starts") => Ok(Value::Bool(s.starts_with(pos[0].as_str(line)?))),
            (Value::Str(s), "ends") => Ok(Value::Bool(s.ends_with(pos[0].as_str(line)?))),
            (Value::Str(s), "find") => Ok(Value::Int(stdlib::find_str(&s, pos[0].as_str(line)?))),
            (Value::Str(sep), "join") => {
                let xs = expect_seq_cow(&pos[0], line)?;
                self.eval_join(&xs, &sep, line)
            }
            (Value::Str(s), "code") => Ok(Value::Int(stdlib::code_str(&s, line)?)),
            (Value::Str(s), "as_bytes") => {
                let bytes = s.as_bytes().to_vec();
                self.reserve_bytes(bytes.len(), "as_bytes", line)?;
                Ok(Value::bytes(bytes))
            }
            (Value::Str(s), "as_str") => Ok(Value::Str(s)),
            // ---- Bytes methods
            (Value::Bytes(bs), "len") => Ok(Value::sized_int(SizedIntVal::Unsigned(
                SizedIntKind::Usize,
                bs.len() as u128,
            ))),
            (Value::Bytes(bs), "is_empty") => Ok(Value::Bool(bs.is_empty())),
            (Value::Bytes(bs), "as_bytes" | "as_slice" | "to_bytes") => Ok(Value::Bytes(bs)),
            (Value::Bytes(bs), "contains") => {
                let byte = match &pos[0] {
                    Value::SizedInt(s) => u8::try_from(s.to_i128_lossy()).ok(),
                    Value::Int(n) => u8::try_from(*n).ok(),
                    other => u8::try_from(other.as_int(line)?).ok(),
                };
                Ok(Value::Bool(byte.is_some_and(|b| bs.contains(&b))))
            }
            (Value::Bytes(bs), "get") => {
                if let Some(u) = as_checked_usize(&pos[0], line)?
                    && let Some(&b) = bs.get(u)
                {
                    Ok(Value::sized_int(SizedIntVal::Unsigned(
                        SizedIntKind::U8,
                        u128::from(b),
                    )))
                } else {
                    Ok(Value::Null)
                }
            }
            (Value::Bytes(bs), "split_at_checked") => {
                if let Some(u) = as_checked_usize(&pos[0], line)?
                    && u <= bs.len()
                {
                    let (a, b) = bs.split_at(u);
                    self.reserve_bytes(bs.len(), "split_at_checked", line)?;
                    Ok(Value::tuple(vec![
                        Value::bytes(a.to_vec()),
                        Value::bytes(b.to_vec()),
                    ]))
                } else {
                    Ok(Value::Null)
                }
            }
            (Value::Bytes(bs), "to_list") => {
                self.reserve_bytes(bs.len().saturating_mul(size_of::<Value>()), "to_list", line)?;
                Ok(Value::list(
                    bs.iter()
                        .map(|b| {
                            Value::sized_int(SizedIntVal::Unsigned(
                                SizedIntKind::U8,
                                u128::from(*b),
                            ))
                        })
                        .collect(),
                ))
            }
            (Value::Bytes(bs), "to_str" | "decode") => {
                let decoded = String::from_utf8_lossy(&bs);
                self.reserve_bytes(decoded.len(), name, line)?;
                Ok(Value::str(decoded.into_owned()))
            }
            // ---- Result<T, E> methods
            (Value::Result(res), "is_ok") => Ok(Value::Bool(res.is_ok())),
            (Value::Result(res), "is_err") => Ok(Value::Bool(res.is_err())),
            (Value::Result(res), "unwrap") => match res.as_ref() {
                Ok(v) => Ok(v.clone()),
                Err(e) => Err(EvalError::runtime(
                    line,
                    format!("unwrap для Err({})", e.to_debug_key()),
                )),
            },
            (Value::Result(res), "expect") => match res.as_ref() {
                Ok(v) => Ok(v.clone()),
                Err(e) => {
                    let msg = match pos.first() {
                        Some(v) => self.eval_to_str(v, line)?,
                        None => String::new(),
                    };
                    Err(EvalError::runtime(
                        line,
                        format!("{msg}: {}", e.to_debug_key()),
                    ))
                }
            },
            (Value::Result(res), "unwrap_or") => match res.as_ref() {
                Ok(v) => Ok(v.clone()),
                Err(_) => Ok(pos.into_iter().next().unwrap_or(Value::Unit)),
            },
            (Value::Result(res), "unwrap_or_else") => match res.as_ref() {
                Ok(v) => Ok(v.clone()),
                Err(e) => {
                    let cl = expect_closure(pos[0].clone(), line)?;
                    self.call_closure(&cl, std::slice::from_ref(e), line)
                }
            },
            (Value::Result(res), "ok") => match res.as_ref() {
                Ok(v) => Ok(v.clone()),
                Err(_) => Ok(Value::Null),
            },
            (Value::Result(res), "err") => match res.as_ref() {
                Ok(_) => Ok(Value::Null),
                Err(e) => Ok(e.clone()),
            },
            (Value::Result(res), "map") => {
                let cl = expect_closure(pos[0].clone(), line)?;
                match res.as_ref() {
                    Ok(v) => {
                        let mapped = self.call_closure(&cl, std::slice::from_ref(v), line)?;
                        Ok(Value::result_val(Ok(mapped.fork_if_shared())))
                    }
                    Err(e) => Ok(Value::result_val(Err(e.clone().fork_if_shared()))),
                }
            }
            (Value::Result(res), "map_err") => {
                let cl = expect_closure(pos[0].clone(), line)?;
                match res.as_ref() {
                    Ok(v) => Ok(Value::result_val(Ok(v.clone().fork_if_shared()))),
                    Err(e) => {
                        let mapped = self.call_closure(&cl, std::slice::from_ref(e), line)?;
                        Ok(Value::result_val(Err(mapped.fork_if_shared())))
                    }
                }
            }
            (s @ Value::Str(_), "repeat_to") => {
                let n = pos[0].as_int(line)?;
                self.eval_repeat_to(&s, n, line)
            }
            (s @ Value::Str(_), "period_len") => self.eval_period_len(&s, named.get("wild"), line),
            (s @ Value::Str(_), "period") => {
                self.eval_period(&s, named.get("wild"), named.get("fill"), line)
            }
            (s @ Value::Str(_), "rotate" | "roll") => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                let k = pos[0].as_int(line)?;
                stdlib::rotate_val(s, k, dir, line)
            }
            (s @ Value::Str(_), "rotate_to" | "roll_to") => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                stdlib::rotate_to_val(s, &pos[0], dir, line)
            }
            (Value::Str(s), "parse" | "matches" | "scan") => {
                let owned_parts: Vec<TemplatePart>;
                let parts: &[TemplatePart] = match self.analysis.parsed_templates.get(&expr.id) {
                    Some(p) => p.as_slice(),
                    None => {
                        let raw = pos[0].as_str(line)?;
                        owned_parts = aoclang_core::template::parse_template(raw, line)
                            .map_err(|e| EvalError::runtime(e.line, e.message))?;
                        owned_parts.as_slice()
                    }
                };
                if name == "scan" {
                    let scanned = scan_template_values(&s, parts, line)?;
                    self.reserve_bytes(
                        scanned.len().saturating_mul(size_of::<Value>()),
                        "scan",
                        line,
                    )?;
                    Ok(Value::list(scanned))
                } else if name == "matches" {
                    Ok(Value::Bool(
                        parse_template_value(&s, parts, line)?.is_some(),
                    ))
                } else {
                    let has_captures = !aoclang_core::template::captures(parts).is_empty();
                    match parse_template_value(&s, parts, line)? {
                        Some(v) if has_captures => Ok(v),
                        Some(_) => Ok(Value::Bool(true)),
                        None if has_captures => Ok(Value::Null),
                        None => Ok(Value::Bool(false)),
                    }
                }
            }
            // ---- Char / Int methods
            (Value::Char(c), "code") => Ok(Value::Int(c as u32 as i64)),
            (Value::Int(n), "chr") => Ok(Value::Char(stdlib::chr(n, line)?)),
            (Value::Int(n), "abs") => Ok(Value::Int(stdlib::int_abs(
                n,
                self.forbid_implicit_panics,
                line,
            )?)),
            (Value::SizedInt(a), "abs") => {
                stdlib::sized_int_abs(&a, self.forbid_implicit_panics, line)
            }
            (
                Value::Int(a),
                mname @ ("wrapping_add" | "wrapping_sub" | "wrapping_mul" | "saturating_add"
                | "saturating_sub" | "saturating_mul" | "checked_add" | "checked_sub"
                | "checked_mul" | "checked_div" | "checked_rem"),
            ) => {
                let b = pos[0].as_int(line)?;
                stdlib::int64_method(mname, a, b, line)
            }
            (
                Value::SizedInt(a),
                mname @ ("wrapping_add" | "wrapping_sub" | "wrapping_mul" | "saturating_add"
                | "saturating_sub" | "saturating_mul" | "checked_add" | "checked_sub"
                | "checked_mul" | "checked_div" | "checked_rem"),
            ) => {
                let Value::SizedInt(b) = &pos[0] else {
                    return Err(EvalError::runtime(
                        line,
                        "ожидалось целое число того же типа",
                    ));
                };
                stdlib::sized_int_method(mname, &a, b, line)
            }
            (Value::Int(a), "div_trunc") => {
                let b = pos[0].as_int(line)?;
                Ok(Value::Int(stdlib::div_trunc_i64(a, b, line)?))
            }
            (Value::Int(a), "rem_trunc") => {
                let b = pos[0].as_int(line)?;
                Ok(Value::Int(stdlib::rem_trunc_i64(a, b, line)?))
            }
            (Value::SizedInt(a), "div_trunc") => {
                let Value::SizedInt(b) = &pos[0] else {
                    return Err(EvalError::runtime(
                        line,
                        "ожидалось целое число того же типа",
                    ));
                };
                stdlib::sized_int_div_trunc(&a, b, line)
            }
            (Value::SizedInt(a), "rem_trunc") => {
                let Value::SizedInt(b) = &pos[0] else {
                    return Err(EvalError::runtime(
                        line,
                        "ожидалось целое число того же типа",
                    ));
                };
                stdlib::sized_int_rem_trunc(&a, b, line)
            }
            (Value::Struct(s), mname) => {
                if let Some(def) = self
                    .impl_methods
                    .get(&(s.module_id, s.name.clone(), mname.to_string()))
                    .cloned()
                {
                    self.call_user_method_vals(def, Value::Struct(s), pos, line)
                } else {
                    Err(EvalError::runtime(
                        line,
                        format!("неизвестный метод «{mname}»"),
                    ))
                }
            }
            (Value::Enum(e), mname) => {
                if let Some(def) = self
                    .impl_methods
                    .get(&(e.module_id, e.type_name.clone(), mname.to_string()))
                    .cloned()
                {
                    self.call_user_method_vals(def, Value::Enum(e), pos, line)
                } else {
                    Err(EvalError::runtime(
                        line,
                        format!("неизвестный метод «{mname}»"),
                    ))
                }
            }
            // ---- List methods (non-mutating)
            (Value::List(xs), "nums") => {
                let mut total_bytes = xs.len();
                let mut refs: Vec<&str> = Vec::with_capacity(xs.len());
                for v in xs.iter() {
                    let st = v.as_str(line)?;
                    total_bytes = total_bytes.saturating_add(st.len());
                    refs.push(st);
                }
                self.reserve_bytes(total_bytes, "nums", line)?;
                let joined = refs.join("\n");
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let mut alloc_bytes = self.alloc_bytes;
                let parsed = stdlib::nums(&joined, line, &mut |bytes, op, ln| {
                    check_single_alloc(bytes, op, ln)?;
                    alloc_bytes = alloc_bytes.saturating_add(bytes);
                    if alloc_bytes > MAX_PART_ALLOC_BYTES {
                        return Err(EvalError::runtime(
                            ln,
                            "превышен лимит памяти выполнения (2 ГиБ)",
                        ));
                    }
                    Ok(())
                });
                self.alloc_bytes = alloc_bytes;
                let parsed = parsed?;
                self.reserve_bytes(
                    parsed.len().saturating_mul(size_of::<Value>()),
                    "nums",
                    line,
                )?;
                Ok(Value::list(parsed.into_iter().map(Value::Int).collect()))
            }
            (Value::List(xs), "index") => {
                let pos_idx = xs
                    .iter()
                    .position(|x| x.aoc_eq(&pos[0]))
                    .map(|i| i as i64)
                    .unwrap_or(-1);
                Ok(Value::Int(pos_idx))
            }
            (Value::List(xs), "count") => {
                let n = xs.iter().filter(|x| x.aoc_eq(&pos[0])).count() as i64;
                Ok(Value::Int(n))
            }
            (Value::List(xs), "indices") => {
                self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "indices", line)?;
                Ok(Value::list((0..xs.len() as i64).map(Value::Int).collect()))
            }
            (Value::List(xs), "sorted") => {
                let opts = parse_sort_opts(&named, true, line)?;
                let out = self.sort_list(&xs, &opts, line)?;
                self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "sorted", line)?;
                Ok(Value::list(out))
            }
            (xs @ Value::List(_), "repeat_to") => {
                let n = pos[0].as_int(line)?;
                self.eval_repeat_to(&xs, n, line)
            }
            (xs @ Value::List(_), "period_len") => {
                self.eval_period_len(&xs, named.get("wild"), line)
            }
            (xs @ Value::List(_), "period") => {
                self.eval_period(&xs, named.get("wild"), named.get("fill"), line)
            }
            (xs @ Value::List(_), "rotate" | "roll") => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                let k = pos[0].as_int(line)?;
                stdlib::rotate_val(xs, k, dir, line)
            }
            (xs @ Value::List(_), "rotate_to" | "roll_to") => {
                let dir = named
                    .get("dir")
                    .map(|v| v.as_int(line))
                    .transpose()?
                    .unwrap_or(stdlib::DIR_LEFT);
                stdlib::rotate_to_val(xs, &pos[0], dir, line)
            }
            (Value::List(xs), "windows") => self.list_windows(&xs, pos[0].as_int(line)?, line),
            (Value::List(xs), "chunks") => self.list_chunks(&xs, pos[0].as_int(line)?, line),
            (Value::List(xs), "take") => self.list_take(&xs, pos[0].as_int(line)?, line),
            (Value::List(xs), "drop") => self.list_drop(&xs, pos[0].as_int(line)?, line),
            (Value::List(xs), "enumerate") => {
                self.reserve_bytes(
                    xs.len().saturating_mul(3 * size_of::<Value>()),
                    "enumerate",
                    line,
                )?;
                Ok(Value::list(
                    xs.iter()
                        .enumerate()
                        .map(|(i, x)| Value::tuple(vec![Value::Int(i as i64), x.clone()]))
                        .collect(),
                ))
            }
            (Value::List(xs), "rle") => {
                let out = list_rle(&xs);
                self.reserve_bytes(
                    out.len().saturating_mul(3 * size_of::<Value>()),
                    "rle",
                    line,
                )?;
                Ok(Value::list(out))
            }
            (Value::List(xs), "to_set") => {
                let out: BTreeSet<OrdValue> = xs.iter().cloned().map(OrdValue).collect();
                self.reserve_bytes(
                    out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                    "to_set",
                    line,
                )?;
                Ok(Value::set(out))
            }
            (Value::List(xs), "len") => Ok(Value::sized_int(SizedIntVal::Unsigned(
                SizedIntKind::Usize,
                xs.len() as u128,
            ))),
            (Value::List(xs), "is_empty") => Ok(Value::Bool(xs.is_empty())),
            (Value::List(xs), "as_slice") => Ok(Value::List(xs)),
            (Value::List(xs), "contains") => Ok(Value::Bool(xs.iter().any(|x| x.aoc_eq(&pos[0])))),
            (Value::List(xs), "get") => {
                if let Some(u) = as_checked_usize(&pos[0], line)?
                    && let Some(item) = xs.get(u)
                {
                    Ok(item.clone().fork_if_shared())
                } else {
                    Ok(Value::Null)
                }
            }
            (Value::List(xs), "split_at_checked") => {
                if let Some(u) = as_checked_usize(&pos[0], line)?
                    && u <= xs.len()
                {
                    self.reserve_bytes(
                        xs.len().saturating_mul(size_of::<Value>()),
                        "split_at_checked",
                        line,
                    )?;
                    let (a, b) = xs.split_at(u);
                    Ok(Value::tuple(vec![
                        Value::list(a.to_vec()).fork_if_shared(),
                        Value::list(b.to_vec()).fork_if_shared(),
                    ]))
                } else {
                    Ok(Value::Null)
                }
            }
            (Value::List(xs), "to_list") => Ok(Value::List(xs)),
            (Value::List(xs), "join") => {
                let sep = if let Some(arg) = pos.first() {
                    arg.as_str(line)?
                } else {
                    ""
                };
                self.eval_join(&xs, sep, line)
            }
            (
                Value::List(xs),
                "map" | "filter" | "flat_map" | "filter_map" | "find" | "reduce" | "fold" | "scan"
                | "partition" | "any" | "all" | "count_if" | "count_distinct_by",
            ) => self.eval_list_hof_method(xs, name, pos, line),
            // ---- Set methods (non-mutating)
            (Value::Set(s), "to_set") => Ok(Value::Set(s)),
            (Value::Set(s), "to_list") => {
                self.reserve_bytes(s.len().saturating_mul(size_of::<Value>()), "to_list", line)?;
                Ok(Value::list(s.iter().map(|o| o.0.clone()).collect()))
            }
            (Value::Set(s), "count") => {
                Ok(Value::Int(i64::from(s.contains(&OrdValue(pos[0].clone())))))
            }
            (Value::Set(s), "nums") => {
                let mut total_bytes = s.len();
                let mut refs: Vec<&str> = Vec::with_capacity(s.len());
                for v in s.iter() {
                    let st = v.0.as_str(line)?;
                    total_bytes = total_bytes.saturating_add(st.len());
                    refs.push(st);
                }
                self.reserve_bytes(total_bytes, "nums", line)?;
                let joined = refs.join("\n");
                if self.alloc_bytes > MAX_PART_ALLOC_BYTES / 2 {
                    self.alloc_bytes = self.recount_live_bytes();
                }
                let mut alloc_bytes = self.alloc_bytes;
                let parsed = stdlib::nums(&joined, line, &mut |bytes, op, ln| {
                    check_single_alloc(bytes, op, ln)?;
                    alloc_bytes = alloc_bytes.saturating_add(bytes);
                    if alloc_bytes > MAX_PART_ALLOC_BYTES {
                        return Err(EvalError::runtime(
                            ln,
                            "превышен лимит памяти выполнения (2 ГиБ)",
                        ));
                    }
                    Ok(())
                });
                self.alloc_bytes = alloc_bytes;
                let parsed = parsed?;
                self.reserve_bytes(
                    parsed.len().saturating_mul(size_of::<Value>()),
                    "nums",
                    line,
                )?;
                Ok(Value::list(parsed.into_iter().map(Value::Int).collect()))
            }
            (Value::Set(s), "sorted") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                let opts = parse_sort_opts(&named, true, line)?;
                let out = self.sort_list(&xs, &opts, line)?;
                self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "sorted", line)?;
                Ok(Value::list(out))
            }
            (Value::Set(s), "windows") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                self.list_windows(&xs, pos[0].as_int(line)?, line)
            }
            (Value::Set(s), "chunks") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                self.list_chunks(&xs, pos[0].as_int(line)?, line)
            }
            (Value::Set(s), "take") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                self.list_take(&xs, pos[0].as_int(line)?, line)
            }
            (Value::Set(s), "drop") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                self.list_drop(&xs, pos[0].as_int(line)?, line)
            }
            (Value::Set(s), "enumerate") => {
                self.reserve_bytes(
                    s.len().saturating_mul(3 * size_of::<Value>()),
                    "enumerate",
                    line,
                )?;
                Ok(Value::list(
                    s.iter()
                        .enumerate()
                        .map(|(i, x)| Value::tuple(vec![Value::Int(i as i64), x.0.clone()]))
                        .collect(),
                ))
            }
            (Value::Set(s), "rle") => {
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                let out = list_rle(&xs);
                self.reserve_bytes(
                    out.len().saturating_mul(3 * size_of::<Value>()),
                    "rle",
                    line,
                )?;
                Ok(Value::list(out))
            }
            (Value::Set(s), "join") => {
                let sep = if let Some(arg) = pos.first() {
                    arg.as_str(line)?
                } else {
                    ""
                };
                let xs: Vec<Value> = s.iter().map(|o| o.0.clone()).collect();
                self.eval_join(&xs, sep, line)
            }
            (Value::Set(s), "filter") => {
                let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
                let mut out = BTreeSet::new();
                for o in s.iter() {
                    if self
                        .call_closure(&f, std::slice::from_ref(&o.0), line)?
                        .as_bool(line)?
                    {
                        out.insert(o.clone());
                    }
                }
                self.reserve_bytes(
                    out.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                    "filter",
                    line,
                )?;
                Ok(Value::set(out))
            }
            (Value::Set(s), "partition") => {
                let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
                self.reserve_bytes(
                    s.len().saturating_mul(BTREE_SET_ENTRY_BYTES),
                    "partition",
                    line,
                )?;
                let mut yes = BTreeSet::new();
                let mut no = BTreeSet::new();
                for o in s.iter() {
                    if self
                        .call_closure(&f, std::slice::from_ref(&o.0), line)?
                        .as_bool(line)?
                    {
                        yes.insert(o.clone());
                    } else {
                        no.insert(o.clone());
                    }
                }
                Ok(Value::tuple(vec![Value::set(yes), Value::set(no)]))
            }
            (
                Value::Set(s),
                "map" | "flat_map" | "filter_map" | "find" | "reduce" | "fold" | "scan" | "any"
                | "all" | "count_if" | "count_distinct_by",
            ) => {
                let xs = Rc::new(s.iter().map(|o| o.0.clone()).collect());
                self.eval_list_hof_method(xs, name, pos, line)
            }
            // ---- Dict methods (non-mutating — borrow without cloning BTreeMap!)
            (Value::Dict(map), "get") => Ok(map
                .get(&OrdValue(pos[0].clone()))
                .cloned()
                .unwrap_or_else(|| pos[1].clone())),
            (Value::Dict(map), "keys") => {
                self.reserve_bytes(map.len().saturating_mul(size_of::<Value>()), "keys", line)?;
                Ok(Value::list(map.keys().map(|k| k.0.clone()).collect()))
            }
            (Value::Dict(map), "values") => {
                self.reserve_bytes(map.len().saturating_mul(size_of::<Value>()), "values", line)?;
                Ok(Value::list(
                    map.values().cloned().map(Value::fork_if_shared).collect(),
                ))
            }
            (Value::Dict(map), "items") => {
                self.reserve_bytes(
                    map.len().saturating_mul(3 * size_of::<Value>()),
                    "items",
                    line,
                )?;
                Ok(Value::list(
                    map.iter()
                        .map(|(k, v)| Value::tuple(vec![k.0.clone(), v.clone().fork_if_shared()]))
                        .collect(),
                ))
            }
            (Value::Dict(map), "most_common" | "least_common") => {
                let limit = pos.first().map(|v| v.as_int(line)).transpose()?;
                Ok(Value::list(stdlib::most_or_least_common_dict(
                    &map,
                    limit,
                    name == "most_common",
                    name,
                    line,
                )?))
            }
            // ---- Grid methods
            (Value::Grid(g), "find") => match g.find(pos[0].as_char(line)?) {
                Some((x, y)) => Ok(pair_val(x, y)),
                None => Ok(Value::Null),
            },
            (Value::Grid(g), "only") => {
                let (x, y) = g.only(pos[0].as_char(line)?, line)?;
                Ok(pair_val(x, y))
            }
            (Value::Grid(g), "find_all") => {
                let pts = g.find_all(pos[0].as_char(line)?);
                let bytes = pts.len().saturating_mul(3 * size_of::<Value>());
                check_single_alloc(bytes, "find_all", line)?;
                self.reserve_bytes(bytes, "find_all", line)?;
                Ok(Value::list(
                    pts.into_iter().map(|(x, y)| pair_val(x, y)).collect(),
                ))
            }
            (Value::Grid(g), "count") => Ok(Value::Int(g.count(pos[0].as_char(line)?))),
            (Value::Grid(g), "get") => {
                if pos.len() == 2 {
                    let (x, y) = pos[0].as_pair_i64(line)?;
                    let def = pos[1].as_char(line)?;
                    Ok(Value::Char(g.get_or(x, y, def)))
                } else {
                    let x = pos[0].as_int(line)?;
                    let y = pos[1].as_int(line)?;
                    let def = pos[2].as_char(line)?;
                    Ok(Value::Char(g.get_or(x, y, def)))
                }
            }
            (Value::Grid(g), "neighbors") => {
                let p = pos[0].as_pair_i64(line)?;
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                let nbs = g.neighbors(p, diag);
                self.reserve_bytes(
                    nbs.len().saturating_mul(3 * size_of::<Value>()),
                    "neighbors",
                    line,
                )?;
                Ok(Value::list(
                    nbs.into_iter().map(|(x, y)| pair_val(x, y)).collect(),
                ))
            }
            (Value::Grid(g), "show") => {
                for row in g.rows() {
                    push_str_bounded(&mut self.stdout, &row, line)?;
                    push_char_bounded(&mut self.stdout, '\n', line)?;
                }
                Ok(Value::Unit)
            }
            (Value::Grid(g), "rotate") => {
                let bytes = g.w.saturating_mul(g.h).saturating_mul(size_of::<char>());
                check_single_alloc(bytes, "rotate", line)?;
                self.reserve_bytes(bytes, "rotate", line)?;
                Ok(Value::grid(g.rotate()))
            }
            (Value::Grid(g), "flip") => {
                let bytes = g.w.saturating_mul(g.h).saturating_mul(size_of::<char>());
                check_single_alloc(bytes, "flip", line)?;
                self.reserve_bytes(bytes, "flip", line)?;
                Ok(Value::grid(g.flip()))
            }
            (Value::Grid(g), "transpose") => {
                let bytes = g.w.saturating_mul(g.h).saturating_mul(size_of::<char>());
                check_single_alloc(bytes, "transpose", line)?;
                self.reserve_bytes(bytes, "transpose", line)?;
                Ok(Value::grid(g.transpose()))
            }
            (Value::Grid(g), "regions") => {
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                let scratch =
                    g.w.saturating_mul(g.h)
                        .saturating_mul(size_of::<bool>() + size_of::<(i64, i64)>());
                check_single_alloc(scratch, "regions", line)?;
                let regs = g.regions(diag);
                let total_cells: usize = regs.iter().map(|r| r.len()).sum();
                let bytes = regs
                    .len()
                    .saturating_mul(size_of::<Value>())
                    .saturating_add(total_cells.saturating_mul(3 * size_of::<Value>()));
                check_single_alloc(bytes, "regions", line)?;
                self.reserve_bytes(bytes, "regions", line)?;
                Ok(Value::list(
                    regs.into_iter()
                        .map(|reg| {
                            Value::list(reg.into_iter().map(|(x, y)| pair_val(x, y)).collect())
                        })
                        .collect(),
                ))
            }
            (Value::Grid(g), "bfs") => {
                let start = pos[0].as_pair_i64(line)?;
                let passable = named
                    .get("passable")
                    .cloned()
                    .map(|v| expect_closure(v, line))
                    .transpose()?;
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                self.grid_bfs_multi(&g, &[start], passable.as_deref(), diag, line)
            }
            (Value::Grid(g), "bfs_multi") => {
                let starts = expect_pairs_i64(&pos[0], line)?;
                let passable = named
                    .get("passable")
                    .cloned()
                    .map(|v| expect_closure(v, line))
                    .transpose()?;
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                self.grid_bfs_multi(&g, &starts, passable.as_deref(), diag, line)
            }
            (Value::Grid(g), "path") => {
                let start = pos[0].as_pair_i64(line)?;
                let goal = pos[1].as_pair_i64(line)?;
                let passable = named
                    .get("passable")
                    .cloned()
                    .map(|v| expect_closure(v, line))
                    .transpose()?;
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                self.grid_path(&g, start, goal, passable.as_deref(), diag, line)
            }
            (Value::Grid(g), "dijkstra") => {
                let start = pos[0].as_pair_i64(line)?;
                let cost_cl = expect_closure(pos[1].clone(), line)?;
                let diag = named
                    .get("diag")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(false);
                self.grid_dijkstra(&g, start, &cost_cl, diag, line)
            }
            (Value::Bits(b), "with_bit") => {
                let idx = pos[0].as_int(line)?;
                let bi = crate::bits::Bits::check_idx(idx, line)?;
                let words = b.words().len().max((bi >> 6) + 1);
                self.reserve_bytes(
                    crate::bits::Bits::estimated_bytes_for_words(words),
                    "Bits.with_bit",
                    line,
                )?;
                Ok(Value::bits(b.with_bit(idx, line)?))
            }
            (Value::Bits(b), "without_bit") => {
                let idx = pos[0].as_int(line)?;
                let bi = crate::bits::Bits::check_idx(idx, line)?;
                if (bi >> 6) >= b.words().len() {
                    return Ok(Value::Bits(b));
                }
                self.reserve_bytes(
                    crate::bits::Bits::estimated_bytes_for_words(b.words().len()),
                    "Bits.without_bit",
                    line,
                )?;
                Ok(Value::bits(b.without_bit(idx, line)?))
            }
            (Value::Bits(b), "flip_bit") => {
                let idx = pos[0].as_int(line)?;
                let bi = crate::bits::Bits::check_idx(idx, line)?;
                let words = b.words().len().max((bi >> 6) + 1);
                self.reserve_bytes(
                    crate::bits::Bits::estimated_bytes_for_words(words),
                    "Bits.flip_bit",
                    line,
                )?;
                Ok(Value::bits(b.flip_bit(idx, line)?))
            }
            (Value::Bits(b), "get" | "contains") => {
                Ok(Value::Bool(b.contains(pos[0].as_int(line)?)))
            }
            (Value::Bits(b), "count") => Ok(Value::Int(b.count())),
            (Value::Bits(b), "any") => Ok(Value::Bool(b.any())),
            (Value::Bits(b), "overlaps") => {
                let Value::Bits(other) = &pos[0] else {
                    return Err(EvalError::runtime(line, "ожидалась битовая маска Bits"));
                };
                Ok(Value::Bool(b.overlaps(other)))
            }
            (Value::Bits(b), "invert") => {
                let width = pos[0].as_int(line)?;
                let n = crate::bits::Bits::check_invert_width(width, line)?;
                if n == 0 {
                    return Ok(Value::bits(crate::bits::Bits::empty()));
                }
                let total = (n >> 6) + usize::from((n & 63) != 0);
                self.reserve_bytes(
                    crate::bits::Bits::estimated_bytes_for_words(total),
                    "Bits.invert",
                    line,
                )?;
                Ok(Value::bits(b.invert(width, line)?))
            }
            (Value::Bits(b), "first") => Ok(b.first().map_or(Value::Null, Value::Int)),
            (Value::Bits(b), "last") => Ok(b.last().map_or(Value::Null, Value::Int)),
            (Value::Bits(b), "bits") => {
                let n = b.count_usize();
                self.reserve_bytes(
                    n.saturating_mul(size_of::<i64>() + size_of::<Value>()),
                    "Bits.bits",
                    line,
                )?;
                let mut out = Vec::with_capacity(n);
                for (wi, &word_init) in b.words().iter().enumerate() {
                    let mut word = word_init;
                    let base = (wi << 6) as i64;
                    while word != 0 {
                        out.push(Value::Int(base + i64::from(word.trailing_zeros())));
                        word &= word - 1;
                    }
                }
                Ok(Value::list(out))
            }
            (Value::Bits(b), "max_at") => {
                let Value::List(xs) = &pos[0] else {
                    return Err(EvalError::runtime(line, "ожидался список целых весов"));
                };
                Ok(Value::Int(b.max_at(xs, line)?))
            }
            (Value::Bits(b), "min_at") => {
                let Value::List(xs) = &pos[0] else {
                    return Err(EvalError::runtime(line, "ожидался список целых весов"));
                };
                Ok(Value::Int(b.min_at(xs, line)?))
            }
            (Value::Bits(b), "sum_at") => {
                let Value::List(xs) = &pos[0] else {
                    return Err(EvalError::runtime(line, "ожидался список целых весов"));
                };
                Ok(Value::Int(b.sum_at(xs, line)?))
            }
            (Value::RectIndex(idx), "any" | "count") => {
                let border = named
                    .get("border")
                    .map(|v| v.as_bool(line))
                    .transpose()?
                    .unwrap_or(true);
                let (a, b) = if pos.len() == 1 {
                    let Value::Geom(g) = &pos[0] else {
                        return Err(EvalError::runtime(line, "ожидался прямоугольник"));
                    };
                    let GeomValue::Box2(r) = g.as_ref() else {
                        return Err(EvalError::runtime(line, "ожидался прямоугольник"));
                    };
                    if r.is_empty() {
                        return Ok(if name == "any" {
                            Value::Bool(false)
                        } else {
                            Value::Int(0)
                        });
                    }
                    ((r.lo[0], r.lo[1]), (r.hi[0], r.hi[1]))
                } else {
                    (pos[0].as_pair_i64(line)?, pos[1].as_pair_i64(line)?)
                };
                if name == "any" {
                    Ok(Value::Bool(idx.any(a, b, border)))
                } else {
                    Ok(Value::Int(idx.count(a, b, border)))
                }
            }
            (Value::Geom(g), _) => {
                let (val, bytes) = crate::geom::eval_geom_method(&g, name, &pos, &named, line)?;
                if bytes > 0 {
                    self.reserve_bytes(bytes, name, line)?;
                }
                Ok(val)
            }
            _ => Err(EvalError::runtime(
                line,
                format!("неизвестный метод «{name}»"),
            )),
        }
    }

    fn eval_join(&mut self, xs: &[Value], sep: &str, line: u32) -> EvalResult<Value> {
        let mut parts: Vec<String> = Vec::with_capacity(xs.len());
        let mut total_bytes = xs.len().saturating_sub(1).saturating_mul(sep.len());
        check_single_alloc(total_bytes, "join", line)?;
        for v in xs {
            let part = match v {
                Value::Str(st) => (**st).clone(),
                Value::Char(c) => c.to_string(),
                other => self.eval_to_str(other, line)?,
            };
            total_bytes = total_bytes.saturating_add(part.len());
            check_single_alloc(total_bytes, "join", line)?;
            parts.push(part);
        }
        self.reserve_bytes(total_bytes, "join", line)?;
        Ok(Value::str(parts.join(sep)))
    }

    fn eval_show_value(
        &mut self,
        val: &Value,
        out: &mut String,
        limit: usize,
        line: u32,
    ) -> EvalResult<()> {
        if self.custom_show_methods.is_empty() {
            return val.try_show(out, limit, line);
        }

        enum EvalShowTask {
            Val(Value),
            Lit(&'static str),
            Seq {
                items: Rc<Vec<Value>>,
                idx: usize,
                close: &'static str,
                single_tuple: bool,
            },
            EnumArgs {
                en: Rc<crate::value::EnumValue>,
                idx: usize,
            },
            StructFields {
                st: Rc<crate::value::StructValue>,
                idx: usize,
            },
            EnumFields {
                en: Rc<crate::value::EnumValue>,
                idx: usize,
            },
            Dict {
                entries: Vec<(Value, Value)>,
                idx: usize,
            },
            Set {
                items: Vec<Value>,
                idx: usize,
            },
        }

        let ensure = |buf: &String, extra: usize| -> EvalResult<()> {
            if buf.len().saturating_add(extra) > limit {
                Err(EvalError::runtime(
                    line,
                    "превышен лимит объёма вывода (8 МиБ)",
                ))
            } else {
                Ok(())
            }
        };

        let mut stack: Vec<EvalShowTask> = vec![EvalShowTask::Val(val.clone())];
        while let Some(task) = stack.pop() {
            match task {
                EvalShowTask::Lit(s) => {
                    ensure(out, s.len())?;
                    out.push_str(s);
                }
                EvalShowTask::Seq {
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
                        let next = items[idx].clone();
                        stack.push(EvalShowTask::Seq {
                            items,
                            idx: idx + 1,
                            close,
                            single_tuple,
                        });
                        stack.push(EvalShowTask::Val(next));
                    } else {
                        if single_tuple {
                            ensure(out, 1)?;
                            out.push(',');
                        }
                        ensure(out, close.len())?;
                        out.push_str(close);
                    }
                }
                EvalShowTask::EnumArgs { en, idx } => {
                    if idx < en.args.len() {
                        if idx > 0 {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        let next = en.args[idx].clone();
                        stack.push(EvalShowTask::EnumArgs { en, idx: idx + 1 });
                        stack.push(EvalShowTask::Val(next));
                    } else {
                        ensure(out, 1)?;
                        out.push(')');
                    }
                }
                EvalShowTask::StructFields { st, idx } => {
                    if idx < st.fields.len() {
                        let (k, v) = &st.fields[idx];
                        ensure(out, k.len() + 4)?;
                        if idx > 0 {
                            out.push(',');
                        }
                        out.push(' ');
                        out.push_str(k);
                        out.push_str(": ");
                        let next = v.clone();
                        stack.push(EvalShowTask::StructFields { st, idx: idx + 1 });
                        stack.push(EvalShowTask::Val(next));
                    } else {
                        ensure(out, 2)?;
                        if !st.fields.is_empty() {
                            out.push(' ');
                        }
                        out.push('}');
                    }
                }
                EvalShowTask::EnumFields { en, idx } => {
                    if idx < en.fields.len() {
                        let (k, v) = &en.fields[idx];
                        ensure(out, k.len() + 4)?;
                        if idx > 0 {
                            out.push(',');
                        }
                        out.push(' ');
                        out.push_str(k);
                        out.push_str(": ");
                        let next = v.clone();
                        stack.push(EvalShowTask::EnumFields { en, idx: idx + 1 });
                        stack.push(EvalShowTask::Val(next));
                    } else {
                        ensure(out, 2)?;
                        out.push_str(" }");
                    }
                }
                EvalShowTask::Dict { entries, idx } => {
                    if idx < entries.len() {
                        if idx > 0 {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        let k = entries[idx].0.clone();
                        let v = entries[idx].1.clone();
                        stack.push(EvalShowTask::Dict {
                            entries,
                            idx: idx + 1,
                        });
                        stack.push(EvalShowTask::Val(v));
                        stack.push(EvalShowTask::Lit(": "));
                        stack.push(EvalShowTask::Val(k));
                    } else {
                        ensure(out, 1)?;
                        out.push('}');
                    }
                }
                EvalShowTask::Set { items, idx } => {
                    if idx < items.len() {
                        if idx > 0 {
                            ensure(out, 2)?;
                            out.push_str(", ");
                        }
                        let next = items[idx].clone();
                        stack.push(EvalShowTask::Set {
                            items,
                            idx: idx + 1,
                        });
                        stack.push(EvalShowTask::Val(next));
                    } else {
                        ensure(out, 1)?;
                        out.push('}');
                    }
                }
                EvalShowTask::Val(cur) => match cur {
                    Value::Struct(s) => {
                        if let Some(def) = self
                            .custom_show_methods
                            .get(&(s.module_id, s.name.clone()))
                            .cloned()
                        {
                            let res = self.call_user_method_vals(
                                def,
                                Value::Struct(s),
                                Vec::new(),
                                line,
                            )?;
                            match res {
                                Value::Str(st) => {
                                    ensure(out, st.len())?;
                                    out.push_str(&st);
                                }
                                Value::Char(ch) => {
                                    ensure(out, ch.len_utf8())?;
                                    out.push(ch);
                                }
                                other => stack.push(EvalShowTask::Val(other)),
                            }
                            continue;
                        }
                        ensure(out, s.name.len() + 2)?;
                        out.push_str(&s.name);
                        out.push_str(" {");
                        stack.push(EvalShowTask::StructFields { st: s, idx: 0 });
                    }
                    Value::Enum(e) => {
                        if let Some(def) = self
                            .custom_show_methods
                            .get(&(e.module_id, e.type_name.clone()))
                            .cloned()
                        {
                            let res =
                                self.call_user_method_vals(def, Value::Enum(e), Vec::new(), line)?;
                            match res {
                                Value::Str(st) => {
                                    ensure(out, st.len())?;
                                    out.push_str(&st);
                                }
                                Value::Char(ch) => {
                                    ensure(out, ch.len_utf8())?;
                                    out.push(ch);
                                }
                                other => stack.push(EvalShowTask::Val(other)),
                            }
                            continue;
                        }
                        ensure(out, e.variant.len())?;
                        out.push_str(&e.variant);
                        if !e.args.is_empty() {
                            ensure(out, 1)?;
                            out.push('(');
                            stack.push(EvalShowTask::EnumArgs { en: e, idx: 0 });
                        } else if !e.fields.is_empty() {
                            ensure(out, 2)?;
                            out.push_str(" {");
                            stack.push(EvalShowTask::EnumFields { en: e, idx: 0 });
                        }
                    }
                    Value::List(xs) => {
                        ensure(out, 1)?;
                        out.push('[');
                        stack.push(EvalShowTask::Seq {
                            items: xs,
                            idx: 0,
                            close: "]",
                            single_tuple: false,
                        });
                    }
                    Value::Tuple(xs) => {
                        ensure(out, 1)?;
                        out.push('(');
                        let single_tuple = xs.len() == 1;
                        stack.push(EvalShowTask::Seq {
                            items: xs,
                            idx: 0,
                            close: ")",
                            single_tuple,
                        });
                    }
                    Value::Dict(map) => {
                        ensure(out, 1)?;
                        out.push('{');
                        let entries = map.iter().map(|(k, v)| (k.0.clone(), v.clone())).collect();
                        stack.push(EvalShowTask::Dict { entries, idx: 0 });
                    }
                    Value::Set(set) => {
                        ensure(out, 1)?;
                        out.push('{');
                        let items = set.iter().map(|o| o.0.clone()).collect();
                        stack.push(EvalShowTask::Set { items, idx: 0 });
                    }
                    Value::Result(res) => match res.as_ref() {
                        Ok(v) => {
                            ensure(out, 3)?;
                            out.push_str("Ok(");
                            stack.push(EvalShowTask::Lit(")"));
                            stack.push(EvalShowTask::Val(v.clone()));
                        }
                        Err(e) => {
                            ensure(out, 4)?;
                            out.push_str("Err(");
                            stack.push(EvalShowTask::Lit(")"));
                            stack.push(EvalShowTask::Val(e.clone()));
                        }
                    },
                    other => other.try_show(out, limit, line)?,
                },
            }
        }
        Ok(())
    }

    fn eval_show_top(&mut self, val: &Value, out: &mut String, line: u32) -> EvalResult<()> {
        if self.custom_show_methods.is_empty() {
            return val.try_show_top(out, line);
        }
        match val {
            Value::Char(c) => push_char_bounded(out, *c, line),
            Value::Str(s) => push_str_bounded(out, s, line),
            other => self.eval_show_value(other, out, crate::value::MAX_OUTPUT_BYTES, line),
        }
    }

    fn eval_to_str(&mut self, val: &Value, line: u32) -> EvalResult<String> {
        if self.custom_show_methods.is_empty() {
            return val.try_to_str(line);
        }
        let mut out = String::new();
        self.eval_show_top(val, &mut out, line)?;
        Ok(out)
    }

    fn eval_repeat_to(&mut self, seq: &Value, n: i64, line: u32) -> EvalResult<Value> {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("repeat_to: длина не может быть отрицательной: {n}"),
            ));
        }
        match seq {
            Value::List(xs) => {
                if n == 0 {
                    return Ok(Value::list(Vec::new()));
                }
                if xs.is_empty() {
                    return Err(EvalError::runtime(
                        line,
                        format!(
                            "repeat_to: нельзя повторить пустую последовательность до длины {n}"
                        ),
                    ));
                }
                let bytes_u128 = (n as u128).saturating_mul(size_of::<Value>() as u128);
                let bytes = usize::try_from(bytes_u128).unwrap_or(usize::MAX);
                check_single_alloc(bytes, "repeat_to", line)?;
                self.reserve_bytes(bytes, "repeat_to", line)?;
                let target = usize::try_from(n).map_err(|_| {
                    EvalError::runtime(line, "repeat_to: превышен лимит памяти (1 ГиБ)")
                })?;
                let mut out = Vec::with_capacity(target);
                let full = target / xs.len();
                let rem = target % xs.len();
                for _ in 0..full {
                    self.tick()?;
                    out.extend(xs.iter().cloned().map(Value::fork_if_shared));
                }
                if rem > 0 {
                    out.extend(xs[..rem].iter().cloned().map(Value::fork_if_shared));
                }
                Ok(Value::list(out))
            }
            Value::Str(s) => {
                if n == 0 {
                    return Ok(Value::str(String::new()));
                }
                let char_len = s.chars().count();
                if char_len == 0 {
                    return Err(EvalError::runtime(
                        line,
                        format!(
                            "repeat_to: нельзя повторить пустую последовательность до длины {n}"
                        ),
                    ));
                }
                let n_u = n as u128;
                let char_len_u = char_len as u128;
                let full_u = n_u / char_len_u;
                let rem = usize::try_from(n_u % char_len_u).map_err(|_| {
                    EvalError::runtime(line, "repeat_to: превышен лимит памяти (1 ГиБ)")
                })?;
                let rem_bytes = if rem == 0 {
                    0
                } else {
                    s.char_indices().nth(rem).map_or(s.len(), |(idx, _)| idx)
                };
                let total_bytes_u128 = full_u
                    .checked_mul(s.len() as u128)
                    .and_then(|b| b.checked_add(rem_bytes as u128))
                    .unwrap_or(u128::MAX);
                let total_bytes = usize::try_from(total_bytes_u128).unwrap_or(usize::MAX);
                check_single_alloc(total_bytes, "repeat_to", line)?;
                self.reserve_bytes(total_bytes, "repeat_to", line)?;
                let full = usize::try_from(full_u).map_err(|_| {
                    EvalError::runtime(line, "repeat_to: превышен лимит памяти (1 ГиБ)")
                })?;
                let mut out = String::with_capacity(total_bytes);
                for _ in 0..full {
                    self.tick()?;
                    out.push_str(s);
                }
                if rem_bytes > 0 {
                    out.push_str(&s[..rem_bytes]);
                }
                Ok(Value::str(out))
            }
            _ => Err(EvalError::runtime(
                line,
                "repeat_to требует список или строку",
            )),
        }
    }

    #[inline]
    fn track_in_flight(
        &mut self,
        added_bytes: &mut usize,
        bytes: usize,
        op: &str,
        line: u32,
    ) -> EvalResult<()> {
        *added_bytes = added_bytes.saturating_add(bytes);
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_add(bytes);
        self.reserve_bytes(bytes, op, line)
    }

    fn push_str_items_reserved<'s>(
        &mut self,
        iter: impl Iterator<Item = &'s str>,
        op: &str,
        line: u32,
    ) -> EvalResult<Vec<Value>> {
        let mut out = Vec::new();
        let mut reserved_cap = 0usize;
        for (i, item) in iter.enumerate() {
            if i & 1023 == 1023 {
                self.tick()?;
            }
            if out.len() >= reserved_cap {
                let next_cap = reserved_cap.max(16).saturating_mul(2);
                self.reserve_bytes(
                    (next_cap - reserved_cap).saturating_mul(size_of::<Value>()),
                    op,
                    line,
                )?;
                reserved_cap = next_cap;
            }
            out.push(Value::str(item));
        }
        Ok(out)
    }

    fn eval_period_len(
        &mut self,
        seq: &Value,
        wild: Option<&Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let host = self.host;
        let mut steps = self.steps;
        let max_steps = self.max_steps;
        let res = stdlib::period_len_val(seq, wild, line, &mut |delta| {
            if max_steps == u32::MAX {
                if let Some(host) = host {
                    host.checkpoint();
                }
                return Ok(());
            }
            steps = steps.saturating_add(delta);
            if steps > max_steps {
                Err(EvalError::StepLimit { max_steps })
            } else {
                Ok(())
            }
        });
        self.steps = steps;
        Ok(Value::Int(res?))
    }

    fn eval_period(
        &mut self,
        seq: &Value,
        wild: Option<&Value>,
        fill: Option<&Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let host = self.host;
        let mut steps = self.steps;
        let max_steps = self.max_steps;
        let res = stdlib::period_val(seq, wild, fill, line, &mut |delta| {
            if max_steps == u32::MAX {
                if let Some(host) = host {
                    host.checkpoint();
                }
                return Ok(());
            }
            steps = steps.saturating_add(delta);
            if steps > max_steps {
                Err(EvalError::StepLimit { max_steps })
            } else {
                Ok(())
            }
        });
        self.steps = steps;
        let val = res?;
        let bytes = match &val {
            Value::List(xs) => xs.len().saturating_mul(size_of::<Value>()),
            Value::Str(s) => s.len(),
            _ => 0,
        };
        if bytes > 0 {
            check_single_alloc(bytes, "period", line)?;
            self.reserve_bytes(bytes, "period", line)?;
        }
        Ok(val)
    }

    fn eval_list_hof_method(
        &mut self,
        xs: Rc<Vec<Value>>,
        name: &str,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        match name {
            "map" => self.list_map(xs, pos, line),
            "filter" => self.list_filter(xs, pos, line),
            "flat_map" => self.list_flat_map(xs, pos, line),
            "filter_map" => self.list_filter_map(xs, pos, line),
            "find" => self.list_find(xs, pos, line),
            "reduce" => self.list_reduce(xs, pos, line),
            "fold" => self.list_fold(xs, pos, line),
            "scan" => self.list_scan(xs, pos, line),
            "partition" => self.list_partition(xs, pos, line),
            "any" => self.list_any(xs, pos, line),
            "all" => self.list_all(xs, pos, line),
            "count_if" => self.list_count_if(xs, pos, line),
            "count_distinct_by" => self.list_count_distinct_by(xs, pos, line),
            _ => unreachable!(),
        }
    }

    fn list_map(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "map", line)?;
        let mut out = Vec::with_capacity(xs.len());
        for x in xs.iter() {
            out.push(
                self.call_closure(&f, std::slice::from_ref(x), line)?
                    .fork_if_shared(),
            );
        }
        Ok(Value::list(out))
    }

    fn list_filter(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        let mut out = Vec::new();
        for x in xs.iter() {
            if self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                out.push(x.clone().fork_if_shared());
            }
        }
        self.reserve_bytes(out.len().saturating_mul(size_of::<Value>()), "filter", line)?;
        Ok(Value::list(out))
    }

    fn list_flat_map(
        &mut self,
        xs: Rc<Vec<Value>>,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        let mut out = Vec::new();
        for x in xs.iter() {
            let sub_val = self.call_closure(&f, std::slice::from_ref(x), line)?;
            let sub_len = match &sub_val {
                Value::List(sub) => sub.len(),
                Value::Set(sub) => sub.len(),
                _ => {
                    return Err(EvalError::runtime(
                        line,
                        "flat_map ожидает список или множество",
                    ));
                }
            };
            let next_bytes = out
                .len()
                .checked_add(sub_len)
                .and_then(|n| n.checked_mul(size_of::<Value>()))
                .unwrap_or(usize::MAX);
            check_single_alloc(next_bytes, "flat_map", line)?;
            self.reserve_bytes(sub_len.saturating_mul(size_of::<Value>()), "flat_map", line)?;
            match sub_val {
                Value::List(sub) => out.extend(sub.iter().cloned().map(Value::fork_if_shared)),
                Value::Set(sub) => out.extend(sub.iter().map(|o| o.0.clone())),
                _ => unreachable!(),
            }
        }
        Ok(Value::list(out))
    }

    fn list_filter_map(
        &mut self,
        xs: Rc<Vec<Value>>,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        let mut out = Vec::new();
        for x in xs.iter() {
            let v = self.call_closure(&f, std::slice::from_ref(x), line)?;
            if !matches!(v, Value::Null) {
                out.push(v.fork_if_shared());
            }
        }
        self.reserve_bytes(
            out.len().saturating_mul(size_of::<Value>()),
            "filter_map",
            line,
        )?;
        Ok(Value::list(out))
    }

    fn list_find(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        for x in xs.iter() {
            if self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                return Ok(x.clone());
            }
        }
        Ok(Value::Null)
    }

    fn list_reduce(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos[0].clone(), line)?;
        let mut acc = pos[1].clone();
        for x in xs.iter() {
            acc = self.call_closure(&f, &[acc, x.clone()], line)?;
        }
        Ok(acc)
    }

    fn list_fold(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let mut acc = pos[0].clone();
        let f = expect_closure(pos[1].clone(), line)?;
        for x in xs.iter() {
            acc = self.call_closure(&f, &[acc, x.clone()], line)?;
        }
        Ok(acc)
    }

    fn list_scan(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let mut acc = pos[0].clone();
        let f = expect_closure(pos[1].clone(), line)?;
        self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "scan", line)?;
        let mut out = Vec::with_capacity(xs.len());
        for x in xs.iter() {
            acc = self.call_closure(&f, &[acc, x.clone()], line)?;
            out.push(acc.clone().fork_if_shared());
        }
        Ok(Value::list(out))
    }

    fn list_partition(
        &mut self,
        xs: Rc<Vec<Value>>,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        self.reserve_bytes(
            xs.len().saturating_mul(size_of::<Value>()),
            "partition",
            line,
        )?;
        let mut yes = Vec::new();
        let mut no = Vec::new();
        for x in xs.iter() {
            if self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                yes.push(x.clone().fork_if_shared());
            } else {
                no.push(x.clone().fork_if_shared());
            }
        }
        Ok(Value::tuple(vec![Value::list(yes), Value::list(no)]))
    }

    fn list_any(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        for x in xs.iter() {
            if self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    }

    fn list_all(&mut self, xs: Rc<Vec<Value>>, pos: Vec<Value>, line: u32) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        for x in xs.iter() {
            if !self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    }

    fn list_count_if(
        &mut self,
        xs: Rc<Vec<Value>>,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        let mut n = 0i64;
        for x in xs.iter() {
            if self
                .call_closure(&f, std::slice::from_ref(x), line)?
                .as_bool(line)?
            {
                n += 1;
            }
        }
        Ok(Value::Int(n))
    }

    fn list_count_distinct_by(
        &mut self,
        xs: Rc<Vec<Value>>,
        pos: Vec<Value>,
        line: u32,
    ) -> EvalResult<Value> {
        let f = expect_closure(pos.into_iter().next().unwrap(), line)?;
        let mut seen = BTreeSet::new();
        for x in xs.iter() {
            let k = self.call_closure(&f, std::slice::from_ref(x), line)?;
            seen.insert(OrdValue(k));
        }
        Ok(Value::Int(seen.len() as i64))
    }

    fn eval_mut_method_on_place(
        &mut self,
        place: &ResolvedPlace,
        name: &str,
        pos: Vec<Value>,
        named: HashMap<String, Value>,
        line: u32,
    ) -> EvalResult<Value> {
        if matches!(name, "sort" | "sorted!") {
            let opts = parse_sort_opts(&named, name == "sorted!", line)?;
            let cur = self.read_place(place)?;
            let xs = expect_list_rc(cur, line)?;
            let sorted = self.sort_list(&xs, &opts, line)?;
            self.write_place(place, Value::list(sorted))?;
            return Ok(Value::Unit);
        }

        let mut added_bytes = 0usize;
        let res = self.with_place_mut(place, |val| {
            apply_mut_method_direct(val, name, pos, named, line, &mut added_bytes)
        })?;
        if added_bytes > 0 {
            self.reserve_bytes(added_bytes, name, line)?;
        }
        Ok(res)
    }

    fn eval_mut_method_on_val(
        &mut self,
        val: &mut Value,
        name: &str,
        pos: Vec<Value>,
        named: HashMap<String, Value>,
        line: u32,
    ) -> EvalResult<Value> {
        if matches!(name, "sort" | "sorted!") {
            let opts = parse_sort_opts(&named, name == "sorted!", line)?;
            let xs = expect_list_rc(val.clone(), line)?;
            let sorted = self.sort_list(&xs, &opts, line)?;
            *val = Value::list(sorted);
            return Ok(Value::Unit);
        }
        let mut added_bytes = 0usize;
        let res = apply_mut_method_direct(val, name, pos, named, line, &mut added_bytes)?;
        if added_bytes > 0 {
            self.reserve_bytes(added_bytes, name, line)?;
        }
        Ok(res)
    }

    // ---- Grid graph traversals (need `&mut self` for passable/cost closures & tick)

    fn grid_bfs_multi(
        &mut self,
        g: &Grid,
        starts: &[(i64, i64)],
        passable: Option<&Closure>,
        diag: bool,
        line: u32,
    ) -> EvalResult<Value> {
        let mut added_bytes = 0usize;
        let res = (|| -> EvalResult<Value> {
            let mut dist: BTreeMap<(i64, i64), i64> = BTreeMap::new();
            let mut queue = VecDeque::new();
            for &p in starts {
                if g.has(p.0, p.1) && !dist.contains_key(&p) {
                    self.track_in_flight(
                        &mut added_bytes,
                        BTREE_MAP_ENTRY_BYTES.saturating_add(3 * size_of::<Value>()),
                        "grid.bfs",
                        line,
                    )?;
                    dist.insert(p, 0);
                    queue.push_back(p);
                }
            }
            while let Some(p) = queue.pop_front() {
                self.tick()?;
                let d = dist[&p];
                let a = g.at(p.0, p.1);
                for q in g.neighbors(p, diag) {
                    if dist.contains_key(&q) {
                        continue;
                    }
                    let b = g.at(q.0, q.1);
                    let ok = match passable {
                        Some(cl) => self
                            .call_closure(cl, &[Value::Char(a), Value::Char(b)], line)?
                            .as_bool(line)?,
                        None => true,
                    };
                    if ok {
                        self.track_in_flight(
                            &mut added_bytes,
                            BTREE_MAP_ENTRY_BYTES.saturating_add(3 * size_of::<Value>()),
                            "grid.bfs",
                            line,
                        )?;
                        dist.insert(q, d + 1);
                        queue.push_back(q);
                    }
                }
            }
            Ok(Value::dict(
                dist.into_iter()
                    .map(|((x, y), d)| (OrdValue(pair_val(x, y)), Value::Int(d)))
                    .collect(),
            ))
        })();
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
        res
    }

    fn grid_path(
        &mut self,
        g: &Grid,
        start: (i64, i64),
        goal: (i64, i64),
        passable: Option<&Closure>,
        diag: bool,
        line: u32,
    ) -> EvalResult<Value> {
        if !g.has(start.0, start.1) || !g.has(goal.0, goal.1) {
            return Ok(Value::Null);
        }
        let mut added_bytes = 0usize;
        let res = (|| -> EvalResult<Value> {
            self.track_in_flight(&mut added_bytes, BTREE_SET_ENTRY_BYTES, "grid.path", line)?;
            let mut prev: BTreeMap<(i64, i64), (i64, i64)> = BTreeMap::new();
            let mut seen: BTreeSet<(i64, i64)> = BTreeSet::from([start]);
            let mut queue = VecDeque::from([start]);
            while let Some(p) = queue.pop_front() {
                self.tick()?;
                if p == goal {
                    let mut route = vec![p];
                    while let Some(&before) = prev.get(route.last().expect("non-empty")) {
                        route.push(before);
                    }
                    route.reverse();
                    self.reserve_bytes(
                        route.len().saturating_mul(3 * size_of::<Value>()),
                        "grid.path",
                        line,
                    )?;
                    return Ok(Value::list(
                        route.into_iter().map(|(x, y)| pair_val(x, y)).collect(),
                    ));
                }
                let a = g.at(p.0, p.1);
                for q in g.neighbors(p, diag) {
                    if seen.contains(&q) {
                        continue;
                    }
                    let b = g.at(q.0, q.1);
                    let ok = match passable {
                        Some(cl) => self
                            .call_closure(cl, &[Value::Char(a), Value::Char(b)], line)?
                            .as_bool(line)?,
                        None => true,
                    };
                    if ok {
                        self.track_in_flight(
                            &mut added_bytes,
                            BTREE_SET_ENTRY_BYTES.saturating_add(BTREE_MAP_ENTRY_BYTES),
                            "grid.path",
                            line,
                        )?;
                        seen.insert(q);
                        prev.insert(q, p);
                        queue.push_back(q);
                    }
                }
            }
            Ok(Value::Null)
        })();
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
        res
    }

    fn grid_dijkstra(
        &mut self,
        g: &Grid,
        start: (i64, i64),
        cost_cl: &Closure,
        diag: bool,
        line: u32,
    ) -> EvalResult<Value> {
        if !g.has(start.0, start.1) {
            return Ok(Value::dict(BTreeMap::new()));
        }
        let mut added_bytes = 0usize;
        let res = (|| -> EvalResult<Value> {
            self.track_in_flight(
                &mut added_bytes,
                BTREE_MAP_ENTRY_BYTES.saturating_add(3 * size_of::<Value>()),
                "grid.dijkstra",
                line,
            )?;
            let mut dist: BTreeMap<(i64, i64), i128> = BTreeMap::from([(start, 0)]);
            let mut queue = BinaryHeap::from([Reverse((0i128, start))]);
            while let Some(Reverse((d, p))) = queue.pop() {
                self.tick()?;
                if dist.get(&p).is_some_and(|&cur| d > cur) {
                    continue;
                }
                let a = g.at(p.0, p.1);
                for q in g.neighbors(p, diag) {
                    let b = g.at(q.0, q.1);
                    let res =
                        self.call_closure(cost_cl, &[Value::Char(a), Value::Char(b)], line)?;
                    if matches!(res, Value::Null) {
                        continue;
                    }
                    let weight = res.as_int(line)?;
                    if weight < 0 {
                        return Err(EvalError::runtime(
                            line,
                            format!("grid.dijkstra: отрицательный вес перехода {weight}"),
                        ));
                    }
                    let cand = d + i128::from(weight);
                    if dist.get(&q).is_none_or(|&cur| cand < cur) {
                        if !dist.contains_key(&q) {
                            self.track_in_flight(
                                &mut added_bytes,
                                BTREE_MAP_ENTRY_BYTES.saturating_add(3 * size_of::<Value>()),
                                "grid.dijkstra",
                                line,
                            )?;
                        }
                        dist.insert(q, cand);
                        queue.push(Reverse((cand, q)));
                    }
                }
            }
            let mut out = BTreeMap::new();
            for ((x, y), d) in dist {
                out.insert(
                    OrdValue(pair_val(x, y)),
                    Value::Int(stdlib::result_cost(d, "grid.dijkstra", line)?),
                );
            }
            Ok(Value::dict(out))
        })();
        self.in_flight_comp_bytes = self.in_flight_comp_bytes.saturating_sub(added_bytes);
        res
    }

    // ---- List slicing helpers (with inner-loop ticks and memory guards)

    fn list_windows(&mut self, xs: &[Value], k: i64, line: u32) -> EvalResult<Value> {
        if k <= 0 {
            return Err(EvalError::runtime(
                line,
                format!("windows: размер окна должен быть положительным, получено {k}"),
            ));
        }
        let Ok(size) = usize::try_from(k) else {
            return Ok(Value::list(Vec::new()));
        };
        if size > xs.len() {
            return Ok(Value::list(Vec::new()));
        }
        let num_win = xs.len() - size + 1;
        let bytes = num_win
            .checked_mul(size.saturating_add(1))
            .and_then(|c| c.checked_mul(size_of::<Value>()))
            .unwrap_or(usize::MAX);
        self.reserve_bytes(bytes, "windows", line)?;
        let mut out = Vec::with_capacity(num_win);
        for w in xs.windows(size) {
            self.tick()?;
            out.push(Value::list(
                w.iter().cloned().map(Value::fork_if_shared).collect(),
            ));
        }
        Ok(Value::list(out))
    }

    fn list_chunks(&mut self, xs: &[Value], k: i64, line: u32) -> EvalResult<Value> {
        if k <= 0 {
            return Err(EvalError::runtime(
                line,
                format!("chunks: размер куска должен быть положительным, получено {k}"),
            ));
        }
        if xs.is_empty() {
            return Ok(Value::list(Vec::new()));
        }
        let Ok(size) = usize::try_from(k) else {
            self.reserve_bytes(xs.len().saturating_mul(size_of::<Value>()), "chunks", line)?;
            return Ok(Value::list(vec![Value::list(
                xs.iter().cloned().map(Value::fork_if_shared).collect(),
            )]));
        };
        let num_chunks = xs.len().div_ceil(size);
        let bytes = xs
            .len()
            .saturating_add(num_chunks)
            .saturating_mul(size_of::<Value>());
        self.reserve_bytes(bytes, "chunks", line)?;
        let mut out = Vec::with_capacity(num_chunks);
        for c in xs.chunks(size) {
            self.tick()?;
            out.push(Value::list(
                c.iter().cloned().map(Value::fork_if_shared).collect(),
            ));
        }
        Ok(Value::list(out))
    }

    fn list_take(&mut self, xs: &[Value], n: i64, line: u32) -> EvalResult<Value> {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("take: число элементов не может быть отрицательным: {n}"),
            ));
        }
        let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
        self.reserve_bytes(count.saturating_mul(size_of::<Value>()), "take", line)?;
        Ok(Value::list(
            xs[..count]
                .iter()
                .cloned()
                .map(Value::fork_if_shared)
                .collect(),
        ))
    }

    fn list_drop(&mut self, xs: &[Value], n: i64, line: u32) -> EvalResult<Value> {
        if n < 0 {
            return Err(EvalError::runtime(
                line,
                format!("drop: число элементов не может быть отрицательным: {n}"),
            ));
        }
        let count = usize::try_from(n).unwrap_or(usize::MAX).min(xs.len());
        let rem = xs.len() - count;
        self.reserve_bytes(rem.saturating_mul(size_of::<Value>()), "drop", line)?;
        Ok(Value::list(
            xs[count..]
                .iter()
                .cloned()
                .map(Value::fork_if_shared)
                .collect(),
        ))
    }

    // ---- Visualization (`vis` module & `VisScene` methods)

    #[inline(never)]
    fn eval_vis_op(
        &mut self,
        expr: &Expr,
        op: &str,
        recv_opt: Option<&Expr>,
        args: &[Arg],
    ) -> EvalResult<Value> {
        use crate::vis::{
            BaseOpts, MAX_VIS_BYTES, VisCollector, VisItemKind, VisPalette, focus_box, focus_pt,
            focus_pts, non_empty, normalize_chart_kind, normalize_graph_layout, opt_true,
            sanitize_f64,
        };

        let line = expr.line;
        self.tick()?;

        let target = if let Some(recv) = recv_opt {
            let rv = self.eval_expr(recv)?;
            match rv {
                Value::VisScene(id) => Some(id),
                _ => Some(0),
            }
        } else {
            None
        };

        let mut pos: Vec<(Value, &Expr)> = Vec::with_capacity(args.len());
        let mut named: HashMap<&str, (Value, &Expr)> = HashMap::new();
        for a in args {
            let v = self.eval_arg_expr(&a.value)?;
            match a.name.as_deref() {
                None => pos.push((v, &a.value)),
                Some(k) => {
                    named.insert(k, (v, &a.value));
                }
            }
        }

        let str_kw = |key: &str, default: &str| -> EvalResult<String> {
            match named.get(key) {
                Some((v, _)) => Ok(v.as_str(line)?.to_string()),
                None => Ok(default.to_string()),
            }
        };
        let opt_str_kw = |key: &str| -> EvalResult<Option<String>> {
            match named.get(key) {
                Some((v, _)) => Ok(Some(v.as_str(line)?.to_string())),
                None => Ok(None),
            }
        };
        let bool_kw = |key: &str, default: bool| -> EvalResult<bool> {
            match named.get(key) {
                Some((v, _)) => v.as_bool(line),
                None => Ok(default),
            }
        };
        let opt_bool_kw = |key: &str| -> EvalResult<Option<bool>> {
            match named.get(key) {
                Some((v, _)) => Ok(Some(v.as_bool(line)?)),
                None => Ok(None),
            }
        };
        let opt_f64_kw = |key: &str| -> EvalResult<Option<f64>> {
            match named.get(key) {
                Some((v, _)) => Ok(Some(sanitize_f64(v.as_float(line)?))),
                None => Ok(None),
            }
        };
        let opt_int_kw = |key: &str| -> EvalResult<Option<i64>> {
            match named.get(key) {
                Some((v, _)) => Ok(Some(v.as_int(line)?)),
                None => Ok(None),
            }
        };

        let section = self.current_vis_section;

        if matches!(op, "scene" | "view") {
            let name_s = pos[0].0.as_str(line)?.to_string();
            let kind_s = str_kw("kind", "plane")?;
            let scale_opt = opt_str_kw("scale")?;
            let y_axis_s = str_kw("y_axis", "auto")?;
            let accumulate = bool_kw("accumulate", true)?;
            let show_grid = bool_kw("grid", true)?;
            let caption_s = str_kw("caption", "")?;
            let (id, added) = self
                .vis
                .get_or_insert_with(VisCollector::default)
                .create_scene(
                    section,
                    &name_s,
                    &kind_s,
                    scale_opt.as_deref(),
                    &y_axis_s,
                    accumulate,
                    show_grid,
                    &caption_s,
                );
            if added > 0 {
                self.reserve_bytes(added, op, line)?;
            }
            return Ok(Value::VisScene(id));
        }

        let added = match op {
            "title" => {
                let text_s = pos[0].0.as_str(line)?;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .set_title(text_s)
            }
            "step" => {
                let cap_s = if pos.is_empty() {
                    String::new()
                } else {
                    pos[0].0.as_str(line)?.to_string()
                };
                let focus = match named.get("focus") {
                    None => None,
                    Some((fv, _)) => match fv {
                        Value::Geom(g) => match g.as_ref() {
                            GeomValue::Box2(b) => focus_box(b.empty, b.lo, b.hi),
                            _ => None,
                        },
                        Value::List(xs) => {
                            let mut pts = Vec::with_capacity(xs.len());
                            for item in xs.iter() {
                                pts.push(val_to_vis_pt(item, line)?);
                            }
                            focus_pts(&pts)
                        }
                        other => Some(focus_pt(val_to_vis_pt(other, line)?)),
                    },
                };
                let ms = opt_int_kw("ms")?;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .add_step(target, section, &cap_s, focus, ms)
            }
            "caption" => {
                let text_s = pos[0].0.as_str(line)?;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .set_caption(target, section, text_s)
            }
            "clear" => self
                .vis
                .get_or_insert_with(VisCollector::default)
                .clear_scene(target, section),
            "point" => {
                let [x, y] = val_to_vis_pt(&pos[0].0, line)?;
                let label_s = str_kw("label", "")?;
                let group_s = str_kw("group", "")?;
                let color_s = str_kw("color", "")?;
                let coords = opt_bool_kw("coords")?;
                let target_flag = bool_kw("target", false)?;
                let axes_flag = bool_kw("axes", false)?;
                let size = opt_f64_kw("size")?;
                let id_s = str_kw("id", "")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: &id_s,
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Point {
                            x,
                            y,
                            label: non_empty(&label_s),
                            coords,
                            target: opt_true(target_flag),
                            axes: opt_true(axes_flag),
                            size,
                        },
                    )
            }
            "points" => {
                let group_s = str_kw("group", "")?;
                let color_s = str_kw("color", "")?;
                let size = opt_f64_kw("size")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let Some(coords) = self.extract_vis_coords_seq(&pos[0].0, line)? else {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                };
                let payload_bytes = coords.len().saturating_mul(8);
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Points { coords, size },
                    )
            }
            "segment" => {
                let (pa, pb) = if pos.len() == 1 {
                    match &pos[0].0 {
                        Value::Geom(g) => match g.as_ref() {
                            GeomValue::Seg2(s) => (
                                [sanitize_f64(s.a[0]), sanitize_f64(s.a[1])],
                                [sanitize_f64(s.b[0]), sanitize_f64(s.b[1])],
                            ),
                            _ => {
                                return Err(EvalError::runtime(
                                    line,
                                    "vis.segment ожидает 2D-отрезок Segment",
                                ));
                            }
                        },
                        _ => {
                            return Err(EvalError::runtime(
                                line,
                                "vis.segment ожидает 2D-отрезок Segment",
                            ));
                        }
                    }
                } else {
                    (
                        val_to_vis_pt(&pos[0].0, line)?,
                        val_to_vis_pt(&pos[1].0, line)?,
                    )
                };
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let dashed = bool_kw("dashed", false)?;
                let width = opt_f64_kw("width")?;
                let group_s = str_kw("group", "")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Segment {
                            a: pa,
                            b: pb,
                            label: non_empty(&label_s),
                            dashed: opt_true(dashed),
                            width,
                        },
                    )
            }
            "midpoint" => {
                let pa = val_to_vis_pt(&pos[0].0, line)?;
                let pb = val_to_vis_pt(&pos[1].0, line)?;
                let pm = if pos.len() >= 3 {
                    val_to_vis_pt(&pos[2].0, line)?
                } else {
                    [
                        sanitize_f64((pa[0] + pb[0]) * 0.5),
                        sanitize_f64((pa[1] + pb[1]) * 0.5),
                    ]
                };
                let label_s = str_kw("label", "середина")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 48;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Midpoint {
                            a: pa,
                            b: pb,
                            mid: pm,
                            label: label_s,
                        },
                    )
            }
            "arrow" => {
                let pfrom = val_to_vis_pt(&pos[0].0, line)?;
                let pto = val_to_vis_pt(&pos[1].0, line)?;
                let label_s = str_kw("label", "")?;
                let delta = bool_kw("delta", false)?;
                let color_s = str_kw("color", "")?;
                let curve = opt_f64_kw("curve")?.filter(|&c| c != 0.0);
                let dashed = bool_kw("dashed", false)?;
                let group_s = str_kw("group", "")?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 40;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Arrow {
                            from: pfrom,
                            to: pto,
                            label: non_empty(&label_s),
                            delta: opt_true(delta),
                            curve,
                            dashed: opt_true(dashed),
                        },
                    )
            }
            "measure" => {
                let pa = val_to_vis_pt(&pos[0].0, line)?;
                let pb = val_to_vis_pt(&pos[1].0, line)?;
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: "",
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Measure {
                            a: pa,
                            b: pb,
                            label: non_empty(&label_s),
                        },
                    )
            }
            "poly" => {
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let closed = bool_kw("closed", true)?;
                let fill = bool_kw("fill", true)?;
                let dashed = bool_kw("dashed", false)?;
                let group_s = str_kw("group", "")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let Some(coords) = self.extract_vis_coords_seq(&pos[0].0, line)? else {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                };
                let payload_bytes = coords.len().saturating_mul(8).saturating_add(label_s.len());
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Poly {
                            coords,
                            closed,
                            fill: Some(fill),
                            dashed: opt_true(dashed),
                            label: non_empty(&label_s),
                        },
                    )
            }
            "rect" => {
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let fill = bool_kw("fill", true)?;
                let dashed = bool_kw("dashed", false)?;
                let group_s = str_kw("group", "")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let (pa, pb) = if pos.len() == 1 {
                    match &pos[0].0 {
                        Value::Geom(g) => match g.as_ref() {
                            GeomValue::Box2(b) => {
                                if b.empty {
                                    return Ok(Value::Unit);
                                }
                                (
                                    [b.lo[0] as f64, b.lo[1] as f64],
                                    [b.hi[0] as f64, b.hi[1] as f64],
                                )
                            }
                            _ => {
                                return Err(EvalError::runtime(
                                    line,
                                    "vis.rect ожидает Rectangle или две точки",
                                ));
                            }
                        },
                        _ => {
                            return Err(EvalError::runtime(
                                line,
                                "vis.rect ожидает Rectangle или две точки",
                            ));
                        }
                    }
                } else {
                    (
                        val_to_vis_pt(&pos[0].0, line)?,
                        val_to_vis_pt(&pos[1].0, line)?,
                    )
                };
                let min = [pa[0].min(pb[0]), pa[1].min(pb[1])];
                let max = [pa[0].max(pb[0]), pa[1].max(pb[1])];
                let payload_bytes = label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Rect {
                            min,
                            max,
                            fill: Some(fill),
                            dashed: opt_true(dashed),
                            label: non_empty(&label_s),
                        },
                    )
            }
            "grid" => {
                let Value::Grid(g) = &pos[0].0 else {
                    return Err(EvalError::runtime(line, "vis.grid ожидает Grid"));
                };
                let palette = match named.get("palette") {
                    None => Some(VisPalette::Named("terrain".to_string())),
                    Some((Value::Str(s), _)) => {
                        if s.is_empty() {
                            None
                        } else {
                            Some(VisPalette::Named((**s).clone()))
                        }
                    }
                    Some((Value::Dict(map), _)) => {
                        let mut out = BTreeMap::new();
                        for (k, v) in map.iter() {
                            let ks = self.eval_to_str(&k.0, line)?;
                            let vs = v.as_str(line)?.to_string();
                            out.insert(ks, vs);
                        }
                        Some(VisPalette::Map(out))
                    }
                    _ => None,
                };
                let chars = bool_kw("chars", true)?;
                let bg = bool_kw("bg", true)?;
                let row_overhead =
                    g.h.saturating_mul(24)
                        .saturating_add(palette.as_ref().map_or(0, VisPalette::estimated_bytes));
                let grid_bytes = g.cells.iter().fold(row_overhead, |bytes, ch| {
                    bytes.saturating_add(ch.len_utf8())
                });
                if grid_bytes > MAX_VIS_BYTES {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                }
                let rows = g.rows();

                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once: false,
                            id: "",
                            group: "",
                            color: "",
                        },
                        grid_bytes,
                        true,
                        VisItemKind::Grid {
                            w: g.w,
                            h: g.h,
                            rows,
                            palette,
                            chars: Some(chars),
                        },
                    )
            }
            "cell" => {
                let [x, y] = val_to_vis_pt(&pos[0].0, line)?;
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let target_flag = bool_kw("target", false)?;
                let once = bool_kw("once", false)?;
                let payload_bytes = label_s.len() + 24;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Cells {
                            coords: vec![x, y],
                            label: non_empty(&label_s),
                            target: opt_true(target_flag),
                        },
                    )
            }
            "cells" => {
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let bg = bool_kw("bg", false)?;
                let once = bool_kw("once", false)?;
                let coords = match &pos[0].0 {
                    Value::Geom(g) => match g.as_ref() {
                        GeomValue::Box2(b) => {
                            if b.empty || b.lo[0] > b.hi[0] || b.lo[1] > b.hi[1] {
                                Vec::new()
                            } else {
                                let w = (i128::from(b.hi[0]) - i128::from(b.lo[0]) + 1) as u128;
                                let h = (i128::from(b.hi[1]) - i128::from(b.lo[1]) + 1) as u128;
                                let total = w.saturating_mul(h);
                                if total.saturating_mul(16) > MAX_VIS_BYTES as u128 {
                                    self.vis
                                        .get_or_insert_with(VisCollector::default)
                                        .mark_truncated();
                                    return Ok(Value::Unit);
                                }
                                let count = total as usize;
                                self.tick_n((count / 256) as u32)?;
                                let mut out = Vec::with_capacity(count * 2);
                                for y in b.lo[1]..=b.hi[1] {
                                    for x in b.lo[0]..=b.hi[0] {
                                        out.push(x as f64);
                                        out.push(y as f64);
                                    }
                                }
                                out
                            }
                        }
                        _ => {
                            return Err(EvalError::runtime(
                                line,
                                "vis.cells ожидает список/множество клеток или Rectangle",
                            ));
                        }
                    },
                    seq => {
                        let Some(c) = self.extract_vis_coords_seq(seq, line)? else {
                            self.vis
                                .get_or_insert_with(VisCollector::default)
                                .mark_truncated();
                            return Ok(Value::Unit);
                        };
                        c
                    }
                };
                let payload_bytes = coords.len().saturating_mul(8);
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Cells {
                            coords,
                            label: None,
                            target: None,
                        },
                    )
            }
            "path" => {
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let arrows = bool_kw("arrows", false)?;
                let dashed = bool_kw("dashed", false)?;
                let once = bool_kw("once", false)?;
                let Some(coords) = self.extract_vis_coords_seq(&pos[0].0, line)? else {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                };
                let payload_bytes = coords.len().saturating_mul(8).saturating_add(label_s.len());
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Path {
                            coords,
                            arrows: opt_true(arrows),
                            dashed: opt_true(dashed),
                            label: non_empty(&label_s),
                        },
                    )
            }
            "graph" => {
                let directed = bool_kw("directed", false)?;
                let layout_s = str_kw("layout", "auto")?;
                let arg_ty = self.effective_type(pos[0].1);
                let mut seen = HashSet::new();
                let mut nodes = Vec::new();
                let mut edges = Vec::new();
                let mut bytes = 0usize;
                match (&pos[0].0, &arg_ty) {
                    (Value::Dict(map), Type::Dict(k_ty, v_ty)) => {
                        let is_weighted = matches!(
                            v_ty.as_ref(),
                            Type::List(elem) if elem.as_ref() != k_ty.as_ref()
                        );
                        for k in map.keys() {
                            let ks = self.eval_to_str(&k.0, line)?;
                            if seen.insert(ks.clone()) {
                                bytes = bytes.saturating_add(ks.len() + 24);
                                if bytes > MAX_VIS_BYTES {
                                    self.vis
                                        .get_or_insert_with(VisCollector::default)
                                        .mark_truncated();
                                    return Ok(Value::Unit);
                                }
                                nodes.push(ks);
                            }
                        }
                        'outer_adj: for (u, nbrs_val) in map.iter() {
                            let us = self.eval_to_str(&u.0, line)?;
                            let Value::List(nbrs) = nbrs_val else {
                                continue;
                            };
                            for entry in nbrs.iter() {
                                self.tick()?;
                                let (vs, ws) = if is_weighted {
                                    let Value::Tuple(pair) = entry else {
                                        continue;
                                    };
                                    (
                                        self.eval_to_str(&pair[0], line)?,
                                        Some(self.eval_to_str(&pair[1], line)?),
                                    )
                                } else {
                                    (self.eval_to_str(entry, line)?, None)
                                };
                                if seen.insert(vs.clone()) {
                                    bytes = bytes.saturating_add(vs.len() + 24);
                                    nodes.push(vs.clone());
                                }
                                bytes = bytes.saturating_add(
                                    us.len()
                                        + vs.len()
                                        + ws.as_ref().map_or(0, |w| 8 + w.len())
                                        + 48,
                                );
                                if bytes > MAX_VIS_BYTES {
                                    break 'outer_adj;
                                }
                                edges.push((us.clone(), vs, ws));
                            }
                        }
                    }
                    (Value::List(xs), _) => {
                        let is_weighted = matches!(
                            &arg_ty,
                            Type::List(elem) if matches!(elem.as_ref(), Type::Tuple(ts) if ts.len() == 3)
                        );
                        for entry in xs.iter() {
                            self.tick()?;
                            let Value::Tuple(tup) = entry else {
                                continue;
                            };
                            let us = self.eval_to_str(&tup[0], line)?;
                            let vs = self.eval_to_str(&tup[1], line)?;
                            let ws = if is_weighted && tup.len() >= 3 {
                                Some(self.eval_to_str(&tup[2], line)?)
                            } else {
                                None
                            };
                            if seen.insert(us.clone()) {
                                bytes = bytes.saturating_add(us.len() + 24);
                                nodes.push(us.clone());
                            }
                            if seen.insert(vs.clone()) {
                                bytes = bytes.saturating_add(vs.len() + 24);
                                nodes.push(vs.clone());
                            }
                            bytes = bytes.saturating_add(
                                us.len() + vs.len() + ws.as_ref().map_or(0, |w| 8 + w.len()) + 48,
                            );
                            if bytes > MAX_VIS_BYTES {
                                break;
                            }
                            edges.push((us, vs, ws));
                        }
                    }
                    _ => {}
                }
                if bytes > MAX_VIS_BYTES {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                }
                let layout_norm = normalize_graph_layout(&layout_s).to_string();
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts::default(),
                        bytes,
                        false,
                        VisItemKind::Graph {
                            directed,
                            layout: layout_norm,
                            nodes,
                            edges,
                        },
                    )
            }
            "node" => {
                let key_s = self.eval_to_str(&pos[0].0, line)?;
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let node_pos = match named.get("pos") {
                    Some((pv, _)) => Some(val_to_vis_pt(pv, line)?),
                    None => None,
                };
                let target_flag = bool_kw("target", false)?;
                let once = bool_kw("once", false)?;
                let payload_bytes = key_s.len() + label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Node {
                            key: key_s,
                            label: non_empty(&label_s),
                            pos: node_pos,
                            target: opt_true(target_flag),
                        },
                    )
            }
            "edge" => {
                let us = self.eval_to_str(&pos[0].0, line)?;
                let vs = self.eval_to_str(&pos[1].0, line)?;
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let directed = opt_bool_kw("directed")?;
                let dashed = bool_kw("dashed", false)?;
                let curve = opt_f64_kw("curve")?.filter(|&c| c != 0.0);
                let group_s = str_kw("group", "")?;
                let once = bool_kw("once", false)?;
                let payload_bytes = us.len() + vs.len() + label_s.len() + 32;
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Edge {
                            u: us,
                            v: vs,
                            label: non_empty(&label_s),
                            directed,
                            dashed: opt_true(dashed),
                            curve,
                        },
                    )
            }
            "chart" => {
                let kind_s = str_kw("kind", "bar")?;
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let once = bool_kw("once", false)?;
                let arg_ty = self.effective_type(pos[0].1);
                let is_labeled = matches!(
                    &arg_ty,
                    Type::List(elem) if matches!(elem.as_ref(), Type::Tuple(ts) if ts.len() == 2)
                );
                let Value::List(xs) = &pos[0].0 else {
                    return Err(EvalError::runtime(line, "vis.chart ожидает список"));
                };
                let min_bytes = xs.len().saturating_mul(if is_labeled { 32 } else { 8 });
                if min_bytes.saturating_add(label_s.len()) > MAX_VIS_BYTES {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                }
                let mut values = Vec::with_capacity(xs.len());
                let mut labels = is_labeled.then(|| Vec::with_capacity(xs.len()));
                let mut payload_bytes = label_s.len();
                for item in xs.iter() {
                    self.tick()?;
                    if let Some(ref mut lbl_vec) = labels {
                        let Value::Tuple(pair) = item else {
                            continue;
                        };
                        let ls = self.eval_to_str(&pair[0], line)?;
                        payload_bytes = payload_bytes.saturating_add(ls.len() + 32);
                        if payload_bytes > MAX_VIS_BYTES {
                            self.vis
                                .get_or_insert_with(VisCollector::default)
                                .mark_truncated();
                            return Ok(Value::Unit);
                        }
                        lbl_vec.push(ls);
                        values.push(sanitize_f64(pair[1].as_float(line)?));
                    } else {
                        payload_bytes = payload_bytes.saturating_add(8);
                        values.push(sanitize_f64(item.as_float(line)?));
                    }
                }
                let chart_kind = normalize_chart_kind(&kind_s).to_string();
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Chart {
                            chart_kind,
                            values,
                            labels,
                            label: non_empty(&label_s),
                        },
                    )
            }
            "intervals" => {
                let label_s = str_kw("label", "")?;
                let color_s = str_kw("color", "")?;
                let group_s = str_kw("group", "")?;
                let track = opt_int_kw("track")?.unwrap_or(0);
                let once = bool_kw("once", false)?;
                let Value::List(xs) = &pos[0].0 else {
                    return Err(EvalError::runtime(
                        line,
                        "vis.intervals ожидает список пар (lo, hi)",
                    ));
                };
                let payload_bytes = xs.len().saturating_mul(16).saturating_add(label_s.len());
                if payload_bytes > MAX_VIS_BYTES {
                    self.vis
                        .get_or_insert_with(VisCollector::default)
                        .mark_truncated();
                    return Ok(Value::Unit);
                }
                self.tick_n((xs.len() / 256) as u32)?;
                let mut spans = Vec::with_capacity(xs.len());
                for item in xs.iter() {
                    let [a, b] = val_to_vis_pt(item, line)?;
                    spans.push([a.min(b), a.max(b)]);
                }
                self.vis
                    .get_or_insert_with(VisCollector::default)
                    .push_item(
                        target,
                        section,
                        BaseOpts {
                            bg: false,
                            once,
                            id: "",
                            group: &group_s,
                            color: &color_s,
                        },
                        payload_bytes,
                        false,
                        VisItemKind::Intervals {
                            spans,
                            track,
                            label: non_empty(&label_s),
                        },
                    )
            }
            other => {
                return Err(EvalError::runtime(
                    line,
                    format!("неизвестная операция визуализации «{other}»"),
                ));
            }
        };

        if added > 0 {
            self.reserve_bytes(added, op, line)?;
        }
        Ok(Value::Unit)
    }

    fn extract_vis_coords_seq(&mut self, seq: &Value, line: u32) -> EvalResult<Option<Vec<f64>>> {
        match seq {
            Value::List(xs) => {
                if xs.len().saturating_mul(16) > crate::vis::MAX_VIS_BYTES {
                    return Ok(None);
                }
                self.tick_n((xs.len() / 256) as u32)?;
                let mut coords = Vec::with_capacity(xs.len() * 2);
                for item in xs.iter() {
                    let [x, y] = val_to_vis_pt(item, line)?;
                    coords.push(x);
                    coords.push(y);
                }
                Ok(Some(coords))
            }
            Value::Set(set) => {
                if set.len().saturating_mul(16) > crate::vis::MAX_VIS_BYTES {
                    return Ok(None);
                }
                self.tick_n((set.len() / 256) as u32)?;
                let mut coords = Vec::with_capacity(set.len() * 2);
                for item in set.iter() {
                    let [x, y] = val_to_vis_pt(&item.0, line)?;
                    coords.push(x);
                    coords.push(y);
                }
                Ok(Some(coords))
            }
            _ => Err(EvalError::runtime(
                line,
                "ожидался список или множество 2D-точек",
            )),
        }
    }
}

#[inline]
fn val_to_vis_pt(val: &Value, line: u32) -> EvalResult<[f64; 2]> {
    match val {
        Value::Tuple(items) if items.len() == 2 => Ok([
            crate::vis::sanitize_f64(items[0].as_float(line)?),
            crate::vis::sanitize_f64(items[1].as_float(line)?),
        ]),
        _ => Err(EvalError::runtime(line, "ожидалась 2D-точка (x, y)")),
    }
}

// ---------------------------------------------------------------------------
// Place step traversal & direct mutating method helpers
// ---------------------------------------------------------------------------

fn traverse_steps_mut<'v>(
    mut cur: &'v mut Value,
    steps: &[PlaceStep],
) -> EvalResult<&'v mut Value> {
    for step in steps {
        match step {
            PlaceStep::Unwrap(line) => {
                if matches!(cur, Value::Null) {
                    return Err(EvalError::runtime(*line, "разыменование null через «!»"));
                }
            }
            PlaceStep::Index(idx_val, line) => match cur {
                Value::List(rc) => {
                    let pos = stdlib::usize_at(rc.len(), idx_val.as_int(*line)?, *line)?;
                    cur = &mut Rc::make_mut(rc)[pos];
                }
                Value::Dict(rc) => {
                    let key = OrdValue(idx_val.clone());
                    if !rc.contains_key(&key) {
                        return Err(EvalError::runtime(
                            *line,
                            format!("в словаре нет ключа {}", idx_val.to_debug_key()),
                        ));
                    }
                    cur = Rc::make_mut(rc)
                        .get_mut(&key)
                        .expect("checked contains_key");
                }
                _ => {
                    return Err(EvalError::runtime(
                        *line,
                        "невозможно индексировать для записи",
                    ));
                }
            },
            PlaceStep::Attr(field, line, _) => match cur {
                Value::Struct(rc) => {
                    let sv = Rc::make_mut(rc);
                    if crate::value::has_any_live_stateful_closure() {
                        sv.may_have_stateful_closure = true;
                    }
                    cur = sv
                        .fields
                        .iter_mut()
                        .find(|(k, _)| k == field)
                        .map(|(_, v)| v)
                        .ok_or_else(|| {
                            EvalError::runtime(*line, format!("неизвестное поле «{field}»"))
                        })?;
                }
                _ => {
                    return Err(EvalError::runtime(
                        *line,
                        format!("поле «{field}» недоступно для записи"),
                    ));
                }
            },
        }
    }
    Ok(cur)
}

fn parse_sort_opts(
    named: &HashMap<String, Value>,
    allow_first: bool,
    line: u32,
) -> EvalResult<SortOpts> {
    let key_fn = named
        .get("key")
        .cloned()
        .map(|v| expect_closure(v, line))
        .transpose()?;
    let reverse = named
        .get("reverse")
        .map(|v| v.as_bool(line))
        .transpose()?
        .unwrap_or(false);
    let first_n = if allow_first {
        named.get("first").map(|v| v.as_int(line)).transpose()?
    } else {
        None
    };
    Ok(SortOpts {
        key_fn,
        reverse,
        first_n,
    })
}

fn apply_mut_method_direct(
    val: &mut Value,
    name: &str,
    pos: Vec<Value>,
    named: HashMap<String, Value>,
    line: u32,
    added_bytes: &mut usize,
) -> EvalResult<Value> {
    if matches!(name, "rotate!" | "roll!") {
        let dir = named
            .get("dir")
            .map(|v| v.as_int(line))
            .transpose()?
            .unwrap_or(stdlib::DIR_LEFT);
        let k = pos[0].as_int(line)?;
        return stdlib::rotate_val_in_place(val, k, dir, line);
    }
    if matches!(name, "rotate_to!" | "roll_to!") {
        let dir = named
            .get("dir")
            .map(|v| v.as_int(line))
            .transpose()?
            .unwrap_or(stdlib::DIR_LEFT);
        return stdlib::rotate_to_val_in_place(val, &pos[0], dir, line);
    }

    match (val, name) {
        (Value::Bytes(rc), "push" | "append") => {
            let new_bytes = rc.len().saturating_add(1);
            check_single_alloc(new_bytes, name, line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                1
            } else {
                new_bytes
            };
            let byte = match &pos[0] {
                Value::SizedInt(s) => s.to_i128_lossy() as u8,
                Value::Int(n) => *n as u8,
                other => other.as_int(line)? as u8,
            };
            Rc::make_mut(rc).push(byte);
            Ok(Value::Unit)
        }
        (Value::Bytes(rc), "clear") => {
            Rc::make_mut(rc).clear();
            Ok(Value::Unit)
        }
        (Value::List(rc), "append") => {
            let new_bytes = rc
                .len()
                .checked_add(1)
                .and_then(|n| n.checked_mul(size_of::<Value>()))
                .unwrap_or(usize::MAX);
            check_single_alloc(new_bytes, "append", line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                size_of::<Value>()
            } else {
                new_bytes
            };
            Rc::make_mut(rc).push(pos.into_iter().next().unwrap().fork_if_shared());
            Ok(Value::Unit)
        }
        (Value::List(rc), "extend") => {
            let arg_val = pos.into_iter().next().unwrap();
            let other = expect_seq_cow(&arg_val, line)?;
            let new_len = rc.len().saturating_add(other.len());
            let new_bytes = new_len.saturating_mul(size_of::<Value>());
            check_single_alloc(new_bytes, "extend", line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                other.len().saturating_mul(size_of::<Value>())
            } else {
                new_bytes
            };
            Rc::make_mut(rc).extend(other.iter().cloned().map(Value::fork_if_shared));
            Ok(Value::Unit)
        }
        (Value::List(rc), "pop") => {
            if pos.is_empty() {
                if rc.is_empty() {
                    return Err(EvalError::runtime(line, "pop от пустого списка"));
                }
                Ok(Rc::make_mut(rc).pop().expect("non-empty"))
            } else {
                let idx = stdlib::usize_at(rc.len(), pos[0].as_int(line)?, line)?;
                Ok(Rc::make_mut(rc).remove(idx))
            }
        }
        (Value::List(rc), "insert") => {
            let idx = stdlib::insert_pos(rc.len(), pos[0].as_int(line)?, line)?;
            let new_bytes = rc
                .len()
                .checked_add(1)
                .and_then(|n| n.checked_mul(size_of::<Value>()))
                .unwrap_or(usize::MAX);
            check_single_alloc(new_bytes, "insert", line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                size_of::<Value>()
            } else {
                new_bytes
            };
            Rc::make_mut(rc).insert(idx, pos[1].clone().fork_if_shared());
            Ok(Value::Unit)
        }
        (Value::List(rc), "remove") => {
            let idx = rc
                .iter()
                .position(|x| x.aoc_eq(&pos[0]))
                .ok_or_else(|| EvalError::runtime(line, "remove: значения в списке нет"))?;
            Rc::make_mut(rc).remove(idx);
            Ok(Value::Unit)
        }
        (Value::List(rc), "reverse") => {
            if rc.len() > 1 {
                Rc::make_mut(rc).reverse();
            }
            Ok(Value::Unit)
        }
        (Value::Dict(rc), "pop") => {
            let key = OrdValue(pos[0].clone());
            if !rc.contains_key(&key) {
                return Err(EvalError::runtime(line, "pop: ключа нет в словаре"));
            }
            Ok(Rc::make_mut(rc).remove(&key).expect("checked contains_key"))
        }
        (Value::Dict(rc), "update") => {
            let Value::Dict(other) = pos.into_iter().next().unwrap() else {
                return Err(EvalError::runtime(line, "update требует словарь"));
            };
            let new_len = rc.len().saturating_add(other.len());
            let new_bytes = new_len.saturating_mul(BTREE_MAP_ENTRY_BYTES);
            check_single_alloc(new_bytes, "update", line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                other.len().saturating_mul(BTREE_MAP_ENTRY_BYTES)
            } else {
                new_bytes
            };
            Rc::make_mut(rc).extend(
                other
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone().fork_if_shared())),
            );
            Ok(Value::Unit)
        }
        (Value::Set(rc), "add") => {
            let item = OrdValue(pos.into_iter().next().unwrap());
            if !rc.contains(&item) {
                let new_bytes = rc
                    .len()
                    .saturating_add(1)
                    .saturating_mul(BTREE_SET_ENTRY_BYTES);
                check_single_alloc(new_bytes, "add", line)?;
                *added_bytes = if Rc::strong_count(rc) == 1 {
                    BTREE_SET_ENTRY_BYTES
                } else {
                    new_bytes
                };
                Rc::make_mut(rc).insert(item);
            }
            Ok(Value::Unit)
        }
        (Value::Set(rc), "discard") => {
            let item = OrdValue(pos.into_iter().next().unwrap());
            if rc.contains(&item) {
                Rc::make_mut(rc).remove(&item);
            }
            Ok(Value::Unit)
        }
        (Value::Set(rc), "remove") => {
            let item = OrdValue(pos.into_iter().next().unwrap());
            if !rc.contains(&item) {
                return Err(EvalError::runtime(line, "remove: значения в множестве нет"));
            }
            Rc::make_mut(rc).remove(&item);
            Ok(Value::Unit)
        }
        (Value::Set(rc), "extend") => {
            let arg_val = pos.into_iter().next().unwrap();
            let other = expect_seq_cow(&arg_val, line)?;
            let new_len = rc.len().saturating_add(other.len());
            let new_bytes = new_len.saturating_mul(BTREE_SET_ENTRY_BYTES);
            check_single_alloc(new_bytes, "extend", line)?;
            *added_bytes = if Rc::strong_count(rc) == 1 {
                other.len().saturating_mul(BTREE_SET_ENTRY_BYTES)
            } else {
                new_bytes
            };
            Rc::make_mut(rc).extend(other.iter().cloned().map(OrdValue));
            Ok(Value::Unit)
        }
        _ => Err(EvalError::runtime(
            line,
            format!("метод «{name}» не поддерживается для этого типа"),
        )),
    }
}

// ---------------------------------------------------------------------------
// Pattern name collectors (for stored lambda free-variable analysis)
// ---------------------------------------------------------------------------

fn collect_pattern_names(pat: &Pattern, bound: &mut Vec<String>) {
    match pat {
        Pattern::Wild => {}
        Pattern::Name(name) => {
            if name != "_" && !bound.contains(name) {
                bound.push(name.clone());
            }
        }
        Pattern::Tuple { parts, .. } => {
            for p in parts {
                collect_pattern_names(p, bound);
            }
        }
    }
}

fn as_checked_usize(v: &Value, line: u32) -> EvalResult<Option<usize>> {
    match v {
        Value::Int(n) => Ok(usize::try_from(*n).ok()),
        Value::SizedInt(s) => Ok(match s.as_ref() {
            SizedIntVal::Signed(_, x) => usize::try_from(*x).ok(),
            SizedIntVal::Unsigned(_, x) => usize::try_from(*x).ok(),
        }),
        _ => Err(EvalError::runtime(line, "ожидался целочисленный индекс")),
    }
}

fn collect_match_pat_names(
    pat: &MatchPat,
    arm_vars: Option<&HashMap<String, String>>,
    bound: &mut Vec<String>,
) {
    match pat {
        MatchPat::Name(name) => {
            if name != "_" && arm_vars.is_none_or(|v| v.contains_key(name)) && !bound.contains(name)
            {
                bound.push(name.clone());
            }
        }
        MatchPat::Tuple(pats) | MatchPat::Or(pats) => {
            for p in pats {
                collect_match_pat_names(p, arm_vars, bound);
            }
        }
        MatchPat::List { prefix, rest } => {
            for p in prefix {
                collect_match_pat_names(p, arm_vars, bound);
            }
            if let Some(r) = rest {
                collect_match_pat_names(r, arm_vars, bound);
            }
        }
        MatchPat::Parse { inner: Some(p), .. } => {
            collect_match_pat_names(p, arm_vars, bound);
        }
        MatchPat::Variant { args, .. } => {
            for p in args {
                collect_match_pat_names(p, arm_vars, bound);
            }
        }
        MatchPat::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_match_pat_names(p, arm_vars, bound);
            }
        }
        MatchPat::Wild
        | MatchPat::Null
        | MatchPat::Int(_)
        | MatchPat::Float(_)
        | MatchPat::Bool(_)
        | MatchPat::Str(_)
        | MatchPat::Range { .. }
        | MatchPat::Parse { inner: None, .. } => {}
    }
}

// ---------------------------------------------------------------------------
// Iteration, pattern binding, and small value helpers
// ---------------------------------------------------------------------------

enum IterItem {
    Elem(Value),
    DictEntry { key: Value, value: Option<Value> },
}

impl Evaluator<'_> {
    fn collect_iter_items(&mut self, iter_val: Value, line: u32) -> EvalResult<Vec<IterItem>> {
        match iter_val {
            Value::List(rc) => {
                self.reserve_bytes(
                    rc.len().saturating_mul(size_of::<IterItem>()),
                    "for List",
                    line,
                )?;
                if Rc::strong_count(&rc) == 1 {
                    Ok(Rc::unwrap_or_clone(rc)
                        .into_iter()
                        .map(|v| IterItem::Elem(v.fork_if_shared()))
                        .collect())
                } else {
                    Ok(rc
                        .iter()
                        .map(|v| IterItem::Elem(v.clone().fork_if_shared()))
                        .collect())
                }
            }
            Value::Str(s) => {
                let n = s.chars().count();
                self.reserve_bytes(n.saturating_mul(size_of::<IterItem>()), "for Str", line)?;
                Ok(s.chars().map(|c| IterItem::Elem(Value::Char(c))).collect())
            }
            Value::Bytes(bs) => {
                self.reserve_bytes(
                    bs.len().saturating_mul(size_of::<IterItem>()),
                    "for Bytes",
                    line,
                )?;
                Ok(bs
                    .iter()
                    .map(|b| {
                        IterItem::Elem(Value::sized_int(SizedIntVal::Unsigned(
                            SizedIntKind::U8,
                            u128::from(*b),
                        )))
                    })
                    .collect())
            }
            Value::Set(rc) => {
                self.reserve_bytes(
                    rc.len().saturating_mul(size_of::<IterItem>()),
                    "for Set",
                    line,
                )?;
                Ok(rc
                    .iter()
                    .map(|o| IterItem::Elem(o.0.clone().fork_if_shared()))
                    .collect())
            }
            Value::Dict(rc) => {
                self.reserve_bytes(
                    rc.len().saturating_mul(size_of::<IterItem>()),
                    "for Dict",
                    line,
                )?;
                Ok(rc
                    .iter()
                    .map(|(k, v)| IterItem::DictEntry {
                        key: k.0.clone().fork_if_shared(),
                        value: Some(v.clone().fork_if_shared()),
                    })
                    .collect())
            }
            Value::Grid(g) => {
                let bytes = g
                    .w
                    .saturating_mul(g.h)
                    .saturating_mul(size_of::<IterItem>().saturating_add(3 * size_of::<Value>()));
                check_single_alloc(bytes, "for Grid", line)?;
                self.reserve_bytes(bytes, "for Grid", line)?;
                Ok(g.positions()
                    .into_iter()
                    .map(|(x, y)| IterItem::Elem(pair_val(x, y)))
                    .collect())
            }
            Value::Bits(b) => {
                let n = b.count_usize();
                self.reserve_bytes(
                    n.saturating_mul(size_of::<i64>() + size_of::<IterItem>()),
                    "for Bits",
                    line,
                )?;
                let mut out = Vec::with_capacity(n);
                for (wi, &word_init) in b.words().iter().enumerate() {
                    let mut word = word_init;
                    let base = (wi << 6) as i64;
                    while word != 0 {
                        out.push(IterItem::Elem(Value::Int(
                            base + i64::from(word.trailing_zeros()),
                        )));
                        word &= word - 1;
                    }
                }
                Ok(out)
            }
            Value::Geom(g) => match g.as_ref() {
                GeomValue::Box2(r) => {
                    let pts = r.positions_checked(line)?;
                    self.reserve_bytes(
                        pts.len().saturating_mul(
                            size_of::<IterItem>().saturating_add(3 * size_of::<Value>()),
                        ),
                        "for Box2",
                        line,
                    )?;
                    Ok(pts
                        .into_iter()
                        .map(|(x, y)| IterItem::Elem(pair_val(x, y)))
                        .collect())
                }
                _ => Err(EvalError::runtime(
                    line,
                    "значение нельзя перебирать в цикле",
                )),
            },
            _ => Err(EvalError::runtime(
                line,
                "значение нельзя перебирать в цикле",
            )),
        }
    }
}

fn bind_simple_pattern(
    pattern: &Pattern,
    val: Value,
    scope: &mut HashMap<String, Value>,
    line: u32,
) -> EvalResult<()> {
    match pattern {
        Pattern::Wild => Ok(()),
        Pattern::Name(name) => {
            if name != "_" {
                scope.insert(name.clone(), val.fork_if_shared());
            }
            Ok(())
        }
        Pattern::Tuple { parts, .. } => match val {
            Value::Tuple(vs) if vs.len() == parts.len() => {
                for (p, v) in parts.iter().zip(vs.iter()) {
                    bind_simple_pattern(p, v.clone().fork_if_shared(), scope, line)?;
                }
                Ok(())
            }
            Value::List(vs) => {
                if vs.len() != parts.len() {
                    return Err(EvalError::runtime(
                        line,
                        format!(
                            "список нельзя разобрать на {} части: в нём {}",
                            parts.len(),
                            vs.len()
                        ),
                    ));
                }
                for (p, v) in parts.iter().zip(vs.iter()) {
                    bind_simple_pattern(p, v.clone().fork_if_shared(), scope, line)?;
                }
                Ok(())
            }
            _ => Err(EvalError::runtime(line, "значение нельзя распаковать")),
        },
    }
}

fn bind_loop_pattern(
    pattern: &Pattern,
    elem_ty: &Type,
    iter_is_bytes_or_slice: bool,
    index: i64,
    item: IterItem,
    scope: &mut HashMap<String, Value>,
    line: u32,
) -> EvalResult<()> {
    match item {
        IterItem::DictEntry { key, value } => match pattern {
            Pattern::Wild => Ok(()),
            Pattern::Name(name) => {
                if name != "_" {
                    scope.insert(name.clone(), key.fork_if_shared());
                }
                Ok(())
            }
            Pattern::Tuple { parts, paren } => {
                let plain = parts
                    .iter()
                    .all(|p| matches!(p, Pattern::Name(_) | Pattern::Wild));
                let entry_val = || -> EvalResult<Value> {
                    let v = value.clone().ok_or_else(|| {
                        EvalError::runtime(
                            line,
                            format!("в словаре нет ключа {}", key.to_debug_key()),
                        )
                    })?;
                    Ok(Value::tuple(vec![
                        key.clone().fork_if_shared(),
                        v.fork_if_shared(),
                    ]))
                };
                if parts.len() == 2 && (plain || *paren) {
                    let kv = entry_val()?;
                    bind_simple_pattern(pattern, kv, scope, line)
                } else if !*paren && parts.len() == 2 {
                    bind_simple_pattern(&parts[0], Value::Int(index), scope, line)?;
                    let kv = entry_val()?;
                    bind_simple_pattern(&parts[1], kv, scope, line)
                } else {
                    let kv = entry_val()?;
                    bind_simple_pattern(pattern, kv, scope, line)
                }
            }
        },
        IterItem::Elem(elem) => bind_elem_pattern(
            pattern,
            elem_ty,
            iter_is_bytes_or_slice,
            index,
            elem,
            scope,
            line,
        ),
    }
}

fn bind_elem_pattern(
    pattern: &Pattern,
    elem_ty: &Type,
    iter_is_bytes_or_slice: bool,
    index: i64,
    elem: Value,
    scope: &mut HashMap<String, Value>,
    line: u32,
) -> EvalResult<()> {
    match pattern {
        Pattern::Wild => Ok(()),
        Pattern::Name(name) => {
            if name != "_" {
                scope.insert(name.clone(), elem.fork_if_shared());
            }
            Ok(())
        }
        Pattern::Tuple { parts, paren } => {
            let tuple_items = match elem_ty {
                Type::Tuple(ts) => Some(ts),
                _ => None,
            };
            let plain = parts
                .iter()
                .all(|p| matches!(p, Pattern::Name(_) | Pattern::Wild));
            let destructure_tuple = tuple_items
                .is_some_and(|ts| ts.len() == parts.len() && (plain || *paren || parts.len() != 2));
            if destructure_tuple {
                let Value::Tuple(vs) = elem else {
                    return Err(EvalError::runtime(line, "ожидался кортеж"));
                };
                let ts = tuple_items.unwrap();
                for ((p, t), v) in parts.iter().zip(ts).zip(vs.iter()) {
                    bind_elem_pattern(p, t, false, index, v.clone().fork_if_shared(), scope, line)?;
                }
                Ok(())
            } else if matches!(elem_ty, Type::List(_)) && !*paren && parts.len() != 2 && plain {
                bind_simple_pattern(pattern, elem, scope, line)
            } else if iter_is_bytes_or_slice && parts.len() == 2 {
                let idx_val =
                    Value::sized_int(SizedIntVal::Unsigned(SizedIntKind::Usize, index as u128));
                bind_simple_pattern(&parts[0], idx_val, scope, line)?;
                bind_elem_pattern(&parts[1], elem_ty, false, index, elem, scope, line)
            } else if !*paren && parts.len() == 2 {
                bind_simple_pattern(&parts[0], Value::Int(index), scope, line)?;
                bind_elem_pattern(&parts[1], elem_ty, false, index, elem, scope, line)
            } else {
                bind_simple_pattern(pattern, elem, scope, line)
            }
        }
    }
}

fn type_to_sized_int_kind(ty: &Type) -> Option<SizedIntKind> {
    match ty {
        Type::I8 => Some(SizedIntKind::I8),
        Type::I16 => Some(SizedIntKind::I16),
        Type::I32 => Some(SizedIntKind::I32),
        Type::I128 => Some(SizedIntKind::I128),
        Type::Isize => Some(SizedIntKind::Isize),
        Type::U8 => Some(SizedIntKind::U8),
        Type::U16 => Some(SizedIntKind::U16),
        Type::U32 => Some(SizedIntKind::U32),
        Type::U64 => Some(SizedIntKind::U64),
        Type::U128 => Some(SizedIntKind::U128),
        Type::Usize => Some(SizedIntKind::Usize),
        _ => None,
    }
}

fn math_result(result: aoclang_core::math::ResultValue) -> Value {
    use aoclang_core::math::ResultValue;
    match result {
        ResultValue::Number(v) => Value::Float(v),
        ResultValue::Predicate(v) => Value::Bool(v),
    }
}

fn builtin_const(name: &str) -> Option<Value> {
    match name {
        "NORTH" => Some(pair_val(0, -1)),
        "EAST" => Some(pair_val(1, 0)),
        "SOUTH" => Some(pair_val(0, 1)),
        "WEST" => Some(pair_val(-1, 0)),
        "DIRS4" => Some(Value::list(
            DIRS4.iter().map(|&(x, y)| pair_val(x, y)).collect(),
        )),
        "DIRS8" => Some(Value::list(
            DIRS8.iter().map(|&(x, y)| pair_val(x, y)).collect(),
        )),
        "LEFT" | "FORWARD" => Some(Value::Int(stdlib::DIR_LEFT)),
        "RIGHT" | "BACK" => Some(Value::Int(stdlib::DIR_RIGHT)),
        _ => None,
    }
}

fn expect_list_ref(v: &Value, line: u32) -> EvalResult<&[Value]> {
    match v {
        Value::List(xs) => Ok(xs.as_slice()),
        _ => Err(EvalError::runtime(line, "ожидался список")),
    }
}

struct LoopRange {
    start: i64,
    stop: i64,
    step: i64,
    inclusive: bool,
    chars: bool,
}
// A dense index counts Unicode scalar values, not UTF-8 bytes or UTF-16 code units.
fn ordinal(value: &Value, line: u32) -> EvalResult<i64> {
    if let Value::Char(c) = value {
        let code = i64::from(*c as u32);
        Ok(if code >= 0xe000 { code - 0x800 } else { code })
    } else {
        value.as_int(line)
    }
}
fn range_item(index: i64, chars: bool) -> Value {
    if chars {
        let n = index as u32;
        Value::Char(
            char::from_u32(if n >= 0xd800 { n + 0x800 } else { n })
                .expect("valid Unicode scalar bounds"),
        )
    } else {
        Value::Int(index)
    }
}
fn in_step_range(x: i64, start: i64, stop: i64, step: i64, inclusive: bool) -> bool {
    if step == 1 {
        return stdlib::in_range(x, start, stop, inclusive);
    }
    let x = i128::from(x);
    let a = i128::from(start);
    let b = i128::from(stop);
    let s = i128::from(step);
    if s > 0 {
        let in_bounds = if inclusive {
            x >= a && x <= b
        } else {
            x >= a && x < b
        };
        in_bounds && (x - a) % s == 0
    } else {
        let in_bounds = if inclusive {
            x <= a && x >= b
        } else {
            x <= a && x > b
        };
        in_bounds && (a - x) % (-s) == 0
    }
}

fn expect_list_rc(v: Value, line: u32) -> EvalResult<Rc<Vec<Value>>> {
    match v {
        Value::List(xs) => Ok(xs),
        _ => Err(EvalError::runtime(line, "ожидался список")),
    }
}

fn expect_seq_cow<'v>(v: &'v Value, line: u32) -> EvalResult<std::borrow::Cow<'v, [Value]>> {
    match v {
        Value::List(xs) => Ok(std::borrow::Cow::Borrowed(xs.as_slice())),
        Value::Set(s) => Ok(std::borrow::Cow::Owned(
            s.iter().map(|o| o.0.clone()).collect(),
        )),
        _ => Err(EvalError::runtime(line, "ожидался список или множество")),
    }
}

fn expect_seq_rc(v: Value, line: u32) -> EvalResult<Rc<Vec<Value>>> {
    match v {
        Value::List(xs) => Ok(xs),
        Value::Set(s) => Ok(Rc::new(s.iter().map(|o| o.0.clone()).collect())),
        _ => Err(EvalError::runtime(line, "ожидался список или множество")),
    }
}

fn expect_closure(v: Value, line: u32) -> EvalResult<Rc<Closure>> {
    match v {
        Value::Closure(cl) => Ok(cl),
        _ => Err(EvalError::runtime(line, "ожидалась функция")),
    }
}

fn expect_pairs_i64(v: &Value, line: u32) -> EvalResult<Vec<(i64, i64)>> {
    let xs = expect_seq_cow(v, line)?;
    xs.iter().map(|item| item.as_pair_i64(line)).collect()
}

fn expect_weighted_edge(v: &Value, line: u32) -> EvalResult<(Value, i64)> {
    match v {
        Value::Tuple(items) if items.len() == 2 => Ok((items[0].clone(), items[1].as_int(line)?)),
        _ => Err(EvalError::runtime(line, "ожидалась пара (вершина, вес)")),
    }
}

fn list_rle(xs: &[Value]) -> Vec<Value> {
    let mut out: Vec<(Value, i64)> = Vec::new();
    for x in xs {
        if let Some((last, count)) = out.last_mut()
            && last.aoc_eq(x)
        {
            *count += 1;
        } else {
            out.push((x.clone(), 1));
        }
    }
    out.into_iter()
        .map(|(v, c)| Value::tuple(vec![v, Value::Int(c)]))
        .collect()
}

/// Keep the declared low bits on each write, sign-extending signed fields on readback.
fn narrow_bitfield(value: &mut Value, bits: u8) {
    let shift = 128 - u32::from(bits);
    match value {
        Value::Int(n) => *n = ((i128::from(*n) << shift) >> shift) as i64,
        Value::SizedInt(v) => match Rc::make_mut(v) {
            SizedIntVal::Signed(_, n) => *n = (*n << shift) >> shift,
            SizedIntVal::Unsigned(_, n) => *n = (*n << shift) >> shift,
        },
        _ => {}
    }
}

fn reorder_evaluated_fields(
    mut evaluated: Vec<(String, Value)>,
    decl_order: Option<&[String]>,
) -> Vec<(String, Value)> {
    let Some(order) = decl_order else {
        return evaluated;
    };
    let mut ordered = Vec::with_capacity(evaluated.len());
    for expected in order {
        if let Some(pos) = evaluated.iter().position(|(k, _)| k == expected) {
            ordered.push(evaluated.remove(pos));
        }
    }
    ordered.extend(evaluated);
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoclang_core::{CompileOptions, CompileProfile, infer, lexer, module_graph, parser};

    fn rewrite_lambda_body_with_try(stmt: &mut Stmt) -> bool {
        fn visit_expr(e: &mut Expr) -> bool {
            match &mut e.kind {
                ExprKind::Lambda { body, .. } => {
                    let line = body.line;
                    let col = body.col;
                    let inner = (**body).clone();
                    let try_expr = Expr {
                        id: 900_001,
                        line,
                        col,
                        kind: ExprKind::Try(Box::new(inner)),
                    };
                    let one_expr = Expr {
                        id: 900_002,
                        line,
                        col,
                        kind: ExprKind::Int { neg: false, mag: 1 },
                    };
                    let add_expr = Expr {
                        id: 900_003,
                        line,
                        col,
                        kind: ExprKind::Binary {
                            op: BinOp::Add,
                            lhs: Box::new(try_expr),
                            rhs: Box::new(one_expr),
                        },
                    };
                    let ok_fn = Expr {
                        id: 900_004,
                        line,
                        col,
                        kind: ExprKind::Name("Ok".to_string()),
                    };
                    **body = Expr {
                        id: 900_005,
                        line,
                        col,
                        kind: ExprKind::Call {
                            func: Box::new(ok_fn),
                            args: vec![Arg {
                                name: None,
                                value: add_expr,
                            }],
                        },
                    };
                    true
                }
                ExprKind::Method { recv, args, .. } => {
                    if visit_expr(recv) {
                        return true;
                    }
                    args.iter_mut().any(|a| visit_expr(&mut a.value))
                }
                ExprKind::Call { func, args } => {
                    if visit_expr(func) {
                        return true;
                    }
                    args.iter_mut().any(|a| visit_expr(&mut a.value))
                }
                _ => false,
            }
        }
        match &mut stmt.kind {
            StmtKind::Assign { value, .. } | StmtKind::TypedAssign { value, .. } => {
                visit_expr(value)
            }
            StmtKind::Expr(e) => visit_expr(e),
            _ => false,
        }
    }

    #[test]
    fn call_closure_catches_return_signal_from_try_cleanly() {
        let src = r#"
fn parse_pos(n: int) -> Result<int, str>:
    if n < 0:
        return Err("neg")
    return Ok(n * 2)

fn main():
    let items = [3, -1, 4]
    let mapped = items.map(n => parse_pos(n))
    print(mapped)
"#;
        let opts = CompileOptions::for_profile(CompileProfile::Core);
        let tokens = lexer::lex_with_profile(src, opts.profile).unwrap();
        let mut program = parser::parse_with_profile(&tokens, opts.profile).unwrap();
        let graph =
            module_graph::load_module_graph_with_options(&mut program, &opts, None).unwrap();
        let analysis = infer::analyze_with_options(&program, &opts, &graph).unwrap();

        let mut patched = false;
        for item in &mut program.items {
            if let TopItem::Fn { stmt, .. } = item
                && let StmtKind::FnDef { name, body, .. } = &mut stmt.kind
                && name == "main"
            {
                for s in body {
                    if rewrite_lambda_body_with_try(s) {
                        patched = true;
                        break;
                    }
                }
            }
        }
        assert!(patched, "expected lambda inside main()");

        let outcome = Evaluator::execute_project_with_overflow(
            &program,
            &graph.modules,
            &analysis,
            "main",
            0,
            "",
            None,
            100_000,
            opts.overflow,
            None,
            HashSet::new(),
            || 0.0,
        );
        assert!(
            outcome.runtime_error.is_none(),
            "unexpected runtime error: {:?}",
            outcome.runtime_error
        );
        assert_eq!(
            outcome.part1.as_ref().map(|p| p.output.as_str()),
            Some("[Ok(7), Err(\"neg\"), Ok(9)]\n")
        );
    }
}
