//! Граф локальных модулей (`import ./foo`, `import ../shared`): разрешение путей на диске,
//! проверка ацикличности (DFS) и вычисление относительных путей для `include_bytes!`.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::ast::{
    Expr, ExprKind, ImportDecl, ImportRoot, Program, Stmt, StmtKind, TopItem, WhenCond,
};
use crate::diag::CompileError;
use crate::{CompileOptions, CompileProfile, EntryMode, lexer, parser};

#[derive(Clone, Debug)]
pub struct ResolvedLocalImport {
    pub decl_index: usize,
    pub target_module_id: usize,
}

#[derive(Clone, Debug)]
pub struct LoadedModule {
    pub id: usize,
    pub path: PathBuf,
    pub rust_ident: String,
    pub profile: CompileProfile,
    pub program: Program,
    pub local_imports: Vec<ResolvedLocalImport>,
}

#[derive(Clone, Debug, Default)]
pub struct ModuleGraph {
    /// Загруженные импортированные модули в топологическом порядке (зависимости раньше зависимых).
    /// Корневой (entry) файл в этот список не входит — его `Program` уже у вызывающей стороны.
    pub modules: Vec<LoadedModule>,
    /// Локальные импорты корневого файла: `(индекс ImportDecl, module_id)`.
    pub root_imports: HashMap<usize, usize>,
    /// Все локальные `.aoc`-файлы, от которых зависит компиляция (для `include_bytes!` и `rerun-if-changed`).
    pub tracked_files: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Visited,
}

pub fn module_profile_for_importer(importer_profile: CompileProfile) -> CompileProfile {
    match importer_profile {
        CompileProfile::NoStd => CompileProfile::NoStd,
        CompileProfile::Core | CompileProfile::Aoc => CompileProfile::Core,
    }
}

pub fn load_module_graph(
    root_program: &Program,
    root_profile: CompileProfile,
    entry_file: Option<&Path>,
    import_roots: &[PathBuf],
) -> Result<ModuleGraph, Vec<CompileError>> {
    let mut cloned = root_program.clone();
    let mut opts = CompileOptions::for_profile(root_profile);
    opts.import_roots = import_roots.to_vec();
    load_module_graph_with_options(&mut cloned, &opts, entry_file)
}

pub fn load_module_graph_with_options(
    root_program: &mut Program,
    opts: &CompileOptions,
    entry_file: Option<&Path>,
) -> Result<ModuleGraph, Vec<CompileError>> {
    load_module_graph_with_overlay(root_program, opts, entry_file, &mut |_| None)
}

/// Consult open documents before disk, including candidates that have not been saved yet.
pub fn load_module_graph_with_overlay(
    root_program: &mut Program,
    opts: &CompileOptions,
    entry_file: Option<&Path>,
    overlay: &mut dyn FnMut(&Path) -> Option<String>,
) -> Result<ModuleGraph, Vec<CompileError>> {
    prune_when_program(root_program, opts);
    let import_roots = &opts.import_roots;
    let root_profile = opts.profile;
    let base_dir = entry_file
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .or_else(|| import_roots.first().cloned());

    let (next_expr_id, next_stmt_id) = root_program.next_free_ids();
    let mut ctx = GraphBuilder {
        overlay,
        opts,
        import_roots,
        modules_by_path: HashMap::new(),
        visit_state: HashMap::new(),
        stack: Vec::new(),
        loaded: Vec::new(),
        tracked_files: Vec::new(),
        seen_tracked: HashSet::new(),
        next_expr_id,
        next_stmt_id,
    };

    if let Some(entry) = entry_file {
        let canon = module_path(entry);
        ctx.push_tracked(canon.clone());
        ctx.visit_state.insert(canon.clone(), VisitState::Visiting);
        ctx.stack.push(canon);
    }

    let mut root_imports = HashMap::new();
    let child_profile = module_profile_for_importer(root_profile);
    for (idx, decl) in root_program.imports.iter().enumerate() {
        if let ImportRoot::Local(rel) = &decl.root {
            let mod_id = ctx.visit_local(rel, decl, base_dir.as_deref(), child_profile)?;
            root_imports.insert(idx, mod_id);
        }
    }

    if let Some(entry) = entry_file {
        let canon = module_path(entry);
        ctx.visit_state.insert(canon, VisitState::Visited);
        ctx.stack.pop();
    }

    Ok(ModuleGraph {
        modules: ctx.loaded,
        root_imports,
        tracked_files: ctx.tracked_files,
    })
}

struct GraphBuilder<'a> {
    overlay: &'a mut dyn FnMut(&Path) -> Option<String>,
    opts: &'a CompileOptions,
    import_roots: &'a [PathBuf],
    modules_by_path: HashMap<PathBuf, usize>,
    visit_state: HashMap<PathBuf, VisitState>,
    stack: Vec<PathBuf>,
    loaded: Vec<LoadedModule>,
    tracked_files: Vec<PathBuf>,
    seen_tracked: HashSet<PathBuf>,
    next_expr_id: usize,
    next_stmt_id: usize,
}

impl<'a> GraphBuilder<'a> {
    fn push_tracked(&mut self, path: PathBuf) {
        if self.seen_tracked.insert(path.clone()) {
            self.tracked_files.push(path);
        }
    }

    fn visit_local(
        &mut self,
        rel_spec: &str,
        decl: &ImportDecl,
        importer_dir: Option<&Path>,
        module_profile: CompileProfile,
    ) -> Result<usize, Vec<CompileError>> {
        let (resolved, buffer) = resolve_local_path(
            rel_spec,
            decl,
            importer_dir,
            self.import_roots,
            self.overlay,
        )
        .map_err(|e| vec![e])?;

        match self.visit_state.get(&resolved).copied() {
            Some(VisitState::Visiting) => {
                let start = self.stack.iter().position(|p| p == &resolved).unwrap_or(0);
                let mut chain: Vec<String> = self.stack[start..]
                    .iter()
                    .map(|p| display_file_name(p))
                    .collect();
                chain.push(display_file_name(&resolved));
                return Err(vec![CompileError::with_col(
                    decl.line,
                    decl.col,
                    format!("обнаружен цикл импорта: {}", chain.join(" -> ")),
                )]);
            }
            Some(VisitState::Visited) => {
                if let Some(&id) = self.modules_by_path.get(&resolved) {
                    return Ok(id);
                }
            }
            None => {}
        }

        self.push_tracked(resolved.clone());
        let source = buffer
            .map_or_else(|| std::fs::read_to_string(&resolved), Ok)
            .map_err(|err| {
                vec![CompileError::with_col(
                    decl.line,
                    decl.col,
                    format!(
                        "не удалось прочитать импортируемый модуль «{rel_spec}» ({}): {err}",
                        resolved.display()
                    ),
                )]
            })?;

        let tokens = lexer::lex_with_profile(&source, module_profile)
            .map_err(|err| vec![annotate_module_error(&resolved, err)])?;
        let (mut program, next_expr, next_stmt) = parser::parse_with_profile_offsets(
            &tokens,
            module_profile,
            self.next_expr_id,
            self.next_stmt_id,
        )
        .map_err(|err| vec![annotate_module_error(&resolved, err)])?;
        self.next_expr_id = next_expr;
        self.next_stmt_id = next_stmt;
        prune_when_program(&mut program, self.opts);

        self.visit_state
            .insert(resolved.clone(), VisitState::Visiting);
        self.stack.push(resolved.clone());

        let child_dir = resolved.parent();
        let child_profile = module_profile_for_importer(module_profile);
        let mut local_imports = Vec::new();
        for (idx, child_decl) in program.imports.iter().enumerate() {
            if let ImportRoot::Local(child_rel) = &child_decl.root {
                let target_id =
                    self.visit_local(child_rel, child_decl, child_dir, child_profile)?;
                local_imports.push(ResolvedLocalImport {
                    decl_index: idx,
                    target_module_id: target_id,
                });
            }
        }

        self.stack.pop();
        self.visit_state
            .insert(resolved.clone(), VisitState::Visited);

        let id = self.loaded.len();
        let rust_ident = make_module_rust_ident(id, &resolved);
        self.loaded.push(LoadedModule {
            id,
            path: resolved.clone(),
            rust_ident,
            profile: module_profile,
            program,
            local_imports,
        });
        self.modules_by_path.insert(resolved, id);
        Ok(id)
    }
}

fn annotate_module_error(path: &Path, err: CompileError) -> CompileError {
    let name = display_file_name(path);
    CompileError::with_col(
        err.line,
        err.col.unwrap_or(1),
        format!("[{name}] {}", err.message),
    )
}

fn display_file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn make_module_rust_ident(id: usize, path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("mod");
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = if clean.is_empty() || clean == "mod" {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("module")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    } else {
        clean
    };
    format!("__aoc_mod_{id}_{clean}")
}

pub fn module_path(path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }
    let mut out = if path.is_relative() {
        Path::new(".").canonicalize().unwrap_or_default()
    } else {
        PathBuf::new()
    };
    for comp in path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => out.push(comp),
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => out.push(".."),
            },
            Component::Normal(part) => {
                out.push(part);
                if let Ok(canon) = out.canonicalize() {
                    out = canon;
                }
            }
        }
    }
    out
}

fn resolve_local_path(
    rel_spec: &str,
    decl: &ImportDecl,
    importer_dir: Option<&Path>,
    import_roots: &[PathBuf],
    overlay: &mut dyn FnMut(&Path) -> Option<String>,
) -> Result<(PathBuf, Option<String>), CompileError> {
    let mut search_bases = Vec::new();
    if let Some(dir) = importer_dir {
        search_bases.push(dir.to_path_buf());
    }
    for root in import_roots {
        if !search_bases.iter().any(|b| b == root) {
            search_bases.push(root.clone());
        }
    }

    if search_bases.is_empty() {
        return Err(CompileError::with_col(
            decl.line,
            decl.col,
            format!(
                "невозможно разрешить локальный импорт «{rel_spec}»: неизвестен каталог исходного файла и не заданы import_roots"
            ),
        ));
    }

    let rel_path = Path::new(rel_spec);
    for base in &search_bases {
        let joined = base.join(rel_path);
        let mut candidates = Vec::new();
        if joined.extension().is_some_and(|e| e == "aoc") {
            candidates.push(joined.clone());
        } else {
            candidates.push(joined.with_extension("aoc"));
            candidates.push(joined.join("mod.aoc"));
        }
        for cand in candidates {
            let path = module_path(&cand);
            let buffer = overlay(&path);
            if buffer.is_some() || path.is_file() {
                return Ok((path, buffer));
            }
        }
    }

    Err(CompileError::with_col(
        decl.line,
        decl.col,
        format!("импортируемый модуль «{rel_spec}» не найден"),
    ))
}

/// Вычисляет нормализованный относительный путь от `manifest_dir` до `target` с `/` разделителями
/// (допускаются сегменты `../` в пределах одного корня). Используется для генерации
/// `include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/..."))` без абсолютных путей в дампе.
pub fn relative_path_for_include_bytes(
    manifest_dir: &Path,
    target: &Path,
) -> Result<String, String> {
    let base = std::fs::canonicalize(manifest_dir).unwrap_or_else(|_| manifest_dir.to_path_buf());
    let tgt = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());

    let base_comps: Vec<Component<'_>> = base.components().collect();
    let tgt_comps: Vec<Component<'_>> = tgt.components().collect();

    if let (Some(b0), Some(t0)) = (base_comps.first(), tgt_comps.first())
        && matches!(b0, Component::Prefix(_) | Component::RootDir)
        && b0 != t0
    {
        return Err(format!(
            "невозможно построить относительный путь для include_bytes! от {} к {}: разные корни файловой системы",
            base.display(),
            tgt.display()
        ));
    }

    let mut common = 0usize;
    while common < base_comps.len()
        && common < tgt_comps.len()
        && base_comps[common] == tgt_comps[common]
    {
        common += 1;
    }

    if common == 0 && (base.is_absolute() || tgt.is_absolute()) {
        return Err(format!(
            "невозможно построить относительный путь для include_bytes! от {} к {}",
            base.display(),
            tgt.display()
        ));
    }

    let mut parts = Vec::new();
    for comp in &base_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for comp in &tgt_comps[common..] {
        match comp {
            Component::Normal(os) => parts.push(os.to_string_lossy().into_owned()),
            Component::ParentDir => parts.push("..".to_string()),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    if parts.is_empty() {
        return Err(format!(
            "целевой файл совпадает с CARGO_MANIFEST_DIR: {}",
            tgt.display()
        ));
    }
    Ok(parts.join("/"))
}

pub fn eval_when_cond(cond: &WhenCond, opts: &CompileOptions) -> bool {
    match cond {
        WhenCond::All(items) => items.iter().all(|c| eval_when_cond(c, opts)),
        WhenCond::Any(items) => items.iter().any(|c| eval_when_cond(c, opts)),
        WhenCond::Not(inner) => !eval_when_cond(inner, opts),
        WhenCond::KeyVal { key, value } => match key.as_str() {
            "os" => opts.target.os == *value,
            "arch" => opts.target.arch == *value,
            "family" => opts.target.family == *value,
            "env" => opts.target.env == *value,
            "pointer_width" => opts.target.pointer_width.to_string() == *value,
            "endian" => opts.target_endian == *value,
            "feature" => opts.target.features.iter().any(|f| f == value),
            "profile" => matches!(
                (opts.profile, value.as_str()),
                (CompileProfile::Aoc, "aoc")
                    | (CompileProfile::Core, "core")
                    | (CompileProfile::NoStd, "no_std" | "nostd")
            ),
            _ => false,
        },
        WhenCond::Flag(flag) => match flag.as_str() {
            "unix" => opts.target.family == "unix",
            "windows" => opts.target.os == "windows" || opts.target.family == "windows",
            "no_std" => opts.profile == CompileProfile::NoStd,
            "alloc" => opts.alloc,
            "test" => opts.entry_mode == EntryMode::Tests,
            "debug_assertions" => opts.debug_assertions,
            other => {
                opts.target.features.iter().any(|f| f == other)
                    || opts.target.os == other
                    || opts.target.arch == other
                    || opts.target.env == other
            }
        },
    }
}

pub fn cond_implies_ptr64(cond: &WhenCond) -> bool {
    match cond {
        WhenCond::KeyVal { key, value } => key == "pointer_width" && value == "64",
        WhenCond::All(items) => items.iter().any(cond_implies_ptr64),
        _ => false,
    }
}

pub fn prune_when_program(program: &mut Program, opts: &CompileOptions) {
    fn expand_items(
        items: Vec<TopItem>,
        opts: &CompileOptions,
        in_ptr64: bool,
        ptr64_ids: &mut HashSet<usize>,
        out_imports: &mut Vec<ImportDecl>,
        out_items: &mut Vec<TopItem>,
    ) {
        for item in items {
            match item {
                TopItem::When(w) => {
                    if eval_when_cond(&w.cond, opts) {
                        let branch_ptr64 = in_ptr64 || cond_implies_ptr64(&w.cond);
                        out_imports.extend(w.then_imports);
                        expand_items(
                            w.then_items,
                            opts,
                            branch_ptr64,
                            ptr64_ids,
                            out_imports,
                            out_items,
                        );
                    } else {
                        out_imports.extend(w.else_imports);
                        expand_items(
                            w.else_items,
                            opts,
                            in_ptr64,
                            ptr64_ids,
                            out_imports,
                            out_items,
                        );
                    }
                }
                TopItem::Fn { is_pub, mut stmt } => {
                    prune_stmt(&mut stmt, opts, in_ptr64, ptr64_ids);
                    out_items.push(TopItem::Fn { is_pub, stmt });
                }
                TopItem::Impl(mut imp) => {
                    if in_ptr64 {
                        ptr64_ids.insert(imp.id);
                    }
                    for (_, m_stmt) in &mut imp.methods {
                        prune_stmt(m_stmt, opts, in_ptr64, ptr64_ids);
                    }
                    out_items.push(TopItem::Impl(imp));
                }
                TopItem::Test(mut t) => {
                    if in_ptr64 {
                        ptr64_ids.insert(t.id);
                    }
                    prune_stmts(&mut t.body, opts, in_ptr64, ptr64_ids);
                    out_items.push(TopItem::Test(t));
                }
                TopItem::Const(mut c) => {
                    if in_ptr64 {
                        ptr64_ids.insert(c.id);
                    }
                    prune_expr(&mut c.value, opts, in_ptr64, ptr64_ids);
                    out_items.push(TopItem::Const(c));
                }
                other => out_items.push(other),
            }
        }
    }

    fn prune_stmts(
        stmts: &mut Vec<Stmt>,
        opts: &CompileOptions,
        in_ptr64: bool,
        ptr64_ids: &mut HashSet<usize>,
    ) {
        let taken = std::mem::take(stmts);
        for mut stmt in taken {
            if let StmtKind::When {
                cond,
                mut body,
                otherwise,
                ..
            } = stmt.kind
            {
                if eval_when_cond(&cond, opts) {
                    let branch_ptr64 = in_ptr64 || cond_implies_ptr64(&cond);
                    prune_stmts(&mut body, opts, branch_ptr64, ptr64_ids);
                    stmts.extend(body);
                } else if let Some(mut alt) = otherwise {
                    prune_stmts(&mut alt, opts, in_ptr64, ptr64_ids);
                    stmts.extend(alt);
                }
            } else {
                prune_stmt(&mut stmt, opts, in_ptr64, ptr64_ids);
                stmts.push(stmt);
            }
        }
    }

    fn prune_stmt(
        stmt: &mut Stmt,
        opts: &CompileOptions,
        in_ptr64: bool,
        ptr64_ids: &mut HashSet<usize>,
    ) {
        if in_ptr64 {
            ptr64_ids.insert(stmt.id);
        }
        match &mut stmt.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    prune_expr(t, opts, in_ptr64, ptr64_ids);
                }
                prune_expr(value, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::TypedAssign { value, .. } => {
                prune_expr(value, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::AugAssign { target, value, .. } => {
                prune_expr(target, opts, in_ptr64, ptr64_ids);
                prune_expr(value, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => {
                prune_expr(e, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::Return(opt) => {
                if let Some(e) = opt {
                    prune_expr(e, opts, in_ptr64, ptr64_ids);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    match cond {
                        crate::ast::Cond::Expr(e) => prune_expr(e, opts, in_ptr64, ptr64_ids),
                        crate::ast::Cond::Let { value, .. } => {
                            prune_expr(value, opts, in_ptr64, ptr64_ids);
                        }
                    }
                    prune_stmts(body, opts, in_ptr64, ptr64_ids);
                }
                if let Some(body) = otherwise {
                    prune_stmts(body, opts, in_ptr64, ptr64_ids);
                }
            }
            StmtKind::Match { subject, arms } => {
                prune_expr(subject, opts, in_ptr64, ptr64_ids);
                for arm in arms {
                    if let Some(g) = &mut arm.guard {
                        prune_expr(g, opts, in_ptr64, ptr64_ids);
                    }
                    prune_stmts(&mut arm.body, opts, in_ptr64, ptr64_ids);
                }
            }
            StmtKind::While { cond, body } => {
                match cond {
                    crate::ast::Cond::Expr(e) => prune_expr(e, opts, in_ptr64, ptr64_ids),
                    crate::ast::Cond::Let { value, .. } => {
                        prune_expr(value, opts, in_ptr64, ptr64_ids);
                    }
                }
                prune_stmts(body, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::For { iter, body, .. } => {
                prune_expr(iter, opts, in_ptr64, ptr64_ids);
                prune_stmts(body, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                prune_stmts(body, opts, in_ptr64, ptr64_ids);
            }
            StmtKind::When {
                cond,
                body,
                otherwise,
                ..
            } => {
                if eval_when_cond(cond, opts) {
                    let branch_ptr64 = in_ptr64 || cond_implies_ptr64(cond);
                    prune_stmts(body, opts, branch_ptr64, ptr64_ids);
                    *otherwise = None;
                } else if let Some(mut alt) = otherwise.take() {
                    prune_stmts(&mut alt, opts, in_ptr64, ptr64_ids);
                    *body = alt;
                } else {
                    stmt.kind = StmtKind::Pass;
                }
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
        }
    }

    fn prune_expr(
        expr: &mut Expr,
        opts: &CompileOptions,
        in_ptr64: bool,
        ptr64_ids: &mut HashSet<usize>,
    ) {
        if in_ptr64 {
            ptr64_ids.insert(expr.id);
        }
        match &mut expr.kind {
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                prune_stmts(stmts, opts, in_ptr64, ptr64_ids);
                if let Some(r) = result {
                    prune_expr(r, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::TemplateArg {
                ordinary: operand, ..
            }
            | ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Try(operand)
            | ExprKind::Await(operand)
            | ExprKind::Cast { expr: operand, .. }
            | ExprKind::Attr { recv: operand, .. } => {
                prune_expr(operand, opts, in_ptr64, ptr64_ids)
            }
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Coalesce { lhs, rhs }
            | ExprKind::Pipe { lhs, rhs, .. }
            | ExprKind::Index {
                recv: lhs,
                index: rhs,
            } => {
                prune_expr(lhs, opts, in_ptr64, ptr64_ids);
                prune_expr(rhs, opts, in_ptr64, ptr64_ids);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                prune_expr(recv, opts, in_ptr64, ptr64_ids);
                prune_expr(index, opts, in_ptr64, ptr64_ids);
                prune_expr(default, opts, in_ptr64, ptr64_ids);
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                prune_expr(recv, opts, in_ptr64, ptr64_ids);
                if let Some(s) = start {
                    prune_expr(s, opts, in_ptr64, ptr64_ids);
                }
                if let Some(s) = stop {
                    prune_expr(s, opts, in_ptr64, ptr64_ids);
                }
                if let Some(s) = step {
                    prune_expr(s, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Range { start, stop, .. } => {
                prune_expr(start, opts, in_ptr64, ptr64_ids);
                prune_expr(stop, opts, in_ptr64, ptr64_ids);
            }
            ExprKind::Compare { first, rest } => {
                prune_expr(first, opts, in_ptr64, ptr64_ids);
                for (_, e) in rest {
                    prune_expr(e, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Boolean { operands, .. }
            | ExprKind::Tuple(operands)
            | ExprKind::List(operands)
            | ExprKind::Set(operands) => {
                for e in operands {
                    prune_expr(e, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    prune_expr(k, opts, in_ptr64, ptr64_ids);
                    prune_expr(v, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Call { func, args } => {
                prune_expr(func, opts, in_ptr64, ptr64_ids);
                for a in args {
                    prune_expr(&mut a.value, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Method { recv, args, .. } => {
                prune_expr(recv, opts, in_ptr64, ptr64_ids);
                for a in args {
                    prune_expr(&mut a.value, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    prune_expr(v, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::PipeBind(pb) => {
                prune_expr(&mut pb.input, opts, in_ptr64, ptr64_ids);
                prune_expr(&mut pb.body, opts, in_ptr64, ptr64_ids);
            }
            ExprKind::Lambda { body, .. } => prune_expr(body, opts, in_ptr64, ptr64_ids),
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                prune_expr(cond, opts, in_ptr64, ptr64_ids);
                prune_expr(then, opts, in_ptr64, ptr64_ids);
                prune_expr(otherwise, opts, in_ptr64, ptr64_ids);
            }
            ExprKind::Match { subject, arms } => {
                prune_expr(subject, opts, in_ptr64, ptr64_ids);
                for arm in arms {
                    if let Some(g) = &mut arm.guard {
                        prune_expr(g, opts, in_ptr64, ptr64_ids);
                    }
                    prune_expr(&mut arm.body, opts, in_ptr64, ptr64_ids);
                }
            }
            ExprKind::Comprehension { expr, clauses } | ExprKind::SetComp { expr, clauses } => {
                prune_expr(expr, opts, in_ptr64, ptr64_ids);
                for c in clauses {
                    prune_expr(&mut c.iter, opts, in_ptr64, ptr64_ids);
                    if let Some(cond) = &mut c.cond {
                        prune_expr(cond, opts, in_ptr64, ptr64_ids);
                    }
                }
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                prune_expr(key, opts, in_ptr64, ptr64_ids);
                prune_expr(value, opts, in_ptr64, ptr64_ids);
                for c in clauses {
                    prune_expr(&mut c.iter, opts, in_ptr64, ptr64_ids);
                    if let Some(cond) = &mut c.cond {
                        prune_expr(cond, opts, in_ptr64, ptr64_ids);
                    }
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

    let mut ptr64_ids = std::mem::take(&mut program.ptr64_ids);
    let items = std::mem::take(&mut program.items);
    let mut new_items = Vec::with_capacity(items.len());
    expand_items(
        items,
        opts,
        false,
        &mut ptr64_ids,
        &mut program.imports,
        &mut new_items,
    );
    program.items = new_items;
    for sec in &mut program.sections {
        prune_stmts(&mut sec.body, opts, false, &mut ptr64_ids);
    }
    program.ptr64_ids = ptr64_ids;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_normalizes_forward_slashes_and_parent_dirs() {
        let dir = Path::new("/tmp/aoc_test_crate");
        let inside = Path::new("/tmp/aoc_test_crate/src/shared.aoc");
        let rel = relative_path_for_include_bytes(dir, inside).unwrap();
        assert_eq!(rel, "src/shared.aoc");

        let sibling = Path::new("/tmp/common/helpers.aoc");
        let rel_up = relative_path_for_include_bytes(dir, sibling).unwrap();
        assert_eq!(rel_up, "../common/helpers.aoc");
    }
}
