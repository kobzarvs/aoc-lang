use std::fs;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use aoclang_lsp::protocol::{path_to_uri, read_message, write_message};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "aoclang_lsp_test_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct LspHarness {
    child: Child,
    writer: BufWriter<ChildStdin>,
    reader: BufReader<ChildStdout>,
    next_id: i64,
}

impl LspHarness {
    fn spawn() -> Self {
        let bin = env!("CARGO_BIN_EXE_aoclang-lsp");
        let mut child = Command::new(bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn aoclang-lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        Self {
            child,
            writer: BufWriter::new(stdin),
            reader: BufReader::new(stdout),
            next_id: 1,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        write_message(&mut self.writer, &msg).unwrap();
        loop {
            let incoming = read_message(&mut self.reader)
                .unwrap()
                .expect("unexpected EOF waiting for response");
            if incoming.get("id").and_then(Value::as_i64) == Some(id) {
                return incoming;
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        write_message(&mut self.writer, &msg).unwrap();
    }

    fn wait_diagnostics(&mut self, expected_uri: &str) -> Vec<Value> {
        loop {
            let incoming = read_message(&mut self.reader)
                .unwrap()
                .expect("unexpected EOF waiting for publishDiagnostics");
            if incoming.get("method").and_then(Value::as_str)
                == Some("textDocument/publishDiagnostics")
                && incoming.pointer("/params/uri").and_then(Value::as_str) == Some(expected_uri)
            {
                return incoming
                    .pointer("/params/diagnostics")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
        }
    }

    fn initialize(&mut self, root_dir: &Path) -> Value {
        let resp = self.request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": path_to_uri(root_dir),
                "capabilities": {}
            }),
        );
        self.notify("initialized", json!({}));
        resp
    }

    fn shutdown_and_exit(mut self) -> i32 {
        let resp = self.request("shutdown", json!(null));
        assert!(resp.get("result").is_some(), "shutdown response: {resp}");
        self.notify("exit", json!(null));
        let status = self.child.wait().unwrap();
        status.code().unwrap_or(-1)
    }
}

#[test]
fn stdio_e2e_core_project_imports_hover_completion_definition_and_shutdown() {
    let tmp = TempDir::new("core_e2e");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let math_path = tmp.path().join("src/math.aoc");
    fs::write(
        &math_path,
        "pub struct Vec2:\n    pub x: i64\n    pub y: i64\n\npub fn add(a: i64, b: i64) -> i64:\n    return a + b\n",
    )
    .unwrap();

    let main_path = tmp.path().join("src/main.aoc");
    let main_src = concat!(
        "import ./math\n",
        "import ./math.{Vec2}\n",
        "\n",
        "fn main():\n",
        "    v = Vec2 { x: 10, y: 20 }\n",
        "    total = math::add(v.x, v.y)\n",
        "    print(total)\n",
    );
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let math_uri = path_to_uri(&math_path);

    let mut lsp = LspHarness::spawn();
    let init = lsp.initialize(tmp.path());
    assert_eq!(
        init.pointer("/result/capabilities/hoverProvider"),
        Some(&json!(true))
    );
    assert_eq!(
        init.pointer("/result/capabilities/definitionProvider"),
        Some(&json!(true))
    );
    assert!(
        init.pointer("/result/capabilities/completionProvider/triggerCharacters")
            .is_some()
    );

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": main_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&main_uri);
    assert!(
        diags.is_empty(),
        "expected clean diagnostics, got {diags:?}"
    );

    // Hover on `total` (line 5: `    total = math::add(v.x, v.y)`, col 5)
    let hover_total = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 5 }
        }),
    );
    let hover_total_md = hover_total
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        hover_total_md.contains("Int") || hover_total_md.contains("i64"),
        "expected Int/i64 in hover for `total`, got: {hover_total_md}"
    );

    // Hover on `math::add` (line 5, char 19)
    let hover_add = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 19 }
        }),
    );
    let hover_add_md = hover_add
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        hover_add_md.contains("fn add"),
        "expected `fn add` in hover, got: {hover_add_md}"
    );

    // Hover on `print` (line 6, char 5)
    let hover_print = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 6, "character": 5 }
        }),
    );
    let hover_print_md = hover_print
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        hover_print_md.contains("print"),
        "expected `print` builtin doc, got: {hover_print_md}"
    );

    // Completion after `math::` (didChange adding a line `    _ = math::`)
    let comp_src = format!("{main_src}    _ = math::\n");
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": comp_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    let comp_mod = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 14 }
        }),
    );
    let labels: Vec<&str> = comp_mod
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(labels.contains(&"add"), "expected `add` in {labels:?}");
    assert!(labels.contains(&"Vec2"), "expected `Vec2` in {labels:?}");

    // Completion after `v.` (line 7: `    _ = v.`)
    let dot_src = format!("{main_src}    _ = v.\n");
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 3 },
            "contentChanges": [{ "text": dot_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);
    let comp_dot = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 10 }
        }),
    );
    let dot_labels: Vec<&str> = comp_dot
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        dot_labels.contains(&"x"),
        "expected field `x` in {dot_labels:?}"
    );
    assert!(
        dot_labels.contains(&"y"),
        "expected field `y` in {dot_labels:?}"
    );

    // General completion inside Core profile: `abs` present, AoC `DIRS4` absent
    let gen_src = format!("{main_src}    \n");
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 4 },
            "contentChanges": [{ "text": gen_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);
    let comp_gen = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 4 }
        }),
    );
    let gen_labels: Vec<&str> = comp_gen
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(gen_labels.contains(&"abs"), "Core builtin `abs` expected");
    assert!(
        !gen_labels.contains(&"DIRS4"),
        "AoC-only `DIRS4` must not appear in Core profile"
    );

    // Restore clean source for definition tests
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 5 },
            "contentChanges": [{ "text": main_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    // Definition on `import ./math` (line 0, char 10)
    let def_import = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 0, "character": 10 }
        }),
    );
    assert_eq!(
        def_import.pointer("/result/uri").and_then(Value::as_str),
        Some(math_uri.as_str())
    );

    // Definition on `math::add` (line 5, char 19) -> src/math.aoc line 4 (`pub fn add`)
    let def_add = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 19 }
        }),
    );
    assert_eq!(
        def_add.pointer("/result/uri").and_then(Value::as_str),
        Some(math_uri.as_str())
    );
    assert_eq!(
        def_add
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    // Definition on `v` on line 5 (char 22) -> local `v = Vec2 ...` on line 4
    let def_v = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 22 }
        }),
    );
    assert_eq!(
        def_v.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        def_v
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    // Introduce type error via didChange and verify publishDiagnostics
    let bad_src = "fn main():\n    x: u8 = -1\n";
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 6 },
            "contentChanges": [{ "text": bad_src }]
        }),
    );
    let err_diags = lsp.wait_diagnostics(&main_uri);
    assert!(
        !err_diags.is_empty(),
        "expected error diagnostic for `x: u8 = -1`"
    );
    assert_eq!(
        err_diags[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(1)
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_standalone_aoc_profile_defaults_and_grid_completion() {
    let tmp = TempDir::new("standalone_aoc");
    let day_path = tmp.path().join("day01.aoc");
    let day_src = concat!(
        "const:\n",
        "    STEP = 1\n",
        "\n",
        "part1:\n",
        "    g = Grid([\"#.\", \"..\"])\n",
        "    print(g.w + STEP)\n",
    );
    fs::write(&day_path, day_src).unwrap();
    let day_uri = path_to_uri(&day_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": day_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": day_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&day_uri);
    assert!(
        diags.is_empty(),
        "expected clean standalone AoC diagnostics, got {diags:?}"
    );

    // Completion in AoC profile includes `Grid`, `DIRS4`, `bfs`
    let comp = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": day_uri },
            "position": { "line": 5, "character": 4 }
        }),
    );
    let labels: Vec<&str> = comp
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(labels.contains(&"Grid"));
    assert!(labels.contains(&"DIRS4"));
    assert!(labels.contains(&"bfs"));

    // Dot-completion on `g.`
    let dot_src = format!("{day_src}    _ = g.\n");
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": day_uri, "version": 2 },
            "contentChanges": [{ "text": dot_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&day_uri);
    let dot_comp = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": day_uri },
            "position": { "line": 6, "character": 10 }
        }),
    );
    let dot_labels: Vec<&str> = dot_comp
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        dot_labels.contains(&"neighbors4"),
        "Grid method expected: {dot_labels:?}"
    );
    assert!(
        dot_labels.contains(&"w"),
        "Grid field `w` expected: {dot_labels:?}"
    );

    lsp.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": day_uri } }),
    );
    let cleared = lsp.wait_diagnostics(&day_uri);
    assert!(cleared.is_empty());

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_rust_blocks_aoc_and_program_coordinate_mapping() {
    let tmp = TempDir::new("rs_blocks");
    let rs_path = tmp.path().join("lib.rs");
    let rs_src = concat!(
        "// Leading Rust comment\n",
        "use aoclang::{aoc, program};\n",
        "\n",
        "program! { app {\n",
        "    fn double_it(n: i64) -> i64:\n",
        "        return n * 2\n",
        "\n",
        "    fn main():\n",
        "        ans = double_it(21)\n",
        "        print(ans)\n",
        "} }\n",
        "\n",
        "aoc! { day01 {\n",
        "    part1:\n",
        "        x = 1 + \"oops\"\n",
        "} }\n",
    );
    fs::write(&rs_path, rs_src).unwrap();
    let rs_uri = path_to_uri(&rs_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": rs_uri,
                "languageId": "rust",
                "version": 1,
                "text": rs_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&rs_uri);
    assert_eq!(
        diags.len(),
        1,
        "expected 1 diagnostic from aoc! block, got {diags:?}"
    );
    // Line 14 (0-based) is `        x = 1 + "oops"`
    assert_eq!(
        diags[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(14)
    );

    // Hover inside `program!` on `ans` (line 8: `        ans = double_it(21)`, col 8)
    let hover = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": rs_uri },
            "position": { "line": 8, "character": 8 }
        }),
    );
    let hover_md = hover
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        hover_md.contains("Int") || hover_md.contains("i64"),
        "expected Int/i64 hover inside program! block, got: {hover_md}"
    );

    // Definition inside `program!` on `double_it` (line 8, char 15) -> line 4 (`    fn double_it`)
    let def = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": rs_uri },
            "position": { "line": 8, "character": 15 }
        }),
    );
    assert_eq!(
        def.pointer("/result/uri").and_then(Value::as_str),
        Some(rs_uri.as_str())
    );
    assert_eq!(
        def.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    // Completion inside `program!` (Core) vs `aoc!` (Aoc)
    let comp_prog = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": rs_uri },
            "position": { "line": 9, "character": 8 }
        }),
    );
    let prog_labels: Vec<&str> = comp_prog
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(prog_labels.contains(&"ans"));
    assert!(!prog_labels.contains(&"DIRS4"));

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_rust_crate_completion_and_definition() {
    let tmp = TempDir::new("rust_dep");
    let crate_dir = tmp.path().join("local_pkg");
    fs::create_dir_all(crate_dir.join("src")).unwrap();
    fs::write(
        crate_dir.join("Cargo.toml"),
        "[package]\nname = \"local_pkg\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let lib_rs = crate_dir.join("src/lib.rs");
    fs::write(
        &lib_rs,
        "pub struct Pair {\n    pub left: i64,\n}\n\npub fn double_val(v: i64) -> i64 {\n    v * 2\n}\n",
    )
    .unwrap();

    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\n[rust-dependencies]\nlocal_pkg = { path = \"local_pkg\" }\n",
    )
    .unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    let main_path = tmp.path().join("src/main.aoc");
    let main_src =
        "import rust::local_pkg\n\nfn main():\n    x = local_pkg::double_val(21)\n    print(x)\n";
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let lib_uri = path_to_uri(&lib_rs);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": main_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&main_uri);
    assert!(
        diags.is_empty(),
        "expected clean rust crate import, got {diags:?}"
    );

    // Definition on `local_pkg::double_val` (line 3, char 21) -> local_pkg/src/lib.rs line 4
    let def = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 3, "character": 21 }
        }),
    );
    assert_eq!(
        def.pointer("/result/uri").and_then(Value::as_str),
        Some(lib_uri.as_str())
    );
    assert_eq!(
        def.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    // Completion after `local_pkg::`
    let comp_src = "import rust::local_pkg\n\nfn main():\n    _ = local_pkg::\n";
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": comp_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);
    let comp = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 3, "character": 19 }
        }),
    );
    let labels: Vec<&str> = comp
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        labels.contains(&"double_val"),
        "expected `double_val` in {labels:?}"
    );
    assert!(labels.contains(&"Pair"), "expected `Pair` in {labels:?}");

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_rust_module_tests_raw_string_and_utf16_mapping() {
    let tmp = TempDir::new("rs_extra");
    let rs_path = tmp.path().join("extra.rs");
    let rs_src = concat!(
        "module! { helpers {\n",
        "    pub fn inc(n: i64) -> i64:\n",
        "        return n + 1\n",
        "} }\n",
        "\n",
        "tests! { suite {\n",
        "    test \"smoke\":\n",
        "        assert 1 + 1 == 2\n",
        "} }\n",
        "\n",
        "aoc! { day_raw r#\"\n",
        "part1:\n",
        "    msg = \"😀\"; x = unknown_ident\n",
        "\"# }\n",
    );
    fs::write(&rs_path, rs_src).unwrap();
    let rs_uri = path_to_uri(&rs_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": rs_uri,
                "languageId": "rust",
                "version": 1,
                "text": rs_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&rs_uri);
    assert_eq!(
        diags.len(),
        1,
        "expected 1 diagnostic from raw aoc! block, got {diags:?}"
    );
    // Line 12 (0-based) is `    msg = "😀" + 1`
    assert_eq!(
        diags[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(12)
    );
    let start_char = diags[0]
        .pointer("/range/start/character")
        .and_then(Value::as_u64)
        .unwrap();
    assert!(
        start_char >= 10,
        "expected UTF-16 column after emoji, got {start_char}"
    );

    // Hover on `inc` in `module!` block (line 1: `    pub fn inc(n: i64) -> i64:`)
    let hover = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": rs_uri },
            "position": { "line": 1, "character": 12 }
        }),
    );
    let hover_md = hover
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        hover_md.contains("fn inc"),
        "expected `fn inc` hover, got: {hover_md}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_cached_aocmeta_and_rustmeta_and_didsave() {
    let tmp = TempDir::new("cached_meta");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::create_dir_all(tmp.path().join(".aocbuild/rustmeta")).unwrap();

    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let meta = aoclang_core::meta::AocMeta {
        schema_version: 1,
        module_name: "ext_mod".to_string(),
        profile: "core".to_string(),
        effects: Default::default(),
        consts: vec![aoclang_core::meta::PubConstMeta {
            name: "MAGIC".to_string(),
            canonical_type: "i64".to_string(),
        }],
        fns: vec![aoclang_core::meta::PubFnMeta {
            name: "compute".to_string(),
            generics: Vec::new(),
            params: vec![aoclang_core::meta::PubParamMeta {
                name: "x".to_string(),
                canonical_type: "i64".to_string(),
                ownership: "default".to_string(),
                param_mode: "value".to_string(),
            }],
            ret: "i64".to_string(),
            is_method_of: None,
        }],
        structs: Vec::new(),
        enums: Vec::new(),
        type_aliases: Vec::new(),
        layouts: Vec::new(),
    };
    fs::write(tmp.path().join(".aocbuild/ext_mod.aocmeta"), meta.to_json()).unwrap();

    let rmeta = aoclang_rustmeta::RustCrateMeta {
        crate_name: "cached_crate".to_string(),
        source_hash: "deadbeef".to_string(),
        fns: vec![aoclang_rustmeta::RustFnMeta {
            path: "cached_crate::fast_hash".to_string(),
            name: "fast_hash".to_string(),
            params: vec![aoclang_rustmeta::RustParamMeta {
                name: "v".to_string(),
                ty: "u64".to_string(),
                is_self: false,
                is_mut_self: false,
            }],
            ret: "u64".to_string(),
            is_async: false,
            is_unsafe: false,
            generics: Vec::new(),
            borrows_self: false,
        }],
        ..Default::default()
    };
    fs::write(
        tmp.path()
            .join(".aocbuild/rustmeta/cached_crate-deadbeef.json"),
        rmeta.to_json_pretty().unwrap(),
    )
    .unwrap();

    let main_path = tmp.path().join("src/main.aoc");
    let main_src = "fn main():\n    _ = ext_mod::\n";
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": main_src
            }
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    let comp_meta = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 1, "character": 17 }
        }),
    );
    let meta_labels: Vec<&str> = comp_meta
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        meta_labels.contains(&"compute"),
        "expected `compute` from .aocmeta: {meta_labels:?}"
    );
    assert!(
        meta_labels.contains(&"MAGIC"),
        "expected `MAGIC` from .aocmeta: {meta_labels:?}"
    );

    let rust_src = "fn main():\n    _ = rust::cached_crate::\n";
    fs::write(&main_path, rust_src).unwrap();
    lsp.notify(
        "textDocument/didSave",
        json!({
            "textDocument": { "uri": main_uri },
            "text": rust_src
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    let comp_rust = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 1, "character": 28 }
        }),
    );
    let rust_labels: Vec<&str> = comp_rust
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        rust_labels.contains(&"fast_hash"),
        "expected `fast_hash` from cached rustmeta: {rust_labels:?}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn protocol_rejects_oversized_invalid_and_missing_headers() {
    use std::io::{BufReader, ErrorKind};

    use aoclang_lsp::protocol::MAX_LSP_MESSAGE_BYTES;

    // 1. Oversized Content-Length must fail immediately with InvalidData (before allocating).
    let oversized = format!("Content-Length: {}\r\n\r\n{{}}", MAX_LSP_MESSAGE_BYTES + 1);
    let err = read_message(&mut BufReader::new(oversized.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("oversized Content-Length"),
        "unexpected error: {err}"
    );

    // 2. Non-numeric Content-Length must be reported as invalid, not missing.
    let invalid = "Content-Length: not-a-number\r\n\r\n{}";
    let err = read_message(&mut BufReader::new(invalid.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("invalid Content-Length"),
        "unexpected error: {err}"
    );

    // 3. Missing Content-Length must be reported specifically as missing.
    let missing = "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}";
    let err = read_message(&mut BufReader::new(missing.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("missing Content-Length"),
        "unexpected error: {err}"
    );

    // 4. Malformed header without ':' must be rejected.
    let malformed = "GarbageHeader\r\nContent-Length: 2\r\n\r\n{}";
    let err = read_message(&mut BufReader::new(malformed.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);

    // 5. Too many headers (> 64) must be rejected.
    let mut many_headers = String::new();
    for i in 0..70 {
        many_headers.push_str(&format!("X-Extra-{i}: v\r\n"));
    }
    many_headers.push_str("Content-Length: 2\r\n\r\n{}");
    let err = read_message(&mut BufReader::new(many_headers.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);

    // 6. Oversized header line (> 8 KiB) must be rejected without unbounded buffering.
    let long_val = "a".repeat(9000);
    let long_hdr = format!("X-Long: {long_val}\r\nContent-Length: 2\r\n\r\n{{}}");
    let err = read_message(&mut BufReader::new(long_hdr.as_bytes())).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
}

#[test]
fn manifest_toml_parses_features_targets_bins_and_rust_deps() {
    use aoclang_core::{EntryMode, OverflowPolicy};
    use aoclang_lsp::project::parse_manifest_toml;

    let tmp = TempDir::new("manifest_toml");
    let toml_text = r#"
lang_edition = "1"
profile = "core"
lib = "src/lib.aoc"

[[bin]]
name = "cli"
path = "src/bin/cli.aoc"

[features]
default = ["alloc"]
simd = ["fpu"]

[codegen]
overflow = "wrapping"
entry-kind = "uefi"
fpu = "isolated"
fpu_subcrate = "drv_fpu"

[rust-dependencies]
serde = { version = "1.0", features = ["derive"] }
local-helper = { path = "../helper_crate", features = ["fast", "std"] }

[targets.linux-kernel]
triple = ["x86_64-unknown-none", "aarch64-unknown-none"]
crate-type = ["staticlib"]
features = ["kernel"]
fpu-subcrate = "kmod_fpu"
forbid-implicit-panics = true

[targets.linux-kernel.rust-dependencies]
spin = { version = "0.9", features = ["mutex"] }
"#;

    let cfg = parse_manifest_toml(toml_text, tmp.path());
    assert_eq!(cfg.lang_edition.as_deref(), Some("1"));
    assert_eq!(cfg.profile.as_deref(), Some("core"));
    assert_eq!(cfg.bin.len(), 1);
    assert_eq!(cfg.bin[0].name, "cli");
    assert_eq!(cfg.bin[0].path, "src/bin/cli.aoc");
    assert_eq!(
        cfg.features.get("simd").map(Vec::as_slice),
        Some(["fpu".to_string()].as_slice())
    );
    assert_eq!(cfg.entry_kind.as_deref(), Some("uefi"));
    assert_eq!(cfg.fpu_subcrate.as_deref(), Some("drv_fpu"));
    assert!(cfg.rust_dep_names.contains("serde"));
    assert!(cfg.rust_dep_names.contains("local_helper"));
    assert!(cfg.rust_dep_names.contains("spin"));
    assert_eq!(
        cfg.rust_dep_paths.get("local_helper"),
        Some(&tmp.path().join("../helper_crate"))
    );
    let linux_tgt = cfg
        .targets
        .get("linux-kernel")
        .expect("linux-kernel target");
    assert_eq!(
        linux_tgt.triples,
        vec![
            "x86_64-unknown-none".to_string(),
            "aarch64-unknown-none".to_string()
        ]
    );
    assert_eq!(linux_tgt.crate_types, vec!["staticlib".to_string()]);
    assert_eq!(linux_tgt.fpu_subcrate.as_deref(), Some("kmod_fpu"));
    assert_eq!(linux_tgt.forbid_implicit_panics, Some(true));

    let opts = cfg.to_compile_options(tmp.path());
    assert_eq!(opts.entry_mode, EntryMode::Bin);
    assert_eq!(opts.overflow, OverflowPolicy::Wrapping);
    assert!(opts.fpu_isolated);
}

#[test]
fn stdio_definition_rejects_parent_traversal_outside_project_root() {
    let outer = TempDir::new("outer_escape");
    let proj = outer.path().join("proj");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();
    fs::write(
        outer.path().join("secret.aoc"),
        "pub fn leaked() -> i64:\n    return 1\n",
    )
    .unwrap();
    let main_path = proj.join("src/main.aoc");
    let main_src = "import ../../secret\nfn main():\n    pass\n";
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(&proj);
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": main_src
            }
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    let def = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 0, "character": 10 }
        }),
    );
    assert_eq!(
        def.get("result"),
        Some(&Value::Null),
        "definition must not escape project root via .. traversal: {def}"
    );
    assert_eq!(lsp.shutdown_and_exit(), 0);
}
