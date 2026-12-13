pub mod analysis;
pub mod builtins;
pub mod project;
pub mod protocol;
pub mod rs_blocks;

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::analysis::{Buffers, DocumentSymbolInfo, GoodSnapshot, UnitAnalysis, analyze_open_unit};
use crate::project::resolve_project_context;
use crate::protocol::{
    char_col_to_utf16, line_slice_trimmed, path_to_uri, read_message, uri_to_path,
    utf16_to_char_col, write_message,
};
use crate::rs_blocks::{ExtractedBlock, extract_rs_blocks, rs_pos_to_unit, unit_pos_to_rs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DocKind {
    Aoc,
    Rust,
}

enum AnalyzedDoc {
    Aoc(Box<UnitAnalysis>),
    Rust(Vec<(ExtractedBlock, UnitAnalysis)>),
}

struct OpenDocument {
    uri: String,
    path: Option<PathBuf>,
    kind: DocKind,
    text: String,
    version: Option<i64>,
    analyzed: AnalyzedDoc,
    prev_aoc_good: Option<Arc<GoodSnapshot>>,
    prev_rs_good: HashMap<String, Arc<GoodSnapshot>>,
}

pub struct LspServer {
    root_path: Option<PathBuf>,
    documents: HashMap<String, OpenDocument>,
    shutdown_requested: bool,
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            root_path: None,
            documents: HashMap::new(),
            shutdown_requested: false,
        }
    }

    pub fn run<R: BufRead, W: Write>(&mut self, mut reader: R, mut writer: W) -> io::Result<i32> {
        while let Some(msg) = read_message(&mut reader)? {
            let method = msg
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_string);
            let id = msg.get("id").cloned();

            match method.as_deref() {
                Some("exit") => {
                    return Ok(if self.shutdown_requested { 0 } else { 1 });
                }
                _ if self.shutdown_requested => {
                    if let Some(req_id) = id {
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32600,
                                "message": "Invalid Request: server is shutting down"
                            }
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("initialize") => {
                    if let Some(params) = msg.get("params") {
                        self.root_path = params
                            .get("rootUri")
                            .and_then(Value::as_str)
                            .and_then(uri_to_path)
                            .or_else(|| {
                                params
                                    .get("rootPath")
                                    .and_then(Value::as_str)
                                    .map(PathBuf::from)
                            });
                    }
                    if let Some(req_id) = id {
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {
                                "capabilities": {
                                    "textDocumentSync": {
                                        "openClose": true,
                                        "change": 1,
                                        "save": { "includeText": true }
                                    },
                                    "hoverProvider": true,
                                    "completionProvider": {
                                        "triggerCharacters": [".", ":", "@"]
                                    },
                                    "definitionProvider": true,
                                    "documentSymbolProvider": true,
                                    "foldingRangeProvider": true
                                },
                                "serverInfo": {
                                    "name": "aoclang-lsp",
                                    "version": env!("CARGO_PKG_VERSION")
                                }
                            }
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("initialized") => {}
                Some("shutdown") => {
                    self.shutdown_requested = true;
                    if let Some(req_id) = id {
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": Value::Null
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("textDocument/didOpen") => {
                    if let Some(td) = msg.pointer("/params/textDocument")
                        && let (Some(uri), Some(text)) = (
                            td.get("uri").and_then(Value::as_str),
                            td.get("text").and_then(Value::as_str),
                        )
                    {
                        let lang_id = td.get("languageId").and_then(Value::as_str);
                        let version = td.get("version").and_then(Value::as_i64);
                        self.open_document(uri, lang_id, text, version);
                        self.publish_diagnostics(uri, &mut writer)?;
                        self.refresh_importers(uri, &mut writer)?;
                    }
                }
                Some("textDocument/didChange") => {
                    if let Some(params) = msg.get("params")
                        && let Some(uri) =
                            params.pointer("/textDocument/uri").and_then(Value::as_str)
                    {
                        let version = params
                            .pointer("/textDocument/version")
                            .and_then(Value::as_i64);
                        if let Some(changes) =
                            params.get("contentChanges").and_then(Value::as_array)
                        {
                            self.apply_changes(uri, version, changes);
                            self.publish_diagnostics(uri, &mut writer)?;
                            self.refresh_importers(uri, &mut writer)?;
                        }
                    }
                }
                Some("textDocument/didSave") => {
                    if let Some(params) = msg.get("params")
                        && let Some(uri) =
                            params.pointer("/textDocument/uri").and_then(Value::as_str)
                    {
                        if let Some(text) = params.get("text").and_then(Value::as_str) {
                            self.update_full_text(uri, None, text);
                        } else if let Some(path) = uri_to_path(uri)
                            && let Ok(disk_text) = std::fs::read_to_string(&path)
                        {
                            self.update_full_text(uri, None, &disk_text);
                        } else {
                            self.reanalyze(uri);
                        }
                        self.publish_diagnostics(uri, &mut writer)?;
                        self.refresh_importers(uri, &mut writer)?;
                    }
                }
                Some("textDocument/didClose") => {
                    if let Some(uri) = msg
                        .pointer("/params/textDocument/uri")
                        .and_then(Value::as_str)
                    {
                        self.documents.remove(uri);
                        let clear = json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/publishDiagnostics",
                            "params": {
                                "uri": uri,
                                "diagnostics": []
                            }
                        });
                        write_message(&mut writer, &clear)?;
                        self.refresh_importers(uri, &mut writer)?;
                    }
                }
                Some("textDocument/hover") => {
                    if let Some(req_id) = id {
                        let result = msg
                            .get("params")
                            .and_then(|p| self.handle_hover(p))
                            .unwrap_or(Value::Null);
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": result
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("textDocument/completion") => {
                    if let Some(req_id) = id {
                        let result = msg
                            .get("params")
                            .map(|p| self.handle_completion(p))
                            .unwrap_or_else(|| json!([]));
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": result
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("textDocument/definition") => {
                    if let Some(req_id) = id {
                        let result = msg
                            .get("params")
                            .and_then(|p| self.handle_definition(p))
                            .unwrap_or(Value::Null);
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": result
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("textDocument/documentSymbol") => {
                    if let Some(req_id) = id {
                        let result = msg
                            .get("params")
                            .map(|p| self.handle_document_symbol(p))
                            .unwrap_or_else(|| json!([]));
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": result
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some("textDocument/foldingRange") => {
                    if let Some(req_id) = id {
                        let result = msg
                            .get("params")
                            .map(|p| self.handle_folding_range(p))
                            .unwrap_or_else(|| json!([]));
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": result
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                Some(_) => {
                    if let Some(req_id) = id {
                        let resp = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32601,
                                "message": "Method not found"
                            }
                        });
                        write_message(&mut writer, &resp)?;
                    }
                }
                None => {}
            }
        }
        Ok(if self.shutdown_requested { 0 } else { 1 })
    }

    fn detect_kind(uri: &str, lang_id: Option<&str>, path: Option<&Path>) -> DocKind {
        if matches!(lang_id, Some("rust")) {
            return DocKind::Rust;
        }
        if matches!(lang_id, Some("aoclang" | "aoc")) {
            return DocKind::Aoc;
        }
        if path
            .and_then(|p| p.extension())
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("rs"))
            || uri.to_ascii_lowercase().ends_with(".rs")
        {
            DocKind::Rust
        } else {
            DocKind::Aoc
        }
    }

    fn open_document(
        &mut self,
        uri: &str,
        lang_id: Option<&str>,
        text: &str,
        version: Option<i64>,
    ) {
        let path = uri_to_path(uri);
        let kind = Self::detect_kind(uri, lang_id, path.as_deref());
        let mut prev_aoc_good = None;
        let mut prev_rs_good = HashMap::new();
        let analyzed = self.analyze_doc(
            kind,
            path.as_deref(),
            text,
            &mut prev_aoc_good,
            &mut prev_rs_good,
        );
        self.documents.insert(
            uri.to_string(),
            OpenDocument {
                uri: uri.to_string(),
                path,
                kind,
                text: text.to_string(),
                version,
                analyzed,
                prev_aoc_good,
                prev_rs_good,
            },
        );
    }

    fn apply_changes(&mut self, uri: &str, version: Option<i64>, changes: &[Value]) {
        let Some(doc) = self.documents.get_mut(uri) else {
            return;
        };
        if let Some(v) = version {
            doc.version = Some(v);
        }
        for ch in changes {
            let Some(new_text) = ch.get("text").and_then(Value::as_str) else {
                continue;
            };
            if let Some(range) = ch.get("range") {
                apply_incremental_edit(&mut doc.text, range, new_text);
            } else {
                doc.text = new_text.to_string();
            }
        }
        self.reanalyze(uri);
    }

    fn update_full_text(&mut self, uri: &str, version: Option<i64>, text: &str) {
        if let Some(doc) = self.documents.get_mut(uri) {
            doc.text = text.to_string();
            if let Some(v) = version {
                doc.version = Some(v);
            }
            self.reanalyze(uri);
        } else {
            self.open_document(uri, None, text, version);
        }
    }

    fn buffers(&self) -> Buffers {
        self.documents
            .values()
            .filter(|d| d.kind == DocKind::Aoc)
            .filter_map(|doc| {
                Some((
                    aoclang_core::module_graph::module_path(doc.path.as_deref()?),
                    Arc::from(doc.text.as_str()),
                ))
            })
            .collect()
    }

    fn read_doc_or_disk(&self, path: &Path) -> Option<(String, String)> {
        let norm = aoclang_core::module_graph::module_path(path);
        let canon = std::fs::canonicalize(path).ok();
        if let Some(open) = self.documents.values().find(|d| {
            d.path.as_deref().is_some_and(|dp| {
                aoclang_core::module_graph::module_path(dp) == norm
                    || canon
                        .as_ref()
                        .is_some_and(|c| std::fs::canonicalize(dp).ok().as_ref() == Some(c))
            })
        }) {
            return Some((open.uri.clone(), open.text.clone()));
        }
        let text = std::fs::read_to_string(path).ok()?;
        Some((path_to_uri(path), text))
    }

    fn refresh_importers<W: Write>(&mut self, uri: &str, writer: &mut W) -> io::Result<()> {
        let Some(path) = uri_to_path(uri) else {
            return Ok(());
        };
        let path = aoclang_core::module_graph::module_path(&path);
        let affected = self
            .documents
            .values()
            .filter(|d| {
                d.uri != uri
                    && match &d.analyzed {
                        AnalyzedDoc::Aoc(unit) => {
                            unit.dependencies.contains(&path)
                                || unit.diagnostics.iter().any(|diag| !diag.is_warning)
                        }
                        AnalyzedDoc::Rust(units) => units.iter().any(|(_, unit)| {
                            unit.dependencies.contains(&path)
                                || unit.diagnostics.iter().any(|diag| !diag.is_warning)
                        }),
                    }
            })
            .map(|d| d.uri.clone())
            .collect::<Vec<_>>();
        for other in affected {
            self.reanalyze(&other);
            self.publish_diagnostics(&other, writer)?;
        }
        Ok(())
    }

    fn reanalyze(&mut self, uri: &str) {
        let buffers = self.buffers();
        let root_path = self.root_path.clone();
        let Some(doc) = self.documents.get_mut(uri) else {
            return;
        };
        doc.analyzed = analyze_doc_with_root(
            root_path.as_deref(),
            doc.kind,
            doc.path.as_deref(),
            &doc.text,
            &mut doc.prev_aoc_good,
            &mut doc.prev_rs_good,
            &buffers,
        );
    }

    fn analyze_doc(
        &self,
        kind: DocKind,
        path: Option<&Path>,
        text: &str,
        prev_aoc_good: &mut Option<Arc<GoodSnapshot>>,
        prev_rs_good: &mut HashMap<String, Arc<GoodSnapshot>>,
    ) -> AnalyzedDoc {
        analyze_doc_with_root(
            self.root_path.as_deref(),
            kind,
            path,
            text,
            prev_aoc_good,
            prev_rs_good,
            &self.buffers(),
        )
    }

    fn publish_diagnostics<W: Write>(&self, uri: &str, writer: &mut W) -> io::Result<()> {
        let Some(doc) = self.documents.get(uri) else {
            return Ok(());
        };
        let mut lsp_diags = Vec::new();
        match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                for d in &unit.diagnostics {
                    let line_idx = d.line.saturating_sub(1);
                    let line_text = line_slice_trimmed(&doc.text, d.line);
                    let start_char = char_col_to_utf16(line_text, d.col);
                    let end_char = char_col_to_utf16(line_text, d.end_col);
                    lsp_diags.push(json!({
                        "range": {
                            "start": { "line": line_idx, "character": start_char },
                            "end": { "line": line_idx, "character": end_char.max(start_char) }
                        },
                        "severity": if d.is_warning { 2 } else { 1 },
                        "source": "aoclang",
                        "message": d.message
                    }));
                }
            }
            AnalyzedDoc::Rust(blocks) => {
                for (block, unit) in blocks {
                    for d in &unit.diagnostics {
                        let (s_line, s_char) = unit_pos_to_rs(block, &doc.text, d.line, d.col);
                        let (e_line, e_char) = unit_pos_to_rs(block, &doc.text, d.line, d.end_col);
                        lsp_diags.push(json!({
                            "range": {
                                "start": { "line": s_line, "character": s_char },
                                "end": { "line": e_line, "character": e_char.max(s_char) }
                            },
                            "severity": if d.is_warning { 2 } else { 1 },
                            "source": "aoclang",
                            "message": d.message
                        }));
                    }
                }
            }
        }

        let mut params = json!({
            "uri": doc.uri,
            "diagnostics": lsp_diags
        });
        if let Some(ver) = doc.version {
            params["version"] = json!(ver);
        }
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": params
        });
        write_message(writer, &notif)
    }

    fn handle_hover(&self, params: &Value) -> Option<Value> {
        let uri = params
            .pointer("/textDocument/uri")
            .and_then(Value::as_str)?;
        let lsp_line =
            u32::try_from(params.pointer("/position/line").and_then(Value::as_u64)?).ok()?;
        let lsp_char = u32::try_from(
            params
                .pointer("/position/character")
                .and_then(Value::as_u64)?,
        )
        .ok()?;
        let doc = self.documents.get(uri)?;

        match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                let unit_line = lsp_line.checked_add(1)?;
                let line_text = line_slice_trimmed(&doc.text, unit_line);
                let unit_col = utf16_to_char_col(line_text, lsp_char);
                let hover = unit.hover_at(unit_line, unit_col)?;
                let h_line_text = line_slice_trimmed(&doc.text, hover.line);
                let s_char = char_col_to_utf16(h_line_text, hover.col);
                let e_char = char_col_to_utf16(h_line_text, hover.end_col);
                Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": hover.markdown
                    },
                    "range": {
                        "start": { "line": hover.line.saturating_sub(1), "character": s_char },
                        "end": { "line": hover.line.saturating_sub(1), "character": e_char }
                    }
                }))
            }
            AnalyzedDoc::Rust(blocks) => {
                for (block, unit) in blocks {
                    if let Some((unit_line, unit_col)) =
                        rs_pos_to_unit(block, &doc.text, lsp_line, lsp_char)
                        && let Some(hover) = unit.hover_at(unit_line, unit_col)
                    {
                        let (s_line, s_char) =
                            unit_pos_to_rs(block, &doc.text, hover.line, hover.col);
                        let (e_line, e_char) =
                            unit_pos_to_rs(block, &doc.text, hover.line, hover.end_col);
                        return Some(json!({
                            "contents": {
                                "kind": "markdown",
                                "value": hover.markdown
                            },
                            "range": {
                                "start": { "line": s_line, "character": s_char },
                                "end": { "line": e_line, "character": e_char }
                            }
                        }));
                    }
                }
                None
            }
        }
    }

    fn handle_completion(&self, params: &Value) -> Value {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return json!([]);
        };
        let Some(lsp_line) = params.pointer("/position/line").and_then(Value::as_u64) else {
            return json!([]);
        };
        let Some(lsp_char) = params
            .pointer("/position/character")
            .and_then(Value::as_u64)
        else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };
        let Ok(lsp_line) = u32::try_from(lsp_line) else {
            return json!([]);
        };
        let Ok(lsp_char) = u32::try_from(lsp_char) else {
            return json!([]);
        };

        let candidates = match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                let Some(unit_line) = lsp_line.checked_add(1) else {
                    return json!([]);
                };
                let line_text = line_slice_trimmed(&doc.text, unit_line);
                let unit_col = utf16_to_char_col(line_text, lsp_char);
                unit.complete_at(unit_line, unit_col)
            }
            AnalyzedDoc::Rust(blocks) => {
                let mut found = Vec::new();
                for (block, unit) in blocks {
                    if let Some((unit_line, unit_col)) =
                        rs_pos_to_unit(block, &doc.text, lsp_line, lsp_char)
                    {
                        found = unit.complete_at(unit_line, unit_col);
                        break;
                    }
                }
                found
            }
        };

        let items: Vec<Value> = candidates
            .into_iter()
            .map(|c| {
                let mut obj = json!({
                    "label": c.label,
                    "kind": c.kind
                });
                if let Some(d) = c.detail {
                    obj["detail"] = json!(d);
                }
                if let Some(doc_str) = c.documentation {
                    obj["documentation"] = json!({
                        "kind": "markdown",
                        "value": doc_str
                    });
                }
                obj
            })
            .collect();

        Value::Array(items)
    }

    fn handle_definition(&self, params: &Value) -> Option<Value> {
        let uri = params
            .pointer("/textDocument/uri")
            .and_then(Value::as_str)?;
        let lsp_line =
            u32::try_from(params.pointer("/position/line").and_then(Value::as_u64)?).ok()?;
        let lsp_char = u32::try_from(
            params
                .pointer("/position/character")
                .and_then(Value::as_u64)?,
        )
        .ok()?;
        let doc = self.documents.get(uri)?;

        match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                let unit_line = lsp_line.checked_add(1)?;
                let line_text = line_slice_trimmed(&doc.text, unit_line);
                let unit_col = utf16_to_char_col(line_text, lsp_char);
                let def = unit.definition_at(unit_line, unit_col)?;
                let (target_uri, target_text) = match &def.target_file {
                    Some(p) => self.read_doc_or_disk(p)?,
                    None => (doc.uri.clone(), doc.text.clone()),
                };
                let tline = line_slice_trimmed(&target_text, def.line);
                let s_char = char_col_to_utf16(tline, def.col);
                let e_char = char_col_to_utf16(tline, def.end_col);
                Some(json!({
                    "uri": target_uri,
                    "range": {
                        "start": { "line": def.line.saturating_sub(1), "character": s_char },
                        "end": { "line": def.line.saturating_sub(1), "character": e_char }
                    }
                }))
            }
            AnalyzedDoc::Rust(blocks) => {
                for (block, unit) in blocks {
                    if let Some((unit_line, unit_col)) =
                        rs_pos_to_unit(block, &doc.text, lsp_line, lsp_char)
                        && let Some(def) = unit.definition_at(unit_line, unit_col)
                    {
                        if let Some(ref ext_path) = def.target_file {
                            let (target_uri, target_text) = self
                                .read_doc_or_disk(ext_path)
                                .unwrap_or_else(|| (path_to_uri(ext_path), String::new()));
                            let tline = line_slice_trimmed(&target_text, def.line);
                            let s_char = char_col_to_utf16(tline, def.col);
                            let e_char = char_col_to_utf16(tline, def.end_col);
                            return Some(json!({
                                "uri": target_uri,
                                "range": {
                                    "start": { "line": def.line.saturating_sub(1), "character": s_char },
                                    "end": { "line": def.line.saturating_sub(1), "character": e_char }
                                }
                            }));
                        } else {
                            let (s_line, s_char) =
                                unit_pos_to_rs(block, &doc.text, def.line, def.col);
                            let (e_line, e_char) =
                                unit_pos_to_rs(block, &doc.text, def.line, def.end_col);
                            return Some(json!({
                                "uri": doc.uri,
                                "range": {
                                    "start": { "line": s_line, "character": s_char },
                                    "end": { "line": e_line, "character": e_char }
                                }
                            }));
                        }
                    }
                }
                None
            }
        }
    }

    fn handle_document_symbol(&self, params: &Value) -> Value {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };
        match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                let items: Vec<Value> = unit
                    .document_symbols()
                    .iter()
                    .map(|s| doc_symbol_to_json_aoc(s, &doc.text))
                    .collect();
                Value::Array(items)
            }
            AnalyzedDoc::Rust(blocks) => {
                let items: Vec<Value> = blocks
                    .iter()
                    .map(|(block, unit)| {
                        let start_line = block.body_start_line.saturating_sub(1);
                        let end_line = block
                            .body_end_line
                            .max(block.body_start_line)
                            .saturating_sub(1);
                        let end_line_text = line_slice_trimmed(
                            &doc.text,
                            block.body_end_line.max(block.body_start_line),
                        );
                        let end_char = char_col_to_utf16(
                            end_line_text,
                            end_line_text.chars().count() as u32 + 1,
                        );
                        let start_line_text = line_slice_trimmed(&doc.text, block.body_start_line);
                        let start_char =
                            char_col_to_utf16(start_line_text, block.first_line_col_offset + 1);
                        let children: Vec<Value> = unit
                            .document_symbols()
                            .iter()
                            .map(|s| doc_symbol_to_json_rs(s, block, &unit.source, &doc.text))
                            .collect();
                        json!({
                            "name": block.name,
                            "kind": 2,
                            "range": {
                                "start": { "line": start_line, "character": start_char },
                                "end": { "line": end_line, "character": end_char }
                            },
                            "selectionRange": {
                                "start": { "line": start_line, "character": start_char },
                                "end": { "line": start_line, "character": start_char }
                            },
                            "children": children
                        })
                    })
                    .collect();
                Value::Array(items)
            }
        }
    }

    fn handle_folding_range(&self, params: &Value) -> Value {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };
        let mut ranges: Vec<(u32, u32, Option<&'static str>)> = Vec::new();
        match &doc.analyzed {
            AnalyzedDoc::Aoc(unit) => {
                for r in unit.folding_ranges() {
                    let s = r.start_line.saturating_sub(1);
                    let e = r.end_line.saturating_sub(1);
                    if e > s {
                        ranges.push((s, e, r.kind));
                    }
                }
            }
            AnalyzedDoc::Rust(blocks) => {
                for (block, unit) in blocks {
                    let b_start = block.body_start_line.saturating_sub(1);
                    let b_end = block.body_end_line.saturating_sub(1);
                    if b_end > b_start {
                        ranges.push((b_start, b_end, None));
                    }
                    for r in unit.folding_ranges() {
                        let s = b_start + r.start_line.saturating_sub(1);
                        let e = (b_start + r.end_line.saturating_sub(1)).min(b_end);
                        if e > s {
                            ranges.push((s, e, r.kind));
                        }
                    }
                }
            }
        }
        ranges.sort_by_key(|(s, e, _)| (*s, *e));
        let mut deduped: Vec<(u32, u32, Option<&'static str>)> = Vec::with_capacity(ranges.len());
        for r in ranges {
            if let Some(last) = deduped.last_mut()
                && last.0 == r.0
                && last.1 == r.1
            {
                if last.2.is_none() && r.2.is_some() {
                    last.2 = r.2;
                }
                continue;
            }
            deduped.push(r);
        }
        let items: Vec<Value> = deduped
            .into_iter()
            .map(|(s, e, kind)| {
                let mut obj = json!({
                    "startLine": s,
                    "endLine": e
                });
                if let Some(k) = kind {
                    obj["kind"] = json!(k);
                }
                obj
            })
            .collect();
        Value::Array(items)
    }
}

fn doc_symbol_to_json_aoc(sym: &DocumentSymbolInfo, doc_text: &str) -> Value {
    let start_line_1 = sym.start_line.max(1);
    let end_line_1 = sym.end_line.max(start_line_1);
    let end_line_text = line_slice_trimmed(doc_text, end_line_1);
    let mut end_char = char_col_to_utf16(end_line_text, end_line_text.chars().count() as u32 + 1);

    let sel_line_1 = sym.sel_line.clamp(start_line_1, end_line_1);
    let sel_line_text = line_slice_trimmed(doc_text, sel_line_1);
    let sel_start = char_col_to_utf16(sel_line_text, sym.sel_col);
    let sel_end = char_col_to_utf16(sel_line_text, sym.sel_end_col).max(sel_start);
    if sel_line_1 == end_line_1 && sel_end > end_char {
        end_char = sel_end;
    }

    let children: Vec<Value> = sym
        .children
        .iter()
        .map(|c| doc_symbol_to_json_aoc(c, doc_text))
        .collect();
    let mut obj = json!({
        "name": sym.name,
        "kind": sym.kind,
        "range": {
            "start": { "line": start_line_1.saturating_sub(1), "character": 0 },
            "end": { "line": end_line_1.saturating_sub(1), "character": end_char }
        },
        "selectionRange": {
            "start": { "line": sel_line_1.saturating_sub(1), "character": sel_start },
            "end": { "line": sel_line_1.saturating_sub(1), "character": sel_end }
        },
        "children": children
    });
    if let Some(ref d) = sym.detail {
        obj["detail"] = json!(d);
    }
    obj
}

fn doc_symbol_to_json_rs(
    sym: &DocumentSymbolInfo,
    block: &ExtractedBlock,
    unit_text: &str,
    rs_text: &str,
) -> Value {
    let start_line_1 = sym.start_line.max(1);
    let end_line_1 = sym.end_line.max(start_line_1);
    let end_unit_line = line_slice_trimmed(unit_text, end_line_1);
    let end_unit_col = end_unit_line.chars().count() as u32 + 1;

    let (rs_start_line, rs_start_char) = unit_pos_to_rs(block, rs_text, start_line_1, 1);
    let (rs_end_line, mut rs_end_char) = unit_pos_to_rs(block, rs_text, end_line_1, end_unit_col);

    let sel_line_1 = sym.sel_line.clamp(start_line_1, end_line_1);
    let (rs_sel_line, rs_sel_start) = unit_pos_to_rs(block, rs_text, sel_line_1, sym.sel_col);
    let (_, rs_sel_end_raw) = unit_pos_to_rs(block, rs_text, sel_line_1, sym.sel_end_col);
    let rs_sel_end = rs_sel_end_raw.max(rs_sel_start);
    let rs_start_char_adj = if rs_sel_line == rs_start_line {
        rs_start_char.min(rs_sel_start)
    } else {
        rs_start_char
    };
    if rs_sel_line == rs_end_line && rs_sel_end > rs_end_char {
        rs_end_char = rs_sel_end;
    }

    let children: Vec<Value> = sym
        .children
        .iter()
        .map(|c| doc_symbol_to_json_rs(c, block, unit_text, rs_text))
        .collect();
    let mut obj = json!({
        "name": sym.name,
        "kind": sym.kind,
        "range": {
            "start": { "line": rs_start_line, "character": rs_start_char_adj },
            "end": { "line": rs_end_line, "character": rs_end_char }
        },
        "selectionRange": {
            "start": { "line": rs_sel_line, "character": rs_sel_start },
            "end": { "line": rs_sel_line, "character": rs_sel_end }
        },
        "children": children
    });
    if let Some(ref d) = sym.detail {
        obj["detail"] = json!(d);
    }
    obj
}

fn analyze_doc_with_root(
    root_path: Option<&Path>,
    kind: DocKind,
    path: Option<&Path>,
    text: &str,
    prev_aoc_good: &mut Option<Arc<GoodSnapshot>>,
    prev_rs_good: &mut HashMap<String, Arc<GoodSnapshot>>,
    buffers: &Buffers,
) -> AnalyzedDoc {
    match kind {
        DocKind::Aoc => {
            let ctx = resolve_project_context(path, root_path, text, None);
            let unit = analyze_open_unit(
                text,
                ctx.compile_opts,
                path.map(Path::to_path_buf),
                ctx.rust_crates,
                prev_aoc_good.take(),
                buffers,
            );
            *prev_aoc_good = unit.good.clone();
            AnalyzedDoc::Aoc(Box::new(unit))
        }
        DocKind::Rust => {
            let blocks = extract_rs_blocks(text);
            let mut results = Vec::with_capacity(blocks.len());
            for block in blocks {
                let ctx = resolve_project_context(
                    path,
                    root_path,
                    &block.body,
                    Some((block.kind.profile(), block.kind.entry_mode())),
                );
                let prev = prev_rs_good.remove(&block.name);
                let unit = analyze_open_unit(
                    &block.body,
                    ctx.compile_opts,
                    path.map(Path::to_path_buf),
                    ctx.rust_crates,
                    prev,
                    buffers,
                );
                if let Some(g) = &unit.good {
                    prev_rs_good.insert(block.name.clone(), g.clone());
                }
                results.push((block, unit));
            }
            AnalyzedDoc::Rust(results)
        }
    }
}

fn apply_incremental_edit(text: &mut String, range: &Value, replacement: &str) {
    let Some(s_line) = range.pointer("/start/line").and_then(Value::as_u64) else {
        *text = replacement.to_string();
        return;
    };
    let Some(s_char) = range.pointer("/start/character").and_then(Value::as_u64) else {
        *text = replacement.to_string();
        return;
    };
    let Some(e_line) = range.pointer("/end/line").and_then(Value::as_u64) else {
        *text = replacement.to_string();
        return;
    };
    let Some(e_char) = range.pointer("/end/character").and_then(Value::as_u64) else {
        *text = replacement.to_string();
        return;
    };
    let start_byte = lsp_pos_to_byte(
        text,
        u32::try_from(s_line).unwrap_or(u32::MAX),
        u32::try_from(s_char).unwrap_or(u32::MAX),
    );
    let end_byte = lsp_pos_to_byte(
        text,
        u32::try_from(e_line).unwrap_or(u32::MAX),
        u32::try_from(e_char).unwrap_or(u32::MAX),
    )
    .max(start_byte);
    text.replace_range(start_byte..end_byte, replacement);
}

fn lsp_pos_to_byte(text: &str, line_0based: u32, utf16_col: u32) -> usize {
    let mut line_start = 0usize;
    for (cur_line, part) in text.split_inclusive('\n').enumerate() {
        if u32::try_from(cur_line).ok() == Some(line_0based) {
            let line_no_nl = part.strip_suffix('\n').unwrap_or(part);
            let line_trimmed = line_no_nl.strip_suffix('\r').unwrap_or(line_no_nl);
            let mut utf16 = 0u32;
            for (b, ch) in line_trimmed.char_indices() {
                let len = ch.len_utf16() as u32;
                if utf16.saturating_add(len) > utf16_col {
                    return line_start + b;
                }
                utf16 = utf16.saturating_add(len);
            }
            return line_start + line_trimmed.len();
        }
        line_start += part.len();
    }
    text.len()
}

pub fn run_stdio() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = BufWriter::new(stdout.lock());
    let mut server = LspServer::new();
    server.run(reader, writer).unwrap_or(1)
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    #[test]
    fn open_module_changes_reanalyze_importers() {
        let dir = std::env::temp_dir().join(format!("aoc-lsp-overlay-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("aoclang.toml"),
            "profile=\"core\"\nentry=\"main.aoc\"\n",
        )
        .unwrap();
        let util = dir.join("util.aoc");
        let main = path_to_uri(&dir.join("main.aoc"));
        let good = "pub fn get() -> int:\n    return 7\n";
        let bad = "pub fn get(x: int) -> int:\n    return x\n";
        std::fs::write(&util, good).unwrap();
        let uri = path_to_uri(&util);
        let mut input = Vec::new();
        for (method, params) in [
            (
                "initialize",
                json!({"rootUri":path_to_uri(&dir),"capabilities":{}}),
            ),
            (
                "textDocument/didOpen",
                json!({"textDocument":{"uri":main,"text":"import ./util\nfn main():\n    print(util::get())\n","languageId":"aoclang"}}),
            ),
            (
                "textDocument/didOpen",
                json!({"textDocument":{"uri":uri,"text":bad,"languageId":"aoclang"}}),
            ),
            (
                "textDocument/didChange",
                json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":good}]}),
            ),
            (
                "textDocument/didSave",
                json!({"textDocument":{"uri":uri},"text":bad}),
            ),
            ("textDocument/didClose", json!({"textDocument":{"uri":uri}})),
            ("exit", json!({})),
        ] {
            let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
            if method == "initialize" {
                msg["id"] = json!(1);
            }
            write_message(&mut input, &msg).unwrap();
        }
        let mut output = Vec::new();
        LspServer::new().run(input.as_slice(), &mut output).unwrap();
        let mut buf = output.as_slice();
        let mut states = Vec::new();
        while let Some(msg) = read_message(&mut buf).unwrap() {
            if msg["params"]["uri"] == main {
                states.push(
                    msg["params"]["diagnostics"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|d| d["severity"] == 1),
                );
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(states, [false, true, false, true, false]);
    }
}
