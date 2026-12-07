use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aoclang_core::ast::{
    Cond, Expr, ExprKind, ImportDecl, ImportRoot, ImportSpec, MatchPat, Pattern, Program,
    SectionKind, Stmt, StmtKind, TopItem,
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

pub struct UnitAnalysis {
    pub source: String,
    pub opts: CompileOptions,
    pub entry_file: Option<PathBuf>,
    pub rust_crates: BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    pub diagnostics: Vec<UnitDiagnostic>,
    pub latest_program: Option<Program>,
    pub latest_graph: Option<ModuleGraph>,
    pub good: Option<Arc<GoodSnapshot>>,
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
        Type::RectIndex => "RectIndex".to_string(),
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
                let graph_res = module_graph::load_module_graph_with_options(
                    &mut program,
                    &opts,
                    entry_file.as_deref(),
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

    if good.is_none() {
        good = prev_good;
    }

    UnitAnalysis {
        source: source.to_string(),
        opts,
        entry_file,
        rust_crates,
        diagnostics,
        latest_program,
        latest_graph,
        good,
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

    pub fn hover_at(&self, line: u32, col: u32) -> Option<HoverInfo> {
        let line_text = line_slice_trimmed(&self.source, line);
        let tok = word_at_col(line_text, col)?;
        let dotted = dotted_prefix_before(line_text, tok.start_col);
        let path_prefix = colon_path_before(line_text, tok.start_col);

        // 1. Check AST expression / resolved reference in GoodSnapshot
        if let Some(good) = &self.good {
            let analysis = &good.analysis;
            let scope = enclosing_scope(&good.program, line, self.opts.profile);

            // Declaration line checks (fn, struct, enum, const, type)
            if let Some(md) = hover_top_decl(&good.program, analysis, line, &tok.word) {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }

            // Member hover (`recv.member`)
            if let Some(recv_str) = dotted
                && let Some(recv_ty) =
                    self.infer_receiver_type(good, &scope, line, tok.start_col, &recv_str)
                && let Some(md) = hover_member(
                    analysis,
                    &good.module_graph,
                    &self.rust_crates,
                    &recv_ty,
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

            // Colon path hover (`mod::sym`, `Enum::Variant`, `rust::crate::fn`)
            if !path_prefix.is_empty() {
                let mut full_segs = path_prefix.clone();
                full_segs.push(tok.word.clone());
                if let Some(md) = hover_colon_path(good, &self.rust_crates, &full_segs, &tok.word) {
                    return Some(HoverInfo {
                        markdown: md,
                        line,
                        col: tok.start_col,
                        end_col: tok.end_col,
                    });
                }
            }

            // Expression at `(line, col)`
            if let Some(expr) = find_best_expr(&good.program, line, col, &tok.word) {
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

            // Variable / function / struct / enum in scope
            if let Some(md) = lookup_scope_hover(analysis, &good.module_graph, &scope, &tok.word) {
                return Some(HoverInfo {
                    markdown: md,
                    line,
                    col: tok.start_col,
                    end_col: tok.end_col,
                });
            }
        }

        // 2. Check Rust crate metadata even if typecheck hasn't succeeded yet
        if !path_prefix.is_empty() {
            let mut full_segs = path_prefix;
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

        None
    }

    pub fn complete_at(&self, line: u32, col: u32) -> Vec<CompletionCandidate> {
        let line_text = line_slice_trimmed(&self.source, line);
        let chars: Vec<char> = line_text.chars().collect();
        let cursor_idx = col.saturating_sub(1) as usize;
        let before_cursor: String = chars.iter().take(cursor_idx.min(chars.len())).collect();

        // Check dot-completion: `...expr.<prefix>`
        if let Some((recv_expr_str, prefix)) = split_dot_context(&before_cursor) {
            return self.complete_dot(line, cursor_idx, &recv_expr_str, &prefix);
        }

        // Check path-completion: `...a::b::<prefix>`
        if let Some((segs, prefix)) = split_colon_context(&before_cursor) {
            return self.complete_colon_path(&segs, &prefix);
        }

        // General completion
        let prefix = trailing_ident_prefix(&before_cursor);
        self.complete_general(line, &prefix)
    }

    fn complete_dot(
        &self,
        line: u32,
        dot_search_end: usize,
        recv_expr_str: &str,
        prefix: &str,
    ) -> Vec<CompletionCandidate> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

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
        let scope = enclosing_scope(&good_ref.program, line, self.opts.profile);
        let dot_col = (dot_search_end + 1) as u32;
        if let Some(recv_ty) =
            self.infer_receiver_type(good_ref, &scope, line, dot_col, recv_expr_str)
        {
            match &recv_ty {
                Type::Struct { id, .. } => {
                    if let Some(sdef) = analysis.struct_defs.get(id) {
                        for (fname, is_pub, fty) in &sdef.fields {
                            if (*is_pub || sdef.module_id == ROOT_MODULE_ID)
                                && fname.starts_with(prefix)
                                && seen.insert(fname.clone())
                            {
                                out.push(CompletionCandidate {
                                    label: fname.clone(),
                                    kind: 5, // Field
                                    detail: Some(format_type(
                                        &analysis.table.resolve(fty),
                                        &analysis.type_names,
                                    )),
                                    documentation: None,
                                });
                            }
                        }
                        for ((tid, mname), (mscope, fn_key)) in &analysis.impl_methods {
                            if tid == id && mname.starts_with(prefix) && seen.insert(mname.clone())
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
                        if tid == id && mname.starts_with(prefix) && seen.insert(mname.clone()) {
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
                Type::Tuple(items) => {
                    for (idx, item_ty) in items.iter().enumerate() {
                        let label = idx.to_string();
                        if label.starts_with(prefix) && seen.insert(label.clone()) {
                            out.push(CompletionCandidate {
                                label,
                                kind: 5,
                                detail: Some(format_type(item_ty, &analysis.type_names)),
                                documentation: None,
                            });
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
        let graph = module_graph::load_module_graph_with_options(
            &mut program,
            &self.opts,
            self.entry_file.as_deref(),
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

        // 2. `std::` / `std::aoc::`
        if segs.first().map(String::as_str) == Some("std") {
            if segs.len() == 1 {
                for sub in ["aoc", "core", "alloc", "sync", "ffi"] {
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
            }
        }

        // 3. Imported local module (`math::...` or alias `m::...`)
        if let (Some(prog), Some(graph)) = (self.program(), self.graph()) {
            for (idx, decl) in prog.imports.iter().enumerate() {
                if let ImportRoot::Local(rel) = &decl.root
                    && let Some(&mod_id) = graph.root_imports.get(&idx)
                    && let Some(loaded) = graph.modules.get(mod_id)
                {
                    let mod_alias = match &decl.spec {
                        ImportSpec::Module { alias: Some(a) } => a.as_str(),
                        _ => Path::new(rel)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(""),
                    };
                    if segs.len() == 1 && segs[0] == mod_alias {
                        self.collect_module_pub_items(
                            loaded,
                            self.good.as_ref().map(|g| &g.analysis),
                            prefix,
                            &mut seen,
                            &mut out,
                        );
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
            for edef in good.analysis.enum_defs.values() {
                if edef.name == *type_name {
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
                    for ((tid, mname), (mscope, fn_key)) in &good.analysis.impl_methods {
                        if *tid == edef.id
                            && mname.starts_with(prefix)
                            && seen.insert(mname.clone())
                        {
                            out.push(CompletionCandidate {
                                label: mname.clone(),
                                kind: 2,
                                detail: format_fn_sig_short(&good.analysis, mscope, fn_key),
                                documentation: None,
                            });
                        }
                    }
                }
            }
            for sdef in good.analysis.struct_defs.values() {
                if sdef.name == *type_name {
                    for ((tid, mname), (mscope, fn_key)) in &good.analysis.impl_methods {
                        if *tid == sdef.id
                            && mname.starts_with(prefix)
                            && seen.insert(mname.clone())
                        {
                            out.push(CompletionCandidate {
                                label: mname.clone(),
                                kind: 2,
                                detail: format_fn_sig_short(&good.analysis, mscope, fn_key),
                                documentation: None,
                            });
                        }
                    }
                }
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
                        detail: Some("pub type".to_string()),
                        documentation: None,
                    });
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
            let scope = enclosing_scope(&good.program, line, self.opts.profile);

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

            // Structs & Enums in root module or imported directly
            for sdef in analysis.struct_defs.values() {
                if sdef.module_id == ROOT_MODULE_ID
                    && sdef.name.starts_with(prefix)
                    && seen.insert(sdef.name.clone())
                {
                    out.push(CompletionCandidate {
                        label: sdef.name.clone(),
                        kind: 22,
                        detail: Some(format!("struct {}", sdef.name)),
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
                    TopItem::Struct(s)
                        if s.name.starts_with(prefix) && seen.insert(s.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: s.name.clone(),
                            kind: 22,
                            detail: Some("struct".to_string()),
                            documentation: None,
                        });
                    }
                    TopItem::Enum(e)
                        if e.name.starts_with(prefix) && seen.insert(e.name.clone()) =>
                    {
                        out.push(CompletionCandidate {
                            label: e.name.clone(),
                            kind: 13,
                            detail: Some("enum".to_string()),
                            documentation: None,
                        });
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

        // Imported items brought directly into scope via `import ./foo.{a, b as c}` or `*`
        if let (Some(prog), Some(graph)) = (self.program(), self.graph()) {
            for (idx, decl) in prog.imports.iter().enumerate() {
                if let ImportRoot::Local(_) = &decl.root
                    && let Some(&mod_id) = graph.root_imports.get(&idx)
                    && let Some(loaded) = graph.modules.get(mod_id)
                {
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
                                        kind: 3,
                                        detail: Some(format!(
                                            "imported from {}",
                                            loaded
                                                .path
                                                .file_name()
                                                .map(|s| s.to_string_lossy().into_owned())
                                                .unwrap_or_default()
                                        )),
                                        documentation: None,
                                    });
                                }
                            }
                        }
                        ImportSpec::Glob => {
                            self.collect_module_pub_items(
                                loaded,
                                self.good.as_ref().map(|g| &g.analysis),
                                prefix,
                                &mut seen,
                                &mut out,
                            );
                        }
                        ImportSpec::Module { alias } => {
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

        // Profile-aware builtins
        for b in builtins::active_builtins(&self.opts) {
            if b.name.starts_with(prefix) && seen.insert(b.name.to_string()) {
                out.push(CompletionCandidate {
                    label: b.name.to_string(),
                    kind: if b.is_const { 21 } else { 3 },
                    detail: Some(b.signature.to_string()),
                    documentation: Some(b.doc.to_string()),
                });
            }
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
            for kw in ["common", "part1", "part2", "X", "Y", "Z"] {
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

        // 1. Cursor on an `import` line (`import ./foo`, `import ./foo.{bar}`, `import rust::crate::...`)
        if let Some(decl) = prog.imports.iter().find(|d| d.line == line) {
            return self.definition_for_import(decl, line_text, col);
        }

        let tok = word_at_col(line_text, col)?;
        let path_prefix = colon_path_before(line_text, tok.start_col);

        // 2. `rust::...` path anywhere in code
        if !path_prefix.is_empty() && path_prefix.first().map(String::as_str) == Some("rust") {
            let mut segs = path_prefix.clone();
            segs.push(tok.word.clone());
            if let Some(loc) = self.definition_in_rust_crate(&segs[1..]) {
                return Some(loc);
            }
        }

        // 3. Resolved references / call targets in Analysis
        if let Some(good) = &self.good {
            let analysis = &good.analysis;
            if let Some(expr) = find_best_expr(&good.program, line, col, &tok.word) {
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
                        ResolvedRef::EnumVariant { type_id, .. } => {
                            if let Some(edef) = analysis.enum_defs.get(type_id) {
                                return self.find_decl_by_module_id(
                                    &good.module_graph,
                                    edef.module_id,
                                    &edef.name,
                                );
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
                                find_decl_in_program(&good.program, &self.source, fn_name)
                            {
                                return Some(loc);
                            }
                        }
                    }
                }
            }
        }

        // 4. Qualified `mod::sym` via import graph (even if analysis had errors elsewhere)
        if !path_prefix.is_empty()
            && let Some(graph) = self.graph()
        {
            let mod_name = &path_prefix[0];
            for (idx, decl) in prog.imports.iter().enumerate() {
                if let ImportRoot::Local(rel) = &decl.root
                    && let Some(&mod_id) = graph.root_imports.get(&idx)
                    && let Some(loaded) = graph.modules.get(mod_id)
                {
                    let alias = match &decl.spec {
                        ImportSpec::Module { alias: Some(a) } => a.as_str(),
                        _ => Path::new(rel)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(""),
                    };
                    if alias == mod_name
                        && let Some(loc) = self.find_in_loaded_module(graph, loaded.id, &tok.word)
                    {
                        return Some(loc);
                    }
                } else if let ImportRoot::Package(pkg) = &decl.root
                    && pkg == "rust"
                    && let Some(crate_seg) = decl.sub_path.first()
                {
                    let alias = match &decl.spec {
                        ImportSpec::Module { alias: Some(a) } => a.as_str(),
                        _ => decl.sub_path.last().map(String::as_str).unwrap_or(""),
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

        // 5. Directly imported item (`import ./foo.{bar}` or `import rust::crate::item`)
        if let Some(graph) = self.graph() {
            for (idx, decl) in prog.imports.iter().enumerate() {
                match &decl.root {
                    ImportRoot::Local(_) => {
                        if let Some(&mod_id) = graph.root_imports.get(&idx) {
                            let matched_name = match &decl.spec {
                                ImportSpec::Items(items) => items.iter().find_map(|it| {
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
                                ImportSpec::Glob => Some(tok.word.clone()),
                                ImportSpec::Module { .. } => None,
                            };
                            if let Some(orig) = matched_name
                                && let Some(loc) = self.find_in_loaded_module(graph, mod_id, &orig)
                            {
                                return Some(loc);
                            }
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
        }

        // 6. Local top-level / nested declaration in current file
        if let Some(loc) = find_decl_in_program(prog, &self.source, &tok.word) {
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
                let target = resolve_local_import_file(
                    rel,
                    self.entry_file.as_deref().and_then(|p| p.parent()),
                    &self.opts.import_roots,
                )?;
                if let (ImportSpec::Items(items), Some(w)) = (&decl.spec, word.as_deref())
                    && let Some(it) = items.iter().find(|it| {
                        it.path.last().map(String::as_str) == Some(w)
                            || it.alias.as_deref() == Some(w)
                    })
                    && let Some(orig) = it.path.last()
                    && let Some(loc) = find_decl_in_file(&target, orig)
                {
                    return Some(loc);
                }
                Some(DefLocation {
                    target_file: Some(target),
                    line: 1,
                    col: 1,
                    end_col: 1,
                })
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
        let loaded = graph.modules.get(module_id)?;
        let src = fs::read_to_string(&loaded.path).ok();
        if let Some(ref s) = src
            && let Some(mut loc) = find_decl_in_program(&loaded.program, s, sym)
        {
            loc.target_file = Some(loaded.path.clone());
            return Some(loc);
        }
        Some(DefLocation {
            target_file: Some(loaded.path.clone()),
            line: 1,
            col: 1,
            end_col: 1,
        })
    }

    fn find_decl_by_module_id(
        &self,
        graph: &ModuleGraph,
        module_id: usize,
        sym: &str,
    ) -> Option<DefLocation> {
        if module_id == ROOT_MODULE_ID {
            let prog = self.program()?;
            return find_decl_in_program(prog, &self.source, sym);
        }
        self.find_in_loaded_module(graph, module_id, sym)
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
        let src = fs::read_to_string(&loaded.path).ok()?;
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

    fn infer_receiver_type(
        &self,
        good: &GoodSnapshot,
        scope: &Scope,
        line: u32,
        before_dot_col: u32,
        recv_expr_str: &str,
    ) -> Option<Type> {
        let analysis = &good.analysis;
        let trimmed = recv_expr_str.trim();
        if let Some(expr) = find_expr_ending_near(&good.program, line, before_dot_col, trimmed)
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
}

fn resolve_local_import_file(
    rel_spec: &str,
    importer_dir: Option<&Path>,
    import_roots: &[PathBuf],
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
            .filter_map(|r| fs::canonicalize(r).ok())
            .collect()
    } else {
        bases
            .iter()
            .filter_map(|r| fs::canonicalize(r).ok())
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
            if cand.is_file()
                && let Ok(canon) = fs::canonicalize(&cand)
                && allowed_roots.iter().any(|root| canon.starts_with(root))
            {
                return Some(canon);
            }
        }
    }
    None
}

fn find_decl_in_file(path: &Path, sym: &str) -> Option<DefLocation> {
    let src = fs::read_to_string(path).ok()?;
    let tokens = lexer::lex_with_profile(&src, CompileProfile::Core).ok()?;
    let prog = parser::parse_with_profile(&tokens, CompileProfile::Core).ok()?;
    let mut loc = find_decl_in_program(&prog, &src, sym)?;
    loc.target_file = Some(path.to_path_buf());
    Some(loc)
}

fn find_decl_in_program(program: &Program, source: &str, sym: &str) -> Option<DefLocation> {
    for item in &program.items {
        match item {
            TopItem::Fn { stmt, .. } => {
                if let StmtKind::FnDef { name, .. } = &stmt.kind
                    && name == sym
                {
                    return Some(decl_loc_on_line(source, stmt.line, sym));
                }
            }
            TopItem::Struct(s) if s.name == sym => {
                return Some(decl_loc_on_line(source, s.line, sym));
            }
            TopItem::Enum(e) if e.name == sym => {
                return Some(decl_loc_on_line(source, e.line, sym));
            }
            TopItem::Const(c) if c.name == sym => {
                return Some(decl_loc_on_line(source, c.line, sym));
            }
            TopItem::TypeAlias(t) if t.name == sym => {
                return Some(decl_loc_on_line(source, t.line, sym));
            }
            TopItem::Union(u) if u.name == sym => {
                return Some(decl_loc_on_line(source, u.line, sym));
            }
            TopItem::Bitfield(b) if b.name == sym => {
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
    for sec in &program.sections {
        for stmt in &sec.body {
            if let StmtKind::FnDef { name, .. } = &stmt.kind
                && name == sym
            {
                return Some(decl_loc_on_line(source, stmt.line, sym));
            }
            if sec.kind == SectionKind::Const
                && let StmtKind::Assign { targets, .. } = &stmt.kind
                && targets
                    .iter()
                    .any(|t| matches!(&t.kind, ExprKind::Name(n) if n == sym))
            {
                return Some(decl_loc_on_line(source, stmt.line, sym));
            }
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

fn find_var_decl_in_program(
    program: &Program,
    source: &str,
    cursor_line: u32,
    var_name: &str,
) -> Option<DefLocation> {
    // Check function params / body enclosing `cursor_line`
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
                if let Some(loc) = find_var_in_stmts(&t.body, source, cursor_line, var_name) {
                    return Some(loc);
                }
            }
            _ => {}
        }
    }
    for sec in &program.sections {
        for stmt in &sec.body {
            if let StmtKind::FnDef { .. } = &stmt.kind
                && let Some(loc) = find_var_in_fn_stmt(stmt, source, cursor_line, var_name)
            {
                return Some(loc);
            }
        }
        if let Some(loc) = find_var_in_stmts(&sec.body, source, cursor_line, var_name) {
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
        match &stmt.kind {
            StmtKind::TypedAssign { name, .. } if name == var_name => {
                return Some(decl_loc_on_line(source, stmt.line, var_name));
            }
            StmtKind::Assign { targets, .. }
                if targets.iter().any(|t| expr_binds_name(t, var_name)) =>
            {
                return Some(decl_loc_on_line(source, stmt.line, var_name));
            }
            StmtKind::For { pattern, body, .. } => {
                if pattern_binds_name(pattern, var_name) {
                    return Some(decl_loc_on_line(source, stmt.line, var_name));
                }
                if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                    return Some(loc);
                }
            }
            StmtKind::If { arms, otherwise } => {
                for (cond, body) in arms {
                    if let Cond::Let { pattern, .. } = cond
                        && pattern_binds_name(pattern, var_name)
                    {
                        return Some(decl_loc_on_line(source, stmt.line, var_name));
                    }
                    if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
                if let Some(body) = otherwise
                    && let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name)
                {
                    return Some(loc);
                }
            }
            StmtKind::While { cond, body } => {
                if let Cond::Let { pattern, .. } = cond
                    && pattern_binds_name(pattern, var_name)
                {
                    return Some(decl_loc_on_line(source, stmt.line, var_name));
                }
                if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                    return Some(loc);
                }
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    if match_pat_binds_name(&arm.pat, var_name) {
                        return Some(decl_loc_on_line(source, arm.line, var_name));
                    }
                    if let Some(loc) = find_var_in_stmts(&arm.body, source, cursor_line, var_name) {
                        return Some(loc);
                    }
                }
            }
            StmtKind::Unsafe { body } => {
                if let Some(loc) = find_var_in_stmts(body, source, cursor_line, var_name) {
                    return Some(loc);
                }
            }
            _ => {}
        }
    }
    None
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
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            dirs.push(p);
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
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
        if let Some(loc) = search_rust_symbol_in_dir(&d, sym) {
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
        let trimmed = line.trim_start();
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

fn enclosing_scope(program: &Program, line: u32, profile: CompileProfile) -> Scope {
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
                        let internal_name = format!("{}::{name}", imp.target);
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

fn stmt_max_line(stmt: &Stmt) -> u32 {
    let mut max = stmt.line;
    match &stmt.kind {
        StmtKind::If { arms, otherwise } => {
            for (_, body) in arms {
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
        StmtKind::Match { arms, .. } => {
            for arm in arms {
                max = max.max(arm.line);
                for s in &arm.body {
                    max = max.max(stmt_max_line(s));
                }
            }
        }
        StmtKind::While { body, .. }
        | StmtKind::For { body, .. }
        | StmtKind::FnDef { body, .. }
        | StmtKind::Unsafe { body } => {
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

fn find_best_expr<'a>(program: &'a Program, line: u32, col: u32, word: &str) -> Option<&'a Expr> {
    let mut exprs = Vec::new();
    collect_program_exprs(program, &mut exprs);

    // Prefer expressions whose own identifier/method/path matches `word`, closest to `(line, col)`.
    exprs
        .iter()
        .copied()
        .filter(|e| e.line == line)
        .min_by_key(|e| {
            let name_match = match &e.kind {
                ExprKind::Name(n) => n == word,
                ExprKind::Method { name, .. } | ExprKind::Attr { name, .. } => name == word,
                ExprKind::Path(segs) => segs.last().is_some_and(|s| s == word),
                ExprKind::StructLit { path, .. } => path.last().is_some_and(|s| s == word),
                _ => false,
            };
            let is_leaf = matches!(
                &e.kind,
                ExprKind::Name(_) | ExprKind::Path(_) | ExprKind::It | ExprKind::Int { .. }
            );
            (!name_match, e.col.abs_diff(col), !is_leaf)
        })
}

fn find_expr_ending_near<'a>(
    program: &'a Program,
    line: u32,
    before_dot_col: u32,
    recv_str: &str,
) -> Option<&'a Expr> {
    let mut exprs = Vec::new();
    collect_program_exprs(program, &mut exprs);
    exprs
        .into_iter()
        .filter(|e| e.line == line && e.col <= before_dot_col)
        .min_by_key(|e| {
            let exact_name = match &e.kind {
                ExprKind::Name(n) => n == recv_str,
                ExprKind::Attr { name, .. } | ExprKind::Method { name, .. } => {
                    recv_str.ends_with(name)
                }
                _ => false,
            };
            (!exact_name, before_dot_col.saturating_sub(e.col))
        })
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
                    let scope = Scope::ModFn {
                        module_id: ROOT_MODULE_ID,
                        name: name.clone(),
                    };
                    if let Some(sig) = format_fn_sig_short(analysis, &scope, name).or_else(|| {
                        format_fn_sig_short(
                            analysis,
                            &Scope::Fn {
                                section: SectionKind::Common,
                                name: name.clone(),
                            },
                            name,
                        )
                    }) {
                        return Some(format!("```aoclang\n{pub_kw}{sig}\n```"));
                    }
                }
            }
            TopItem::Struct(s) if s.line == line && s.name == word => {
                return Some(format_struct_hover(analysis, s.name.as_str()));
            }
            TopItem::Enum(e) if e.line == line && e.name == word => {
                return Some(format_enum_hover(analysis, e.name.as_str()));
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
    None
}

fn format_struct_hover(analysis: &Analysis, name: &str) -> String {
    if let Some(sdef) = analysis.struct_defs.values().find(|s| s.name == name) {
        let mut out = format!("```aoclang\nstruct {}", sdef.name);
        if !sdef.generics.is_empty() {
            let gs: Vec<_> = sdef.generics.iter().map(|g| g.name.as_str()).collect();
            out.push_str(&format!("<{}>", gs.join(", ")));
        }
        out.push_str(" {\n");
        for (fname, is_pub, fty) in &sdef.fields {
            let pub_kw = if *is_pub { "pub " } else { "" };
            let rty = analysis.table.resolve(fty);
            out.push_str(&format!(
                "    {pub_kw}{fname}: {}\n",
                format_type(&rty, &analysis.type_names)
            ));
        }
        out.push_str("}\n```");
        out
    } else {
        format!("```aoclang\nstruct {name}\n```")
    }
}

fn format_enum_hover(analysis: &Analysis, name: &str) -> String {
    if let Some(edef) = analysis.enum_defs.values().find(|e| e.name == name) {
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
    } else {
        format!("```aoclang\nenum {name}\n```")
    }
}

fn format_fn_sig_short(analysis: &Analysis, scope: &Scope, name: &str) -> Option<String> {
    if let Some(rfs) = analysis.fn_sigs.get(&(scope.clone(), name.to_string())) {
        let info = analysis.functions.get(&(scope.clone(), name.to_string()));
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
        let short_name = name.rsplit("::").next().unwrap_or(name);
        return Some(format!("fn {short_name}({}) -> {ret}", params.join(", ")));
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
        let short_name = name.rsplit("::").next().unwrap_or(name);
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
        Type::Struct { id, .. } => {
            if let Some(sdef) = analysis.struct_defs.get(id)
                && let Some((fname, _, fty)) = sdef.fields.iter().find(|(n, _, _)| n == member)
            {
                let rty = analysis.table.resolve(fty);
                return Some(format!(
                    "```aoclang\n{}.{fname}: {}\n```",
                    sdef.name,
                    format_type(&rty, &analysis.type_names)
                ));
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

fn hover_colon_path(
    good: &GoodSnapshot,
    rust_crates: &BTreeMap<String, (RustCrateMeta, Option<PathBuf>)>,
    segs: &[String],
    word: &str,
) -> Option<String> {
    if segs.first().map(String::as_str) == Some("rust") {
        return hover_rust_segments(rust_crates, &segs[1..]);
    }
    if segs.len() == 2 {
        // Local imported module
        for (idx, decl) in good.program.imports.iter().enumerate() {
            if let ImportRoot::Local(rel) = &decl.root
                && let Some(&mod_id) = good.module_graph.root_imports.get(&idx)
                && let Some(loaded) = good.module_graph.modules.get(mod_id)
            {
                let alias = match &decl.spec {
                    ImportSpec::Module { alias: Some(a) } => a.as_str(),
                    _ => Path::new(rel)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(""),
                };
                if alias == segs[0] {
                    let mod_scope = Scope::Module(loaded.id);
                    if let Some(md) = format_fn_hover(&good.analysis, &mod_scope, word) {
                        return Some(md);
                    }
                    let mod_fn_scope = Scope::ModFn {
                        module_id: loaded.id,
                        name: word.to_string(),
                    };
                    if let Some(md) = format_fn_hover(&good.analysis, &mod_fn_scope, word) {
                        return Some(md);
                    }
                    if let Some(sdef) = good
                        .analysis
                        .struct_defs
                        .values()
                        .find(|s| s.module_id == loaded.id && s.name == word)
                    {
                        return Some(format_struct_hover(&good.analysis, &sdef.name));
                    }
                    if let Some(edef) = good
                        .analysis
                        .enum_defs
                        .values()
                        .find(|e| e.module_id == loaded.id && e.name == word)
                    {
                        return Some(format_enum_hover(&good.analysis, &edef.name));
                    }
                }
            }
        }
        // Enum variant
        if let Some(edef) = good.analysis.enum_defs.values().find(|e| e.name == segs[0])
            && let Some((_, vinfo)) = edef.variants.iter().find(|(vn, _)| vn == word)
        {
            return Some(match vinfo {
                infer::EnumVariantInfo::Unit => {
                    format!("```aoclang\n{}::{word}\n```", edef.name)
                }
                infer::EnumVariantInfo::Tuple(tys) => {
                    let ts: Vec<_> = tys
                        .iter()
                        .map(|t| {
                            format_type(&good.analysis.table.resolve(t), &good.analysis.type_names)
                        })
                        .collect();
                    format!("```aoclang\n{}::{word}({})\n```", edef.name, ts.join(", "))
                }
                infer::EnumVariantInfo::Struct(fs) => {
                    let fstrs: Vec<_> = fs
                        .iter()
                        .map(|(n, _, t)| {
                            format!(
                                "{n}: {}",
                                format_type(
                                    &good.analysis.table.resolve(t),
                                    &good.analysis.type_names
                                )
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
            .map(|s| format_struct_hover(analysis, &s.name)),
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
        _ => None,
    }
}

fn lookup_scope_hover(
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
    if analysis.struct_defs.values().any(|s| s.name == word) {
        return Some(format_struct_hover(analysis, word));
    }
    if analysis.enum_defs.values().any(|e| e.name == word) {
        return Some(format_enum_hover(analysis, word));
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
    if end < chars.len() && chars[end] == '!' {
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

fn dotted_prefix_before(line_text: &str, word_start_col_1based: u32) -> Option<String> {
    let chars: Vec<char> = line_text.chars().collect();
    let idx = word_start_col_1based.saturating_sub(1) as usize;
    let before: String = chars.iter().take(idx).collect();
    let trimmed = before.trim_end();
    let before_dot = trimmed.strip_suffix('.')?;
    // Ignore `..` / `..=`
    if before_dot.ends_with('.') {
        return None;
    }
    Some(extract_receiver_expr(before_dot))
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

fn split_dot_context(before_cursor: &str) -> Option<(String, String)> {
    let prefix = trailing_ident_prefix(before_cursor);
    let rest = &before_cursor[..before_cursor.len() - prefix.len()];
    let before_dot = rest.trim_end().strip_suffix('.')?;
    if before_dot.ends_with('.') {
        return None;
    }
    let recv = extract_receiver_expr(before_dot);
    if recv.is_empty() {
        return None;
    }
    Some((recv, prefix))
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

fn extract_receiver_expr(s: &str) -> String {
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
            c if paren == 0
                && bracket == 0
                && !c.is_alphanumeric()
                && c != '_'
                && c != '.'
                && c != ':' =>
            {
                break;
            }
            _ => {}
        }
        i -= 1;
    }
    chars[i..].iter().collect::<String>().trim().to_string()
}
