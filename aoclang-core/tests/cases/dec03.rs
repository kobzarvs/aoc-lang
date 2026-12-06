//! Регрессии из ревью рабочей копии от 3 декабря.
use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "dataset_scalar_evaluated_once",
        r#"common:
    counter = [0]
    fn step():
        counter[0] += 1
        return counter[0]
part1:
    x = 10
    print([2, 3] * x, x - [2, 3])
    print([9, 11] < x, x < [9, 11])
    print([10, 10] + (step() if true else 0))
    print((step() if true else 0) < [1, 3])
    xs = [1]
    xs.pop()
    print(xs + (step() if true else 0), counter[0])
    print((step() if true else 0) - [step()])
"#,
        "[20, 30] [8, 7]\n[true, false] [false, true]\n[11, 11]\n[false, true]\n[] 3\n[-1]\n",
    ),
    Program::new(
        "range_index_and_value",
        r#"part1:
    for i, x in range(5, 7):
        print(i, x)
    print([(i, x) for i, x in range(-2, 1)])
    print([(i, x) for i, x in range(7, 5)])
    for _, x in range(5, 8):
        if x == 6:
            continue
        print(x)
"#,
        "0 5\n1 6\n[(0, -2), (1, -1), (2, 0)]\n[]\n5\n7\n",
    ),
    Program::new(
        "null_comparison_evaluates_operand",
        r#"part1:
    fn step():
        print(42)
        return 1
    print((step() if true else 0) == null)
    print(null != (step() if true else 0))
    assert (step() if true else 0) != null
"#,
        "42\nfalse\n42\ntrue\n42\n",
    ),
    Program::new(
        "null_comparison_checks_index",
        "part1:\n    xs = [1]\n    print(xs[5] == null)\n",
        "",
    )
    .stops_with("строка 3: индекс 5 вне списка длины 1"),
    Program::new(
        "assert_null_checks_index",
        "part1:\n    xs = [1]\n    assert xs[5] != null\n",
        "",
    )
    .stops_with("строка 3: индекс 5 вне списка длины 1"),
    Program::new(
        "loop_binding_distinct_from_user_name",
        r#"part1:
    x_aoc1 = 99
    for x in [1, 2]:
        print(x, x_aoc1)
    print(x_aoc1)
"#,
        "1 99\n2 99\n99\n",
    ),
    Program::new(
        "rotation_reads_own_arguments",
        r#"part1:
    xs = [1, 2, 3]
    xs.rotate!(xs[0])
    print(xs)
    roll!(xs, xs[1], dir=xs[2])
    print(xs)
    rows = [["ab", "cd", "ef"]]
    print(rotate_to!(rows[0], rows[0][1]), rows)
    ring = "abc"
    print(ring.roll_to!(ring[1]), ring)
"#,
        "[2, 3, 1]\n[2, 3, 1]\n1 [[\"cd\", \"ef\", \"ab\"]]\n1 bca\n",
    ),
    Program::new(
        "mean_and_gcd_integer_limits",
        r#"part1:
    n = 9000000000000000000
    print(mean([n, n]) == 9e18, mean([-n, -n]) == -9e18)
    print(mean([-9223372036854775808, 9223372036854775807]))
    print(gcd(-9223372036854775808, -1), gcd(2, -9223372036854775808))
"#,
        "true true\n-0.5\n1 2\n",
    ),
    Program::new(
        "gcd_overflow_has_call_line",
        "part1:\n    print(gcd(-9223372036854775808, 0))\n",
        "",
    )
    .stops_with("строка 2: gcd: результат не помещается"),
    Program::new(
        "const_in_while_declared_once",
        "const:\n    while true:\n        VAL = 5\n        break\npart1:\n    print(VAL)\n",
        "5\n",
    ),
    Program::new(
        "axis_constant_keywords_usage",
        r#"part1:
    print(X, Y, Z, X + Y + Z)
    p2 = (10, 20)
    p3 = (10, 20, 30)
    het = ("ok", 42, true)
    print(p2[X], p2[Y], p3[X], p3[Y], p3[Z])
    print(het[X].upper(), het[Y] + 1, het[Z])
    xs = [100, 200, 300]
    xs[X] += 5
    xs[Z] = 333
    print(xs[X], xs[Y], xs[Z], "abc"[Z])
    g = Grid("ab\ncd")
    print(g[X, Y], g[Y, X])
    b = Box((1, 2, 3), (4, 5, 6))
    print(b.lo[X], b.lo[Y], b.hi[Z])
    pts = [(3, 1), (1, 9), (2, 4)]
    print(pts.sorted(key=p => p[X]), pts |>> it[Y])
    print([a for a in X..=Z], 1.5 + Y)
    labels = []
    for v in [-1, 0, 1, 2, 3]:
        match v:
            case -Y => labels.append("neg")
            case X => labels.append("x")
            case Y..=Z => labels.append("yz")
            case _ => labels.append("other")
    print(labels)
    hit = match "axis=2" {
        parse("axis={int}", Z) => "z",
        _ => "no",
    }
    x = 7
    y = 8
    z = 9
    print(hit, x + y + z)
"#,
        "0 1 2 3\n10 20 10 20 30\nOK 43 true\n105 200 333 c\nc b\n1 2 6\n[(1, 9), (2, 4), (3, 1)] [1, 9, 4]\n[0, 1, 2] 2.5\n[\"neg\", \"x\", \"yz\", \"yz\", \"other\"]\nz 24\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "distinct_const_declarations",
        source: "const:\n    while true:\n        VAL = 5\n        break\n    VAL = 6\npart1:\n    print(VAL)\n",
        messages: &["строка 5: константа «VAL» уже определена"],
    },
    Broken {
        name: "axis_const_tuple_out_of_bounds",
        source: "part1:\n    print((10, 20)[Z])\n",
        messages: &["строка 2: в кортеже из 2 элементов нет элемента с номером 2"],
    },
    Broken {
        name: "axis_const_assign_rejected",
        source: "part1:\n    X = 5\n",
        messages: &[
            "строка 2: слева от «=» может стоять только имя, элемент контейнера или кортеж имён",
        ],
    },
    Broken {
        name: "axis_const_const_section_rejected",
        source: "const:\n    Y = 1\npart1:\n    print(Y)\n",
        messages: &[
            "строка 2: слева от «=» может стоять только имя, элемент контейнера или кортеж имён",
        ],
    },
    Broken {
        name: "axis_const_for_var_rejected",
        source: "part1:\n    for Z in 0..3:\n        pass\n",
        messages: &["строка 2: ожидался имя или кортеж имён, а найден «Z»"],
    },
    Broken {
        name: "axis_const_fn_param_rejected",
        source: "part1:\n    fn f(Y):\n        return Y\n",
        messages: &["строка 2: ожидался имя, а найден «Y»"],
    },
    Broken {
        name: "axis_const_if_let_rejected",
        source: "part1:\n    if X = [1].find(v => v > 0):\n        print(X)\n",
        messages: &["строка 2: ожидался имя или кортеж имён, а найден «X»"],
    },
    Broken {
        name: "empty_rotate_needs_element_type",
        source: "part1:\n    print(rotate([], 1))\n",
        messages: &["строка 2: не удалось вывести тип элемента списка в rotate"],
    },
    Broken {
        name: "empty_abs_needs_element_type",
        source: "part1:\n    print(abs([]))\n",
        messages: &["строка 2: не удалось вывести тип элемента списка в abs"],
    },
    Broken {
        name: "empty_flatten_needs_element_type",
        source: "part1:\n    print(flatten([]))\n",
        messages: &["строка 2: не удалось вывести тип элемента списка в flatten"],
    },
    Broken {
        name: "lambda_param_direct_mutation_rejected",
        source: "part1:\n    f = (ys, v) => ys.append(v)\n    xs = [1]\n    f(xs, 2)\n",
        messages: &[
            "строка 2: параметр «ys» стрелочной функции нельзя изменять на месте — используйте обычную функцию fn",
        ],
    },
    Broken {
        name: "lambda_param_indirect_mutation_rejected",
        source: "part1:\n    fn push(a, v):\n        a.append(v)\n    f = (ys, v) => push(ys, v)\n    xs = [1]\n    f(xs, 2)\n",
        messages: &[
            "строка 4: параметр «ys» стрелочной функции нельзя передавать в «push», которая меняет аргумент — используйте обычную функцию fn",
        ],
    },
    Broken {
        name: "inline_callback_mutating_borrowed_receiver_rejected",
        source: "part1:\n    xs = [1, 2]\n    print(xs.filter(x => xs.pop() > 0))\n",
        messages: &[
            "строка 3: нельзя изменять контейнер «xs» внутри переданной ему стрелочной функции",
        ],
    },
];
