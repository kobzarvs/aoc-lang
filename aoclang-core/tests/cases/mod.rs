//! Эталонные программы: что печатает язык и что отвергает компилятор.
//!
//! Ожидаемые числа посчитаны руками по правилам раздела 4 спецификации (деление нацело вниз,
//! остаток со знаком делителя, унарный минус сильнее `* / %` и слабее `**`).

use crate::support::{Broken, Program};

mod ravel;
mod review;
pub mod dec03;
pub mod pipelines;
pub mod revision_flow;
pub mod revision_patterns;

pub use ravel::{BROKEN as RAVEL_BROKEN, PROGRAMS as RAVEL_PROGRAMS};
pub use review::{BROKEN as REVIEW_BROKEN, PROGRAMS as REVIEW_PROGRAMS};

pub const PROGRAMS: &[Program] = &[
    Program::new(
        "basics",
        "common:\n    n = 5\n    fn twice(x):\n        return x * 2\n\npart1:\n    x = n * 2 + 1\n    print(x)\n    print(twice(x))\n    print(\"привет\")\n    print(7 / 2)\n    print(-7 / 2)\n    print(7 % 3)\n    print(-7 % 3)\n    print(2 ** 10)\n    print(-2 ** 2)\n    print(1.5 + 1)\n    print(1 < 2 and not (3 > 4))\n    print(\"a\" + \"b\" * 3)\n\npart2:\n    total = 0\n    for i in range(5):\n        if i == 2:\n            continue\n        if i == 4:\n            break\n        total += i\n    print(total)\n    p = null\n    if p == null:\n        print(\"нет\")\n    p = 3\n    if p != null:\n        print(p + 1)\n    while total < 100:\n        total = total * 10 + 7\n        if total > 500:\n            break\n    print(total)\n",
        "11\n22\nпривет\n3\n-4\n1\n2\n1024\n-4\n2.5\ntrue\nabbb\n4\nнет\n4\n477\n",
    ),
    // общая переменная читается функцией; часть меняет свою копию
    Program::new(
        "functions",
        "common:\n    base = 10\n    fn add_base(x):\n        return x + base\n    fn pick(n):\n        if n > 0:\n            return n * 2\n        return null\n\npart1:\n    print(add_base(5))\n    r = pick(3)\n    if r != null:\n        print(r)\n    q = pick(-3)\n    if q == null:\n        print(\"пусто\")\n    else:\n        print(q)\n    print(q)\n\npart2:\n    base = 100\n    print(add_base(7))\n    print(base)\n",
        "15\n6\nпусто\nnull\n107\n100\n",
    ),
    // рекурсия и «может отсутствовать»
    Program::new(
        "recursion",
        "part1:\n    fn down(n):\n        if n == 0:\n            return null\n        if n == 5:\n            return n\n        return down(n - 1)\n    print(down(10))\n    print(down(4))\n    fn fact(n):\n        if n <= 1:\n            return 1\n        return n * fact(n - 1)\n    print(fact(20))\n",
        "5\nnull\n2432902008176640000\n",
    ),
    // вызов по цепочке сравнений и без скобок
    Program::new(
        "ranges",
        "part1:\n    x = 7\n    print(0 <= x < 10)\n    print(3 != x != 5)\n    print(abs(-5), abs(5.5))\n    print(min(3, 1, 2), max(3, 1, 2))\n    print(str(12) + \"!\", int(\"42\") + 1, float(\"2.5\") * 2)\n    print(max(4, 2.5))\n",
        "true\ntrue\n5 5.5\n1 3\n12! 43 5.0\n4.0\n",
    ),
    // переменная, которой присваивали только null: тип значения подсказывает использование после проверки
    Program::new(
        "null_only",
        "part1:\n    p = null\n    if p != null:\n        print(p + 1)\n    q = p\n    print(q)\n    if q == null:\n        print(\"пусто\")\n",
        "null\nпусто\n",
    ),
    // одна часть по AOC_PART; ввод целиком
    Program::with_input(
        "input_text",
        "part1:\n    text = input()\n    print(text + \"!\")\n",
        "abc\n",
        "abc\n!\n",
    )
    .part("1"),
    Program::new(
        "only_part2",
        "part1:\n    print(1)\n\npart2:\n    print(2)\n",
        "2\n",
    )
    .part("2"),
    // остановки во время выполнения
    Program::new(
        "zero_divisor",
        "part1:\n    x = 5\n    print(x)\n    print(x / 0)\n",
        "",
    )
    .stops_with("строка 4: деление на ноль"),
    Program::new(
        "zero_modulus",
        "part1:\n    x = 5\n    print(x % (x - 5))\n",
        "",
    )
    .stops_with("строка 3: деление на ноль"),
    Program::new(
        "assert_fails",
        "part1:\n    n = 3\n    assert n == 4\n    print(\"не должно напечататься\")\n",
        "",
    )
    .stops_with("строка 3: assert не выполнено: 3 == 4"),
    Program::new("assert_plain", "part1:\n    assert 1 > 2\n", "")
        .stops_with("строка 2: assert не выполнено"),
    Program::new(
        "missing_input",
        "part1:\n    print(1)\n    print(input())\n",
        "",
    )
    .missing_input()
    .stops_with("строка 3: не найден файл ввода"),
    // ---- данные: списки, кортежи, циклы по образцу, включения
    Program::new(
        "lists",
        "part1:\n    xs = [3, 1, 2]\n    print(xs)\n    print(xs[0], xs[-1], xs[1:])\n    xs.append(4)\n    xs[0] = 9\n    print(xs, len(xs), sum(xs), min(xs), max(xs))\n    total = 0\n    for x in xs:\n        total += x\n    print(total)\n    for i, x in xs:\n        print(i, x)\n    print([x * 2 for x in xs if x > 1])\n    print(sorted(xs), reversed(xs))\n    print(2 in xs, 5 not in xs)\n    a, b = [7, 8]\n    print(a, b)\n    p = (1, \"x\")\n    print(p, p[0])\n    xs.remove(1)\n    xs.insert(0, 5)\n    print(xs.pop(), xs)\n    ys = [[1, 2], [3]]\n    ys[1].append(4)\n    print(ys, ys[0][1])\n",
        "[3, 1, 2]\n3 2 [1, 2]\n[9, 1, 2, 4] 4 16 1 9\n16\n0 9\n1 1\n2 2\n3 4\n[18, 4, 8]\n[1, 2, 4, 9] [4, 2, 1, 9]\ntrue true\n7 8\n(1, \"x\") 1\n4 [5, 9, 2]\n[[1, 2], [3, 4]] 2\n",
    ),
    Program::new(
        "strings",
        "part1:\n    text = \"2 3\\n5\\n\\n7 8\"\n    print(text.lines())\n    print(text.nums())\n    print(text.blocks())\n    print(\"a  b c\".words())\n    print(\"x,y,z\".split(\",\"))\n    print(\"42\".int() + 1, \"2.5\".float() * 2)\n    print(\"  ab \".strip(), \"ab\".upper(), \"AB\".lower())\n    print(\"aXbXc\".replace(\"X\", \"-\"))\n    print(\"abc\".starts(\"ab\"), \"abc\".ends(\"bc\"), \"abcabc\".find(\"ca\"), \"abc\".find(\"z\"))\n    print(\"-\".join([\"a\", \"b\"]))\n    print(\"abc\".chars())\n    s = \"hello\"\n    print(s[0], s[1:3], s[-2:])\n    for c in \"ab\":\n        print(c)\n    print(\"el\" in s, \"z\" in s, \"x=-2 2-4\".nums())\n",
        "[\"2 3\", \"5\", \"\", \"7 8\"]\n[2, 3, 5, 7, 8]\n[[\"2 3\", \"5\"], [\"7 8\"]]\n[\"a\", \"b\", \"c\"]\n[\"x\", \"y\", \"z\"]\n43 5.0\nab AB ab\na-b-c\ntrue true 2 -1\na-b\n['a', 'b', 'c']\nh el lo\na\nb\ntrue false [-2, 2, 4]\n",
    ),
    Program::new(
        "dicts",
        "part1:\n    m = {\"b\": 2, \"a\": 1}\n    print(m)\n    m[\"c\"] = 3\n    m[\"a\"] = m[\"a\"] + 10\n    print(m[\"a\"], m.get(\"z\", 0), \"c\" in m)\n    print(m.keys(), m.values())\n    for k, v in m:\n        print(k, v)\n    print(count_by(\"abca\".chars()))\n    print(group_by([1, 2, 3, 4], x => x % 2))\n    m.update({\"d\": 4})\n    print(m.pop(\"b\"), m)\n    s = {1, 2, 2, 3}\n    s.add(4)\n    s.discard(1)\n    print(s, 2 in s)\n    for x in s:\n        print(x)\n    counts = {}\n    for w in \"a b a\".words():\n        counts[w] = counts.get(w, 0) + 1\n    print(counts)\n",
        "{\"a\": 1, \"b\": 2}\n11 0 true\n[\"a\", \"b\", \"c\"] [11, 2, 3]\na 11\nb 2\nc 3\n{'a': 2, 'b': 1, 'c': 1}\n{0: [2, 4], 1: [1, 3]}\n2 {\"a\": 11, \"c\": 3, \"d\": 4}\n{2, 3, 4} true\n2\n3\n4\n{\"a\": 2, \"b\": 1}\n",
    ),
    Program::new(
        "lambdas",
        "part1:\n    xs = [1, 2, 3, 4]\n    print(xs.map(x => x * 2))\n    print(xs.filter(x => x % 2 == 0))\n    print(xs.reduce((a, b) => a + b, 0))\n    n = 10\n    print(xs.map(x => x + n))\n    f = x => x * x\n    print(xs.map(f), f(5))\n    pts = [(2, \"b\"), (1, \"a\")]\n    pts.sort(key=p => p[0])\n    print(pts)\n    print(sorted([\"bb\", \"a\"], key=s => len(s), reverse=true))\n    print(zip([1, 2], [\"a\", \"b\"]))\n    print(pairs([1, 2, 3]), triples([1, 2, 3, 4]))\n    print(transpose([[1, 2], [3, 4]]), flatten([[1], [2, 3]]))\n    print(repeat(\"x\", 3), set([1, 1, 2]), unique([1, 2, 1]))\n    print(find([true, false, true]), all([true, 1 == 1]), any([false]))\n    print(cumsum([1, 2, 3]), diff([1, 4, 9]), prod([2, 3, 4]))\n    print(mean([1, 2]), median([3, 1, 2]), gcd(12, 18), lcm([4, 6]))\n    print(sign(-5), sqrt(16), floor(2.7), ceil(2.1), round(2.5), abs([-1, 2]))\n",
        "[2, 4, 6, 8]\n[2, 4]\n10\n[11, 12, 13, 14]\n[1, 4, 9, 16] 25\n[(1, \"a\"), (2, \"b\")]\n[\"bb\", \"a\"]\n[(1, \"a\"), (2, \"b\")]\n[(1, 2), (2, 3)] [(1, 2, 3), (2, 3, 4)]\n[[1, 3], [2, 4]] [1, 2, 3]\n[\"x\", \"x\", \"x\"] {1, 2} [1, 2]\n[0, 2] true false\n[1, 3, 6] [3, 5] 24\n1.5 2 6 12\n-1 4.0 2 3 3 [1, 2]\n",
    ),
    Program::new(
        "functions_data",
        "part1:\n    fn push_all(xs, n):\n        for i in range(n):\n            xs.append(i)\n    fn total(xs):\n        return xs.reduce((a, b) => a + b, 0)\n    fn first_key(m):\n        for k in m:\n            return k\n        return null\n    xs = []\n    push_all(xs, 3)\n    print(xs, total(xs), first_key({\"b\": 1, \"a\": 2}))\n",
        "[0, 1, 2] 3 a\n",
    ),
    Program::new(
        "loop_rules",
        "part1:\n    pts = [(1, 2), (3, 4)]\n    for a, b in pts:\n        print(a, b)\n    for i, (a, b) in pts:\n        print(i, a + b)\n    for (a, b) in pts:\n        print(b, a)\n    for i, t in [(1, 2, 3)]:\n        print(i, t[2])\n    x = \"s\"\n    for x in [1]:\n        print(x + 1)\n    print(x + \"!\")\n    for i, w in [\"ab\", \"cd\"]:\n        print(i, w)\n",
        "1 2\n3 4\n0 3\n1 7\n2 1\n4 3\n0 3\n2\ns!\n0 ab\n1 cd\n",
    ),
    // ---- операции над наборами данных: примеры из раздела 9 спецификации
    Program::new(
        "datasets",
        "part1:\n    xs = [3, 1, 4, 1, 5]\n    ys = xs * 2 + 1\n    print(ys)\n    big = xs[xs > 2]\n    print(big)\n    print(find(xs == 1))\n    print(sum(xs[xs > 2]))\n    print([1, 2, 2, 3] -- [2], [1, 2, 3] & [2, 3, 4], [1, 2, 3] ^ [2, 3, 4], [1, 2] ++ [2, 3])\n    print(xs / 2, xs % 2, xs ** 2, 10 - xs, [1, 2] + [10, 20])\n    a = {1, 2, 3}\n    b = {2, 3, 4}\n    print(a -- b, a & b, a | b, a ^ b)\n    print([1.5, 2.5] * 2, xs < ys, xs == [3, 1, 4, 1, 5])\n    print(len(xs[xs > 1]), xs[xs > 1] ++ [0], min(xs, 3), max(xs, 2))\n",
        "[7, 3, 9, 3, 11]\n[3, 4, 5]\n[1, 3]\n12\n[1, 3] [2, 3] [1, 4] [1, 2, 2, 3]\n[1, 0, 2, 0, 2] [1, 1, 0, 1, 1] [9, 1, 16, 1, 25] [7, 9, 6, 9, 5] [11, 22]\n{1} {2, 3} {1, 2, 3, 4} {1, 4}\n[3.0, 5.0] [true, true, true, true, true] [true, true, true, true, true]\n3 [3, 4, 5, 0] [3, 1, 3, 1, 3] [3, 2, 4, 2, 5]\n",
    ),
    Program::new(
        "mask_lengths",
        "part1:\n    xs = [1, 2]\n    print(xs[[true]])\n",
        "",
    )
    .stops_with("строка 3: длина маски не совпадает с длиной списка: 1 и 2"),
    Program::new("zip_lengths", "part1:\n    print([1, 2] + [1])\n", "")
        .stops_with("строка 2: длины списков в поэлементной операции не совпадают: 2 и 1"),
    // ---- сетка и обходы
    Program::new(
        "grid_basics",
        "part1:\n    g = Grid(\"abc\\ndef\\nghi\")\n    print(g.w, g.h, len(g))\n    print(g[1, 1])\n    g[0, 0] = \"X\"\n    print(g)\n    print(g.find(\"h\"), g.find(\"z\"))\n    print(g.find_all(\"h\"), g.count(\"h\"))\n    print(g.rows, g.cols)\n    print(g.neighbors((1, 1)), g.neighbors((0, 0), diag=true))\n    print(g.rotate())\n    print(g.flip())\n    print(g.transpose())\n    total = 0\n    for x, y in g:\n        total += x + y\n    print(total)\n    print(DIRS4, DIRS8)\n    print(len(Grid(\"aab\\nccb\").regions()), len(Grid(\"aab\\nccb\").regions(diag=true)))\n    print(Grid([\"ab\", \"cd\"]).cols)\n",
        "3 3 9\ne\nXbc\ndef\nghi\n(1, 2) null\n[(1, 2)] 1\n[\"Xbc\", \"def\", \"ghi\"] [\"Xdg\", \"beh\", \"cfi\"]\n[(1, 0), (2, 1), (1, 2), (0, 1)] [(1, 0), (0, 1), (1, 1)]\ngdX\nheb\nifc\nghi\ndef\nXbc\nXdg\nbeh\ncfi\n18\n[(0, -1), (1, 0), (0, 1), (-1, 0)] [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]\n3 3\n[\"ac\", \"bd\"]\n",
    ),
    // Advent of Code 2022, день 12 (пример из условия): кратчайший путь по сетке
    Program::with_input(
        "maze",
        "common:\n    g = Grid(input())\n    start = g.find(\"S\")\n    goal = g.find(\"E\")\n    if start != null and goal != null:\n        g[start] = \"a\"\n        g[goal] = \"z\"\n\npart1:\n    if start != null and goal != null:\n        route = g.path(start, goal, passable=(a, b) => b.code() - a.code() <= 1)\n        if route != null:\n            print(len(route) - 1)\n    if goal != null:\n        dist = g.bfs(goal, passable=(a, b) => a.code() - b.code() <= 1)\n        print(dist[(0, 0)])\n\npart2:\n    if goal == null:\n        return\n    best = g.w * g.h\n    for x, y in g:\n        if g[x, y] == \"a\":\n            route = g.path((x, y), goal, passable=(a, b) => b.code() - a.code() <= 1)\n            if route != null and len(route) - 1 < best:\n                best = len(route) - 1\n    print(best)\n",
        "Sabqponm\nabcryxxl\naccszExk\nacctuvwj\nabdefghi\n",
        "31\n31\n29\n",
    ),
    Program::new(
        "graphs",
        "part1:\n    edges = {\"a\": [\"b\", \"c\"], \"b\": [\"c\"], \"c\": [\"d\"], \"d\": []}\n    print(bfs(\"a\", v => edges[v]))\n    print(dfs(\"a\", v => edges[v]))\n    print(path(\"a\", \"d\", v => edges[v]), path(\"d\", \"a\", v => edges[v]))\n    w = {\"a\": [(\"b\", 1), (\"c\", 4)], \"b\": [(\"c\", 2), (\"d\", 5)], \"c\": [(\"d\", 1)], \"d\": []}\n    print(dijkstra(\"a\", v => w[v]))\n    pairs = {\"a\": [\"b\"], \"b\": [], \"x\": [\"y\"], \"y\": []}\n    print(components([\"a\", \"b\", \"x\", \"y\"], v => pairs[v]))\n    print(toposort([\"a\", \"b\", \"c\", \"d\"], edges), toposort([\"a\", \"b\"], {\"a\": [\"b\"], \"b\": [\"a\"]}))\n    grid = Grid(\"aa\\nba\")\n    print(grid.bfs((0, 0)), grid.bfs((0, 0), diag=true))\n",
        "{\"a\": 0, \"b\": 1, \"c\": 1, \"d\": 2}\n[\"a\", \"b\", \"c\", \"d\"]\n[\"a\", \"c\", \"d\"] null\n{\"a\": 0, \"b\": 1, \"c\": 3, \"d\": 4}\n[[\"a\", \"b\"], [\"x\", \"y\"]]\n[\"a\", \"b\", \"c\", \"d\"] null\n{(0, 0): 0, (0, 1): 1, (1, 0): 1, (1, 1): 2} {(0, 0): 0, (0, 1): 1, (1, 0): 1, (1, 1): 1}\n",
    ),
    Program::new(
        "simulation",
        "part1:\n    print(fixpoint(0, x => (x + 7) / 2))\n    print(cycle(1, x => x * 2 % 7))\n    print(repeat(3, x => x * 2, 4), repeat(\"x\", 3))\n    print(crt(2, 3, 3, 5), crt(1, 4, 2, 6))\n    print(solve([[2, 1], [1, -3]], [3, -2]))\n    print(extrapolate([1, 4, 9], 4), extrapolate([0, 0, 2, 6], 4))\n    n = 66\n    print(\"A\".code(), n.chr())\n",
        "(6, 3)\n(0, 3)\n48 [\"x\", \"x\", \"x\"]\n(8, 15) null\n[1.0, 1.0]\n25.0 12.0\n65 B\n",
    ),
    Program::new(
        "grid_out_of_bounds",
        "part1:\n    g = Grid(\"ab\\ncd\")\n    print(g[5, 0])\n",
        "",
    )
    .stops_with("строка 3: координаты (5, 0) вне сетки 2×2"),
    Program::new(
        "index_out_of_range",
        "part1:\n    xs = [1, 2]\n    print(xs[5])\n",
        "",
    )
    .stops_with("строка 3: индекс 5 вне списка длины 2"),
    Program::new(
        "missing_key",
        "part1:\n    m = {\"a\": 1}\n    print(m[\"b\"])\n",
        "",
    )
    .stops_with("строка 3: в словаре нет ключа \"b\""),
    // методы списка и печать сетки, которые其余 программы не используют
    Program::new(
        "list_methods",
        concat!(
            "part1:\n    xs = [3, 1, 4, 1]\n    print(xs.index(4), xs.index(9), xs.count(1))\n",
            "    xs.reverse()\n    print(xs)\n    xs.extend([5, 6])\n",
            "    print(xs, xs.pop(), xs.pop(0), xs)\n    ys = [1]\n    ys.extend(xs)\n    print(ys)\n",
            "    g = Grid(\"ab\\ncd\")\n    g.show()\n"
        ),
        "2 -1 2\n[1, 4, 1, 3]\n[1, 4, 1, 3, 5, 6] 6 1 [4, 1, 3, 5]\n[1, 4, 1, 3, 5]\nab\ncd\n",
    ),
    // Advent of Code 2021, день 1 (пример из условия)
    Program::with_input(
        "sonar",
        "common:\n    depths = input().nums()\n\npart1:\n    print(sum([1 for a, b in pairs(depths) if a < b]))\n\npart2:\n    sums = [a + b + c for a, b, c in triples(depths)]\n    print(sum([1 for a, b in pairs(sums) if a < b]))\n",
        "199\n200\n208\n210\n200\n207\n240\n269\n260\n263\n",
        "7\n5\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "function_with_two_type_sets",
        source: "part1:\n    fn f(x):\n        return x + 1\n    print(f(1), f(\"a\"))\n",
        messages: &[
            "строка 4: параметр «x» функции «f» нужен с разными типами",
            "дайте функции с другими типами второе имя",
        ],
    },
    Broken {
        name: "null_in_collection",
        source: "part1:\n    p = null\n    xs = [1, p]\n",
        messages: &[
            "строка 3: в коллекции не может храниться null: проверьте значение на null до использования",
        ],
    },
    Broken {
        name: "unchecked_grid_find",
        source: "part1:\n    g = Grid(\"ab\")\n    print(g.bfs(g.find(\"a\")))\n",
        messages: &["строка 3: значение может оказаться null"],
    },
    Broken {
        name: "mask_as_condition",
        source: "part1:\n    xs = [1]\n    if xs == [1]:\n        print(1)\n",
        messages: &[
            "строка 3: маска — не логическое значение: сведите её через all(…), any(…) или sum(…)",
        ],
    },
    Broken {
        name: "unknown_method",
        source: "part1:\n    xs = [1]\n    ys = xs.apend(2)\n",
        messages: &["строка 3: у списка нет метода «apend»; может, «append»?"],
    },
    Broken {
        name: "loop_name_outside",
        source: "part1:\n    xs = [[1]]\n    for i, x in xs:\n        pass\n    print(i)\n",
        messages: &[
            "строка 5: имя «i» принадлежит циклу или списковому включению: снаружи оно не видно",
        ],
    },
    Broken {
        name: "unknown_name",
        source: "part1:\n    x = 1\n    print(best)\n",
        messages: &["строка 3: неизвестное имя «best»"],
    },
    Broken {
        name: "unchecked_null",
        source: "part1:\n    fn find():\n        return null\n    p = find()\n    print(p + 1)\n",
        messages: &[
            "строка 5: значение может оказаться null: проверьте его на null до использования",
        ],
    },
    Broken {
        name: "part_variable_in_function",
        source: "part1:\n    n = 5\n    fn f():\n        return n\n    print(f())\n",
        messages: &["функция «f» не видит переменную «n» из части задачи: передайте её параметром"],
    },
    Broken {
        name: "type_mismatch",
        source: "part1:\n    x = 1\n    x = \"a\"\n",
        messages: &["строка 3: «x» здесь используется как строка, но в строке 2 это целое число"],
    },
    Broken {
        name: "return_outside_function",
        source: "part1:\n    return 5\n",
        messages: &["строка 2: return со значением допустим только внутри функции"],
    },
    Broken {
        name: "part_variable_in_other_part",
        source: "part1:\n    n = 5\n\npart2:\n    print(n)\n",
        messages: &["строка 5: неизвестное имя «n»"],
    },
    Broken {
        name: "loop_name_outside_loop",
        source: "part1:\n    for i in range(3):\n        pass\n    print(i)\n",
        messages: &[
            "строка 4: имя «i» принадлежит циклу или списковому включению: снаружи оно не видно",
        ],
    },
    Broken {
        name: "wrong_argument_count",
        source: "part1:\n    fn f(a, b):\n        return a + b\n    print(f(1))\n",
        messages: &["строка 4: функция «f» принимает 2 аргумента, а передано 1"],
    },
    // ---- эталонные тексты видов ошибок из раздела 11 спецификации
    Broken {
        name: "spec_syntax_missing_colon",
        source: "part1:\n    if 1 > 0\n        print(1)\n",
        messages: &["строка 2: ожидался «:», а найден конец строки"],
    },
    Broken {
        name: "spec_syntax_bad_indent",
        source: "part1:\n    if 1 > 0:\n    print(1)\n",
        messages: &["строка 3: ожидался блок с отступом, а найден «print»"],
    },
    Broken {
        name: "spec_unknown_name_hint",
        source: "part1:\n    count = 3\n    print(cnt)\n",
        messages: &["строка 3: неизвестное имя «cnt»; может, «count»?"],
    },
    Broken {
        name: "spec_unknown_function_hint",
        source: "part1:\n    print(sroted([1, 2]))\n",
        messages: &["строка 2: неизвестная функция «sroted»; может, «sorted»?"],
    },
    Broken {
        name: "spec_builtin_without_call",
        source: "part1:\n    print(len)\n",
        messages: &["строка 2: «len» — встроенная функция: для вызова нужны скобки, len(…)"],
    },
    Broken {
        name: "spec_may_be_unassigned",
        source: "part1:\n    n = 3\n    if n > 0:\n        best = n\n    print(best)\n",
        messages: &["строка 5: переменная «best» может быть не задана в этом месте"],
    },
    Broken {
        name: "spec_no_sections",
        source: "",
        messages: &["строка 1: нужна хотя бы одна секция part1 или part2"],
    },
    Broken {
        name: "spec_common_not_first",
        source: "part1:\n    print(1)\ncommon:\n    n = 5\n",
        messages: &["строка 1: секция common должна стоять первой"],
    },
    Broken {
        name: "spec_two_variable_mismatch",
        source: "part1:\n    a = 1\n    b = \"s\"\n    print(a + b)\n",
        messages: &["строка 4: «a» (строка 2) — целое число, а «b» (строка 3) — строка"],
    },
];
