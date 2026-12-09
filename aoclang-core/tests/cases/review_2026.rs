//! Регрессионные программы и негативные тесты для исправлений ревью 2026-12-06 и независимого аудита:
//! Б2, Б3, Б4, А4, А5, А7, Б5, NEW-B2, NEW-B7, NEW-C1..C8 и диагностик P3.

use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "imported_vis_type_in_declarations",
        r#"use vis as v
use vis::{VisScene as Handle}
type Scene = Handle
struct Views:
    a: Scene
    b: v::VisScene
part1:
    sc = v.scene("view")
    views = Views { a: sc, b: sc }
    print(views.a == views.b)
"#,
        "true\n",
    ),
    Program::new(
        "section_generic_bounds_and_builtin_fields",
        r#"common:
    struct Patch:
        idx: RectIndex
        region: AABox
        grid: Grid
    fn same<T: PartialEq>(a: T, b: T) -> bool:
        return a == b
    fn first<T: Ord>(a: T, b: T) -> bool:
        return a < b
part1:
    i = RectIndex([(0, 0)])
    j = RectIndex([(1, 0)])
    g = Grid("ab")
    p = Patch { idx: i, region: Rectangle((0, 0), (1, 1)), grid: g }
    q = Patch { idx: j, region: Rectangle((0, 0), (1, 1)), grid: g }
    print(same(1, 2), same("a", "a"), same(i, i), first(p, q))
    print(sorted([j, i])[0] == i)
"#,
        "false true true true\ntrue\n",
    ),
    // Б2: опциональный параметр в обоих порядках вызовов, проброс от неопционального параметра,
    // рекурсия, сохранённая лямбда и изменяемый опциональный контейнер.
    Program::new(
        "r26_b2_opt_param_forward_and_reverse",
        r#"part1:
    fn show(x):
        if x != null:
            print(x)
        else:
            print("none")
    fn wrap(s):
        show(s)
    show("hi")
    show(null)
    wrap("ok")

    fn show2(x):
        if x != null:
            print(x + 1)
        else:
            print(0)
    fn wrap2(n):
        show2(n)
    show2(null)
    show2(41)
    wrap2(9)
"#,
        "hi\nnone\nok\n0\n42\n10\n",
    ),
    Program::new(
        "r26_b2_opt_param_recursive_and_lambda",
        r#"part1:
    fn dfs(n, limit):
        if limit != null and n >= limit:
            return n
        if n <= 0:
            return 0
        return dfs(n - 1, limit)
    print(dfs(5, null), dfs(5, 3))

    f = x => x + 10 if x != null else -1
    print(f(5), f(null))
    a = 7
    print(f(a), a + 1)

    fn push_if(xs, v):
        if xs != null:
            xs.append(v)
    buf = [1]
    push_if(buf, 2)
    push_if(null, 3)
    print(buf)
"#,
        "0 5\n15 -1\n17 8\n[1, 2]\n",
    ),
    // Б3: Type::Never (fail) во всех типизированных и ветвящихся контекстах, сохраняя гибкость литералов.
    Program::new(
        "r26_b3_fail_never_contexts",
        r#"part1:
    print((1 if true else fail("no")) * 0.5)
    print((fail("no") if false else 1) * 0.5)
    a = null if true else fail("no")
    b = fail("no") if false else null
    print(a, b)
    fn pick(flag):
        if flag:
            return 42
        return fail("bad")
    print(pick(true))
    print(false and fail("no"), true or fail("no"), 1 < 0 < fail("no"))
    if false:
        print(fail("dead"))
        print(str(fail("dead")), int(fail("dead")), float(fail("dead")), dbg(fail("dead")))
        print((fail("dead"), 1), [fail("dead")], len(fail("dead")), reversed(fail("dead")))
        if fail("dead"):
            print(1)
        while fail("dead"):
            print(2)
        print(not fail("dead"), fail("dead")[0], fail("dead").strip(), 1 + fail("dead"))
        for i in fail("dead"):
            print(i)
        for i in range(fail("dead")):
            print(i)
        print([x for x in fail("dead")])
"#,
        "0.5\n0.5\nnull null\n42\nfalse true false\n",
    ),
    Program::new(
        "r26_b3_fail_in_print_stops",
        "part1:\n    print(fail(\"boom\"))\n",
        "",
    )
    .stops_with("строка 2: boom"),
    Program::new(
        "r26_b3_fail_in_if_exp_stops",
        "part1:\n    x = 1\n    x = fail(\"left\") if true else fail(\"right\")\n",
        "",
    )
    .stops_with("строка 3: left"),
    // Б4 + NEW-B7: сравнение контейнеров с null / переменной типа Null + переприсваивание opt-параметра в null.
    Program::new(
        "r26_b4_null_compare_and_rebind",
        r#"part1:
    xs = [1, 2]
    s = {1, 2}
    m = {"a": 1}
    n = null
    print(xs != null, xs == null, null == xs, null != xs)
    print(xs != n, n == xs, s != n, m != n, n == null, n != null)
    opt = [10] if true else null
    print(opt != n, opt == n)
    fn clear_opt(arr):
        if arr != null:
            arr.append(9)
        arr = null
    ys = [1]
    clear_opt(ys)
    clear_opt(null)
    print(ys)
"#,
        "true false false true\ntrue false true true true false\ntrue false\n[1]\n",
    ),
    // А4: пользовательские функции, перекрывающие range, Ray и NORTH.
    Program::new(
        "r26_a4_shadow_range_ray_north",
        r#"part1:
    fn range(n):
        return [n * 10, n * 10 + 1]
    out = []
    for x in range(3):
        out.append(x)
    print(out)

    fn Ray(a, b):
        return a + b
    fn NORTH():
        return 99
    print(Ray(2, 3), NORTH())
"#,
        "[30, 31]\n5 99\n",
    ),
    // А5: пользовательские переменные с именами __pipe / __pipe_el_1 / __ufcs_1 не конфликтуют с конвейером.
    Program::new(
        "r26_a5_pipe_var_hygiene",
        r#"part1:
    __pipe = 100
    __pipe_el_1 = 200
    __ufcs_1 = 300
    res = [1, 2, 3] |>> (it * 10) |> sum
    print(__pipe, __pipe_el_1, __ufcs_1, res)
"#,
        "100 200 300 60\n",
    ),
    // А7: sum по маске Bool продолжает работать (а prod по Bool отвергается в BROKEN).
    Program::new(
        "r26_a7_sum_bool_ok",
        "part1:\n    print(sum([true, false, true]))\n",
        "2\n",
    ),
    // Б5: плоская генерация длинной цепочки elif (> 32 ветвей) с break/continue и длинной цепочки сравнений.
    Program::new(
        "r26_b5_flat_elif_and_chain_compare",
        r#"part1:
    fn classify(x):
        if x == 0: return 0
        elif x == 1: return 1
        elif x == 2: return 2
        elif x == 3: return 3
        elif x == 4: return 4
        elif x == 5: return 5
        elif x == 6: return 6
        elif x == 7: return 7
        elif x == 8: return 8
        elif x == 9: return 9
        elif x == 10: return 10
        elif x == 11: return 11
        elif x == 12: return 12
        elif x == 13: return 13
        elif x == 14: return 14
        elif x == 15: return 15
        elif x == 16: return 16
        elif x == 17: return 17
        elif x == 18: return 18
        elif x == 19: return 19
        elif x == 20: return 20
        elif x == 21: return 21
        elif x == 22: return 22
        elif x == 23: return 23
        elif x == 24: return 24
        elif x == 25: return 25
        elif x == 26: return 26
        elif x == 27: return 27
        elif x == 28: return 28
        elif x == 29: return 29
        elif x == 30: return 30
        elif x == 31: return 31
        elif x == 32: return 32
        elif x == 33: return 33
        elif x == 34: return 34
        elif x == 35: return 35
        else: return -1
    print(classify(0), classify(35), classify(99))
    print(0 < 1 < 2 < 3 < 4 < 5 < 6 < 7 < 8 < 9 < 10)
    print(0 < 1 < 2 < 10 < 5 < 6)
    acc = 0
    for i in range(40):
        if i == 0: continue
        elif i == 1: acc += 1
        elif i == 2: acc += 2
        elif i == 3: acc += 3
        elif i == 4: acc += 4
        elif i == 5: acc += 5
        elif i == 6: acc += 6
        elif i == 7: acc += 7
        elif i == 8: acc += 8
        elif i == 9: acc += 9
        elif i == 10: acc += 10
        elif i == 11: acc += 11
        elif i == 12: acc += 12
        elif i == 13: acc += 13
        elif i == 14: acc += 14
        elif i == 15: acc += 15
        elif i == 16: acc += 16
        elif i == 17: acc += 17
        elif i == 18: acc += 18
        elif i == 19: acc += 19
        elif i == 20: acc += 20
        elif i == 21: acc += 21
        elif i == 22: acc += 22
        elif i == 23: acc += 23
        elif i == 24: acc += 24
        elif i == 25: acc += 25
        elif i == 26: acc += 26
        elif i == 27: acc += 27
        elif i == 28: acc += 28
        elif i == 29: acc += 29
        elif i == 30: acc += 30
        elif i == 31: acc += 31
        elif i == 32: acc += 32
        elif i == 33: break
        else: acc += 1000
    print(acc)
"#,
        "0 35 -1\ntrue\nfalse\n528\n",
    ),
    // NEW-C1: самоссылочные мутирующие методы и &mut/Opt-&mut вызовы с Read-аргументом, читающим тот же контейнер.
    Program::new(
        "r26_new_c1_mutating_self_ref_and_opt_mut",
        r#"part1:
    xs = [10, 20, 30]
    xs.remove(xs[0])
    print(xs)

    a = [1, 10, 20]
    print(a.pop(a[0]), a)

    b = [1, 2]
    b.insert(b[0], 99)
    print(b)

    m = {1: 2, 2: 42}
    print(m.pop(m[1]), m)

    ys = [[7, 8]]
    ys[0].append(ys[0][0])
    print(ys)

    fn add_from(dst, row):
        dst.append(row[0])
    idx = [0]
    rows = [[55]]
    add_from(idx, rows[idx[0]])
    print(idx)

    fn maybe_add(dst, row):
        if dst != null:
            dst.append(row[0])
    maybe_add(null, [1])
    idx2 = [0]
    rows2 = [[77]]
    maybe_add(idx2, rows2[idx2[0]])
    print(idx2)
"#,
        "[20, 30]\n10 [1, 20]\n[1, 99, 2]\n42 {1: 2}\n[[7, 8, 7]]\n[0, 55]\n[0, 77]\n",
    ),
    // NEW-C2: inline-колбэк, вызывающий ctx_mut-функцию, при обходе common/const-контейнера.
    Program::new(
        "r26_new_c2_inline_cb_ctx_mut",
        r#"const:
    cs = [1, 2]

common:
    xs = [10, 20]
    zs = []
    fn push_z(v):
        zs.append(v)
        return v * 2

part1:
    print(xs.map(v => push_z(v)), zs)
    print(cs.map(v => push_z(v)), zs)
    print(min(xs, key=v => -push_z(v)))
    print(sorted(xs, key=v => -push_z(v)))
    xs.sort(key=v => -push_z(v))
    print(xs)
    print((a => push_z(a[0]))(xs))
"#,
        "[20, 40] [10, 20]\n[2, 4] [10, 20, 1, 2]\n20\n[20, 10]\n[20, 10]\n40\n",
    ),
    // NEW-C3: составное присваивание через `!` (`p![0] += 10`, вложенные контейнеры и словари).
    Program::new(
        "r26_new_c3_unwrap_aug_assign",
        r#"part1:
    p = [1, 2] if true else null
    p![0] += 10
    print(p)

    nested = [[1, 2]] if true else null
    nested![0][1] += 20
    print(nested)

    dm = {"a": 5} if true else null
    dm!["a"] += 7
    print(dm)
"#,
        "[11, 2]\n[[1, 22]]\n{\"a\": 12}\n",
    ),
    // NEW-C7: `if a, b = opt_xs:` на параметре `Opt<List<Int>>`.
    Program::new(
        "r26_new_c7_cond_let_opt_list",
        r#"part1:
    fn sum2(opt_xs):
        if a, b = opt_xs:
            return a + b
        return 0
    print(sum2([3, 4]), sum2(null))
"#,
        "7 0\n",
    ),
    // NEW-C8: однократное вычисление аргумента с конвейером внутри min/max.
    Program::new(
        "r26_new_c8_min_max_single_eval",
        r#"part1:
    xs = [10, 20]
    print(min(xs.pop() |> (v => v), 5), xs)
"#,
        "5 [10]\n",
    ),
    // NEW-B2 + Н-08: параметры лямбды внутри цикла не поднимают LoopRectCache / char-кэш за пределы цикла.
    Program::new(
        "r26_new_b2_loop_caches_lambda_param",
        r#"part1:
    groups = [[(0, 0)], [(5, 5)]]
    for q in [((0, 0), (1, 1)), ((5, 5), (6, 6))]:
        print(groups.map(pts => count_in_rect(pts, q[0], q[1])))
    words = ["ab", "cd"]
    for i in range(2):
        print(words.map(s => s[i]))
"#,
        "[1, 0]\n[0, 1]\n['a', 'c']\n['b', 'd']\n",
    ),
    // Н-02: защита памяти и номер строки в all_pairs (нативно и в WASM).
    Program::new(
        "r26_h02_all_pairs_memory_guard",
        "part1:\n    print(all_pairs(repeat(0, 300000)))\n",
        "",
    )
    .stops_with("строка 2: all_pairs: превышен лимит памяти (1 ГиБ)"),
    // Н-03: единый текст ошибки лимита памяти 1 ГиБ в нативной сборке и WASM.
    Program::new(
        "r26_h03_choices_memory_guard_text",
        "part1:\n    print(choices([1, 2, 3], 40))\n",
        "",
    )
    .stops_with("строка 2: choices: превышен лимит памяти (1 ГиБ)"),
    // Н-04: проверка памяти до usize::try_from для длин >= 2^32 (choices, comb_rep, repeat, repeat_to, str * n).
    Program::new(
        "r26_h04_choices_huge_k",
        "part1:\n    print(choices([1, 2], 100000000000))\n",
        "",
    )
    .stops_with("строка 2: choices: превышен лимит памяти (1 ГиБ)"),
    Program::new(
        "r26_h04_comb_rep_huge_k",
        "part1:\n    print(comb_rep([1, 2], 100000000000))\n",
        "",
    )
    .stops_with("строка 2: comb_rep: превышен лимит памяти (1 ГиБ)"),
    Program::new(
        "r26_h04_repeat_huge_n",
        "part1:\n    print(repeat(1, 5000000000))\n",
        "",
    )
    .stops_with("строка 2: repeat: превышен лимит памяти (1 ГиБ)"),
    Program::new(
        "r26_h04_str_mul_huge_n",
        "part1:\n    print(\"abcd\" * 500000000)\n",
        "",
    )
    .stops_with("строка 2: repeat: превышен лимит памяти (1 ГиБ)"),
    Program::new(
        "r26_h04_repeat_to_huge_n",
        "part1:\n    print(repeat_to([1], 5000000000))\n",
        "",
    )
    .stops_with("строка 2: repeat_to: превышен лимит памяти (1 ГиБ)"),
    // Н-05: единый лимит 64 МиБ материализации точек в Rectangle и lattice_points.
    Program::new(
        "r26_h05_rect_positions_64mib",
        "part1:\n    for p in Rectangle((0, 0), (3000, 3000)):\n        print(p)\n",
        "",
    )
    .stops_with("строка 2: слишком большой прямоугольник для материализации всех точек (> 64 МиБ)"),
    Program::new(
        "r26_h05_lattice_points_64mib",
        "part1:\n    print(Segment((0, 0), (5000000, 0)).lattice_points())\n",
        "",
    )
    .stops_with("строка 2: lattice_points: превышен лимит памяти (64 МиБ)"),
    // Н-06: перпендикулярный допуск для дробных координат не растёт как EPS * длина.
    Program::new(
        "r26_h06_float_geom_contains_tolerance",
        r#"part1:
    s = Segment((0.0, 0.0), (2000000000.0, 0.0))
    r = Ray((0.0, 0.0), (2000000000.0, 0.0))
    l = Line((0.0, 0.0), (2000000000.0, 0.0))
    print(s.contains((1000000000.0, 1.0)), s.contains((1000000000.0, 0.0)))
    print(r.contains((1000000000.0, 1.0)), l.contains((1000000000.0, 1.0)))
"#,
        "false true\nfalse false\n",
    ),
    // Н-09: нативный и WASM тесты Б1 — строка пустого `return` и строка определения при fallthrough.
    Program::new(
        "r26_h09_b1_bare_return_line",
        "part1:\n    fn f(x):\n        if x > 0:\n            return x\n        return\n    print(f(0))\n",
        "",
    )
    .stops_with("строка 5: функция «f» закончилась, не вернув значение"),
    Program::new(
        "r26_h09_b1_fallthrough_line",
        "part1:\n    fn f(x):\n        if x > 0:\n            return x\n    print(f(0))\n",
        "",
    )
    .stops_with("строка 2: функция «f» закончилась, не вернув значение"),
    // Н-17 (а): переменная-лямбда с именем встроенной `range` в цикле `for`.
    Program::new(
        "r26_h17_a4_lambda_var_range",
        r#"part1:
    range = x => [x + 20]
    for i in range(2):
        print(i)
"#,
        "22\n",
    ),
    // Н-17 (в): сужение `List<Int>?` через `!= null and` / `== null or`.
    Program::new(
        "r26_h17_b4_list_null_narrowing_and_or",
        r#"part1:
    fn check(xs):
        a = xs != null and len(xs) > 0
        b = xs == null or sum(xs) == 0
        return (a, b)
    print(check([1, 2]), check([]), check(null))
"#,
        "(true, false) (false, true) (false, true)\n",
    ),
    // Н-17 (г): живой вызов `dbg(fail(...))` вне мёртвой ветви.
    Program::new(
        "r26_h17_b3_live_dbg_fail",
        "part1:\n    print(dbg(fail(\"живой стоп\")))\n",
        "",
    )
    .stops_with("живой стоп"),
    // К-01: литеральные составные типы в ограничениях обобщённых функций.
    Program::new(
        "r26_k01_literal_compound_bounds",
        "common:\n    fn same<T: PartialEq>(a: T, b: T) -> bool:\n        return a == b\npart1:\n    print(same((1, 2), (1, 2)), same([\"a\"], [\"a\"]), same({1, 2}, {1, 2}), same({\"a\": 1}, {\"a\": 1}))\n",
        "true true true true\n",
    ),
    // К-08: `impl < a > b` и `type as float` как обычные операторы в AoC.
    Program::new(
        "r26_k08_impl_cmp_stmt",
        "common:\n    impl = 5\n    a = 3\n    b = 7\npart1:\n    impl < a > b\n    print(impl)\n",
        "5\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "packed_owned_field",
        source: "@repr(C, packed)\nstruct Packet:\n    body: str\npart1:\n    pass\n",
        messages: &["поля упакованного типа «Packet» должны поддерживать Copy"],
    },
    Broken {
        name: "rectindex_has_no_hash",
        source: "part1:\n    fn needs_hash<T: Hash>(a: T) -> bool:\n        return true\n    print(needs_hash(RectIndex([(0, 0)])))\n",
        messages: &["не удовлетворяет ограничению «Hash»"],
    },
    Broken {
        name: "duplicate_type_across_sections",
        source: "common:\n    struct S:\n        a: int\npart1:\n    type S = int\n",
        messages: &["имя типа «S» уже объявлено"],
    },
    Broken {
        name: "nested_section_type",
        source: "part1:\n    if true:\n        struct S:\n            a: int\n",
        messages: &["объявления типов допустимы только на верхнем уровне"],
    },
    Broken {
        name: "public_impl_in_section",
        source: "part1:\n    pub impl P:\n        pass\n",
        messages: &["блок «impl» не может иметь модификатор «pub»"],
    },
    // Б4 + NEW-B7
    Broken {
        name: "r26_b4_null_in_chain",
        source: "part1:\n    x = 1 if true else null\n    print(x == null == true)\n",
        messages: &["сравнение с null не объединяется в цепочку; используйте скобки или and"],
    },
    Broken {
        name: "r26_b4_null_var_in_chain",
        source: "part1:\n    n = null\n    print(n == 1 == true)\n",
        messages: &["сравнение с null не объединяется в цепочку; используйте скобки или and"],
    },
    Broken {
        name: "r26_b4_null_ordering",
        source: "part1:\n    print(1 < null)\n",
        messages: &["с null можно сравнивать только на равенство: == или !="],
    },
    Broken {
        name: "r26_b4_list_compare_unchecked_opt",
        source: "part1:\n    xs = [1, 2]\n    p = 1 if true else null\n    print(xs == p)\n",
        messages: &["значение может оказаться null"],
    },
    // А4
    Broken {
        name: "r26_a4_fn_north_no_parens",
        source: "part1:\n    fn NORTH():\n        return 1\n    print(NORTH)\n",
        messages: &["«NORTH» — функция: для вызова нужны скобки, NORTH(…)"],
    },
    Broken {
        name: "r26_a4_shadow_ray_through",
        source: "part1:\n    fn Ray(x):\n        return x\n    print(Ray.through((0, 0), (1, 1)))\n",
        messages: &["«Ray» — функция: для вызова нужны скобки, Ray(…)"],
    },
    // А5
    Broken {
        name: "r26_a5_pipe_unresolved_msg",
        source: "part1:\n    x = null |?> it\n",
        messages: &["не удалось вывести тип значения в конвейере"],
    },
    // А7
    Broken {
        name: "r26_a7_prod_bool_rejected",
        source: "part1:\n    print(prod([true, false]))\n",
        messages: &["ожидалось число"],
    },
    // NEW-C4
    Broken {
        name: "r26_new_c4_tuple_method_mutate",
        source: "part1:\n    t = ([1, 2], 3)\n    t[0].append(9)\n",
        messages: &["кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа"],
    },
    Broken {
        name: "r26_new_c4_tuple_index_assign",
        source: "part1:\n    t = ([1, 2], 3)\n    t[0][0] = 9\n",
        messages: &["кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа"],
    },
    Broken {
        name: "r26_new_c4_tuple_aug_assign",
        source: "part1:\n    t = ([1, 2], 3)\n    t[0][0] += 9\n",
        messages: &["кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа"],
    },
    Broken {
        name: "r26_new_c4_tuple_mut_param",
        source: "part1:\n    fn push1(xs):\n        xs.append(1)\n    t = ([1, 2], 3)\n    push1(t[0])\n",
        messages: &["кортеж неизменяем: нельзя изменять вложенный контейнер через индекс кортежа"],
    },
    // NEW-C5: невызванная функция с match по кортежу отвергается анализом, а не падает в rustc с E0599.
    Broken {
        name: "r26_new_c5_uncalled_match_tuple",
        source: "part1:\n    fn f(p):\n        match p:\n            (a, _) => return len(a)\n    print(\"ok\")\n",
        messages: &["не удалось вывести типы аргументов функции «f»: она ни разу не вызвана"],
    },
    // NEW-C6
    Broken {
        name: "r26_new_c6_bbox_empty",
        source: "part1:\n    print(bbox([]))\n",
        messages: &["не удалось вывести тип"],
    },
    Broken {
        name: "r26_new_c6_grid_unchecked_null",
        source: "part1:\n    fn make(s):\n        return Grid(s)\n    make(null)\n",
        messages: &["значение может оказаться null"],
    },
    // P3 диагностики
    Broken {
        name: "r26_p3_unit_in_collection",
        source: "part1:\n    ws = [1, 2]\n    xs = [ws.append(9)]\n",
        messages: &["вызов не возвращает значения: его нельзя поместить в коллекцию"],
    },
    Broken {
        name: "r26_p3_flex_default_mismatch",
        source: "part1:\n    xs = [[0, 0]]\n    xs[0] = 5\n",
        messages: &["список из целое число"],
    },
    Broken {
        name: "r26_p3_scoped_var_match",
        source: "part1:\n    match 1:\n        v => pass\n    print(v)\n",
        messages: &["имя «v» принадлежит ветви match: снаружи оно не видно"],
    },
    Broken {
        name: "r26_p3_scoped_var_if_let",
        source: "part1:\n    p = 1 if true else null\n    if v = p:\n        pass\n    print(v)\n",
        messages: &["имя «v» принадлежит условию if/while: снаружи оно не видно"],
    },
    Broken {
        name: "r26_p3_scoped_var_comp",
        source: "part1:\n    ys = [k * 2 for k in [1, 2]]\n    print(k)\n",
        messages: &["имя «k» принадлежит включению: снаружи оно не видно"],
    },
    Broken {
        name: "r26_p3_resize_list_msg",
        source: "part1:\n    r = Rectangle((0, 0), (5, 5))\n    print(r.resize([1, 2]))\n",
        messages: &["resize"],
    },
    // Н-07: возврат выражения типа Unit (вызова процедуры) в функции, в том числе вместе с `return null`.
    Broken {
        name: "r26_h07_return_unit_and_null",
        source: "part1:\n    fn p():\n        print(\"x\")\n    fn f(c):\n        if c:\n            return null\n        return p()\n    print(f(true))\n",
        messages: &["вызов не возвращает значения: используйте отдельный вызов и пустой return"],
    },
    // К-09: однострочная ветвь с контекстным объявлением типа.
    Broken {
        name: "r26_k09_one_line_struct_decl",
        source: "part1:\n    if true: struct S:\n        x: int\n    print(1)\n",
        messages: &["объявления типов допустимы только на верхнем уровне"],
    },
    // К-20: дубликат структуры называет строку первого объявления.
    Broken {
        name: "r26_k20_dup_struct_first_line",
        source: "struct S:\n    x: int\nstruct S:\n    y: str\npart1:\n    s = S { x: 1 }\n    print(s)\n",
        messages: &["имя типа «S» уже объявлено в этом модуле (строка 1)"],
    },
    // С-04: некорректное значение выравнивания в @repr.
    Broken {
        name: "r26_s04_packed3_invalid",
        source: "@repr(C, packed(3))\nstruct P3:\n    a: u8\npart1:\n    pass\n",
        messages: &["некорректное значение выравнивания в @repr(packed(3))"],
    },
    // С-06: рекурсивный тип бесконечного размера.
    Broken {
        name: "r26_s06_recursive_value_type",
        source: "struct N:\n    v: N?\npart1:\n    pass\n",
        messages: &["рекурсивный тип «N» имеет бесконечный размер"],
    },
    // С-06а: лямбда с захватом/состоянием в слоте указателя на функцию fn(...).
    Broken {
        name: "r26_s06a_stateful_lambda_fnptr",
        source: "common:\n    fn apply(g: fn(int) -> int, x: int) -> int:\n        return g(x)\npart1:\n    c = 5\n    print(apply(x => do { c += x; c }, 2))\n",
        messages: &["нельзя привести к указателю на функцию"],
    },
];
