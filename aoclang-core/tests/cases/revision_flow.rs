//! Поток инициализации в common, области видимости и необязательные параметры.

use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "stateful_closure_copied_with_common",
        r#"common:
    c = 5
    f = x => do { c += x; c }
    outer = x => f(x)
part1:
    print(f(1), f(2), c)
    copy = f
    print(copy(10), f(1), outer(1))
part2:
    print(c, f(10), c)
    print(outer(1))
"#,
        "6 8 5\n18 9 6\n5 15 5\n6\n",
    ),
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
        "part1:\n    xs = [1, 2]\n    assert 5 in xs\n",
        "",
    )
    .stops_with("5 in [1, 2]"),
    Program::new(
        "review_assert_null",
        "part1:\n    p = Grid(\"abc\").find(\"X\")\n    assert p != null\n",
        "",
    )
    .stops_with("null != null"),
    Program::new(
        "review_lcm_overflow",
        "part1:\n    print(lcm([4294967294, 8589934587]))\n",
        "",
    )
    .stops_with("строка 2: lcm: результат не помещается"),
    Program::new(
        "review_abs_overflow",
        "part1:\n    print(abs([-9223372036854775808]))\n",
        "",
    )
    .stops_with("строка 2: abs: результат не помещается"),
    Program::new(
        "review_div_overflow",
        "part1:\n    print(divmod(-9223372036854775808, -1))\n",
        "",
    )
    .stops_with("строка 2: переполнение при делении"),
    Program::new(
        "review_round_overflow",
        "part1:\n    print(floor(1e30))\n",
        "",
    )
    .stops_with("строка 2: результат округления не помещается"),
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
    Program::new(
        "inline_suites_and_postfix_if",
        r#"common:
    fn sq(x): return x * x
    fn safe_div(a, b):
        return 0 if b == 0
        return a / b
    fn classify(x):
        if x < 0: return -1
        elif x == 0: return 0
        else if x == 1:
            return 1
        else: return 2
    fn first_positive_pair(xs):
        for x in xs:
            return x, sq(x) if x > 0
        return null
    fn inc_if_present(v):
        return if v == null
        v.append(99)
    fn pick(a, b, flag):
        return (10 if a else 20) if flag
        return 30 if b else 40
part1:
    kept = []
    for i in 0..8:
        if i == 1: continue
        continue if i == 3
        pass if i == 2
        break if i == 6
        kept.append(i) if i != 4
    print(kept)

    total = 0
    for x in [-2, 0, 1, 5]: total += x if x > 0
    print(total)

    n = 4
    while n > 0: n -= 1
    print(n)

    best = 0
    for x in [3, 9, 2, 11, 5]:
        best = x if x > best
    print(best)

    m = {}
    for k in [1, 2, 3]:
        m[k, default=0] += 10 if k % 2 == 1
    print(m)

    assert 10 / 0 == 0 if false
    print(safe_div(10, 0), safe_div(10, 2))
    print(classify(-5), classify(0), classify(1), classify(9))
    print(first_positive_pair([-3, 0, 4, 5]))
    print(first_positive_pair([-1, 0]))
    print(pick(true, false, true), pick(false, true, false), pick(false, false, false))

    box = [1]
    inc_if_present(box)
    inc_if_present(null)
    print(box)

    // сужение null через постфиксный continue / break / return
    g = Grid("abc")
    xs = []
    for ch in ["Z", "b", "Y", "a"]:
        p = g.find(ch)
        continue if p == null
        xs.append(p)
    print(xs)

    ys = []
    for ch in ["a", "c", "Z", "b"]:
        p = g.find(ch)
        break if p == null
        ys.append(p)
    print(ys)

    maybe = g.find("b")
    return if maybe == null
    print(maybe)
    print("early") if false
    print("done") if true
    return if true
    print("unreachable")
"#,
        "[0, 2, 5]\n6\n0\n11\n{1: 10, 3: 10}\n0 5\n-1 0 1 2\n(4, 16)\nnull\n10 30 40\n[1, 99]\n[(1, 0), (0, 0)]\n[(0, 0), (2, 0)]\n(1, 0)\ndone\n",
    ),
    Program::new(
        "postfix_if_assert_stops",
        "part1:\n    x = 2\n    assert x > 5 if x == 2\n",
        "",
    )
    .stops_with("строка 3: assert не выполнено: 2 > 5"),
    Program::new(
        "rect_index_and_in_rect_parity",
        r#"const:
    FIXED = [(0, 0), (10, 10), (5, 5), (0, 5)]

common:
    fn check_idx(idx, a, b):
        return idx.any(a, b, border=false), idx.count(a, b, border=true), idx.count(a, b, border=false)

part1:
    print(
        in_rect((5, 5), (0, 0), (10, 10)),
        in_rect((5, 5), (10, 10), (0, 0), border=false),
        in_rect((0, 5), (0, 10), (10, 0), border=true),
        in_rect((0, 5), (10, 0), (0, 10), border=false),
        count_in_rect((5, 5), (0, 0), (10, 10), border=false),
        count_in_rect((0, 0), (0, 0), (10, 10), border=false),
        count_in_rect((0, 0), (0, 0), (10, 10), border=true),
    )

    pts = []
    for p in [(0, 0), (10, 10), (5, 5), (5, 5), (0, 5), (-4, 8)]:
        pts.append(p)
    pset = set(pts)
    idx = RectIndex(pts)
    sidx = RectIndex(pset)
    print(idx, len(idx), (5, 5) in idx, (1, 1) in idx, true if idx else false)
    print(in_rect(idx, (0, 0), (10, 10), border=false), count_in_rect(idx, (0, 0), (10, 10)), count_in_rect(idx, (0, 0), (10, 10), border=false))
    print(in_rect(sidx, (0, 0), (10, 10), border=false), count_in_rect(sidx, (0, 0), (10, 10), border=true), count_in_rect(sidx, (0, 0), (10, 10), border=false))
    print(check_idx(idx, (10, 0), (0, 10)))

    big = [(-1000000000, -1000000000), (0, 0), (1000000000, 1000000000)]
    bidx = RectIndex(big)
    print(bidx.any((-1000000000, -1000000000), (1000000000, 1000000000), border=false), bidx.count((-1000000000, -1000000000), (1000000000, 1000000000), border=true), bidx.count((-1000000000, -1000000000), (1000000000, 1000000000), border=false))

    strict_pairs = [a for a, b in all_pairs(pts) if in_rect(pts, a, b, border=false)]
    edge_pairs = count(count_in_rect(pset, a, b) > 2 for a, b in all_pairs(pts))
    const_hits = 0
    for a, b in all_pairs(FIXED):
        const_hits += 1 if in_rect(FIXED, a, b, border=false)
    print(len(strict_pairs), edge_pairs, const_hits)

part2:
    fn push_pt(xs, p):
        xs.append(p)
    pts = [(0, 0), (10, 10)]
    trace1 = []
    for i in 0..3:
        trace1.append(count_in_rect(pts, (0, 0), (10, 10), border=false))
        push_pt(pts, (i + 1, i + 1))
    print(trace1)

    pts2 = [(0, 0), (10, 10)]
    trace2 = []
    for step in 0..3:
        hits = 0
        for a, b in all_pairs(pts2):
            hits += 1 if in_rect(pts2, a, b, border=false)
        trace2.append(hits)
        pts2.append((step + 2, step + 2))
    print(trace2)
"#,
        "true true true false 1 0 1\nRectIndex(6) 6 true false true\ntrue 5 2\ntrue 4 1\n(true, 5, 2)\ntrue 3 1\n1 7 1\n[0, 1, 2]\n[0, 1, 3]\n",
    ),
    Program::new(
        "if_let_unwrap_and_2d_3d_geometry",
        r##"common:
    fn maybe_step(k):
        return (k, k * 2) if k > 0 else null

part1:
    // if / elif / while unwrap-binding + shadowing isolation
    hit = "outer"
    s = "7:9"
    if a, b = "bad".parse("{int}:{int}"):
        print("unreachable", a, b)
    elif x, y = s.parse("{int}:{int}"):
        print("parsed", x + y)
    if hit = maybe_step(3):
        print("inner", hit)
    print("kept", hit)

    g = Grid("#.#\n.#.")
    cleared = 0
    while pos = g.find("#"):
        g[pos] = "."
        cleared += 1
    print("cleared", cleared, g.count("#"))

    // 2D Rectangle, resize forms, operators, Set key, iteration, RectIndex integration
    rect = Rectangle((10, 20), (0, 5))
    offset = [(-1, -1), (1, 1)]
    grown = rect.resize(offset)
    print((-1, 21) in grown, grown.contains((-1, 21), border=false), grown.lo, grown.hi, grown.w, grown.h, grown.area, grown.perimeter, len(grown))

    empty_r = rect.resize(-20)
    pts = [(0, 5), (5, 10), (10, 20)]
    idx = RectIndex(pts)
    print(empty_r, len(empty_r), true if empty_r else false, count_in_rect(pts, empty_r), idx.count(rect), idx.count(rect, border=false))

    shifted = (rect + (4, 5)) - (1, 2)
    if sub = rect & shifted:
        print(sub, len({Rectangle((0, 0), (2, 2)), Rectangle((2, 2), (0, 0))}), [p for p in Rectangle((0, 0), (1, 1))])

part2:
    // 2D & 3D vectors (Int, Float, 10^18 exact predicates)
    vf = (-(1.5, -2.5) + (3.5, 0.5)) * 2 / 4
    print(vf, dot((3, 4), (2, -1)), cross((2, 0), (0, 3)), cross((1, 0, 0), (0, 1, 0)))
    big = 1000000000000000000
    print(ccw((0, 0), (2, 0), (2, 2)), perp((3, -4)), unit_step((6, -9)), unit_step((-12, 18, 6)), is_parallel((big, big / 2), (-big, -(big / 2))), is_perp((big, big, 0), (-big, big, 0)))
    print(dist((1, 2, 3), (4, 6, 15)), dist2((1, 2, 3), (4, 6, 3)))

    // Rays, Segments, Lines, intersections, perpendiculars, lattice points
    r1 = Ray((19, 13), (-2, 1))
    r2 = Ray.through((18, 19), (17, 18))
    r_past = Ray((20, 19), (1, -5))
    test_area = Rectangle((7, 7), (27, 27))
    if cross_pt = r1.intersect(r2):
        print(round(cross_pt[0] * 3), round(cross_pt[1] * 3), cross_pt in test_area, r1.intersects(r_past))

    seg = Segment((0, 0), (6, 9))
    base_line = Line((0, 0), (10, 0))
    norm_line = base_line.perp_at((3, 4))
    print(seg.lattice_points(), is_perp(base_line, norm_line), base_line.intersect(norm_line), base_line.project((3, 4)), round(base_line.dist((3, 4))))

    // Circle tangents & intersections + 3D Box & Sphere
    circ = Circle((0, 0), 3)
    ts = circ.tangents_from((5, 0))
    tlines = circ.tangent_lines((5, 0))
    ray_hits = Ray((-10, 0), (1, 0)).intersect(circ)
    print(len(ts), round(ts[0][0] * 10), round(abs(ts[0][1]) * 10), len(tlines), ray_hits)

    b1 = Box((0, 0, 0), (10, 10, 10))
    b2 = bbox([(5, 5, 5), (15, 15, 15), (8, 9, 10)])
    sph = Sphere((0, 0, 0), 6)
    if b_sub = b1.intersect(b2):
        print(b_sub, b_sub.volume, b_sub.surface, len(b_sub), len(b_sub.corners()), sph.intersects(b_sub), (5, 5, 5) in b_sub)
"##,
        concat!(
            "parsed 16\n",
            "inner (3, 6)\n",
            "kept outer\n",
            "cleared 3 0\n",
            "true false (-1, 4) (11, 21) 12 17 204 58 234\n",
            "Rectangle() 0 false 0 3 1\n",
            "Rectangle((3, 8), (10, 20)) 1 [(0, 0), (1, 0), (0, 1), (1, 1)]\n",
            "(1.0, 1.5) 2 6 (0, 0, 1)\n",
            "1 (4, 3) (2, -3) (-2, 3, 1) true true\n",
            "13.0 25\n",
            "43 46 true false\n",
            "[(0, 0), (2, 3), (4, 6), (6, 9)] true (3.0, 0.0) (3.0, 0.0) 4\n",
            "2 18 24 2 [(-3.0, 0.0), (3.0, 0.0)]\n",
            "Box((5, 5, 5), (10, 10, 10)) 125 150 216 8 false true\n",
        ),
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
        messages: &[
            "строка 3: результат чтения с default=",
            "строка 4: результат чтения с default=",
        ],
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
    Broken {
        name: "inline_if_semicolon_rejected",
        source: "part1:\n    for i in 0..3:\n        if i == 1: continue;\n",
        messages: &["строка 3: ожидался конец строки"],
    },
    Broken {
        name: "postfix_if_break_outside_loop",
        source: "part1:\n    break if true\n",
        messages: &["строка 2: «break» может стоять только внутри цикла"],
    },
    Broken {
        name: "postfix_if_const_not_always_defined",
        source: "const:\n    VAL = 1 if true\npart1:\n    print(VAL)\n",
        messages: &["строка 4: переменная «VAL» может быть не задана в этом месте"],
    },
    Broken {
        name: "postfix_if_assign_not_defined_in_all_branches",
        source: "part1:\n    flag = true\n    x = 1 if flag\n    print(x)\n",
        messages: &["строка 4: переменная «x» может быть не задана в этом месте"],
    },
    Broken {
        name: "in_rect_bad_target_type",
        source: "part1:\n    print(in_rect(42, (0, 0), (10, 10)))\n",
        messages: &[
            "строка 2: «in_rect» ожидает точку (x, y), список/множество точек или RectIndex",
        ],
    },
    Broken {
        name: "in_rect_non_bool_border",
        source: "part1:\n    print(in_rect((5, 5), (0, 0), (10, 10), border=1))\n",
        messages: &["строка 2: числовой литерал не может быть логическое значение"],
    },
    Broken {
        name: "rect_index_non_point_list",
        source: "part1:\n    print(RectIndex([1, 2]))\n",
        messages: &["строка 2: числовой литерал не может быть кортеж из целое число, целое число"],
    },
    Broken {
        name: "if_assign_typo_non_optional",
        source: "part1:\n    x = 10\n    if x = 0:\n        print(x)\n",
        messages: &["строка 3: «=» в условии распаковывает значение, которое может быть null"],
    },
    Broken {
        name: "geom_box_dim_mismatch",
        source: "part1:\n    b = Box((0, 0), (1, 2, 3))\n    print(b)\n",
        messages: &["строка 2: в «Box» точки должны иметь одинаковую размерность"],
    },
    Broken {
        name: "geom_intersects_2d_vs_3d",
        source: "part1:\n    print(intersects(Rectangle((0, 0), (1, 1)), Sphere((0, 0, 0), 2)))\n",
        messages: &["строка 2: intersects не определён между"],
    },
];
