mod tools;

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use aoclang_cli::bundle_desktop::{DesktopTarget, synthesize_desktop_bundles};
use aoclang_cli::ffi_build::{
    CargoConfigInputs, LinkerKind, render_cargo_config, try_render_build_rs,
};
use aoclang_cli::header_export::{render_c_header_with_warnings, render_cpp_header};
use aoclang_cli::manifest::{AocManifest, default_manifest_toml, load_manifest};
use aoclang_cli::mobile_bundle::{
    MobileBundleOpts, MobileTarget, bundle_mobile_project, render_mobile_cargo_config,
};
use aoclang_cli::rustmeta::to_extern_crate_meta;
use aoclang_cli::targets_driver::{
    driver_rustflags_for_triple, render_driver_cargo_config, synthesize_driver_artifacts,
};
use aoclang_cli::targets_sys::{
    apply_triple_to_compile_options, merge_cargo_config, render_sys_target_configs,
};
use aoclang_core::CompileProfile;
use aoclang_core::meta::{
    AocMeta, ModuleEffects, PubEnumMeta, PubFieldMeta, PubFnMeta, PubParamMeta, PubStructMeta,
    PubVariantMeta,
};
use aoclang_rustmeta::{RustCrateMeta, RustEnumMeta, RustFnMeta, RustParamMeta, RustStructMeta};

fn aoclangc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aoclangc"))
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "aoclang_m3_reg_{tag}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn item_44_ffi_build_rejects_control_chars_and_escapes_link_libs() {
    let dir = temp_dir("p44");
    let entry = dir.join("src/main.aoc");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "fn main():\n    pass\n").unwrap();

    // Injection with newline / control char must be rejected cleanly.
    let bad_toml = r#"
[package]
name = "p44"
profile = "core"

[c-dependencies.evil]
libs = ["m\"); compile_error!(\"INJECTED\");\n//"]
"#;
    let bad_mf: AocManifest = toml::from_str(bad_toml).unwrap();
    assert!(bad_mf.validate().is_err());
    assert!(
        try_render_build_rs(None, Some(&bad_mf), CompileProfile::Core, &dir, &entry, &[]).is_err()
    );

    let bad_cpp_toml = r#"
[package]
name = "p44cpp"
profile = "core"

[cpp-dependencies.evil]
cxx_stdlib = "stdc++\nprintln!(\"cargo:warning=evil\")"
"#;
    let bad_cpp_mf: AocManifest = toml::from_str(bad_cpp_toml).unwrap();
    assert!(bad_cpp_mf.validate().is_err());
    assert!(
        try_render_build_rs(
            None,
            Some(&bad_cpp_mf),
            CompileProfile::Core,
            &dir,
            &entry,
            &[]
        )
        .is_err()
    );

    // Quotes without control chars are safely escaped via `{:?}` and do not inject Rust syntax.
    let quote_toml = r#"
[package]
name = "p44quote"
profile = "core"

[c-dependencies.quoted]
libs = ['m"); compile_error!("INJECTED']

[cpp-dependencies.quoted_cpp]
cxx_stdlib = 'c++"); println!("cargo:warning=X'
"#;
    let quote_mf: AocManifest = toml::from_str(quote_toml).unwrap();
    let rs = try_render_build_rs(
        None,
        Some(&quote_mf),
        CompileProfile::Core,
        &dir,
        &entry,
        &[],
    )
    .unwrap();
    assert!(!rs.contains("libs = "), "{rs}");
    assert!(
        rs.contains(r#"println!("cargo:rustc-link-lib={}", "m\"); compile_error!(\"INJECTED");"#),
        "{rs}"
    );
    assert!(
        rs.contains(
            r#"println!("cargo:rustc-link-lib={}", "c++\"); println!(\"cargo:warning=X");"#
        ),
        "{rs}"
    );
    assert!(
        !rs.contains("cargo:rustc-link-lib=m\")") && !rs.contains("compile_error!(\"INJECTED\")"),
        "{rs}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_45_toml_key_quoting_and_full_control_char_escaping() {
    // 1. Custom target spec path as TOML key must be quoted in .cargo/config.toml.
    let mf: AocManifest = toml::from_str(
        r#"
[package]
name = "p45"
profile = "core"

[targets."targets/my-custom-spec.json"]
linker = "ld"
"#,
    )
    .unwrap();
    let sys = render_sys_target_configs(Some(&mf));
    let parsed: toml::Table = toml::from_str(&sys).expect("must be valid TOML");
    assert_eq!(
        parsed["target"]["targets/my-custom-spec.json"]["linker"].as_str(),
        Some("ld")
    );

    // 2. Non-bare dependency keys are quoted in render_build_rust_dependencies.
    let dep_mf: AocManifest = toml::from_str(
        r#"
[package]
name = "p45dep"
profile = "core"

[rust-dependencies]
'dep.v1' = "1.0"
"#,
    )
    .unwrap();
    let rendered_deps = dep_mf.render_rust_dependencies();
    let parsed_deps: toml::Table =
        toml::from_str(&rendered_deps).expect("quoted dep key valid TOML");
    assert_eq!(parsed_deps["dep.v1"].as_str(), Some("1.0"));

    // 3. Control chars (< 0x20 and 0x7f) in default_manifest_toml must produce valid TOML.
    let nasty_name = "app\"\x08\x0c\x1b\x7f\n[evil]\nx=\"1\"";
    let generated_manifest = default_manifest_toml(nasty_name, "core");
    let parsed_mf: toml::Table =
        toml::from_str(&generated_manifest).expect("escaped manifest must parse as valid TOML");
    assert!(!parsed_mf.contains_key("evil"), "{generated_manifest}");
    assert_eq!(parsed_mf["package"]["name"].as_str(), Some(nasty_name));

    // 4. Section injection via triple or package.name is rejected by load_manifest.
    let dir = temp_dir("p45_inject");
    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname = \"ok\"\nprofile = \"core\"\n[targets.evil]\ntriple = \"x86_64-unknown-none]\\n[build]\"\n",
    )
    .unwrap();
    assert!(load_manifest(&dir.join("aoclang.toml")).is_err());

    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname = \"evil\\\"\\n[sec]\"\nprofile = \"core\"\n",
    )
    .unwrap();
    assert!(load_manifest(&dir.join("aoclang.toml")).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_46_path_traversal_blocked_and_existing_linker_script_preserved() {
    let dir = temp_dir("p46");
    let proj = dir.join("proj");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("src/lib.aoc"),
        "pub fn ok() -> i32:\n    return 1\n",
    )
    .unwrap();

    // 1. Traversal in fpu-subcrate, linker-script, package.name, rust-dependencies must fail.
    for bad_manifest in [
        "[package]\nname = \"../escape\"\nprofile = \"no_std\"\nentry = \"src/lib.aoc\"\n",
        "[package]\nname = \"ok\"\nprofile = \"no_std\"\nentry = \"src/lib.aoc\"\n[targets.m]\ndriver-model = \"cortex-m\"\nlinker-script = \"../evil.x\"\n",
        "[package]\nname = \"ok\"\nprofile = \"no_std\"\nentry = \"src/lib.aoc\"\n[targets.m]\ndriver-model = \"kbuild\"\nfpu-isolated = true\nfpu-subcrate = \"../evil_fpu\"\n",
        "[package]\nname = \"ok\"\nprofile = \"no_std\"\nentry = \"src/lib.aoc\"\n[rust-dependencies]\n\"../evil\" = \"1.0\"\n",
    ] {
        fs::write(proj.join("aoclang.toml"), bad_manifest).unwrap();
        assert!(
            load_manifest(&proj.join("aoclang.toml")).is_err(),
            "must reject:\n{bad_manifest}"
        );
    }

    // 2. Existing non-aoclang files in fpu-subcrate dir (`unit/Cargo.toml`, `unit/src/lib.rs`) must NOT be overwritten.
    let out_dir = dir.join("out_unit");
    fs::create_dir_all(out_dir.join("unit/src")).unwrap();
    fs::write(out_dir.join("unit/Cargo.toml"), "USER_CARGO").unwrap();
    fs::write(out_dir.join("unit/src/lib.rs"), "USER_LIB").unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "[package]\nname = \"drv\"\nprofile = \"no_std\"\nlib = \"src/lib.aoc\"\nalloc = false\n[codegen]\ncrate_type = \"staticlib\"\n[targets.k]\ndriver-model = \"kbuild\"\nfpu-isolated = true\nfpu-subcrate = \"unit\"\n",
    )
    .unwrap();
    let build_res = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build", "--target", "k", "--build-dir"])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert_eq!(build_res.status.code(), Some(2));
    assert_eq!(
        fs::read_to_string(out_dir.join("unit/Cargo.toml")).unwrap(),
        "USER_CARGO"
    );
    assert_eq!(
        fs::read_to_string(out_dir.join("unit/src/lib.rs")).unwrap(),
        "USER_LIB"
    );

    // 3. Partial rejection: existing linker-script inside build_dir MUST be preserved.
    let mcu_dir = dir.join("out_mcu");
    fs::create_dir_all(&mcu_dir).unwrap();
    let mcu_mf: AocManifest = toml::from_str(
        "[package]\nname = \"fw\"\nprofile = \"no_std\"\n[targets.mcu]\ndriver-model = \"cortex-m\"\nlinker-script = \"custom.x\"\n",
    )
    .unwrap();
    fs::write(mcu_dir.join("custom.x"), "USER_MEMORY_X").unwrap();
    synthesize_driver_artifacts(&mcu_mf, Some("mcu"), &mcu_dir).unwrap();
    assert_eq!(
        fs::read_to_string(mcu_dir.join("custom.x")).unwrap(),
        "USER_MEMORY_X"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_47_desktop_and_mobile_bundle_path_traversal_rejected() {
    let dir = temp_dir("p47");

    let bad_desk_mf: AocManifest =
        toml::from_str("[package]\nname = \"../escape_app\"\nversion = \"1.0.0\"\n").unwrap();
    assert!(
        synthesize_desktop_bundles(
            &dir,
            Some(&bad_desk_mf),
            DesktopTarget::All,
            &dir.join("dist")
        )
        .is_err()
    );
    assert!(!dir.join("escape_app.app").exists());

    for (jni_pkg, jni_cls) in [
        (".tmp.pkg", "Bridge"),
        ("com..evil", "Bridge"),
        ("com.evil/sub", "Bridge"),
        ("com.example", "../../evil"),
        ("com.example", "1Invalid"),
    ] {
        let mob_mf: AocManifest = toml::from_str(&format!(
            "[package]\nname = \"mob\"\nversion = \"1.0.0\"\n[targets.android]\njni-package = {jni_pkg:?}\njni-class = {jni_cls:?}\n"
        ))
        .unwrap();
        let res = bundle_mobile_project(
            &mob_mf,
            &dir,
            &MobileBundleOpts {
                project: dir.to_string_lossy().into_owned(),
                target: MobileTarget::Android,
                out: Some(dir.join("mob_dist")),
            },
        );
        assert!(res.is_err(), "must reject {jni_pkg}/{jni_cls}");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_48_desktop_bundle_shell_json_semver_rc_desktop_escaping() {
    let dir = temp_dir("p48");
    let out = dir.join("dist");

    let mf: AocManifest = toml::from_str(
        r#"
[package]
name = "MyApp'$(echo PWNED)"
version = "1.2.3+build99"

[targets.macos]
bundle_id = 'dev.evil"bad'

[targets.x86_64-pc-windows-msvc]
icon = 'a\b"c.ico'
publisher = 'Evil"Pub'

[targets.linux]
comment = "Safe comment"
categories = "Utility;"
"#,
    )
    .unwrap();
    synthesize_desktop_bundles(&dir, Some(&mf), DesktopTarget::All, &out).unwrap();

    // 1. package_dmg.sh uses shell_literal and parses cleanly with `bash -n`.
    let dmg_sh = fs::read_to_string(out.join("macos/package_dmg.sh")).unwrap();
    assert!(
        dmg_sh.contains("APP_BUNDLE='MyApp'\\''$(echo PWNED).app'"),
        "{dmg_sh}"
    );
    let bash_check = Command::new("bash")
        .arg("-n")
        .arg(out.join("macos/package_dmg.sh"))
        .output()
        .unwrap();
    assert!(
        bash_check.status.success(),
        "{}",
        String::from_utf8_lossy(&bash_check.stderr)
    );

    // 2. JSON manifests are valid JSON.
    let dmg_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("macos/dmg_manifest.json")).unwrap())
            .unwrap();
    assert_eq!(dmg_json["bundle_id"], "dev.evil\"bad");
    let app_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("linux/appimage.json")).unwrap())
            .unwrap();
    assert_eq!(app_json["version"], "1.2.3+build99");

    // 3. SemVer +build stripped in .rc, .exe.manifest, .wxs; .rc strings escaped.
    let rc = fs::read_to_string(out.join("windows/MyApp___echo_PWNED_.rc")).unwrap();
    assert!(rc.contains("FILEVERSION 1,2,3,0"), "{rc}");
    assert!(rc.contains("PRODUCTVERSION 1,2,3,0"), "{rc}");
    assert!(rc.contains(r#"IDI_ICON1 ICON "a\\b\"c.ico""#), "{rc}");
    assert!(rc.contains(r#"VALUE "CompanyName", "Evil\"Pub""#), "{rc}");
    let wxs = fs::read_to_string(out.join("windows/MyApp___echo_PWNED_.wxs")).unwrap();
    assert!(wxs.contains("Version=\"1.2.3.0\""), "{wxs}");

    // 4. .desktop rejects newline injection.
    let bad_linux: AocManifest = toml::from_str(
        "[package]\nname = \"ok\"\nversion = \"1.0.0\"\n[targets.linux]\ncomment = \"hi\\nExec=evil\"\n",
    )
    .unwrap();
    assert!(
        synthesize_desktop_bundles(
            &dir,
            Some(&bad_linux),
            DesktopTarget::Linux,
            &dir.join("d2")
        )
        .is_err()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn item_49_symlink_root_rejected_before_canonicalize_and_cargo_toml_post_norm_kept() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("p49");
    let proj = dir.join("proj");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(proj.join("src/main.aoc"), "fn main():\n    print(1)\n").unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "[package]\nname = \"p49\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();

    let ext_empty = dir.join("ext_empty");
    let ext_notes = dir.join("ext_notes");
    let ext_cargo = dir.join("ext_cargo");
    fs::create_dir_all(&ext_empty).unwrap();
    fs::create_dir_all(&ext_notes).unwrap();
    fs::create_dir_all(&ext_cargo).unwrap();
    fs::write(ext_notes.join("notes.txt"), "keep").unwrap();
    fs::write(ext_cargo.join("Cargo.toml"), "USER_CARGO").unwrap();

    let sym_empty = proj.join(".sym_empty");
    let sym_notes = proj.join(".sym_notes");
    let sym_cargo = proj.join(".sym_cargo");
    let sym_broken = proj.join(".sym_broken");
    symlink(&ext_empty, &sym_empty).unwrap();
    symlink(&ext_notes, &sym_notes).unwrap();
    symlink(&ext_cargo, &sym_cargo).unwrap();
    symlink(dir.join("does_not_exist"), &sym_broken).unwrap();

    for bdir in [&sym_empty, &sym_notes, &sym_cargo, &sym_broken, &ext_cargo] {
        let out = Command::new(aoclangc_bin())
            .current_dir(&proj)
            .args(["build", "--build-dir"])
            .arg(bdir)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "must reject {}:\n{}",
            bdir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_eq!(fs::read_dir(&ext_empty).unwrap().count(), 0);
    assert!(!ext_notes.join(".aoclang-build").exists());
    assert_eq!(
        fs::read_to_string(ext_cargo.join("Cargo.toml")).unwrap(),
        "USER_CARGO"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn items_50_51_52_53_120_189_c_and_cpp_headers_pass_clang_and_clangxx() {
    let meta = AocMeta {
        schema_version: 2,
        module_name: "abi_suite".to_string(),
        profile: "core".to_string(),
        effects: ModuleEffects::default(),
        consts: Vec::new(),
        fns: vec![
            PubFnMeta {
                name: "take_cstr".to_string(),
                generics: Vec::new(),
                params: vec![PubParamMeta {
                    name: "s".to_string(),
                    canonical_type: "CStr".to_string(),
                    ownership: "default".to_string(),
                    param_mode: "value".to_string(),
                }],
                ret: "i32".to_string(),
                is_method_of: None,
            },
            PubFnMeta {
                name: "take_arr".to_string(),
                generics: Vec::new(),
                params: vec![PubParamMeta {
                    name: "a".to_string(),
                    canonical_type: "[u8; 4]".to_string(),
                    ownership: "default".to_string(),
                    param_mode: "value".to_string(),
                }],
                ret: "i32".to_string(),
                is_method_of: None,
            },
            PubFnMeta {
                name: "use_abi".to_string(),
                generics: Vec::new(),
                params: vec![
                    PubParamMeta {
                        name: "w".to_string(),
                        canonical_type: "OuterWrap".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "pp".to_string(),
                        canonical_type: "*const *const u8".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "pm".to_string(),
                        canonical_type: "*const *mut u8".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "default".to_string(),
                        canonical_type: "FlagU8".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                    PubParamMeta {
                        name: "class".to_string(),
                        canonical_type: "Sz".to_string(),
                        ownership: "default".to_string(),
                        param_mode: "value".to_string(),
                    },
                ],
                ret: "OuterWrap".to_string(),
                is_method_of: None,
            },
        ],
        structs: vec![
            // #52: OuterWrap declared BEFORE InnerF32
            PubStructMeta {
                name: "OuterWrap".to_string(),
                generics: Vec::new(),
                fields: vec![
                    PubFieldMeta {
                        name: "_pd".to_string(),
                        is_pub: false,
                        canonical_type: "PhantomData<u8>".to_string(),
                    },
                    PubFieldMeta {
                        name: "val".to_string(),
                        is_pub: true,
                        canonical_type: "InnerF32".to_string(),
                    },
                ],
                repr: Some("transparent".to_string()),
                derives: Vec::new(),
                size: None,
                align: None,
                is_union: false,
                bitfield_backing: None,
            },
            PubStructMeta {
                name: "InnerF32".to_string(),
                generics: Vec::new(),
                fields: vec![PubFieldMeta {
                    name: "v".to_string(),
                    is_pub: true,
                    canonical_type: "f32".to_string(),
                }],
                repr: Some("transparent".to_string()),
                derives: Vec::new(),
                size: None,
                align: None,
                is_union: false,
                bitfield_backing: None,
            },
            // #52 invalid transparent wrapping array -> demoted to opaque
            PubStructMeta {
                name: "TransparentArr".to_string(),
                generics: Vec::new(),
                fields: vec![PubFieldMeta {
                    name: "arr".to_string(),
                    is_pub: true,
                    canonical_type: "[u8; 4]".to_string(),
                }],
                repr: Some("transparent".to_string()),
                derives: Vec::new(),
                size: None,
                align: None,
                is_union: false,
                bitfield_backing: None,
            },
            // #51 nested zero-sized array -> demoted to opaque
            PubStructMeta {
                name: "BadZeroArr".to_string(),
                generics: Vec::new(),
                fields: vec![PubFieldMeta {
                    name: "arr".to_string(),
                    is_pub: true,
                    canonical_type: "[[u8; 0]; 2]".to_string(),
                }],
                repr: Some("C".to_string()),
                derives: Vec::new(),
                size: None,
                align: None,
                is_union: false,
                bitfield_backing: None,
            },
            // #51 valid 2D array + #189 C/C++ keyword fields + collision
            PubStructMeta {
                name: "GoodStruct".to_string(),
                generics: Vec::new(),
                fields: vec![
                    PubFieldMeta {
                        name: "grid".to_string(),
                        is_pub: true,
                        canonical_type: "[[u8; 4]; 2]".to_string(),
                    },
                    PubFieldMeta {
                        name: "default".to_string(),
                        is_pub: true,
                        canonical_type: "i32".to_string(),
                    },
                    PubFieldMeta {
                        name: "default_".to_string(),
                        is_pub: true,
                        canonical_type: "i32".to_string(),
                    },
                    PubFieldMeta {
                        name: "class".to_string(),
                        is_pub: true,
                        canonical_type: "i32".to_string(),
                    },
                    PubFieldMeta {
                        name: "template".to_string(),
                        is_pub: true,
                        canonical_type: "i32".to_string(),
                    },
                ],
                repr: Some("C".to_string()),
                derives: Vec::new(),
                size: None,
                align: None,
                is_union: false,
                bitfield_backing: None,
            },
        ],
        enums: vec![
            PubEnumMeta {
                name: "FlagU8".to_string(),
                generics: Vec::new(),
                variants: vec![PubVariantMeta {
                    name: "On".to_string(),
                    kind: "unit".to_string(),
                    payload_types: Vec::new(),
                    field_names: Vec::new(),
                }],
                repr: Some("u8, align(16)".to_string()),
                derives: Vec::new(),
            },
            PubEnumMeta {
                name: "Sz".to_string(),
                generics: Vec::new(),
                variants: vec![PubVariantMeta {
                    name: "Zero".to_string(),
                    kind: "unit".to_string(),
                    payload_types: Vec::new(),
                    field_names: Vec::new(),
                }],
                repr: Some("usize".to_string()),
                derives: Vec::new(),
            },
            PubEnumMeta {
                name: "Isz".to_string(),
                generics: Vec::new(),
                variants: vec![PubVariantMeta {
                    name: "Neg".to_string(),
                    kind: "unit".to_string(),
                    payload_types: Vec::new(),
                    field_names: Vec::new(),
                }],
                repr: Some("isize".to_string()),
                derives: Vec::new(),
            },
        ],
        type_aliases: Vec::new(),
        layouts: Vec::new(),
    };

    let exports = HashSet::from([
        "take_cstr".to_string(),
        "take_arr".to_string(),
        "use_abi".to_string(),
        "new".to_string(),
    ]);
    let rendered = render_c_header_with_warnings("abi_suite", &meta, Some(&exports));
    let h = &rendered.content;

    // #50 & #51: CStr and [u8; 4] params rejected
    assert!(!h.contains("take_cstr"), "{h}");
    assert!(!h.contains("take_arr"), "{h}");
    assert!(!h.contains("const char*"), "{h}");
    assert!(!h.contains("[0]"), "{h}");
    assert!(rendered.warnings.iter().any(|w| w.contains("take_cstr")));
    assert!(rendered.warnings.iter().any(|w| w.contains("take_arr")));
    assert!(rendered.warnings.iter().any(|w| w.contains("BadZeroArr")));
    assert!(
        rendered
            .warnings
            .iter()
            .any(|w| w.contains("TransparentArr"))
    );

    // #189: exported C/C++ keyword symbols emit warnings (without breaking valid header above).
    let mut kw_sym_meta = meta.clone();
    kw_sym_meta.fns.push(PubFnMeta {
        name: "new".to_string(),
        generics: Vec::new(),
        params: Vec::new(),
        ret: "i32".to_string(),
        is_method_of: None,
    });
    let kw_rendered = render_c_header_with_warnings("abi_suite", &kw_sym_meta, None);
    assert!(
        kw_rendered.warnings.iter().any(|w| w.contains("«new»")),
        "{:?}",
        kw_rendered.warnings
    );

    // #52: transparent typedef topological order
    let inner_pos = h.find("typedef float InnerF32;").expect(h);
    let outer_pos = h.find("typedef InnerF32 OuterWrap;").expect(h);
    assert!(inner_pos < outer_pos, "{h}");

    // #53: enum align + usize/isize
    assert!(h.contains("AOCLANG_ABI_SUITE_ALIGN(16)"), "{h}");
    assert!(h.contains("uint8_t FlagU8;"), "{h}");
    assert!(h.contains("typedef uintptr_t Sz;"), "{h}");
    assert!(h.contains("typedef intptr_t Isz;"), "{h}");

    // #120: pointer constness
    assert!(h.contains("const uint8_t* const* pp"), "{h}");
    assert!(h.contains("uint8_t* const* pm"), "{h}");
    assert!(!h.contains("const const"), "{h}");

    // #51 + #189: 2D array & keyword sanitization without collision
    assert!(h.contains("uint8_t grid[2][4];"), "{h}");
    assert!(h.contains("int32_t default_;"), "{h}");
    assert!(h.contains("int32_t default__1;"), "{h}");
    assert!(h.contains("int32_t class_;"), "{h}");
    assert!(h.contains("int32_t template_;"), "{h}");

    let hpp = render_cpp_header("abi_suite", &meta);

    // Verify with real clang & clang++ if available.
    let dir = temp_dir("p50_53_clang");
    let h_path = dir.join("abi_suite.h");
    let hpp_path = dir.join("abi_suite.hpp");
    fs::write(&h_path, h).unwrap();
    fs::write(&hpp_path, &hpp).unwrap();
    if let Some(cc) = tools::c_compiler() {
        let out = Command::new(cc)
            .args([
                "-x",
                "c",
                "-fsyntax-only",
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-pedantic-errors",
                "-Werror",
            ])
            .arg(&h_path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "C11 check failed:\n{}\nheader:\n{h}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    if let Some(cxx) = ["clang++", "g++"].into_iter().find(|c| {
        Command::new(c)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }) {
        let out = Command::new(cxx)
            .args([
                "-x",
                "c++",
                "-fsyntax-only",
                "-std=c++17",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-I",
            ])
            .arg(&dir)
            .arg(&hpp_path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "C++17 check failed:\n{}\nhpp:\n{hpp}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn items_54_55_host_linker_and_per_target_crt_isolation() {
    let inputs = CargoConfigInputs {
        profile: CompileProfile::Core,
        is_release: false,
        target_arch: "x86_64".to_string(),
        backend: None,
        crt: None,
        use_sccache: false,
        linker: Some(LinkerKind::Lld),
    };
    let base = render_cargo_config(&inputs).unwrap();
    // #54: linker flag is NOT in global [build], it is under [target.<host>]
    assert!(!base.contains("[build]"), "{base}");
    assert!(base.contains("[target."), "{base}");
    assert!(base.contains("link-arg=-fuse-ld=lld"), "{base}");

    // #55: per-target CRT does NOT leak into global [build]
    let mf: AocManifest = toml::from_str(
        r#"
[package]
name = "crt_app"
profile = "core"

[targets.alpha_win]
triple = "x86_64-pc-windows-msvc"
crt = "static"

[targets.zeta_linux]
triple = "x86_64-unknown-linux-gnu"
crt = "dynamic"

[c-dependencies.clib]
source = "csrc/lib.c"
"#,
    )
    .unwrap();
    assert_eq!(mf.crt_policy(), None);
    let cfg_inputs =
        CargoConfigInputs::from_manifest(Some(&mf), CompileProfile::Core, false, "x86_64");
    assert_eq!(cfg_inputs.crt, None);

    let sys = render_sys_target_configs(Some(&mf));
    let merged = merge_cargo_config(Some(base), &sys).unwrap();
    let parsed: toml::Table =
        toml::from_str(&merged).expect("merged cargo config must be valid TOML");
    assert!(parsed.get("build").is_none(), "{merged}");
    assert!(
        parsed["target"]["x86_64-pc-windows-msvc"]["rustflags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("target-feature=+crt-static"))
    );
    assert!(
        parsed["target"]["x86_64-unknown-linux-gnu"]["rustflags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("target-feature=-crt-static"))
    );

    let dir = temp_dir("p55_crt");
    let entry = dir.join("src/main.aoc");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "fn main():\n    pass\n").unwrap();
    let build_rs =
        try_render_build_rs(None, Some(&mf), CompileProfile::Core, &dir, &entry, &[]).unwrap();
    assert!(build_rs.contains("CARGO_CFG_TARGET_FEATURE"), "{build_rs}");
    assert!(
        build_rs.contains("\"x86_64-pc-windows-msvc\" => Some(true)"),
        "{build_rs}"
    );
    assert!(
        build_rs.contains("\"x86_64-unknown-linux-gnu\" => Some(false)"),
        "{build_rs}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_56_mobile_ios_sim_flag_plist_crate_ident_and_android_min_sdk() {
    let dir = temp_dir("p56");
    let mf: AocManifest = toml::from_str(
        r#"
[package]
name = "mob_app"
version = "0.1.0"

[targets.ios]
triple = ["aarch64-apple-ios", "aarch64-apple-ios-sim", "x86_64-apple-ios"]
ios-deployment-target = "16.0"

[targets.android]
min-sdk = 26
"#,
    )
    .unwrap();

    let ios_cfg = render_mobile_cargo_config(&mf, Some("ios"));
    let parsed_ios: toml::Table = toml::from_str(&ios_cfg).unwrap();
    let dev_flags = parsed_ios["target"]["aarch64-apple-ios"]["rustflags"]
        .as_array()
        .unwrap();
    assert!(
        dev_flags
            .iter()
            .any(|v| v.as_str() == Some("link-arg=-mios-version-min=16.0"))
    );
    for sim in ["aarch64-apple-ios-sim", "x86_64-apple-ios"] {
        let sim_flags = parsed_ios["target"][sim]["rustflags"].as_array().unwrap();
        assert!(
            sim_flags
                .iter()
                .any(|v| v.as_str() == Some("link-arg=-mios-simulator-version-min=16.0")),
            "{sim}: {ios_cfg}"
        );
    }

    let out = dir.join("dist");
    bundle_mobile_project(
        &mf,
        &dir,
        &MobileBundleOpts {
            project: dir.to_string_lossy().into_owned(),
            target: MobileTarget::All,
            out: Some(out.clone()),
        },
    )
    .unwrap();

    let plist = fs::read_to_string(out.join("ios/MobApp.xcframework/Info.plist")).unwrap();
    assert!(plist.contains("<string>libmob_app.a</string>"), "{plist}");
    assert!(!plist.contains("libMobApp.a"), "{plist}");
    assert!(plist.contains("ios-arm64-simulator"), "{plist}");
    assert!(plist.contains("ios-x86_64-simulator"), "{plist}");

    let android_sh = fs::read_to_string(out.join("android/build_android_cdylib.sh")).unwrap();
    assert!(
        android_sh.contains("${ANDROID_API_LEVEL:-26}"),
        "{android_sh}"
    );
    assert!(
        !android_sh.contains("${ANDROID_API_LEVEL:-21}"),
        "{android_sh}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_57_to_extern_crate_meta_expands_globs_multihop_and_type_methods() {
    let rm = RustCrateMeta {
        crate_name: "dep57".to_string(),
        fns: vec![RustFnMeta {
            path: "dep57::a::orig".to_string(),
            name: "orig".to_string(),
            params: vec![RustParamMeta {
                name: "x".to_string(),
                ty: "i64".to_string(),
                is_self: false,
                is_mut_self: false,
            }],
            ret: "i64".to_string(),
            ..Default::default()
        }],
        structs: vec![RustStructMeta {
            path: "dep57::sub::Boxed".to_string(),
            name: "Boxed".to_string(),
            methods: vec![RustFnMeta {
                path: "dep57::sub::Boxed::new".to_string(),
                name: "new".to_string(),
                params: vec![RustParamMeta {
                    name: "v".to_string(),
                    ty: "i64".to_string(),
                    is_self: false,
                    is_mut_self: false,
                }],
                ret: "Self".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        enums: vec![RustEnumMeta {
            path: "dep57::sub::Kind".to_string(),
            name: "Kind".to_string(),
            methods: vec![RustFnMeta {
                path: "dep57::sub::Kind::check".to_string(),
                name: "check".to_string(),
                params: Vec::new(),
                ret: "bool".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        reexports: vec![
            ("dep57::Boxed".to_string(), "dep57::sub::Boxed".to_string()),
            ("dep57::Kind".to_string(), "dep57::sub::Kind".to_string()),
            ("dep57::b::step1".to_string(), "dep57::a::orig".to_string()),
            ("dep57::step2".to_string(), "dep57::b::step1".to_string()),
            ("dep57::*".to_string(), "dep57::a::*".to_string()),
        ],
        ..Default::default()
    };

    let ext = to_extern_crate_meta(&rm);
    assert!(ext.structs.iter().any(|s| s.path == "dep57::Boxed"));
    assert!(ext.fns.iter().any(|f| f.path == "dep57::Boxed::new"));
    assert!(ext.fns.iter().any(|f| f.path == "dep57::Kind::check"));
    assert!(ext.fns.iter().any(|f| f.path == "dep57::step2"));
    assert!(ext.fns.iter().any(|f| f.path == "dep57::orig"));
}

#[test]
fn item_118_leading_digit_package_name_generates_valid_cpp_and_driver_idents() {
    let meta = AocMeta {
        schema_version: 2,
        module_name: "mod".to_string(),
        profile: "core".to_string(),
        effects: ModuleEffects::default(),
        consts: Vec::new(),
        fns: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        type_aliases: Vec::new(),
        layouts: Vec::new(),
    };
    let h = render_c_header_with_warnings("2026-lib", &meta, None).content;
    let hpp = render_cpp_header("2026-lib", &meta);
    assert!(hpp.contains("namespace aoc_2026_lib {"), "{hpp}");
    assert!(hpp.contains("#include \"2026-lib.h\""), "{hpp}");

    let dir = temp_dir("p118");
    fs::write(dir.join("2026-lib.h"), &h).unwrap();
    fs::write(dir.join("2026-lib.hpp"), &hpp).unwrap();
    if let Some(cxx) = ["clang++", "g++"].into_iter().find(|c| {
        Command::new(c)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }) {
        let out = Command::new(cxx)
            .args(["-x", "c++", "-fsyntax-only", "-std=c++17", "-Werror", "-I"])
            .arg(&dir)
            .arg(dir.join("2026-lib.hpp"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "C++ failed:\n{}\n{hpp}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let kbuild_c = aoclang_cli::targets_driver::render_kbuild_wrapper_c("2026-lib");
    assert!(kbuild_c.contains("aoc_2026_lib_init"), "{kbuild_c}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_119_concurrent_cold_builds_succeed_without_races() {
    let dir = temp_dir("p119_concurrent");
    let proj = dir.join("proj");
    let bdir = dir.join("shared_cold_build");
    fs::create_dir_all(proj.join("src")).unwrap();
    fs::write(
        proj.join("aoclang.toml"),
        "[package]\nname = \"race_app\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();
    fs::write(proj.join("src/main.aoc"), "fn main():\n    print(42)\n").unwrap();

    let bin = aoclangc_bin();
    let handles: Vec<_> = (0..6)
        .map(|_| {
            let p = proj.clone();
            let b = bdir.clone();
            let exe = bin.clone();
            std::thread::spawn(move || {
                Command::new(exe)
                    .current_dir(&p)
                    .args(["build", "--build-dir"])
                    .arg(&b)
                    .output()
                    .unwrap()
            })
        })
        .collect();

    for h in handles {
        let out = h.join().unwrap();
        assert!(
            out.status.success(),
            "concurrent build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_121_and_122_riscv_flags_and_driver_blocks_key_fallback() {
    for triple in ["riscv64gc-unknown-none-elf", "riscv32imac-unknown-none-elf"] {
        let flags = driver_rustflags_for_triple(triple, true, None, None);
        assert!(
            flags.contains(&"target-feature=-f,-d".to_string()),
            "{triple}: {flags:?}"
        );
        assert!(
            !flags.contains(&"target-feature=+soft-float".to_string()),
            "{triple}: {flags:?}"
        );
    }

    let mf: AocManifest = toml::from_str(
        r#"
[package]
name = "drv122"
profile = "no_std"

[targets.thumbv7em-none-eabi]
fpu = "forbid"

[targets.x86_64-pc-windows-msvc]
driver-model = "wdk"
rustflags = ["-C", "opt-level=z"]
"#,
    )
    .unwrap();

    let drv_cfg = render_driver_cargo_config(&mf, None);
    assert!(
        drv_cfg.contains("[target.thumbv7em-none-eabi]"),
        "{drv_cfg}"
    );
    assert!(drv_cfg.contains("target-feature=+soft-float"), "{drv_cfg}");

    let sys_cfg = render_sys_target_configs(Some(&mf));
    let parsed: toml::Table = toml::from_str(&sys_cfg).unwrap();
    let win_flags = parsed["target"]["x86_64-pc-windows-msvc"]["rustflags"]
        .as_array()
        .unwrap();
    assert_eq!(
        win_flags
            .iter()
            .filter(|v| v.as_str() == Some("opt-level=z"))
            .count(),
        1,
        "{sys_cfg}"
    );
}

#[test]
fn item_123_invalid_manifest_sections_and_check_stdin_behavior() {
    let dir = temp_dir("p123");

    // 1. Invalid [profile.release] or [targets.*] must error in load_manifest.
    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname = \"bad\"\nprofile = \"core\"\n[profile.release]\ncodegen-units = \"oops\"\n",
    )
    .unwrap();
    assert!(load_manifest(&dir.join("aoclang.toml")).is_err());

    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname = \"bad\"\nprofile = \"core\"\n[targets.host]\nalloc = \"not_bool\"\n",
    )
    .unwrap();
    assert!(load_manifest(&dir.join("aoclang.toml")).is_err());

    // 2. Broken manifest in `check --stdin` must fail with rc = 2.
    let mut bad_stdin = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .args(["check", "--stdin", "src/main.aoc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    bad_stdin
        .stdin
        .take()
        .unwrap()
        .write_all_std(b"fn main():\n    pass\n");
    let bad_out = bad_stdin.wait_with_output().unwrap();
    assert_eq!(bad_out.status.code(), Some(2));

    // 3. `check --stdin sub/src/main.aoc` finds `sub/aoclang.toml` (`profile = "core"`).
    let sub = dir.join("sub");
    fs::create_dir_all(sub.join("src")).unwrap();
    fs::write(
        sub.join("aoclang.toml"),
        "[package]\nname = \"subapp\"\nprofile = \"core\"\n",
    )
    .unwrap();
    let _ = fs::remove_file(dir.join("aoclang.toml"));
    let mut sub_stdin = Command::new(aoclangc_bin())
        .current_dir(&dir)
        .args(["check", "--stdin", "sub/src/main.aoc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    sub_stdin
        .stdin
        .take()
        .unwrap()
        .write_all_std(b"fn main():\n    pass\n");
    let sub_out = sub_stdin.wait_with_output().unwrap();
    assert!(
        sub_out.status.success(),
        "expected Core manifest in sub/:\n{}",
        String::from_utf8_lossy(&sub_out.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

trait WriteAllExt {
    fn write_all_std(&mut self, data: &[u8]);
}
impl WriteAllExt for std::process::ChildStdin {
    fn write_all_std(&mut self, data: &[u8]) {
        use std::io::Write;
        self.write_all(data).unwrap();
    }
}

#[test]
fn item_124_named_target_and_fullstack_role_precedence() {
    let dir = temp_dir("p124");
    let proj = dir.join("app");
    fs::create_dir_all(proj.join("src")).unwrap();

    // Host triple query
    let host_out = Command::new("rustc").arg("-vV").output().unwrap();
    let host = String::from_utf8_lossy(&host_out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .unwrap()
        .trim()
        .to_string();

    // Named target `z_normal` (fpu = enabled) must NOT be clobbered by `a_restricted` (fpu = forbid) sharing the same triple.
    let mf: AocManifest = toml::from_str(&format!(
        r#"
[package]
name = "p124"
profile = "core"
entry = "src/main.aoc"

[targets.a_restricted]
triple = "{host}"
fpu = "forbid"

[targets.z_normal]
triple = "{host}"
fpu = "enabled"
"#
    ))
    .unwrap();
    let mut opts = mf.to_compile_options(&proj).unwrap();
    apply_triple_to_compile_options(&host, None, &mut opts).unwrap();
    mf.apply_target_overrides("z_normal", &mut opts);
    assert!(!opts.fpu_forbid);

    // CLI build --target z_normal compiles float code cleanly despite a_restricted.
    fs::write(
        proj.join("aoclang.toml"),
        format!(
            "[package]\nname = \"p124\"\nprofile = \"core\"\nentry = \"src/main.aoc\"\n\
             [targets.a_restricted]\ntriple = \"{host}\"\nfpu = \"forbid\"\n\
             [targets.z_normal]\ntriple = \"{host}\"\nfpu = \"enabled\"\n"
        ),
    )
    .unwrap();
    fs::write(
        proj.join("src/main.aoc"),
        "fn main():\n    x: f64 = 1.5\n    print(x)\n",
    )
    .unwrap();
    let res = Command::new(aoclangc_bin())
        .current_dir(&proj)
        .args(["build", "--target", "z_normal"])
        .output()
        .unwrap();
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );

    // Fullstack [targets.server] alloc = false (no explicit triple) omits aoclang-rt-alloc.
    let fs_proj = dir.join("fs_role");
    fs::create_dir_all(fs_proj.join("src")).unwrap();
    fs::write(
        fs_proj.join("aoclang.toml"),
        "[package]\nname = \"fs_role\"\nprofile = \"core\"\n\n\
         [targets.server]\nentry = \"src/server.aoc\"\nalloc = false\n\n\
         [targets.frontend]\nentry = \"src/frontend.aoc\"\ntriple = \"wasm32-unknown-unknown\"\ncrate-type = \"cdylib\"\n",
    )
    .unwrap();
    fs::write(fs_proj.join("src/server.aoc"), "fn main():\n    pass\n").unwrap();
    fs::write(
        fs_proj.join("src/frontend.aoc"),
        "pub fn ping() -> i64:\n    return 1\n",
    )
    .unwrap();
    let dry = Command::new(aoclangc_bin())
        .current_dir(&fs_proj)
        .args(["dev", "--fullstack", "--dry-run"])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let srv_toml = fs::read_to_string(fs_proj.join(".aocbuild/server/Cargo.toml")).unwrap();
    assert!(!srv_toml.contains("aoclang-rt-alloc"), "{srv_toml}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn item_125_explicit_missing_project_path_fails_instead_of_cwd_fallback() {
    let dir = temp_dir("p125");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("aoclang.toml"),
        "[package]\nname = \"p125\"\nprofile = \"core\"\n[targets.server]\nentry = \"src/main.aoc\"\n[targets.frontend]\nentry = \"src/main.aoc\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.aoc"), "fn main():\n    pass\n").unwrap();

    for args in [
        vec!["dev", "--fullstack", "--dry-run", "nonexistent_subdir"],
        vec!["bundle", "--target", "linux", "nonexistent_subdir"],
        vec!["bundle", "--target", "android", "nonexistent_subdir"],
    ] {
        let out = Command::new(aoclangc_bin())
            .current_dir(&dir)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected rc=2 for {args:?}, got {:?}",
            out.status.code()
        );
    }

    let _ = fs::remove_dir_all(&dir);
}
