use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aoclang_core::ast::{
    Cond, Expr, ExprKind, GenericParam, ImportDecl, ImportRoot, ImportSpec, MatchPat, Pattern,
    Program, SectionKind, Stmt, StmtKind, TopItem, TypeExpr,
};
use aoclang_core::diag::CompileError;
use aoclang_core::infer::{self, Analysis, ROOT_MODULE_ID, ResolvedRef, Scope};
use aoclang_core::module_graph::{self, LoadedModule, ModuleGraph};
use aoclang_core::types::{FuncTier, Type, TypeId};
use aoclang_core::{CompileOptions, CompileProfile, hir, lexer, parser};
use aoclang_rustmeta::{RustCrateMeta, find_cached_crate_root};

use crate::builtins::{self, MemberEntry};
use crate::protocol::{compute_token_span, line_slice_trimmed};

#[derive(Clone, Debug)]
pub struct UnitDiagnostic {
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
    pub message: String,
    pub is_warning: bool,
}

#[derive(Debug)]
pub struct GoodSnapshot {
    pub program: Program,
    pub module_graph: ModuleGraph,
    pub analysis: Analysis,
}

pub(crate) type Buffers = HashMap<PathBuf, Arc<str>>;
pub struct UnitAnalysis {
    pub(crate) dependencies: BTreeSet<PathBuf>,
    buffers: Buffers,
    pub source: String,
    pub opts: CompileOptions,
    pub entry_file: Option<PathBuf>,
    pub rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    pub diagnostics: Vec<UnitDiagnostic>,
    pub latest_program: Option<Program>,
    pub latest_graph: Option<ModuleGraph>,
    pub good: Option<Arc<GoodSnapshot>>,
    pub good_is_current: bool,
}

#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub markdown: String,
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
}

#[derive(Clone, Debug)]
pub struct CompletionCandidate {
    pub label: String,
    pub kind: u32,
    pub detail: Option<String>,
    pub documentation: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DefLocation {
    pub target_file: Option<PathBuf>,
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
}

#[derive(Clone, Debug)]
pub struct DocumentSymbolInfo {
    pub name: String,
    pub detail: Option<String>,
    pub kind: u32,
    pub start_line: u32,
    pub end_line: u32,
    pub sel_line: u32,
    pub sel_col: u32,
    pub sel_end_col: u32,
    pub children: Vec<DocumentSymbolInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldingRangeInfo {
    pub start_line: u32,
    pub end_line: u32,
    pub kind: Option<&'static str>,
}

pub fn format_type(ty: &Type, type_names: &HashMap<TypeId, String>) -> String {
    match ty {
        Type::Int => "Int".to_string(),
        Type::I8 => "i8".to_string(),
        Type::I16 => "i16".to_string(),
        Type::I32 => "i32".to_string(),
        Type::I128 => "i128".to_string(),
        Type::Isize => "isize".to_string(),
        Type::U8 => "u8".to_string(),
        Type::U16 => "u16".to_string(),
        Type::U32 => "u32".to_string(),
        Type::U64 => "u64".to_string(),
        Type::U128 => "u128".to_string(),
        Type::Usize => "usize".to_string(),
        Type::Float => "Float".to_string(),
        Type::F32 => "f32".to_string(),
        Type::Bool => "Bool".to_string(),
        Type::Char => "Char".to_string(),
        Type::Str => "Str".to_string(),
        Type::StrSlice => "&str".to_string(),
        Type::Bytes => "Bytes".to_string(),
        Type::Slice { elem, mutable } => {
            if *mutable {
                format!("&mut [{}]", format_type(elem, type_names))
            } else {
                format!("&[{}]", format_type(elem, type_names))
            }
        }
        Type::Array { elem, len } => format!("[{}; {len}]", format_type(elem, type_names)),
        Type::Grid => "Grid".to_string(),
        Type::VisScene => "VisScene".to_string(),
        Type::RectIndex => "RectIndex".to_string(),
        Type::Bits => "Bits".to_string(),
        Type::AABox(2) => "Rectangle".to_string(),
        Type::AABox(d) => format!("Box<{d}>"),
        Type::Segment(2) => "Segment".to_string(),
        Type::Segment(d) => format!("Segment<{d}>"),
        Type::Ray(2) => "Ray".to_string(),
        Type::Ray(d) => format!("Ray<{d}>"),
        Type::Line(2) => "Line".to_string(),
        Type::Line(d) => format!("Line<{d}>"),
        Type::Ball(2) => "Circle".to_string(),
        Type::Ball(3) => "Sphere".to_string(),
        Type::Ball(d) => format!("Ball<{d}>"),
        Type::Unit => "Unit".to_string(),
        Type::Never => "!".to_string(),
        Type::Null => "null".to_string(),
        Type::Error => "<error>".to_string(),
        Type::List(inner) => format!("List<{}>", format_type(inner, type_names)),
        Type::Set(inner) => format!("Set<{}>", format_type(inner, type_names)),
        Type::Dict(k, v) => format!(
            "Dict<{}, {}>",
            format_type(k, type_names),
            format_type(v, type_names)
        ),
        Type::Tuple(items) => format!(
            "({})",
            items
                .iter()
                .map(|t| format_type(t, type_names))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Type::Opt(inner) => format!("{}?", format_type(inner, type_names)),
        Type::Result(ok, err) => format!(
            "Result<{}, {}>",
            format_type(ok, type_names),
            format_type(err, type_names)
        ),
        Type::Ptr { mutable, inner } => {
            if *mutable {
                format!("*mut {}", format_type(inner, type_names))
            } else {
                format!("*const {}", format_type(inner, type_names))
            }
        }
        Type::NonNull(inner) => format!("NonNull<{}>", format_type(inner, type_names)),
        Type::CStr => "CStr".to_string(),
        Type::CString => "CString".to_string(),
        Type::Opaque(id) => type_names
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("Opaque#{id}")),
        Type::Struct { id, args } | Type::Enum { id, args } => {
            let base = type_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("Type#{id}"));
            if args.is_empty() {
                base
            } else {
                format!(
                    "{base}<{}>",
                    args.iter()
                        .map(|a| format_type(a, type_names))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Type::ForeignRust { path, args, .. } => {
            if args.is_empty() {
                path.clone()
            } else {
                format!(
                    "{path}<{}>",
                    args.iter()
                        .map(|a| format_type(a, type_names))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Type::Future(inner) => format!("Future<{}>", format_type(inner, type_names)),
        Type::Generic(n) => n.clone(),
        Type::Func { tier, params, ret } => {
            let prefix = match tier {
                FuncTier::FnPtr => "fn",
                FuncTier::Local => "fn",
                FuncTier::Sync => "sync fn",
                FuncTier::ExternC => "extern \"C\" fn",
            };
            format!(
                "{prefix}({}) -> {}",
                params
                    .iter()
                    .map(|p| format_type(p, type_names))
                    .collect::<Vec<_>>()
                    .join(", "),
                format_type(ret, type_names)
            )
        }
        Type::Var(_) => "?".to_string(),
    }
}

pub fn analyze_unit(
    source: &str,
    opts: CompileOptions,
    entry_file: Option<PathBuf>,
    rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    prev_good: Option<Arc<GoodSnapshot>>,
) -> UnitAnalysis {
    analyze_open_unit(
        source,
        opts,
        entry_file,
        rust_crates,
        prev_good,
        &Buffers::new(),
    )
}

pub(crate) fn analyze_open_unit(
    source: &str,
    opts: CompileOptions,
    entry_file: Option<PathBuf>,
    rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    prev_good: Option<Arc<GoodSnapshot>>,
    buffers: &Buffers,
) -> UnitAnalysis {
    let mut dependencies = BTreeSet::new();
    let mut diagnostics = Vec::new();
    let mut latest_program = None;
    let mut latest_graph = None;
    let mut good = None;

    match lexer::lex_with_profile(source, opts.profile) {
        Err(err) => {
            diagnostics.push(to_unit_diag(source, &err, false));
        }
        Ok(tokens) => match parser::parse_with_profile(&tokens, opts.profile) {
            Err(err) => {
                diagnostics.push(to_unit_diag(source, &err, false));
            }
            Ok(mut program) => {
                let graph_res = module_graph::load_module_graph_with_overlay(
                    &mut program,
                    &opts,
                    entry_file.as_deref(),
                    &mut |path| {
                        dependencies.insert(path.to_owned());
                        buffers.get(path).map(|s| s.to_string())
                    },
                );
                latest_program = Some(program.clone());
                match graph_res {
                    Err(errs) => {
                        for err in &errs {
                            diagnostics.push(to_unit_diag(source, err, false));
                        }
                    }
                    Ok(graph) => {
                        latest_graph = Some(graph.clone());
                        match infer::analyze_with_options(&program, &opts, &graph) {
                            Err(errs) => {
                                for err in &errs {
                                    diagnostics.push(to_unit_diag(source, err, false));
                                }
                            }
                            Ok(analysis) => {
                                for w in &analysis.warnings {
                                    diagnostics.push(to_unit_diag(source, w, true));
                                }
                                let hir_prog =
                                    hir::lower_program(&program, &analysis, &analysis.param_modes);
                                if let Err(errs) = hir::verify_hir_ffi_and_lifetimes(
                                    &program, &hir_prog, &analysis, &opts,
                                ) {
                                    for err in &errs {
                                        diagnostics.push(to_unit_diag(source, err, false));
                                    }
                                }
                                good = Some(Arc::new(GoodSnapshot {
                                    program,
                                    module_graph: graph,
                                    analysis,
                                }));
                            }
                        }
                    }
                }
            }
        },
    }

    let good_is_current = good.is_some();
    if good.is_none() {
        good = prev_good;
    }

    UnitAnalysis {
        buffers: buffers.clone(),
        dependencies,
        source: source.to_string(),
        opts,
        entry_file,
        rust_crates,
        diagnostics,
        latest_program,
        latest_graph,
        good,
        good_is_current,
    }
}

fn to_unit_diag(source: &str, err: &CompileError, is_warning: bool) -> UnitDiagnostic {
    let (line, col, end_col) = compute_token_span(source, err.line, err.col);
    UnitDiagnostic {
        line,
        col,
        end_col,
        message: err.message.clone(),
        is_warning,
    }
}

impl UnitAnalysis {
    fn program(&self) -> Option<&Program> {
        self.latest_program
            .as_ref()
            .or_else(|| self.good.as_ref().map(|g| &g.program))
    }

    fn graph(&self) -> Option<&ModuleGraph> {
        self.latest_graph
            .as_ref()
            .or_else(|| self.good.as_ref().map(|g| &g.module_graph))
    }

    fn current_analysis(&self) -> Option<&Analysis> {
        if self.good_is_current {
            self.good.as_ref().map(|g| &g.analysis)
        } else {
            None
        }
    }

    fn read_module_source(&self, path: &Path) -> Option<String> {
        let norm = module_graph::module_path(path);
        if let Some(buf) = self.buffers.get(&norm).or_else(|| self.buffers.get(path)) {
            return Some(buf.to_string());
        }
        fs::read_to_string(path).ok()
    }

    fn allowed_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self
            .opts
            .import_roots
            .iter()
            .map(|r| canonicalize_existing_prefix(r))
            .collect();
        if roots.is_empty()
            && let Some(parent) = self.entry_file.as_deref().and_then(|p| p.parent())
            && !parent.as_os_str().is_empty()
        {
            roots.push(canonicalize_existing_prefix(parent));
        }
        roots
    }

    fn is_within_allowed_roots(&self, path: &Path) -> bool {
        let roots = self.allowed_roots();
        if roots.is_empty() {
            return false;
        }
        let canon = canonicalize_existing_prefix(path);
        roots.iter().any(|root| canon.starts_with(root))
    }

    pub fn hover_at(&self, line: u32, col: u32) -> Option<HoverInfo> {
        let line_text = line_slice_trimmed(&self.source, line);
        let tok = word_at_col(line_text, col)?;
        let dotted = dotted_prefix_before(line_text, tok.start_col);
        let path_prefix = colon_path_before(line_text, tok.start_col);

        // 0. Hover directly on an `import` / `use` declaration line
        if let Some(prog) = self.program()
            && let Some(decl) = prog.imports.iter().find(|d| d.line == line)
            && let Some(md) = self.hover_import_line(decl, &tok.word)
        {
            return Some(HoverInfo {
                markdown: md,
                line,
                col: tok.start_col,
                end_col: tok.end_col,
            });
        }

        // 1. Check AST expression / resolved reference in GoodSnapshot
        if let Some(good) = &self.good {
            let analysis = &good.analysis;
            let scope = enclosing_scope(&good.program, Some(analysis), line, self.opts.profile);

            // Declaration line checks (fn, impl method, struct/union/bitfield + fields, enum + variants, const, type)
            if let Some(md) = hover_top_decl(&good.program, analysis, line, &tok.word) {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }

            // Member hover (`recv.member`)
            if let Some((ref recv_str, recv_start_col)) = dotted {
                if self.opts.profile != CompileProfile::NoStd
                    && is_imported_vis_alias(&good.program, recv_str.trim())
                    && let Some(ve) = builtins::lookup_vis_op(&tok.word)
                {
                    return Some(HoverInfo {
                        markdown: format!("```aoclang\n{}\n```\n{}", ve.signature, ve.doc),
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                if self.opts.profile == CompileProfile::Aoc
                    && recv_str.trim() == "Ray"
                    && lookup_var_type_in_scope(analysis, &scope, "Ray").is_none()
                    && let Some(entry) = builtins::ray_static_members()
                        .into_iter()
                        .find(|e| e.name == tok.word)
                {
                    return Some(HoverInfo {
                        markdown: format!(
                            "```aoclang\nRay.{}: {}\n```\n{}",
                            entry.name, entry.signature, entry.doc
                        ),
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                if let Some(recv_ty) = self.resolve_dotted_receiver_type(
                    good,
                    &scope,
                    line,
                    &tok,
                    recv_str,
                    recv_start_col,
                ) && let Some(md) = hover_member(
                    analysis,
                    &good.module_graph,
                    &self.rust_crates,
                    &recv_ty,
                    &tok.word,
                ) {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                return None;
            }

            // Colon path hover (`mod::sym`, `Enum::Variant`, `Struct::method`, `rust::crate::fn`, `std::aoc::fn`)
            if !path_prefix.is_empty() {
                let mut full_segs = path_prefix.clone();
                full_segs.push(tok.word.clone());
                if let Some(md) =
                    self.hover_colon_path(good, &self.rust_crates, &full_segs, &tok.word)
                {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
            }

            // Struct literal / match struct pattern field hover (`S { field: val }`)
            if path_prefix.is_empty()
                && let Some(md) = self.hover_struct_field_context(good, line, &tok)
            {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }

            // Expression at `(line, col)` — only matching expressions covering `tok`
            if let Some(expr) =
                find_best_expr(&good.program, line_text, line, &tok, &path_prefix, false)
            {
                if let Some(resolved) = analysis.resolved_refs.get(&expr.id)
                    && let Some(md) = hover_resolved_ref(
                        analysis,
                        &good.module_graph,
                        &self.rust_crates,
                        resolved,
                        analysis.expr_types.get(&expr.id),
                    )
                {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                if let Some((call_scope, fn_name)) = analysis.resolved_call_targets.get(&expr.id)
                    && let Some(md) = format_fn_hover(analysis, call_scope, fn_name)
                {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                if let Some(raw_ty) = analysis.expr_types.get(&expr.id) {
                    let ty = analysis.table.resolve(raw_ty);
                    if !matches!(ty, Type::Var(_) | Type::Error) {
                        let ty_str = format_type(&ty, &analysis.type_names);
                        let is_const = analysis.constants.contains(&tok.word);
                        let prefix = if is_const { "const " } else { "" };
                        let md = format!(
                            "```aoclang\n{prefix}{}: {ty_str}\n```\n{}",
                            tok.word,
                            aoclang_core::types::name(&ty)
                        );
                        return Some(HoverInfo {
                            markdown: md,
                            line,
                            col: tok.start_col,
                            end_col: tok.end_col,
                        });
                    }
                }
            }

            // Variable / function / local type in scope
            if path_prefix.is_empty()
                && let Some(md) = lookup_scope_hover(
                    &good.program,
                    analysis,
                    &good.module_graph,
                    &scope,
                    &tok.word,
                )
            {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }

            // Imported type / function / vis alias in scope (e.g. `Scene` from `use vis::{VisScene as Scene}`, `U` from `import ./m::{T as U}`)
            if path_prefix.is_empty()
                && let Some(md) = self.hover_imported_alias(
                    &good.program,
                    Some(&good.module_graph),
                    Some(analysis),
                    &tok.word,
                )
            {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
        } else if path_prefix.is_empty() && dotted.is_none() {
            let imports_fallback = if self.latest_program.is_none() {
                self.try_parse_imports_only()
            } else {
                None
            };
            if let Some(prog) = self.program().or(imports_fallback.as_ref()) {
                // Fallback imported alias & local type alias hover even when typecheck failed elsewhere
                if let Some(md) = self.hover_imported_alias(prog, self.graph(), None, &tok.word) {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
                if let Some(md) = hover_local_type_alias_ast(prog, &tok.word) {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
            }
        }

        // 2. Check Rust crate metadata & std::aoc even if typecheck hasn't succeeded yet
        if !path_prefix.is_empty() {
            if path_prefix.as_slice() == ["std", "aoc"]
                && aoclang_core::infer::AOC_PRELUDE.contains(&tok.word.as_str())
                && let Some(b) = builtins::lookup_builtin(&tok.word, &CompileOptions::aoc_default())
            {
                return Some(HoverInfo {
                    markdown: format!("```aoclang\n{}\n```\n{}", b.signature, b.doc),
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
            let mut full_segs = path_prefix.clone();
            full_segs.push(tok.word.clone());
            if let Some(md) = hover_rust_segments(&self.rust_crates, &full_segs) {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
        }

        // 3. Builtins & Keywords
        if dotted.is_none() && path_prefix.is_empty() {
            if let Some(b) = builtins::lookup_builtin(&tok.word, &self.opts) {
                return Some(HoverInfo {
                    markdown: format!("```aoclang\n{}\n```\n{}", b.signature, b.doc),
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
            if let Some((sig, doc)) = builtins::lookup_keyword_or_special(&tok.word, &self.opts) {
                return Some(HoverInfo {
                    markdown: format!("```aoclang\n{sig}\n```\n{doc}"),
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
        }

        None
    }

    pub fn complete_at(&self, line: u32, col: u32) -> Vec<CompletionCandidate> {
        let line_text = line_slice_trimmed(&self.source, line);
        let chars: Vec<char> = line_text.chars().collect();
        let cursor_idx = col.saturating_sub(1) as usize;
        let before_cursor: String = chars.iter().take(cursor_idx.min(chars.len())).collect();

        // Check dot-completion: `...expr.<prefix>`
        if let Some((recv_expr_str, recv_start_col, prefix)) = split_dot_context(&before_cursor) {
            return self.complete_dot(line, cursor_idx, &recv_expr_str, recv_start_col, &prefix);
        }

        // Check path-completion: `...a::b::<prefix>`
        if let Some((segs, prefix)) = split_colon_context(&before_cursor) {
            return self.complete_colon_path(&segs, &prefix);
        }

        let prefix = trailing_ident_prefix(&before_cursor);

        // Check type-annotation completion (`x: My`, `-> My`, `List<My`, `type A = My`, `x as My`)
        if is_type_annotation_context(&self.source, line, col, line_text, &before_cursor, &prefix) {
            return self.complete_type_annotation(line, &prefix);
        }

        // General completion
        self.complete_general(line, &prefix)
    }

    fn complete_dot(
        &self,
        line: u32,
        dot_search_end: usize,
        recv_expr_str: &str,
        recv_start_col: u32,
        prefix: &str,
    ) -> Vec<CompletionCandidate> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        if self.opts.profile != CompileProfile::NoStd {
            let has_vis_alias = self
                .program()
                .is_some_and(|p| is_imported_vis_alias(p, recv_expr_str.trim()))
                || self
                    .try_parse_without_trailing_dot(line, dot_search_end)
                    .is_some_and(|p| is_imported_vis_alias(&p, recv_expr_str.trim()));
            if has_vis_alias {
                for ve in builtins::VIS_MODULE_ENTRIES {
                    if ve.name.starts_with(prefix) && seen.insert(ve.name.to_string()) {
                        out.push(CompletionCandidate {
                            label: ve.name.to_string(),
                            kind: 3,
                            detail: Some(ve.signature.to_string()),
                            documentation: Some(ve.doc.to_string()),
                        });
                    }
                }
                return out;
            }
        }

        if self.opts.profile == CompileProfile::Aoc && recv_expr_str.trim() == "Ray" {
            let shadowed = self.good.as_ref().is_some_and(|g| {
                let sc = enclosing_scope(&g.program, Some(&g.analysis), line, self.opts.profile);
                lookup_var_type_in_scope(&g.analysis, &sc, "Ray").is_some()
            });
            if !shadowed {
                for entry in builtins::ray_static_members() {
                    if entry.name.starts_with(prefix) && seen.insert(entry.name.to_string()) {
                        out.push(CompletionCandidate {
                            label: entry.name.to_string(),
                            kind: 2,
                            detail: Some(entry.signature.to_string()),
                            documentation: Some(entry.doc.to_string()),
                        });
                    }
                }
                return out;
            }
        }

        // Try current good analysis first; if current buffer failed due to trailing `.`, try quick-analyzing stripped source!
        let synth_good;
        let good_ref = if let Some(g) = &self.good {
            if self.latest_program.is_some() {
                g
            } else if let Some(sg) = self.try_analyze_without_trailing_dot(line, dot_search_end) {
                synth_good = sg;
                &synth_good
            } else {
                g
            }
        } else if let Some(sg) = self.try_analyze_without_trailing_dot(line, dot_search_end) {
            synth_good = sg;
            &synth_good
        } else {
            return out;
        };

        let analysis = &good_ref.analysis;
        let scope = enclosing_scope(&good_ref.program, Some(analysis), line, self.opts.profile);
        let dot_col = (dot_search_end + 1) as u32;
        if let Some(recv_ty) = self.infer_receiver_type(
            good_ref,
            &scope,
            line,
            dot_col,
            recv_expr_str,
            recv_start_col,
        ) {
            match &recv_ty {
                Type::Struct { id, args } => {
                    if let Some(sdef) = analysis.struct_defs.get(id) {
                        for (fname, is_pub, fty) in &sdef.fields {
                            if (*is_pub || sdef.module_id == ROOT_MODULE_ID)
                                && fname.starts_with(prefix)
                                && seen.insert(fname.clone())
                            {
                                let resolved = substitute_type_args(
                                    &analysis.table.resolve(fty),
                                    &sdef.generics,
                                    args,
                                );
                                let detail = if sdef.is_bitfield
                                    && let Some((_, bits, _)) =
                                        sdef.bitfield_fields.iter().find(|(n, _, _)| n == fname)
                                {
                                    format!(
                                        "{} : {bits}",
                                        format_type(&resolved, &analysis.type_names)
                                    )
                                } else {
                                    format_type(&resolved, &analysis.type_names)
                                };
                                out.push(CompletionCandidate {
                                    label: fname.clone(),
                                    kind: 5, // Field
                                    detail: Some(detail),
                                    documentation: None,
                                });
                            }
                        }
                        for ((tid, mname), (mscope, fn_key)) in &analysis.impl_methods {
                            if tid == id
                                && is_impl_method_visible(analysis, mscope, fn_key)
                                && mname.starts_with(prefix)
                                && seen.insert(mname.clone())
                            {
                                let sig = format_fn_sig_short(analysis, mscope, fn_key);
                                out.push(CompletionCandidate {
                                    label: mname.clone(),
                                    kind: 2, // Method
                                    detail: sig,
                                    documentation: None,
                                });
                            }
                        }
                    }
                }
                Type::Enum { id, .. } => {
                    for ((tid, mname), (mscope, fn_key)) in &analysis.impl_methods {
                        if tid == id
                            && is_impl_method_visible(analysis, mscope, fn_key)
                            && mname.starts_with(prefix)
                            && seen.insert(mname.clone())
                        {
                            let sig = format_fn_sig_short(analysis, mscope, fn_key);
                            out.push(CompletionCandidate {
                                label: mname.clone(),
                                kind: 2, // Method
                                detail: sig,
                                documentation: None,
                            });
                        }
                    }
                }
                Type::ForeignRust { path, .. } => {
                    for (rm, _) in self.rust_crates.values() {
                        if let Some(rs) = rm
                            .structs
                            .iter()
                            .find(|s| s.path == *path || path.ends_with(&format!("::{}", s.name)))
                        {
                            for f in &rs.fields {
                                if f.is_pub
                                    && f.name.starts_with(prefix)
                                    && seen.insert(f.name.clone())
                                {
                                    out.push(CompletionCandidate {
                                        label: f.name.clone(),
                                        kind: 5,
                                        detail: Some(f.ty.clone()),
                                        documentation: None,
                                    });
                                }
                            }
                            for m in &rs.methods {
                                if m.params.first().is_some_and(|p| p.is_self)
                                    && m.name.starts_with(prefix)
                                    && seen.insert(m.name.clone())
                                {
                                    out.push(CompletionCandidate {
                                        label: m.name.clone(),
                                        kind: 2,
                                        detail: Some(format_rust_fn_sig(m)),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        if let Some(re) = rm
                            .enums
                            .iter()
                            .find(|e| e.path == *path || path.ends_with(&format!("::{}", e.name)))
                        {
                            for m in &re.methods {
                                if m.params.first().is_some_and(|p| p.is_self)
                                    && m.name.starts_with(prefix)
                                    && seen.insert(m.name.clone())
                                {
                                    out.push(CompletionCandidate {
                                        label: m.name.clone(),
                                        kind: 2,
                                        detail: Some(format_rust_fn_sig(m)),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                    }
                }
                _ => {}
            }

            for MemberEntry {
                name,
                signature,
                doc,
                is_field,
            } in builtins::members_for_type(&recv_ty)
            {
                if name.starts_with(prefix) && seen.insert(name.to_string()) {
                    out.push(CompletionCandidate {
                        label: name.to_string(),
                        kind: if is_field { 5 } else { 2 },
                        detail: Some(signature.to_string()),
                        documentation: Some(doc.to_string()),
                    });
                }
            }
        }

        out
    }

    fn try_parse_without_trailing_dot(&self, line: u32, cursor_idx: usize) -> Option<Program> {
        let mut lines: Vec<String> = self.source.split('\n').map(str::to_string).collect();
        let target_idx = line.saturating_sub(1) as usize;
        let raw_line = lines.get(target_idx)?.clone();
        let chars: Vec<char> = raw_line.chars().collect();
        let limit = cursor_idx.min(chars.len());
        let before: String = chars[..limit].iter().collect();
        let _ = before.rfind('.')?;
        let (prefix_bom, before_clean) = if target_idx == 0 {
            match before.strip_prefix('\u{feff}') {
                Some(rest) => ("\u{feff}", rest),
                None => ("", before.as_str()),
            }
        } else {
            ("", before.as_str())
        };
        let indent_len = before_clean.len() - before_clean.trim_start().len();
        lines[target_idx] = format!("{prefix_bom}{}pass", &before_clean[..indent_len]);
        let patched = lines.join("\n");
        let tokens = lexer::lex_with_profile(&patched, self.opts.profile).ok()?;
        parser::parse_with_profile(&tokens, self.opts.profile).ok()
    }

    fn try_analyze_without_trailing_dot(
        &self,
        line: u32,
        cursor_idx: usize,
    ) -> Option<GoodSnapshot> {
        let mut lines: Vec<String> = self.source.split('\n').map(str::to_string).collect();
        let target_idx = line.saturating_sub(1) as usize;
        let raw_line = lines.get(target_idx)?.clone();
        let chars: Vec<char> = raw_line.chars().collect();
        let limit = cursor_idx.min(chars.len());
        let before: String = chars[..limit].iter().collect();
        let dot_pos = before.rfind('.')?;
        let after: String = chars[limit..].iter().collect();
        lines[target_idx] = format!("{}{}", &before[..dot_pos], after);
        let patched = lines.join("\n");

        let tokens = lexer::lex_with_profile(&patched, self.opts.profile).ok()?;
        let mut program = parser::parse_with_profile(&tokens, self.opts.profile).ok()?;
        let graph = module_graph::load_module_graph_with_overlay(
            &mut program,
            &self.opts,
            self.entry_file.as_deref(),
            &mut |path| self.buffers.get(path).map(|s| s.to_string()),
        )
        .ok()?;
        let analysis = infer::analyze_with_options(&program, &self.opts, &graph).ok()?;
        Some(GoodSnapshot {
            program,
            module_graph: graph,
            analysis,
        })
    }

    fn complete_colon_path(&self, segs: &[String], prefix: &str) -> Vec<CompletionCandidate> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        // 1. `rust::...` or imported alias for a `rust::` crate
        if segs.first().map(String::as_str) == Some("rust") {
            if segs.len() == 1 {
                for name in self.rust_crates.keys() {
                    if name.starts_with(prefix) && seen.insert(name.clone()) {
                        out.push(CompletionCandidate {
                            label: name.clone(),
                            kind: 9, // Module
                            detail: Some("rust crate".to_string()),
                            documentation: None,
                        });
                    }
                }
                for std_name in ["std", "core", "alloc"] {
                    if std_name.starts_with(prefix) && seen.insert(std_name.to_string()) {
                        out.push(CompletionCandidate {
                            label: std_name.to_string(),
                            kind: 9,
                            detail: Some("rust stdlib".to_string()),
                            documentation: None,
                        });
                    }
                }
            } else {
                let crate_name = segs[1].replace('-', "_");
                let sub_prefix = segs[1..].join("::");
                self.collect_rust_crate_completions(
                    &crate_name,
                    &sub_prefix,
                    prefix,
                    &mut seen,
                    &mut out,
                );
            }
            return out;
        }

        // Check if `segs[0]` is an imported `rust::...` alias or sub-module
        if let Some(prog) = self.program() {
            for decl in &prog.imports {
                if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(crate_seg) = decl.sub_path.first()
                {
                    let crate_name = crate_seg.replace('-', "_");
                    let alias = match &decl.spec {
                        ImportSpec::Module { alias: Some(a) } => a.as_str(),
                        ImportSpec::Module { alias: None } => {
                            decl.sub_path.last().map(String::as_str).unwrap_or("")
                        }
                        _ => "",
                    };
                    if alias == segs[0] {
                        let mut full = decl.sub_path.clone();
                        full[0] = crate_name.clone();
                        full.extend(segs[1..].iter().cloned());
                        let sub_prefix = full.join("::");
                        self.collect_rust_crate_completions(
                            &crate_name,
                            &sub_prefix,
                            prefix,
                            &mut seen,
                            &mut out,
                        );
                    }
                }
            }
        }

        // 2. `std::` / `std::aoc::` / `std::vis::` / `vis::`
        if segs.first().map(String::as_str) == Some("std") {
            if segs.len() == 1 {
                for sub in ["aoc", "vis", "core", "alloc", "sync", "ffi"] {
                    if sub == "vis" && self.opts.profile == CompileProfile::NoStd {
                        continue;
                    }
                    if sub.starts_with(prefix) && seen.insert(sub.to_string()) {
                        out.push(CompletionCandidate {
                            label: sub.to_string(),
                            kind: 9,
                            detail: Some(format!("std::{sub}")),
                            documentation: None,
                        });
                    }
                }
            } else if segs.get(1).map(String::as_str) == Some("aoc") {
                for &b in aoclang_core::infer::AOC_PRELUDE {
                    if b.starts_with(prefix) && seen.insert(b.to_string()) {
                        out.push(CompletionCandidate {
                            label: b.to_string(),
                            kind: 3,
                            detail: Some("std::aoc".to_string()),
                            documentation: None,
                        });
                    }
                }
            } else if segs.get(1).map(String::as_str) == Some("vis")
                && self.opts.profile != CompileProfile::NoStd
            {
                push_vis_namespace_completions(prefix, &mut seen, &mut out);
            }
        }
        if segs.len() == 1 && self.opts.profile != CompileProfile::NoStd {
            let has_vis = self
                .program()
                .is_some_and(|p| is_imported_vis_alias(p, &segs[0]))
                || self
                    .try_parse_imports_only()
                    .is_some_and(|p| is_imported_vis_alias(&p, &segs[0]));
            if has_vis {
                push_vis_namespace_completions(prefix, &mut seen, &mut out);
            }
        }

        // 3. Imported local module (`math::...` or alias `m::...`, and `m::Type::...`)
        if let (Some(prog), Some(graph)) = (self.program(), self.graph()) {
            for (idx, decl) in prog.imports.iter().enumerate() {
                if let ImportRoot::Local(rel) = &decl.root
                    && decl.sub_path.is_empty()
                    && let ImportSpec::Module { alias } = &decl.spec
                    && let Some(&mod_id) = graph.root_imports.get(&idx)
                    && let Some(loaded) = graph.modules.get(mod_id)
                {
                    let mod_alias = alias.as_deref().unwrap_or_else(|| {
                        Path::new(rel)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                    });
                    if segs.len() == 1 && segs[0] == mod_alias {
                        self.collect_module_pub_items(
                            loaded,
                            self.current_analysis(),
                            prefix,
                            &mut seen,
                            &mut out,
                        );
                    } else if segs.len() == 2
                        && segs[0] == mod_alias
                        && self.is_within_allowed_roots(&loaded.path)
                        && let Some(good) = &self.good
                        && let Some((target_mid, orig_name)) =
                            resolve_exported_item_in_module(graph, loaded.id, &segs[1])
                        && graph
                            .modules
                            .get(target_mid)
                            .is_some_and(|m| self.is_within_allowed_roots(&m.path))
                    {
                        if let Some(edef) =
                            good.analysis.enum_defs.values().find(|e| {
                                e.module_id == target_mid && e.name == orig_name && e.is_pub
                            })
                        {
                            push_enum_colon_completions(
                                &good.analysis,
                                edef,
                                prefix,
                                &mut seen,
                                &mut out,
                            );
                        }
                        if let Some(sdef) =
                            good.analysis.struct_defs.values().find(|s| {
                                s.module_id == target_mid && s.name == orig_name && s.is_pub
                            })
                        {
                            push_struct_colon_completions(
                                &good.analysis,
                                sdef,
                                prefix,
                                &mut seen,
                                &mut out,
                            );
                        }
                    }
                }
            }
        }

        // 4. `.aocmeta` modules (`ExternEnv`)
        for meta in &self.opts.extern_metas {
            if segs.len() == 1 && segs[0] == meta.module_name {
                for f in &meta.fns {
                    if f.is_method_of.is_none()
                        && f.name.starts_with(prefix)
                        && seen.insert(f.name.clone())
                    {
                        let params = f
                            .params
                            .iter()
                            .map(|p| format!("{}: {}", p.name, p.canonical_type))
                            .collect::<Vec<_>>()
                            .join(", ");
                        out.push(CompletionCandidate {
                            label: f.name.clone(),
                            kind: 3,
                            detail: Some(format!("fn({params}) -> {}", f.ret)),
                            documentation: None,
                        });
                    }
                }
                for c in &meta.consts {
                    if c.name.starts_with(prefix) && seen.insert(c.name.clone()) {
                        out.push(CompletionCandidate {
                            label: c.name.clone(),
                            kind: 21,
                            detail: Some(c.canonical_type.clone()),
                            documentation: None,
                        });
                    }
                }
                for s in &meta.structs {
                    if s.name.starts_with(prefix) && seen.insert(s.name.clone()) {
                        out.push(CompletionCandidate {
                            label: s.name.clone(),
                            kind: 22,
                            detail: Some("struct".to_string()),
                            documentation: None,
                        });
                    }
                }
                for e in &meta.enums {
                    if e.name.starts_with(prefix) && seen.insert(e.name.clone()) {
                        out.push(CompletionCandidate {
                            label: e.name.clone(),
                            kind: 13,
                            detail: Some("enum".to_string()),
                            documentation: None,
                        });
                    }
                }
            }
        }

        // 5. Enum variants / Struct static `impl` methods (`MyEnum::...`, `Point::...`)
        if let Some(good) = &self.good
            && segs.len() == 1
        {
            let type_name = &segs[0];
            if let Some(edef) = resolve_enum_def_by_name(&good.program, good, type_name) {
                push_enum_colon_completions(&good.analysis, edef, prefix, &mut seen, &mut out);
            }
            if let Some(sdef) = resolve_struct_def_by_name(&good.program, good, type_name) {
                push_struct_colon_completions(&good.analysis, sdef, prefix, &mut seen, &mut out);
            }
        }

        out
    }

    fn collect_rust_crate_completions(
        &self,
        crate_name: &str,
        sub_prefix: &str,
        prefix: &str,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<CompletionCandidate>,
    ) {
        let Some((rm, _)) = self.rust_crates.get(crate_name) else {
            return;
        };
        let path_prefix = format!("{sub_prefix}::");
        let mut add_matching_path = |full_path: &str, kind: u32, detail: Option<String>| {
            let Some(tail) = full_path.strip_prefix(&path_prefix) else {
                return;
            };
            let next_seg = tail.split("::").next().unwrap_or("");
            if next_seg.is_empty() || !next_seg.starts_with(prefix) {
                return;
            }
            if tail.contains("::") {
                if seen.insert(next_seg.to_string()) {
                    out.push(CompletionCandidate {
                        label: next_seg.to_string(),
                        kind: 9, // Module
                        detail: Some(format!("{sub_prefix}::{next_seg}")),
                        documentation: None,
                    });
                }
            } else if seen.insert(next_seg.to_string()) {
                out.push(CompletionCandidate {
                    label: next_seg.to_string(),
                    kind,
                    detail,
                    documentation: None,
                });
            }
        };

        for f in &rm.fns {
            add_matching_path(&f.path, 3, Some(format_rust_fn_sig(f)));
        }
        for s in &rm.structs {
            add_matching_path(&s.path, 22, Some(format!("rust struct {}", s.name)));
            for m in &s.methods {
                add_matching_path(&m.path, 3, Some(format_rust_fn_sig(m)));
            }
        }
        for e in &rm.enums {
            add_matching_path(&e.path, 13, Some(format!("rust enum {}", e.name)));
            for v in &e.variants {
                let vpath = format!("{}::{}", e.path, v.name);
                add_matching_path(&vpath, 20, Some(format!("{}::{}", e.name, v.name)));
            }
        }
        for (alias_path, target_path) in &rm.reexports {
            add_matching_path(alias_path, 6, Some(format!("reexport -> {target_path}")));
        }
        for (tpath, target) in &rm.type_aliases {
            add_matching_path(tpath, 7, Some(format!("type = {target}")));
        }
        for (cpath, cty) in &rm.consts {
            add_matching_path(cpath, 21, Some(cty.clone()));
        }
        for mac in &rm.macros {
            let full = if mac.contains("::") {
                mac.clone()
            } else {
                format!("{crate_name}::{mac}")
            };
            add_matching_path(&full, 3, Some("macro!".to_string()));
        }
    }

    fn collect_module_pub_items(
        &self,
        loaded: &LoadedModule,
        analysis: Option<&Analysis>,
        prefix: &str,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<CompletionCandidate>,
    ) {
        if !self.is_within_allowed_roots(&loaded.path) {
            return;
        }
        for item in &loaded.program.items {
            match item {
                TopItem::Fn { is_pub: true, stmt } => {
                    if let StmtKind::FnDef { name, .. } = &stmt.kind
                        && name.starts_with(prefix)
                        && seen.insert(name.clone())
                    {
                        let detail = analysis
                            .and_then(|a| format_fn_sig_short(a, &Scope::Module(loaded.id), name))
                            .or_else(|| Some("pub fn".to_string()));
                        out.push(CompletionCandidate {
                            label: name.clone(),
                            kind: 3,
                            detail,
                            documentation: None,
                        });
                    }
                }
                TopItem::Struct(s) if s.is_pub => {
                    if s.name.starts_with(prefix) && seen.insert(s.name.clone()) {
                        out.push(CompletionCandidate {
                            label: s.name.clone(),
                            kind: 22,
                            detail: Some(format!("pub struct {}", s.name)),
                            documentation: None,
                        });
                    }
                }
                TopItem::Union(u) if u.is_pub => {
                    if u.name.starts_with(prefix) && seen.insert(u.name.clone()) {
                        out.push(CompletionCandidate {
                            label: u.name.clone(),
                            kind: 22,
                            detail: Some(format!("pub union {}", u.name)),
                            documentation: None,
                        });
                    }
                }
                TopItem::Bitfield(b) if b.is_pub => {
                    if b.name.starts_with(prefix) && seen.insert(b.name.clone()) {
                        out.push(CompletionCandidate {
                            label: b.name.clone(),
                            kind: 22,
                            detail: Some(format!("pub bitfield {}", b.name)),
                            documentation: None,
                        });
                    }
                }
                TopItem::Enum(e) if e.is_pub => {
                    if e.name.starts_with(prefix) && seen.insert(e.name.clone()) {
                        out.push(CompletionCandidate {
                            label: e.name.clone(),
                            kind: 13,
                            detail: Some(format!("pub enum {}", e.name)),
                            documentation: None,
                        });
                    }
                }
                TopItem::Const(c) if c.is_pub => {
                    if c.name.starts_with(prefix) && seen.insert(c.name.clone()) {
                        out.push(CompletionCandidate {
                            label: c.name.clone(),
                            kind: 21,
                            detail: Some("pub const".to_string()),
                            documentation: None,
                        });
                    }
                }
                TopItem::TypeAlias(ta)
                    if ta.is_pub && ta.name.starts_with(prefix) && seen.insert(ta.name.clone()) =>
                {
                    out.push(CompletionCandidate {
                        label: ta.name.clone(),
                        kind: 7,
                        detail: Some(format!("pub type = {}", format_type_expr(&ta.target))),
                        documentation: None,
                    });
                }
                _ => {}
            }
        }
    }

    fn complete_type_annotation(&self, line: u32, prefix: &str) -> Vec<CompletionCandidate> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        // 1. User-defined types (structs, unions, bitfields, enums, type aliases, extern opaque types)
        self.collect_local_user_types(line, prefix, &mut seen, &mut out);

        // 2. Imported types & aliases (`import ./m::{T, T as U}`, `import ./m::T as U`, `import ./m::*`, `use vis::{VisScene as Scene}`, `import rust::...`)
        self.collect_imported_type_completions(prefix, &mut seen, &mut out);

        // 3. Built-in profile-appropriate types (`int`, `bool`, `List`, `Result`, `Grid`, `VisScene`, ...)
        for (name, doc) in builtins::builtin_types(&self.opts) {
            if name.starts_with(prefix) && seen.insert(name.to_string()) {
                out.push(CompletionCandidate {
                    label: name.to_string(),
                    kind: 7, // Class / Type
                    detail: Some("type".to_string()),
                    documentation: Some(doc.to_string()),
                });
            }
        }

        out
    }

    fn collect_local_user_types(
        &self,
        line: u32,
        prefix: &str,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<CompletionCandidate>,
    ) {
        if let Some(good) = &self.good {
            let analysis = &good.analysis;
            for sdef in analysis.struct_defs.values() {
                if sdef.module_id == ROOT_MODULE_ID
                    && sdef.name.starts_with(prefix)
                    && seen.insert(sdef.name.clone())
                {
                    let kw = if sdef.is_union {
                        "union"
                    } else if sdef.is_bitfield {
                        "bitfield"
                    } else {
                        "struct"
                    };
                    out.push(CompletionCandidate {
                        label: sdef.name.clone(),
                        kind: 22,
                        detail: Some(format!("{kw} {}", sdef.name)),
                        documentation: None,
                    });
                }
            }
            for edef in analysis.enum_defs.values() {
                if edef.module_id == ROOT_MODULE_ID
                    && edef.name.starts_with(prefix)
                    && seen.insert(edef.name.clone())
                {
                    out.push(CompletionCandidate {
                        label: edef.name.clone(),
                        kind: 13,
                        detail: Some(format!("enum {}", edef.name)),
                        documentation: None,
                    });
                }
            }
        }

        let patched_prog = if self.latest_program.is_none() {
            self.try_parse_with_line_replaced_by_pass(line)
        } else {
            None
        };
        let progs: Vec<&Program> = [
            self.latest_program.as_ref(),
            patched_prog.as_ref(),
            self.good.as_ref().map(|g| &g.program),
        ]
        .into_iter()
        .flatten()
        .collect();
        for prog in progs {
            for item in &prog.items {
                match item {
                    TopItem::Struct(s)
                        if s.name.starts_with(prefix) && seen.insert(s.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: s.name.clone(),
                            kind: 22,
                            detail: Some(format!("struct {}", s.name)),
                            documentation: None,
                        });
                    }
                    TopItem::Union(u)
                        if u.name.starts_with(prefix) && seen.insert(u.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: u.name.clone(),
                            kind: 22,
                            detail: Some(format!("union {}", u.name)),
                            documentation: None,
                        });
                    }
                    TopItem::Bitfield(b)
                        if b.name.starts_with(prefix) && seen.insert(b.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: b.name.clone(),
                            kind: 22,
                            detail: Some(format!("bitfield {}", b.name)),
                            documentation: None,
                        });
                    }
                    TopItem::Enum(e)
                        if e.name.starts_with(prefix) && seen.insert(e.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: e.name.clone(),
                            kind: 13,
                            detail: Some(format!("enum {}", e.name)),
                            documentation: None,
                        });
                    }
                    TopItem::TypeAlias(ta)
                        if ta.name.starts_with(prefix) && seen.insert(ta.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: ta.name.clone(),
                            kind: 7,
                            detail: Some(format!("type = {}", format_type_expr(&ta.target))),
                            documentation: None,
                        });
                    }
                    TopItem::Extern(eb) => {
                        for ei in &eb.items {
                            if let aoclang_core::ast::ExternItem::Type { name, .. } = ei
                                && name.starts_with(prefix)
                                && seen.insert(name.clone())
                            {
                                out.push(CompletionCandidate {
                                    label: name.clone(),
                                    kind: 7,
                                    detail: Some("extern type".to_string()),
                                    documentation: None,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Line-based recovery catches declarations even in cold or mid-edit syntax-error buffers
        for (kw, name) in scan_source_type_decls(&self.source) {
            if name.starts_with(prefix) && seen.insert(name.clone()) {
                let kind = match kw {
                    "enum" => 13,
                    "type" => 7,
                    _ => 22,
                };
                out.push(CompletionCandidate {
                    label: name.clone(),
                    kind,
                    detail: Some(format!("{kw} {name}")),
                    documentation: None,
                });
            }
        }
    }

    fn collect_imported_type_completions(
        &self,
        prefix: &str,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<CompletionCandidate>,
    ) {
        let imports_fallback = if self.latest_program.is_none() {
            self.try_parse_imports_only()
        } else {
            None
        };
        let Some(prog) = self
            .latest_program
            .as_ref()
            .or(imports_fallback.as_ref())
            .or_else(|| self.program())
        else {
            return;
        };
        let graph = self.latest_graph.as_ref();

        for (idx, decl) in prog.imports.iter().enumerate() {
            match &decl.root {
                ImportRoot::Local(rel) => {
                    let loaded = graph
                        .and_then(|g| g.root_imports.get(&idx))
                        .and_then(|&mid| graph.and_then(|g| g.modules.get(mid)))
                        .filter(|l| self.is_within_allowed_roots(&l.path));
                    let disk_prog = if loaded.is_none() {
                        resolve_local_import_file_with_buffers(
                            rel,
                            self.entry_file.as_deref().and_then(|p| p.parent()),
                            &self.opts.import_roots,
                            &self.buffers,
                        )
                        .and_then(|p| {
                            let raw = self.read_module_source(&p)?;
                            let toks = lexer::lex_with_profile(&raw, CompileProfile::Core).ok()?;
                            parser::parse_with_profile(&toks, CompileProfile::Core).ok()
                        })
                    } else {
                        None
                    };
                    let mod_prog = loaded.map(|l| &l.program).or(disk_prog.as_ref());

                    match (&decl.sub_path[..], &decl.spec) {
                        ([], ImportSpec::Items(items)) => {
                            for it in items {
                                let Some(orig) = it.path.last() else {
                                    continue;
                                };
                                let local = it.alias.as_deref().unwrap_or(orig);
                                if !local.starts_with(prefix) {
                                    continue;
                                }
                                if let Some(mp) = mod_prog {
                                    if let Some((kind, detail)) =
                                        item_type_kind_in_program(mp, orig)
                                        && seen.insert(local.to_string())
                                    {
                                        out.push(CompletionCandidate {
                                            label: local.to_string(),
                                            kind,
                                            detail: Some(detail),
                                            documentation: None,
                                        });
                                    }
                                } else if local.chars().next().is_some_and(char::is_uppercase)
                                    && seen.insert(local.to_string())
                                {
                                    out.push(CompletionCandidate {
                                        label: local.to_string(),
                                        kind: 7,
                                        detail: Some(format!("imported from {rel}")),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        ([orig], ImportSpec::Module { alias }) => {
                            let local = alias.as_deref().unwrap_or(orig);
                            if local.starts_with(prefix) {
                                if let Some(mp) = mod_prog {
                                    if let Some((kind, detail)) =
                                        item_type_kind_in_program(mp, orig)
                                        && seen.insert(local.to_string())
                                    {
                                        out.push(CompletionCandidate {
                                            label: local.to_string(),
                                            kind,
                                            detail: Some(detail),
                                            documentation: None,
                                        });
                                    }
                                } else if seen.insert(local.to_string()) {
                                    out.push(CompletionCandidate {
                                        label: local.to_string(),
                                        kind: 7,
                                        detail: Some(format!("imported from {rel}")),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        ([], ImportSpec::Glob) => {
                            if let Some(mp) = mod_prog {
                                for item in &mp.items {
                                    match item {
                                        TopItem::Struct(s)
                                            if s.is_pub
                                                && s.name.starts_with(prefix)
                                                && seen.insert(s.name.clone()) =>
                                        {
                                            out.push(CompletionCandidate {
                                                label: s.name.clone(),
                                                kind: 22,
                                                detail: Some(format!("pub struct {}", s.name)),
                                                documentation: None,
                                            });
                                        }
                                        TopItem::Union(u)
                                            if u.is_pub
                                                && u.name.starts_with(prefix)
                                                && seen.insert(u.name.clone()) =>
                                        {
                                            out.push(CompletionCandidate {
                                                label: u.name.clone(),
                                                kind: 22,
                                                detail: Some(format!("pub union {}", u.name)),
                                                documentation: None,
                                            });
                                        }
                                        TopItem::Bitfield(b)
                                            if b.is_pub
                                                && b.name.starts_with(prefix)
                                                && seen.insert(b.name.clone()) =>
                                        {
                                            out.push(CompletionCandidate {
                                                label: b.name.clone(),
                                                kind: 22,
                                                detail: Some(format!("pub bitfield {}", b.name)),
                                                documentation: None,
                                            });
                                        }
                                        TopItem::Enum(e)
                                            if e.is_pub
                                                && e.name.starts_with(prefix)
                                                && seen.insert(e.name.clone()) =>
                                        {
                                            out.push(CompletionCandidate {
                                                label: e.name.clone(),
                                                kind: 13,
                                                detail: Some(format!("pub enum {}", e.name)),
                                                documentation: None,
                                            });
                                        }
                                        TopItem::TypeAlias(ta)
                                            if ta.is_pub
                                                && ta.name.starts_with(prefix)
                                                && seen.insert(ta.name.clone()) =>
                                        {
                                            out.push(CompletionCandidate {
                                                label: ta.name.clone(),
                                                kind: 7,
                                                detail: Some(format!(
                                                    "pub type = {}",
                                                    format_type_expr(&ta.target)
                                                )),
                                                documentation: None,
                                            });
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        ([], ImportSpec::Module { alias }) => {
                            let mod_name = alias.as_deref().unwrap_or_else(|| {
                                Path::new(rel)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("")
                            });
                            if !mod_name.is_empty()
                                && mod_name.starts_with(prefix)
                                && seen.insert(mod_name.to_string())
                            {
                                out.push(CompletionCandidate {
                                    label: mod_name.to_string(),
                                    kind: 9,
                                    detail: Some("module".to_string()),
                                    documentation: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                ImportRoot::Package(pkg)
                    if self.opts.profile != CompileProfile::NoStd
                        && (pkg == "vis"
                            || (pkg == "std"
                                && decl.sub_path.first().map(String::as_str) == Some("vis"))) =>
                {
                    let sub = if pkg == "vis" {
                        decl.sub_path.as_slice()
                    } else {
                        &decl.sub_path[1..]
                    };
                    match (sub, &decl.spec) {
                        ([], ImportSpec::Items(items)) => {
                            for it in items {
                                if let [name] = it.path.as_slice()
                                    && name == "VisScene"
                                {
                                    let local = it.alias.as_deref().unwrap_or("VisScene");
                                    if local.starts_with(prefix) && seen.insert(local.to_string()) {
                                        out.push(CompletionCandidate {
                                            label: local.to_string(),
                                            kind: 7,
                                            detail: Some("type VisScene".to_string()),
                                            documentation: Some(
                                                "Opaque handle to an open visualization scene."
                                                    .to_string(),
                                            ),
                                        });
                                    }
                                }
                            }
                        }
                        ([name], ImportSpec::Module { alias }) if name == "VisScene" => {
                            let local = alias.as_deref().unwrap_or("VisScene");
                            if local.starts_with(prefix) && seen.insert(local.to_string()) {
                                out.push(CompletionCandidate {
                                    label: local.to_string(),
                                    kind: 7,
                                    detail: Some("type VisScene".to_string()),
                                    documentation: Some(
                                        "Opaque handle to an open visualization scene.".to_string(),
                                    ),
                                });
                            }
                        }
                        ([], ImportSpec::Module { alias }) => {
                            let local = alias.as_deref().unwrap_or("vis");
                            if local.starts_with(prefix) && seen.insert(local.to_string()) {
                                out.push(CompletionCandidate {
                                    label: local.to_string(),
                                    kind: 9,
                                    detail: Some("std::vis".to_string()),
                                    documentation: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                ImportRoot::Package(pkg) if pkg == "rust" => {
                    if let Some(crate_seg) = decl.sub_path.first() {
                        let crate_name = crate_seg.replace('-', "_");
                        match &decl.spec {
                            ImportSpec::Items(items) => {
                                for it in items {
                                    let local = it
                                        .alias
                                        .as_deref()
                                        .or_else(|| it.path.last().map(String::as_str))
                                        .unwrap_or("");
                                    if !local.is_empty()
                                        && local.starts_with(prefix)
                                        && seen.insert(local.to_string())
                                    {
                                        out.push(CompletionCandidate {
                                            label: local.to_string(),
                                            kind: 7,
                                            detail: Some(format!("rust::{crate_name}")),
                                            documentation: None,
                                        });
                                    }
                                }
                            }
                            ImportSpec::Module { alias } => {
                                let local = alias
                                    .as_deref()
                                    .or_else(|| decl.sub_path.last().map(String::as_str))
                                    .unwrap_or("");
                                if !local.is_empty()
                                    && local.starts_with(prefix)
                                    && seen.insert(local.to_string())
                                {
                                    out.push(CompletionCandidate {
                                        label: local.to_string(),
                                        kind: 9,
                                        detail: Some(format!("rust::{}", decl.sub_path.join("::"))),
                                        documentation: None,
                                    });
                                }
                            }
                            ImportSpec::Glob => {
                                let sub = decl.sub_path.join("::");
                                self.collect_rust_crate_completions(
                                    &crate_name,
                                    &sub,
                                    prefix,
                                    seen,
                                    out,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn complete_general(&self, line: u32, prefix: &str) -> Vec<CompletionCandidate> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        if let Some(good) = &self.good {
            let analysis = &good.analysis;
            let scope = enclosing_scope(&good.program, Some(analysis), line, self.opts.profile);

            // Variables in enclosing scope + Common / Module root
            for ((vscope, vname), ty) in &analysis.vars {
                if vname.contains('λ') || vname.starts_with("__") {
                    continue;
                }
                let in_scope = *vscope == scope
                    || matches!(vscope, Scope::Common | Scope::Module(ROOT_MODULE_ID));
                if !in_scope {
                    continue;
                }
                let base = vname.split('#').next().unwrap_or(vname);
                if base.is_empty() || base == "_" || !base.starts_with(prefix) {
                    continue;
                }
                if seen.insert(base.to_string()) {
                    let resolved = analysis.table.resolve(ty);
                    let is_const = analysis.constants.contains(base);
                    out.push(CompletionCandidate {
                        label: base.to_string(),
                        kind: if is_const { 21 } else { 6 }, // Constant / Variable
                        detail: Some(format_type(&resolved, &analysis.type_names)),
                        documentation: None,
                    });
                }
            }

            // Functions
            for (fscope, fname) in analysis.functions.keys() {
                if fname.contains('λ') || fname.starts_with("__") {
                    continue;
                }
                if matches!(fscope, Scope::ModFn { module_id, .. } | Scope::Module(module_id) if *module_id != ROOT_MODULE_ID)
                {
                    continue;
                }
                if fname.starts_with(prefix) && seen.insert(fname.clone()) {
                    out.push(CompletionCandidate {
                        label: fname.clone(),
                        kind: 3, // Function
                        detail: format_fn_sig_short(analysis, fscope, fname),
                        documentation: None,
                    });
                }
            }
        } else if let Some(prog) = self.program() {
            // Partial AST fallback when type inference failed
            for item in &prog.items {
                match item {
                    TopItem::Fn { stmt, .. } => {
                        if let StmtKind::FnDef { name, .. } = &stmt.kind
                            && name.starts_with(prefix)
                            && seen.insert(name.clone())
                        {
                            out.push(CompletionCandidate {
                                label: name.clone(),
                                kind: 3,
                                detail: Some("fn".to_string()),
                                documentation: None,
                            });
                        }
                    }
                    TopItem::Const(c)
                        if c.name.starts_with(prefix) && seen.insert(c.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: c.name.clone(),
                            kind: 21,
                            detail: Some("const".to_string()),
                            documentation: None,
                        });
                    }
                    _ => {}
                }
            }
        }

        // All local user types (structs, unions, bitfields, enums, type aliases, extern opaque types)
        self.collect_local_user_types(line, prefix, &mut seen, &mut out);

        // Imported items brought directly into scope via `import ./foo.{a, b as c}`, `import ./foo::T as U`, or `*`
        let imports_fallback = if self.latest_program.is_none() {
            self.try_parse_imports_only()
        } else {
            None
        };
        if let Some(prog) = self
            .latest_program
            .as_ref()
            .or(imports_fallback.as_ref())
            .or_else(|| self.program())
        {
            let active_graph = if self.latest_program.is_some() {
                self.graph()
            } else {
                None
            };
            for (idx, decl) in prog.imports.iter().enumerate() {
                if let ImportRoot::Local(_) = &decl.root
                    && let Some(graph) = active_graph
                    && let Some(&mod_id) = graph.root_imports.get(&idx)
                    && let Some(loaded) = graph.modules.get(mod_id)
                    && self.is_within_allowed_roots(&loaded.path)
                {
                    let mod_file = loaded
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    match (&decl.sub_path[..], &decl.spec) {
                        ([], ImportSpec::Items(items)) => {
                            for it in items {
                                let orig = it.path.last().map(String::as_str).unwrap_or("");
                                let local_name = it.alias.as_deref().unwrap_or(orig);
                                if !local_name.is_empty()
                                    && local_name.starts_with(prefix)
                                    && seen.insert(local_name.to_string())
                                {
                                    let (kind, detail) =
                                        item_kind_in_program(&loaded.program, orig).unwrap_or_else(
                                            || (3, format!("imported from {mod_file}")),
                                        );
                                    out.push(CompletionCandidate {
                                        label: local_name.to_string(),
                                        kind,
                                        detail: Some(detail),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        ([orig], ImportSpec::Module { alias }) => {
                            let local_name = alias.as_deref().unwrap_or(orig);
                            if !local_name.is_empty()
                                && local_name.starts_with(prefix)
                                && seen.insert(local_name.to_string())
                            {
                                let (kind, detail) = item_kind_in_program(&loaded.program, orig)
                                    .unwrap_or_else(|| (3, format!("imported from {mod_file}")));
                                out.push(CompletionCandidate {
                                    label: local_name.to_string(),
                                    kind,
                                    detail: Some(detail),
                                    documentation: None,
                                });
                            }
                        }
                        ([], ImportSpec::Glob) => {
                            self.collect_module_pub_items(
                                loaded,
                                self.current_analysis(),
                                prefix,
                                &mut seen,
                                &mut out,
                            );
                        }
                        ([], ImportSpec::Module { alias }) => {
                            let mod_name = alias.as_deref().unwrap_or_else(|| {
                                loaded
                                    .path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("")
                            });
                            if !mod_name.is_empty()
                                && mod_name.starts_with(prefix)
                                && seen.insert(mod_name.to_string())
                            {
                                out.push(CompletionCandidate {
                                    label: mod_name.to_string(),
                                    kind: 9,
                                    detail: Some("module".to_string()),
                                    documentation: None,
                                });
                            }
                        }
                        _ => {}
                    }
                } else if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(crate_seg) = decl.sub_path.first()
                {
                    let crate_name = crate_seg.replace('-', "_");
                    match &decl.spec {
                        ImportSpec::Items(items) => {
                            for it in items {
                                let local_name = it
                                    .alias
                                    .as_deref()
                                    .or_else(|| it.path.last().map(String::as_str))
                                    .unwrap_or("");
                                if !local_name.is_empty()
                                    && local_name.starts_with(prefix)
                                    && seen.insert(local_name.to_string())
                                {
                                    out.push(CompletionCandidate {
                                        label: local_name.to_string(),
                                        kind: 6,
                                        detail: Some(format!("rust::{crate_name}")),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        ImportSpec::Module { alias } => {
                            let mod_name = alias
                                .as_deref()
                                .or_else(|| decl.sub_path.last().map(String::as_str))
                                .unwrap_or("");
                            if !mod_name.is_empty()
                                && mod_name.starts_with(prefix)
                                && seen.insert(mod_name.to_string())
                            {
                                out.push(CompletionCandidate {
                                    label: mod_name.to_string(),
                                    kind: 9,
                                    detail: Some(format!("rust::{}", decl.sub_path.join("::"))),
                                    documentation: None,
                                });
                            }
                        }
                        ImportSpec::Glob => {
                            let sub = decl.sub_path.join("::");
                            self.collect_rust_crate_completions(
                                &crate_name,
                                &sub,
                                prefix,
                                &mut seen,
                                &mut out,
                            );
                        }
                    }
                }
            }
        }

        let mut vis_glob = false;
        let mut aoc_glob = false;
        if self.opts.profile != CompileProfile::NoStd
            && let Some(prog) = self.program().or(imports_fallback.as_ref())
        {
            for decl in &prog.imports {
                let (is_vis, path) = match &decl.root {
                    ImportRoot::Package(pkg) if pkg == "vis" => (true, decl.sub_path.as_slice()),
                    ImportRoot::Package(pkg) if pkg == "std" => match decl.sub_path.split_first() {
                        Some((name, path)) if name == "vis" || name == "aoc" => {
                            (name == "vis", path)
                        }
                        _ => continue,
                    },
                    _ => continue,
                };
                let mut add_item = |name: &str, alias: Option<&str>| {
                    let local = alias.unwrap_or(name);
                    if !local.starts_with(prefix) || seen.contains(local) {
                        return;
                    }
                    let (kind, detail, doc) = if is_vis && name == "VisScene" {
                        (7, "type VisScene", None)
                    } else {
                        let entry = if is_vis {
                            builtins::lookup_vis_op(name)
                        } else {
                            builtins::lookup_builtin(name, &CompileOptions::aoc_default())
                        };
                        let Some(entry) = entry else { return };
                        (
                            if entry.is_const { 21 } else { 3 },
                            entry.signature,
                            Some(entry.doc.to_owned()),
                        )
                    };
                    seen.insert(local.to_owned());
                    out.push(CompletionCandidate {
                        label: local.to_owned(),
                        kind,
                        detail: Some(detail.to_owned()),
                        documentation: doc,
                    });
                };
                match (path, &decl.spec) {
                    ([], ImportSpec::Items(items)) => {
                        for it in items {
                            if let [name] = it.path.as_slice() {
                                add_item(name, it.alias.as_deref());
                            }
                        }
                    }
                    ([name], ImportSpec::Module { alias }) => add_item(name, alias.as_deref()),
                    ([], ImportSpec::Glob) if !is_vis => aoc_glob = true,
                    ([], spec) if is_vis => {
                        let name = match spec {
                            ImportSpec::Module { alias } => alias.as_deref().unwrap_or("vis"),
                            ImportSpec::Glob => {
                                vis_glob = true;
                                "vis"
                            }
                            _ => continue,
                        };
                        if name.starts_with(prefix) && seen.insert(name.to_owned()) {
                            out.push(CompletionCandidate {
                                label: name.to_owned(),
                                kind: 9,
                                detail: Some("std::vis".into()),
                                documentation: None,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }

        // Profile-aware builtins
        let mut completion_opts = self.opts.clone();
        if aoc_glob {
            completion_opts.profile = CompileProfile::Aoc;
        }
        for b in builtins::active_builtins(&completion_opts) {
            if b.name.starts_with(prefix) && seen.insert(b.name.to_string()) {
                out.push(CompletionCandidate {
                    label: b.name.to_string(),
                    kind: if b.is_const { 21 } else { 3 },
                    detail: Some(b.signature.to_string()),
                    documentation: Some(b.doc.to_string()),
                });
            }
        }

        if vis_glob {
            push_vis_namespace_completions(prefix, &mut seen, &mut out);
        }

        // Keywords
        const SHARED_KW: &[&str] = &[
            "if", "elif", "else", "while", "for", "in", "fn", "return", "break", "continue",
            "pass", "assert", "and", "or", "not", "null", "true", "false", "match", "case",
            "const", "do", "it",
        ];
        for &kw in SHARED_KW {
            if kw.starts_with(prefix) && seen.insert(kw.to_string()) {
                out.push(CompletionCandidate {
                    label: kw.to_string(),
                    kind: 14, // Keyword
                    detail: Some("keyword".to_string()),
                    documentation: None,
                });
            }
        }
        if matches!(
            self.opts.profile,
            CompileProfile::Core | CompileProfile::NoStd
        ) {
            const CORE_KW: &[&str] = &[
                "import", "pub", "struct", "enum", "impl", "unsafe", "extern", "when", "type",
                "as", "let", "mut", "async", "await", "test", "Result", "Ok", "Err", "Bytes",
            ];
            for &kw in CORE_KW {
                if kw.starts_with(prefix) && seen.insert(kw.to_string()) {
                    out.push(CompletionCandidate {
                        label: kw.to_string(),
                        kind: if matches!(kw, "Result" | "Bytes") {
                            7
                        } else {
                            14
                        },
                        detail: Some("core".to_string()),
                        documentation: None,
                    });
                }
            }
        } else {
            for kw in ["common", "part1", "part2", "use", "import", "X", "Y", "Z"] {
                if kw.starts_with(prefix) && seen.insert(kw.to_string()) {
                    out.push(CompletionCandidate {
                        label: kw.to_string(),
                        kind: if matches!(kw, "X" | "Y" | "Z") {
                            21
                        } else {
                            14
                        },
                        detail: Some("aoc".to_string()),
                        documentation: None,
                    });
                }
            }
        }

        out
    }

    pub fn definition_at(&self, line: u32, col: u32) -> Option<DefLocation> {
        let line_text = line_slice_trimmed(&self.source, line);
        let prog = self.program()?;

        // 1. Cursor on an `import` / `use` line
        if let Some(decl) = prog.imports.iter().find(|d| d.line == line) {
            return self.definition_for_import(decl, line_text, col);
        }

        let tok = word_at_col(line_text, col)?;
        let dotted = dotted_prefix_before(line_text, tok.start_col);
        let path_prefix = colon_path_before(line_text, tok.start_col);

        // 2. `rust::...` path anywhere in code
        if !path_prefix.is_empty() && path_prefix.first().map(String::as_str) == Some("rust") {
            let mut segs = path_prefix.clone();
            segs.push(tok.word.clone());
            return self.definition_in_rust_crate(&segs[1..]);
        }

        // 2.5. Field declaration line (`struct S:\n    field: T`, `union`, `bitfield`)
        if dotted.is_none()
            && path_prefix.is_empty()
            && let Some(loc) = find_field_decl_on_line(prog, &self.source, line, &tok.word)
        {
            return Some(loc);
        }

        // 2.6. Dotted member access (`s.field`, `s.method()`)
        if let Some((ref recv_str, recv_start_col)) = dotted {
            if let Some(good) = &self.good {
                let analysis = &good.analysis;
                let scope = enclosing_scope(&good.program, Some(analysis), line, self.opts.profile);
                if let Some(recv_ty) = self.resolve_dotted_receiver_type(
                    good,
                    &scope,
                    line,
                    &tok,
                    recv_str,
                    recv_start_col,
                ) {
                    match &recv_ty {
                        Type::Struct { id, .. } => {
                            if let Some(sdef) = analysis.struct_defs.get(id) {
                                if sdef.fields.iter().any(|(n, _, _)| n == &tok.word) {
                                    return self.find_field_by_module_id(
                                        &good.module_graph,
                                        sdef.module_id,
                                        &sdef.name,
                                        &tok.word,
                                    );
                                }
                                if analysis.impl_methods.contains_key(&(*id, tok.word.clone())) {
                                    return self.find_method_by_module_id(
                                        &good.module_graph,
                                        sdef.module_id,
                                        &sdef.name,
                                        &tok.word,
                                    );
                                }
                            }
                        }
                        Type::Enum { id, .. } => {
                            if let Some(edef) = analysis.enum_defs.get(id)
                                && analysis.impl_methods.contains_key(&(*id, tok.word.clone()))
                            {
                                return self.find_method_by_module_id(
                                    &good.module_graph,
                                    edef.module_id,
                                    &edef.name,
                                    &tok.word,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            return None;
        }

        // 2.7. Struct literal or match-struct pattern field (`S { field: val }`, `case S { field: p }:`)
        if path_prefix.is_empty()
            && let Some(good) = &self.good
            && let Some(loc) = self.definition_struct_field_context(good, line, &tok)
        {
            return Some(loc);
        }

        // 3. Resolved references / call targets / local bindings in current Analysis
        if self.good_is_current
            && let Some(good) = &self.good
        {
            let analysis = &good.analysis;
            if let Some(expr) =
                find_best_expr(&good.program, line_text, line, &tok, &path_prefix, false)
            {
                if let Some(resolved) = analysis.resolved_refs.get(&expr.id) {
                    match resolved {
                        ResolvedRef::ModFn { module_id, name }
                        | ResolvedRef::ModConst { module_id, name } => {
                            if let Some(loc) =
                                self.find_in_loaded_module(&good.module_graph, *module_id, name)
                            {
                                return Some(loc);
                            }
                        }
                        ResolvedRef::StructCtor { type_id } => {
                            if let Some(sdef) = analysis.struct_defs.get(type_id) {
                                return self.find_decl_by_module_id(
                                    &good.module_graph,
                                    sdef.module_id,
                                    &sdef.name,
                                );
                            }
                        }
                        ResolvedRef::EnumVariant { type_id, variant } => {
                            if let Some(edef) = analysis.enum_defs.get(type_id) {
                                return self
                                    .find_variant_by_module_id(
                                        &good.module_graph,
                                        edef.module_id,
                                        &edef.name,
                                        variant,
                                    )
                                    .or_else(|| {
                                        self.find_decl_by_module_id(
                                            &good.module_graph,
                                            edef.module_id,
                                            &edef.name,
                                        )
                                    });
                            }
                        }
                        ResolvedRef::TypeMethod { type_id, name } => {
                            if let Some(sdef) = analysis.struct_defs.get(type_id) {
                                return self.find_method_by_module_id(
                                    &good.module_graph,
                                    sdef.module_id,
                                    &sdef.name,
                                    name,
                                );
                            }
                            if let Some(edef) = analysis.enum_defs.get(type_id) {
                                return self.find_method_by_module_id(
                                    &good.module_graph,
                                    edef.module_id,
                                    &edef.name,
                                    name,
                                );
                            }
                        }
                        ResolvedRef::ExternalPath(full_path) => {
                            let segs: Vec<String> =
                                full_path.split("::").map(str::to_string).collect();
                            if let Some(loc) = self.definition_in_rust_crate(&segs) {
                                return Some(loc);
                            }
                        }
                        _ => {}
                    }
                }
                if let Some((call_scope, fn_name)) = analysis.resolved_call_targets.get(&expr.id) {
                    if let Some((tid, mname)) = parse_impl_internal_name(fn_name) {
                        if let Some(sdef) = analysis.struct_defs.get(&tid)
                            && let Some(loc) = self.find_method_by_module_id(
                                &good.module_graph,
                                sdef.module_id,
                                &sdef.name,
                                mname,
                            )
                        {
                            return Some(loc);
                        }
                        if let Some(edef) = analysis.enum_defs.get(&tid)
                            && let Some(loc) = self.find_method_by_module_id(
                                &good.module_graph,
                                edef.module_id,
                                &edef.name,
                                mname,
                            )
                        {
                            return Some(loc);
                        }
                    }
                    match call_scope {
                        Scope::Module(mid) | Scope::ModFn { module_id: mid, .. }
                            if *mid != ROOT_MODULE_ID =>
                        {
                            if let Some(loc) =
                                self.find_in_loaded_module(&good.module_graph, *mid, fn_name)
                            {
                                return Some(loc);
                            }
                        }
                        _ => {
                            if let Some(loc) =
                                find_decl_in_program(&good.program, &self.source, fn_name, false)
                            {
                                return Some(loc);
                            }
                        }
                    }
                }
                if path_prefix.is_empty()
                    && let Some(internal) = analysis.names.get(&expr.id)
                {
                    let scope =
                        enclosing_scope(&good.program, Some(analysis), line, self.opts.profile);
                    if !matches!(scope, Scope::Module(_))
                        && let Some(&decl_line) =
                            analysis.var_lines.get(&(scope.clone(), internal.clone()))
                    {
                        return Some(decl_loc_on_line(&self.source, decl_line, &tok.word));
                    }
                }
            }
        }

        // 4. Qualified `mod::sym`, `mod::Type::member`, `Enum::Variant`, `Type::method` (even if analysis had errors elsewhere)
        if !path_prefix.is_empty() {
            if let Some(graph) = self.graph() {
                let mod_name = &path_prefix[0];
                for (idx, decl) in prog.imports.iter().enumerate() {
                    if let ImportRoot::Local(rel) = &decl.root
                        && decl.sub_path.is_empty()
                        && let ImportSpec::Module { alias } = &decl.spec
                        && let Some(&mod_id) = graph.root_imports.get(&idx)
                        && let Some(loaded) = graph.modules.get(mod_id)
                    {
                        let mod_alias = alias.as_deref().unwrap_or_else(|| {
                            Path::new(rel)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                        });
                        if mod_alias == mod_name && path_prefix.len() == 1 {
                            return self.find_in_loaded_module_pub(graph, loaded.id, &tok.word);
                        }
                        if mod_alias == mod_name
                            && path_prefix.len() == 2
                            && self.is_within_allowed_roots(&loaded.path)
                            && let Some((target_mid, orig_name)) =
                                resolve_exported_item_in_module(graph, loaded.id, &path_prefix[1])
                        {
                            if let Some(loc) = self
                                .find_variant_by_module_id(graph, target_mid, &orig_name, &tok.word)
                            {
                                return Some(loc);
                            }
                            if let Some(loc) = self
                                .find_method_by_module_id(graph, target_mid, &orig_name, &tok.word)
                            {
                                return Some(loc);
                            }
                            return None;
                        }
                    } else if let ImportRoot::Package(pkg) = &decl.root
                        && pkg == "rust"
                        && let Some(crate_seg) = decl.sub_path.first()
                    {
                        let alias = match &decl.spec {
                            ImportSpec::Module { alias: Some(a) } => a.as_str(),
                            ImportSpec::Module { alias: None } => {
                                decl.sub_path.last().map(String::as_str).unwrap_or("")
                            }
                            _ => "",
                        };
                        if alias == mod_name {
                            let mut segs = decl.sub_path.clone();
                            segs[0] = crate_seg.replace('-', "_");
                            segs.extend(path_prefix[1..].iter().cloned());
                            segs.push(tok.word.clone());
                            if let Some(loc) = self.definition_in_rust_crate(&segs) {
                                return Some(loc);
                            }
                        }
                    }
                }
            }
            if path_prefix.len() == 1 {
                let type_name = &path_prefix[0];
                if let Some(loc) = find_variant_in_program(prog, &self.source, type_name, &tok.word)
                {
                    return Some(loc);
                }
                if let Some(loc) = find_method_in_program(prog, &self.source, type_name, &tok.word)
                {
                    return Some(loc);
                }
                if let Some(good) = &self.good {
                    if let Some(edef) = resolve_enum_def_by_name(&good.program, good, type_name)
                        && let Some(loc) = self.find_variant_by_module_id(
                            &good.module_graph,
                            edef.module_id,
                            &edef.name,
                            &tok.word,
                        )
                    {
                        return Some(loc);
                    }
                    if let Some(sdef) = resolve_struct_def_by_name(&good.program, good, type_name)
                        && let Some(loc) = self.find_method_by_module_id(
                            &good.module_graph,
                            sdef.module_id,
                            &sdef.name,
                            &tok.word,
                        )
                    {
                        return Some(loc);
                    }
                }
            }
            return None;
        }

        // 4.5. Local variable / parameter declaration in enclosing fn/test/part (takes precedence over imports and globals)
        if let Some(loc) = find_local_var_decl_in_program(prog, &self.source, line, &tok.word) {
            return Some(loc);
        }

        // 5. Directly imported item (`import ./foo.{bar as b}`, `import ./foo::bar as b`, `import ./foo::*`, `use vis::{VisScene as Scene}`, `import rust::...`)
        for (idx, decl) in prog.imports.iter().enumerate() {
            match &decl.root {
                ImportRoot::Local(_) => {
                    if let Some(graph) = self.graph()
                        && let Some(&mod_id) = graph.root_imports.get(&idx)
                    {
                        let matched_name = match (&decl.sub_path[..], &decl.spec) {
                            ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                                let local = it
                                    .alias
                                    .as_deref()
                                    .or_else(|| it.path.last().map(String::as_str))?;
                                if local == tok.word {
                                    it.path.last().cloned()
                                } else {
                                    None
                                }
                            }),
                            ([orig], ImportSpec::Module { alias }) => {
                                let local = alias.as_deref().unwrap_or(orig);
                                (local == tok.word).then(|| orig.clone())
                            }
                            ([], ImportSpec::Glob) => Some(tok.word.clone()),
                            _ => None,
                        };
                        if let Some(orig) = matched_name
                            && let Some(loc) = self.find_in_loaded_module_pub(graph, mod_id, &orig)
                        {
                            return Some(loc);
                        }
                    }
                }
                ImportRoot::Package(pkg)
                    if self.opts.profile != CompileProfile::NoStd
                        && (pkg == "vis"
                            || (pkg == "std"
                                && decl.sub_path.first().map(String::as_str) == Some("vis"))) =>
                {
                    let sub = if pkg == "vis" {
                        decl.sub_path.as_slice()
                    } else {
                        &decl.sub_path[1..]
                    };
                    let matched_local = match (sub, &decl.spec) {
                        ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                            let [orig] = it.path.as_slice() else {
                                return None;
                            };
                            let local = it.alias.as_deref().unwrap_or(orig);
                            (local == tok.word).then(|| local.to_string())
                        }),
                        ([orig], ImportSpec::Module { alias }) => {
                            let local = alias.as_deref().unwrap_or(orig);
                            (local == tok.word).then(|| local.to_string())
                        }
                        _ => None,
                    };
                    if let Some(local) = matched_local {
                        return Some(decl_loc_on_line(&self.source, decl.line, &local));
                    }
                }
                ImportRoot::Package(pkg) if pkg == "rust" => {
                    if let ImportSpec::Items(items) = &decl.spec
                        && let Some(it) = items.iter().find(|it| {
                            it.alias
                                .as_deref()
                                .or_else(|| it.path.last().map(String::as_str))
                                == Some(tok.word.as_str())
                        })
                    {
                        let mut segs = decl.sub_path.clone();
                        segs.extend(it.path.iter().cloned());
                        if let Some(loc) = self.definition_in_rust_crate(&segs) {
                            return Some(loc);
                        }
                    }
                }
                _ => {}
            }
        }

        // 6. Local top-level / nested declaration in current file
        if let Some(loc) = find_decl_in_program(prog, &self.source, &tok.word, false) {
            return Some(loc);
        }

        // 7. Local variable / parameter declaration in enclosing scope
        find_var_decl_in_program(prog, &self.source, line, &tok.word)
    }

    fn definition_for_import(
        &self,
        decl: &ImportDecl,
        line_text: &str,
        col: u32,
    ) -> Option<DefLocation> {
        let word = word_at_col(line_text, col).map(|w| w.word);
        match &decl.root {
            ImportRoot::Local(rel) => {
                let target = resolve_local_import_file_with_buffers(
                    rel,
                    self.entry_file.as_deref().and_then(|p| p.parent()),
                    &self.opts.import_roots,
                    &self.buffers,
                )?;
                let loaded_mod_id = self.program().and_then(|prog| {
                    let idx = prog
                        .imports
                        .iter()
                        .position(|d| d.line == decl.line && d.col == decl.col)?;
                    self.graph()?.root_imports.get(&idx).copied()
                });
                if let (ImportSpec::Items(items), Some(w)) = (&decl.spec, word.as_deref())
                    && let Some(it) = items.iter().find(|it| {
                        it.path.last().map(String::as_str) == Some(w)
                            || it.alias.as_deref() == Some(w)
                    })
                {
                    let orig = it.path.last()?;
                    if let (Some(graph), Some(mod_id)) = (self.graph(), loaded_mod_id)
                        && let Some(loc) = self.find_in_loaded_module_pub(graph, mod_id, orig)
                    {
                        return Some(loc);
                    }
                    return self.find_decl_in_file(&target, orig);
                }
                if let ([orig], ImportSpec::Module { alias }, Some(w)) =
                    (decl.sub_path.as_slice(), &decl.spec, word.as_deref())
                    && (w == orig || alias.as_deref() == Some(w))
                {
                    if let (Some(graph), Some(mod_id)) = (self.graph(), loaded_mod_id)
                        && let Some(loc) = self.find_in_loaded_module_pub(graph, mod_id, orig)
                    {
                        return Some(loc);
                    }
                    return self.find_decl_in_file(&target, orig);
                }
                Some(DefLocation {
                    target_file: Some(target),
                    line: 1,
                    col: 1,
                    end_col: 1,
                })
            }
            ImportRoot::Package(pkg)
                if self.opts.profile != CompileProfile::NoStd
                    && (pkg == "vis"
                        || (pkg == "std"
                            && decl.sub_path.first().map(String::as_str) == Some("vis"))) =>
            {
                let w = word.as_deref()?;
                let sub = if pkg == "vis" {
                    decl.sub_path.as_slice()
                } else {
                    &decl.sub_path[1..]
                };
                let is_alias = match (sub, &decl.spec) {
                    ([], ImportSpec::Items(items)) => items.iter().any(|it| {
                        it.alias.as_deref() == Some(w)
                            || it.path.last().map(String::as_str) == Some(w)
                    }),
                    ([orig], ImportSpec::Module { alias }) => {
                        orig == w || alias.as_deref() == Some(w)
                    }
                    _ => false,
                };
                is_alias.then(|| decl_loc_on_line(&self.source, decl.line, w))
            }
            ImportRoot::Package(pkg) if pkg == "rust" => {
                let mut segs = decl.sub_path.clone();
                if let Some(w) = word
                    && segs.last() != Some(&w)
                    && w != "import"
                    && w != "pub"
                    && w != "rust"
                {
                    segs.push(w);
                }
                self.definition_in_rust_crate(&segs)
            }
            _ => None,
        }
    }

    fn find_in_loaded_module(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        sym: &str,
    ) -> Option<DefLocation> {
        let mut visited = BTreeSet::new();
        self.find_in_loaded_module_rec(graph, module_id, sym, &mut visited, false)
    }

    fn find_in_loaded_module_pub(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        sym: &str,
    ) -> Option<DefLocation> {
        let mut visited = BTreeSet::new();
        self.find_in_loaded_module_rec(graph, module_id, sym, &mut visited, true)
    }

    fn find_in_loaded_module_rec(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        sym: &str,
        visited: &mut BTreeSet<usize>,
        require_pub: bool,
    ) -> Option<DefLocation> {
        if !visited.insert(module_id) {
            return None;
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }
        let src = self.read_module_source(&loaded.path)?;
        if let Some(mut loc) = find_decl_in_program(&loaded.program, &src, sym, require_pub) {
            loc.target_file = Some(loaded.path.clone());
            return Some(loc);
        }
        for re in &loaded.local_imports {
            let Some(decl) = loaded.program.imports.get(re.decl_index) else {
                continue;
            };
            if !decl.is_pub {
                continue;
            }
            let target_sym = match (&decl.sub_path[..], &decl.spec) {
                ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                    let local = it
                        .alias
                        .as_deref()
                        .or_else(|| it.path.last().map(String::as_str))?;
                    (local == sym).then(|| it.path.last().cloned()).flatten()
                }),
                ([orig], ImportSpec::Module { alias }) => {
                    let local = alias.as_deref().unwrap_or(orig);
                    (local == sym).then(|| orig.clone())
                }
                ([], ImportSpec::Glob) => Some(sym.to_string()),
                _ => None,
            };
            if let Some(orig) = target_sym
                && let Some(loc) =
                    self.find_in_loaded_module_rec(graph, re.target_module_id, &orig, visited, true)
            {
                return Some(loc);
            }
        }
        None
    }

    fn find_decl_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        sym: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_decl_in_program(prog, &self.source, sym, false);
        }
        self.find_in_loaded_module(graph, module_id, sym)
    }

    fn find_field_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        type_name: &str,
        field_name: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_field_in_program(prog, &self.source, type_name, field_name);
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }
        let src = self.read_module_source(&loaded.path)?;
        let mut loc = find_field_in_program(&loaded.program, &src, type_name, field_name)?;
        loc.target_file = Some(loaded.path.clone());
        Some(loc)
    }

    fn find_variant_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        enum_name: &str,
        variant_name: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_variant_in_program(prog, &self.source, enum_name, variant_name);
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }
        let src = self.read_module_source(&loaded.path)?;
        let mut loc = find_variant_in_program(&loaded.program, &src, enum_name, variant_name)?;
        loc.target_file = Some(loaded.path.clone());
        Some(loc)
    }

    fn find_variant_field_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        enum_name: &str,
        variant_name: &str,
        field_name: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_variant_field_in_program(
                prog,
                &self.source,
                enum_name,
                variant_name,
                field_name,
            );
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }
        let src = self.read_module_source(&loaded.path)?;
        let mut loc = find_variant_field_in_program(
            &loaded.program,
            &src,
            enum_name,
            variant_name,
            field_name,
        )?;
        loc.target_file = Some(loaded.path.clone());
        Some(loc)
    }

    fn find_method_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        type_name: &str,
        method_name: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_method_in_program(prog, &self.source, type_name, method_name);
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }
        let src = self.read_module_source(&loaded.path)?;
        let mut loc = find_method_in_program(&loaded.program, &src, type_name, method_name)?;
        loc.target_file = Some(loaded.path.clone());
        Some(loc)
    }

    fn definition_in_rust_crate(&self, segs: &[String]) -> Option<DefLocation> {
        let raw_crate = segs.first()?;
        let norm = raw_crate.replace('-', "_");
        let root = self
            .rust_crates
            .get(&norm)
            .and_then(|(_, r)| r.clone())
            .or_else(|| find_cached_crate_root(&norm, &[]))?;

        let src_dir = if root.join("src").is_dir() {
            root.join("src")
        } else {
            root.clone()
        };

        if let Some(target_item) = segs.last()
            && segs.len() > 1
        {
            // Try module file if segs[1] is a module name
            if segs.len() >= 2 {
                let mut mod_cand = src_dir.clone();
                for seg in &segs[1..segs.len() - 1] {
                    mod_cand.push(seg);
                }
                for cand in [
                    mod_cand.join(format!("{target_item}.rs")),
                    mod_cand.join(target_item).join("mod.rs"),
                    mod_cand.with_extension("rs"),
                    mod_cand.join("mod.rs"),
                ] {
                    if cand.is_file() {
                        if let Some(loc) = search_rust_symbol_in_file(&cand, target_item) {
                            return Some(loc);
                        }
                        return Some(DefLocation {
                            target_file: Some(cand),
                            line: 1,
                            col: 1,
                            end_col: 1,
                        });
                    }
                }
            }
            if let Some(loc) = search_rust_symbol_in_dir(&src_dir, target_item) {
                return Some(loc);
            }
        }

        let lib_rs = src_dir.join("lib.rs");
        if lib_rs.is_file() {
            return Some(DefLocation {
                target_file: Some(lib_rs),
                line: 1,
                col: 1,
                end_col: 1,
            });
        }
        None
    }

    fn resolve_dotted_receiver_type(
        &self,
        good: &GoodSnapshot,
        scope: &Scope,
        line: u32,
        tok: &WordSpan,
        recv_expr_str: &str,
        recv_start_col: u32,
    ) -> Option<Type> {
        let analysis = &good.analysis;
        let expected_dots = recv_expr_str.chars().filter(|&c| c == '.').count();
        let mut exprs = Vec::new();
        collect_program_exprs(&good.program, &mut exprs);

        // Prefer exact AST `ExprKind::Attr` / `ExprKind::Method` whose receiver owns this member
        if let Some(recv) = exprs
            .into_iter()
            .filter_map(|e| match &e.kind {
                ExprKind::Attr { recv, name } | ExprKind::Method { recv, name, .. }
                    if name == &tok.word && e.line == line && e.col <= tok.start_col =>
                {
                    let depth_diff = expr_dot_depth(recv).abs_diff(expected_dots);
                    Some((
                        depth_diff,
                        tok.start_col.saturating_sub(e.col),
                        recv.as_ref(),
                    ))
                }
                _ => None,
            })
            .min_by_key(|(dd, dist, _)| (*dd, *dist))
            .map(|(_, _, r)| r)
            && let Some(raw) = analysis.expr_types.get(&recv.id)
        {
            let res = analysis.table.resolve(raw);
            if !matches!(res, Type::Var(_) | Type::Error) {
                return Some(res);
            }
        }

        self.infer_receiver_type(
            good,
            scope,
            line,
            tok.start_col,
            recv_expr_str,
            recv_start_col,
        )
    }

    fn infer_receiver_type(
        &self,
        good: &GoodSnapshot,
        scope: &Scope,
        line: u32,
        before_dot_col: u32,
        recv_expr_str: &str,
        recv_start_col: u32,
    ) -> Option<Type> {
        let analysis = &good.analysis;
        let trimmed = recv_expr_str.trim();
        if let Some(expr) =
            find_expr_ending_near(&good.program, line, before_dot_col, trimmed, recv_start_col)
            && let Some(raw) = analysis.expr_types.get(&expr.id)
        {
            let res = analysis.table.resolve(raw);
            if !matches!(res, Type::Var(_) | Type::Error) {
                return Some(res);
            }
        }
        if is_ident(trimmed)
            && let Some(ty) = lookup_var_type_in_scope(analysis, scope, trimmed)
        {
            return Some(ty);
        }
        None
    }

    fn hover_import_line(&self, decl: &ImportDecl, word: &str) -> Option<String> {
        match &decl.root {
            ImportRoot::Package(pkg)
                if self.opts.profile != CompileProfile::NoStd
                    && (pkg == "vis"
                        || (pkg == "std"
                            && decl.sub_path.first().map(String::as_str) == Some("vis"))) =>
            {
                let sub = if pkg == "vis" {
                    decl.sub_path.as_slice()
                } else {
                    &decl.sub_path[1..]
                };
                match (sub, &decl.spec) {
                    ([], ImportSpec::Items(items)) => {
                        for it in items {
                            let [orig] = it.path.as_slice() else {
                                continue;
                            };
                            let local = it.alias.as_deref().unwrap_or(orig);
                            if word == orig || word == local {
                                return format_vis_item_hover(orig, it.alias.as_deref());
                            }
                        }
                    }
                    ([orig], ImportSpec::Module { alias }) => {
                        let local = alias.as_deref().unwrap_or(orig);
                        if word == orig || word == local {
                            return format_vis_item_hover(orig, alias.as_deref());
                        }
                    }
                    _ => {}
                }
                None
            }
            ImportRoot::Package(pkg)
                if pkg == "std" && decl.sub_path.first().map(String::as_str) == Some("aoc") =>
            {
                let sub = &decl.sub_path[1..];
                match (sub, &decl.spec) {
                    ([], ImportSpec::Items(items)) => {
                        for it in items {
                            let [orig] = it.path.as_slice() else {
                                continue;
                            };
                            let local = it.alias.as_deref().unwrap_or(orig);
                            if word == orig || word == local {
                                return format_aoc_item_hover(orig, it.alias.as_deref());
                            }
                        }
                    }
                    ([orig], ImportSpec::Module { alias }) => {
                        let local = alias.as_deref().unwrap_or(orig);
                        if word == orig || word == local {
                            return format_aoc_item_hover(orig, alias.as_deref());
                        }
                    }
                    _ => {}
                }
                None
            }
            ImportRoot::Local(_) => {
                let graph = self.graph()?;
                let prog = self.program()?;
                let idx = prog
                    .imports
                    .iter()
                    .position(|d| d.line == decl.line && d.col == decl.col)?;
                let &mod_id = graph.root_imports.get(&idx)?;
                let analysis = self.current_analysis();
                match (&decl.sub_path[..], &decl.spec) {
                    ([], ImportSpec::Items(items)) => {
                        for it in items {
                            let Some(orig) = it.path.last() else {
                                continue;
                            };
                            let local = it.alias.as_deref().unwrap_or(orig);
                            if word == orig || word == local {
                                return self.hover_module_item(
                                    graph,
                                    analysis,
                                    mod_id,
                                    orig,
                                    (local != orig).then_some(local),
                                );
                            }
                        }
                    }
                    ([orig], ImportSpec::Module { alias }) => {
                        let local = alias.as_deref().unwrap_or(orig);
                        if word == orig || word == local {
                            return self.hover_module_item(
                                graph,
                                analysis,
                                mod_id,
                                orig,
                                (local != orig).then_some(local),
                            );
                        }
                    }
                    _ => {}
                }
                None
            }
            _ => None,
        }
    }

    fn hover_imported_alias(
        &self,
        prog: &Program,
        graph: Option<&ModuleGraph>,
        analysis: Option<&Analysis>,
        word: &str,
    ) -> Option<String> {
        for (idx, decl) in prog.imports.iter().enumerate() {
            match &decl.root {
                ImportRoot::Package(pkg)
                    if self.opts.profile != CompileProfile::NoStd
                        && (pkg == "vis"
                            || (pkg == "std"
                                && decl.sub_path.first().map(String::as_str) == Some("vis"))) =>
                {
                    let sub = if pkg == "vis" {
                        decl.sub_path.as_slice()
                    } else {
                        &decl.sub_path[1..]
                    };
                    match (sub, &decl.spec) {
                        ([], ImportSpec::Items(items)) => {
                            for it in items {
                                let [orig] = it.path.as_slice() else {
                                    continue;
                                };
                                let local = it.alias.as_deref().unwrap_or(orig);
                                if local == word {
                                    return format_vis_item_hover(orig, it.alias.as_deref());
                                }
                            }
                        }
                        ([orig], ImportSpec::Module { alias }) => {
                            let local = alias.as_deref().unwrap_or(orig);
                            if local == word {
                                return format_vis_item_hover(orig, alias.as_deref());
                            }
                        }
                        ([], ImportSpec::Glob) if word == "VisScene" => {
                            return format_vis_item_hover("VisScene", None);
                        }
                        _ => {}
                    }
                }
                ImportRoot::Package(pkg)
                    if pkg == "std" && decl.sub_path.first().map(String::as_str) == Some("aoc") =>
                {
                    let sub = &decl.sub_path[1..];
                    match (sub, &decl.spec) {
                        ([], ImportSpec::Items(items)) => {
                            for it in items {
                                let [orig] = it.path.as_slice() else {
                                    continue;
                                };
                                let local = it.alias.as_deref().unwrap_or(orig);
                                if local == word {
                                    return format_aoc_item_hover(orig, it.alias.as_deref());
                                }
                            }
                        }
                        ([orig], ImportSpec::Module { alias }) => {
                            let local = alias.as_deref().unwrap_or(orig);
                            if local == word {
                                return format_aoc_item_hover(orig, alias.as_deref());
                            }
                        }
                        ([], ImportSpec::Glob) => {
                            if let Some(md) = format_aoc_item_hover(word, None) {
                                return Some(md);
                            }
                        }
                        _ => {}
                    }
                }
                ImportRoot::Local(_) => {
                    if let Some(graph) = graph
                        && let Some(&mod_id) = graph.root_imports.get(&idx)
                    {
                        match (&decl.sub_path[..], &decl.spec) {
                            ([], ImportSpec::Items(items)) => {
                                for it in items {
                                    let Some(orig) = it.path.last() else {
                                        continue;
                                    };
                                    let local = it.alias.as_deref().unwrap_or(orig);
                                    if local == word {
                                        return self.hover_module_item(
                                            graph,
                                            analysis,
                                            mod_id,
                                            orig,
                                            (local != orig).then_some(local),
                                        );
                                    }
                                }
                            }
                            ([orig], ImportSpec::Module { alias }) => {
                                let local = alias.as_deref().unwrap_or(orig);
                                if local == word {
                                    return self.hover_module_item(
                                        graph,
                                        analysis,
                                        mod_id,
                                        orig,
                                        (local != orig).then_some(local),
                                    );
                                }
                            }
                            ([], ImportSpec::Glob) => {
                                if let Some(md) =
                                    self.hover_module_item(graph, analysis, mod_id, word, None)
                                {
                                    return Some(md);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn resolve_enclosing_struct_field(
        &self,
        good: &GoodSnapshot,
        line: u32,
        tok: &WordSpan,
    ) -> Option<StructFieldSite> {
        let line_text = line_slice_trimmed(&self.source, line);
        // Must be a field label before `:` (not `::`) inside `{ ... }`
        let chars: Vec<char> = line_text.chars().collect();
        let after_idx = tok.end_col.saturating_sub(1) as usize;
        let rest: String = chars.get(after_idx..)?.iter().collect();
        let rest_trim = rest.trim_start();
        if !rest_trim.starts_with(':') || rest_trim.starts_with("::") {
            return None;
        }
        let (open_brace_line, open_brace_col) =
            find_enclosing_open_brace_pos(&self.source, line, tok.start_col)?;
        let analysis = &good.analysis;

        // 1. Check `ExprKind::StructLit` starting on `open_brace_line` at or before `open_brace_col`
        let mut exprs = Vec::new();
        collect_program_exprs(&good.program, &mut exprs);
        let mut lit_cands: Vec<&Expr> = exprs
            .into_iter()
            .filter(|e| {
                e.line == open_brace_line
                    && e.col <= open_brace_col
                    && matches!(&e.kind, ExprKind::StructLit { fields, .. } if fields.iter().any(|(f, _)| f == &tok.word))
            })
            .collect();
        lit_cands.sort_by_key(|e| std::cmp::Reverse(e.col));
        for lit in lit_cands {
            if let Some(ResolvedRef::EnumVariant { type_id, variant }) =
                analysis.resolved_refs.get(&lit.id)
                && let Some(edef) = analysis.enum_defs.get(type_id)
                && let Some((_, infer::EnumVariantInfo::Struct(vfields))) =
                    edef.variants.iter().find(|(vn, _)| vn == variant)
                && let Some((_, _, fty)) = vfields.iter().find(|(fnm, _, _)| fnm == &tok.word)
            {
                let args = match analysis
                    .expr_types
                    .get(&lit.id)
                    .map(|t| analysis.table.resolve(t))
                {
                    Some(Type::Enum { args, .. }) => args,
                    _ => Vec::new(),
                };
                let sub = substitute_type_args(&analysis.table.resolve(fty), &edef.generics, &args);
                return Some(StructFieldSite::EnumVariantField {
                    module_id: edef.module_id,
                    enum_name: edef.name.clone(),
                    variant_name: variant.clone(),
                    field_name: tok.word.clone(),
                    field_ty: sub,
                });
            }
            let struct_info = match analysis
                .expr_types
                .get(&lit.id)
                .map(|t| analysis.table.resolve(t))
            {
                Some(Type::Struct { id, args }) => Some((id, args)),
                _ => match analysis.resolved_refs.get(&lit.id) {
                    Some(ResolvedRef::StructCtor { type_id }) => Some((*type_id, Vec::new())),
                    _ => None,
                },
            };
            if let Some((sid, args)) = struct_info
                && let Some(sdef) = analysis.struct_defs.get(&sid)
                && let Some((_, _, fty)) = sdef.fields.iter().find(|(fnm, _, _)| fnm == &tok.word)
            {
                let sub = substitute_type_args(&analysis.table.resolve(fty), &sdef.generics, &args);
                let bits = sdef
                    .bitfield_fields
                    .iter()
                    .find(|(n, _, _)| n == &tok.word)
                    .map(|(_, b, _)| *b);
                return Some(StructFieldSite::StructField {
                    module_id: sdef.module_id,
                    struct_name: sdef.name.clone(),
                    field_name: tok.word.clone(),
                    field_ty: sub,
                    bits,
                });
            }
        }

        // 2. Check `MatchPat::Struct` on `open_brace_line`
        if let Some(pat_path) =
            find_match_struct_pat_on_line(&good.program, open_brace_line, &tok.word)
        {
            match pat_path.as_slice() {
                [type_name] => {
                    if let Some(sdef) = resolve_struct_def_by_name(&good.program, good, type_name)
                        && let Some((_, _, fty)) =
                            sdef.fields.iter().find(|(fnm, _, _)| fnm == &tok.word)
                    {
                        let bits = sdef
                            .bitfield_fields
                            .iter()
                            .find(|(n, _, _)| n == &tok.word)
                            .map(|(_, b, _)| *b);
                        return Some(StructFieldSite::StructField {
                            module_id: sdef.module_id,
                            struct_name: sdef.name.clone(),
                            field_name: tok.word.clone(),
                            field_ty: analysis.table.resolve(fty),
                            bits,
                        });
                    }
                }
                [first, second] => {
                    if let Some(mod_id) =
                        resolve_local_module_alias_id(&good.program, &good.module_graph, first)
                        && let Some((target_mid, orig_name)) =
                            resolve_exported_item_in_module(&good.module_graph, mod_id, second)
                        && let Some(sdef) = analysis
                            .struct_defs
                            .values()
                            .find(|s| s.module_id == target_mid && s.name == orig_name && s.is_pub)
                        && let Some((_, _, fty)) =
                            sdef.fields.iter().find(|(fnm, _, _)| fnm == &tok.word)
                    {
                        let bits = sdef
                            .bitfield_fields
                            .iter()
                            .find(|(n, _, _)| n == &tok.word)
                            .map(|(_, b, _)| *b);
                        return Some(StructFieldSite::StructField {
                            module_id: sdef.module_id,
                            struct_name: sdef.name.clone(),
                            field_name: tok.word.clone(),
                            field_ty: analysis.table.resolve(fty),
                            bits,
                        });
                    }
                    if let Some(edef) = resolve_enum_def_by_name(&good.program, good, first)
                        && let Some((_, infer::EnumVariantInfo::Struct(vfields))) =
                            edef.variants.iter().find(|(vn, _)| vn == second)
                        && let Some((_, _, fty)) =
                            vfields.iter().find(|(fnm, _, _)| fnm == &tok.word)
                    {
                        return Some(StructFieldSite::EnumVariantField {
                            module_id: edef.module_id,
                            enum_name: edef.name.clone(),
                            variant_name: second.clone(),
                            field_name: tok.word.clone(),
                            field_ty: analysis.table.resolve(fty),
                        });
                    }
                }
                [mod_alias, enum_name, variant_name] => {
                    if let Some(mod_id) =
                        resolve_local_module_alias_id(&good.program, &good.module_graph, mod_alias)
                        && let Some((target_mid, orig_name)) =
                            resolve_exported_item_in_module(&good.module_graph, mod_id, enum_name)
                        && let Some(edef) = analysis
                            .enum_defs
                            .values()
                            .find(|e| e.module_id == target_mid && e.name == orig_name && e.is_pub)
                        && let Some((_, infer::EnumVariantInfo::Struct(vfields))) =
                            edef.variants.iter().find(|(vn, _)| vn == variant_name)
                        && let Some((_, _, fty)) =
                            vfields.iter().find(|(fnm, _, _)| fnm == &tok.word)
                    {
                        return Some(StructFieldSite::EnumVariantField {
                            module_id: edef.module_id,
                            enum_name: edef.name.clone(),
                            variant_name: variant_name.clone(),
                            field_name: tok.word.clone(),
                            field_ty: analysis.table.resolve(fty),
                        });
                    }
                }
                _ => {}
            }
        }

        None
    }

    fn hover_struct_field_context(
        &self,
        good: &GoodSnapshot,
        line: u32,
        tok: &WordSpan,
    ) -> Option<String> {
        let analysis = &good.analysis;
        match self.resolve_enclosing_struct_field(good, line, tok)? {
            StructFieldSite::StructField {
                struct_name,
                field_name,
                field_ty,
                bits,
                ..
            } => {
                let ty_str = format_type(&field_ty, &analysis.type_names);
                if let Some(b) = bits {
                    Some(format!(
                        "```aoclang\n{struct_name}.{field_name}: {ty_str} : {b}\n```"
                    ))
                } else {
                    Some(format!(
                        "```aoclang\n{struct_name}.{field_name}: {ty_str}\n```"
                    ))
                }
            }
            StructFieldSite::EnumVariantField {
                enum_name,
                variant_name,
                field_name,
                field_ty,
                ..
            } => Some(format!(
                "```aoclang\n{enum_name}::{variant_name}.{field_name}: {}\n```",
                format_type(&field_ty, &analysis.type_names)
            )),
        }
    }

    fn definition_struct_field_context(
        &self,
        good: &GoodSnapshot,
        line: u32,
        tok: &WordSpan,
    ) -> Option<DefLocation> {
        match self.resolve_enclosing_struct_field(good, line, tok)? {
            StructFieldSite::StructField {
                module_id,
                struct_name,
                field_name,
                ..
            } => self.find_field_by_module_id(
                &good.module_graph,
                module_id,
                &struct_name,
                &field_name,
            ),
            StructFieldSite::EnumVariantField {
                module_id,
                enum_name,
                variant_name,
                field_name,
                ..
            } => self.find_variant_field_by_module_id(
                &good.module_graph,
                module_id,
                &enum_name,
                &variant_name,
                &field_name,
            ),
        }
    }

    fn try_parse_with_line_replaced_by_pass(&self, line: u32) -> Option<Program> {
        let mut lines: Vec<String> = self.source.split('\n').map(str::to_string).collect();
        let target_idx = line.saturating_sub(1) as usize;
        let raw_line = lines.get(target_idx)?.clone();
        let (prefix_bom, clean) = if target_idx == 0 {
            match raw_line.strip_prefix('\u{feff}') {
                Some(rest) => ("\u{feff}", rest),
                None => ("", raw_line.as_str()),
            }
        } else {
            ("", raw_line.as_str())
        };
        let indent_len = clean.len() - clean.trim_start().len();
        let indent = &clean[..indent_len];
        // Truncate from current line onward (or replace line with pass) to parse declarations above
        lines[target_idx] = if indent.is_empty() {
            prefix_bom.to_string()
        } else {
            format!("{prefix_bom}{indent}pass")
        };
        let patched = lines.join("\n");
        if let Ok(tokens) = lexer::lex_with_profile(&patched, self.opts.profile)
            && let Ok(prog) = parser::parse_with_profile(&tokens, self.opts.profile)
        {
            return Some(prog);
        }
        // Fallback: parse prefix before the broken line
        if target_idx > 0 {
            let prefix_src = lines[..target_idx].join("\n");
            if let Ok(tokens) = lexer::lex_with_profile(&prefix_src, self.opts.profile)
                && let Ok(prog) = parser::parse_with_profile(&tokens, self.opts.profile)
            {
                return Some(prog);
            }
        }
        None
    }

    pub fn document_symbols(&self) -> Vec<DocumentSymbolInfo> {
        let Some(prog) = self.program() else {
            return Vec::new();
        };
        let analysis = self.current_analysis();
        let mut symbols = Vec::new();

        for sec in &prog.sections {
            let sec_name = match sec.kind {
                SectionKind::Const => "const",
                SectionKind::Common => "common",
                SectionKind::Part1 => "part1",
                SectionKind::Part2 => "part2",
            };
            let header_line = find_section_header_line(&self.source, sec_name, &sec.body);
            let end_line = sec
                .body
                .iter()
                .map(stmt_max_line)
                .max()
                .unwrap_or(header_line)
                .max(header_line);
            let sel = decl_loc_on_line(&self.source, header_line, sec_name);
            let mut children = Vec::new();
            for stmt in &sec.body {
                match &stmt.kind {
                    StmtKind::FnDef { name, .. } => {
                        let f_end = stmt_max_line(stmt).max(stmt.line);
                        let fsel = decl_loc_on_line(&self.source, stmt.line, name);
                        let detail = analysis.and_then(|a| {
                            let sec_scope = match sec.kind {
                                SectionKind::Const | SectionKind::Common => Scope::Common,
                                other => Scope::Part(other),
                            };
                            format_fn_sig_short(a, &sec_scope, name).or_else(|| {
                                format_fn_sig_short(
                                    a,
                                    &Scope::Fn {
                                        section: sec.kind,
                                        name: name.clone(),
                                    },
                                    name,
                                )
                            })
                        });
                        children.push(DocumentSymbolInfo {
                            name: name.clone(),
                            detail,
                            kind: 12, // Function
                            start_line: stmt.line,
                            end_line: f_end,
                            sel_line: fsel.line,
                            sel_col: fsel.col,
                            sel_end_col: fsel.end_col,
                            children: Vec::new(),
                        });
                    }
                    StmtKind::Assign { targets, value } if sec.kind == SectionKind::Const => {
                        let end_line = expr_max_line(value).max(stmt.line);
                        for t in targets {
                            if let ExprKind::Name(cname) = &t.kind {
                                let csel = decl_loc_on_line(&self.source, stmt.line, cname);
                                children.push(DocumentSymbolInfo {
                                    name: cname.clone(),
                                    detail: Some("const".to_string()),
                                    kind: 14, // Constant
                                    start_line: stmt.line,
                                    end_line,
                                    sel_line: csel.line,
                                    sel_col: csel.col,
                                    sel_end_col: csel.end_col,
                                    children: Vec::new(),
                                });
                            }
                        }
                    }
                    StmtKind::TypedAssign {
                        name, ty, value, ..
                    } if sec.kind == SectionKind::Const => {
                        let end_line = expr_max_line(value).max(stmt.line);
                        let csel = decl_loc_on_line(&self.source, stmt.line, name);
                        children.push(DocumentSymbolInfo {
                            name: name.clone(),
                            detail: ty.as_ref().map(format_type_expr),
                            kind: 14, // Constant
                            start_line: stmt.line,
                            end_line,
                            sel_line: csel.line,
                            sel_col: csel.col,
                            sel_end_col: csel.end_col,
                            children: Vec::new(),
                        });
                    }
                    _ => {}
                }
            }
            symbols.push(DocumentSymbolInfo {
                name: sec_name.to_string(),
                detail: None,
                kind: 2, // Module
                start_line: header_line,
                end_line,
                sel_line: sel.line,
                sel_col: sel.col,
                sel_end_col: sel.end_col,
                children,
            });
        }

        for item in &prog.items {
            match item {
                TopItem::Fn { stmt, .. } => {
                    if let StmtKind::FnDef { name, .. } = &stmt.kind {
                        let end_line = stmt_max_line(stmt).max(stmt.line);
                        let sel = decl_loc_on_line(&self.source, stmt.line, name);
                        let detail = analysis.and_then(|a| {
                            format_fn_sig_short(a, &Scope::Module(ROOT_MODULE_ID), name)
                                .or_else(|| {
                                    format_fn_sig_short(
                                        a,
                                        &Scope::ModFn {
                                            module_id: ROOT_MODULE_ID,
                                            name: name.clone(),
                                        },
                                        name,
                                    )
                                })
                                .or_else(|| format_fn_sig_short(a, &Scope::Common, name))
                        });
                        symbols.push(DocumentSymbolInfo {
                            name: name.clone(),
                            detail,
                            kind: 12, // Function
                            start_line: stmt.line,
                            end_line,
                            sel_line: sel.line,
                            sel_col: sel.col,
                            sel_end_col: sel.end_col,
                            children: Vec::new(),
                        });
                    }
                }
                TopItem::Struct(s) => {
                    let end_line = s.fields.last().map_or(s.line, |f| f.line).max(s.line);
                    let sel = decl_loc_on_line(&self.source, s.line, &s.name);
                    let children = s
                        .fields
                        .iter()
                        .map(|f| {
                            let fsel = decl_loc_on_line(&self.source, f.line, &f.name);
                            DocumentSymbolInfo {
                                name: f.name.clone(),
                                detail: Some(format_type_expr(&f.ty)),
                                kind: 8, // Field
                                start_line: f.line,
                                end_line: f.line,
                                sel_line: fsel.line,
                                sel_col: fsel.col,
                                sel_end_col: fsel.end_col,
                                children: Vec::new(),
                            }
                        })
                        .collect();
                    symbols.push(DocumentSymbolInfo {
                        name: s.name.clone(),
                        detail: Some("struct".to_string()),
                        kind: 23, // Struct
                        start_line: s.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::Union(u) => {
                    let end_line = u.fields.last().map_or(u.line, |f| f.line).max(u.line);
                    let sel = decl_loc_on_line(&self.source, u.line, &u.name);
                    let children = u
                        .fields
                        .iter()
                        .map(|f| {
                            let fsel = decl_loc_on_line(&self.source, f.line, &f.name);
                            DocumentSymbolInfo {
                                name: f.name.clone(),
                                detail: Some(format_type_expr(&f.ty)),
                                kind: 8,
                                start_line: f.line,
                                end_line: f.line,
                                sel_line: fsel.line,
                                sel_col: fsel.col,
                                sel_end_col: fsel.end_col,
                                children: Vec::new(),
                            }
                        })
                        .collect();
                    symbols.push(DocumentSymbolInfo {
                        name: u.name.clone(),
                        detail: Some("union".to_string()),
                        kind: 23,
                        start_line: u.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::Bitfield(b) => {
                    let end_line = b.fields.last().map_or(b.line, |f| f.line).max(b.line);
                    let sel = decl_loc_on_line(&self.source, b.line, &b.name);
                    let children = b
                        .fields
                        .iter()
                        .map(|f| {
                            let fsel = decl_loc_on_line(&self.source, f.line, &f.name);
                            DocumentSymbolInfo {
                                name: f.name.clone(),
                                detail: Some(format!("{} : {}", format_type_expr(&f.ty), f.bits)),
                                kind: 8,
                                start_line: f.line,
                                end_line: f.line,
                                sel_line: fsel.line,
                                sel_col: fsel.col,
                                sel_end_col: fsel.end_col,
                                children: Vec::new(),
                            }
                        })
                        .collect();
                    symbols.push(DocumentSymbolInfo {
                        name: b.name.clone(),
                        detail: Some(format!("bitfield : {}", format_type_expr(&b.backing))),
                        kind: 23,
                        start_line: b.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::Enum(e) => {
                    let mut end_line = e.line;
                    let sel = decl_loc_on_line(&self.source, e.line, &e.name);
                    let children = e
                        .variants
                        .iter()
                        .map(|v| {
                            let v_end = match &v.kind {
                                aoclang_core::ast::EnumVariantKind::Struct(vfields) => {
                                    vfields.last().map_or(v.line, |f| f.line).max(v.line)
                                }
                                _ => v.line,
                            };
                            end_line = end_line.max(v_end);
                            let vsel = decl_loc_on_line(&self.source, v.line, &v.name);
                            DocumentSymbolInfo {
                                name: v.name.clone(),
                                detail: None,
                                kind: 22, // EnumMember
                                start_line: v.line,
                                end_line: v_end,
                                sel_line: vsel.line,
                                sel_col: vsel.col,
                                sel_end_col: vsel.end_col,
                                children: Vec::new(),
                            }
                        })
                        .collect();
                    symbols.push(DocumentSymbolInfo {
                        name: e.name.clone(),
                        detail: Some("enum".to_string()),
                        kind: 10, // Enum
                        start_line: e.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::Impl(imp) => {
                    let end_line = imp
                        .methods
                        .iter()
                        .map(|(_, m)| stmt_max_line(m))
                        .max()
                        .unwrap_or(imp.line)
                        .max(imp.line);
                    let sel = decl_loc_on_line(&self.source, imp.line, &imp.target);
                    let children = imp
                        .methods
                        .iter()
                        .filter_map(|(_, mstmt)| {
                            let StmtKind::FnDef { name, .. } = &mstmt.kind else {
                                return None;
                            };
                            let mend = stmt_max_line(mstmt).max(mstmt.line);
                            let msel = decl_loc_on_line(&self.source, mstmt.line, name);
                            let detail = analysis.and_then(|a| {
                                find_impl_method_scope_key(a, &imp.target, name)
                                    .and_then(|(sc, k)| format_fn_sig_short(a, &sc, &k))
                            });
                            Some(DocumentSymbolInfo {
                                name: name.clone(),
                                detail,
                                kind: 6, // Method
                                start_line: mstmt.line,
                                end_line: mend,
                                sel_line: msel.line,
                                sel_col: msel.col,
                                sel_end_col: msel.end_col,
                                children: Vec::new(),
                            })
                        })
                        .collect();
                    symbols.push(DocumentSymbolInfo {
                        name: format!("impl {}", imp.target),
                        detail: None,
                        kind: 3, // Namespace
                        start_line: imp.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::Const(c) => {
                    let sel = decl_loc_on_line(&self.source, c.line, &c.name);
                    let end_line = expr_max_line(&c.value).max(c.line);
                    let detail = c.ty_expr.as_ref().map(format_type_expr).or_else(|| {
                        analysis
                            .and_then(|a| a.expr_types.get(&c.value.id))
                            .map(|t| {
                                format_type(
                                    &analysis.unwrap().table.resolve(t),
                                    &analysis.unwrap().type_names,
                                )
                            })
                    });
                    symbols.push(DocumentSymbolInfo {
                        name: c.name.clone(),
                        detail,
                        kind: 14, // Constant
                        start_line: c.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children: Vec::new(),
                    });
                }
                TopItem::TypeAlias(ta) => {
                    let sel = decl_loc_on_line(&self.source, ta.line, &ta.name);
                    symbols.push(DocumentSymbolInfo {
                        name: ta.name.clone(),
                        detail: Some(format!("= {}", format_type_expr(&ta.target))),
                        kind: 5, // Class / Type
                        start_line: ta.line,
                        end_line: ta.line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children: Vec::new(),
                    });
                }
                TopItem::Test(t) => {
                    let end_line = t
                        .body
                        .iter()
                        .map(stmt_max_line)
                        .max()
                        .unwrap_or(t.line)
                        .max(t.line);
                    let sel = decl_loc_on_line(&self.source, t.line, "test");
                    symbols.push(DocumentSymbolInfo {
                        name: format!("test \"{}\"", t.desc),
                        detail: None,
                        kind: 12,
                        start_line: t.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children: Vec::new(),
                    });
                }
                TopItem::Extern(eb) => {
                    let mut end_line = eb.line;
                    let mut children = Vec::new();
                    for ei in &eb.items {
                        match ei {
                            aoclang_core::ast::ExternItem::Fn(ef) => {
                                end_line = end_line.max(ef.line);
                                let esel = decl_loc_on_line(&self.source, ef.line, &ef.name);
                                children.push(DocumentSymbolInfo {
                                    name: ef.name.clone(),
                                    detail: Some(format!("extern \"{}\"", eb.abi)),
                                    kind: 12,
                                    start_line: ef.line,
                                    end_line: ef.line,
                                    sel_line: esel.line,
                                    sel_col: esel.col,
                                    sel_end_col: esel.end_col,
                                    children: Vec::new(),
                                });
                            }
                            aoclang_core::ast::ExternItem::Static { line, name, ty, .. } => {
                                end_line = end_line.max(*line);
                                let esel = decl_loc_on_line(&self.source, *line, name);
                                children.push(DocumentSymbolInfo {
                                    name: name.clone(),
                                    detail: Some(format_type_expr(ty)),
                                    kind: 13, // Variable
                                    start_line: *line,
                                    end_line: *line,
                                    sel_line: esel.line,
                                    sel_col: esel.col,
                                    sel_end_col: esel.end_col,
                                    children: Vec::new(),
                                });
                            }
                            aoclang_core::ast::ExternItem::Type { line, name, .. } => {
                                end_line = end_line.max(*line);
                                let esel = decl_loc_on_line(&self.source, *line, name);
                                children.push(DocumentSymbolInfo {
                                    name: name.clone(),
                                    detail: Some("extern type".to_string()),
                                    kind: 5,
                                    start_line: *line,
                                    end_line: *line,
                                    sel_line: esel.line,
                                    sel_col: esel.col,
                                    sel_end_col: esel.end_col,
                                    children: Vec::new(),
                                });
                            }
                        }
                    }
                    let sel = decl_loc_on_line(&self.source, eb.line, "extern");
                    symbols.push(DocumentSymbolInfo {
                        name: format!("extern \"{}\"", eb.abi),
                        detail: None,
                        kind: 3,
                        start_line: eb.line,
                        end_line,
                        sel_line: sel.line,
                        sel_col: sel.col,
                        sel_end_col: sel.end_col,
                        children,
                    });
                }
                TopItem::When(_) => {}
            }
        }

        symbols.sort_by_key(|s| (s.start_line, s.sel_col));
        symbols
    }

    pub fn folding_ranges(&self) -> Vec<FoldingRangeInfo> {
        compute_folding_ranges(&self.source)
    }
}

enum StructFieldSite {
    StructField {
        module_id: usize,
        struct_name: String,
        field_name: String,
        field_ty: Type,
        bits: Option<u8>,
    },
    EnumVariantField {
        module_id: usize,
        enum_name: String,
        variant_name: String,
        field_name: String,
        field_ty: Type,
    },
}

fn canonicalize_existing_prefix(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    let mut cur = path.to_path_buf();
    let mut tail = Vec::new();
    while let Some(name) = cur.file_name() {
        tail.push(name.to_os_string());
        if !cur.pop() {
            break;
        }
        if let Ok(mut base) = fs::canonicalize(&cur) {
            for part in tail.into_iter().rev() {
                base.push(part);
            }
            return module_graph::module_path(&base);
        }
    }
    module_graph::module_path(path)
}

fn resolve_local_import_file_with_buffers(
    rel_spec: &str,
    importer_dir: Option<&Path>,
    import_roots: &[PathBuf],
    buffers: &Buffers,
) -> Option<PathBuf> {
    let rel_path = Path::new(rel_spec);
    if rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::Prefix(_) | std::path::Component::RootDir
            )
        })
    {
        return None;
    }

    let mut bases = Vec::new();
    if let Some(dir) = importer_dir {
        bases.push(dir.to_path_buf());
    }
    for r in import_roots {
        if !bases.contains(r) {
            bases.push(r.clone());
        }
    }

    let allowed_roots: Vec<PathBuf> = if !import_roots.is_empty() {
        import_roots
            .iter()
            .map(|r| canonicalize_existing_prefix(r))
            .collect()
    } else {
        bases
            .iter()
            .map(|r| canonicalize_existing_prefix(r))
            .collect()
    };
    if allowed_roots.is_empty() {
        return None;
    }

    for base in bases {
        let joined = base.join(rel_path);
        let cands = if joined.extension().is_some_and(|e| e == "aoc") {
            vec![joined]
        } else {
            vec![joined.with_extension("aoc"), joined.join("mod.aoc")]
        };
        for cand in cands {
            let norm = module_graph::module_path(&cand);
            let in_buffers = buffers.contains_key(&norm) || buffers.contains_key(&cand);
            if cand.is_file() || in_buffers {
                let canon = canonicalize_existing_prefix(&cand);
                if allowed_roots.iter().any(|root| canon.starts_with(root)) {
                    return Some(if in_buffers { norm } else { canon });
                }
            }
        }
    }
    None
}

impl UnitAnalysis {
    fn find_decl_in_file(&self, path: &Path, sym: &str) -> Option<DefLocation> {
        if !self.is_within_allowed_roots(path) {
            return None;
        }
        let src = self.read_module_source(path)?;
        let tokens = lexer::lex_with_profile(&src, CompileProfile::Core).ok()?;
        let prog = parser::parse_with_profile(&tokens, CompileProfile::Core).ok()?;
        let mut loc = find_decl_in_program(&prog, &src, sym, false)?;
        loc.target_file = Some(path.to_path_buf());
        Some(loc)
    }
}

fn find_decl_in_program(
    program: &Program,
    source: &str,
    sym: &str,
    require_pub: bool,
) -> Option<DefLocation> {
    for item in &program.items {
        match item {
            TopItem::Fn { is_pub, stmt } => {
                if (!require_pub || *is_pub)
                    && let StmtKind::FnDef { name, .. } = &stmt.kind
                    && name == sym
                {
                    return Some(decl_loc_on_line(source, stmt.line, sym));
                }
            }
            TopItem::Struct(s) if s.name == sym && (!require_pub || s.is_pub) => {
                return Some(decl_loc_on_line(source, s.line, sym));
            }
            TopItem::Enum(e) if e.name == sym && (!require_pub || e.is_pub) => {
                return Some(decl_loc_on_line(source, e.line, sym));
            }
            TopItem::Const(c) if c.name == sym && (!require_pub || c.is_pub) => {
                return Some(decl_loc_on_line(source, c.line, sym));
            }
            TopItem::TypeAlias(t) if t.name == sym && (!require_pub || t.is_pub) => {
                return Some(decl_loc_on_line(source, t.line, sym));
            }
            TopItem::Union(u) if u.name == sym && (!require_pub || u.is_pub) => {
                return Some(decl_loc_on_line(source, u.line, sym));
            }
            TopItem::Bitfield(b) if b.name == sym && (!require_pub || b.is_pub) => {
                return Some(decl_loc_on_line(source, b.line, sym));
            }
            TopItem::Extern(eb) => {
                for ei in &eb.items {
                    match ei {
                        aoclang_core::ast::ExternItem::Fn(ef) if ef.name == sym => {
                            return Some(decl_loc_on_line(source, ef.line, sym));
                        }
                        aoclang_core::ast::ExternItem::Static { line, name, .. } if name == sym => {
                            return Some(decl_loc_on_line(source, *line, sym));
                        }
                        aoclang_core::ast::ExternItem::Type { line, name, .. } if name == sym => {
                            return Some(decl_loc_on_line(source, *line, sym));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if !require_pub {
        for sec in &program.sections {
            for stmt in &sec.body {
                if let StmtKind::FnDef { name, .. } = &stmt.kind
                    && name == sym
                {
                    return Some(decl_loc_on_line(source, stmt.line, sym));
                }
                if sec.kind == SectionKind::Const {
                    if let StmtKind::Assign { targets, .. } = &stmt.kind
                        && targets
                            .iter()
                            .any(|t| matches!(&t.kind, ExprKind::Name(n) if n == sym))
                    {
                        return Some(decl_loc_on_line(source, stmt.line, sym));
                    }
                    if let StmtKind::TypedAssign { name, .. } = &stmt.kind
                        && name == sym
                    {
                        return Some(decl_loc_on_line(source, stmt.line, sym));
                    }
                }
            }
        }
    }
    None
}

fn find_field_decl_on_line(
    program: &Program,
    source: &str,
    line: u32,
    word: &str,
) -> Option<DefLocation> {
    for item in &program.items {
        match item {
            TopItem::Struct(s) => {
                if s.fields.iter().any(|f| f.line == line && f.name == word) {
                    return Some(decl_loc_on_line(source, line, word));
                }
            }
            TopItem::Union(u) => {
                if u.fields.iter().any(|f| f.line == line && f.name == word) {
                    return Some(decl_loc_on_line(source, line, word));
                }
            }
            TopItem::Bitfield(b) => {
                if b.fields.iter().any(|f| f.line == line && f.name == word) {
                    return Some(decl_loc_on_line(source, line, word));
                }
            }
            TopItem::Enum(e) => {
                for v in &e.variants {
                    if v.line == line && v.name == word {
                        return Some(decl_loc_on_line(source, line, word));
                    }
                    if let aoclang_core::ast::EnumVariantKind::Struct(vfields) = &v.kind
                        && vfields.iter().any(|f| f.line == line && f.name == word)
                    {
                        return Some(decl_loc_on_line(source, line, word));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn find_field_in_program(
    program: &Program,
    source: &str,
    type_name: &str,
    field_name: &str,
) -> Option<DefLocation> {
    for item in &program.items {
        match item {
            TopItem::Struct(s) if s.name == type_name => {
                if let Some(f) = s.fields.iter().find(|f| f.name == field_name) {
                    return Some(decl_loc_on_line(source, f.line, field_name));
                }
            }
            TopItem::Union(u) if u.name == type_name => {
                if let Some(f) = u.fields.iter().find(|f| f.name == field_name) {
                    return Some(decl_loc_on_line(source, f.line, field_name));
                }
            }
            TopItem::Bitfield(b) if b.name == type_name => {
                if let Some(f) = b.fields.iter().find(|f| f.name == field_name) {
                    return Some(decl_loc_on_line(source, f.line, field_name));
                }
            }
            _ => {}
        }
    }
    None
}

fn find_variant_in_program(
    program: &Program,
    source: &str,
    enum_name: &str,
    variant_name: &str,
) -> Option<DefLocation> {
    for item in &program.items {
        if let TopItem::Enum(e) = item
            && e.name == enum_name
            && let Some(v) = e.variants.iter().find(|v| v.name == variant_name)
        {
            return Some(decl_loc_on_line(source, v.line, variant_name));
        }
    }
    None
}

fn find_variant_field_in_program(
    program: &Program,
    source: &str,
    enum_name: &str,
    variant_name: &str,
    field_name: &str,
) -> Option<DefLocation> {
    for item in &program.items {
        if let TopItem::Enum(e) = item
            && e.name == enum_name
            && let Some(v) = e.variants.iter().find(|v| v.name == variant_name)
            && let aoclang_core::ast::EnumVariantKind::Struct(vfields) = &v.kind
            && let Some(f) = vfields.iter().find(|f| f.name == field_name)
        {
            return Some(decl_loc_on_line(source, f.line, field_name));
        }
    }
    None
}

fn find_method_in_program(
    program: &Program,
    source: &str,
    type_name: &str,
    method_name: &str,
) -> Option<DefLocation> {
    for item in &program.items {
        if let TopItem::Impl(imp) = item
            && imp.target == type_name
        {
            for (_, stmt) in &imp.methods {
                if let StmtKind::FnDef { name, .. } = &stmt.kind
                    && name == method_name
                {
                    return Some(decl_loc_on_line(source, stmt.line, method_name));
                }
            }
        }
    }
    None
}

fn find_local_var_decl_in_program(
    program: &Program,
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    // 1. Check function params / body / test enclosing `cursor_line`
    for item in &program.items {
        match item {
            TopItem::Fn { stmt, .. } => {
                if let Some(loc) = find_var_in_fn_stmt(stmt, source, cursor_line, var_name) {
                    return Some(loc);
                }
            }
            TopItem::Impl(imp) => {
                for (_, mstmt) in &imp.methods {
                    if let Some(loc) = find_var_in_fn_stmt(mstmt, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
            }
            TopItem::Test(t) if t.line <= cursor_line => {
                let max_line = t
                    .body
                    .iter()
                    .map(stmt_max_line)
                    .max()
                    .unwrap_or(t.line)
                    .max(t.line);
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_stmts(&t.body, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            _ => {}
        }
    }

    // 2. Check `fn` definitions inside any section
    for sec in &program.sections {
        for stmt in &sec.body {
            if let StmtKind::FnDef { .. } = &stmt.kind
                && let Some(loc) = find_var_in_fn_stmt(stmt, source, cursor_line, var_name)
            {
                return Some(loc);
            }
        }
    }

    // 3. Check `part1` / `part2` section body containing `cursor_line` (never leaking across `part1` <-> `part2`)
    for sec in &program.sections {
        if !matches!(sec.kind, SectionKind::Part1 | SectionKind::Part2) {
            continue;
        }
        let sec_name = match sec.kind {
            SectionKind::Part1 => "part1",
            SectionKind::Part2 => "part2",
            _ => unreachable!(),
        };
        let header_line = find_section_header_line(source, sec_name, &sec.body);
        let max_line = sec
            .body
            .iter()
            .map(stmt_max_line)
            .max()
            .unwrap_or(header_line)
            .max(header_line);
        if cursor_line >= header_line
            && cursor_line <= max_line
            && let Some(loc) = find_var_in_stmts(&sec.body, source, cursor_line, var_name)
        {
            return Some(loc);
        }
    }

    None
}

fn find_var_decl_in_program(
    program: &Program,
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    if let Some(loc) = find_local_var_decl_in_program(program, source, cursor_line, var_name) {
        return Some(loc);
    }

    // Fallback: `common:` / `const:` variables visible at or before `cursor_line`
    for sec in &program.sections {
        if !matches!(sec.kind, SectionKind::Common | SectionKind::Const) {
            continue;
        }
        let sec_name = match sec.kind {
            SectionKind::Const => "const",
            SectionKind::Common => "common",
            _ => unreachable!(),
        };
        let header_line = find_section_header_line(source, sec_name, &sec.body);
        if cursor_line >= header_line
            && let Some(loc) = find_var_in_stmts(&sec.body, source, cursor_line, var_name)
        {
            return Some(loc);
        }
    }
    None
}

fn find_var_in_fn_stmt(
    stmt: &Stmt,
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    let StmtKind::FnDef { params, body, .. } = &stmt.kind else {
        return None;
    };
    let max_line = stmt_max_line(stmt);
    if cursor_line < stmt.line || cursor_line > max_line {
        return None;
    }
    if params.iter().any(|p| p == var_name) {
        return Some(decl_loc_on_line(source, stmt.line, var_name));
    }
    find_var_in_stmts(body, source, cursor_line, var_name)
}

fn find_var_in_stmts(
    stmts: &[Stmt],
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    for stmt in stmts {
        if stmt.line > cursor_line {
            continue;
        }
        let max_line = stmt_max_line(stmt);
        match &stmt.kind {
            StmtKind::TypedAssign { name, value, .. } => {
                if name == var_name {
                    return Some(decl_loc_on_line(source, stmt.line, var_name));
                }
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_expr(value, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            StmtKind::Assign { targets, value } => {
                if targets.iter().any(|t| expr_binds_name(t, var_name)) {
                    return Some(decl_loc_on_line(source, stmt.line, var_name));
                }
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_expr(value, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            StmtKind::AugAssign { target, value, .. } => {
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_expr(target, source, cursor_line, var_name)
                        .or_else(|| find_var_in_expr(value, source, cursor_line, var_name))
                {
                    return Some(loc);
                }
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) | StmtKind::Return(Some(e)) => {
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_expr(e, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            StmtKind::For {
                pattern,
                iter,
                body,
            } => {
                if cursor_line <= max_line {
                    if pattern_binds_name(pattern, var_name) {
                        return Some(decl_loc_on_line(source, stmt.line, var_name));
                    }
                    if let Some(loc) = find_var_in_expr(iter, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                    if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
            }
            StmtKind::If { arms, otherwise } => {
                if cursor_line <= max_line {
                    for (cond, body) in arms {
                        let arm_start = cond.expr().line;
                        let arm_end = body
                            .iter()
                            .map(stmt_max_line)
                            .max()
                            .unwrap_or(arm_start)
                            .max(expr_max_line(cond.expr()));
                        if cursor_line >= arm_start && cursor_line <= arm_end {
                            if let Cond::Let { pattern, value } = cond
                                && pattern_binds_name(pattern, var_name)
                            {
                                return Some(decl_loc_on_line(source, value.line, var_name));
                            }
                            if let Some(loc) =
                                find_var_in_expr(cond.expr(), source, cursor_line, var_name)
                            {
                                return Some(loc);
                            }
                            if let Some(loc) =
                                find_var_in_stmts(body, source, cursor_line, var_name)
                            {
                                return Some(loc);
                            }
                        }
                    }
                    if let Some(body) = otherwise
                        && let Some(first) = body.first()
                    {
                        let else_end = body.iter().map(stmt_max_line).max().unwrap_or(first.line);
                        if cursor_line >= first.line
                            && cursor_line <= else_end
                            && let Some(loc) =
                                find_var_in_stmts(body, source, cursor_line, var_name)
                        {
                            return Some(loc);
                        }
                    }
                }
            }
            StmtKind::While { cond, body } => {
                if cursor_line <= max_line {
                    if let Cond::Let { pattern, value } = cond
                        && pattern_binds_name(pattern, var_name)
                    {
                        return Some(decl_loc_on_line(source, value.line, var_name));
                    }
                    if let Some(loc) = find_var_in_expr(cond.expr(), source, cursor_line, var_name)
                    {
                        return Some(loc);
                    }
                    if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
            }
            StmtKind::Match { subject, arms } => {
                if cursor_line <= max_line {
                    if let Some(loc) = find_var_in_expr(subject, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                    for arm in arms {
                        let arm_end = arm
                            .body
                            .iter()
                            .map(stmt_max_line)
                            .max()
                            .unwrap_or(arm.line)
                            .max(arm.guard.as_ref().map_or(arm.line, expr_max_line))
                            .max(arm.line);
                        if cursor_line >= arm.line && cursor_line <= arm_end {
                            if match_pat_binds_name(&arm.pat, var_name) {
                                return Some(decl_loc_on_line(source, arm.line, var_name));
                            }
                            if let Some(g) = &arm.guard
                                && let Some(loc) =
                                    find_var_in_expr(g, source, cursor_line, var_name)
                            {
                                return Some(loc);
                            }
                            if let Some(loc) =
                                find_var_in_stmts(&arm.body, source, cursor_line, var_name)
                            {
                                return Some(loc);
                            }
                        }
                    }
                }
            }
            StmtKind::Unsafe { body } => {
                if cursor_line <= max_line
                    && let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            StmtKind::When {
                body, otherwise, ..
            } if cursor_line <= max_line => {
                if let Some(first) = body.first() {
                    let body_end = body.iter().map(stmt_max_line).max().unwrap_or(first.line);
                    if cursor_line >= first.line
                        && cursor_line <= body_end
                        && let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name)
                    {
                        return Some(loc);
                    }
                }
                if let Some(alt) = otherwise
                    && let Some(first) = alt.first()
                {
                    let alt_end = alt.iter().map(stmt_max_line).max().unwrap_or(first.line);
                    if cursor_line >= first.line
                        && cursor_line <= alt_end
                        && let Some(loc) = find_var_in_stmts(alt, source, cursor_line, var_name)
                    {
                        return Some(loc);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn find_var_in_expr(
    expr: &Expr,
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    if cursor_line < expr.line || cursor_line > expr_max_line(expr) {
        return None;
    }
    match &expr.kind {
        ExprKind::DoBlock { stmts, result }
        | ExprKind::UnsafeBlock { stmts, result }
        | ExprKind::AsyncBlock { stmts, result, .. } => {
            if let Some(loc) = find_var_in_stmts(stmts, source, cursor_line, var_name) {
                return Some(loc);
            }
            result
                .as_deref()
                .and_then(|r| find_var_in_expr(r, source, cursor_line, var_name))
        }
        ExprKind::Lambda { params, body } => {
            if params.iter().any(|p| p == var_name) {
                return Some(decl_loc_on_line(source, expr.line, var_name));
            }
            find_var_in_expr(body, source, cursor_line, var_name)
        }
        ExprKind::Match { subject, arms } => {
            if let Some(loc) = find_var_in_expr(subject, source, cursor_line, var_name) {
                return Some(loc);
            }
            for arm in arms {
                let arm_end = expr_max_line(&arm.body)
                    .max(arm.guard.as_ref().map_or(arm.line, expr_max_line))
                    .max(arm.line);
                if cursor_line >= arm.line && cursor_line <= arm_end {
                    if match_pat_binds_name(&arm.pat, var_name) {
                        return Some(decl_loc_on_line(source, arm.line, var_name));
                    }
                    if let Some(g) = &arm.guard
                        && let Some(loc) = find_var_in_expr(g, source, cursor_line, var_name)
                    {
                        return Some(loc);
                    }
                    if let Some(loc) = find_var_in_expr(&arm.body, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
            }
            None
        }
        ExprKind::Comprehension {
            expr: body,
            clauses,
        }
        | ExprKind::SetComp {
            expr: body,
            clauses,
        } => {
            for c in clauses {
                if pattern_binds_name(&c.pattern, var_name) {
                    return Some(decl_loc_on_line(source, expr.line, var_name));
                }
                if let Some(loc) = find_var_in_expr(&c.iter, source, cursor_line, var_name) {
                    return Some(loc);
                }
                if let Some(cond) = &c.cond
                    && let Some(loc) = find_var_in_expr(cond, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            find_var_in_expr(body, source, cursor_line, var_name)
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            for c in clauses {
                if pattern_binds_name(&c.pattern, var_name) {
                    return Some(decl_loc_on_line(source, expr.line, var_name));
                }
                if let Some(loc) = find_var_in_expr(&c.iter, source, cursor_line, var_name) {
                    return Some(loc);
                }
                if let Some(cond) = &c.cond
                    && let Some(loc) = find_var_in_expr(cond, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            find_var_in_expr(key, source, cursor_line, var_name)
                .or_else(|| find_var_in_expr(value, source, cursor_line, var_name))
        }
        ExprKind::PipeBind(pb) => {
            if let Some(loc) = find_var_in_expr(&pb.input, source, cursor_line, var_name) {
                return Some(loc);
            }
            if pb.var == var_name {
                return Some(decl_loc_on_line(source, pb.body.line, var_name));
            }
            find_var_in_expr(&pb.body, source, cursor_line, var_name)
        }
        ExprKind::TemplateArg {
            literal, ordinary, ..
        } => find_var_in_expr(literal, source, cursor_line, var_name)
            .or_else(|| find_var_in_expr(ordinary, source, cursor_line, var_name)),
        ExprKind::Unary { operand, .. }
        | ExprKind::Not(operand)
        | ExprKind::Unwrap(operand)
        | ExprKind::Try(operand)
        | ExprKind::Await(operand)
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Attr { recv: operand, .. } => {
            find_var_in_expr(operand, source, cursor_line, var_name)
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Coalesce { lhs, rhs }
        | ExprKind::Pipe { lhs, rhs, .. }
        | ExprKind::Index {
            recv: lhs,
            index: rhs,
        }
        | ExprKind::Range {
            start: lhs,
            stop: rhs,
            ..
        } => find_var_in_expr(lhs, source, cursor_line, var_name)
            .or_else(|| find_var_in_expr(rhs, source, cursor_line, var_name)),
        ExprKind::IndexDefault {
            recv,
            index,
            default,
        } => find_var_in_expr(recv, source, cursor_line, var_name)
            .or_else(|| find_var_in_expr(index, source, cursor_line, var_name))
            .or_else(|| find_var_in_expr(default, source, cursor_line, var_name)),
        ExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => find_var_in_expr(recv, source, cursor_line, var_name)
            .or_else(|| {
                start
                    .as_deref()
                    .and_then(|s| find_var_in_expr(s, source, cursor_line, var_name))
            })
            .or_else(|| {
                stop.as_deref()
                    .and_then(|s| find_var_in_expr(s, source, cursor_line, var_name))
            })
            .or_else(|| {
                step.as_deref()
                    .and_then(|s| find_var_in_expr(s, source, cursor_line, var_name))
            }),
        ExprKind::Compare { first, rest } => find_var_in_expr(first, source, cursor_line, var_name)
            .or_else(|| {
                rest.iter()
                    .find_map(|(_, item)| find_var_in_expr(item, source, cursor_line, var_name))
            }),
        ExprKind::Boolean { operands, .. }
        | ExprKind::Tuple(operands)
        | ExprKind::List(operands)
        | ExprKind::Set(operands) => operands
            .iter()
            .find_map(|item| find_var_in_expr(item, source, cursor_line, var_name)),
        ExprKind::Dict(pairs) => pairs.iter().find_map(|(k, v)| {
            find_var_in_expr(k, source, cursor_line, var_name)
                .or_else(|| find_var_in_expr(v, source, cursor_line, var_name))
        }),
        ExprKind::Call { func, args } => find_var_in_expr(func, source, cursor_line, var_name)
            .or_else(|| {
                args.iter()
                    .find_map(|a| find_var_in_expr(&a.value, source, cursor_line, var_name))
            }),
        ExprKind::Method { recv, args, .. } => {
            find_var_in_expr(recv, source, cursor_line, var_name).or_else(|| {
                args.iter()
                    .find_map(|a| find_var_in_expr(&a.value, source, cursor_line, var_name))
            })
        }
        ExprKind::StructLit { fields, .. } => fields
            .iter()
            .find_map(|(_, val)| find_var_in_expr(val, source, cursor_line, var_name)),
        ExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => find_var_in_expr(cond, source, cursor_line, var_name)
            .or_else(|| find_var_in_expr(then, source, cursor_line, var_name))
            .or_else(|| find_var_in_expr(otherwise, source, cursor_line, var_name)),
        _ => None,
    }
}

fn expr_binds_name(expr: &Expr, name: &str) -> bool {
    match &expr.kind {
        ExprKind::Name(n) => n == name,
        ExprKind::Tuple(items) => items.iter().any(|it| expr_binds_name(it, name)),
        _ => false,
    }
}

fn pattern_binds_name(pat: &Pattern, name: &str) -> bool {
    match pat {
        Pattern::Wild => false,
        Pattern::Name(n) => n == name,
        Pattern::Tuple { parts, .. } => parts.iter().any(|p| pattern_binds_name(p, name)),
    }
}

fn match_pat_binds_name(pat: &MatchPat, name: &str) -> bool {
    match pat {
        MatchPat::Name(n) => n == name,
        MatchPat::Tuple(ps) | MatchPat::Or(ps) => ps.iter().any(|p| match_pat_binds_name(p, name)),
        MatchPat::List { prefix, rest } => {
            prefix.iter().any(|p| match_pat_binds_name(p, name))
                || rest
                    .as_deref()
                    .is_some_and(|r| match_pat_binds_name(r, name))
        }
        MatchPat::Parse { inner, .. } => inner
            .as_deref()
            .is_some_and(|i| match_pat_binds_name(i, name)),
        MatchPat::Variant { args, .. } => args.iter().any(|a| match_pat_binds_name(a, name)),
        MatchPat::Struct { fields, .. } => {
            fields.iter().any(|(_, p)| match_pat_binds_name(p, name))
        }
        _ => false,
    }
}

fn decl_loc_on_line(source: &str, line: u32, ident: &str) -> DefLocation {
    let text = line_slice_trimmed(source, line);
    if let Some(col) = find_ident_col(text, ident) {
        DefLocation {
            target_file: None,
            line,
            col,
            end_col: col + ident.chars().count() as u32,
        }
    } else {
        DefLocation {
            target_file: None,
            line,
            col: 1,
            end_col: 1,
        }
    }
}

fn find_ident_col(line_text: &str, ident: &str) -> Option<u32> {
    let mut idx = 0usize;
    while let Some(pos) = line_text[idx..].find(ident) {
        let abs = idx + pos;
        let before_ok = abs == 0
            || !line_text[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after_pos = abs + ident.len();
        let after_ok = after_pos >= line_text.len()
            || !line_text[after_pos..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if before_ok && after_ok {
            let char_col = line_text[..abs].chars().count() as u32 + 1;
            return Some(char_col);
        }
        idx = abs + ident.len().max(1);
    }
    None
}

fn search_rust_symbol_in_dir(dir: &Path, sym: &str) -> Option<DefLocation> {
    let mut visited = BTreeSet::new();
    search_rust_symbol_in_dir_rec(dir, sym, 0, &mut visited)
}

fn search_rust_symbol_in_dir_rec(
    dir: &Path,
    sym: &str,
    depth: usize,
    visited: &mut BTreeSet<PathBuf>,
) -> Option<DefLocation> {
    const MAX_DEPTH: usize = 32;
    if depth > MAX_DEPTH {
        return None;
    }
    if let Ok(canon) = fs::canonicalize(dir)
        && !visited.insert(canon)
    {
        return None;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if matches!(name_str.as_ref(), "target" | ".git" | "node_modules")
                || name_str.starts_with('.')
            {
                continue;
            }
            dirs.push(p);
        } else if ft.is_file() && p.extension().and_then(|s| s.to_str()) == Some("rs") {
            files.push(p);
        }
    }
    files.sort();
    dirs.sort();
    for f in files {
        if let Some(loc) = search_rust_symbol_in_file(&f, sym) {
            return Some(loc);
        }
    }
    for d in dirs {
        if let Some(loc) = search_rust_symbol_in_dir_rec(&d, sym, depth + 1, visited) {
            return Some(loc);
        }
    }
    None
}

fn search_rust_symbol_in_file(path: &Path, sym: &str) -> Option<DefLocation> {
    let text = fs::read_to_string(path).ok()?;
    let needles = [
        format!("pub fn {sym}"),
        format!("pub async fn {sym}"),
        format!("pub unsafe fn {sym}"),
        format!("pub struct {sym}"),
        format!("pub enum {sym}"),
        format!("pub type {sym}"),
        format!("pub const {sym}"),
        format!("pub trait {sym}"),
        format!("pub mod {sym}"),
    ];
    for (idx, line) in text.lines().enumerate() {
        let line_clean = if idx == 0 {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        } else {
            line
        };
        let trimmed = line_clean.trim_start();
        for needle in &needles {
            if let Some(rest) = trimmed.strip_prefix(needle.as_str()) {
                let boundary = rest.is_empty()
                    || !rest
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                if boundary {
                    let line_no = idx as u32 + 1;
                    let col = find_ident_col(line, sym).unwrap_or(1);
                    return Some(DefLocation {
                        target_file: Some(path.to_path_buf()),
                        line: line_no,
                        col,
                        end_col: col + sym.chars().count() as u32,
                    });
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ Scope & AST Lookup

fn enclosing_scope(
    program: &Program,
    analysis: Option<&Analysis>,
    line: u32,
    profile: CompileProfile,
) -> Scope {
    let mut best: Option<(u32, Scope)> = None;
    let is_module_root = matches!(profile, CompileProfile::Core | CompileProfile::NoStd);

    for item in &program.items {
        match item {
            TopItem::Fn { stmt, .. } => {
                if let StmtKind::FnDef { name, .. } = &stmt.kind
                    && stmt.line <= line
                    && line <= stmt_max_line(stmt)
                    && best.as_ref().is_none_or(|(bl, _)| stmt.line >= *bl)
                {
                    let sc = if is_module_root {
                        Scope::ModFn {
                            module_id: ROOT_MODULE_ID,
                            name: name.clone(),
                        }
                    } else {
                        Scope::Fn {
                            section: SectionKind::Common,
                            name: name.clone(),
                        }
                    };
                    best = Some((stmt.line, sc));
                }
            }
            TopItem::Impl(imp) => {
                for (_, mstmt) in &imp.methods {
                    if let StmtKind::FnDef { name, .. } = &mstmt.kind
                        && mstmt.line <= line
                        && line <= stmt_max_line(mstmt)
                        && best.as_ref().is_none_or(|(bl, _)| mstmt.line >= *bl)
                    {
                        let internal_name = analysis
                            .and_then(|a| find_impl_method_scope_key(a, &imp.target, name))
                            .map(|(_, k)| k)
                            .unwrap_or_else(|| format!("{}::{name}", imp.target));
                        best = Some((
                            mstmt.line,
                            Scope::ModFn {
                                module_id: ROOT_MODULE_ID,
                                name: internal_name,
                            },
                        ));
                    }
                }
            }
            TopItem::Test(t) if t.line <= line => {
                let max = t.body.iter().map(stmt_max_line).max().unwrap_or(t.line);
                if line <= max && best.as_ref().is_none_or(|(bl, _)| t.line >= *bl) {
                    best = Some((t.line, Scope::Test(t.id)));
                }
            }
            _ => {}
        }
    }

    if let Some((_, sc)) = best {
        return sc;
    }

    for sec in &program.sections {
        for stmt in &sec.body {
            if let StmtKind::FnDef { name, .. } = &stmt.kind
                && stmt.line <= line
                && line <= stmt_max_line(stmt)
            {
                return Scope::Fn {
                    section: sec.kind,
                    name: name.clone(),
                };
            }
        }
        if let Some(first) = sec.body.first()
            && let Some(last) = sec.body.last()
            && first.line <= line
            && line <= stmt_max_line(last)
        {
            return match sec.kind {
                SectionKind::Const | SectionKind::Common => Scope::Common,
                other => Scope::Part(other),
            };
        }
    }

    if is_module_root {
        Scope::Module(ROOT_MODULE_ID)
    } else {
        Scope::Common
    }
}

fn expr_max_line(expr: &Expr) -> u32 {
    let mut max = expr.line;
    match &expr.kind {
        ExprKind::TemplateArg {
            literal, ordinary, ..
        } => {
            max = max.max(expr_max_line(literal)).max(expr_max_line(ordinary));
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Not(operand)
        | ExprKind::Unwrap(operand)
        | ExprKind::Try(operand)
        | ExprKind::Await(operand)
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Attr { recv: operand, .. } => {
            max = max.max(expr_max_line(operand));
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Coalesce { lhs, rhs }
        | ExprKind::Pipe { lhs, rhs, .. }
        | ExprKind::Index {
            recv: lhs,
            index: rhs,
        }
        | ExprKind::Range {
            start: lhs,
            stop: rhs,
            ..
        } => {
            max = max.max(expr_max_line(lhs)).max(expr_max_line(rhs));
        }
        ExprKind::IndexDefault {
            recv,
            index,
            default,
        } => {
            max = max
                .max(expr_max_line(recv))
                .max(expr_max_line(index))
                .max(expr_max_line(default));
        }
        ExprKind::Slice {
            recv,
            start,
            stop,
            step,
        } => {
            max = max.max(expr_max_line(recv));
            if let Some(s) = start {
                max = max.max(expr_max_line(s));
            }
            if let Some(s) = stop {
                max = max.max(expr_max_line(s));
            }
            if let Some(s) = step {
                max = max.max(expr_max_line(s));
            }
        }
        ExprKind::Compare { first, rest } => {
            max = max.max(expr_max_line(first));
            for (_, item) in rest {
                max = max.max(expr_max_line(item));
            }
        }
        ExprKind::Boolean { operands, .. }
        | ExprKind::Tuple(operands)
        | ExprKind::List(operands)
        | ExprKind::Set(operands) => {
            for item in operands {
                max = max.max(expr_max_line(item));
            }
        }
        ExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                max = max.max(expr_max_line(k)).max(expr_max_line(v));
            }
        }
        ExprKind::Call { func, args } => {
            max = max.max(expr_max_line(func));
            for a in args {
                max = max.max(expr_max_line(&a.value));
            }
        }
        ExprKind::Method { recv, args, .. } => {
            max = max.max(expr_max_line(recv));
            for a in args {
                max = max.max(expr_max_line(&a.value));
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, val) in fields {
                max = max.max(expr_max_line(val));
            }
        }
        ExprKind::PipeBind(pb) => {
            max = max
                .max(expr_max_line(&pb.input))
                .max(expr_max_line(&pb.body));
        }
        ExprKind::Lambda { body, .. } => {
            max = max.max(expr_max_line(body));
        }
        ExprKind::IfExp {
            cond,
            then,
            otherwise,
        } => {
            max = max
                .max(expr_max_line(cond))
                .max(expr_max_line(then))
                .max(expr_max_line(otherwise));
        }
        ExprKind::Match { subject, arms } => {
            max = max.max(expr_max_line(subject));
            for arm in arms {
                max = max.max(arm.line);
                if let Some(g) = &arm.guard {
                    max = max.max(expr_max_line(g));
                }
                max = max.max(expr_max_line(&arm.body));
            }
        }
        ExprKind::Comprehension {
            expr: body,
            clauses,
        }
        | ExprKind::SetComp {
            expr: body,
            clauses,
        } => {
            max = max.max(expr_max_line(body));
            for c in clauses {
                max = max.max(expr_max_line(&c.iter));
                if let Some(cond) = &c.cond {
                    max = max.max(expr_max_line(cond));
                }
            }
        }
        ExprKind::DictComp {
            key,
            value,
            clauses,
        } => {
            max = max.max(expr_max_line(key)).max(expr_max_line(value));
            for c in clauses {
                max = max.max(expr_max_line(&c.iter));
                if let Some(cond) = &c.cond {
                    max = max.max(expr_max_line(cond));
                }
            }
        }
        ExprKind::DoBlock { stmts, result }
        | ExprKind::UnsafeBlock { stmts, result }
        | ExprKind::AsyncBlock { stmts, result, .. } => {
            for s in stmts {
                max = max.max(stmt_max_line(s));
            }
            if let Some(r) = result {
                max = max.max(expr_max_line(r));
            }
        }
        _ => {}
    }
    max
}

fn stmt_max_line(stmt: &Stmt) -> u32 {
    let mut max = stmt.line;
    match &stmt.kind {
        StmtKind::Assign { targets, value } => {
            for t in targets {
                max = max.max(expr_max_line(t));
            }
            max = max.max(expr_max_line(value));
        }
        StmtKind::TypedAssign { value, .. } => {
            max = max.max(expr_max_line(value));
        }
        StmtKind::AugAssign { target, value, .. } => {
            max = max.max(expr_max_line(target)).max(expr_max_line(value));
        }
        StmtKind::Expr(e) | StmtKind::Assert(e) | StmtKind::Return(Some(e)) => {
            max = max.max(expr_max_line(e));
        }
        StmtKind::If { arms, otherwise } => {
            for (cond, body) in arms {
                max = max.max(expr_max_line(cond.expr()));
                for s in body {
                    max = max.max(stmt_max_line(s));
                }
            }
            if let Some(body) = otherwise {
                for s in body {
                    max = max.max(stmt_max_line(s));
                }
            }
        }
        StmtKind::Match { subject, arms } => {
            max = max.max(expr_max_line(subject));
            for arm in arms {
                max = max.max(arm.line);
                if let Some(g) = &arm.guard {
                    max = max.max(expr_max_line(g));
                }
                for s in &arm.body {
                    max = max.max(stmt_max_line(s));
                }
            }
        }
        StmtKind::While { cond, body } => {
            max = max.max(expr_max_line(cond.expr()));
            for s in body {
                max = max.max(stmt_max_line(s));
            }
        }
        StmtKind::For { iter, body, .. } => {
            max = max.max(expr_max_line(iter));
            for s in body {
                max = max.max(stmt_max_line(s));
            }
        }
        StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
            for s in body {
                max = max.max(stmt_max_line(s));
            }
        }
        StmtKind::When {
            body, otherwise, ..
        } => {
            for s in body {
                max = max.max(stmt_max_line(s));
            }
            if let Some(alt) = otherwise {
                for s in alt {
                    max = max.max(stmt_max_line(s));
                }
            }
        }
        _ => {}
    }
    max
}

fn collect_program_exprs<'a>(program: &'a Program, out: &mut Vec<&'a Expr>) {
    fn visit_expr<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        out.push(e);
        match &e.kind {
            ExprKind::TemplateArg {
                literal, ordinary, ..
            } => {
                visit_expr(literal, out);
                visit_expr(ordinary, out);
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Try(operand)
            | ExprKind::Await(operand)
            | ExprKind::Cast { expr: operand, .. }
            | ExprKind::Attr { recv: operand, .. } => visit_expr(operand, out),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Coalesce { lhs, rhs }
            | ExprKind::Pipe { lhs, rhs, .. }
            | ExprKind::Index {
                recv: lhs,
                index: rhs,
            } => {
                visit_expr(lhs, out);
                visit_expr(rhs, out);
            }
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => {
                visit_expr(recv, out);
                visit_expr(index, out);
                visit_expr(default, out);
            }
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => {
                visit_expr(recv, out);
                if let Some(s) = start {
                    visit_expr(s, out);
                }
                if let Some(s) = stop {
                    visit_expr(s, out);
                }
                if let Some(s) = step {
                    visit_expr(s, out);
                }
            }
            ExprKind::Range { start, stop, .. } => {
                visit_expr(start, out);
                visit_expr(stop, out);
            }
            ExprKind::Compare { first, rest } => {
                visit_expr(first, out);
                for (_, item) in rest {
                    visit_expr(item, out);
                }
            }
            ExprKind::Boolean { operands, .. }
            | ExprKind::Tuple(operands)
            | ExprKind::List(operands)
            | ExprKind::Set(operands) => {
                for item in operands {
                    visit_expr(item, out);
                }
            }
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    visit_expr(k, out);
                    visit_expr(v, out);
                }
            }
            ExprKind::Call { func, args } => {
                visit_expr(func, out);
                for a in args {
                    visit_expr(&a.value, out);
                }
            }
            ExprKind::Method { recv, args, .. } => {
                visit_expr(recv, out);
                for a in args {
                    visit_expr(&a.value, out);
                }
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, val) in fields {
                    visit_expr(val, out);
                }
            }
            ExprKind::PipeBind(pb) => {
                visit_expr(&pb.input, out);
                visit_expr(&pb.body, out);
            }
            ExprKind::Lambda { body, .. } => visit_expr(body, out),
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => {
                visit_expr(cond, out);
                visit_expr(then, out);
                visit_expr(otherwise, out);
            }
            ExprKind::Match { subject, arms } => {
                visit_expr(subject, out);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        visit_expr(g, out);
                    }
                    visit_expr(&arm.body, out);
                }
            }
            ExprKind::Comprehension { expr, clauses } | ExprKind::SetComp { expr, clauses } => {
                visit_expr(expr, out);
                for c in clauses {
                    visit_expr(&c.iter, out);
                    if let Some(cond) = &c.cond {
                        visit_expr(cond, out);
                    }
                }
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                visit_expr(key, out);
                visit_expr(value, out);
                for c in clauses {
                    visit_expr(&c.iter, out);
                    if let Some(cond) = &c.cond {
                        visit_expr(cond, out);
                    }
                }
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                for s in stmts {
                    visit_stmt(s, out);
                }
                if let Some(r) = result {
                    visit_expr(r, out);
                }
            }
            _ => {}
        }
    }

    fn visit_stmt<'a>(s: &'a Stmt, out: &mut Vec<&'a Expr>) {
        match &s.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    visit_expr(t, out);
                }
                visit_expr(value, out);
            }
            StmtKind::TypedAssign { value, .. } => visit_expr(value, out),
            StmtKind::AugAssign { target, value, .. } => {
                visit_expr(target, out);
                visit_expr(value, out);
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) => visit_expr(e, out),
            StmtKind::Return(Some(e)) => visit_expr(e, out),
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    visit_expr(cond.expr(), out);
                    for inner in body {
                        visit_stmt(inner, out);
                    }
                }
                if let Some(body) = otherwise {
                    for inner in body {
                        visit_stmt(inner, out);
                    }
                }
            }
            StmtKind::Match { subject, arms } => {
                visit_expr(subject, out);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        visit_expr(g, out);
                    }
                    for inner in &arm.body {
                        visit_stmt(inner, out);
                    }
                }
            }
            StmtKind::While { cond, body } => {
                visit_expr(cond.expr(), out);
                for inner in body {
                    visit_stmt(inner, out);
                }
            }
            StmtKind::For { iter, body, .. } => {
                visit_expr(iter, out);
                for inner in body {
                    visit_stmt(inner, out);
                }
            }
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                for inner in body {
                    visit_stmt(inner, out);
                }
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                for inner in body {
                    visit_stmt(inner, out);
                }
                if let Some(alt) = otherwise {
                    for inner in alt {
                        visit_stmt(inner, out);
                    }
                }
            }
            _ => {}
        }
    }

    for sec in &program.sections {
        for stmt in &sec.body {
            visit_stmt(stmt, out);
        }
    }
    for item in &program.items {
        match item {
            TopItem::Const(c) => visit_expr(&c.value, out),
            TopItem::Fn { stmt, .. } => visit_stmt(stmt, out),
            TopItem::Impl(imp) => {
                for (_, m) in &imp.methods {
                    visit_stmt(m, out);
                }
            }
            TopItem::Test(t) => {
                for s in &t.body {
                    visit_stmt(s, out);
                }
            }
            _ => {}
        }
    }
}

fn expr_dot_depth(expr: &Expr) -> usize {
    match &expr.kind {
        ExprKind::Attr { recv, .. } | ExprKind::Method { recv, .. } => 1 + expr_dot_depth(recv),
        _ => 0,
    }
}

fn line_chars_between(line_text: &str, start_col_1based: u32, end_col_1based: u32) -> String {
    let start = start_col_1based.saturating_sub(1) as usize;
    let end = end_col_1based.saturating_sub(1) as usize;
    if start >= end {
        return String::new();
    }
    line_text.chars().skip(start).take(end - start).collect()
}

fn find_best_expr<'a>(
    program: &'a Program,
    line_text: &str,
    line: u32,
    tok: &WordSpan,
    path_prefix: &[String],
    allow_dotted: bool,
) -> Option<&'a Expr> {
    let mut exprs = Vec::new();
    collect_program_exprs(program, &mut exprs);

    exprs
        .into_iter()
        .filter(|e| {
            if e.line != line {
                return false;
            }
            match &e.kind {
                ExprKind::Name(n) => {
                    path_prefix.is_empty() && n == &tok.word && e.col == tok.start_col
                }
                ExprKind::It => {
                    path_prefix.is_empty() && tok.word == "it" && e.col == tok.start_col
                }
                ExprKind::Path(segs) => {
                    segs.last().is_some_and(|s| s == &tok.word)
                        && segs.len() == path_prefix.len() + 1
                        && segs[..path_prefix.len()] == *path_prefix
                        && e.col <= tok.start_col
                        && line_chars_between(line_text, e.col, tok.start_col)
                            .chars()
                            .all(|c| {
                                c.is_alphanumeric()
                                    || c == '_'
                                    || c == '-'
                                    || c == ':'
                                    || c.is_whitespace()
                            })
                }
                ExprKind::StructLit { path, .. } => {
                    path.last().is_some_and(|s| s == &tok.word)
                        && path.len() == path_prefix.len() + 1
                        && path[..path_prefix.len()] == *path_prefix
                        && e.col <= tok.start_col
                        && !line_chars_between(line_text, e.col, tok.start_col).contains('{')
                }
                ExprKind::Method { name, .. } | ExprKind::Attr { name, .. } => {
                    allow_dotted && name == &tok.word && e.col <= tok.start_col
                }
                _ => false,
            }
        })
        .min_by_key(|e| {
            let is_leaf = matches!(
                &e.kind,
                ExprKind::Name(_) | ExprKind::Path(_) | ExprKind::It
            );
            (tok.start_col.saturating_sub(e.col), !is_leaf)
        })
}

fn find_expr_ending_near<'a>(
    program: &'a Program,
    line: u32,
    before_dot_col: u32,
    recv_str: &str,
    recv_start_col: u32,
) -> Option<&'a Expr> {
    let mut exprs = Vec::new();
    collect_program_exprs(program, &mut exprs);
    if is_ident(recv_str) {
        return exprs.into_iter().find(|e| {
            e.line == line
                && e.col == recv_start_col
                && (matches!(&e.kind, ExprKind::Name(n) if n == recv_str)
                    || (recv_str == "it" && matches!(&e.kind, ExprKind::It)))
        });
    }
    exprs
        .into_iter()
        .filter(|e| e.line == line && e.col >= recv_start_col && e.col <= before_dot_col)
        .min_by_key(|e| e.col)
}

// ------------------------------------------------------------------ Hover Formatting Helpers

fn hover_top_decl(program: &Program, analysis: &Analysis, line: u32, word: &str) -> Option<String> {
    for item in &program.items {
        match item {
            TopItem::Fn { is_pub, stmt } if stmt.line == line => {
                if let StmtKind::FnDef { name, .. } = &stmt.kind
                    && name == word
                {
                    let pub_kw = if *is_pub { "pub " } else { "" };
                    if let Some(sig) =
                        format_fn_sig_short(analysis, &Scope::Module(ROOT_MODULE_ID), name)
                            .or_else(|| {
                                format_fn_sig_short(
                                    analysis,
                                    &Scope::ModFn {
                                        module_id: ROOT_MODULE_ID,
                                        name: name.clone(),
                                    },
                                    name,
                                )
                            })
                            .or_else(|| format_fn_sig_short(analysis, &Scope::Common, name))
                            .or_else(|| {
                                format_fn_sig_short(
                                    analysis,
                                    &Scope::Fn {
                                        section: SectionKind::Common,
                                        name: name.clone(),
                                    },
                                    name,
                                )
                            })
                    {
                        return Some(format!("```aoclang\n{pub_kw}{sig}\n```"));
                    }
                }
            }
            TopItem::Impl(imp) => {
                for (m_pub, mstmt) in &imp.methods {
                    if mstmt.line == line
                        && let StmtKind::FnDef { name, .. } = &mstmt.kind
                        && name == word
                        && let Some((sc, key)) =
                            find_impl_method_scope_key(analysis, &imp.target, name)
                        && let Some(sig) = format_fn_sig_short(analysis, &sc, &key)
                    {
                        let pub_kw = if *m_pub { "pub " } else { "" };
                        return Some(format!("```aoclang\n{pub_kw}{sig}\n```"));
                    }
                }
            }
            TopItem::Struct(s) => {
                if s.line == line && s.name == word {
                    return Some(format_struct_hover_in_module(
                        analysis,
                        ROOT_MODULE_ID,
                        s.name.as_str(),
                    ));
                }
                if let Some(f) = s.fields.iter().find(|f| f.line == line && f.name == word) {
                    let pub_kw = if f.is_pub { "pub " } else { "" };
                    let ty_str = analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == ROOT_MODULE_ID && sd.name == s.name)
                        .and_then(|sd| sd.fields.iter().find(|(n, _, _)| n == &f.name))
                        .map(|(_, _, t)| {
                            format_type(&analysis.table.resolve(t), &analysis.type_names)
                        })
                        .unwrap_or_else(|| format_type_expr(&f.ty));
                    return Some(format!(
                        "```aoclang\n{pub_kw}{}.{}: {ty_str}\n```",
                        s.name, f.name
                    ));
                }
            }
            TopItem::Union(u) => {
                if u.line == line && u.name == word {
                    return Some(format_struct_hover_in_module(
                        analysis,
                        ROOT_MODULE_ID,
                        u.name.as_str(),
                    ));
                }
                if let Some(f) = u.fields.iter().find(|f| f.line == line && f.name == word) {
                    let pub_kw = if f.is_pub { "pub " } else { "" };
                    let ty_str = analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == ROOT_MODULE_ID && sd.name == u.name)
                        .and_then(|sd| sd.fields.iter().find(|(n, _, _)| n == &f.name))
                        .map(|(_, _, t)| {
                            format_type(&analysis.table.resolve(t), &analysis.type_names)
                        })
                        .unwrap_or_else(|| format_type_expr(&f.ty));
                    return Some(format!(
                        "```aoclang\n{pub_kw}{}.{}: {ty_str}\n```",
                        u.name, f.name
                    ));
                }
            }
            TopItem::Bitfield(b) => {
                if b.line == line && b.name == word {
                    return Some(format_struct_hover_in_module(
                        analysis,
                        ROOT_MODULE_ID,
                        b.name.as_str(),
                    ));
                }
                if let Some(f) = b.fields.iter().find(|f| f.line == line && f.name == word) {
                    let ty_str = analysis
                        .struct_defs
                        .values()
                        .find(|sd| sd.module_id == ROOT_MODULE_ID && sd.name == b.name)
                        .and_then(|sd| sd.fields.iter().find(|(n, _, _)| n == &f.name))
                        .map(|(_, _, t)| {
                            format_type(&analysis.table.resolve(t), &analysis.type_names)
                        })
                        .unwrap_or_else(|| format_type_expr(&f.ty));
                    return Some(format!(
                        "```aoclang\n{}.{}: {ty_str} : {}\n```",
                        b.name, f.name, f.bits
                    ));
                }
            }
            TopItem::Enum(e) => {
                if e.line == line && e.name == word {
                    return Some(format_enum_hover_in_module(
                        analysis,
                        ROOT_MODULE_ID,
                        e.name.as_str(),
                    ));
                }
                for v in &e.variants {
                    if v.line == line && v.name == word {
                        return Some(format!("```aoclang\n{}::{}\n```", e.name, v.name));
                    }
                    if let aoclang_core::ast::EnumVariantKind::Struct(vfields) = &v.kind
                        && let Some(f) = vfields.iter().find(|f| f.line == line && f.name == word)
                    {
                        return Some(format!(
                            "```aoclang\n{}::{}.{}: {}\n```",
                            e.name,
                            v.name,
                            f.name,
                            format_type_expr(&f.ty)
                        ));
                    }
                }
            }
            TopItem::TypeAlias(ta) if ta.line == line && ta.name == word => {
                return hover_local_type_alias_ast(program, word);
            }
            TopItem::Const(c) if c.line == line && c.name == word => {
                if let Some(ty) = analysis.expr_types.get(&c.value.id) {
                    let resolved = analysis.table.resolve(ty);
                    return Some(format!(
                        "```aoclang\nconst {}: {}\n```",
                        c.name,
                        format_type(&resolved, &analysis.type_names)
                    ));
                }
            }
            _ => {}
        }
    }
    for sec in &program.sections {
        for stmt in &sec.body {
            if stmt.line == line
                && let StmtKind::FnDef { name, .. } = &stmt.kind
                && name == word
            {
                let sec_scope = match sec.kind {
                    SectionKind::Const | SectionKind::Common => Scope::Common,
                    other => Scope::Part(other),
                };
                if let Some(sig) = format_fn_sig_short(analysis, &sec_scope, name).or_else(|| {
                    format_fn_sig_short(
                        analysis,
                        &Scope::Fn {
                            section: sec.kind,
                            name: name.clone(),
                        },
                        name,
                    )
                }) {
                    return Some(format!("```aoclang\n{sig}\n```"));
                }
            }
        }
    }
    None
}

fn format_struct_def_hover(analysis: &Analysis, sdef: &infer::StructDefInfo) -> String {
    let kw = if sdef.is_union {
        "union"
    } else if sdef.is_bitfield {
        "bitfield"
    } else {
        "struct"
    };
    let mut out = format!("```aoclang\n{kw} {}", sdef.name);
    if !sdef.generics.is_empty() {
        let gs: Vec<_> = sdef.generics.iter().map(|g| g.name.as_str()).collect();
        out.push_str(&format!("<{}>", gs.join(", ")));
    }
    if sdef.is_bitfield
        && let Some(ref backing) = sdef.bitfield_backing
    {
        let r = analysis.table.resolve(backing);
        out.push_str(&format!(" : {}", format_type(&r, &analysis.type_names)));
    }
    out.push_str(" {\n");
    for (fname, is_pub, fty) in &sdef.fields {
        let pub_kw = if *is_pub { "pub " } else { "" };
        let rty = analysis.table.resolve(fty);
        if sdef.is_bitfield
            && let Some((_, bits, _)) = sdef.bitfield_fields.iter().find(|(n, _, _)| n == fname)
        {
            out.push_str(&format!(
                "    {pub_kw}{fname}: {} : {bits}\n",
                format_type(&rty, &analysis.type_names)
            ));
        } else {
            out.push_str(&format!(
                "    {pub_kw}{fname}: {}\n",
                format_type(&rty, &analysis.type_names)
            ));
        }
    }
    out.push_str("}\n```");
    out
}

fn format_struct_hover_in_module(analysis: &Analysis, module_id: usize, name: &str) -> String {
    if let Some(sdef) = analysis
        .struct_defs
        .values()
        .find(|s| s.module_id == module_id && s.name == name)
        .or_else(|| analysis.struct_defs.values().find(|s| s.name == name))
    {
        format_struct_def_hover(analysis, sdef)
    } else {
        format!("```aoclang\nstruct {name}\n```")
    }
}

fn format_enum_def_hover(analysis: &Analysis, edef: &infer::EnumDefInfo) -> String {
    let mut out = format!("```aoclang\nenum {}", edef.name);
    if !edef.generics.is_empty() {
        let gs: Vec<_> = edef.generics.iter().map(|g| g.name.as_str()).collect();
        out.push_str(&format!("<{}>", gs.join(", ")));
    }
    out.push_str(" {\n");
    for (vname, vinfo) in &edef.variants {
        match vinfo {
            infer::EnumVariantInfo::Unit => out.push_str(&format!("    {vname}\n")),
            infer::EnumVariantInfo::Tuple(tys) => {
                let ts: Vec<_> = tys
                    .iter()
                    .map(|t| format_type(&analysis.table.resolve(t), &analysis.type_names))
                    .collect();
                out.push_str(&format!("    {vname}({})\n", ts.join(", ")));
            }
            infer::EnumVariantInfo::Struct(flds) => {
                let fs: Vec<_> = flds
                    .iter()
                    .map(|(fnm, _, t)| {
                        format!(
                            "{fnm}: {}",
                            format_type(&analysis.table.resolve(t), &analysis.type_names)
                        )
                    })
                    .collect();
                out.push_str(&format!("    {vname} {{ {} }}\n", fs.join(", ")));
            }
        }
    }
    out.push_str("}\n```");
    out
}

fn format_enum_hover_in_module(analysis: &Analysis, module_id: usize, name: &str) -> String {
    if let Some(edef) = analysis
        .enum_defs
        .values()
        .find(|e| e.module_id == module_id && e.name == name)
        .or_else(|| analysis.enum_defs.values().find(|e| e.name == name))
    {
        format_enum_def_hover(analysis, edef)
    } else {
        format!("```aoclang\nenum {name}\n```")
    }
}

fn display_fn_name(name: &str) -> &str {
    if let Some((_, mname)) = parse_impl_internal_name(name) {
        mname
    } else {
        name.rsplit("::").next().unwrap_or(name)
    }
}

fn format_fn_sig_short(analysis: &Analysis, scope: &Scope, name: &str) -> Option<String> {
    let short_name = display_fn_name(name);
    if let Some(rfs) = analysis.fn_sigs.get(&(scope.clone(), name.to_string())) {
        let info = analysis.functions.get(&(scope.clone(), name.to_string()));
        let use_sig_params =
            !rfs.sig.params.is_empty() || info.is_none_or(|inf| inf.params.is_empty());
        if use_sig_params {
            let mut params = Vec::new();
            for (idx, p) in rfs.sig.params.iter().enumerate() {
                let own = match p.ownership {
                    aoclang_core::ast::OwnershipMode::Default => "",
                    aoclang_core::ast::OwnershipMode::Mut => "mut ",
                    aoclang_core::ast::OwnershipMode::Own => "own ",
                };
                let ty_str = info
                    .and_then(|inf| inf.params.get(idx))
                    .map(|t| format_type(&analysis.table.resolve(t), &analysis.type_names))
                    .unwrap_or_else(|| "?".to_string());
                params.push(format!("{own}{}: {ty_str}", p.name));
            }
            let ret = info
                .map(|inf| {
                    let r = analysis.table.resolve(&inf.ret);
                    if inf.may_return_null && !matches!(r, Type::Opt(_)) {
                        format!("{}?", format_type(&r, &analysis.type_names))
                    } else {
                        format_type(&r, &analysis.type_names)
                    }
                })
                .unwrap_or_else(|| "Unit".to_string());
            return Some(format!("fn {short_name}({}) -> {ret}", params.join(", ")));
        }
    }
    if let Some(inf) = analysis.functions.get(&(scope.clone(), name.to_string())) {
        let params: Vec<_> = inf
            .params
            .iter()
            .map(|t| format_type(&analysis.table.resolve(t), &analysis.type_names))
            .collect();
        let ret_r = analysis.table.resolve(&inf.ret);
        let ret = if inf.may_return_null && !matches!(ret_r, Type::Opt(_)) {
            format!("{}?", format_type(&ret_r, &analysis.type_names))
        } else {
            format_type(&ret_r, &analysis.type_names)
        };
        return Some(format!("fn {short_name}({}) -> {ret}", params.join(", ")));
    }
    None
}

fn format_fn_hover(analysis: &Analysis, scope: &Scope, name: &str) -> Option<String> {
    format_fn_sig_short(analysis, scope, name).map(|sig| format!("```aoclang\n{sig}\n```"))
}

fn hover_member(
    analysis: &Analysis,
    _graph: &ModuleGraph,
    rust_crates: &BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    recv_ty: &Type,
    member: &str,
) -> Option<String> {
    match recv_ty {
        Type::Struct { id, args } => {
            if let Some(sdef) = analysis.struct_defs.get(id)
                && let Some((fname, _, fty)) = sdef.fields.iter().find(|(n, _, _)| n == member)
            {
                let rty = substitute_type_args(&analysis.table.resolve(fty), &sdef.generics, args);
                let ty_str = format_type(&rty, &analysis.type_names);
                if sdef.is_bitfield
                    && let Some((_, bits, _)) =
                        sdef.bitfield_fields.iter().find(|(n, _, _)| n == fname)
                {
                    return Some(format!(
                        "```aoclang\n{}.{fname}: {ty_str} : {bits}\n```",
                        sdef.name
                    ));
                }
                return Some(format!("```aoclang\n{}.{fname}: {ty_str}\n```", sdef.name));
            }
            if let Some((mscope, fn_key)) = analysis.impl_methods.get(&(*id, member.to_string())) {
                return format_fn_hover(analysis, mscope, fn_key);
            }
        }
        Type::Enum { id, .. } => {
            if let Some((mscope, fn_key)) = analysis.impl_methods.get(&(*id, member.to_string())) {
                return format_fn_hover(analysis, mscope, fn_key);
            }
        }
        Type::ForeignRust { path, .. } => {
            for (rm, _) in rust_crates.values() {
                if let Some(rs) = rm
                    .structs
                    .iter()
                    .find(|s| s.path == *path || path.ends_with(&format!("::{}", s.name)))
                {
                    if let Some(f) = rs.fields.iter().find(|f| f.name == member) {
                        return Some(format!("```rust\n{}.{}: {}\n```", rs.name, f.name, f.ty));
                    }
                    if let Some(m) = rs.methods.iter().find(|m| m.name == member) {
                        return Some(format!("```rust\n{}\n```", format_rust_fn_sig(m)));
                    }
                }
                if let Some(re) = rm
                    .enums
                    .iter()
                    .find(|e| e.path == *path || path.ends_with(&format!("::{}", e.name)))
                    && let Some(m) = re.methods.iter().find(|m| m.name == member)
                {
                    return Some(format!("```rust\n{}\n```", format_rust_fn_sig(m)));
                }
            }
        }
        _ => {}
    }

    for entry in builtins::members_for_type(recv_ty) {
        if entry.name == member {
            return Some(format!(
                "```aoclang\n{}: {}\n```\n{}",
                entry.name, entry.signature, entry.doc
            ));
        }
    }
    None
}

impl UnitAnalysis {
    fn hover_colon_path(
        &self,
        good: &GoodSnapshot,
        rust_crates: &BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
        segs: &[String],
        word: &str,
    ) -> Option<String> {
        if segs.first().map(String::as_str) == Some("rust") {
            return hover_rust_segments(rust_crates, &segs[1..]);
        }
        if (segs.len() == 2 && is_imported_vis_alias(&good.program, &segs[0]))
            || (segs.len() == 3 && segs[0] == "std" && segs[1] == "vis")
        {
            return format_vis_item_hover(word, None);
        }
        if segs.len() == 3
            && segs[0] == "std"
            && segs[1] == "aoc"
            && aoclang_core::infer::AOC_PRELUDE.contains(&word)
        {
            return format_aoc_item_hover(word, None);
        }
        if segs.len() == 2 {
            // Local imported module
            if let Some(mod_id) =
                resolve_local_module_alias_id(&good.program, &good.module_graph, &segs[0])
            {
                return self.hover_module_item(
                    &good.module_graph,
                    Some(&good.analysis),
                    mod_id,
                    word,
                    None,
                );
            }
            // Enum variant or static method
            if let Some(edef) = resolve_enum_def_by_name(&good.program, good, &segs[0])
                && let Some(md) = format_enum_member_or_method_hover(&good.analysis, edef, word)
            {
                return Some(md);
            }
            // Struct / union / bitfield static `impl` method (`Pt::new`)
            if let Some(sdef) = resolve_struct_def_by_name(&good.program, good, &segs[0])
                && let Some((mscope, fn_key)) =
                    good.analysis.impl_methods.get(&(sdef.id, word.to_string()))
                && is_impl_method_visible(&good.analysis, mscope, fn_key)
            {
                return format_fn_hover(&good.analysis, mscope, fn_key);
            }
        }
        if segs.len() == 3
            && let Some(mod_id) =
                resolve_local_module_alias_id(&good.program, &good.module_graph, &segs[0])
            && good
                .module_graph
                .modules
                .get(mod_id)
                .is_some_and(|m| self.is_within_allowed_roots(&m.path))
            && let Some((target_mid, orig_name)) =
                resolve_exported_item_in_module(&good.module_graph, mod_id, &segs[1])
            && good
                .module_graph
                .modules
                .get(target_mid)
                .is_some_and(|m| self.is_within_allowed_roots(&m.path))
        {
            if let Some(edef) = good
                .analysis
                .enum_defs
                .values()
                .find(|e| e.module_id == target_mid && e.name == orig_name && e.is_pub)
                && let Some(md) = format_enum_member_or_method_hover(&good.analysis, edef, word)
            {
                return Some(md);
            }
            if let Some(sdef) = good
                .analysis
                .struct_defs
                .values()
                .find(|s| s.module_id == target_mid && s.name == orig_name && s.is_pub)
                && let Some((mscope, fn_key)) =
                    good.analysis.impl_methods.get(&(sdef.id, word.to_string()))
                && is_impl_method_visible(&good.analysis, mscope, fn_key)
            {
                return format_fn_hover(&good.analysis, mscope, fn_key);
            }
        }
        None
    }
}

fn format_enum_member_or_method_hover(
    analysis: &Analysis,
    edef: &infer::EnumDefInfo,
    word: &str,
) -> Option<String> {
    if let Some((_, vinfo)) = edef.variants.iter().find(|(vn, _)| vn == word) {
        return Some(match vinfo {
            infer::EnumVariantInfo::Unit => {
                format!("```aoclang\n{}::{word}\n```", edef.name)
            }
            infer::EnumVariantInfo::Tuple(tys) => {
                let ts: Vec<_> = tys
                    .iter()
                    .map(|t| format_type(&analysis.table.resolve(t), &analysis.type_names))
                    .collect();
                format!("```aoclang\n{}::{word}({})\n```", edef.name, ts.join(", "))
            }
            infer::EnumVariantInfo::Struct(fs) => {
                let fstrs: Vec<_> = fs
                    .iter()
                    .map(|(n, _, t)| {
                        format!(
                            "{n}: {}",
                            format_type(&analysis.table.resolve(t), &analysis.type_names)
                        )
                    })
                    .collect();
                format!(
                    "```aoclang\n{}::{word} {{ {} }}\n```",
                    edef.name,
                    fstrs.join(", ")
                )
            }
        });
    }
    if let Some((mscope, fn_key)) = analysis.impl_methods.get(&(edef.id, word.to_string()))
        && is_impl_method_visible(analysis, mscope, fn_key)
    {
        return format_fn_hover(analysis, mscope, fn_key);
    }
    None
}

fn hover_rust_segments(
    rust_crates: &BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    segs: &[String],
) -> Option<String> {
    if segs.is_empty() {
        return None;
    }
    let crate_name = segs[0].replace('-', "_");
    let (rm, _) = rust_crates.get(&crate_name)?;
    let full = format!("{crate_name}::{}", segs[1..].join("::"));
    if let Some(f) = rm.fns.iter().find(|f| f.path == full) {
        return Some(format!("```rust\n{}\n```", format_rust_fn_sig(f)));
    }
    for s in &rm.structs {
        if s.path == full {
            return Some(format!("```rust\npub struct {}\n```", s.path));
        }
        if let Some(m) = s.methods.iter().find(|m| m.path == full) {
            return Some(format!("```rust\n{}\n```", format_rust_fn_sig(m)));
        }
    }
    for e in &rm.enums {
        if e.path == full {
            return Some(format!("```rust\npub enum {}\n```", e.path));
        }
        if let Some(m) = e.methods.iter().find(|m| m.path == full) {
            return Some(format!("```rust\n{}\n```", format_rust_fn_sig(m)));
        }
    }
    if let Some((_, target)) = rm.reexports.iter().find(|(a, _)| a == &full) {
        return Some(format!("```rust\npub use {target} as {full}\n```"));
    }
    None
}

fn hover_resolved_ref(
    analysis: &Analysis,
    graph: &ModuleGraph,
    rust_crates: &BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    resolved: &ResolvedRef,
    expr_ty: Option<&Type>,
) -> Option<String> {
    match resolved {
        ResolvedRef::ModFn { module_id, name } => {
            let scope = if *module_id == ROOT_MODULE_ID {
                Scope::ModFn {
                    module_id: ROOT_MODULE_ID,
                    name: name.clone(),
                }
            } else {
                Scope::Module(*module_id)
            };
            format_fn_hover(analysis, &scope, name).or_else(|| {
                let _ = graph;
                format_fn_hover(analysis, &Scope::Module(*module_id), name)
            })
        }
        ResolvedRef::ModConst { module_id, name } => {
            let ty_str = expr_ty
                .map(|t| format_type(&analysis.table.resolve(t), &analysis.type_names))
                .unwrap_or_else(|| "?".to_string());
            let _ = module_id;
            Some(format!("```aoclang\nconst {name}: {ty_str}\n```"))
        }
        ResolvedRef::StructCtor { type_id } => analysis
            .struct_defs
            .get(type_id)
            .map(|s| format_struct_def_hover(analysis, s)),
        ResolvedRef::EnumVariant { type_id, variant } => analysis
            .enum_defs
            .get(type_id)
            .map(|e| format!("```aoclang\n{}::{variant}\n```", e.name)),
        ResolvedRef::TypeMethod { type_id, name } => {
            if let Some((mscope, fn_key)) = analysis.impl_methods.get(&(*type_id, name.clone())) {
                return format_fn_hover(analysis, mscope, fn_key);
            }
            None
        }
        ResolvedRef::ExternalPath(full_path) => {
            let segs: Vec<String> = full_path.split("::").map(str::to_string).collect();
            if let Some(md) = hover_rust_segments(rust_crates, &segs) {
                return Some(md);
            }
            expr_ty.map(|t| {
                format!(
                    "```rust\n{full_path}: {}\n```",
                    format_type(&analysis.table.resolve(t), &analysis.type_names)
                )
            })
        }
        ResolvedRef::Builtin(bname) => {
            if let Some(op) = aoclang_core::infer::vis::strip_vis_builtin(bname)
                && let Some(ve) = builtins::lookup_vis_op(op)
            {
                return Some(format!("```aoclang\n{}\n```\n{}", ve.signature, ve.doc));
            }
            if let Some(b) = builtins::lookup_builtin(bname, &CompileOptions::aoc_default()) {
                return Some(format!("```aoclang\n{}\n```\n{}", b.signature, b.doc));
            }
            None
        }
        _ => None,
    }
}

fn is_vis_import_decl(decl: &ImportDecl) -> bool {
    match &decl.root {
        ImportRoot::Package(pkg) if pkg == "vis" => decl.sub_path.is_empty(),
        ImportRoot::Package(pkg) if pkg == "std" => {
            decl.sub_path.len() == 1 && decl.sub_path[0] == "vis"
        }
        _ => false,
    }
}

fn is_imported_vis_alias(prog: &Program, ident: &str) -> bool {
    prog.imports.iter().any(|decl| {
        is_vis_import_decl(decl)
            && match &decl.spec {
                ImportSpec::Module { alias } => alias.as_deref().unwrap_or("vis") == ident,
                ImportSpec::Glob => ident == "vis",
                ImportSpec::Items(_) => false,
            }
    })
}

fn push_vis_namespace_completions(
    prefix: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    for ve in builtins::VIS_MODULE_ENTRIES {
        if ve.name.starts_with(prefix) && seen.insert(ve.name.to_string()) {
            out.push(CompletionCandidate {
                label: ve.name.to_string(),
                kind: 3,
                detail: Some(ve.signature.to_string()),
                documentation: Some(ve.doc.to_string()),
            });
        }
    }
    if "VisScene".starts_with(prefix) && seen.insert("VisScene".to_string()) {
        out.push(CompletionCandidate {
            label: "VisScene".to_string(),
            kind: 7,
            detail: Some("type VisScene".to_string()),
            documentation: Some("Opaque handle to an open visualization scene.".to_string()),
        });
    }
}

fn lookup_scope_hover(
    program: &Program,
    analysis: &Analysis,
    graph: &ModuleGraph,
    scope: &Scope,
    word: &str,
) -> Option<String> {
    if let Some(ty) = lookup_var_type_in_scope(analysis, scope, word) {
        let is_const = analysis.constants.contains(word);
        let prefix = if is_const { "const " } else { "let " };
        return Some(format!(
            "```aoclang\n{prefix}{word}: {}\n```\n{}",
            format_type(&ty, &analysis.type_names),
            aoclang_core::types::name(&ty)
        ));
    }
    for sc in [
        scope.clone(),
        Scope::Module(ROOT_MODULE_ID),
        Scope::ModFn {
            module_id: ROOT_MODULE_ID,
            name: word.to_string(),
        },
        Scope::Fn {
            section: SectionKind::Common,
            name: word.to_string(),
        },
        Scope::Common,
    ] {
        if let Some(md) = format_fn_hover(analysis, &sc, word) {
            return Some(md);
        }
    }
    if let Some(sdef) = analysis
        .struct_defs
        .values()
        .find(|s| s.module_id == ROOT_MODULE_ID && s.name == word)
    {
        return Some(format_struct_def_hover(analysis, sdef));
    }
    if let Some(edef) = analysis
        .enum_defs
        .values()
        .find(|e| e.module_id == ROOT_MODULE_ID && e.name == word)
    {
        return Some(format_enum_def_hover(analysis, edef));
    }
    if let Some(md) = hover_local_type_alias_ast(program, word) {
        return Some(md);
    }
    let _ = graph;
    None
}

fn lookup_var_type_in_scope(analysis: &Analysis, scope: &Scope, name: &str) -> Option<Type> {
    for sc in [scope, &Scope::Common, &Scope::Module(ROOT_MODULE_ID)] {
        if let Some(ty) = analysis.vars.get(&(sc.clone(), name.to_string())) {
            let res = analysis.table.resolve(ty);
            if !matches!(res, Type::Var(_) | Type::Error) {
                return Some(res);
            }
        }
        // Check shadowed bindings like `x#1`
        for ((vsc, vname), ty) in &analysis.vars {
            if vsc == sc && vname.split('#').next() == Some(name) {
                let res = analysis.table.resolve(ty);
                if !matches!(res, Type::Var(_) | Type::Error) {
                    return Some(res);
                }
            }
        }
    }
    None
}

fn format_rust_fn_sig(f: &aoclang_rustmeta::RustFnMeta) -> String {
    let uns = if f.is_unsafe { "unsafe " } else { "" };
    let asn = if f.is_async { "async " } else { "" };
    let params: Vec<_> = f
        .params
        .iter()
        .map(|p| {
            if p.is_self {
                p.ty.clone()
            } else {
                format!("{}: {}", p.name, p.ty)
            }
        })
        .collect();
    format!(
        "{uns}{asn}fn {}({}) -> {}",
        f.path,
        params.join(", "),
        f.ret
    )
}

// ------------------------------------------------------------------ Text Cursor Helpers

struct WordSpan {
    word: String,
    start_col: u32,
    end_col: u32,
}

fn is_bang_call_after(chars: &[char], bang_idx: usize) -> bool {
    let mut j = bang_idx + 1;
    while j < chars.len() && matches!(chars[j], ' ' | '\t') {
        j += 1;
    }
    chars.get(j).is_some_and(|c| matches!(c, '(' | '[' | '{'))
}

fn word_at_col(line_text: &str, col_1based: u32) -> Option<WordSpan> {
    let chars: Vec<char> = line_text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut idx = col_1based.saturating_sub(1) as usize;
    if idx >= chars.len() {
        idx = chars.len() - 1;
    }
    if !is_word_char(chars[idx]) && idx > 0 && is_word_char(chars[idx - 1]) {
        idx -= 1;
    }
    if !is_word_char(chars[idx]) {
        return None;
    }
    let mut start = idx;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    if end < chars.len() && chars[end] == '!' && is_bang_call_after(&chars, end) {
        end += 1;
    }
    let word: String = chars[start..end].iter().collect();
    Some(WordSpan {
        word,
        start_col: start as u32 + 1,
        end_col: end as u32 + 1,
    })
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().enumerate().all(|(i, c)| {
            if i == 0 {
                c.is_alphabetic() || c == '_'
            } else {
                c.is_alphanumeric() || c == '_'
            }
        })
}

fn dotted_prefix_before(line_text: &str, word_start_col_1based: u32) -> Option<(String, u32)> {
    let chars: Vec<char> = line_text.chars().collect();
    let idx = word_start_col_1based.saturating_sub(1) as usize;
    let before: String = chars.iter().take(idx).collect();
    let trimmed = before.trim_end();
    let before_dot = trimmed.strip_suffix('.')?;
    // Ignore `..` / `..=`
    if before_dot.ends_with('.') {
        return None;
    }
    Some(extract_receiver_expr_with_col(before_dot))
}

fn colon_path_before(line_text: &str, word_start_col_1based: u32) -> Vec<String> {
    let chars: Vec<char> = line_text.chars().collect();
    let idx = word_start_col_1based.saturating_sub(1) as usize;
    let before: String = chars.iter().take(idx).collect();
    let mut segs = Vec::new();
    let mut cur = before.trim_end();
    while let Some(before_colons) = cur.strip_suffix("::") {
        let t = before_colons.trim_end();
        let seg: String = t
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if seg.is_empty() {
            break;
        }
        segs.push(seg.clone());
        let drop_len = t.len() - seg.len();
        cur = &t[..drop_len];
    }
    segs.reverse();
    segs
}

fn split_dot_context(before_cursor: &str) -> Option<(String, u32, String)> {
    let prefix = trailing_ident_prefix(before_cursor);
    let rest = &before_cursor[..before_cursor.len() - prefix.len()];
    let before_dot = rest.trim_end().strip_suffix('.')?;
    if before_dot.ends_with('.') {
        return None;
    }
    let (recv, recv_start_col) = extract_receiver_expr_with_col(before_dot);
    if recv.is_empty() {
        return None;
    }
    Some((recv, recv_start_col, prefix))
}

fn split_colon_context(before_cursor: &str) -> Option<(Vec<String>, String)> {
    let prefix = trailing_ident_prefix(before_cursor);
    let rest = &before_cursor[..before_cursor.len() - prefix.len()];
    if !rest.trim_end().ends_with("::") {
        return None;
    }
    let col_1based = (before_cursor.chars().count() - prefix.chars().count()) as u32 + 1;
    let segs = colon_path_before(before_cursor, col_1based);
    if segs.is_empty() {
        return None;
    }
    Some((segs, prefix))
}

fn trailing_ident_prefix(s: &str) -> String {
    let collected: String = s
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '!')
        .collect();
    collected.chars().rev().collect()
}

fn extract_receiver_expr_with_col(s: &str) -> (String, u32) {
    let trimmed = s.trim_end();
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = chars.len();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    while i > 0 {
        let ch = chars[i - 1];
        match ch {
            ')' => paren += 1,
            '(' => {
                if paren == 0 {
                    break;
                }
                paren -= 1;
            }
            ']' => bracket += 1,
            '[' => {
                if bracket == 0 {
                    break;
                }
                bracket -= 1;
            }
            '?' if paren == 0
                && bracket == 0
                && (chars.get(i) == Some(&'?') || (i >= 2 && chars[i - 2] == '?')) =>
            {
                break;
            }
            c if paren == 0
                && bracket == 0
                && !c.is_alphanumeric()
                && c != '_'
                && c != '.'
                && c != ':'
                && c != '!'
                && c != '?' =>
            {
                break;
            }
            _ => {}
        }
        i -= 1;
    }
    let raw_slice: String = chars[i..].iter().collect();
    let trimmed_start = raw_slice.trim_start();
    let leading_ws = raw_slice.chars().count() - trimmed_start.chars().count();
    let start_col = (i + leading_ws) as u32 + 1;
    (trimmed_start.to_string(), start_col)
}

impl UnitAnalysis {
    fn try_parse_imports_only(&self) -> Option<Program> {
        let mut header_lines = Vec::new();
        for (idx, l) in self.source.lines().enumerate() {
            let clean = if idx == 0 {
                l.strip_prefix('\u{feff}').unwrap_or(l)
            } else {
                l
            };
            let t = clean.trim_start();
            if t.is_empty()
                || t.starts_with("//")
                || t.starts_with("use ")
                || t.starts_with("import ")
                || t.starts_with("pub import ")
                || t.starts_with("pub use ")
            {
                header_lines.push(clean);
            } else {
                break;
            }
        }
        if header_lines.is_empty() {
            return None;
        }
        let mut snippet = header_lines.join("\n");
        if self.opts.profile == CompileProfile::Aoc {
            snippet.push_str("\npart1:\n    pass\n");
        } else {
            snippet.push_str("\nfn __lsp_stub():\n    pass\n");
        }
        let tokens = lexer::lex_with_profile(&snippet, self.opts.profile).ok()?;
        parser::parse_with_profile(&tokens, self.opts.profile).ok()
    }
}

// ------------------------------------------------------------------ Type, Alias, Field, Symbol & Folding Helpers

fn substitute_type_args(ty: &Type, generics: &[GenericParam], args: &[Type]) -> Type {
    if generics.is_empty() || args.is_empty() {
        return ty.clone();
    }
    match ty {
        Type::Generic(name) => generics
            .iter()
            .position(|g| g.name == *name)
            .and_then(|i| args.get(i))
            .cloned()
            .unwrap_or_else(|| ty.clone()),
        Type::List(t) => Type::List(Box::new(substitute_type_args(t, generics, args))),
        Type::Set(t) => Type::Set(Box::new(substitute_type_args(t, generics, args))),
        Type::Dict(k, v) => Type::Dict(
            Box::new(substitute_type_args(k, generics, args)),
            Box::new(substitute_type_args(v, generics, args)),
        ),
        Type::Tuple(ts) => Type::Tuple(
            ts.iter()
                .map(|t| substitute_type_args(t, generics, args))
                .collect(),
        ),
        Type::Opt(t) => Type::Opt(Box::new(substitute_type_args(t, generics, args))),
        Type::Result(ok, err) => Type::Result(
            Box::new(substitute_type_args(ok, generics, args)),
            Box::new(substitute_type_args(err, generics, args)),
        ),
        Type::Slice { elem, mutable } => Type::Slice {
            elem: Box::new(substitute_type_args(elem, generics, args)),
            mutable: *mutable,
        },
        Type::Array { elem, len } => Type::Array {
            elem: Box::new(substitute_type_args(elem, generics, args)),
            len: *len,
        },
        Type::Ptr { mutable, inner } => Type::Ptr {
            mutable: *mutable,
            inner: Box::new(substitute_type_args(inner, generics, args)),
        },
        Type::NonNull(t) => Type::NonNull(Box::new(substitute_type_args(t, generics, args))),
        Type::Future(t) => Type::Future(Box::new(substitute_type_args(t, generics, args))),
        Type::Struct { id, args: sargs } => Type::Struct {
            id: *id,
            args: sargs
                .iter()
                .map(|a| substitute_type_args(a, generics, args))
                .collect(),
        },
        Type::Enum { id, args: eargs } => Type::Enum {
            id: *id,
            args: eargs
                .iter()
                .map(|a| substitute_type_args(a, generics, args))
                .collect(),
        },
        Type::ForeignRust {
            path,
            args: rargs,
            copy,
            send_sync,
        } => Type::ForeignRust {
            path: path.clone(),
            args: rargs
                .iter()
                .map(|a| substitute_type_args(a, generics, args))
                .collect(),
            copy: *copy,
            send_sync: *send_sync,
        },
        Type::Func { tier, params, ret } => Type::Func {
            tier: *tier,
            params: params
                .iter()
                .map(|p| substitute_type_args(p, generics, args))
                .collect(),
            ret: Box::new(substitute_type_args(ret, generics, args)),
        },
        _ => ty.clone(),
    }
}

fn format_type_expr(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, args } => {
            let base = path.join("::");
            if args.is_empty() {
                base
            } else {
                let arg_strs: Vec<_> = args.iter().map(format_type_expr).collect();
                format!("{base}<{}>", arg_strs.join(", "))
            }
        }
        TypeExpr::Opt(inner) => format!("{}?", format_type_expr(inner)),
        TypeExpr::Tuple(items) => {
            let strs: Vec<_> = items.iter().map(format_type_expr).collect();
            format!("({})", strs.join(", "))
        }
        TypeExpr::Slice { elem, mutable } => {
            if *mutable {
                format!("&mut [{}]", format_type_expr(elem))
            } else {
                format!("&[{}]", format_type_expr(elem))
            }
        }
        TypeExpr::StrSlice => "&str".to_string(),
        TypeExpr::Array { elem, len } => format!("[{}; {len}]", format_type_expr(elem)),
        TypeExpr::FnPtr { tier, params, ret } => {
            let prefix = match tier {
                FuncTier::FnPtr | FuncTier::Local => "fn",
                FuncTier::Sync => "sync fn",
                FuncTier::ExternC => "extern \"C\" fn",
            };
            let pstrs: Vec<_> = params.iter().map(format_type_expr).collect();
            match ret {
                Some(r) => format!("{prefix}({}) -> {}", pstrs.join(", "), format_type_expr(r)),
                None => format!("{prefix}({})", pstrs.join(", ")),
            }
        }
        TypeExpr::Ptr { mutable, inner } => {
            if *mutable {
                format!("*mut {}", format_type_expr(inner))
            } else {
                format!("*const {}", format_type_expr(inner))
            }
        }
        TypeExpr::Unit => "()".to_string(),
    }
}

fn parse_impl_internal_name(name: &str) -> Option<(TypeId, &str)> {
    let rest = name.strip_prefix("__impl_")?;
    let (id_str, mname) = rest.split_once('_')?;
    let id = id_str.parse::<TypeId>().ok()?;
    Some((id, mname))
}

fn find_impl_method_scope_key(
    analysis: &Analysis,
    target: &str,
    method: &str,
) -> Option<(Scope, String)> {
    let tid = analysis
        .struct_defs
        .values()
        .find(|s| s.module_id == ROOT_MODULE_ID && s.name == target)
        .map(|s| s.id)
        .or_else(|| {
            analysis
                .enum_defs
                .values()
                .find(|e| e.module_id == ROOT_MODULE_ID && e.name == target)
                .map(|e| e.id)
        })
        .or_else(|| {
            analysis
                .struct_defs
                .values()
                .find(|s| s.name == target)
                .map(|s| s.id)
        })
        .or_else(|| {
            analysis
                .enum_defs
                .values()
                .find(|e| e.name == target)
                .map(|e| e.id)
        })?;
    analysis
        .impl_methods
        .get(&(tid, method.to_string()))
        .cloned()
}

fn collect_code_braces_on_line(line_text: &str, char_limit: usize) -> Vec<(u32, char)> {
    let mut braces = Vec::new();
    let chars: Vec<char> = line_text.chars().collect();
    let limit = char_limit.min(chars.len());
    let mut i = 0;
    let mut in_quote: Option<char> = None;
    while i < limit {
        let ch = chars[i];
        if let Some(q) = in_quote {
            if ch == '\\' {
                i += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < limit && chars[i + 1] == '/' {
            break;
        }
        if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '{' || ch == '}' {
            braces.push((i as u32 + 1, ch));
        }
        i += 1;
    }
    braces
}

fn find_enclosing_open_brace_pos(source: &str, line: u32, col: u32) -> Option<(u32, u32)> {
    let lines: Vec<&str> = source.split('\n').collect();
    let target_idx = line.saturating_sub(1) as usize;
    if target_idx >= lines.len() {
        return None;
    }
    let mut depth = 0i32;
    for idx in (0..=target_idx).rev() {
        let raw = lines[idx].strip_suffix('\r').unwrap_or(lines[idx]);
        let limit = if idx == target_idx {
            col.saturating_sub(1) as usize
        } else {
            usize::MAX
        };
        let braces = collect_code_braces_on_line(raw, limit);
        for (bcol, ch) in braces.into_iter().rev() {
            match ch {
                '}' => depth += 1,
                '{' => {
                    if depth == 0 {
                        return Some((idx as u32 + 1, bcol));
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
    }
    None
}

fn find_match_struct_pat_in_pat(pat: &MatchPat, field_name: &str) -> Option<Vec<String>> {
    match pat {
        MatchPat::Struct { path, fields } => {
            if fields.iter().any(|(f, _)| f == field_name) {
                return Some(path.clone());
            }
            for (_, sub) in fields {
                if let Some(p) = find_match_struct_pat_in_pat(sub, field_name) {
                    return Some(p);
                }
            }
            None
        }
        MatchPat::Tuple(ps) | MatchPat::Or(ps) | MatchPat::Variant { args: ps, .. } => {
            for p in ps {
                if let Some(found) = find_match_struct_pat_in_pat(p, field_name) {
                    return Some(found);
                }
            }
            None
        }
        MatchPat::List { prefix, rest } => {
            for p in prefix {
                if let Some(found) = find_match_struct_pat_in_pat(p, field_name) {
                    return Some(found);
                }
            }
            rest.as_deref()
                .and_then(|r| find_match_struct_pat_in_pat(r, field_name))
        }
        MatchPat::Parse { inner, .. } => inner
            .as_deref()
            .and_then(|i| find_match_struct_pat_in_pat(i, field_name)),
        _ => None,
    }
}

fn find_match_struct_pat_on_line(
    program: &Program,
    line: u32,
    field_name: &str,
) -> Option<Vec<String>> {
    fn visit_expr(expr: &Expr, line: u32, field_name: &str) -> Option<Vec<String>> {
        match &expr.kind {
            ExprKind::Match { subject, arms } => {
                if let Some(p) = visit_expr(subject, line, field_name) {
                    return Some(p);
                }
                for arm in arms {
                    if arm.line == line
                        && let Some(p) = find_match_struct_pat_in_pat(&arm.pat, field_name)
                    {
                        return Some(p);
                    }
                    if let Some(g) = &arm.guard
                        && let Some(p) = visit_expr(g, line, field_name)
                    {
                        return Some(p);
                    }
                    if let Some(p) = visit_expr(&arm.body, line, field_name) {
                        return Some(p);
                    }
                }
                None
            }
            ExprKind::DoBlock { stmts, result }
            | ExprKind::UnsafeBlock { stmts, result }
            | ExprKind::AsyncBlock { stmts, result, .. } => {
                for s in stmts {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
                result
                    .as_deref()
                    .and_then(|r| visit_expr(r, line, field_name))
            }
            ExprKind::TemplateArg {
                literal, ordinary, ..
            } => visit_expr(literal, line, field_name)
                .or_else(|| visit_expr(ordinary, line, field_name)),
            ExprKind::Unary { operand, .. }
            | ExprKind::Not(operand)
            | ExprKind::Unwrap(operand)
            | ExprKind::Try(operand)
            | ExprKind::Await(operand)
            | ExprKind::Cast { expr: operand, .. }
            | ExprKind::Attr { recv: operand, .. }
            | ExprKind::Lambda { body: operand, .. } => visit_expr(operand, line, field_name),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Coalesce { lhs, rhs }
            | ExprKind::Pipe { lhs, rhs, .. }
            | ExprKind::Index {
                recv: lhs,
                index: rhs,
            }
            | ExprKind::Range {
                start: lhs,
                stop: rhs,
                ..
            } => visit_expr(lhs, line, field_name).or_else(|| visit_expr(rhs, line, field_name)),
            ExprKind::IndexDefault {
                recv,
                index,
                default,
            } => visit_expr(recv, line, field_name)
                .or_else(|| visit_expr(index, line, field_name))
                .or_else(|| visit_expr(default, line, field_name)),
            ExprKind::Slice {
                recv,
                start,
                stop,
                step,
            } => visit_expr(recv, line, field_name)
                .or_else(|| {
                    start
                        .as_deref()
                        .and_then(|e| visit_expr(e, line, field_name))
                })
                .or_else(|| {
                    stop.as_deref()
                        .and_then(|e| visit_expr(e, line, field_name))
                })
                .or_else(|| {
                    step.as_deref()
                        .and_then(|e| visit_expr(e, line, field_name))
                }),
            ExprKind::Compare { first, rest } => {
                visit_expr(first, line, field_name).or_else(|| {
                    rest.iter()
                        .find_map(|(_, e)| visit_expr(e, line, field_name))
                })
            }
            ExprKind::Boolean { operands, .. }
            | ExprKind::Tuple(operands)
            | ExprKind::List(operands)
            | ExprKind::Set(operands) => operands
                .iter()
                .find_map(|e| visit_expr(e, line, field_name)),
            ExprKind::Dict(pairs) => pairs.iter().find_map(|(k, v)| {
                visit_expr(k, line, field_name).or_else(|| visit_expr(v, line, field_name))
            }),
            ExprKind::Call { func, args } => visit_expr(func, line, field_name).or_else(|| {
                args.iter()
                    .find_map(|a| visit_expr(&a.value, line, field_name))
            }),
            ExprKind::Method { recv, args, .. } => {
                visit_expr(recv, line, field_name).or_else(|| {
                    args.iter()
                        .find_map(|a| visit_expr(&a.value, line, field_name))
                })
            }
            ExprKind::StructLit { fields, .. } => fields
                .iter()
                .find_map(|(_, val)| visit_expr(val, line, field_name)),
            ExprKind::PipeBind(pb) => visit_expr(&pb.input, line, field_name)
                .or_else(|| visit_expr(&pb.body, line, field_name)),
            ExprKind::IfExp {
                cond,
                then,
                otherwise,
            } => visit_expr(cond, line, field_name)
                .or_else(|| visit_expr(then, line, field_name))
                .or_else(|| visit_expr(otherwise, line, field_name)),
            ExprKind::Comprehension {
                expr: body,
                clauses,
            }
            | ExprKind::SetComp {
                expr: body,
                clauses,
            } => {
                for c in clauses {
                    if let Some(p) = visit_expr(&c.iter, line, field_name) {
                        return Some(p);
                    }
                    if let Some(cond) = &c.cond
                        && let Some(p) = visit_expr(cond, line, field_name)
                    {
                        return Some(p);
                    }
                }
                visit_expr(body, line, field_name)
            }
            ExprKind::DictComp {
                key,
                value,
                clauses,
            } => {
                for c in clauses {
                    if let Some(p) = visit_expr(&c.iter, line, field_name) {
                        return Some(p);
                    }
                    if let Some(cond) = &c.cond
                        && let Some(p) = visit_expr(cond, line, field_name)
                    {
                        return Some(p);
                    }
                }
                visit_expr(key, line, field_name).or_else(|| visit_expr(value, line, field_name))
            }
            _ => None,
        }
    }

    fn visit_stmt(stmt: &Stmt, line: u32, field_name: &str) -> Option<Vec<String>> {
        match &stmt.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    if let Some(p) = visit_expr(t, line, field_name) {
                        return Some(p);
                    }
                }
                visit_expr(value, line, field_name)
            }
            StmtKind::TypedAssign { value, .. } => visit_expr(value, line, field_name),
            StmtKind::AugAssign { target, value, .. } => {
                visit_expr(target, line, field_name).or_else(|| visit_expr(value, line, field_name))
            }
            StmtKind::Expr(e) | StmtKind::Assert(e) | StmtKind::Return(Some(e)) => {
                visit_expr(e, line, field_name)
            }
            StmtKind::Match { subject, arms } => {
                if let Some(p) = visit_expr(subject, line, field_name) {
                    return Some(p);
                }
                for arm in arms {
                    if arm.line == line
                        && let Some(p) = find_match_struct_pat_in_pat(&arm.pat, field_name)
                    {
                        return Some(p);
                    }
                    if let Some(g) = &arm.guard
                        && let Some(p) = visit_expr(g, line, field_name)
                    {
                        return Some(p);
                    }
                    for s in &arm.body {
                        if let Some(p) = visit_stmt(s, line, field_name) {
                            return Some(p);
                        }
                    }
                }
                None
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    if let Some(p) = visit_expr(cond.expr(), line, field_name) {
                        return Some(p);
                    }
                    for s in body {
                        if let Some(p) = visit_stmt(s, line, field_name) {
                            return Some(p);
                        }
                    }
                }
                if let Some(body) = otherwise {
                    for s in body {
                        if let Some(p) = visit_stmt(s, line, field_name) {
                            return Some(p);
                        }
                    }
                }
                None
            }
            StmtKind::While { cond, body } => {
                if let Some(p) = visit_expr(cond.expr(), line, field_name) {
                    return Some(p);
                }
                for s in body {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
                None
            }
            StmtKind::For { iter, body, .. } => {
                if let Some(p) = visit_expr(iter, line, field_name) {
                    return Some(p);
                }
                for s in body {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
                None
            }
            StmtKind::FnDef { body, .. } | StmtKind::Unsafe { body } => {
                for s in body {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
                None
            }
            StmtKind::When {
                body, otherwise, ..
            } => {
                for s in body {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
                if let Some(alt) = otherwise {
                    for s in alt {
                        if let Some(p) = visit_stmt(s, line, field_name) {
                            return Some(p);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    for sec in &program.sections {
        for s in &sec.body {
            if let Some(p) = visit_stmt(s, line, field_name) {
                return Some(p);
            }
        }
    }
    for item in &program.items {
        match item {
            TopItem::Const(c) => {
                if let Some(p) = visit_expr(&c.value, line, field_name) {
                    return Some(p);
                }
            }
            TopItem::Fn { stmt, .. } => {
                if let Some(p) = visit_stmt(stmt, line, field_name) {
                    return Some(p);
                }
            }
            TopItem::Impl(imp) => {
                for (_, m) in &imp.methods {
                    if let Some(p) = visit_stmt(m, line, field_name) {
                        return Some(p);
                    }
                }
            }
            TopItem::Test(t) => {
                for s in &t.body {
                    if let Some(p) = visit_stmt(s, line, field_name) {
                        return Some(p);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn is_impl_method_visible(analysis: &Analysis, mscope: &Scope, fn_key: &str) -> bool {
    let is_external = matches!(
        mscope,
        Scope::Module(mid) | Scope::ModFn { module_id: mid, .. } if *mid != ROOT_MODULE_ID
    );
    if !is_external {
        return true;
    }
    analysis
        .fn_sigs
        .get(&(mscope.clone(), fn_key.to_string()))
        .is_some_and(|rfs| rfs.is_pub)
}

fn push_enum_colon_completions(
    analysis: &Analysis,
    edef: &infer::EnumDefInfo,
    prefix: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    for (vname, _) in &edef.variants {
        if vname.starts_with(prefix) && seen.insert(vname.clone()) {
            out.push(CompletionCandidate {
                label: vname.clone(),
                kind: 20, // EnumMember
                detail: Some(edef.name.clone()),
                documentation: None,
            });
        }
    }
    for ((tid, mname), (mscope, fn_key)) in &analysis.impl_methods {
        if *tid == edef.id
            && is_impl_method_visible(analysis, mscope, fn_key)
            && mname.starts_with(prefix)
            && seen.insert(mname.clone())
        {
            out.push(CompletionCandidate {
                label: mname.clone(),
                kind: 2,
                detail: format_fn_sig_short(analysis, mscope, fn_key),
                documentation: None,
            });
        }
    }
}

fn push_struct_colon_completions(
    analysis: &Analysis,
    sdef: &infer::StructDefInfo,
    prefix: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    for ((tid, mname), (mscope, fn_key)) in &analysis.impl_methods {
        if *tid == sdef.id
            && is_impl_method_visible(analysis, mscope, fn_key)
            && mname.starts_with(prefix)
            && seen.insert(mname.clone())
        {
            out.push(CompletionCandidate {
                label: mname.clone(),
                kind: 2,
                detail: format_fn_sig_short(analysis, mscope, fn_key),
                documentation: None,
            });
        }
    }
}

fn resolve_local_module_alias_id(
    program: &Program,
    graph: &ModuleGraph,
    alias_name: &str,
) -> Option<usize> {
    for (idx, decl) in program.imports.iter().enumerate() {
        if let ImportRoot::Local(rel) = &decl.root
            && decl.sub_path.is_empty()
            && let ImportSpec::Module { alias } = &decl.spec
            && let Some(&mod_id) = graph.root_imports.get(&idx)
        {
            let mod_alias = alias.as_deref().unwrap_or_else(|| {
                Path::new(rel)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
            });
            if mod_alias == alias_name {
                return Some(mod_id);
            }
        }
    }
    None
}

fn resolve_exported_item_in_module(
    graph: &ModuleGraph,
    module_id: usize,
    sym: &str,
) -> Option<(usize, String)> {
    let mut visited = BTreeSet::new();
    resolve_exported_item_in_module_rec(graph, module_id, sym, true, &mut visited)
}

fn resolve_exported_item_in_module_rec(
    graph: &ModuleGraph,
    module_id: usize,
    sym: &str,
    require_pub: bool,
    visited: &mut BTreeSet<usize>,
) -> Option<(usize, String)> {
    if !visited.insert(module_id) {
        return None;
    }
    let loaded = graph.modules.get(module_id)?;
    for item in &loaded.program.items {
        let matched = match item {
            TopItem::Struct(s) => s.name == sym && (!require_pub || s.is_pub),
            TopItem::Union(u) => u.name == sym && (!require_pub || u.is_pub),
            TopItem::Bitfield(b) => b.name == sym && (!require_pub || b.is_pub),
            TopItem::Enum(e) => e.name == sym && (!require_pub || e.is_pub),
            TopItem::Fn { is_pub, stmt } => {
                (!require_pub || *is_pub)
                    && matches!(&stmt.kind, StmtKind::FnDef { name, .. } if name == sym)
            }
            TopItem::Const(c) => c.name == sym && (!require_pub || c.is_pub),
            TopItem::TypeAlias(ta) => ta.name == sym && (!require_pub || ta.is_pub),
            _ => false,
        };
        if matched {
            return Some((module_id, sym.to_string()));
        }
    }
    for re in &loaded.local_imports {
        let Some(decl) = loaded.program.imports.get(re.decl_index) else {
            continue;
        };
        if !decl.is_pub {
            continue;
        }
        let target_sym = match (&decl.sub_path[..], &decl.spec) {
            ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                let local = it
                    .alias
                    .as_deref()
                    .or_else(|| it.path.last().map(String::as_str))?;
                (local == sym).then(|| it.path.last().cloned()).flatten()
            }),
            ([orig], ImportSpec::Module { alias }) => {
                let local = alias.as_deref().unwrap_or(orig);
                (local == sym).then(|| orig.clone())
            }
            ([], ImportSpec::Glob) => Some(sym.to_string()),
            _ => None,
        };
        if let Some(orig) = target_sym
            && let Some(found) = resolve_exported_item_in_module_rec(
                graph,
                re.target_module_id,
                &orig,
                true,
                visited,
            )
        {
            return Some(found);
        }
    }
    None
}

fn resolve_imported_binding(
    program: &Program,
    graph: &ModuleGraph,
    name: &str,
) -> Option<(usize, String)> {
    for (idx, decl) in program.imports.iter().enumerate() {
        if let ImportRoot::Local(_) = &decl.root
            && let Some(&mod_id) = graph.root_imports.get(&idx)
        {
            let orig = match (&decl.sub_path[..], &decl.spec) {
                ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                    let local = it
                        .alias
                        .as_deref()
                        .or_else(|| it.path.last().map(String::as_str))?;
                    (local == name)
                        .then(|| it.path.last().map(String::as_str))
                        .flatten()
                }),
                ([o], ImportSpec::Module { alias }) => {
                    let local = alias.as_deref().unwrap_or(o);
                    (local == name).then_some(o.as_str())
                }
                _ => None,
            };
            if let Some(orig) = orig {
                return resolve_exported_item_in_module(graph, mod_id, orig);
            }
        }
    }
    None
}

fn resolve_struct_def_by_name<'a>(
    program: &Program,
    good: &'a GoodSnapshot,
    name: &str,
) -> Option<&'a infer::StructDefInfo> {
    if let Some(sdef) = good
        .analysis
        .struct_defs
        .values()
        .find(|s| s.module_id == ROOT_MODULE_ID && s.name == name)
    {
        return Some(sdef);
    }
    if let Some((target_mid, orig)) = resolve_imported_binding(program, &good.module_graph, name) {
        return good
            .analysis
            .struct_defs
            .values()
            .find(|s| s.module_id == target_mid && s.name == orig && s.is_pub);
    }
    for (idx, decl) in program.imports.iter().enumerate() {
        if let ImportRoot::Local(_) = &decl.root
            && matches!((&decl.sub_path[..], &decl.spec), ([], ImportSpec::Glob))
            && let Some(&mod_id) = good.module_graph.root_imports.get(&idx)
            && let Some((target_mid, orig)) =
                resolve_exported_item_in_module(&good.module_graph, mod_id, name)
            && let Some(sdef) = good
                .analysis
                .struct_defs
                .values()
                .find(|s| s.module_id == target_mid && s.name == orig && s.is_pub)
        {
            return Some(sdef);
        }
    }
    None
}

fn resolve_enum_def_by_name<'a>(
    program: &Program,
    good: &'a GoodSnapshot,
    name: &str,
) -> Option<&'a infer::EnumDefInfo> {
    if let Some(edef) = good
        .analysis
        .enum_defs
        .values()
        .find(|e| e.module_id == ROOT_MODULE_ID && e.name == name)
    {
        return Some(edef);
    }
    if let Some((target_mid, orig)) = resolve_imported_binding(program, &good.module_graph, name) {
        return good
            .analysis
            .enum_defs
            .values()
            .find(|e| e.module_id == target_mid && e.name == orig && e.is_pub);
    }
    for (idx, decl) in program.imports.iter().enumerate() {
        if let ImportRoot::Local(_) = &decl.root
            && matches!((&decl.sub_path[..], &decl.spec), ([], ImportSpec::Glob))
            && let Some(&mod_id) = good.module_graph.root_imports.get(&idx)
            && let Some((target_mid, orig)) =
                resolve_exported_item_in_module(&good.module_graph, mod_id, name)
            && let Some(edef) = good
                .analysis
                .enum_defs
                .values()
                .find(|e| e.module_id == target_mid && e.name == orig && e.is_pub)
        {
            return Some(edef);
        }
    }
    None
}

fn format_vis_item_hover(orig: &str, alias: Option<&str>) -> Option<String> {
    if orig == "VisScene" {
        return Some(match alias {
            Some(a) if a != "VisScene" => format!(
                "```aoclang\ntype {a} = vis::VisScene\n```\nOpaque handle to an open visualization scene."
            ),
            _ => "```aoclang\ntype VisScene\n```\nOpaque handle to an open visualization scene."
                .to_string(),
        });
    }
    let ve = builtins::lookup_vis_op(orig)?;
    Some(match alias {
        Some(a) if a != orig => format!(
            "```aoclang\n// alias {a} -> vis::{orig}\n{}\n```\n{}",
            ve.signature, ve.doc
        ),
        _ => format!("```aoclang\n{}\n```\n{}", ve.signature, ve.doc),
    })
}

fn format_aoc_item_hover(orig: &str, alias: Option<&str>) -> Option<String> {
    if !aoclang_core::infer::AOC_PRELUDE.contains(&orig) {
        return None;
    }
    let b = builtins::lookup_builtin(orig, &CompileOptions::aoc_default())?;
    Some(match alias {
        Some(a) if a != orig => format!(
            "```aoclang\n// alias {a} -> std::aoc::{orig}\n{}\n```\n{}",
            b.signature, b.doc
        ),
        _ => format!("```aoclang\n{}\n```\n{}", b.signature, b.doc),
    })
}

fn wrap_alias_hover(md: String, alias: Option<&str>, orig: &str) -> String {
    let Some(a) = alias else {
        return md;
    };
    if a == orig {
        return md;
    }
    if let Some(rest) = md.strip_prefix("```aoclang\n") {
        format!("```aoclang\n// alias {a} -> {orig}\n{rest}")
    } else {
        format!("`{a}` (alias for `{orig}`)\n\n{md}")
    }
}

impl UnitAnalysis {
    fn hover_module_item(
        &self,
        graph: &ModuleGraph,
        analysis: Option<&Analysis>,
        module_id: usize,
        orig: &str,
        alias: Option<&str>,
    ) -> Option<String> {
        let mut visited = BTreeSet::new();
        self.hover_module_item_rec(graph, analysis, module_id, orig, alias, &mut visited)
    }

    fn hover_module_item_rec(
        &self,
        graph: &ModuleGraph,
        analysis: Option<&Analysis>,
        module_id: usize,
        orig: &str,
        alias: Option<&str>,
        visited: &mut BTreeSet<usize>,
    ) -> Option<String> {
        if !visited.insert(module_id) {
            return None;
        }
        let loaded = graph.modules.get(module_id)?;
        if !self.is_within_allowed_roots(&loaded.path) {
            return None;
        }

        if let Some(a) = analysis {
            if let Some(md) = format_fn_hover(a, &Scope::Module(loaded.id), orig).or_else(|| {
                format_fn_hover(
                    a,
                    &Scope::ModFn {
                        module_id: loaded.id,
                        name: orig.to_string(),
                    },
                    orig,
                )
            }) {
                return Some(wrap_alias_hover(md, alias, orig));
            }
            if let Some(sdef) = a
                .struct_defs
                .values()
                .find(|s| s.module_id == loaded.id && s.name == orig)
            {
                let md = format_struct_def_hover(a, sdef);
                return Some(wrap_alias_hover(md, alias, orig));
            }
            if let Some(edef) = a
                .enum_defs
                .values()
                .find(|e| e.module_id == loaded.id && e.name == orig)
            {
                let md = format_enum_def_hover(a, edef);
                return Some(wrap_alias_hover(md, alias, orig));
            }
        }

        // AST fallback (also handles `TopItem::TypeAlias` and `TopItem::Const`!)
        for item in &loaded.program.items {
            match item {
                TopItem::TypeAlias(ta) if ta.name == orig => {
                    let pub_kw = if ta.is_pub { "pub " } else { "" };
                    let gens = if ta.generics.is_empty() {
                        String::new()
                    } else {
                        let gs: Vec<_> = ta.generics.iter().map(|g| g.name.as_str()).collect();
                        format!("<{}>", gs.join(", "))
                    };
                    let md = format!(
                        "```aoclang\n{pub_kw}type {}{gens} = {}\n```",
                        ta.name,
                        format_type_expr(&ta.target)
                    );
                    return Some(wrap_alias_hover(md, alias, orig));
                }
                TopItem::Struct(s) if s.name == orig => {
                    let mut out = format!("```aoclang\nstruct {} {{\n", s.name);
                    for f in &s.fields {
                        let pub_kw = if f.is_pub { "pub " } else { "" };
                        out.push_str(&format!(
                            "    {pub_kw}{}: {}\n",
                            f.name,
                            format_type_expr(&f.ty)
                        ));
                    }
                    out.push_str("}\n```");
                    return Some(wrap_alias_hover(out, alias, orig));
                }
                TopItem::Union(u) if u.name == orig => {
                    let mut out = format!("```aoclang\nunion {} {{\n", u.name);
                    for f in &u.fields {
                        let pub_kw = if f.is_pub { "pub " } else { "" };
                        out.push_str(&format!(
                            "    {pub_kw}{}: {}\n",
                            f.name,
                            format_type_expr(&f.ty)
                        ));
                    }
                    out.push_str("}\n```");
                    return Some(wrap_alias_hover(out, alias, orig));
                }
                TopItem::Bitfield(b) if b.name == orig => {
                    let mut out = format!(
                        "```aoclang\nbitfield {} : {} {{\n",
                        b.name,
                        format_type_expr(&b.backing)
                    );
                    for f in &b.fields {
                        out.push_str(&format!(
                            "    {}: {} : {}\n",
                            f.name,
                            format_type_expr(&f.ty),
                            f.bits
                        ));
                    }
                    out.push_str("}\n```");
                    return Some(wrap_alias_hover(out, alias, orig));
                }
                TopItem::Enum(e) if e.name == orig => {
                    let mut out = format!("```aoclang\nenum {} {{\n", e.name);
                    for v in &e.variants {
                        out.push_str(&format!("    {}\n", v.name));
                    }
                    out.push_str("}\n```");
                    return Some(wrap_alias_hover(out, alias, orig));
                }
                TopItem::Const(c) if c.name == orig => {
                    let ty_str = analysis
                        .and_then(|a| {
                            a.expr_types
                                .get(&c.value.id)
                                .map(|t| format_type(&a.table.resolve(t), &a.type_names))
                        })
                        .or_else(|| c.ty_expr.as_ref().map(format_type_expr))
                        .unwrap_or_else(|| "?".to_string());
                    let md = format!("```aoclang\nconst {}: {ty_str}\n```", c.name);
                    return Some(wrap_alias_hover(md, alias, orig));
                }
                TopItem::Fn { is_pub, stmt } => {
                    if let StmtKind::FnDef { name, params, .. } = &stmt.kind
                        && name == orig
                    {
                        let pub_kw = if *is_pub { "pub " } else { "" };
                        let sig = if let Some(fsig) = loaded.program.fn_sigs.get(&stmt.id)
                            && !fsig.params.is_empty()
                        {
                            let ps: Vec<_> = fsig
                                .params
                                .iter()
                                .map(|p| match &p.ty {
                                    Some(t) => format!("{}: {}", p.name, format_type_expr(t)),
                                    None => p.name.clone(),
                                })
                                .collect();
                            let ret = fsig
                                .ret
                                .as_ref()
                                .map(|r| format!(" -> {}", format_type_expr(r)))
                                .unwrap_or_default();
                            format!("{pub_kw}fn {name}({}){ret}", ps.join(", "))
                        } else {
                            format!("{pub_kw}fn {name}({})", params.join(", "))
                        };
                        let md = format!("```aoclang\n{sig}\n```");
                        return Some(wrap_alias_hover(md, alias, orig));
                    }
                }
                _ => {}
            }
        }

        // Follow `pub import` re-exports
        for re in &loaded.local_imports {
            let Some(decl) = loaded.program.imports.get(re.decl_index) else {
                continue;
            };
            if !decl.is_pub {
                continue;
            }
            let target_sym = match (&decl.sub_path[..], &decl.spec) {
                ([], ImportSpec::Items(items)) => items.iter().find_map(|it| {
                    let local = it
                        .alias
                        .as_deref()
                        .or_else(|| it.path.last().map(String::as_str))?;
                    (local == orig).then(|| it.path.last().cloned()).flatten()
                }),
                ([o], ImportSpec::Module { alias: re_alias }) => {
                    let local = re_alias.as_deref().unwrap_or(o);
                    (local == orig).then(|| o.clone())
                }
                ([], ImportSpec::Glob) => Some(orig.to_string()),
                _ => None,
            };
            if let Some(next_orig) = target_sym
                && let Some(md) = self.hover_module_item_rec(
                    graph,
                    analysis,
                    re.target_module_id,
                    &next_orig,
                    alias.or(Some(orig)),
                    visited,
                )
            {
                return Some(md);
            }
        }
        None
    }
}

fn hover_local_type_alias_ast(prog: &Program, word: &str) -> Option<String> {
    for item in &prog.items {
        if let TopItem::TypeAlias(ta) = item
            && ta.name == word
        {
            let pub_kw = if ta.is_pub { "pub " } else { "" };
            let gens = if ta.generics.is_empty() {
                String::new()
            } else {
                let gs: Vec<_> = ta.generics.iter().map(|g| g.name.as_str()).collect();
                format!("<{}>", gs.join(", "))
            };
            return Some(format!(
                "```aoclang\n{pub_kw}type {}{gens} = {}\n```",
                ta.name,
                format_type_expr(&ta.target)
            ));
        }
    }
    None
}

fn is_inside_enum_decl(source: &str, line: u32) -> bool {
    let lines: Vec<&str> = source.split('\n').collect();
    let target_idx = line.saturating_sub(1) as usize;
    for idx in (0..target_idx.min(lines.len())).rev() {
        let raw = lines[idx].strip_suffix('\r').unwrap_or(lines[idx]);
        let clean = if idx == 0 {
            raw.strip_prefix('\u{feff}').unwrap_or(raw)
        } else {
            raw
        };
        if clean.trim().is_empty() || clean.trim_start().starts_with("//") {
            continue;
        }
        if !clean.starts_with([' ', '\t']) {
            let t = clean.trim_start();
            return t.starts_with("enum ") || t.starts_with("pub enum ");
        }
    }
    false
}

fn is_type_annotation_context(
    source: &str,
    line: u32,
    col: u32,
    line_text: &str,
    before_cursor: &str,
    prefix: &str,
) -> bool {
    let line_clean = line_text.strip_prefix('\u{feff}').unwrap_or(line_text);
    let trimmed_line = line_clean.trim_start();
    // Never treat `import`/`use` lines as type annotations
    if trimmed_line.starts_with("import ")
        || trimmed_line.starts_with("pub import ")
        || trimmed_line.starts_with("use ")
        || trimmed_line.starts_with("pub use ")
    {
        return false;
    }

    let before_raw = &before_cursor[..before_cursor.len().saturating_sub(prefix.len())];
    let before_no_bom = before_raw.strip_prefix('\u{feff}').unwrap_or(before_raw);

    // Unwrap trailing type prefix modifiers (`&mut`, `&`, `*const`, `*mut`, `[`, `(`)
    let mut cur = before_no_bom.trim_end();
    loop {
        if let Some(r) = cur.strip_suffix("*const") {
            cur = r.trim_end();
        } else if let Some(r) = cur.strip_suffix("*mut") {
            cur = r.trim_end();
        } else if let Some(r) = cur.strip_suffix("&mut") {
            cur = r.trim_end();
        } else if let Some(r) = cur.strip_suffix('&')
            && !r.ends_with('&')
        {
            cur = r.trim_end();
        } else if let Some(r) = cur.strip_suffix('[') {
            cur = r.trim_end();
        } else if let Some(r) = cur.strip_suffix('(') {
            // Only unwrap `(` when preceded by a type opener (not a function call `foo(`)
            let rt = r.trim_end();
            if rt.ends_with(':') || rt.ends_with("->") || rt.ends_with('<') || rt.ends_with(',') {
                cur = rt;
            } else {
                break;
            }
        } else {
            break;
        }
    }

    // 1. Return type `-> T`
    if cur.ends_with("->") {
        return true;
    }

    // 2. Cast expression `expr as T`
    if let Some(before_as) = cur.strip_suffix("as")
        && before_as
            .chars()
            .next_back()
            .is_some_and(|c| c.is_whitespace() || c == ')')
    {
        return true;
    }

    // 3. `type Alias = ...`
    if (trimmed_line.starts_with("type ") || trimmed_line.starts_with("pub type "))
        && before_no_bom.contains('=')
        && (cur.ends_with('=') || cur.ends_with(',') || cur.ends_with('<'))
    {
        return true;
    }

    // 4. Generic type arguments `List<T`, `Dict<Str, T`, `Result<T, E`
    if cur.ends_with('<') || cur.ends_with(',') {
        let chars: Vec<char> = cur.chars().collect();
        let mut angle_depth = 0i32;
        for i in (0..chars.len()).rev() {
            match chars[i] {
                '>' => angle_depth += 1,
                '<' => {
                    if angle_depth == 0 {
                        // Identifier immediately touching `<` (no space) with uppercase initial
                        // (e.g., `List<`, `Result<`, `Box<`, `MyType<`) -> generic type arg!
                        if i > 0 && is_word_char(chars[i - 1]) {
                            let mut j = i;
                            while j > 0 && is_word_char(chars[j - 1]) {
                                j -= 1;
                            }
                            if chars[j].is_uppercase() {
                                return true;
                            }
                        }
                        break;
                    }
                    angle_depth -= 1;
                }
                _ => {}
            }
        }
    }

    // 5. After single `:` (not `::`): `fn f(x: T)`, `let x: T`, `const X: T`, `bitfield F : T`,
    //    struct/union/bitfield field `x: T`, or AoC typed binding `x: T = ...`
    if let Some(before_colon) = cur.strip_suffix(':')
        && !before_colon.ends_with(':')
    {
        let bc = before_colon.trim_end();
        // Inside unclosed `{ ... }` -> struct literal / dict literal unless inside an `enum` variant
        if find_enclosing_open_brace_pos(source, line, col).is_some()
            && !is_inside_enum_decl(source, line)
        {
            return false;
        }
        // Inside unclosed `(...)` (fn parameter list), but not inside unclosed `[...]` (e.g. slice `xs[0:`)
        let mut paren_depth = 0i32;
        let mut bracket_depth = 0i32;
        for ch in bc.chars().rev() {
            match ch {
                ']' => bracket_depth += 1,
                '[' => {
                    if bracket_depth == 0 {
                        return false;
                    }
                    bracket_depth -= 1;
                }
                ')' => paren_depth += 1,
                '(' => {
                    if paren_depth == 0 {
                        return true;
                    }
                    paren_depth -= 1;
                }
                _ => {}
            }
        }
        let bc_trimmed = bc.trim_start();
        if bc_trimmed.starts_with("let ")
            || bc_trimmed.starts_with("const ")
            || bc_trimmed.starts_with("pub const ")
            || bc_trimmed.starts_with("bitfield ")
            || bc_trimmed.starts_with("pub bitfield ")
        {
            return true;
        }
        // Struct/union field (`pub field:` or `field:`) or typed assign (`x:`)
        let candidate_ident = bc_trimmed.strip_prefix("pub ").unwrap_or(bc_trimmed).trim();
        if is_ident(candidate_ident)
            && !matches!(
                candidate_ident,
                "common"
                    | "const"
                    | "part1"
                    | "part2"
                    | "else"
                    | "unsafe"
                    | "do"
                    | "default"
                    | "otherwise"
            )
        {
            return true;
        }
    }

    false
}

fn scan_source_type_decls(source: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for (idx, raw) in source.lines().enumerate() {
        let clean = if idx == 0 {
            raw.strip_prefix('\u{feff}').unwrap_or(raw)
        } else {
            raw
        };
        let t = clean.trim_start();
        let after_pub = t.strip_prefix("pub ").unwrap_or(t);
        let matched = [
            ("struct ", "struct"),
            ("enum ", "enum"),
            ("union ", "union"),
            ("bitfield ", "bitfield"),
            ("type ", "type"),
        ]
        .into_iter()
        .find_map(|(pfx, kw)| after_pub.strip_prefix(pfx).map(|rest| (kw, rest)));
        if let Some((kw, rest)) = matched {
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| is_word_char(*c))
                .collect();
            if is_ident(&name) {
                out.push((kw, name));
            }
        }
    }
    out
}

fn item_type_kind_in_program(prog: &Program, name: &str) -> Option<(u32, String)> {
    for item in &prog.items {
        match item {
            TopItem::Struct(s) if s.name == name => {
                return Some((22, format!("struct {}", s.name)));
            }
            TopItem::Union(u) if u.name == name => {
                return Some((22, format!("union {}", u.name)));
            }
            TopItem::Bitfield(b) if b.name == name => {
                return Some((22, format!("bitfield {}", b.name)));
            }
            TopItem::Enum(e) if e.name == name => {
                return Some((13, format!("enum {}", e.name)));
            }
            TopItem::TypeAlias(ta) if ta.name == name => {
                return Some((7, format!("type = {}", format_type_expr(&ta.target))));
            }
            TopItem::Extern(eb) => {
                for ei in &eb.items {
                    if let aoclang_core::ast::ExternItem::Type { name: ename, .. } = ei
                        && ename == name
                    {
                        return Some((7, "extern type".to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn item_kind_in_program(prog: &Program, name: &str) -> Option<(u32, String)> {
    if let Some(res) = item_type_kind_in_program(prog, name) {
        return Some(res);
    }
    for item in &prog.items {
        match item {
            TopItem::Fn { stmt, .. } => {
                if let StmtKind::FnDef { name: fname, .. } = &stmt.kind
                    && fname == name
                {
                    return Some((3, format!("fn {fname}")));
                }
            }
            TopItem::Const(c) if c.name == name => {
                return Some((21, "const".to_string()));
            }
            _ => {}
        }
    }
    None
}

fn find_section_header_line(source: &str, sec_name: &str, body: &[Stmt]) -> u32 {
    let first_body_line = body.first().map(|s| s.line);
    let mut best: Option<u32> = None;
    for (idx, raw) in source.lines().enumerate() {
        let clean = if idx == 0 {
            raw.strip_prefix('\u{feff}').unwrap_or(raw)
        } else {
            raw
        };
        let t = clean.trim_start();
        if let Some(rest) = t.strip_prefix(sec_name)
            && rest.trim_start().starts_with(':')
        {
            let line_no = idx as u32 + 1;
            if let Some(fbl) = first_body_line {
                if line_no <= fbl {
                    best = Some(line_no);
                }
            } else {
                return line_no;
            }
        }
    }
    best.or(first_body_line).unwrap_or(1)
}

fn line_indent_width(s: &str) -> usize {
    let mut w = 0;
    for ch in s.chars() {
        match ch {
            ' ' => w += 1,
            '\t' => w += 4,
            _ => break,
        }
    }
    w
}

fn strip_line_comment(s: &str) -> &str {
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &s[..i];
        }
        i += 1;
    }
    s
}

fn compute_folding_ranges(source: &str) -> Vec<FoldingRangeInfo> {
    let lines: Vec<&str> = source
        .split('\n')
        .enumerate()
        .map(|(idx, l)| {
            let no_cr = l.strip_suffix('\r').unwrap_or(l);
            if idx == 0 {
                no_cr.strip_prefix('\u{feff}').unwrap_or(no_cr)
            } else {
                no_cr
            }
        })
        .collect();
    let n = lines.len();
    let mut raw_ranges: Vec<FoldingRangeInfo> = Vec::new();

    // 1. Consecutive `//` comment blocks
    let mut i = 0;
    while i < n {
        if lines[i].trim_start().starts_with("//") {
            let start = i;
            while i + 1 < n && lines[i + 1].trim_start().starts_with("//") {
                i += 1;
            }
            if i > start {
                raw_ranges.push(FoldingRangeInfo {
                    start_line: start as u32 + 1,
                    end_line: i as u32 + 1,
                    kind: Some("comment"),
                });
            }
        }
        i += 1;
    }

    // 2. Consecutive `import` / `use` blocks
    let is_import_line = |s: &str| {
        let t = s.trim_start();
        t.starts_with("import ")
            || t.starts_with("pub import ")
            || t.starts_with("use ")
            || t.starts_with("pub use ")
    };
    let mut i = 0;
    while i < n {
        if is_import_line(lines[i]) {
            let start = i;
            while i + 1 < n && is_import_line(lines[i + 1]) {
                i += 1;
            }
            if i > start {
                raw_ranges.push(FoldingRangeInfo {
                    start_line: start as u32 + 1,
                    end_line: i as u32 + 1,
                    kind: Some("imports"),
                });
            }
        }
        i += 1;
    }

    // 3. Indentation-scoped blocks (`part1:`, `fn foo():`, `struct S:`, `if ...:`, etc.)
    for start in 0..n {
        let code = strip_line_comment(lines[start]).trim_end();
        if code.trim().is_empty() || !code.ends_with(':') {
            continue;
        }
        let base_indent = line_indent_width(lines[start]);
        let mut last_content = start;
        for (j, l) in lines.iter().enumerate().skip(start + 1) {
            if l.trim().is_empty() {
                continue;
            }
            if line_indent_width(l) > base_indent {
                last_content = j;
            } else {
                break;
            }
        }
        if last_content > start {
            raw_ranges.push(FoldingRangeInfo {
                start_line: start as u32 + 1,
                end_line: last_content as u32 + 1,
                kind: None,
            });
        }
    }

    // 4. Multi-line delimited blocks `{ ... }`, `[ ... ]`, `( ... )`
    let mut stack: Vec<(char, u32)> = Vec::new();
    for (idx, l) in lines.iter().enumerate() {
        let line_no = idx as u32 + 1;
        let code = strip_line_comment(l);
        let mut in_quote: Option<char> = None;
        let mut escaped = false;
        for ch in code.chars() {
            if let Some(q) = in_quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => in_quote = Some(ch),
                '{' | '[' | '(' => stack.push((ch, line_no)),
                '}' | ']' | ')' => {
                    let expected = match ch {
                        '}' => '{',
                        ']' => '[',
                        _ => '(',
                    };
                    if let Some(pos) = stack.iter().rposition(|(c, _)| *c == expected) {
                        let (_, sline) = stack.remove(pos);
                        if line_no > sline {
                            raw_ranges.push(FoldingRangeInfo {
                                start_line: sline,
                                end_line: line_no,
                                kind: None,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    raw_ranges.sort_by_key(|r| (r.start_line, r.end_line));
    let mut deduped: Vec<FoldingRangeInfo> = Vec::with_capacity(raw_ranges.len());
    for r in raw_ranges {
        if let Some(last) = deduped.last_mut()
            && last.start_line == r.start_line
            && last.end_line == r.end_line
        {
            if last.kind.is_none() && r.kind.is_some() {
                last.kind = r.kind;
            }
            continue;
        }
        deduped.push(r);
    }
    deduped
}

#[cfg(test)]
mod vis_lsp_tests {
    use super::*;

    #[test]
    fn vis_glob_yields_to_prelude_and_explicit_imports() {
        for (imports, visual) in [
            ("use vis::*", false),
            ("use vis::*\nuse vis::path", true),
            ("use vis::{path}\nuse vis::*", true),
        ] {
            let code = format!("{imports}\npart1:\n    pass");
            let ua = analyze_unit(
                &code,
                CompileOptions::aoc_default(),
                None,
                BTreeMap::new(),
                None,
            );
            let line = code.lines().count() as u32;
            let choices = ua.complete_at(line, 5);
            let path = choices.iter().find(|c| c.label == "path").unwrap();
            let vis_signature = builtins::lookup_vis_op("path").unwrap().signature;
            assert_eq!(
                path.detail.as_deref() == Some(vis_signature),
                visual,
                "{imports}"
            );
        }
    }

    #[test]
    fn vis_dot_colon_and_scene_handle_completions_and_hover_work_cold() {
        let cold_dot = "use vis\npart1:\n    vis.";
        let ua_dot = analyze_unit(
            cold_dot,
            CompileOptions::aoc_default(),
            None,
            BTreeMap::new(),
            None,
        );
        let cands_dot = ua_dot.complete_at(3, 9);
        assert!(cands_dot.iter().any(|c| c.label == "scene"));
        assert!(cands_dot.iter().any(|c| c.label == "midpoint"));

        let cold_colon = "use vis as v\npart1:\n    v::";
        let ua_colon = analyze_unit(
            cold_colon,
            CompileOptions::aoc_default(),
            None,
            BTreeMap::new(),
            None,
        );
        let cands_colon = ua_colon.complete_at(3, 8);
        assert!(cands_colon.iter().any(|c| c.label == "arrow"));
        assert!(cands_colon.iter().any(|c| c.label == "VisScene"));

        let valid = "use vis\npart1:\n    sc = vis.scene(\"A\")\n    sc.point((1, 2))\n";
        let ua_valid = analyze_unit(
            valid,
            CompileOptions::aoc_default(),
            None,
            BTreeMap::new(),
            None,
        );
        assert!(
            ua_valid.diagnostics.is_empty(),
            "{:?}",
            ua_valid.diagnostics
        );
        let hover_sc = ua_valid.hover_at(3, 5).expect("hover on sc");
        assert!(
            hover_sc.markdown.contains("VisScene"),
            "{}",
            hover_sc.markdown
        );

        let with_handle_dot = "use vis\npart1:\n    sc = vis.scene(\"A\")\n    sc.";
        let ua_hdot = analyze_unit(
            with_handle_dot,
            CompileOptions::aoc_default(),
            None,
            BTreeMap::new(),
            ua_valid.good.clone(),
        );
        let cands_h = ua_hdot.complete_at(4, 8);
        let step = cands_h.iter().find(|c| c.label == "step").unwrap();
        assert_eq!(
            step.detail.as_deref(),
            Some("fn step([caption], [focus=...], [ms=800])")
        );
        assert!(!cands_h.iter().any(|c| c.label == "title"));
    }
}
