//! Integration tests for С-06: deep recursive data safety in `aoclang-wasm`.

#[test]
fn deep_heap_recursive_struct_does_not_overflow_stack() {
    // Valid finite-size recursive type (`List<Node>`) built 50_000 levels deep:
    // tests build loop (O(1) fork_if_shared), equality, ordering, `sorted`, and iterative `Drop`.
    let src = r#"
struct Node:
    id: int
    children: List<Node>

part1:
    a = Node { id: 0, children: [] }
    for i in range(1, 50_001):
        a = Node { id: i, children: [a] }
    b = Node { id: 0, children: [] }
    for i in range(1, 50_001):
        b = Node { id: i, children: [b] }
    c = Node { id: 9, children: [] }
    for i in range(1, 50_001):
        c = Node { id: i, children: [c] }
    print(a == b, a == c, a < c)
    s = sorted([c, a])
    print(s[0] == a, s[1] == c)
"#;
    let res = aoclang_wasm::run_program_result("deep_ops", src, "", 2_000_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "true false true\ntrue true\n");
}

#[test]
fn deep_struct_print_hits_output_limit_cleanly_with_and_without_custom_show() {
    // 1. Default `try_show` path:
    //    - 300_000 deep with ~38 bytes/level (~11 MiB > 8 MiB) hits output limit cleanly without stack overflow.
    let src = r#"
struct Node:
    tag: str
    children: List<Node>

part1:
    n = Node { tag: "0123456789", children: [] }
    for i in range(0, 300_000):
        n = Node { tag: "0123456789", children: [n] }
    print(n)
"#;
    let res = aoclang_wasm::run_program_result("deep_print_300k", src, "", 5_000_000);
    assert!(!res.ok);
    let err = res.runtime_error.expect("expected runtime error");
    assert!(
        err.contains("превышен лимит объёма вывода"),
        "unexpected error: {err}"
    );

    // 2. Custom `eval_show_value` path (another type defines `to_str`, activating `custom_show_methods`).
    let custom_src = r#"
struct Tag:
    x: int

impl Tag:
    fn to_str(self) -> str:
        return "T"

struct Node:
    tag: str
    children: List<Node>

part1:
    t = Tag { x: 1 }
    n = Node { tag: "012345678901234567890123456789", children: [] }
    for i in range(0, 200_000):
        n = Node { tag: "012345678901234567890123456789", children: [n] }
    print(t)
    print(n)
"#;
    let res2 = aoclang_wasm::run_program_result("deep_print_custom", custom_src, "", 5_000_000);
    assert!(!res2.ok);
    let err2 = res2.runtime_error.expect("expected runtime error");
    assert!(
        err2.contains("превышен лимит объёма вывода"),
        "unexpected error: {err2}"
    );
}

#[test]
fn deep_struct_with_live_stateful_closure_is_fast_and_forks_iteratively() {
    // 1. Live stateful closure in scope does NOT make building a 50_000-deep closure-free struct O(N^2)
    //    or stack-overflow (`StructValue::may_have_stateful_closure` skips in O(1)).
    let fast_src = r#"
struct Node:
    children: List<Node>

common:
    base = 0
    inc = x => do { base += x; base }

part1:
    n = Node { children: [] }
    for i in range(0, 50_000):
        n = Node { children: [n] }
    print(inc(5), inc(10))
"#;
    let res_fast =
        aoclang_wasm::run_program_result("deep_with_live_closure", fast_src, "", 5_000_000);
    assert!(
        res_fast.ok,
        "{:?} {:?}",
        res_fast.diagnostics, res_fast.runtime_error
    );
    assert_eq!(res_fast.part1.unwrap().output, "5 15\n");

    // 2. Deep generic struct actually wrapping a stateful closure forks independently with zero recursion.
    let wrap_src = r#"
struct Boxed<F>:
    f: List<F>
    next: List<Boxed<F>>

common:
    base = 0
    inc = x => do { base += x; base }

part1:
    n = Boxed { f: [inc], next: [] }
    for i in range(0, 600):
        n = Boxed { f: [], next: [n] }
    copy = n
    cur1 = n
    while len(cur1.next) > 0:
        cur1 = cur1.next[0]
    cur2 = copy
    while len(cur2.next) > 0:
        cur2 = cur2.next[0]
    f1 = cur1.f[0]
    f2 = cur2.f[0]
    print(f1(5), f1(10), f2(7))
"#;
    let res = aoclang_wasm::run_program_result("deep_stateful_closure", wrap_src, "", 5_000_000);
    assert!(res.ok, "{:?} {:?}", res.diagnostics, res.runtime_error);
    assert_eq!(res.part1.unwrap().output, "5 15 7\n");
}
