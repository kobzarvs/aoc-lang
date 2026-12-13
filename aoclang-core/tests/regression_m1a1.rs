use std::fs;
use std::path::PathBuf;

use aoclang_core::ast::Attr;
use aoclang_core::directives::{Language, Target, prepare};
use aoclang_core::hir::{
    HirType, lower_program_with_modules, verify_hir_ffi_and_lifetimes_with_modules,
};
use aoclang_core::infer;
use aoclang_core::lexer::{Tok, Token, lex, lex_with_profile};
use aoclang_core::map::AocMap;
use aoclang_core::meta::{
    AocMeta, ReprTargetKind, estimated_primitive_layout,
    estimated_primitive_layout_for_pointer_width, validate_repr,
};
use aoclang_core::module_graph::{
    load_module_graph_with_options, load_module_graph_with_overlay, module_path,
};
use aoclang_core::parser::{parse, parse_with_profile, parse_with_profile_offsets};
use aoclang_core::types::{Flex, Type, TypeTable};
use aoclang_core::{CompileOptions, CompileProfile, TargetSpec, compile_with_options};

fn check_hir_core(source: &str) -> Result<aoclang_core::hir::HirProgram, Vec<String>> {
    let opts = CompileOptions::for_profile(CompileProfile::Core);
    let tokens = lex_with_profile(source, opts.profile).map_err(|e| vec![e.message])?;
    let mut program = parse_with_profile(&tokens, opts.profile).map_err(|e| vec![e.message])?;
    let graph = load_module_graph_with_options(&mut program, &opts, None)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    let analysis = infer::analyze_with_options(&program, &opts, &graph)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    let hir =
        lower_program_with_modules(&program, &graph.modules, &analysis, &analysis.param_modes);
    verify_hir_ffi_and_lifetimes_with_modules(&program, &graph.modules, &hir, &analysis, &opts)
        .map_err(|es| es.into_iter().map(|e| e.message).collect::<Vec<_>>())?;
    Ok(hir)
}

#[test]
fn m1a1_p0_04_deadcode_template_arg_lowers_without_panic() {
    let src = "\
fn main():
    return
    s = \"1\"
    print(s.parse(\"{int}\"))
";
    let hir = check_hir_core(src).expect("deadcode TemplateArg should lower cleanly in HIR");
    let main_fn = hir.modules[0]
        .functions
        .iter()
        .find(|f| f.name == "main")
        .expect("main fn");
    let has_str_arg = format!("{:?}", main_fn.body).contains("Str(\"{int}\")");
    assert!(
        has_str_arg,
        "unresolved TemplateArg should lower as string literal: {:?}",
        main_fn.body
    );
}

#[test]
fn m1a1_p0_05_occurs_check_follows_links_and_guards_null_opt_rebind() {
    // 1) fn f(x): y = [x]; x = [y] via full frontend
    let src = "\
fn f(x):
    y = [x]
    x = [y]
";
    let errs =
        check_hir_core(src).expect_err("cyclic type should be rejected without stack overflow");
    assert!(
        errs.iter().any(|m| m.contains("бесконечный тип")),
        "expected infinite type error, got {errs:?}"
    );

    // 2) Direct TypeTable Null/Opt rebind occurs check
    let mut table = TypeTable::new();
    let x = table.fresh();
    let y = table.fresh();
    table.unify(&x, &Type::Null).unwrap();
    table.unify(&y, &Type::List(Box::new(x.clone()))).unwrap();
    let err = table.unify(&x, &y).unwrap_err();
    assert_eq!(err.0, "бесконечный тип");

    // 3) Opt(x) unified with List(x)
    let mut t2 = TypeTable::new();
    let a = t2.fresh();
    let opt_a = Type::Opt(Box::new(a.clone()));
    let list_a = Type::List(Box::new(a));
    let err2 = t2.unify(&opt_a, &list_a).unwrap_err();
    assert_eq!(err2.0, "бесконечный тип");
}

#[test]
fn m1a1_p1_06_pending_gt_token_lookahead_and_rollback() {
    let src = "\
fn f(x: List<List<int>>?) -> Result<List<List<int>>, str>:
    if v = x:
        return Ok(v)
    return Err(\"none\")

fn g(x: int) -> int:
    y = x |> ((it as List<List<int>>?) ?? [])
    return len(y)
";
    let opts = CompileOptions::for_profile(CompileProfile::Core);
    let tokens = lex_with_profile(src, opts.profile).unwrap();
    let prog = parse_with_profile(&tokens, opts.profile).expect("nested >>? and >>, should parse");
    assert_eq!(prog.items.len(), 2);

    // Verify List<List<int>>? is Opt(List<List<int>>), not List<List<int>?>
    let src_opt = "\
fn f(x: List<List<int>>?) -> int:
    if v = x:
        return v[0][0] + 1
    return 0
";
    assert!(check_hir_core(src_opt).is_ok());

    // Verify rollback in pipe_rhs preserves/restores pending_gt
    let src_pipe = "\
fn h(xs: List<List<int>>) -> int:
    return xs |> (it as List<List<int>>).len()
";
    let toks_p = lex_with_profile(src_pipe, opts.profile).unwrap();
    assert!(parse_with_profile(&toks_p, opts.profile).is_ok());
}

#[test]
fn m1a1_p0_07_and_p3_179_json_parsers_strictness_and_depth() {
    // map.rs: [} must return Err quickly, not hang/OOM
    for bad in [
        "[}",
        r#"{"a": 1 "b": 2}"#,
        r#"{"spans": [1,,2]}"#,
        r#"{"a": 1,}"#,
        r#"{"a": foo}"#,
        r#"{"a": -}"#,
        r#"{"schema_version": 1} trailing"#,
    ] {
        assert!(
            AocMap::from_json(bad).is_err(),
            "map.rs should reject invalid JSON: {bad}"
        );
    }

    // map.rs depth limit
    let deep_map = format!("{}{}", "[".repeat(100), "]".repeat(100));
    assert!(AocMap::from_json(&deep_map).is_err());

    // meta.rs depth limit
    let deep_meta = format!("{}{}", "[".repeat(100), "]".repeat(100));
    assert!(AocMeta::from_json(&deep_meta).is_err());

    // meta.rs #179: \b, \f, UTF-16 surrogate pairs, reject \u+00a
    let valid_meta_json = r#"{
        "schema_version": 1,
        "module_name": "m\b\f\ud83d\ude00",
        "profile": "core",
        "effects": {"is_no_std": false, "uses_alloc": true, "uses_float": false, "can_panic": false, "is_unsafe": false, "is_async": false, "server_only": false},
        "consts": [],
        "fns": [],
        "structs": [],
        "enums": [],
        "type_aliases": [],
        "layouts": []
    }"#;
    let parsed =
        AocMeta::from_json(valid_meta_json).expect("valid meta with \\b\\f and surrogate pair");
    assert_eq!(parsed.module_name, "m\x08\x0c😀");

    let bad_hex_meta = valid_meta_json.replace(r"\ud83d\ude00", r"\u+00a");
    assert!(AocMeta::from_json(&bad_hex_meta).is_err());

    let unpaired_surrogate = valid_meta_json.replace(r"\ud83d\ude00", r"\ud83d");
    assert!(AocMeta::from_json(&unpaired_surrogate).is_err());
}

#[test]
fn m1a1_p0_08_parser_recursion_depth_limits() {
    // 1) Deeply nested type expression (*const *const ... int)
    let deep_ptr_type = format!("fn f(x: {}int):\n    pass\n", "*const ".repeat(200));
    let toks = lex_with_profile(&deep_ptr_type, CompileProfile::Core).unwrap();
    assert!(parse_with_profile(&toks, CompileProfile::Core).is_err());

    // 2) Deeply nested when items
    let mut deep_when = String::new();
    for i in 0..80 {
        deep_when.push_str(&"    ".repeat(i));
        deep_when.push_str("when target(unix):\n");
    }
    deep_when.push_str(&"    ".repeat(80));
    deep_when.push_str("const X = 1\n");
    let toks_w = lex_with_profile(&deep_when, CompileProfile::Core).unwrap();
    assert!(parse_with_profile(&toks_w, CompileProfile::Core).is_err());

    // 3) Deeply nested when cond (all(all(...)))
    let deep_cond = format!(
        "when target({}unix{}):\n    const X = 1\n",
        "all(".repeat(60),
        ")".repeat(60)
    );
    // Construct raw tokens directly to bypass lexer's MAX_NESTING=32 bracket cap
    let mut raw_toks = vec![
        Token {
            tok: Tok::Kw("when"),
            line: 1,
            col: 1,
        },
        Token {
            tok: Tok::Ident("target".into()),
            line: 1,
            col: 6,
        },
        Token {
            tok: Tok::Punct("("),
            line: 1,
            col: 12,
        },
    ];
    for _ in 0..60 {
        raw_toks.push(Token {
            tok: Tok::Ident("all".into()),
            line: 1,
            col: 13,
        });
        raw_toks.push(Token {
            tok: Tok::Punct("("),
            line: 1,
            col: 16,
        });
    }
    raw_toks.push(Token {
        tok: Tok::Ident("unix".into()),
        line: 1,
        col: 17,
    });
    for _ in 0..60 {
        raw_toks.push(Token {
            tok: Tok::Punct(")"),
            line: 1,
            col: 21,
        });
    }
    raw_toks.push(Token {
        tok: Tok::Punct(")"),
        line: 1,
        col: 22,
    });
    raw_toks.push(Token {
        tok: Tok::Punct(":"),
        line: 1,
        col: 23,
    });
    raw_toks.push(Token {
        tok: Tok::Newline,
        line: 1,
        col: 24,
    });
    raw_toks.push(Token {
        tok: Tok::Indent,
        line: 2,
        col: 1,
    });
    raw_toks.push(Token {
        tok: Tok::Kw("const"),
        line: 2,
        col: 5,
    });
    raw_toks.push(Token {
        tok: Tok::Ident("X".into()),
        line: 2,
        col: 11,
    });
    raw_toks.push(Token {
        tok: Tok::Punct("="),
        line: 2,
        col: 13,
    });
    raw_toks.push(Token {
        tok: Tok::Int("1".into()),
        line: 2,
        col: 15,
    });
    raw_toks.push(Token {
        tok: Tok::Newline,
        line: 2,
        col: 16,
    });
    raw_toks.push(Token {
        tok: Tok::Dedent,
        line: 2,
        col: 16,
    });
    raw_toks.push(Token {
        tok: Tok::Eof,
        line: 3,
        col: 1,
    });
    assert!(
        parse_with_profile(&raw_toks, CompileProfile::Core).is_err(),
        "{deep_cond}"
    );

    // 4) Deeply nested pattern_primary ((((x)))) bypassing lexer bracket cap
    let mut pat_toks = vec![
        Token {
            tok: Tok::Ident("part1".into()),
            line: 1,
            col: 1,
        },
        Token {
            tok: Tok::Punct(":"),
            line: 1,
            col: 6,
        },
        Token {
            tok: Tok::Newline,
            line: 1,
            col: 7,
        },
        Token {
            tok: Tok::Indent,
            line: 2,
            col: 1,
        },
        Token {
            tok: Tok::Kw("for"),
            line: 2,
            col: 5,
        },
    ];
    for _ in 0..60 {
        pat_toks.push(Token {
            tok: Tok::Punct("("),
            line: 2,
            col: 9,
        });
    }
    pat_toks.push(Token {
        tok: Tok::Ident("x".into()),
        line: 2,
        col: 10,
    });
    for _ in 0..60 {
        pat_toks.push(Token {
            tok: Tok::Punct(")"),
            line: 2,
            col: 11,
        });
    }
    pat_toks.extend([
        Token {
            tok: Tok::Kw("in"),
            line: 2,
            col: 13,
        },
        Token {
            tok: Tok::Ident("xs".into()),
            line: 2,
            col: 16,
        },
        Token {
            tok: Tok::Punct(":"),
            line: 2,
            col: 18,
        },
        Token {
            tok: Tok::Newline,
            line: 2,
            col: 19,
        },
        Token {
            tok: Tok::Indent,
            line: 3,
            col: 1,
        },
        Token {
            tok: Tok::Kw("pass"),
            line: 3,
            col: 9,
        },
        Token {
            tok: Tok::Newline,
            line: 3,
            col: 13,
        },
        Token {
            tok: Tok::Dedent,
            line: 3,
            col: 13,
        },
        Token {
            tok: Tok::Dedent,
            line: 3,
            col: 13,
        },
        Token {
            tok: Tok::Eof,
            line: 4,
            col: 1,
        },
    ]);
    assert!(parse(&pat_toks).is_err());

    // 5) Deeply nested assign_targets (((x))) = 1 bypassing lexer bracket cap
    let mut assign_toks = vec![
        Token {
            tok: Tok::Ident("part1".into()),
            line: 1,
            col: 1,
        },
        Token {
            tok: Tok::Punct(":"),
            line: 1,
            col: 6,
        },
        Token {
            tok: Tok::Newline,
            line: 1,
            col: 7,
        },
        Token {
            tok: Tok::Indent,
            line: 2,
            col: 1,
        },
    ];
    for _ in 0..60 {
        assign_toks.push(Token {
            tok: Tok::Punct("("),
            line: 2,
            col: 5,
        });
    }
    assign_toks.push(Token {
        tok: Tok::Ident("x".into()),
        line: 2,
        col: 6,
    });
    assign_toks.push(Token {
        tok: Tok::Punct(","),
        line: 2,
        col: 7,
    });
    assign_toks.push(Token {
        tok: Tok::Ident("y".into()),
        line: 2,
        col: 8,
    });
    for _ in 0..60 {
        assign_toks.push(Token {
            tok: Tok::Punct(")"),
            line: 2,
            col: 9,
        });
    }
    assign_toks.extend([
        Token {
            tok: Tok::Punct("="),
            line: 2,
            col: 11,
        },
        Token {
            tok: Tok::Int("1".into()),
            line: 2,
            col: 13,
        },
        Token {
            tok: Tok::Newline,
            line: 2,
            col: 14,
        },
        Token {
            tok: Tok::Dedent,
            line: 2,
            col: 14,
        },
        Token {
            tok: Tok::Eof,
            line: 3,
            col: 1,
        },
    ]);
    assert!(parse(&assign_toks).is_err());
}

#[test]
fn m1a1_p1_s9_1_it_rejected_in_typed_assign() {
    for bad in [
        "part1:\n    it: i64 = 1\n    print(it)\n",
        "part1:\n    let it: i64 = 1\n    print(it)\n",
        "part1:\n    let it = 1\n    print(it)\n",
    ] {
        let toks = lex(bad).unwrap();
        assert!(parse(&toks).is_err(), "expected error for:\n{bad}");
    }
}

#[test]
fn m1a1_p2_74_opt_bind_char_lit_and_int_bounds() {
    // 1) char? = "a" and &str? = "a"
    let src = "\
fn main():
    c: char? = \"a\"
    s: &str? = \"a\"
    print(c, s)
";
    assert!(check_hir_core(src).is_ok());

    // 2) Opt<Var> with overflowing integer literal must check bounds
    let mut table = TypeTable::new();
    let lit = table.fresh_flex(Flex::IntLit {
        neg: false,
        mag: (i64::MAX as u128) + 1,
    });
    let var = table.fresh();
    let err = table.unify(&lit, &Type::Opt(Box::new(var))).unwrap_err();
    assert!(
        err.0.contains("не помещается"),
        "unexpected error: {}",
        err.0
    );
}

#[test]
fn m1a1_p2_75_pipe_rhs_follow_set_try_as_cmp() {
    let src = "\
fn f(x: int) -> Result<int, str>:
    return Ok(x + 1)

fn g(x: int) -> Result<bool, str>:
    a = x |> (f(it))? |> (it + 1) as f64
    b = x |> (it) == 5
    return Ok(a > 0.0 and b)
";
    assert!(check_hir_core(src).is_ok());
}

#[test]
fn m1a1_p2_76_struct_lit_brace_allows_core_keywords() {
    let src = "\
struct Event:
    type: int
    let: int

fn main():
    e = Event { type: 1, let: 2 }
    print(e.type, e.let)
";
    assert!(check_hir_core(src).is_ok());
}

#[test]
fn m1a1_p2_77_bracket_matching_macro_args_and_attrs() {
    // 1) Lexer rejects mismatched brackets
    assert!(lex("x = (1]\n").is_err());
    assert!(lex("x = [1}\n").is_err());
    assert!(lex("x = {1)\n").is_err());

    // 2) collect_raw_macro_args rejects mismatched tokens bypassing lexer
    let raw_macro_bad = vec![
        Token {
            tok: Tok::Kw("const"),
            line: 1,
            col: 1,
        },
        Token {
            tok: Tok::Ident("X".into()),
            line: 1,
            col: 7,
        },
        Token {
            tok: Tok::Punct("="),
            line: 1,
            col: 9,
        },
        Token {
            tok: Tok::Ident("vec".into()),
            line: 1,
            col: 11,
        },
        Token {
            tok: Tok::Punct("!"),
            line: 1,
            col: 14,
        },
        Token {
            tok: Tok::Punct("("),
            line: 1,
            col: 15,
        },
        Token {
            tok: Tok::Punct("]"),
            line: 1,
            col: 16,
        },
        Token {
            tok: Tok::Newline,
            line: 1,
            col: 17,
        },
        Token {
            tok: Tok::Eof,
            line: 2,
            col: 1,
        },
    ];
    assert!(parse_with_profile(&raw_macro_bad, CompileProfile::Core).is_err());

    // 3) parse_attrs preserves [a, b] and {a, b} inside attribute args
    let attr_src = "\
@cfg(any([1, 2], {3, 4}))
struct S:
    x: int
";
    let toks = lex_with_profile(attr_src, CompileProfile::Core).unwrap();
    let prog = parse_with_profile(&toks, CompileProfile::Core).unwrap();
    let aoclang_core::ast::TopItem::Struct(s) = &prog.items[0] else {
        panic!("expected struct");
    };
    assert_eq!(s.attrs[0].args, vec!["any([1,2],{3,4})"]);
}

#[test]
fn m1a1_p2_78_module_path_lexical_norm_and_symlink_overlay_cycle() {
    // Lexical normalization across non-existent directories
    let norm = module_path(std::path::Path::new(
        "/nonexistent_root_m1a1/a/missing/../b.aoc",
    ));
    assert_eq!(norm, PathBuf::from("/nonexistent_root_m1a1/a/b.aoc"));

    #[cfg(unix)]
    {
        let tmp = std::env::temp_dir().join(format!("aoc_m1a1_p78_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let real_dir = tmp.join("real");
        let sym_dir = tmp.join("sym");
        fs::create_dir_all(&real_dir).unwrap();
        std::os::unix::fs::symlink(&real_dir, &sym_dir).unwrap();

        let entry_sym = sym_dir.join("unsaved_a.aoc");
        let b_real = real_dir.join("b.aoc");

        let entry_src = "import ./b\nfn main():\n    pass\n";
        let b_src = "import ./unsaved_a\n";

        let toks = lex_with_profile(entry_src, CompileProfile::Core).unwrap();
        let mut prog = parse_with_profile(&toks, CompileProfile::Core).unwrap();
        let opts = CompileOptions::for_profile(CompileProfile::Core);

        let entry_canon = module_path(&entry_sym);
        let b_canon = module_path(&b_real);

        let res = load_module_graph_with_overlay(&mut prog, &opts, Some(&entry_sym), &mut |p| {
            let np = module_path(p);
            if np == entry_canon {
                Some(entry_src.to_string())
            } else if np == b_canon {
                Some(b_src.to_string())
            } else {
                None
            }
        });
        let _ = fs::remove_dir_all(&tmp);
        let errs = res.expect_err("symlinked unsaved cycle must be detected");
        assert!(
            errs.iter().any(|e| e.message.contains("цикл импорта")),
            "expected import cycle error, got: {errs:?}"
        );
    }
}

#[test]
fn m1a1_p1_79_scoped_borrow_recursive_and_enum_union() {
    // 1) HirType::is_scoped_borrow recursion
    assert!(
        HirType::Array {
            elem: Box::new(HirType::StrSlice),
            len: 1
        }
        .is_scoped_borrow()
    );
    assert!(HirType::Dict(Box::new(HirType::Int), Box::new(HirType::StrSlice)).is_scoped_borrow());
    assert!(HirType::Future(Box::new(HirType::StrSlice)).is_scoped_borrow());
    assert!(
        HirType::Struct {
            id: 0,
            args: vec![HirType::StrSlice]
        }
        .is_scoped_borrow()
    );
    assert!(
        HirType::Enum {
            id: 0,
            args: vec![HirType::StrSlice]
        }
        .is_scoped_borrow()
    );

    // 2) enum E: A(&str)
    let enum_src = "\
enum E:
    A(&str)
";
    let errs = check_hir_core(enum_src).expect_err("enum holding &str must fail HIR verification");
    assert!(errs.iter().any(|m| m.contains("E_SCOPED_BORROW_ESCAPE")));

    // 3) union U: s: &str
    let union_src = "\
@repr(C)
union U:
    s: &str
    n: i64
";
    let errs_u =
        check_hir_core(union_src).expect_err("union holding &str must fail HIR verification");
    assert!(errs_u.iter().any(|m| m.contains("E_SCOPED_BORROW_ESCAPE")));

    // 4) fn leak_arr() -> [&str; 1]
    let arr_src = "\
fn leak_arr() -> [&str; 1]:
    return [\"a\"]
";
    let errs_a =
        check_hir_core(arr_src).expect_err("returning [&str; 1] without borrow input must fail");
    assert!(
        errs_a.iter().any(|m| m.contains("E_SCOPED_BORROW_ESCAPE")),
        "expected E_SCOPED_BORROW_ESCAPE, got {errs_a:?}"
    );
}

#[test]
fn m1a1_p2_80_pointer_width_layout_and_target32() {
    assert_eq!(estimated_primitive_layout(&Type::StrSlice), Some((16, 8)));
    assert_eq!(
        estimated_primitive_layout_for_pointer_width(&Type::StrSlice, 4),
        Some((8, 4))
    );
    assert_eq!(
        estimated_primitive_layout_for_pointer_width(&Type::Usize, 4),
        Some((4, 4))
    );
    assert_eq!(
        estimated_primitive_layout_for_pointer_width(&Type::Isize, 4),
        Some((4, 4))
    );
    assert_eq!(
        estimated_primitive_layout_for_pointer_width(
            &Type::Ptr {
                mutable: false,
                inner: Box::new(Type::U8)
            },
            4
        ),
        Some((4, 4))
    );
    assert_eq!(
        estimated_primitive_layout_for_pointer_width(&Type::NonNull(Box::new(Type::U8)), 4),
        Some((4, 4))
    );

    // TargetSpec { pointer_width: 32, .. } compilation check
    let src = "\
when target(pointer_width = \"32\"):
    const PTR_BITS = 32
else:
    const PTR_BITS = 64

fn main():
    assert PTR_BITS == 32
";
    let mut opts = CompileOptions::for_profile(CompileProfile::Core);
    opts.target = TargetSpec {
        pointer_width: 32,
        ..TargetSpec::host()
    };
    let art = compile_with_options("t32", src, &opts).expect("32-bit target should compile");
    assert!(art.rust_code.contains("32"));
}

#[test]
fn m1a1_p2_81_directives_and_s9_unchanged_template_define() {
    // 1) extern "C" fn does not escalate @server to whole file
    let src = "\
@server
pub extern \"C\" fn svc():
    pass

fn client_fn():
    pass
";
    let prep = prepare(src, Language::Aoc).unwrap();
    assert_eq!(prep.placement.target("svc"), Target::Server);
    assert_eq!(prep.placement.target("client_fn"), Target::Auto);

    // 2) VBA Property Get/Let/Set and Rem comments
    let vba = "\
#define VAL 42
' @server
Rem\tcomment before property
Rem
Public Property Get MyProp()
    MyProp = VAL
End Property
Public Function Other()
    Rem\tVAL should not expand here
    Other = 1
End Function
";
    let prep_vba = prepare(vba, Language::Vba).unwrap();
    assert_eq!(prep_vba.placement.target("myprop"), Target::Server);
    assert_eq!(prep_vba.placement.target("other"), Target::Auto);
    assert!(prep_vba.source.contains("Rem\tVAL should not expand here"));
    assert!(prep_vba.source.contains("MyProp = 42"));

    // 3) #define NAME//comment
    let def_comment = "\
#define FLAG//trailing comment
#ifdef FLAG
ok = 1
#endif
";
    let prep_def = prepare(def_comment, Language::Aoc).unwrap();
    assert!(prep_def.source.contains("ok = 1"));

    // 4) Must remain unchanged: #define N 5 inside "{N}" stays unexpanded
    let tpl = "\
#define N 5
part1:
    print(\"{N}\")
";
    let prep_tpl = prepare(tpl, Language::Aoc).unwrap();
    assert!(
        prep_tpl.source.contains("\"{N}\""),
        "#define must not expand inside string interpolation: {}",
        prep_tpl.source
    );
}

#[test]
fn m1a1_p2_82_pinned_move_in_cast_and_assign_targets() {
    let src_cast = "\
@pinned
struct P:
    x: int

fn main():
    p = P { x: 1 }
    q = p as P
";
    let errs = check_hir_core(src_cast).expect_err("p as P must trigger E_PINNED_MOVE");
    assert!(errs.iter().any(|m| m.contains("E_PINNED_MOVE")));

    let src_target = "\
@pinned
struct P:
    x: int

fn main():
    p = P { x: 1 }
    arr = [0]
    arr[do { r = p; 0 }] = 2
";
    let errs_t = check_hir_core(src_target).expect_err("Assign.targets must trigger E_PINNED_MOVE");
    assert!(errs_t.iter().any(|m| m.contains("E_PINNED_MOVE")));
}

#[test]
fn m1a1_p3_180_imported_module_file_id_distinct_from_root() {
    let tmp = std::env::temp_dir().join(format!("aoc_m1a1_p180_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let entry = tmp.join("main.aoc");
    let sub = tmp.join("sub.aoc");
    fs::write(&sub, "pub fn helper() -> int:\n    return 1\n").unwrap();
    let entry_src = "import ./sub\nfn main():\n    print(sub::helper())\n";
    fs::write(&entry, entry_src).unwrap();

    let opts = CompileOptions::for_profile(CompileProfile::Core);
    let toks = lex_with_profile(entry_src, opts.profile).unwrap();
    let mut prog = parse_with_profile(&toks, opts.profile).unwrap();
    let graph = load_module_graph_with_options(&mut prog, &opts, Some(&entry)).unwrap();
    let analysis = infer::analyze_with_options(&prog, &opts, &graph).unwrap();
    let hir = lower_program_with_modules(&prog, &graph.modules, &analysis, &analysis.param_modes);
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(hir.modules.len(), 2);
    assert_eq!(hir.modules[0].file_id, 0);
    assert_eq!(hir.modules[1].file_id, 1);
}

#[test]
fn m1a1_p3_181_hex_escape_rejects_plus_sign() {
    assert!(lex("s = \"\\x+a\"\n").is_err());
    assert!(lex("s = \"\\x41\"\n").is_ok());
}

#[test]
fn m1a1_upstream_contracts_parse_offsets_and_unit_enum_repr() {
    // 1) parse_with_profile_offsets is public
    let toks = lex_with_profile("fn f() -> int:\n    return 1\n", CompileProfile::Core).unwrap();
    let (prog, next_expr, next_stmt) =
        parse_with_profile_offsets(&toks, CompileProfile::Core, 100, 200).unwrap();
    assert_eq!(prog.items.len(), 1);
    assert!(next_expr > 100);
    assert!(next_stmt > 200);

    // 2) UnitEnum vs Enum repr validation (#53)
    let attr = |args: &[&str]| {
        vec![Attr {
            line: 1,
            name: "repr".to_string(),
            args: args.iter().map(|s| s.to_string()).collect(),
        }]
    };
    assert!(validate_repr(ReprTargetKind::Enum, &attr(&["C", "u8"])).is_ok());
    assert!(validate_repr(ReprTargetKind::UnitEnum, &attr(&["C", "u8"])).is_err());
    assert!(validate_repr(ReprTargetKind::UnitEnum, &attr(&["C"])).is_ok());
    assert!(validate_repr(ReprTargetKind::UnitEnum, &attr(&["u8", "align(16)"])).is_ok());
    assert!(validate_repr(ReprTargetKind::UnitEnum, &attr(&["isize"])).is_ok());
    assert!(validate_repr(ReprTargetKind::UnitEnum, &attr(&["usize"])).is_ok());
}
