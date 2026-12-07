use aoclang_core::meta::{AocMeta, ModuleEffects};
use aoclang_core::{
    CompileOptions, CompileProfile, EntryMode, TargetSpec, compile_with_options,
    compile_with_options_and_entry,
};

#[test]
fn sys_zero_copy_byte_slice_and_bytes_from_static_codegen() {
    let src = r#"
fn head_byte(buf: &[u8]) -> u8:
    if len(buf) == 0:
        z: u8 = 0
        return z
    return buf[0]

fn sum_window(buf: &[u8]) -> i64:
    sub: &[u8] = buf[1:3]
    total: i64 = 0
    for idx in range(len(sub)):
        total += sub[idx] as i64
    return total

fn main():
    s = "hello"
    bytes: &[u8] = s.as_bytes()
    owned = Bytes::from_static("AB")
    h = head_byte(bytes)
    w = sum_window(bytes)
    print(h, w, len(owned))
"#;
    let opts = CompileOptions::core_default();
    let artifact = compile_with_options("sys_bytes", src, &opts).expect("zero-copy bytes compile");
    assert!(
        artifact.rust_code.contains("buf: &[u8]"),
        "expected &[u8] signature:\n{}",
        artifact.rust_code
    );
    assert!(
        artifact.rust_code.contains(".as_bytes()"),
        "expected .as_bytes():\n{}",
        artifact.rust_code
    );
    assert!(
        artifact.rust_code.contains(".as_bytes().to_vec()"),
        "expected Bytes::from_static lowering:\n{}",
        artifact.rust_code
    );
}

#[test]
fn sys_async_tokio_main_forbid_unsafe_and_max_single_alloc_bytes() {
    let src = r#"
async fn helper() -> i64:
    return 42

@tokio::main
async fn main():
    v = helper().await
    print(v)
"#;
    let mut opts = CompileOptions::core_default();
    opts.forbid_unsafe_in_app = true;
    opts.standalone_rt = true;

    let artifact = compile_with_options("sys_async", src, &opts).expect("tokio main compile");
    assert!(
        artifact.rust_code.contains("#![forbid(unsafe_code)]"),
        "expected #![forbid(unsafe_code)] header:\n{}",
        artifact.rust_code
    );
    assert!(
        artifact.rust_code.contains("#[tokio::main]"),
        "expected #[tokio::main]:\n{}",
        artifact.rust_code
    );
    assert!(
        artifact.rust_code.contains("async fn main()"),
        "expected async fn main:\n{}",
        artifact.rust_code
    );
    assert!(
        artifact
            .rust_code
            .contains("set_max_single_alloc_bytes(u64::MAX)"),
        "expected Core unlimited max_single_alloc_bytes sentinel:\n{}",
        artifact.rust_code
    );

    // Explicit byte cap overrides unlimited sentinel
    let mut capped = opts.clone();
    capped.max_single_alloc_bytes = Some(4096);
    let capped_art =
        compile_with_options("sys_capped", src, &capped).expect("capped alloc compile");
    assert!(
        capped_art
            .rust_code
            .contains("set_max_single_alloc_bytes(4096u64)"),
        "expected explicit 4096u64 limit:\n{}",
        capped_art.rust_code
    );

    // forbid_unsafe_in_app rejects unsafe blocks at HIR verification
    let unsafe_src = r#"
fn main():
    unsafe:
        _x = 1
"#;
    let errs = compile_with_options("sys_forbid_unsafe", unsafe_src, &opts)
        .expect_err("expected E_UNSAFE_FORBIDDEN_IN_APP");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("E_UNSAFE_FORBIDDEN_IN_APP")),
        "expected E_UNSAFE_FORBIDDEN_IN_APP, got: {errs:?}"
    );
}

#[test]
fn desktop_windows_subsystem_and_reentrant_mvu_state_update() {
    let src = r#"
struct AppState:
    count: i64

fn dispatch(st: AppState, step: fn(i64) -> i64) -> AppState:
    next_count = step(st.count)
    return AppState { count: next_count }

fn main():
    st = AppState { count: 0 }
    delta = 3
    bump = (x) => x + delta
    st2 = dispatch(st, bump)
    print(st2.count)
"#;
    let mut opts = CompileOptions::core_default();
    opts.windows_subsystem = Some("windows".to_string());
    let artifact = compile_with_options("desktop_mvu", src, &opts).expect("desktop compile");
    assert!(
        artifact
            .rust_code
            .contains("#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]"),
        "expected windows_subsystem cfg_attr:\n{}",
        artifact.rust_code
    );
    assert!(
        !artifact.rust_code.contains("RefCell"),
        "reentrant MVU LocalFuncN must not emit RefCell:\n{}",
        artifact.rust_code
    );
}

#[test]
fn web_hir_branch_pruning_and_cross_boundary_taint_pass() {
    let valid_src = r#"
when target(feature = "server"):
    @server_only
    fn load_secret() -> str:
        _db = "DATABASE_URL"
        return "secret"

    pub fn render_label() -> str:
        return load_secret()
else:
    pub fn render_label() -> str:
        return "client-ok"
"#;

    let mut frontend_opts = CompileOptions::core_default();
    frontend_opts.entry_mode = EntryMode::Lib;
    frontend_opts.target = TargetSpec {
        os: "unknown".to_string(),
        arch: "wasm32".to_string(),
        family: "wasm".to_string(),
        env: String::new(),
        pointer_width: 32,
        features: vec!["frontend".to_string()],
    };

    let frontend_art =
        compile_with_options("web_pruned", valid_src, &frontend_opts).expect("pruned frontend");
    assert!(
        !frontend_art.rust_code.contains("DATABASE_URL")
            && !frontend_art.rust_code.contains("load_secret"),
        "server branch must be pruned before codegen:\n{}",
        frontend_art.rust_code
    );
    assert!(frontend_art.rust_code.contains("client-ok"));

    // 1. Direct call to @server_only fn in frontend
    let direct_leak = r#"
@server_only
fn read_db_secret() -> str:
    return "secret"

pub fn init_ui() -> str:
    return read_db_secret()
"#;
    let errs = compile_with_options("direct_leak", direct_leak, &frontend_opts)
        .expect_err("must reject @server_only call in wasm32/frontend");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("E_CROSS_BOUNDARY_LEAK")),
        "expected E_CROSS_BOUNDARY_LEAK, got: {errs:?}"
    );

    // 2. Transitive leak + secret marker
    let transitive_leak = r#"
fn inner_secret_helper() -> str:
    return "postgres://user:pass@localhost/DATABASE_URL"

pub fn exposed_to_wasm() -> str:
    return inner_secret_helper()
"#;
    let errs = compile_with_options("transitive_leak", transitive_leak, &frontend_opts)
        .expect_err("must reject transitive secret leak in wasm32/frontend");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("E_CROSS_BOUNDARY_LEAK")),
        "expected E_CROSS_BOUNDARY_LEAK, got: {errs:?}"
    );

    // 3. External .aocmeta with effects.server_only = true
    let tmp_dir = std::env::temp_dir().join(format!("aoc_m4a_meta_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::write(
        tmp_dir.join("secret_mod.aoc"),
        "pub fn fetch_token() -> i64:\n    return 42\n",
    )
    .unwrap();
    let app_path = tmp_dir.join("app.aoc");
    let meta_leak = r#"
import ./secret_mod

pub fn use_meta() -> i64:
    return secret_mod::fetch_token()
"#;
    std::fs::write(&app_path, meta_leak).unwrap();
    let mut meta_opts = frontend_opts.clone();
    meta_opts.import_roots.push(tmp_dir.clone());
    meta_opts.extern_metas.push(AocMeta {
        schema_version: 1,
        module_name: "secret_mod".to_string(),
        profile: "core".to_string(),
        effects: ModuleEffects {
            server_only: true,
            ..Default::default()
        },
        consts: Vec::new(),
        fns: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        type_aliases: Vec::new(),
        layouts: Vec::new(),
    });
    let errs = compile_with_options_and_entry("meta_leak", meta_leak, &meta_opts, Some(&app_path))
        .expect_err("must reject server_only .aocmeta module in frontend");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    assert!(
        errs.iter()
            .any(|e| e.message.contains("E_CROSS_BOUNDARY_LEAK")),
        "expected E_CROSS_BOUNDARY_LEAK, got: {errs:?}"
    );

    // Server build accepts @server_only cleanly and records effects.server_only in .aocmeta
    let mut server_opts = CompileOptions::core_default();
    server_opts.profile = CompileProfile::Core;
    server_opts.entry_mode = EntryMode::Lib;
    server_opts.target.features = vec!["server".to_string()];
    let server_art =
        compile_with_options("web_server", valid_src, &server_opts).expect("server compile");
    let server_meta = AocMeta::from_json(server_art.aocmeta.as_deref().expect("aocmeta")).unwrap();
    assert!(
        server_meta.effects.server_only,
        "server .aocmeta must record effects.server_only = true"
    );
}

#[test]
fn web_json_i64_string_serde_helper_codegen() {
    let src = r#"
@derive(Serialize, Deserialize)
struct EventPayload:
    id: i64
    seq: u64
    label: str

fn main():
    s: u64 = 1
    _p = EventPayload { id: 9007199254740993, seq: s, label: "ok" }
"#;
    let mut opts = CompileOptions::core_default();
    opts.json_i64_string = true;
    let artifact = compile_with_options("json_i64_mod", src, &opts).expect("json_i64 codegen");
    assert!(
        artifact.rust_code.contains("__aoc_serde_i64_str")
            && artifact.rust_code.contains("__aoc_serde_u64_str"),
        "expected json_i64 string serde helpers:\n{}",
        artifact.rust_code
    );
    assert!(
        artifact
            .rust_code
            .contains("#[serde(with = \"__aoc_serde_i64_str\")]"),
        "expected #[serde(with = ...)] on i64 field:\n{}",
        artifact.rust_code
    );
}
