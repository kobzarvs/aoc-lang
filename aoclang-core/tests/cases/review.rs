//! Регрессии по независимой рецензии: факты `null` в циклах и `or`, некопируемые значения из
//! кортежей, недостижимый код, режимы передачи параметров, стрелочные функции, операции над наборами.

use crate::support::{Broken, Program};

/// Функция, которая может не найти значение: `f(положительное)` — число, иначе `null`.
macro_rules! find {
    () => {
        "    fn f(i):\n        if i > 0:\n            return i\n        return null\n"
    };
}

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "revision_owned_results",
        r#"part1:
    xs = [1, 2]
    if all(xs > 0):
        some = any(xs > 1)
        print(some)
    parts = "a,b".split(",")
    parts.append("c")
    joined = ",".join(parts)
    g = Grid(["ab", "cd"])
    rows = g.rows
    cols = g.cols
    flat = flatten([[1], [2]])
    z = sign(0.0)
    print(joined, rows, cols, flat, z)
    print(sign([-3.5, -0.0, 0.1]), sign([-2, 0, 3]))
"#,
        "true\na,b,c [\"ab\", \"cd\"] [\"ac\", \"bd\"] [1, 2] 0\n[-1, 0, 1] [-1, 0, 1]\n",
    ),
    Program::new(
        "revision_iteration_source",
        r#"common:
    xs = [1, 2]
    fn visit(n):
        if n == 1:
            xs.pop()
        return n
part1:
    print([visit(n) for n in xs ++ [3]])
part2:
    for n in xs ++ [3]:
        print(visit(n))
"#,
        "[1, 2, 3]\n1\n2\n3\n",
    ),
    Program::new(
        "revision_unpack_long",
        "part1:\n    print([a+b+c for a,b,c in [[1,2,3,4]]])\n",
        "",
    )
    .stops_with("строка 2: список нельзя разобрать на 3 части: в нём 4"),
    Program::new(
        "revision_unpack_short",
        "part1:\n    for _, _, _ in [[1,2]]:\n        pass\n",
        "",
    )
    .stops_with("строка 2: список нельзя разобрать на 3 части: в нём 2"),
    // факты null: `or` передаёт правой части факты ветки «ложь»
    Program::new(
        "review_or_facts",
        concat!(
            "part1:\n    p = f(0)\n    if p == null or p > 5:\n        print(\"x\")\n",
            "    q = f(3)\n    if q == null or q > 2:\n        print(\"y\")\n",
            find!()
        ),
        "x\ny\n",
    ),
    // после `while p == null` значение проверено
    Program::new(
        "review_null_after_while",
        concat!(
            "part1:\n    p = null\n    i = 0\n    while p == null:\n        p = f(i)\n        i += 1\n    print(p + 1)\n",
            find!()
        ),
        "2\n",
    ),
    Program::new(
        "review_null_after_break_while",
        concat!(
            "part1:\n    while true:\n        q = f(1)\n        if q != null:\n            break\n    print(q + 1)\n",
            find!()
        ),
        "2\n",
    ),
    // некопируемые значения из кортежей
    Program::new(
        "review_tuple_strings",
        concat!(
            "part1:\n    a, b = pair()\n    print(a, b)\n",
            "    pts = [(\"b\", 2), (\"a\", 1)]\n    print(sorted(pts, key=p => p[1]))\n",
            "    t = (1, [2])\n    xs = t[1]\n    xs.append(3)\n    print(xs, t)\n",
            "    u = (\"a\", \"b\")\n    print(u[0] + \"x\")\n",
            "    fn pair():\n        return (\"x\", 1)\n"
        ),
        "x 1\n[(\"a\", 1), (\"b\", 2)]\n[2, 3] (1, [2])\nax\n",
    ),
    // недостижимый код после return
    Program::new(
        "review_dead_code",
        "part1:\n    print(f(1))\n    fn f(x):\n        return 1\n        print(x)\n",
        "1\n",
    ),
    Program::new(
        "review_range_two_names",
        "part1:\n    for i, j in range(3):\n        print(i, j)\n",
        "0 0\n1 1\n2 2\n",
    ),
    Program::new(
        "review_int_of_char",
        "part1:\n    s = \"42\"\n    print(int(s[0]), float(\"2.5\"[0]), int(2.9), int(\"7\"))\n",
        "4 2.0 2 7\n",
    ),
    // функция меняет общую переменную и получает общую структуру параметром
    Program::new(
        "review_common_and_mutating_param",
        concat!(
            "common:\n    best = []\n    seen = set()\n\n",
            "part1:\n    visit(best)\n    print(best, seen)\n",
            "    fn visit(path):\n        path.append(1)\n        seen.add(7)\n"
        ),
        "[1] {7}\n",
    ),
    // параметр, который меняют на месте и которому присваивают новое значение, передаётся копией
    Program::new(
        "review_param_mutated_then_rebound",
        concat!(
            "part1:\n    fn f(a):\n        a.append(3)\n        a = [0]\n        return a\n",
            "    xs = [1]\n    print(f(xs), xs)\n"
        ),
        "[0] [1]\n",
    ),
    Program::new(
        "review_comprehension_in_lambda",
        concat!(
            "part1:\n    edges = {\"a\": [\"b\", \"c\"], \"b\": [], \"c\": []}\n",
            "    print(bfs(\"a\", v => [w for w in edges[v]]))\n"
        ),
        "{\"a\": 0, \"b\": 1, \"c\": 1}\n",
    ),
    // типы параметров выводятся из вызовов через операции над наборами
    Program::new(
        "review_param_types_through_dataset_ops",
        concat!(
            "part1:\n    print(double([1, 2]), f([1]), g([1, 2, 3]))\n",
            "    fn double(xs):\n        return xs * 2\n",
            "    fn f(a):\n        a = a ++ [2]\n        return a\n",
            "    fn g(xs):\n        return xs[xs > 1]\n"
        ),
        "[2, 4] [1, 2] [2, 3]\n",
    ),
    Program::new(
        "review_containers_as_conditions",
        concat!(
            "part1:\n    xs = []\n    if not xs:\n        print(\"пусто\")\n    if [1]:\n        print(\"есть\")\n",
            "    m = {}\n    if m:\n        print(\"нет\")\n    else:\n        print(\"словарь пуст\")\n",
            "    if {1}:\n        print(\"множество есть\")\n    if \"\" or \"a\":\n        print(\"строка\")\n",
            "    if 1.5:\n        print(\"дробное\")\n"
        ),
        "пусто\nесть\nсловарь пуст\nмножество есть\nстрока\nдробное\n",
    ),
    Program::new(
        "review_chars_not_bytes",
        "part1:\n    print(len(\"héllo\"), len(\"é\"), \"héllo\".chars(), \"héllo\"[1:])\n",
        "5 1 ['h', 'é', 'l', 'l', 'o'] éllo\n",
    ),
    Program::new(
        "review_stable_sort_reverse",
        concat!(
            "part1:\n    pts = [(1, \"b\"), (1, \"a\"), (0, \"c\")]\n",
            "    print(sorted(pts, key=p => p[0], reverse=true))\n"
        ),
        "[(1, \"b\"), (1, \"a\"), (0, \"c\")]\n",
    ),
    // мелочи из рецензии
    Program::new(
        "review_dict_nested_pattern",
        "part1:\n    m = {\"k\": (1, 2)}\n    for key, (s, n) in m:\n        print(key, s, n)\n",
        "0 k (1, 2)\n",
    ),
    Program::new(
        "review_min_with_key",
        concat!(
            "part1:\n    pts = [(\"b\", 2), (\"a\", 3)]\n",
            "    print(min(pts, key=p => p[1]), max(pts, key=p => p[0]))\n"
        ),
        "(\"b\", 2) (\"b\", 2)\n",
    ),
    Program::new(
        "review_if_exp_null_facts",
        concat!(
            "part1:\n    p = f(0)\n    print(0 if p == null else p + 1)\n",
            "    q = f(4)\n    print(q + 1 if q != null else 0)\n",
            find!()
        ),
        "0\n5\n",
    ),
    // как в Python: при записи по индексу сначала вычисляется значение, затем индекс
    Program::new(
        "review_eval_order_in_index_write",
        concat!(
            "common:\n    order = []\n\n",
            "part1:\n    fn idx():\n        order.append(\"index\")\n        return 0\n",
            "    fn val():\n        order.append(\"value\")\n        return 9\n",
            "    xs = [0]\n    xs[idx()] = val()\n    print(order, xs)\n"
        ),
        "[\"value\", \"index\"] [9]\n",
    ),
    // остановки выполнения
    Program::new(
        "review_unpack_length",
        "part1:\n    x, y = [1, 2, 3]\n    print(x)\n",
        "",
    )
    .stops_with("строка 2: список нельзя разобрать на 2 части: в нём 3"),
    Program::new(
        "review_grid_ragged",
        "part1:\n    g = Grid(\"ab\\nc\")\n",
        "",
    )
    .stops_with("строка 2: сетка не прямоугольна"),
    Program::new(
        "review_chr_out_of_range",
        "part1:\n    n = -1\n    print(n.chr())\n",
        "",
    )
    .stops_with("строка 3: число -1 не код символа"),
    Program::new(
        "review_code_of_empty",
        "part1:\n    s = \"\"\n    print(s.code())\n",
        "",
    )
    .stops_with("строка 3: у пустой строки нет символа"),
    // ---- вторая рецензия
    Program::new(
        "review2_comprehension_over_range",
        "part1:\n    print([i * i for i in range(3)], [i for i in range(1, 4) if i != 2])\n",
        "[0, 1, 4] [1, 3]\n",
    ),
    // печать непроверенного значения законна; метка проверки не должна переживать итерацию анализа
    Program::new(
        "review2_print_in_loop_after_null",
        concat!(
            "part1:\n    p = f(1)\n    if p != null:\n        for i in range(3):\n            print(p)\n            p = null\n    print(p)\n",
            find!()
        ),
        "1\nnull\nnull\nnull\n",
    ),
    // «лучший пока не найден»: null, потом значение из другой переменной
    Program::new(
        "review2_null_tracker",
        concat!(
            "part1:\n    best = null\n    for i in range(3):\n        if best != null:\n            prev = best\n            print(prev)\n        best = i\n    print(best)\n",
            "    j = 0\n    top = null\n    while j < 3:\n        top = j\n        j += 1\n    print(top)\n",
            "    fn best_of(xs, k):\n        best = null\n        for x in xs:\n            if x % k == 0:\n                if best == null or x < best:\n                    best = x\n        if best == null:\n            return -1\n        return best\n    print(best_of([3, 6, 9], 3), best_of([3, 5], 2))\n"
        ),
        "0\n1\n2\n2\n3 -1\n",
    ),
    Program::new(
        "review2_literal_then_null",
        concat!(
            "part1:\n    p = 5\n    p = null\n    print(p)\n    q = 5\n    q = f(1)\n    print(q)\n",
            "    r = 7\n    r = p\n    print(r)\n    s = \"ab\"\n    s = null\n    print(s)\n",
            "    t = 1\n    while t != null:\n        print(t)\n        t = f(t - 1)\n",
            find!()
        ),
        "null\n1\nnull\nnull\n1\n",
    ),
    Program::new(
        "review2_null_check_on_checked",
        concat!(
            "part1:\n    cur = f(3)\n    if cur == null:\n        return\n    while cur != null:\n        print(cur)\n        cur = f(cur - 1)\n",
            find!()
        ),
        "3\n2\n1\n",
    ),
    Program::new(
        "review2_char_compare_in_helper",
        concat!(
            "part1:\n    fn at(grid, x, y):\n        return grid[x, y] == \".\"\n",
            "    g = Grid(\"a.\")\n    print(at(g, 1, 0), at(g, 0, 0))\n",
            "    fn first(s):\n        return s[0] == \"a\"\n    print(first(\"ab\"), first(\"bb\"))\n",
            "    fn is_one(xs, i):\n        return xs[i] == 1\n    print(is_one([1.5, 2.5], 0), is_one([2], 0))\n"
        ),
        "true false\ntrue false\nfalse false\n",
    ),
    Program::new(
        "review2_mutate_nested_element",
        concat!(
            "part1:\n    fn push(xs, v):\n        xs.append(v)\n    adj = [[], [1]]\n",
            "    for a, b in pairs([0, 1]):\n        push(adj[a], b)\n    print(adj)\n",
            "    ys = [[], []]\n    push(ys[0], 7)\n    m = {\"k\": []}\n    push(m[\"k\"], 8)\n    print(ys, m)\n"
        ),
        "[[1], [1]]\n[[7], []] {\"k\": [8]}\n",
    ),
    Program::new(
        "review2_common_param_and_common_reader",
        concat!(
            "common:\n    best = []\n    limit = 5\n    grid = [[1]]\n    seen = set()\n\n",
            "part1:\n    fn visit(path):\n        if len(path) < limit:\n            path.append(1)\n    visit(best)\n    print(best)\n",
            "    fn total(row):\n        seen.add(7)\n        return len(row)\n    print(total(grid[0]), seen)\n"
        ),
        "[1]\n1 {7}\n",
    ),
    Program::new(
        "review2_common_call_in_common",
        concat!(
            "common:\n    best = []\n    seen = set()\n    fn init(path):\n        path.append(1)\n        seen.add(2)\n    init(best)\n\n",
            "part1:\n    print(best, seen)\n"
        ),
        "[1] {2}\n",
    ),
    // сохранённая стрелочная функция берёт значения внешних переменных на момент создания
    Program::new(
        "review2_stored_lambda_captures",
        concat!(
            "part1:\n    p = 1\n    g = x => p + x\n    p = 2\n    print(g(1))\n",
            "    xs = [1]\n    h = x => xs[0] + x\n    xs.append(5)\n    print(h(1), xs)\n",
            "    for i in range(3):\n        k = x => x + i\n        i += 10\n        print(k(1))\n"
        ),
        "2\n2 [1, 5]\n1\n2\n3\n",
    ),
    Program::new(
        "review2_lambda_assigned_in_loop",
        "part1:\n    while true:\n        g = x => x + 1\n        break\n    print(g(1))\n",
        "2\n",
    ),
    Program::new(
        "review2_higher_order_and_curried_lambdas",
        concat!(
            "common:\n",
            "    base_fn = x => x + 100\n",
            "    fn make_adder(k):\n",
            "        return x => x + k\n",
            "    fn twice(f, x):\n",
            "        return f(f(x))\n\n",
            "part1:\n",
            "    add = x => y => x + y\n",
            "    triple = x => y => z => x * 100 + y * 10 + z\n",
            "    with_offset = ctx => next => x => next(x + ctx)\n",
            "    pipeline = with_offset(10)(v => v * 2)\n",
            "    print(add(2)(3), triple(4)(5)(6), pipeline(5))\n",
            "    print(base_fn(7), twice(make_adder(3), 10))\n",
            "    ops = {\"+\": (a, b) => a + b, \"*\": (a, b) => a * b}\n",
            "    fs = [x => x + 1, x => x * 3]\n",
            "    t = (x => x - 1, 7)\n",
            "    if 1 > 0:\n",
            "        g = x => x + 1\n",
            "    else:\n",
            "        g = x => x * 2\n",
            "    print(ops[\"*\"](6, 7), fs[1](4), t[0](t[1]), g(9))\n",
        ),
        "5 456 30\n107 16\n42 12 6 10\n",
    ),
    Program::new(
        "review2_opt_truthiness_and_not_narrowing",
        concat!(
            "part1:\n",
            "    flags = [false, true]\n",
            "    pf = flags.find(x => not x)\n",
            "    pt = flags.find(x => x)\n",
            "    pn = flags.find(x => x and not x)\n",
            "    print(1 if pf else 0, 1 if pt else 0, 1 if pn else 0)\n",
            "    print(1 if pf != null else 0, 1 if not pf else 0, 1 if not pn else 0)\n",
            "    z = [0, 5].find(x => x == 0)\n",
            "    nz = [0, 5].find(x => x > 0)\n",
            "    print(1 if z else 0, nz + 10 if nz else 0)\n",
            "    g = Grid(\"S.\\n.E\")\n",
            "    s = g.find(\"S\")\n",
            "    e = g.find(\"E\")\n",
            "    if s and e:\n",
            "        print(s, e)\n",
            "    fn check_flag(v):\n",
            "        if not v:\n",
            "            return \"no\"\n",
            "        return \"yes\" if v else \"bad\"\n",
            "    print(check_flag(pn), check_flag(pf), check_flag(pt))\n",
            "    fn bump_opt(n):\n",
            "        if not n:\n",
            "            return -1\n",
            "        return n + 1\n",
            "    print(bump_opt(z), bump_opt(nz))\n",
        ),
        "0 1 0\n1 1 1\n0 15\n(0, 0) (1, 1)\nno no yes\n-1 6\n",
    ),
    Program::new(
        "review2_comprehension_if_facts",
        concat!(
            "part1:\n    p = f(3)\n    xs = [1, 2]\n    print([p + x for x in xs if p != null], [p for x in xs if p != null])\n",
            find!()
        ),
        "[4, 5] [3, 3]\n",
    ),
    Program::new(
        "review2_loop_variable_and_null",
        concat!(
            "part1:\n    for i in range(3):\n        print(i + 1)\n        i = null\n",
            "    for x in [1, 2]:\n        x = f(x)\n        print(x)\n",
            find!()
        ),
        "1\n2\n3\n1\n2\n",
    ),
    Program::new(
        "review2_while_one",
        concat!(
            "part1:\n    while 1:\n        q = f(1)\n        if q != null:\n            break\n    print(q + 1)\n    print(not null)\n",
            find!()
        ),
        "2\ntrue\n",
    ),
    // ---- Stage 2: порядок вычислений, +=, короткое замыкание сравнений, dict_at_mut
    Program::new(
        "fix_s2_aug_assign",
        concat!(
            "part1:\n",
            "    xs = [10, 30]\n",
            "    indices = [1, 0]\n",
            "    xs[indices.pop()] += 5\n",
            "    print(xs, indices)\n",
            "    ys = [10, 20]\n",
            "    ys[0] += ys.pop()\n",
            "    print(ys)\n",
            "    m = [[1, 2]]\n",
            "    m[0][1] += 10\n",
            "    print(m)\n",
        ),
        "[15, 30] [1]\n[30]\n[[1, 12]]\n",
    ),
    Program::new(
        "fix_s2_eval_order",
        concat!(
            "part1:\n",
            "    xs = [2, 4]\n",
            "    print(xs[0] + xs.pop(0))\n",
            "    ys = [2, 4]\n",
            "    print(ys[1], ys.pop(0))\n",
            "    zs = [1, 2]\n",
            "    print([zs[0], zs.pop(0)])\n",
        ),
        "4\n4 2\n[1, 1]\n",
    ),
    Program::new(
        "fix_s2_chained_compare_short_circuit",
        concat!(
            "part1:\n",
            "    xs = []\n",
            "    print(3 < 2 < xs.pop())\n",
            "    fn bump(c):\n",
            "        c[0] += 1\n",
            "        return 2\n",
            "    cnt = [0]\n",
            "    print(1 < bump(cnt) < 3, cnt)\n",
        ),
        "false\ntrue [1]\n",
    ),
    Program::new(
        "fix_s2_dict_at_mut_missing_key",
        "part1:\n    m = {\"a\": [1]}\n    m[\"b\"].append(2)\n",
        "",
    )
    .stops_with("строка 3: в словаре нет ключа \"b\""),
    // ---- Stage 3: IfExp с опциональным результатом
    Program::new(
        "fix_s3_if_exp_optional",
        concat!(
            "part1:\n",
            "    p = 1 if true else null\n",
            "    q = null if false else \"ok\"\n",
            "    r = \"ok\" if true else null\n",
            "    print(p, q, r)\n",
        ),
        "1 ok ok\n",
    ),
    // ---- Stage 4: сохранённые стрелочные функции и косвенная мутация параметров
    Program::new(
        "fix_s4_stored_lambda_loop_capture",
        concat!(
            "part1:\n",
            "    for s in [\"a\"]:\n        print(s)\n",
            "    for s in [\"b\"]:\n        print(s)\n",
            "    for s in [\"c\"]:\n        print(s)\n",
            "    for s in [\"d\"]:\n        print(s)\n",
            "    for s in [\"e\"]:\n        print(s)\n",
            "    for s in [\"x\", \"y\"]:\n",
            "        g = k => s + k\n",
            "        print(s, g(\"!\"))\n",
        ),
        "a\nb\nc\nd\ne\nx x!\ny y!\n",
    ),
    Program::new(
        "fix_s4_stored_lambda_common_capture",
        concat!(
            "common:\n",
            "    p = 1\n",
            "    xs = [10]\n",
            "    fn add_p(v):\n",
            "        return v + p\n\n",
            "part1:\n",
            "    g = x => p + xs[0] + x\n",
            "    h = x => add_p(x)\n",
            "    p = 2\n",
            "    xs.append(20)\n",
            "    print(g(5), h(5))\n",
        ),
        "16 6\n",
    ),
    Program::new(
        "fix_s4_stored_lambda_mut_param_capture",
        concat!(
            "part1:\n",
            "    fn f(xs):\n",
            "        xs.append(1)\n",
            "        g = i => xs[i]\n",
            "        xs.append(2)\n",
            "        print(g(0), xs)\n",
            "    a = [10]\n",
            "    f(a)\n",
        ),
        "10 [10, 1, 2]\n",
    ),
    Program::new(
        "fix_s4_indirect_param_mutation",
        concat!(
            "part1:\n",
            "    fn push(xs, v):\n",
            "        xs.append(v)\n",
            "    fn update(groups):\n",
            "        push(groups[0], 9)\n",
            "    gs = [[1]]\n",
            "    update(gs)\n",
            "    print(gs)\n",
        ),
        "[[1, 9]]\n",
    ),
    // ---- Stage 5: множества, solve/extrapolate для float, AocCmp/Grid, вложенные образцы for
    Program::new(
        "fix_s5_set_ops",
        concat!(
            "part1:\n",
            "    merged = {1, 2} | {2, 3}\n",
            "    merged.add(4)\n",
            "    diff_s = merged -- [2]\n",
            "    print(merged, diff_s)\n",
        ),
        "{1, 2, 3, 4} {1, 3, 4}\n",
    ),
    Program::new(
        "fix_s5_solve_extrapolate_float",
        "part1:\n    print(solve([[2.0]], [4.0]), extrapolate([1.0, 4.0], 2))\n",
        "[2.0] 7.0\n",
    ),
    Program::new(
        "fix_s5_float_grid_ordering",
        concat!(
            "part1:\n",
            "    xs = [1.5, 0.5]\n",
            "    xs.sort()\n",
            "    print(xs, sorted([(1, 2.5), (1, 0.5)]), min([4, 9], key=x => sqrt(x)), cycle(Grid(\"ab\\ncd\"), g => g.rotate()))\n",
        ),
        "[0.5, 1.5] [(1, 0.5), (1, 2.5)] 4 (0, 4)\n",
    ),
    Program::new(
        "fix_s5_nested_for_patterns",
        concat!(
            "part1:\n",
            "    for (a, (b, c)) in [(1, (2, 3))]:\n",
            "        print(a, b, c)\n",
            "    for (k, (s, n)) in {\"k\": (10, 20)}:\n",
            "        print(k, s, n)\n",
        ),
        "1 2 3\nk 10 20\n",
    ),
    // ---- Stage 6 & 7: crt, fdiv, fmod, dfs, lcm, toposort, i64::MIN, ipow, dijkstra, Show > 6, синтаксис
    Program::new(
        "fix_s6_math_and_graphs",
        concat!(
            "part1:\n",
            "    print(crt(3, 1_000_000_007, 5, 1_000_000_009))\n",
            "    print(100000000000000000000.0 % 3.0, 1e17 % 3.0)\n",
            "    g = {0: [1, 2, 3], 1: [3], 2: [], 3: []}\n",
            "    print(dfs(0, v => g[v]))\n",
            "    print(lcm([0, 6]), lcm([0]), lcm([]))\n",
            "    print(toposort([\"a\", \"a\", \"b\"], {\"a\": [\"b\"], \"x\": [\"b\"]}))\n",
        ),
        "(1000000015000000059, 1000000016000000063)\n1.0 1.0\n[0, 1, 3, 2]\n0 0 1\n[\"a\", \"b\"]\n",
    ),
    Program::new(
        "fix_s7_edges_and_syntax",
        concat!(
            "part1:\n",
            "    print(-9223372036854775808, \"-9223372036854775808\".nums())\n",
            "    print(1 ** 5_000_000_000)\n",
            "    w = {\"a\": [(\"b\", 9223372036854775807)], \"b\": []}\n",
            "    print(dijkstra(\"a\", v => w[v]))\n",
            "    print((1, 2, 3, 4, 5, 6, 7))\n",
            "    fn pair(a, b,):\n",
            "        return a, b\n",
            "    print(pair(3, 4,))\n",
        ),
        "-9223372036854775808 [-9223372036854775808]\n1\n{\"a\": 0, \"b\": 9223372036854775807}\n(1, 2, 3, 4, 5, 6, 7)\n(3, 4)\n",
    ),
    Program::new("fix_s6_fdiv_zero", "part1:\n    print(1.0 / 0.0)\n", "")
        .stops_with("строка 2: деление на ноль"),
    Program::new(
        "fix_s6_dataset_fdiv_zero",
        "part1:\n    print([1.0] / 0.0)\n",
        "",
    )
    .stops_with("строка 2: деление на ноль"),
];

pub const BROKEN: &[Broken] = &[
    // ---- вторая рецензия
    Broken {
        name: "review2_same_container_two_mutating_params",
        source: concat!(
            "common:\n    best = []\n    seen = set()\n\n",
            "part1:\n    fn both(a, b):\n        a.append(2)\n        b.append(3)\n        seen.add(1)\n    both(best, best)\n"
        ),
        messages: &[
            "строка 10: один и тот же контейнер передан двум параметрам, которые функция «both» меняет",
        ],
    },
    Broken {
        name: "review2_lambda_returned",
        source: "part1:\n    fn make():\n        return x => x + 1\n    print(make())\n",
        messages: &["строка 4: функцию-значение нельзя напечатать"],
    },
    Broken {
        name: "review2_lambda_in_list_printed",
        source: "part1:\n    fs = [x => x + 1]\n    print(fs)\n",
        messages: &["строка 3: функцию-значение нельзя напечатать"],
    },
    Broken {
        name: "review2_lambda_in_str",
        source: "part1:\n    g = x => x + 1\n    print(str(g))\n",
        messages: &["строка 3: функцию-значение нельзя напечатать"],
    },
    Broken {
        name: "review2_curried_lambda_unresolved",
        source: "part1:\n    g = x => y => x + y\n",
        messages: &["строка 2: не удалось вывести тип параметра «x» стрелочной функции"],
    },
    Broken {
        name: "review2_lambda_in_set",
        source: "part1:\n    s = {x => x + 1}\n",
        messages: &[
            "строка 2: ключом словаря и элементом множества может быть число, строка, символ, логическое значение или кортеж из них, а здесь функция",
        ],
    },
    Broken {
        name: "review2_lambda_returned_null_capture",
        source: concat!(
            "part1:\n",
            "    fn bad():\n",
            "        p = f(1)\n",
            "        if p != null:\n",
            "            g = x => p + x\n",
            "            p = null\n",
            "            return g\n",
            "        return x => x\n",
            "    print(bad()(1))\n",
            find!()
        ),
        messages: &[
            "строка 7: стрелочная функция «g» использует «p», которое здесь может оказаться null",
        ],
    },
    Broken {
        name: "review2_lambda_as_param_unresolved",
        source: "part1:\n    fn keep(f, xs):\n        return len(xs)\n    print(keep(x => 1, [1]))\n",
        messages: &["строка 4: не удалось вывести тип параметра «x» стрелочной функции"],
    },
    Broken {
        name: "review2_lambda_param_called",
        source: "part1:\n    fn twice(f, x):\n        return f(f(x))\n    print(twice(3, 5))\n",
        messages: &[
            "строка 4: параметр «f» функции «twice» ожидает функцию, а передано целое число",
        ],
    },
    Broken {
        name: "review2_lambda_compared",
        source: "part1:\n    g = x => x + 1\n    print(g == g)\n",
        messages: &["строка 3: функцию-значение нельзя сравнивать"],
    },
    // части одного контейнера в двух аргументах: обе ссылки на `nested` Rust не пропустит
    Broken {
        name: "review2_parts_of_one_container",
        source: concat!(
            "part1:\n    nested = [[1], [2]]\n    fn both(a, b):\n        a.append(2)\n        b.append(3)\n",
            "    both(nested[0], nested[1])\n    print(nested)\n"
        ),
        messages: &["строка 6: параметры функции «both» получают части одного контейнера «nested»"],
    },
    // цикл `for` может закончиться без break: после него p всё ещё может быть null
    Broken {
        name: "review_null_after_break_in_for",
        source: concat!(
            "part1:\n    p = f(0)\n    for i in range(5):\n        p = f(i)\n        if p != null:\n            break\n    print(p + 1)\n",
            find!()
        ),
        messages: &["строка 7: значение может оказаться null"],
    },
    // значение, которому внутри цикла присваивают null, во второй итерации не проверено
    Broken {
        name: "review_null_reassigned_in_loop",
        source: concat!(
            "part1:\n    p = f(1)\n    if p != null:\n        for i in range(3):\n            print(p + 1)\n            p = null\n",
            find!()
        ),
        messages: &["строка 5: значение может оказаться null"],
    },
    // во второй итерации условие `p > 0` проверяет непроверенное значение (печать null разрешена)
    Broken {
        name: "review_null_reassigned_in_while",
        source: concat!(
            "part1:\n    p = f(1)\n    if p != null:\n        while p > 0:\n            print(p)\n            p = null\n",
            find!()
        ),
        messages: &["строка 4: значение может оказаться null"],
    },
    // сохранённая стрелочная функция вызывается там, где захваченное значение может быть null
    Broken {
        name: "review_stored_lambda_after_null",
        source: concat!(
            "part1:\n    p = f(1)\n    if p != null:\n        g = x => p + x\n    print(g(1))\n",
            find!()
        ),
        messages: &[
            "строка 5: стрелочная функция «g» использует «p», которое здесь может оказаться null",
        ],
    },
    Broken {
        name: "review_stored_lambda_then_null",
        source: concat!(
            "part1:\n    p = f(1)\n    g = x => p + x\n    p = null\n    print(g(1))\n",
            find!()
        ),
        messages: &[
            "строка 5: стрелочная функция «g» использует «p», которое здесь может оказаться null",
        ],
    },
    Broken {
        name: "review_or_wrong_facts",
        source: concat!(
            "part1:\n    p = f(0)\n    if p != null or p + 1 > 0:\n        print(\"yes\")\n",
            find!()
        ),
        messages: &["строка 3: значение может оказаться null"],
    },
    Broken {
        name: "review_compare_with_null",
        source: "part1:\n    print(1 < null)\n",
        messages: &["строка 2: с null можно сравнивать только на равенство: == или !="],
    },
    Broken {
        name: "review_unused_lambda_unresolved",
        source: "part1:\n    f = x => x[0]\n",
        messages: &["строка 2: не удалось вывести тип параметра «x» стрелочной функции"],
    },
    Broken {
        name: "review_lambda_in_list_compared",
        source: "part1:\n    a = [x => x + 1]\n    b = [x => x + 2]\n    print(a == b)\n",
        messages: &["строка 4: функцию-значение нельзя сравнивать"],
    },
    Broken {
        name: "review_empty_list_sum",
        source: "part1:\n    xs = []\n    print(sum(xs))\n",
        messages: &["строка 3: не удалось вывести тип элемента списка в sum"],
    },
    Broken {
        name: "review_print_lambda",
        source: "part1:\n    f = x => x + 1\n    print(f)\n",
        messages: &["строка 3: функцию-значение нельзя напечатать"],
    },
    Broken {
        name: "review_two_lambdas_arity_mismatch",
        source: "part1:\n    if 1 > 0:\n        g = x => x + 1\n    else:\n        g = (x, y) => x + y\n    print(g(1))\n",
        messages: &["строка 5: «g»"],
    },
    // ---- Stage 3: потоковый анализ (common, while/break, continue)
    Broken {
        name: "fix_s3_common_conditional_var",
        source: "common:\n    if false:\n        answer = 42\npart1:\n    print(answer)\n",
        messages: &["строка 5: переменная «answer» может быть не задана в этом месте"],
    },
    Broken {
        name: "fix_s3_common_return",
        source: "common:\n    return\npart1:\n    pass\n",
        messages: &["строка 2: return допустим только внутри функции или части задачи"],
    },
    Broken {
        name: "fix_s3_while_null_break",
        source: concat!(
            "part1:\n",
            "    g = Grid(\"a\")\n",
            "    p = g.find(\"Z\")\n",
            "    while p == null:\n",
            "        break\n",
            "    print(p[0])\n",
        ),
        messages: &["строка 6: значение может оказаться null"],
    },
    Broken {
        name: "fix_s3_continue_null_reset",
        source: concat!(
            "part1:\n",
            "    p = f(1)\n",
            "    if p != null:\n",
            "        for i in range(2):\n",
            "            print(p + 1)\n",
            "            if i == 0:\n",
            "                p = null\n",
            "                continue\n",
            find!()
        ),
        messages: &["строка 5: значение может оказаться null"],
    },
    // ---- Stage 4: скрытый алиасинг common и проверки null для стрелочных функций
    Broken {
        name: "fix_s4_hidden_common_aliasing",
        source: concat!(
            "common:\n",
            "    xs = [5]\n\n",
            "part1:\n",
            "    fn add_to(p):\n",
            "        p.append(1)\n",
            "        xs.append(2)\n",
            "    add_to(xs)\n",
        ),
        messages: &[
            "строка 8: общий контейнер «xs» передан параметром функции «add_to», которая сама обращается к «xs»",
        ],
    },
    Broken {
        name: "fix_s4_lambda_null_in_map",
        source: concat!(
            "part1:\n",
            "    p = f(1)\n",
            "    if p != null:\n",
            "        g = x => p + x\n",
            "        p = null\n",
            "        print([1].map(g))\n",
            find!()
        ),
        messages: &[
            "строка 6: стрелочная функция «g» использует «p», которое здесь может оказаться null",
        ],
    },
    Broken {
        name: "fix_s4_lambda_null_nested_in_map",
        source: concat!(
            "part1:\n",
            "    p = f(1)\n",
            "    if p != null:\n",
            "        g = x => p + x\n",
            "        p = null\n",
            "        print([1].map(y => g(y)))\n",
            find!()
        ),
        messages: &[
            "строка 6: стрелочная функция «g» использует «p», которое здесь может оказаться null",
        ],
    },
    // ---- Stage 5: арифметика множеств и проверки типов встроенных функций
    Broken {
        name: "fix_s5_set_arithmetic",
        source: "part1:\n    a = {1, 2} + {3, 4}\n",
        messages: &["строка 2: арифметика определена для списков"],
    },
    Broken {
        name: "fix_s5_mean_str",
        source: "part1:\n    print(mean([\"a\"]))\n",
        messages: &["строка 2: ожидалось число, а получено строка"],
    },
    Broken {
        name: "fix_s5_cumsum_str",
        source: "part1:\n    print(cumsum([\"a\"]))\n",
        messages: &["строка 2: ожидалось число, а получено строка"],
    },
    Broken {
        name: "fix_s5_lcm_float",
        source: "part1:\n    print(lcm([1.5]))\n",
        messages: &["строка 2: несовместимые типы: Int и Float"],
    },
    Broken {
        name: "fix_s5_set_add_float",
        source: "part1:\n    s = set()\n    s.add(1.5)\n",
        messages: &["строка 3: ключом словаря и элементом множества может быть"],
    },
    Broken {
        name: "fix_s5_set_add_list",
        source: "part1:\n    s = set()\n    s.add([1])\n",
        messages: &["строка 3: ключом словаря и элементом множества может быть"],
    },
    // ---- Stage 7: лимит кортежа и отступ меньше базового
    Broken {
        name: "fix_s7_tuple_too_long",
        source: "part1:\n    t = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)\n",
        messages: &["строка 2: кортеж может содержать не более 12 элементов"],
    },
    Broken {
        name: "fix_s7_dedent_below_base",
        source: "    part1:\n        print(1)\n  part2:\n      print(2)\n",
        messages: &["строка 3: отступ не совпадает ни с одним из открытых блоков"],
    },
];
