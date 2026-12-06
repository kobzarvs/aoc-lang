//! Сквозные эталонные тесты конвейеров (`|>`, `|?>`, `|>>`, `|?>>`), ключевого слова `it`,
//! единого UFCS без точек, автораспаковки кортежей в стрелочных функциях и `dbg` / `tap`.

use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    // 1. Классические задачи AoC через конвейеры (ведущие и висящие операторы, пустые строки и комментарии)
    Program::with_input(
        "pipe_aoc_idioms",
        r#"common:
    // AoC 2022 Day 1: ведущие операторы с комментариями и пустыми строками
    calories = input()
        |> blocks

        // числа каждого блока -> сумма
        |>> nums
        |>> sum

part1:
    // Висящий оператор конвейера в конце строки
    calories |>
        max |>
        print

    calories
        |> sorted(reverse=true, first=3)
        |> sum
        |> print

    // AoC 2020 Day 10: многократное использование `it`
    [16, 10, 15, 5, 1, 11, 7, 19, 6, 12, 4]
        |> sorted
        |> [0] ++ it ++ [it[-1] + 3]
        |> diff
        |> count_by
        |> it[1] * it[3]
        |> print

part2:
    // AoC 2021 Day 1: автораспаковка троек и пар
    [199, 200, 208, 210, 200, 207, 240, 269, 260, 263]
        |> triples
        |>> (a, b, c) => a + b + c
        |> pairs
        |> count((a, b) => a < b)
        |> print

    // AoC 2015 Day 1: бессубъектный match { ... }
    "()())"
        |> strip
        |> chars
        |>> match { "(" => 1, ")" => -1 }
        |> cumsum
        |> index(-1)
        |> it + 1
        |> print

    // AoC 2021 Day 13: |?>> (filter_map) и строгий |>> parse(...)!
    raw = "1,2\n\nskip\n3,4\nfold x=5"
    pts = raw |> lines |?>> parse("{int},{int}")
    folds = raw |> lines |?>> parse("fold {word}={int}")
    strict = "10,20\n30,40" |> lines |>> parse("{int},{int}")!
    print(pts, folds, strict)
"#,
        "1000\n2000\n3000\n\n4000\n\n5000\n6000\n\n7000\n8000\n9000\n\n10000",
        "24000\n45000\n35\n5\n5\n[(1, 2), (3, 4)] [(\"x\", 5)] [(10, 20), (30, 40)]\n",
    ),
    // 2. Приоритеты со всеми соседними операторами (.., ++, &, +, ==, in, ??, =>, if/else, постфиксный if)
    Program::new(
        "pipe_precedence_and_control",
        r#"part1:
    assert 1..=10 |> sum == 55
    assert all([1, 2] ++ [2, 3] |> unique == [1, 2, 3])
    assert [1, 2, 3] & [2, 3, 4] |> len == 2
    assert [1, 5, 10] |> it * 2 + 1 |> it[it > 10] |> sum == 32
    assert 3 in 1..5 |> reversed

    if "  hi  " |> strip != "":
        print("nonempty")

    f = s => s |> nums |> sum
    print(f("a=10, b=20"))

    // Постфиксный if и тернарное выражение
    ans = 0
    ans = 7 |> it * 6 if 1..=3 |> sum == 6
    print(ans)
    print(10 |> it + 5 if false else 20 |> it + 1)
"#,
        "nonempty\n30\n42\n21\n",
    ),
    // 3. Однократное вычисление lhs при нескольких `it`, вложенные конвейеры и сохранённые лямбды
    Program::new(
        "pipe_single_eval_nesting_and_closures",
        r#"common:
    calls = [0]
    base = 100
    fn bump():
        calls[0] += 1
        return calls[0] * 3
    fn add_base(x):
        return x + base

part1:
    // lhs вычисляется строго 1 раз даже при трёх вхождениях `it`
    val = bump() |> it + it * 10 + it * 100
    print(val, calls[0])

    // Вложенные конвейеры: внутренний `it` не перезаписывает внешний
    nested = 10 |> (5 |> it + 1) + it * 2
    print(nested)

    // Сохранённая лямбда, захватывающая `it` и содержащая конвейер с common-функцией
    add10 = 10 |> (x => x + it)
    pipe_common = x => x |> add_base |> it * 2
    print(add10(7), pipe_common(5))
"#,
        "333 1\n26\n17 210\n",
    ),
    // 4. Единый UFCS для всех типов получателей, коллизий и приоритета имён
    Program::new(
        "pipe_ufcs_all_types_and_collisions",
        r##"common:
    fn double(x):
        return x * 2
    fn step(x):
        return x + 1

part1:
    // Str, Char, Int
    print("A" |> code |> it + 1 |> chr)
    print("  hello  " |> strip |> upper)

    // Dict и Set
    m = {"b": 2, "a": 1}
    print(m |> items)
    s = {1, 2}
    s |> add(3)
    print(s |> len)

    // Grid, RectIndex и геометрия (`Segment.len` vs `len(list)`)
    g = Grid("S.\n.#")
    print(g |> w, g |> h, g |> find("S")!, g |> count("#"))
    idx = RectIndex([(0, 0), (1, 1), (5, 5)])
    print(idx |> count(Rectangle((0, 0), (2, 2))))
    seg = Segment((0, 0), (3, 4))
    print(seg |> len, [1, 2, 3] |> len)

    // Коллизии: маски (0 доп. арг.) vs методы/предикаты
    mask = [true, false, true]
    print(mask |> find, mask |> any, mask |> all, mask |> count)
    xs = [1, 2, 2, 3]
    print(xs |> count(2), xs |> count(x => x >= 2))

    // Не-функциональная переменная `lines` не блокирует метод `text |> lines`
    lines = [99]
    print("a\nb" |> lines, lines)

    // Переменная-функция имеет приоритет над `fn step`, а скобки вызывают результат
    step = x => x + 10
    with_offset = k => x => x + k
    print(5 |> step, 5 |> double, 5 |> (with_offset(3)))
"##,
        "B\nHELLO\n[(\"a\", 1), (\"b\", 2)]\n3\n2 2 (0, 0) 1\n2\n5.0 3\n[0, 2] true false 2\n2 3\n[\"a\", \"b\"] [99]\n15 10 8\n",
    ),
    // 5. Все режимы null: |?> (значение, уплощение Opt, Unit-шаг print), многострочный ?? и |?>>
    Program::new(
        "pipe_null_modes",
        r#"part1:
    a = "42" |> parse("{int}") |?> it * 2 ?? -1
    b = "xx" |> parse("{int}") |?> it * 2 ?? -1
    print(a, b)

    // Многострочный |?> + ?? + |>
    "15"
        |> parse("{int}")
        |?> it + 5
        ?? -1
        |> print("pipe_coalesce:", it)

    // Уплощение Opt<Opt<T>> и автораспаковка пары в |?>
    c1 = crt(2, 3, 3, 5) |?> (r, m) => crt(r, m, 2, 7)
    c2 = crt(0, 2, 1, 2) |?> (r, m) => crt(r, m, 2, 7)
    print(c1, c2)

    // Unit-шаги в |?>: выполняются только на не-null
    hit = "99" |> parse("{int}")
    miss = "nope" |> parse("{int}")
    hit |?> print
    hit |?> print("got:", it)
    miss |?> print("should not print:", it)

    // |?>> (filter_map) с пустым результатом и с числами
    print(["10", "bad", "-5"] |?>> parse("{int}"))
    print(["a", "b"] |?>> parse("{int}"))
"#,
        "84 -1\npipe_coalesce: 20\n(23, 105) null\n99\ngot: 99\n[10, -5]\n[]\n",
    ),
    // 6. Единый UFCS в функциональных аргументах и автораспаковка кортежей
    Program::new(
        "ufcs_callbacks_and_tuple_unpack",
        r#"common:
    fn next_step(x):
        return (x * 2 + 1) % 7
    fn is_three(x):
        return x == 3
    fn adj(x):
        return [x + 1] if x < 4 else []

part1:
    // Голые имена и частичные вызовы в коллбэках
    blocks_in = "1 2\n\n3 4 5".blocks()
    print(blocks_in.map(nums).map(sum))
    print(["a,b", "c,d"].map(split(",")))
    print(["1,2", "bad", "3,4"].filter_map(parse("{int},{int}")))
    print(["pear", "hi", "apple"].sorted(key=len))
    print([3, 1, 9, 4].fold(0, max))
    print(cycle(1, next_step))
    print(path(0, is_three, adj)!)

part2:
    // Автораспаковка пар и троек во всех 1-арг слотах + прямой вызов
    ps = [(1, 10), (5, 2), (3, 4)]
    print(ps.map((a, b) => a + b))
    print(ps.filter((a, b) => a < b))
    print(ps.sorted(key=(a, b) => b))
    print(count(ps, (a, b) => a < b))
    print([(1, 2, 3), (4, 5, 6)] |>> (a, b, c) => a * b + c)
    print((3, 4) |> (a, b) => a * 10 + b)
    print(((a, b) => a * 10 + b)((4, 7)))
"#,
        "[3, 12]\n[[\"a\", \"b\"], [\"c\", \"d\"]]\n[(1, 2), (3, 4)]\n[\"hi\", \"pear\", \"apple\"]\n9\n(0, 3)\n[0, 1, 2, 3]\n[11, 7, 7]\n[(1, 10), (3, 4)]\n[(5, 2), (3, 4), (1, 10)]\n2\n[5, 26]\n34\n47\n",
    ),
    // 7. Отладка конвейеров: dbg(x), dbg(x, label), dbg на Opt/null, tap(x, f)
    Program::new(
        "pipe_dbg_and_tap",
        r#"part1:
    res = [3, 1, 2]
        |> sorted
        |> dbg
        |> dbg("after sort")
        |> tap(print)
        |> tap(xs => print("len =", len(xs)))
        |> sum
    print("sum =", res)

    opt_some = "7" |> parse("{int}") |> dbg("some")
    opt_none = "x" |> parse("{int}") |> dbg("none")
    pure_null = null |> dbg
    print(opt_some ?? 0, opt_none ?? -1, pure_null == null)
"#,
        "[1, 2, 3]\nafter sort: [1, 2, 3]\n[1, 2, 3]\nlen = 3\nsum = 6\nsome: 7\nnone: null\nnull\n7 -1 true\n",
    ),
    // 8. Связанные методы в конвейерах (`"".join`, `sep.join`, `g.find!`) и коллбэках (`map`, `filter`, `path`)
    Program::new(
        "pipe_bound_methods_and_callbacks",
        r##"const:
    CONST_JOINED = digits(9, 8) |>> str |> "".join

common:
    dyn_sep = [","]
    fn get_sep():
        return "::"
    fn make_parts():
        dyn_sep[0] = "-"
        return ["a", "b"]
    fn join_with(s, xs):
        return xs |> s.join

part1:
    print(CONST_JOINED, digits(9, 8) |>> str |> "".join |> int)
    sep = "-"
    seps = [":", "/"]
    g = Grid("S.\n.#")
    print(["a", "b", "c"] |> ",".join, ["a", "b"] |> sep.join, ["a", "b"] |> ("".join))
    print(["x", "y"] |> seps[0].join, ["a", "b"] |> ("<" + ">").join, ["x", "y"] |> g.rows[0].join)
    print(["a", "b"] |> get_sep().join, ["a", "b"] |> str(1).join)
    print(["x", "y"] |> (["a", "b"] |> "".join).join, NORTH |> DIRS4.index)

    print(digits(9, 8) |>> str |> "".join[:1], ["hi", "yo"] |> "-".join.upper(), "S" |> g.find!)
    print([["a", "b"], ["c", "d"]] |>> "".join)
    print(["S", "#"] |>> g.find!, ["S", "?", "#"] |?>> g.find)

    opt_words = ["x", "y"] if true else null
    no_words = ["x", "y"] if false else null
    print(opt_words |?> "".join ?? "none", no_words |?> "".join ?? "none")
    opt_ch = "S" if true else null
    print(opt_ch |?> g.find, "S" |> g.find |?> it[X])
    acc = []
    opt_v = 7 if true else null
    no_v = 7 if false else null
    opt_v |?> acc.append
    no_v |?> acc.append
    print(acc)

part2:
    print(make_parts() |> dyn_sep[0].join)
    xs = [1, 2]
    xs |> xs.extend
    print(xs, join_with("/", ["p", "q"]), [] |> "".join == "")

    opt_s = "," if true else null
    if opt_s != null:
        print(["u", "v"] |> opt_s.join)
    opt_xs = ["m", "n"] if true else null
    if opt_xs != null:
        print(opt_xs |> "".join)

    ops = {"+": x => x + 1}
    print(5 |> ops.get("+", x => x), "S.\n.#" |> Grid.w, 42 |> str.upper())

    box = Rectangle((0, 0), (2, 2))
    g = Grid("S..\n...\n..#")
    print([["a", "b"], ["c", "d"]].map("".join))
    print("," |> [["a", "b"], ["c", "d"]].map(it.join))
    print([(0, 0), (5, 5), (1, 1)].filter(box.contains))
    print([(0, 0), (5, 5), (1, 1)].filter(Rectangle((0, 0), (2, 2)).contains))
    print(["S", "?", "#"].filter_map(g.find), ["S", "#"].map(g.find!))
    log = []
    res = 42 |> tap(log.append)
    print(res, log)
    target = Rectangle((2, 2), (2, 2))
    print(len(path((0, 0), target.contains, g.neighbors)!))
"##,
        "11 11\na,b,c a-b ab\nx:y a<>b xS.y\na::b a1b\nxaby 0\n1 HI-YO (0, 0)\n[\"ab\", \"cd\"]\n[(0, 0), (1, 1)] [(0, 0), (1, 1)]\nxy none\n(0, 0) 0\n[7]\na-b\n[1, 2, 1, 2] p/q true\nu,v\nmn\n6 2 42\n[\"ab\", \"cd\"]\n[\"a,b\", \"c,d\"]\n[(0, 0), (1, 1)]\n[(0, 0), (1, 1)]\n[(0, 0), (2, 2)] [(0, 0), (2, 2)]\n42 [42]\n5\n",
    ),
    // 9. Метод списка `list.join([sep=""])` для всех отображаемых типов, в конвейерах и коллбэках
    Program::new(
        "list_join_all_types_and_pipes",
        r#"const:
    CONST_DIGITS = digits(9, 8) |> join

common:
    fn fmt_csv(xs):
        return xs.join(",")

part1:
    print(CONST_DIGITS, digits(9, 8).join(), digits(9, 8).join("-"), digits(9, 8) |> join(","))
    print(["a", "b", "c"].join(), ["a", "b", "c"].join(","))
    print("xyz".chars().join(), "xyz".chars().join("-"))
    print([true, false].join(","), [1.5, 2.0].join(" "))
    print([(1, 2), (3, 4)].join("; "), [[1, 2], [3, 4]].join(" | "))
    print([{"a": 1}, {"b": 2}].join(", "))
    box = Rectangle((0, 0), (1, 1))
    print([box].join() == str(box))
    print([].join() == "", [].join(",") == "", [] |> join == "")
    print(fmt_csv([10, 20, 30]))

part2:
    print([[1, 2], [3, 4]] |>> join, [[1, 2], [3, 4]] |>> join("-"))
    print([[1, 2], [3, 4]].map(join), [[1, 2], [3, 4]].map(join(":")))
    opt_nums = [4, 5, 6] if true else null
    no_nums = [4, 5, 6] if false else null
    print(opt_nums |?> join("-") ?? "empty", no_nums |?> join("-") ?? "empty")
    // Совместимость со строковым `sep.join(xs)` и конвейерным `sep |> join(xs)`
    print(",".join(["p", "q"]), "," |> join(["p", "q"]))
"#,
        "11 11 1-1 1,1\nabc a,b,c\nxyz x-y-z\ntrue,false 1.5 2.0\n(1, 2); (3, 4) [1, 2] | [3, 4]\n{\"a\": 1}, {\"b\": 2}\ntrue\ntrue true true\n10,20,30\n[\"12\", \"34\"] [\"1-2\", \"3-4\"]\n[\"12\", \"34\"] [\"1:2\", \"3:4\"]\n4-5-6 empty\np,q p,q\n",
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "it_outside_pipe",
        source: "part1:\n    print(it)\n",
        messages: &["строка 2: «it» можно использовать только в правой части конвейера «|>»"],
    },
    Broken {
        name: "it_assign_rejected",
        source: "part1:\n    it = 1\n",
        messages: &[
            "строка 2: «it» обозначает значение конвейера и не может стоять слева от присваивания",
        ],
    },
    Broken {
        name: "kotlin_style_filter_it_hint",
        source: "part1:\n    print([1, 2, 3] |> filter(it > 1))\n",
        messages: &["строка 2: внутри «filter(…)» укажите стрелочную функцию «x => …»"],
    },
    Broken {
        name: "opt_pipe_on_non_opt",
        source: "part1:\n    print(5 |?> it + 1)\n",
        messages: &["строка 2: «|?>» применяется к значению, которое может быть null"],
    },
    Broken {
        name: "map_pipe_on_str_hints_chars",
        source: "part1:\n    print(\"abc\" |>> code)\n",
        messages: &[
            "строка 2: оператор «|>>» применяется к списку, а получена строка (используйте chars или lines)",
        ],
    },
    Broken {
        name: "map_pipe_on_int",
        source: "part1:\n    print(42 |>> it + 1)\n",
        messages: &["строка 2: оператор «|>>» применяется к списку"],
    },
    Broken {
        name: "map_pipe_returning_opt_rejected",
        source: "part1:\n    print([\"1\", \"x\"] |>> parse(\"{int}\"))\n",
        messages: &[
            "строка 2: шаг «|>>» возвращает значение, которое может быть null, а список не хранит null: добавьте «!» или используйте «|?>>»",
        ],
    },
    Broken {
        name: "map_pipe_returning_unit_rejected",
        source: "part1:\n    xs = [1, 2] |>> print\n",
        messages: &["строка 2: шаг «|>>» не возвращает значения"],
    },
    Broken {
        name: "filter_map_pipe_non_opt_rejected",
        source: "part1:\n    print([1, 2] |?>> it + 1)\n",
        messages: &["строка 2: шаг «|?>>» должен возвращать значение, которое может быть null"],
    },
    Broken {
        name: "const_mutation_through_pipe_method",
        source: "const:\n    COLORS = [\"blue\"]\npart1:\n    COLORS |> append(\"red\")\n",
        messages: &["строка 4: константу «COLORS» нельзя изменять"],
    },
    Broken {
        name: "const_mutation_through_pipe_sorted_bang",
        source: "const:\n    NUMS = [3, 1, 2]\npart1:\n    NUMS |> sorted!()\n",
        messages: &["строка 4: константу «NUMS» нельзя изменять"],
    },
    Broken {
        name: "aliasing_mutation_through_pipe",
        source: "part1:\n    fn push_from(dst, src):\n        dst.extend(src)\n    xs = [1, 2]\n    xs |> push_from(xs)\n",
        messages: &[
            "строка 5: один и тот же контейнер передан двум параметрам функции «push_from», и один из них она меняет",
        ],
    },
    Broken {
        name: "bare_builtin_outside_callback_still_error",
        source: "part1:\n    print(len)\n",
        messages: &["строка 2: «len» — встроенная функция: для вызова нужны скобки, len(…)"],
    },
    Broken {
        name: "bare_user_fn_outside_callback_still_error",
        source: "part1:\n    fn f(x):\n        return x + 1\n    print(f)\n",
        messages: &["строка 4: «f» — функция: для вызова нужны скобки, f(…)"],
    },
    Broken {
        name: "bound_method_typo_suggests_method",
        source: "part1:\n    print(digits(9, 8) |>> str |> \"\".jion)\n",
        messages: &["строка 2: у строки нет метода «jion»; может, «join»?"],
    },
    Broken {
        name: "bound_method_const_mutation_rejected",
        source: "const:\n    OUT = [1]\npart1:\n    2 |> OUT.append\n",
        messages: &["строка 4: константу «OUT» нельзя изменять"],
    },
    Broken {
        name: "bound_method_join_type_error",
        source: "part1:\n    print([1, 2] |> \"\".join)\n",
        messages: &[
            "строка 2: в join(…) ожидается список строк или символов, а здесь список целое число",
        ],
    },
    Broken {
        name: "bound_method_known_attr_not_treated_as_method",
        source: "part1:\n    g = Grid(\"a\")\n    print(5 |> g.w)\n",
        messages: &["строка 3: это значение — не функция: вызвать его нельзя"],
    },
    Broken {
        name: "bound_method_it_outside_pipe_in_callback",
        source: "part1:\n    print([[\"a\"]].map(it.join))\n",
        messages: &[
            "строка 2: внутри функции элемента укажите стрелочную запись «x => …»; «it» используется только после конвейера «|>»",
        ],
    },
    Broken {
        name: "list_join_func_element_rejected",
        source: "part1:\n    print([x => x + 1].join(\",\"))\n",
        messages: &["строка 2: функцию-значение нельзя преобразовать в строку в join"],
    },
    Broken {
        name: "list_join_nested_func_element_rejected",
        source: "part1:\n    print([(1, x => x + 1)].join(\",\"))\n",
        messages: &["строка 2: функцию-значение нельзя преобразовать в строку в join"],
    },
    Broken {
        name: "list_join_typo_suggests_join",
        source: "part1:\n    print([1, 2].jion(\",\"))\n",
        messages: &["строка 2: у списка нет метода «jion»; может, «join»?"],
    },
];
