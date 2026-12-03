//! Поток инициализации в common, области видимости и необязательные параметры.

use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "review_snapshot_effects",
        r#"common:
    xs = [20, 42]
    fn change():
        xs[0] = 9
        return 0
part1:
    print(xs[change()], xs)
    match xs:
        case [head, ..]:
            xs[0] = 5
            print(head, xs)
    fn push(row):
        row.append(8)
    fn nested(q):
        push(q![0])
    rows = [[1]]
    nested(rows)
    if false:
        nested(null)
    print(rows)
"#,
        "20 [9, 42]\n9 [5, 42]\n[[1, 8]]\n",
    ),
    Program::new(
        "review_string_indices_and_rebinding",
        r#"part1:
    s = "aé😀"
    print([s[i] for i in range(len(s))])
    for row in ["aé", "ж😀"]:
        print([row[i] for i in range(len(row))])
    for i in range(len(s)):
        print(s[i], s[-1])
    for i in 0..2:
        print(s[0])
        s = "z"
    xs = [1, 2]
    for n in xs:
        if n == 1:
            xs.append(3)
        if n == 2:
            xs = [8]
        print(n)
    print(xs)
"#,
        "['a', 'é', '😀']\n['a', 'é']\n['ж', '😀']\na 😀\né 😀\n😀 😀\na\nz\n1\n2\n3\n[8]\n",
    ),
    Program::new(
        "review_integer_boundaries",
        "part1:\n    print(-9223372036854775808 % -1, lcm([-9223372036854775808, 0]))\n    print(round(-2.5), round(2.5), floor(-9223372036854775808.0))\n    print(min(key=x => -x, [1, 3]))\n",
        "0 0\n-3 3 -9223372036854775808\n3\n",
    ),
    Program::new(
        "review_assert_membership",
        "part1:\n    xs = [1, 2]\n    assert 5 in xs\n", "",
    ).stops_with("5 in [1, 2]"),
    Program::new(
        "review_assert_null",
        "part1:\n    p = Grid(\"abc\").find(\"X\")\n    assert p != null\n", "",
    ).stops_with("null != null"),
    Program::new(
        "review_lcm_overflow",
        "part1:\n    print(lcm([4294967294, 8589934587]))\n", "",
    ).stops_with("строка 2: lcm: результат не помещается"),
    Program::new(
        "review_abs_overflow",
        "part1:\n    print(abs([-9223372036854775808]))\n", "",
    ).stops_with("строка 2: abs: результат не помещается"),
    Program::new(
        "review_div_overflow",
        "part1:\n    print(divmod(-9223372036854775808, -1))\n", "",
    ).stops_with("строка 2: переполнение при делении"),
    Program::new(
        "review_round_overflow",
        "part1:\n    print(floor(1e30))\n", "",
    ).stops_with("строка 2: результат округления не помещается"),
    Program::new(
        "review_loop_constraints",
        r#"common:
    fn shift(xs):
        ys = []
        for x in xs:
            ys.append(x + 1)
        return ys
    fn symbols(s):
        for c in s:
            if c >= "0":
                print(c)
part1:
    print(shift([1.5, 2.5]))
    symbols("a7")
"#,
        "[2.5, 3.5]\na\n7\n",
    ),
    Program::new(
        "review_mutable_unwrap_and_iteration",
        r#"part1:
    fn add(q):
        q!.append(2)
    xs = [1]
    add(xs)
    if false:
        add(null)
    for x in xs:
        xs = [9]
        print(x)
    m = {"a": [1], "b": [2]}
    for k, v in m:
        m = {}
        v.append(9)
        print(k, v)
"#,
        "1\n2\na [1, 9]\nb [2, 9]\n",
    ),
    Program::new(
        "revision_optional_container_with_value_arg",
        r#"part1:
    xs = [4]
    fn add(v, a):
        if v != null:
            v.append(a)
    add(xs, xs[0])
    add(null, 5)
    print(xs)
"#,
        "[4, 4]\n",
    ),
    Program::new(
        "revision_forward_common_after_init",
        r#"common:
    fn one():
        return two()
    fn two():
        return size
    size = 8
    answer = one()
part1:
    print(answer)
"#,
        "8\n",
    ),
    Program::new(
        "revision_for_shadows_in_body",
        r#"common:
    n = 7
    fn f():
        print(n)
        for n in 0..2:
            n += 3
            print(n)
        return n
part1:
    print(f())
"#,
        "7\n3\n4\n7\n",
    ),
    Program::new(
        "revision_checked_string_parameter",
        r#"part1:
    fn valid(s):
        if s != null:
            return s.matches("x={int}")
        return false
    print(valid("x=8"), valid(null))
"#,
        "true false\n",
    ),
    Program::new(
        "revision_checked_list_parameter",
        r#"part1:
    xs = [1]
    add(xs)
    add(null)
    print(xs)
    fn add(v):
        if v != null:
            v.append(9)
"#,
        "[1, 9]\n",
    ),
    Program::new(
        "revision_optional_container_with_context",
        r#"common:
    total = [0]
    xs = [2]
    fn add(v):
        if v != null:
            total[0] += 1
            v.append(3)
part1:
    add(xs)
    add(null)
    print(xs, total)
"#,
        "[2, 3] [1]\n",
    ),
    Program::new(
        "revision_optional_container_index",
        r#"part1:
    nested = [[4],[5]]
    fn add(v):
        if v != null:
            v.append(3)
            return len(v)
        return 0
    print(add(nested[1]), add(null), nested)
"#,
        "2 0 [[4], [5, 3]]\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "review_mutating_arg_default",
        source: "part1:\n    fn add(xs):\n        xs.append(9)\n    m = {1:[4]}\n    add(m[1, default=[]])\n",
        messages: &["строка 5: результат чтения с default="],
    },
    Broken {
        name: "review_write_default",
        source: "part1:\n    m = {1: [1]}\n    m[1, default=[]].append(2)\n    m[2, default=[]][0] = 5\n",
        messages: &["строка 3: результат чтения с default=", "строка 4: результат чтения с default="],
    },
    Broken {
        name: "revision_early_common_through_call",
        source: r#"common:
    fn one():
        return two()
    fn two():
        return size
    answer = one()
    size = 8
part1:
    print(answer)
"#,
        messages: &[
            "строка 6: функция «one» использует общую переменную «size» до её присваивания",
        ],
    },
    Broken {
        name: "revision_early_common_loop_shadow",
        source: r#"common:
    fn actual():
        return size
    for size in 0..3:
        print(actual())
    size = 6
part1:
    print(size)
"#,
        messages: &[
            "строка 5: функция «actual» использует общую переменную «size» до её присваивания",
        ],
    },
    Broken {
        name: "revision_nullable_lambda_shadow",
        source: r#"part1:
    n = 10
    f = n => n + 1
    print(f(null), f(5))
"#,
        messages: &["строка 3: значение может оказаться null"],
    },
];
