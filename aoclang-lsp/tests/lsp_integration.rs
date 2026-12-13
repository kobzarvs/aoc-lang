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
        dot_labels.contains(&"neighbors"),
        "Grid method `neighbors` expected: {dot_labels:?}"
    );
    assert!(
        dot_labels.contains(&"cols") && dot_labels.contains(&"bfs"),
        "Grid real members `cols`/`bfs` expected: {dot_labels:?}"
    );
    assert!(
        !dot_labels.contains(&"neighbors4") && !dot_labels.contains(&"in_bounds"),
        "phantom Grid methods must be absent: {dot_labels:?}"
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

#[test]
fn stdio_s07_builtin_members_geometry_and_grid_parity() {
    let tmp = TempDir::new("s07_builtins");
    let day_path = tmp.path().join("day_geom.aoc");
    let day_src = concat!(
        "part1:\n",
        "    g = Grid([\"#.\", \"..\"])\n",
        "    ri = RectIndex([(0, 0), (1, 1)])\n",
        "    r2 = Rectangle((0, 0), (2, 2))\n",
        "    b3 = Box((0, 0, 0), (2, 2, 2))\n",
        "    seg = Segment((0, 0), (2, 2))\n",
        "    ray = Ray((0, 0), (1, 0))\n",
        "    ln = Line((0, 0), (1, 0))\n",
        "    circ = Circle((0, 0), 3)\n",
        "    sph = Sphere((0, 0, 0), 3)\n",
        "    n = 65\n",
        "    print(g.w + r2.area + b3.volume + n)\n",
        "    print(seg.len + (circ.r as float) + (sph.r as float))\n",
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
    assert!(diags.is_empty(), "expected clean AoC geom file: {diags:?}");

    let mut version = 2i64;
    let mut dot_labels_for = |expr: &str| -> Vec<String> {
        let src = format!("{day_src}    _ = {expr}.\n");
        let line = day_src.lines().count() as u32;
        let col = (9 + expr.len()) as u32;
        lsp.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": day_uri, "version": version },
                "contentChanges": [{ "text": src }]
            }),
        );
        version += 1;
        let _ = lsp.wait_diagnostics(&day_uri);
        let resp = lsp.request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": day_uri },
                "position": { "line": line, "character": col }
            }),
        );
        resp.get("result")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(|it| it.get("label").and_then(Value::as_str).map(str::to_string))
            .collect()
    };

    let ri = dot_labels_for("ri");
    assert!(
        ri.contains(&"any".to_string()) && ri.contains(&"count".to_string()),
        "ri: {ri:?}"
    );
    assert!(
        !ri.contains(&"area".to_string()) && !ri.contains(&"corners".to_string()),
        "ri: {ri:?}"
    );

    let r2 = dot_labels_for("r2");
    assert!(
        r2.contains(&"area".to_string()) && r2.contains(&"resize".to_string()),
        "r2: {r2:?}"
    );
    assert!(
        !r2.contains(&"volume".to_string()),
        "2D Rectangle must not have volume: {r2:?}"
    );

    let b3 = dot_labels_for("b3");
    assert!(
        b3.contains(&"volume".to_string()) && b3.contains(&"resize".to_string()),
        "b3: {b3:?}"
    );
    assert!(
        !b3.contains(&"area".to_string()),
        "3D Box must not have area: {b3:?}"
    );

    let seg = dot_labels_for("seg");
    assert!(
        seg.contains(&"a".to_string()) && seg.contains(&"intersect".to_string()),
        "seg: {seg:?}"
    );

    let ray = dot_labels_for("ray");
    assert!(
        ray.contains(&"origin".to_string()) && ray.contains(&"at".to_string()),
        "ray: {ray:?}"
    );

    let ray_static = dot_labels_for("Ray");
    assert!(
        ray_static.contains(&"through".to_string()),
        "Ray static members: {ray_static:?}"
    );

    let ln = dot_labels_for("ln");
    assert!(
        ln.contains(&"dir".to_string()) && ln.contains(&"project".to_string()),
        "ln: {ln:?}"
    );

    let circ = dot_labels_for("circ");
    assert!(
        circ.contains(&"center".to_string()) && circ.contains(&"r".to_string()),
        "circ: {circ:?}"
    );

    let sph = dot_labels_for("sph");
    assert!(
        sph.contains(&"center".to_string()) && sph.contains(&"contains".to_string()),
        "sph: {sph:?}"
    );

    let int_m = dot_labels_for("n");
    assert!(
        int_m.contains(&"chr".to_string()) && int_m.contains(&"checked_div".to_string()),
        "int: {int_m:?}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s08_utf8_bom_diagnostics_hover_completion_definition_and_manifest() {
    let tmp = TempDir::new("s08_bom");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    // BOM-prefixed aoclang.toml
    fs::write(
        tmp.path().join("aoclang.toml"),
        "\u{feff}lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();
    // BOM-prefixed imported module
    let helper_path = tmp.path().join("src/helper.aoc");
    fs::write(
        &helper_path,
        "\u{feff}pub fn ping(x: i64) -> i64:\n    return x + 1\n",
    )
    .unwrap();

    // BOM-prefixed main file
    let main_path = tmp.path().join("src/main.aoc");
    let bom_clean =
        "\u{feff}import ./helper\n\nfn main():\n    v = helper::ping(41)\n    print(v)\n";
    fs::write(&main_path, bom_clean).unwrap();
    let main_uri = path_to_uri(&main_path);
    let helper_uri = path_to_uri(&helper_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": bom_clean
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&main_uri);
    assert!(
        diags.is_empty(),
        "valid UTF-8 BOM file + BOM manifest + BOM module must have 0 diagnostics, got {diags:?}"
    );

    // Definition on `helper::ping` jumps to BOM-prefixed helper.aoc line 0 with character AFTER BOM (`pub fn ` -> col >= 8)
    let def_ping = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 3, "character": 17 }
        }),
    );
    assert_eq!(
        def_ping.pointer("/result/uri").and_then(Value::as_str),
        Some(helper_uri.as_str())
    );
    assert_eq!(
        def_ping
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(0)
    );
    // Line 0 of helper.aoc is `\u{feff}pub fn ping(...)`: BOM=0, p=1, u=2, b=3, ' '=4, f=5, n=6, ' '=7, p(ing)=8
    assert_eq!(
        def_ping
            .pointer("/result/range/start/character")
            .and_then(Value::as_u64),
        Some(8),
        "BOM-prefixed line 0 definition must preserve UTF-16 offset after BOM: {def_ping}"
    );

    // Line-0 error on a BOM-prefixed file must NOT shift diagnostic span onto the BOM (character 0)
    let bom_err = "\u{feff}fn bad(x: NoSuchType):\n    pass\n";
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": bom_err }]
        }),
    );
    let err_diags = lsp.wait_diagnostics(&main_uri);
    assert!(
        !err_diags.is_empty(),
        "expected error diagnostic for NoSuchType"
    );
    assert_eq!(
        err_diags[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(0)
    );
    let err_start_char = err_diags[0]
        .pointer("/range/start/character")
        .and_then(Value::as_u64)
        .unwrap();
    assert!(
        err_start_char >= 1,
        "diagnostic on BOM line 0 must start after BOM (char >= 1), got {err_start_char}: {err_diags:?}"
    );

    // Hover on line 0 of a BOM-prefixed file (`\u{feff}fn foo(a: i64) -> i64:`)
    let bom_line0 = "\u{feff}fn foo(a: i64) -> i64:\n    return a\n";
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 3 },
            "contentChanges": [{ "text": bom_line0 }]
        }),
    );
    let clean2 = lsp.wait_diagnostics(&main_uri);
    assert!(clean2.is_empty(), "got {clean2:?}");
    // `\u{feff}fn foo`: BOM=0, f=1, n=2, ' '=3, f(oo)=4..7
    let hover_foo = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 0, "character": 5 }
        }),
    );
    let hover_foo_md = hover_foo
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(hover_foo_md.contains("fn foo"), "got: {hover_foo_md}");
    assert_eq!(
        hover_foo
            .pointer("/result/range/start/character")
            .and_then(Value::as_u64),
        Some(4),
        "hover range on BOM line 0 must start at `foo` (char 4): {hover_foo}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s09_1_struct_fields_literals_and_impl_methods() {
    let tmp = TempDir::new("s09_1_fields");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let geom_path = tmp.path().join("src/geom.aoc");
    fs::write(
        &geom_path,
        concat!(
            "pub struct Pt:\n",
            "    pub x: i64\n",
            "    pub y: i64\n",
            "\n",
            "impl Pt:\n",
            "    pub fn len_sq(self) -> i64:\n",
            "        return self.x * self.x + self.y * self.y\n",
        ),
    )
    .unwrap();

    let main_path = tmp.path().join("src/main.aoc");
    let main_src = concat!(
        "import ./geom.{Pt}\n",
        "\n",
        "struct Wrap<T>:\n",
        "    val: T\n",
        "\n",
        "struct Outer:\n",
        "    inner: Pt\n",
        "    tag: i64\n",
        "\n",
        "bitfield Flags : u8:\n",
        "    ready: bool : 1\n",
        "    mode: u8 : 3\n",
        "\n",
        "fn make_pt() -> Pt:\n",
        "    return Pt { x: 3, y: 4 }\n",
        "\n",
        "fn main():\n",
        "    o = Outer { inner: Pt { x: 1, y: 2 }, tag: 9 }\n",
        "    w = Wrap { val: 42 }\n",
        "    f = Flags { ready: true, mode: 2 }\n",
        "    a = o.inner.x + make_pt().y + w.val + o.inner.len_sq()\n",
        "    b = f.mode\n",
        "    print(a + (b as i64))\n",
    );
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let geom_uri = path_to_uri(&geom_path);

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
    assert!(diags.is_empty(), "expected clean diagnostics: {diags:?}");

    // 1. Hover & def on chained `o.inner.x` (line 20: `    a = o.inner.x + make_pt().y + w.val + o.inner.len_sq()`)
    let hover_x = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 16 }
        }),
    );
    let md_x = hover_x
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_x.contains("Pt.x") && md_x.contains("Int"),
        "o.inner.x hover: {md_x}"
    );

    let def_x = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 16 }
        }),
    );
    assert_eq!(
        def_x.pointer("/result/uri").and_then(Value::as_str),
        Some(geom_uri.as_str())
    );
    assert_eq!(
        def_x
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(1)
    );

    // 2. Hover & def on call receiver `make_pt().y` (line 20, char 30)
    let hover_y = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 30 }
        }),
    );
    let md_y = hover_y
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_y.contains("Pt.y") && md_y.contains("Int"),
        "make_pt().y hover: {md_y}"
    );

    let def_y = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 30 }
        }),
    );
    assert_eq!(
        def_y.pointer("/result/uri").and_then(Value::as_str),
        Some(geom_uri.as_str())
    );
    assert_eq!(
        def_y
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(2)
    );

    // 3. Generic struct field `w.val` substitutes `T` -> `Int` (line 20, char 36)
    let hover_val = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 36 }
        }),
    );
    let md_val = hover_val
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_val.contains("Wrap.val: Int"),
        "generic w.val hover should substitute T->Int: {md_val}"
    );

    // 4. Impl method `o.inner.len_sq()` (line 20, char 51) — no `__impl_` leak + goto-def to geom.aoc line 5!
    let hover_m = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 51 }
        }),
    );
    let md_m = hover_m
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_m.contains("fn len_sq") && !md_m.contains("__impl_"),
        "impl method hover: {md_m}"
    );

    let def_m = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 51 }
        }),
    );
    assert_eq!(
        def_m.pointer("/result/uri").and_then(Value::as_str),
        Some(geom_uri.as_str())
    );
    assert_eq!(
        def_m
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(5)
    );

    // 5. Bitfield field `f.mode` (line 21, char 11) shows `: 3` and jumps to line 11
    let hover_bf = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 21, "character": 11 }
        }),
    );
    let md_bf = hover_bf
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_bf.contains("Flags.mode: u8 : 3"),
        "bitfield hover: {md_bf}"
    );
    let def_bf = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 21, "character": 11 }
        }),
    );
    assert_eq!(
        def_bf.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        def_bf
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(11)
    );

    // 6. Nested same-line struct literal `Outer { inner: Pt { x: 1, y: 2 }, tag: 9 }` (line 17)
    // `inner` at char 16 -> Outer.inner (line 6)
    let hover_lit_inner = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 16 }
        }),
    );
    let md_li = hover_lit_inner
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_li.contains("Outer.inner: Pt"),
        "struct lit `inner` hover: {md_li}"
    );
    let def_lit_inner = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 16 }
        }),
    );
    assert_eq!(
        def_lit_inner
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(6)
    );

    // `x` inside inner `Pt { x: 1, y: 2 }` at char 28 -> Pt.x (geom.aoc line 1)
    let hover_lit_x = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 28 }
        }),
    );
    let md_lx = hover_lit_x
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_lx.contains("Pt.x: Int"),
        "inner struct lit `x` hover: {md_lx}"
    );
    let def_lit_x = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 28 }
        }),
    );
    assert_eq!(
        def_lit_x.pointer("/result/uri").and_then(Value::as_str),
        Some(geom_uri.as_str())
    );
    assert_eq!(
        def_lit_x
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(1)
    );

    // `tag` at char 42 -> Outer.tag (line 7)
    let def_lit_tag = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 42 }
        }),
    );
    assert_eq!(
        def_lit_tag.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        def_lit_tag
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(7)
    );

    // 7. Hover on `self` inside `impl Pt` when geom.aoc is opened directly
    let geom_src = fs::read_to_string(&geom_path).unwrap();
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": geom_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": geom_src
            }
        }),
    );
    let g_diags = lsp.wait_diagnostics(&geom_uri);
    assert!(g_diags.is_empty(), "geom diags: {g_diags:?}");
    // Line 6: `        return self.x * self.x + self.y * self.y`, `self` at char 15
    let hover_self = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": geom_uri },
            "position": { "line": 6, "character": 16 }
        }),
    );
    let md_self = hover_self
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_self.contains("Pt"),
        "hover on `self` inside impl must resolve to Pt: {md_self}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s09_2_imported_type_aliases_vis_and_local_modules() {
    let tmp = TempDir::new("s09_2_aliases");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let types_path = tmp.path().join("src/types.aoc");
    fs::write(
        &types_path,
        concat!(
            "pub struct Vec2:\n",
            "    pub x: i64\n",
            "    pub y: i64\n",
            "\n",
            "pub type Coord = i64\n",
            "\n",
            "pub fn origin() -> Vec2:\n",
            "    return Vec2 { x: 0, y: 0 }\n",
        ),
    )
    .unwrap();

    let main_path = tmp.path().join("src/main.aoc");
    let main_src = concat!(
        "use vis\n",
        "use vis::{VisScene as Scene}\n",
        "use vis::VisScene as S2\n",
        "import ./types\n",
        "import ./types::{Vec2 as V2}\n",
        "import ./types.{Coord as C}\n",
        "\n",
        "fn draw(s: Scene, s2: S2, v: V2, c: C) -> V2:\n",
        "    s.step()\n",
        "    s2.step()\n",
        "    return Vec2_unused_guard(v, c)\n",
        "\n",
        "fn Vec2_unused_guard(v: V2, c: C) -> V2:\n",
        "    return V2 { x: v.x + c, y: v.y }\n",
        "\n",
        "fn main():\n",
        "    s: Scene = vis.scene(\"A\")\n",
        "    v: V2 = types::origin()\n",
        "    _ = draw(s, s, v, 1)\n",
    );
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let types_uri = path_to_uri(&types_path);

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
    assert!(diags.is_empty(), "expected clean diagnostics: {diags:?}");

    // 1. Hover & def on `Scene` in `s: Scene = vis.scene("A")` (line 16, char 8) — NOT stolen by `vis.scene(...)`!
    let h_scene = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 16, "character": 8 }
        }),
    );
    let md_scene = h_scene
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_scene.contains("VisScene") && md_scene.contains("Scene"),
        "hover on `Scene` alias: {md_scene}"
    );
    let d_scene = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 16, "character": 8 }
        }),
    );
    assert_eq!(
        d_scene.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        d_scene
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(1)
    );

    // 1b. Hover & def on `S2` (unbraced `use vis::VisScene as S2`, line 7 char 22)
    let h_s2 = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 22 }
        }),
    );
    let md_s2 = h_s2
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_s2.contains("VisScene") && md_s2.contains("S2"),
        "hover on `S2`: {md_s2}"
    );
    let d_s2 = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 22 }
        }),
    );
    assert_eq!(
        d_s2.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        d_s2.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(2)
    );

    // 2. Hover & def on `V2` in `v: V2 = types::origin()` (line 17, char 7) — NOT stolen by `types::origin()`!
    let h_v2 = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 7 }
        }),
    );
    let md_v2 = h_v2
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_v2.contains("struct Vec2"),
        "hover on `V2` alias: {md_v2}"
    );
    let d_v2 = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 7 }
        }),
    );
    assert_eq!(
        d_v2.pointer("/result/uri").and_then(Value::as_str),
        Some(types_uri.as_str())
    );
    assert_eq!(
        d_v2.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(0)
    );

    // 3. Hover & def on `C` (`import ./types.{Coord as C}`, line 7 char 36)
    let h_c = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 36 }
        }),
    );
    let md_c = h_c
        .pointer("/result/contents/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        md_c.contains("Coord") && md_c.contains("i64"),
        "hover on `C` alias: {md_c}"
    );
    let d_c = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 36 }
        }),
    );
    assert_eq!(
        d_c.pointer("/result/uri").and_then(Value::as_str),
        Some(types_uri.as_str())
    );
    assert_eq!(
        d_c.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s09_3_type_annotation_completion_user_types_and_aliases() {
    let tmp = TempDir::new("s09_3_type_comp");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("src/mod_t.aoc"),
        "pub struct RemoteStruct:\n    pub k: i64\n",
    )
    .unwrap();

    // Open COLD with an incomplete type annotation (parse error!) to verify recovery works cold!
    let main_path = tmp.path().join("src/main.aoc");
    let cold_src = concat!(
        "use vis::{VisScene as Scene}\n",
        "import ./mod_t::{RemoteStruct as RStruct}\n",
        "\n",
        "struct LocalStruct:\n",
        "    x: i64\n",
        "\n",
        "enum LocalEnum:\n",
        "    A\n",
        "\n",
        "union LocalUnion:\n",
        "    a: u32\n",
        "    b: f32\n",
        "\n",
        "bitfield LocalBits : u8:\n",
        "    flag: bool : 1\n",
        "\n",
        "type LocalAlias = i64\n",
        "\n",
        "fn take(p: \n",
    );
    fs::write(&main_path, cold_src).unwrap();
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
                "text": cold_src
            }
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    let comp = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 18, "character": 11 }
        }),
    );
    let labels: Vec<&str> = comp
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    for expected in [
        "LocalStruct",
        "LocalEnum",
        "LocalUnion",
        "LocalBits",
        "LocalAlias",
        "Scene",
        "RStruct",
        "i64",
        "bool",
        "List",
    ] {
        assert!(
            labels.contains(&expected),
            "expected `{expected}` in cold type-annotation completion: {labels:?}"
        );
    }
    // Should NOT dump value-only keywords like `while` or `return` inside type position
    assert!(
        !labels.contains(&"while"),
        "control-flow keyword `while` should not pollute type-annotation completion"
    );

    // Return-type position `fn make() -> ` and generic `List<`
    let ret_src = cold_src.replace("fn take(p: \n", "fn make() -> \n");
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": ret_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);
    let comp_ret = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 18, "character": 13 }
        }),
    );
    let ret_labels: Vec<&str> = comp_ret
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        ret_labels.contains(&"LocalStruct") && ret_labels.contains(&"Scene"),
        "ret: {ret_labels:?}"
    );

    // Struct literal value position `s = LocalStruct { x: ` must NOT switch to type-only completion (should offer local variable `my_val`)
    let lit_src = format!(
        "{}\nfn f():\n    my_val = 10\n    _ = LocalStruct {{ x: my_val }}\n",
        cold_src.replace("fn take(p: \n", "")
    );
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 3 },
            "contentChanges": [{ "text": lit_src }]
        }),
    );
    let clean = lsp.wait_diagnostics(&main_uri);
    assert!(clean.is_empty(), "lit_src should typecheck: {clean:?}");
    let comp_lit = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 21, "character": 27 }
        }),
    );
    let lit_labels: Vec<&str> = comp_lit
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|it| it.get("label").and_then(Value::as_str))
        .collect();
    assert!(
        lit_labels.contains(&"my_val"),
        "struct literal value completion should include local var `my_val`: {lit_labels:?}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s09_4_broken_buffer_goto_def_no_1_1_fallback_and_reexports() {
    let tmp = TempDir::new("s09_4_broken_def");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let inner_path = tmp.path().join("src/inner.aoc");
    fs::write(
        &inner_path,
        "pub fn deep_fn(x: i64) -> i64:\n    return x * 3\n",
    )
    .unwrap();

    let m_path = tmp.path().join("src/m.aoc");
    fs::write(
        &m_path,
        concat!(
            "pub import ./inner::{deep_fn}\n",
            "\n",
            "fn secret_priv() -> i64:\n",
            "    return 0\n",
            "\n",
            "pub fn real_fn() -> i64:\n",
            "    return 7\n",
        ),
    )
    .unwrap();

    // Buffer has an unrelated error (`broken_var`) AND tests `m::missing_sym`, `m::real_fn`, `m::deep_fn`, plus `import ./m::*` with local var!
    let main_path = tmp.path().join("src/main.aoc");
    let main_src = concat!(
        "import ./m\n",
        "import ./m::*\n",
        "\n",
        "fn main():\n",
        "    local_x = 123\n",
        "    _ = m::missing_sym()\n",
        "    _ = m::real_fn()\n",
        "    _ = m::deep_fn(local_x)\n",
        "    _ = unrelated_broken_var\n",
    );
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let m_uri = path_to_uri(&m_path);
    let inner_uri = path_to_uri(&inner_path);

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
    assert!(!diags.is_empty(), "expected errors in broken buffer");

    // 1. `m::missing_sym` MUST return null — NEVER jump to m.aoc:1:1!
    let def_missing = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 14 }
        }),
    );
    assert_eq!(
        def_missing.get("result"),
        Some(&Value::Null),
        "m::missing_sym must return null, not 1:1 fallback: {def_missing}"
    );

    // 2. `m::real_fn` resolves to m.aoc line 5 (`pub fn real_fn`) even with broken buffer!
    let def_real = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 6, "character": 14 }
        }),
    );
    assert_eq!(
        def_real.pointer("/result/uri").and_then(Value::as_str),
        Some(m_uri.as_str())
    );
    assert_eq!(
        def_real
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(5)
    );

    // 3. `m::deep_fn` follows `pub import ./inner::{deep_fn}` re-export to inner.aoc line 0!
    let def_reexport = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 14 }
        }),
    );
    assert_eq!(
        def_reexport.pointer("/result/uri").and_then(Value::as_str),
        Some(inner_uri.as_str())
    );
    assert_eq!(
        def_reexport
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(0)
    );

    // 4. `local_x` in `m::deep_fn(local_x)` MUST resolve to local line 4 (NOT hijacked by `import ./m::*` to m.aoc:1:1!)
    let def_local = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 7, "character": 22 }
        }),
    );
    assert_eq!(
        def_local.pointer("/result/uri").and_then(Value::as_str),
        Some(main_uri.as_str())
    );
    assert_eq!(
        def_local
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4)
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn stdio_s09_5_capabilities_document_symbols_and_folding_ranges() {
    let tmp = TempDir::new("s09_5_sym_fold");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let main_path = tmp.path().join("src/main.aoc");
    let core_src = concat!(
        "// Header line 1\n",
        "// Header line 2\n",
        "use vis\n",
        "use vis::{VisScene as Scene}\n",
        "\n",
        "const LIMIT: i64 = 10\n",
        "type Alias = i64\n",
        "\n",
        "struct Pt:\n",
        "    x: i64\n",
        "    y: i64\n",
        "\n",
        "impl Pt:\n",
        "    fn sum(self) -> i64:\n",
        "        return self.x + self.y\n",
        "\n",
        "enum Dir:\n",
        "    Up\n",
        "    Down\n",
        "\n",
        "fn main():\n",
        "    p = Pt {\n",
        "        x: 1,\n",
        "        y: 2\n",
        "    }\n",
        "    _ = vis.scene(\"s\")\n",
        "    print(p.sum() + LIMIT)\n",
    );
    fs::write(&main_path, core_src).unwrap();
    let main_uri = path_to_uri(&main_path);

    let mut lsp = LspHarness::spawn();
    let init = lsp.initialize(tmp.path());
    let caps = init.pointer("/result/capabilities").unwrap();
    assert_eq!(caps.get("documentSymbolProvider"), Some(&json!(true)));
    assert_eq!(caps.get("foldingRangeProvider"), Some(&json!(true)));
    // Deferred methods must NOT be falsely advertised
    assert!(caps.get("referencesProvider").is_none());
    assert!(caps.get("renameProvider").is_none());
    assert!(caps.get("signatureHelpProvider").is_none());

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": main_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": core_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&main_uri);
    assert!(diags.is_empty(), "core_src diags: {diags:?}");

    // 1. Document symbols for Core file
    let syms = lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": main_uri } }),
    );
    let sym_arr = syms.get("result").and_then(Value::as_array).unwrap();
    let top_names: Vec<&str> = sym_arr
        .iter()
        .filter_map(|s| s.get("name").and_then(Value::as_str))
        .collect();
    for expected in ["LIMIT", "Alias", "Pt", "impl Pt", "Dir", "main"] {
        assert!(
            top_names.contains(&expected),
            "missing symbol `{expected}` in {top_names:?}"
        );
    }
    let pt_sym = sym_arr
        .iter()
        .find(|s| s.get("name") == Some(&json!("Pt")))
        .unwrap();
    let pt_fields: Vec<&str> = pt_sym
        .get("children")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(pt_fields, vec!["x", "y"]);

    let impl_sym = sym_arr
        .iter()
        .find(|s| s.get("name") == Some(&json!("impl Pt")))
        .unwrap();
    let sum_sym = impl_sym
        .get("children")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .find(|c| c.get("name") == Some(&json!("sum")))
        .expect("impl Pt method `sum`");
    let sum_detail = sum_sym.get("detail").and_then(Value::as_str).unwrap_or("");
    assert!(
        sum_detail.contains("fn sum") && !sum_detail.contains("__impl_"),
        "impl method symbol detail: {sum_detail}"
    );

    // 2. Folding ranges for Core file: comment (0..1), imports (2..3), struct/impl/enum/fn, multiline `{ ... }` (21..24)
    let folds = lsp.request(
        "textDocument/foldingRange",
        json!({ "textDocument": { "uri": main_uri } }),
    );
    let fold_arr = folds.get("result").and_then(Value::as_array).unwrap();
    assert!(
        fold_arr
            .iter()
            .any(|f| f.get("startLine") == Some(&json!(0))
                && f.get("endLine") == Some(&json!(1))
                && f.get("kind") == Some(&json!("comment"))),
        "expected comment fold 0..1 in {fold_arr:?}"
    );
    assert!(
        fold_arr
            .iter()
            .any(|f| f.get("startLine") == Some(&json!(2))
                && f.get("endLine") == Some(&json!(3))
                && f.get("kind") == Some(&json!("imports"))),
        "expected imports fold 2..3 in {fold_arr:?}"
    );
    assert!(
        fold_arr
            .iter()
            .any(|f| f.get("startLine") == Some(&json!(8)) && f.get("endLine") == Some(&json!(10))),
        "expected struct Pt fold 8..10 in {fold_arr:?}"
    );
    assert!(
        fold_arr.iter().any(|f| f.get("startLine") == Some(&json!(21))
            && f.get("endLine") == Some(&json!(24))),
        "expected multiline brace fold 21..24 in {fold_arr:?}"
    );

    // 3. Document symbols & folding ranges for standalone AoC file (separate workspace without core aoclang.toml)
    let aoc_tmp = TempDir::new("s09_5_aoc");
    let aoc_path = aoc_tmp.path().join("day.aoc");
    let aoc_src = concat!(
        "const:\n",
        "    N = 5\n",
        "common:\n",
        "    fn helper(x):\n",
        "        return x + N\n",
        "part1:\n",
        "    print(helper(1))\n",
    );
    fs::write(&aoc_path, aoc_src).unwrap();
    let aoc_uri = path_to_uri(&aoc_path);
    let mut aoc_lsp = LspHarness::spawn();
    aoc_lsp.initialize(aoc_tmp.path());
    aoc_lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": aoc_uri,
                "languageId": "aoclang",
                "version": 1,
                "text": aoc_src
            }
        }),
    );
    let aoc_diags = aoc_lsp.wait_diagnostics(&aoc_uri);
    assert!(aoc_diags.is_empty(), "aoc_src diags: {aoc_diags:?}");
    let aoc_syms = aoc_lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": aoc_uri } }),
    );
    let aoc_arr = aoc_syms.get("result").and_then(Value::as_array).unwrap();
    let sec_names: Vec<&str> = aoc_arr
        .iter()
        .filter_map(|s| s.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(sec_names, vec!["const", "common", "part1"]);
    let common_children: Vec<&str> = aoc_arr[1]
        .get("children")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(common_children, vec!["helper"]);
    assert_eq!(aoc_lsp.shutdown_and_exit(), 0);

    // 4. Document symbols & folding ranges inside `.rs` macro block
    let rs_path = tmp.path().join("blocks.rs");
    let rs_src = concat!(
        "program! { demo {\n",
        "    fn greet() -> i64:\n",
        "        return 1\n",
        "} }\n",
    );
    fs::write(&rs_path, rs_src).unwrap();
    let rs_uri = path_to_uri(&rs_path);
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
    let _ = lsp.wait_diagnostics(&rs_uri);
    let rs_syms = lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": rs_uri } }),
    );
    let rs_arr = rs_syms.get("result").and_then(Value::as_array).unwrap();
    assert_eq!(rs_arr.len(), 1);
    assert_eq!(rs_arr[0].get("name"), Some(&json!("demo")));
    let rs_children = rs_arr[0].get("children").and_then(Value::as_array).unwrap();
    assert_eq!(rs_children[0].get("name"), Some(&json!("greet")));
    assert_eq!(
        rs_children[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(1)
    );
    let rs_folds = lsp.request(
        "textDocument/foldingRange",
        json!({ "textDocument": { "uri": rs_uri } }),
    );
    let rs_fold_arr = rs_folds.get("result").and_then(Value::as_array).unwrap();
    assert!(!rs_fold_arr.is_empty(), "expected folds in .rs macro block");

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn regression_m4_protocol_shutdown_notifications_and_u32_bounds() {
    // #194: notifications must not receive responses, and requests after shutdown must return -32600.
    let tmp = TempDir::new("m4_194_128");
    let main_path = tmp.path().join("day.aoc");
    let main_src = "part1:\n    x = 1\n    print(x)\n";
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

    // #128: u32::MAX positions must not panic
    let hover_oob = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": u32::MAX, "character": 0 }
        }),
    );
    assert_eq!(hover_oob.get("result"), Some(&Value::Null));

    let comp_oob = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": u32::MAX, "character": u32::MAX }
        }),
    );
    assert_eq!(comp_oob.get("result"), Some(&json!([])));

    let def_oob = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": u32::MAX, "character": 0 }
        }),
    );
    assert_eq!(def_oob.get("result"), Some(&Value::Null));

    // #194: Send hover as a notification (no `id`), followed by a real request (with `id`).
    // If the server sent a response with `"id": null` for the notification, the next read_message would see it.
    lsp.notify(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 1, "character": 4 }
        }),
    );
    let hover_real = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 1, "character": 4 }
        }),
    );
    assert!(hover_real.get("result").is_some());

    // Shutdown and send a request after shutdown -> expect -32600
    let shut_id = lsp.next_id;
    let shut = lsp.request("shutdown", json!(null));
    assert_eq!(shut.get("id").and_then(Value::as_i64), Some(shut_id));
    assert!(shut.get("result").is_some());

    let post_shut = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 1, "character": 4 }
        }),
    );
    assert_eq!(
        post_shut.pointer("/error/code").and_then(Value::as_i64),
        Some(-32600),
        "expected -32600 after shutdown: {post_shut}"
    );

    lsp.notify("exit", json!(null));
    let status = lsp.child.wait().unwrap();
    assert_eq!(status.code(), Some(0));
}

#[test]
fn regression_m4_dot_receiver_bang_try_tuple_and_type_context() {
    // #59, #130, #137, #190, #193
    let tmp = TempDir::new("m4_dot_recv");
    let path = tmp.path().join("day.aoc");
    let valid_src = concat!(
        "common:\n",
        "    fn foo(a: str, b: int) -> str:\n",
        "        return a\n",
        "part1:\n",
        "    arr = [\"hello\"]\n",
        "    xs = [\"a\", \"b\"]\n",
        "    x = 1\n",
        "    if x!=0:\n",
        "        pass\n",
        "    opt: str? = \"hi\"\n",
        "    t = (10, \"hi\")\n",
        "    s = '{'\n",
        "    // line 12\n",
        "    print(arr[0], xs, opt, t, s, foo(\"a\", 1))\n",
    );
    fs::write(&path, valid_src).unwrap();
    let uri = path_to_uri(&path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": uri,
                "languageId": "aoclang",
                "version": 1,
                "text": valid_src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&uri);
    assert!(diags.is_empty(), "valid_src diags: {diags:?}");

    // #130: hover and definition on `x` in `x!=0`
    let hover_x = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 7, "character": 7 }
        }),
    );
    assert!(
        hover_x
            .pointer("/result/contents/value")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains("Int")),
        "hover on x in x!=0 failed: {hover_x}"
    );
    let def_x = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 7, "character": 7 }
        }),
    );
    assert_eq!(
        def_x
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(6),
        "def on x in x!=0 failed: {def_x}"
    );

    // Now edit one incomplete line at a time (using prev_good snapshot / try_analyze_without_trailing_dot)
    let base_lines = concat!(
        "common:\n",
        "    fn foo(a: str, b: int) -> str:\n",
        "        return a\n",
        "part1:\n",
        "    arr = [\"hello\"]\n",
        "    xs = [\"a\", \"b\"]\n",
        "    x = 1\n",
        "    if x!=0:\n",
        "        pass\n",
        "    opt: str? = \"hi\"\n",
        "    t = (10, \"hi\")\n",
        "    s = '{'\n",
        "    // line 12\n",
    );
    let mut ver = 2;
    let mut set_line13 = |lsp: &mut LspHarness, line13: &str| {
        let text = format!("{base_lines}{line13}\n");
        lsp.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": ver },
                "contentChanges": [{ "text": text }]
            }),
        );
        ver += 1;
        let _ = lsp.wait_diagnostics(&uri);
    };
    let labels = |resp: &Value| -> Vec<String> {
        resp.get("result")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(|c| c.get("label").and_then(Value::as_str).map(str::to_string))
            .collect()
    };

    // #59: arr[0]. -> Str methods (lines), not Int methods (chr)
    set_line13(&mut lsp, "    arr[0].");
    let comp_arr = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 11 }
        }),
    );
    let arr_labels = labels(&comp_arr);
    assert!(
        arr_labels.contains(&"lines".to_string()),
        "arr[0]. missing Str methods: {arr_labels:?}"
    );
    assert!(
        !arr_labels.contains(&"chr".to_string()),
        "arr[0]. leaked Int methods: {arr_labels:?}"
    );

    // #59: xs.map(y => len(y)). -> List<Int> methods (append), not Str methods (lines)
    set_line13(&mut lsp, "    xs.map(y => len(y)).");
    let comp_map = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 24 }
        }),
    );
    let map_labels = labels(&comp_map);
    assert!(
        map_labels.contains(&"append".to_string()),
        "xs.map(...). missing List methods: {map_labels:?}"
    );
    assert!(
        !map_labels.contains(&"lines".to_string()),
        "xs.map(...). leaked inner Str methods: {map_labels:?}"
    );

    // #59: foo("hi", 1). -> Str methods (lines), not Int methods (chr)
    set_line13(&mut lsp, "    foo(\"hi\", 1).");
    let comp_foo = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 17 }
        }),
    );
    let foo_labels = labels(&comp_foo);
    assert!(
        foo_labels.contains(&"lines".to_string()),
        "foo(\"hi\", 1). missing Str methods: {foo_labels:?}"
    );
    assert!(
        !foo_labels.contains(&"chr".to_string()),
        "foo(\"hi\", 1). leaked Int methods: {foo_labels:?}"
    );

    // #130: opt!. -> Str methods
    set_line13(&mut lsp, "    opt!.");
    let comp_bang = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 9 }
        }),
    );
    let bang_labels = labels(&comp_bang);
    assert!(
        bang_labels.contains(&"lines".to_string()),
        "opt!. missing Str methods: {bang_labels:?}"
    );

    // #190: t. on tuple must NOT suggest `.0` or `.1`
    set_line13(&mut lsp, "    t.");
    let comp_tup = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 6 }
        }),
    );
    let tup_labels = labels(&comp_tup);
    assert!(
        !tup_labels.contains(&"0".to_string()) && !tup_labels.contains(&"1".to_string()),
        "tuple dot completion must not propose .0/.1: {tup_labels:?}"
    );

    // #193: print(arr[0: must NOT trigger type annotation completion
    set_line13(&mut lsp, "    print(arr[0:");
    let comp_slice = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 16 }
        }),
    );
    let slice_labels = labels(&comp_slice);
    assert!(
        !slice_labels.contains(&"i8".to_string()) && slice_labels.contains(&"arr".to_string()),
        "slice colon falsely treated as type annotation: {slice_labels:?}"
    );

    // #137: `s = '{'` must NOT disable type annotation completion on following line
    set_line13(&mut lsp, "    ann: i");
    let comp_type = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 13, "character": 10 }
        }),
    );
    let type_labels = labels(&comp_type);
    assert!(
        type_labels.contains(&"i64".to_string()) && type_labels.contains(&"int".to_string()),
        "type completion broke after single-quoted '{{': {type_labels:?}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn regression_m4_scopes_locals_do_blocks_elif_and_folding() {
    // #60, #131, #137 (folding), #191, #192
    let tmp = TempDir::new("m4_scopes");
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"main.aoc\"\n",
    )
    .unwrap();
    let main_path = tmp.path().join("main.aoc");
    let src = concat!(
        "const A = \"hello\"\n",
        "const B = 42\n",
        "struct S:\n",
        "    v: i64\n",
        "impl S:\n",
        "    fn parse(self, pat: str) -> i64:\n",
        "        return self.v\n",
        "fn val() -> i64:\n",
        "    return 1\n",
        "fn shadow_test(opt: i64?):\n",
        "    val = 42\n",
        "    print(val)\n",
        "    if true:\n",
        "        let z = 1\n",
        "    z = 2\n",
        "    print(z)\n",
        "    if false:\n",
        "        pass\n",
        "    elif y = opt:\n",
        "        print(y)\n",
        "    arr = [S { v: 7 }]\n",
        "    s = S { v: 3 }\n",
        "    _ = s.parse(\"{arr[0].v}\")\n",
        "fn calc(a: i64) -> i64:\n",
        "    return do {\n",
        "        let inner_v = a + 1\n",
        "        inner_v * 2\n",
        "    }\n",
        "test \"t1\":\n",
        "    k = 1\n",
        "test \"t2\":\n",
        "    k = 2\n",
        "    print(k)\n",
        "fn fold_quote():\n",
        "    a = '{'\n",
        "    b = '}'\n",
        "    if a == '//':\n",
        "        pass\n",
    );
    fs::write(&main_path, src).unwrap();
    let uri = path_to_uri(&main_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": uri,
                "languageId": "aoclang",
                "version": 1,
                "text": src
            }
        }),
    );
    let diags = lsp.wait_diagnostics(&uri);
    assert!(diags.is_empty(), "unexpected diags: {diags:?}");

    let def_line = |lsp: &mut LspHarness, line: u32, ch: u32| -> Option<u64> {
        let resp = lsp.request(
            "textDocument/definition",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": ch }
            }),
        );
        resp.pointer("/result/range/start/line")
            .and_then(Value::as_u64)
    };

    // #60: local `val = 42` wins over `fn val()`
    assert_eq!(def_line(&mut lsp, 11, 10), Some(10));
    // #60: closed `if` block `z = 1` does not shadow `z = 2`
    assert_eq!(def_line(&mut lsp, 15, 10), Some(14));
    // #60: `elif y = opt:` resolves to line 18 (elif), not line 16 (if)
    assert_eq!(def_line(&mut lsp, 19, 14), Some(18));
    // #60: `test "t1"` `k` does not leak into `test "t2"` `k`
    assert_eq!(def_line(&mut lsp, 32, 10), Some(31));

    // #191: hover & definition on `v` inside `s.parse("{arr[0].v}")`
    let hover_tpl = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 22, "character": 25 }
        }),
    );
    assert!(
        hover_tpl
            .pointer("/result/contents/value")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains("S.v: Int")),
        "TemplateArg hover failed: {hover_tpl}"
    );
    assert_eq!(def_line(&mut lsp, 22, 25), Some(3));

    // #131: documentSymbol `calc` must span through closing `}` on line 27
    let syms = lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": uri } }),
    );
    let sym_arr = syms.get("result").and_then(Value::as_array).unwrap();
    let calc_sym = sym_arr
        .iter()
        .find(|s| s.get("name") == Some(&json!("calc")))
        .unwrap();
    assert_eq!(
        calc_sym.pointer("/range/end/line").and_then(Value::as_u64),
        Some(26),
        "calc range end_line truncated: {calc_sym}"
    );

    // #131: completion inside `do { ... }` sees `inner_v`
    let comp_do = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 26, "character": 10 }
        }),
    );
    let has_inner_v = comp_do
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .any(|c| c.get("label") == Some(&json!("inner_v")));
    assert!(has_inner_v, "completion inside do block missing inner_v");

    // #137: foldingRange ignores `'{'` / `'}'` and `'//'`
    let folds = lsp.request(
        "textDocument/foldingRange",
        json!({ "textDocument": { "uri": uri } }),
    );
    let fold_arr = folds.get("result").and_then(Value::as_array).unwrap();
    assert!(
        !fold_arr
            .iter()
            .any(|f| f.get("startLine") == Some(&json!(34)) && f.get("endLine") == Some(&json!(35))),
        "false brace fold for single-quoted '{{'/'}}': {fold_arr:?}"
    );
    assert!(
        fold_arr
            .iter()
            .any(|f| f.get("startLine") == Some(&json!(36)) && f.get("endLine") == Some(&json!(37))),
        "missing fold for `if a == '//':`: {fold_arr:?}"
    );

    // #192: swap `const A` and `const B` and introduce a type error; `documentSymbol` must NOT attach stale A/B types
    let broken_src = src.replace(
        "const A = \"hello\"\nconst B = 42\n",
        "const B = 42\nconst A = \"hello\"\n",
    ) + "\nfn broken():\n    let bad: i64 = \"err\"\n";
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": uri, "version": 2 },
            "contentChanges": [{ "text": broken_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&uri);
    let syms_broken = lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": uri } }),
    );
    let broken_arr = syms_broken.get("result").and_then(Value::as_array).unwrap();
    let sym_b = broken_arr
        .iter()
        .find(|s| s.get("name") == Some(&json!("B")))
        .unwrap();
    let sym_a = broken_arr
        .iter()
        .find(|s| s.get("name") == Some(&json!("A")))
        .unwrap();
    assert_ne!(
        sym_b.get("detail"),
        Some(&json!("Str")),
        "stale expr_types leaked onto B: {sym_b}"
    );
    assert_ne!(
        sym_a.get("detail"),
        Some(&json!("i64")),
        "stale expr_types leaked onto A: {sym_a}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn regression_m4_aoc_part_isolation_and_overlay_and_allowed_roots() {
    // #60 (part1 vs part2), #129 (overlay + ghost buffer + broken root), #132 (allowed_roots in module helpers)
    let outer = TempDir::new("m4_outer");
    let proj = outer.path().join("proj");
    fs::create_dir_all(&proj).unwrap();

    // Outside file for #132
    fs::write(
        outer.path().join("secret.aoc"),
        "pub struct Sec:\n    pub val: i64\n\npub fn secret_fn() -> i64:\n    return 99\n",
    )
    .unwrap();

    // #60: part1 vs part2 isolation in AoC file
    let day_path = proj.join("day.aoc");
    let day_src = "part1:\n    x = 1\n    print(x)\npart2:\n    x = 2\n    print(x)\n";
    fs::write(&day_path, day_src).unwrap();
    let day_uri = path_to_uri(&day_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(&proj);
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
    let _ = lsp.wait_diagnostics(&day_uri);
    let def_p2 = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": day_uri },
            "position": { "line": 5, "character": 10 }
        }),
    );
    assert_eq!(
        def_p2
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4),
        "part2 leaked to part1: {def_p2}"
    );
    assert_eq!(lsp.shutdown_and_exit(), 0);

    // #129 + #132 in Core project
    fs::write(
        proj.join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"main.aoc\"\n",
    )
    .unwrap();
    let util_path = proj.join("util.aoc");
    fs::write(&util_path, "pub fn helper() -> i64:\n    return 1\n").unwrap();
    let ghost_path = proj.join("ghost.aoc"); // NOT written to disk!
    let main_path = proj.join("main.aoc");
    let main_src = concat!(
        "import ./util\n",
        "import ./ghost\n",
        "import ../secret\n",
        "fn main():\n",
        "    _ = util::helper()\n",
        "    _ = ghost::gfn()\n",
        "    _ = secret::secret_fn()\n",
    );
    fs::write(&main_path, main_src).unwrap();

    let util_uri = path_to_uri(&util_path);
    let ghost_uri = path_to_uri(&ghost_path);
    let main_uri = path_to_uri(&main_path);

    let mut lsp2 = LspHarness::spawn();
    lsp2.initialize(&proj);
    let util_mem = "\n\n\npub fn helper() -> i64:\n    return 7\n";
    let ghost_mem = "pub fn gfn() -> i64:\n    return 42\n";
    lsp2.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": { "uri": util_uri, "languageId": "aoclang", "version": 1, "text": util_mem }
        }),
    );
    let _ = lsp2.wait_diagnostics(&util_uri);
    lsp2.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": { "uri": ghost_uri, "languageId": "aoclang", "version": 1, "text": ghost_mem }
        }),
    );
    let _ = lsp2.wait_diagnostics(&ghost_uri);
    lsp2.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": { "uri": main_uri, "languageId": "aoclang", "version": 1, "text": main_src }
        }),
    );
    let _ = lsp2.wait_diagnostics(&main_uri);

    // #129: util::helper() definition uses unsaved buffer (line 3, col 7..13)
    let def_util = lsp2.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 4, "character": 14 }
        }),
    );
    assert_eq!(
        def_util
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(3),
        "util::helper did not use overlay: {def_util}"
    );
    assert_eq!(
        def_util
            .pointer("/result/range/end/character")
            .and_then(Value::as_u64),
        Some(13),
        "util::helper end_col read stale disk file: {def_util}"
    );

    // #129: ghost::gfn() resolves to unsaved ghost.aoc even though it does not exist on disk
    let def_ghost = lsp2.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 5, "character": 15 }
        }),
    );
    assert_eq!(
        def_ghost.pointer("/result/uri").and_then(Value::as_str),
        Some(ghost_uri.as_str()),
        "ghost::gfn failed for unsaved buffer: {def_ghost}"
    );
    assert_eq!(
        def_ghost
            .pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(0)
    );

    // #132: secret::secret_fn() MUST return null (must not escape allowed_roots)
    let def_secret = lsp2.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 6, "character": 16 }
        }),
    );
    assert_eq!(
        def_secret.get("result"),
        Some(&Value::Null),
        "secret::secret_fn escaped allowed_roots: {def_secret}"
    );

    // #129: broken root type-annotation completion sees unsaved `pub struct MemOnly` in util.aoc
    let util_mem_struct = "pub struct MemOnly:\n    x: i64\n";
    lsp2.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": util_uri, "version": 2 },
            "contentChanges": [{ "text": util_mem_struct }]
        }),
    );
    let _ = lsp2.wait_diagnostics(&util_uri);
    let broken_main = "import ./util::{MemOnly}\nfn main():\n    let x: Mem\n";
    lsp2.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": broken_main }]
        }),
    );
    let _ = lsp2.wait_diagnostics(&main_uri);
    let comp_mem = lsp2.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 2, "character": 14 }
        }),
    );
    let has_mem_only = comp_mem
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .any(|c| c.get("label") == Some(&json!("MemOnly")));
    assert!(
        has_mem_only,
        "type completion with broken root missed unsaved MemOnly: {comp_mem}"
    );

    assert_eq!(lsp2.shutdown_and_exit(), 0);
}

#[test]
fn regression_m4_modules_visibility_enum_struct_pats_and_std_aoc() {
    // #136, #138, #139
    let tmp = TempDir::new("m4_mod_vis");
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"core\"\nentry = \"main.aoc\"\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("m1.aoc"),
        concat!(
            "pub struct Point:\n",
            "    pub x: i64\n",
            "impl Point:\n",
            "    pub fn new1(x: i64) -> Point:\n",
            "        return Point { x: x }\n",
            "    fn secret_helper(self) -> i64:\n",
            "        return self.x\n",
            "    pub fn pub_get(self) -> i64:\n",
            "        return self.x\n",
            "pub enum Color:\n",
            "    Red\n",
        ),
    )
    .unwrap();
    fs::write(
        tmp.path().join("m2.aoc"),
        concat!(
            "pub struct Point:\n",
            "    pub px: i64\n",
            "impl Point:\n",
            "    pub fn new2(px: i64) -> Point:\n",
            "        return Point { px: px }\n",
            "pub enum Color:\n",
            "    Blue\n",
        ),
    )
    .unwrap();

    let main_path = tmp.path().join("main.aoc");
    let main_src = concat!(
        "import ./m1::{Point, Color}\n",
        "import ./m2\n",
        "import std::aoc::manhattan\n",
        "enum Msg:\n",
        "    Move { dx: i64, dy: i64 }\n",
        "fn demo(p: Point, msg: Msg, pt: m2::Point):\n",
        "    _ = manhattan((0, 0), (3, 4))\n",
        "    _ = std::aoc::manhattan((0, 0), (1, 2))\n",
        "    _ = m2::Point::new2(1)\n",
        "    match msg:\n",
        "        case Msg::Move { dx: a, dy: b }:\n",
        "            pass\n",
        "    let r = do {\n",
        "        match pt:\n",
        "            case m2::Point { px: w }:\n",
        "                w\n",
        "    }\n",
        "    _ = r\n",
    );
    fs::write(&main_path, main_src).unwrap();
    let main_uri = path_to_uri(&main_path);
    let m2_uri = path_to_uri(&tmp.path().join("m2.aoc"));

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": { "uri": main_uri, "languageId": "aoclang", "version": 1, "text": main_src }
        }),
    );
    let diags = lsp.wait_diagnostics(&main_uri);
    assert!(diags.is_empty(), "unexpected main_src diags: {diags:?}");

    // #136: hover on `manhattan` in `import std::aoc::manhattan` and call and `std::aoc::manhattan`
    for (line, ch) in [(2usize, 18usize), (6, 10), (7, 20)] {
        let h = lsp.request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": main_uri },
                "position": { "line": line, "character": ch }
            }),
        );
        assert!(
            h.pointer("/result/contents/value")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("manhattan")),
            "expected std::aoc::manhattan hover at {line}:{ch}: {h}"
        );
    }

    // #138: 3-segment `m2::Point::new2` hover & definition
    let h_3seg = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 8, "character": 20 }
        }),
    );
    assert!(
        h_3seg
            .pointer("/result/contents/value")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains("new2")),
        "3-segment m2::Point::new2 hover failed: {h_3seg}"
    );
    let d_3seg = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 8, "character": 20 }
        }),
    );
    assert_eq!(
        d_3seg.pointer("/result/uri").and_then(Value::as_str),
        Some(m2_uri.as_str()),
        "3-segment def failed: {d_3seg}"
    );

    // #139: `case Msg::Move { dx: a, dy: b }:` hover & definition on `dx`
    let h_dx = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 10, "character": 25 }
        }),
    );
    assert!(
        h_dx.pointer("/result/contents/value")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains("Msg::Move.dx: Int")),
        "enum variant struct pattern hover failed: {h_dx}"
    );
    let d_dx = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 10, "character": 25 }
        }),
    );
    assert_eq!(
        d_dx.pointer("/result/range/start/line")
            .and_then(Value::as_u64),
        Some(4),
        "enum variant struct pattern def failed: {d_dx}"
    );

    // #139: `let r = do { match pt: case m2::Point { px: w }: w }` hover & def on `px`
    let h_px = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 14, "character": 30 }
        }),
    );
    assert!(
        h_px.pointer("/result/contents/value")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains("Point.px: Int")),
        "match inside do block struct pattern hover failed: {h_px}"
    );
    let d_px = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 14, "character": 30 }
        }),
    );
    assert_eq!(
        d_px.pointer("/result/uri").and_then(Value::as_str),
        Some(m2_uri.as_str()),
        "match inside do block struct pattern def failed: {d_px}"
    );

    // Now edit to test incomplete completions & negative scoping cases
    let edit_src = concat!(
        "import ./m1::{Point, Color}\n",
        "import ./m2\n",
        "import std::aoc::manhattan\n",
        "enum Msg:\n",
        "    Move { dx: i64, dy: i64 }\n",
        "fn demo(p: Point, msg: Msg, pt: m2::Point):\n",
        "    _ = manhattan((0, 0), (3, 4))\n",
        "    _ = std::aoc::manhattan((0, 0), (1, 2))\n",
        "    _ = m2::Point::new2(1)\n",
        "    match msg:\n",
        "        case Msg::Move { dx: a, dy: b }:\n",
        "            pass\n",
        "    let r = do {\n",
        "        match pt:\n",
        "            case m2::Point { px: w }:\n",
        "                w\n",
        "    }\n",
        "    p.\n",
        "    Point::\n",
        "    Color::Blue\n",
        "    foo2::print(1)\n",
    );
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main_uri, "version": 2 },
            "contentChanges": [{ "text": edit_src }]
        }),
    );
    let _ = lsp.wait_diagnostics(&main_uri);

    // #136: `foo2::print(1)` MUST NOT show global `print` hover
    let h_qual_print = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 20, "character": 11 }
        }),
    );
    assert_eq!(
        h_qual_print.get("result"),
        Some(&Value::Null),
        "qualified foo2::print falsely got global print hover: {h_qual_print}"
    );

    // #138: `p.` must NOT expose `secret_helper`, only `pub_get` & `x`
    let comp_p = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 17, "character": 6 }
        }),
    );
    let p_labels: Vec<String> = comp_p
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|c| c.get("label").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert!(p_labels.contains(&"pub_get".to_string()));
    assert!(
        !p_labels.contains(&"secret_helper".to_string()),
        "private impl method leaked in dot completion: {p_labels:?}"
    );

    // #138: `Point::` must only show m1::Point (`new1`), NOT `new2` or `secret_helper`
    let comp_pt = lsp.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 18, "character": 11 }
        }),
    );
    let pt_labels: Vec<String> = comp_pt
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|c| c.get("label").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert!(pt_labels.contains(&"new1".to_string()));
    assert!(
        !pt_labels.contains(&"new2".to_string())
            && !pt_labels.contains(&"secret_helper".to_string()),
        "Point:: merged other module or private method: {pt_labels:?}"
    );

    // #138: `Color::Blue` must return null (since `Color` in scope is `m1::Color`, not `m2::Color`)
    let h_blue = lsp.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 19, "character": 12 }
        }),
    );
    assert_eq!(
        h_blue.get("result"),
        Some(&Value::Null),
        "Color::Blue leaked from m2: {h_blue}"
    );
    let d_blue = lsp.request(
        "textDocument/definition",
        json!({
            "textDocument": { "uri": main_uri },
            "position": { "line": 19, "character": 12 }
        }),
    );
    assert_eq!(
        d_blue.get("result"),
        Some(&Value::Null),
        "Color::Blue def leaked from m2: {d_blue}"
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
}

#[test]
fn regression_m4_rust_blocks_project_isolation_and_symlink_loop_and_foreign_enum() {
    // #133, #134, #135, #138 (ForeignRust enum hover), #195
    let tmp = TempDir::new("m4_rs_proj");
    fs::write(
        tmp.path().join("aoclang.toml"),
        "lang_edition = \"1\"\nprofile = \"no_std\"\nalloc = false\n[codegen]\nfpu_forbid = true\n",
    )
    .unwrap();
    let rs_path = tmp.path().join("main.rs");
    let rs_src = concat!(
        "fn helper() {\n",
        "    let _pair = ('\\x41', '\"');\n",
        "}\n",
        "aoc! { day01 \"part1:\\n    x = 1\\n    print(x)\" }\n",
        "program! { p {\n",
        "fn main():\n",
        "    let b = Bytes::new()\n",
        "    let f = 1.5\n",
        "    print(b.len(), f)\n",
        "} }\n",
    );
    fs::write(&rs_path, rs_src).unwrap();
    let rs_uri = path_to_uri(&rs_path);

    let mut lsp = LspHarness::spawn();
    lsp.initialize(tmp.path());
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": { "uri": rs_uri, "languageId": "rust", "version": 1, "text": rs_src }
        }),
    );
    let diags = lsp.wait_diagnostics(&rs_uri);
    // #135: `program!` must NOT fail with no_std/alloc=false/fpu_forbid from aoclang.toml
    assert!(
        diags.iter().all(|d| d["severity"] != 1),
        "program! leaked no_std/fpu_forbid from aoclang.toml: {diags:?}"
    );

    // #134 + #195: documentSymbol finds both `day01` (from `"..."` string body) and `p`
    let syms = lsp.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": rs_uri } }),
    );
    let names: Vec<String> = syms
        .get("result")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert_eq!(names, vec!["day01", "p"]);

    assert_eq!(lsp.shutdown_and_exit(), 0);

    // #138: ForeignRust enum hover_member
    {
        let meta = aoclang_rustmeta::RustCrateMeta {
            crate_name: "mycrate".to_string(),
            enums: vec![aoclang_rustmeta::RustEnumMeta {
                name: "MyRustEnum".to_string(),
                path: "mycrate::MyRustEnum".to_string(),
                is_copy: true,
                is_send_sync: true,
                variants: vec![aoclang_rustmeta::RustVariantMeta {
                    name: "A".to_string(),
                    fields: Vec::new(),
                }],
                methods: vec![aoclang_rustmeta::RustFnMeta {
                    name: "val".to_string(),
                    path: "mycrate::MyRustEnum::val".to_string(),
                    params: vec![aoclang_rustmeta::RustParamMeta {
                        name: "self".to_string(),
                        ty: "&self".to_string(),
                        is_self: true,
                        ..Default::default()
                    }],
                    ret: "i64".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut opts = aoclang_core::CompileOptions::core_default();
        opts.extern_crates
            .push(aoclang_lsp::project::to_extern_crate_meta(&meta));
        let mut rust_crates = std::collections::BTreeMap::new();
        rust_crates.insert("mycrate".to_string(), (meta, None));
        let ua = aoclang_lsp::analysis::analyze_unit(
            "import rust::mycrate::MyRustEnum\nfn use_e(e: MyRustEnum) -> MyRustEnum:\n    return e.val()\n",
            opts,
            None,
            rust_crates,
            None,
        );
        assert!(ua.diagnostics.is_empty(), "diags: {:?}", ua.diagnostics);
        let h = ua
            .hover_at(3, 14)
            .expect("hover on ForeignRust enum method");
        assert!(h.markdown.contains("val"), "{}", h.markdown);
    }

    // #133: symlink loop & target/ exclusion in search_rust_symbol_in_dir
    #[cfg(unix)]
    {
        let crate_dir = tmp.path().join("loopcrate");
        fs::create_dir_all(crate_dir.join("target")).unwrap();
        fs::write(crate_dir.join("other.rs"), "pub fn real_sym() {}\n").unwrap();
        fs::write(
            crate_dir.join("target/gen.rs"),
            "pub fn secret_target_sym() {}\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(".", crate_dir.join("a")).unwrap();
        std::os::unix::fs::symlink(".", crate_dir.join("b")).unwrap();

        let mut rust_crates = std::collections::BTreeMap::new();
        let meta = aoclang_rustmeta::RustCrateMeta {
            crate_name: "loopcrate".to_string(),
            ..Default::default()
        };
        rust_crates.insert("loopcrate".to_string(), (meta, Some(crate_dir.clone())));
        let ua = aoclang_lsp::analysis::analyze_unit(
            "import rust::loopcrate::missing_sym\nfn main():\n    pass\n",
            aoclang_core::CompileOptions::core_default(),
            None,
            rust_crates,
            None,
        );
        assert!(ua.definition_at(1, 27).is_none());

        let mut rust_crates2 = std::collections::BTreeMap::new();
        let meta2 = aoclang_rustmeta::RustCrateMeta {
            crate_name: "loopcrate".to_string(),
            ..Default::default()
        };
        rust_crates2.insert("loopcrate".to_string(), (meta2, Some(crate_dir)));
        let ua2 = aoclang_lsp::analysis::analyze_unit(
            "import rust::loopcrate::secret_target_sym\nfn main():\n    pass\n",
            aoclang_core::CompileOptions::core_default(),
            None,
            rust_crates2,
            None,
        );
        assert!(
            ua2.definition_at(1, 27).is_none(),
            "search_rust_symbol_in_dir must skip target/"
        );
    }
}
