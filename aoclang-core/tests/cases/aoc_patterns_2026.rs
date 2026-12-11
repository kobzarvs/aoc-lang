//! Синтетические эталонные тесты, покрывающие все идиомы решений `day01`..`day05`
//! из `ROADMAP.md` §1.1.5 (без каких-либо личных входных данных AoC).

use crate::support::{Broken, Program};

pub const PROGRAMS: &[Program] = &[
    Program::with_input(
        "p2026_day01_pattern",
        r#"common:
    nums = input(2026).nums()

part1:
    evens = [x for x in nums if x % 2 == 0]
    print(prod(evens), most_common(nums, 2), least_common(nums, 1))

part2:
    counts = count_by(nums)
    print(counts.most_common(1), counts.least_common(1))
"#,
        "3 2 3 4 2 3\n",
        "16 [(3, 3), (2, 2)] [(4, 1)]\n[(3, 3)] [(4, 1)]\n",
    ),
    Program::with_input(
        "p2026_day02_pattern",
        r#"const:
    COLORS = "rgb".chars()
    ORDER = "bgr".chars()

common:
    program = input(2026).strip().chars()
    fn dist(prog):
        ring = COLORS
        total = 0
        for c in prog:
            total += ring.rotate_to!(c)
        return total

part1:
    print(dist(program))

part2:
    sorted!(program, key=c => ORDER.index(c))
    print(dist(program), program)
"#,
        "gbr\n",
        "3\n6 ['b', 'g', 'r']\n",
    ),
    Program::with_input(
        "p2026_day03_pattern",
        r#"common:
    grid = input(2026) |> Grid
    is_forest = (x) => x == '#'

part1:
    pts = grid.find_all('#')
    r = Rectangle((0, 0), (2, 1))
    ok = r.corners() |>> grid[it] |> all(is_forest)
    right_cnt = all_pairs(pts).count_if((a, b) => b[X] > a[X] and b[Y] == a[Y])
    print(ok, right_cnt, perp((1, 2)))

part2:
    r2 = Rectangle((0, 0), (1, 1))
    print(r2.corners() |>> grid[it] |> all(is_forest))
"#,
        "###\n#.#\n",
        "true 4 (-2, 1)\nfalse\n",
    ),
    Program::with_input(
        "p2026_day04_pattern",
        r#"common:
    fn solve_one(s):
        return [(i, c) for i, c in s if c != '?']
            |> all_pairs
            |> filter((p, q) => p[1] != q[1])
            |>> (p, q) => q[0] - p[0]
            |> unique
            |> flat_map(divisors)
            |> 1..=len(s) -- it

part1:
    input(2026).lines()
        |>> solve_one
        |>> min
        |> sum
        |> print
"#,
        "a?b\nxyx?\n",
        "5\n",
    ),
    Program::new(
        "p2026_day05_pattern",
        r#"part1:
    buttons = ["[0->1]", "[1->2]"]
    all_combo = 1..=2 |>> choices(buttons, it) |> flatten
    fn press(acc, button):
        match button:
            case parse("[{int}->{int}]", (a, b)):
                return acc + b - a
            case _:
                return acc
    scores = [c.fold(0, press) for c in all_combo]
    fn count_ways(rem):
        if rem == 0:
            return 1
        return 0 if rem < 0 else count_ways(rem - 1) + count_ways(rem - 2)
    print(len(all_combo), sum(scores), count_ways(4))
"#,
        "6 10 5\n",
    ),
    // Н-07: процедура с пустым `return` после `p()` и функция с `return null` работают одинаково.
    Program::new(
        "p2026_h07_unit_and_null_valid_parity",
        r#"part1:
    fn p():
        print("p")
    fn run_p(flag):
        if flag:
            p()
            return
        print("skip")
    fn maybe_p(flag):
        if flag:
            p()
            return 1
        return null
    run_p(true)
    run_p(false)
    print(maybe_p(true), maybe_p(false))
"#,
        "p\nskip\np\n1 null\n",
    ),
    // Полный сквозной эталон Bits: операции, empty, конвейеры count()/any(), sorted([Bits]),
    // чистый и нечистый do {} masked-shift, сдвиги Bits/Int/SizedInt с фиксированными целыми.
    Program::new(
        "p2026_bits_ops_pipes_sorted_and_shifts",
        r#"struct Holder:
    mask: Bits

part1:
    e = Bits()
    a = Bits([0, 3, 600])
    b = Bits([3, 10, 600])
    h = Holder { mask: e }
    print(e.empty, a.empty, h.mask.empty, e |> empty)
    print(a |> count(), a |> count, a |> any(), a |> any, e |> count(), e |> any())
    xs = [a, e, Bits([5])]
    print(xs |>> count, xs |>> count(), xs |>> any, xs |>> any())
    print(a & b, a | b, a ^ b, a -- b)
    print(3 in a, 4 not in a, a.get(600), a.contains(1), a.overlaps(b), len(a))
    print(a.with_bit(7).without_bit(3).flip_bit(0), e.invert(4))
    print(a.first(), a.last(), e.first(), a.bits(), [i for i in a])
    ws = [i * 10 for i in 0..605]
    print(a.max_at(ws), a.min_at(ws), a.sum_at(ws), e.max_at(ws), e.min_at(ws), e.sum_at(ws))
    dense = Bits(0..700)
    sparse = Bits([600, 1200])
    inline_hi = Bits([1, 5])
    inline_lo = Bits([0, 2])
    print(sorted([dense, sparse, inline_hi, inline_lo, e]) |?>> last)

part2:
    b0 = Bits([0, 4, 600])
    m0 = Bits([4, 600])
    w = 2
    k = 1
    p_left = ((b0 & m0) << (k + 1)) | (b0 -- m0)
    p_right = ((b0 & m0) >> w) | (b0 -- m0)
    print(p_left, p_right)

    b1 = Bits([1, 5])
    m1 = Bits([1])
    impure_l = ((b1 & m1) << do { b1 = b1.with_bit(60); 1 }) | (b1 -- m1)
    print(impure_l, 60 in b1)

    b2 = Bits([1, 5])
    m2 = Bits([1])
    impure_r = (b2 -- m2) | ((b2 & m2) << do { b2 = b2.with_bit(60); 1 })
    print(impure_r, 60 in b2)

    u_big: u128 = 1 << 64
    u64_msb: u64 = 1 << 63
    u_two: u128 = 2
    k_u32: u32 = 5
    k_u8: u8 = 2
    s_i8: i8 = 10
    s_i128: i128 = -8
    u_one: u128 = 1
    print(Bits() << u_big, Bits([5]) >> u_big, Bits([5]) >> u64_msb, Bits([5]) << u_two, Bits([5]) >> u_two)
    x = 1
    print(x << k_u32, x << u_two, 32 >> k_u8, u_one << s_i8, s_i128 >> k_u8)
"#,
        concat!(
            "true false true true\n",
            "3 3 true true 0 false\n",
            "[3, 0, 1] [3, 0, 1] [true, false, true] [true, false, true]\n",
            "Bits([3, 600]) Bits([0, 3, 10, 600]) Bits([0, 10]) Bits([0])\n",
            "true true true false true 3\n",
            "Bits([7, 600]) Bits([0, 1, 2, 3])\n",
            "0 600 null [0, 3, 600] [0, 3, 600]\n",
            "6000 0 6030 0 0 0\n",
            "[2, 5, 699, 1200]\n",
            "Bits([0, 6, 602]) Bits([0, 2, 598])\n",
            "Bits([2, 5, 60]) true\n",
            "Bits([2, 5]) true\n",
            "Bits([]) Bits([]) Bits([]) Bits([7]) Bits([3])\n",
            "32 4 8 1024 -2\n",
        ),
    ),
    Program::new(
        "p2026_bits_shl_u128_overflow_stops",
        "part1:\n    u: u128 = 1 << 64\n    print(Bits([5]) << u)\n",
        "",
    )
    .stops_with("результат сдвига Bits влево выходит за предел"),
    Program::new(
        "p2026_bits_shr_neg_i128_stops",
        "part1:\n    s: i128 = -(1 << 64) - 1\n    print(Bits([5]) >> s)\n",
        "",
    )
    .stops_with("сдвиг Bits вправо не может быть отрицательным"),
    Program::new(
        "p2026_sized_int_shift_oob_stops",
        "part1:\n    u: u128 = 1\n    k = 128\n    print(u << k)\n",
        "",
    )
    .stops_with("сдвиг вне допустимого диапазона"),
    Program::new(
        "p2026_int_shift_u128_oob_stops",
        "part1:\n    x = 1\n    u: u128 = 64\n    print(x << u)\n",
        "",
    )
    .stops_with("сдвиг влево на 64: допустимо от 0 до 63"),
    // Обобщённые path / dijkstra_path / astar (вывод Eq + Hash + Clone) и детерминированные ничьи
    // при масштабах весов 1 и 70000 (и обратном порядке соседей).
    Program::new(
        "p2026_generic_search_and_tie_breaking",
        r#"common:
    fn walk_pair<T>(s: T, g: T) -> Opt<List<T>>:
        return path(s, g, v => [g] if v == s else [])

    fn solve_d<T: Eq + Hash + Clone>(s: T, g: T) -> Opt<(int, List<T>)>:
        return dijkstra_path(s, g, v => [(g, 3)] if v == s else [])

    fn solve_a<T: Ord + Hash + Clone>(s: T, g: T) -> Opt<(int, List<T>)>:
        return astar(s, g, v => [(g, 2)] if v == s else [], v => 0 if v == g else 1)

    fn solve_a_ord<T: Ord + Clone>(s: T, g: T) -> int:
        return astar(s, g, v => [(g, 1)] if v == s else [], v => 0 if v == g else 1)![0]

part1:
    p_int = walk_pair(0, 3)!
    p_bits = walk_pair(Bits([0]), Bits([2]))!
    d_bits = solve_d(Bits([0]), Bits([2]))!
    a_bits = solve_a(Bits([0]), Bits([2]))!
    c_ord = solve_a_ord(0, 3)
    print(p_int, len(p_bits), d_bits[0], a_bits[0], c_ord)

part2:
    g1 = {0: [(1, 1), (2, 1)], 1: [(3, 1)], 2: [(3, 1)], 3: []}
    g70 = {0: [(1, 70000), (2, 70000)], 1: [(3, 70000)], 2: [(3, 70000)], 3: []}
    grev = {0: [(2, 1), (1, 1)], 1: [(3, 1)], 2: [(3, 1)], 3: []}
    print(dijkstra_path(0, 3, v => g1[v])!)
    print(dijkstra_path(0, 3, v => g70[v])!)
    print(dijkstra_path(0, 3, v => grev[v])!)
    print(astar(0, 3, v => g1[v], v => 0 if v == 3 else 1)!)
    print(astar(0, 3, v => g70[v], v => 0 if v == 3 else 70000)!)
    print(astar(0, 3, v => grev[v], v => 0 if v == 3 else 1)!)
"#,
        concat!(
            "[0, 3] 2 3 2 1\n",
            "(2, [0, 1, 3])\n",
            "(140000, [0, 1, 3])\n",
            "(2, [0, 2, 3])\n",
            "(2, [0, 1, 3])\n",
            "(140000, [0, 1, 3])\n",
            "(2, [0, 2, 3])\n",
        ),
    ),
];

pub const BROKEN: &[Broken] = &[
    Broken {
        name: "p2026_h07_return_unit_call_rejected",
        source: "part1:\n    fn p():\n        print(1)\n    fn f():\n        return p()\n    f()\n",
        messages: &["вызов не возвращает значения: используйте отдельный вызов и пустой return"],
    },
    Broken {
        name: "p2026_h07_return_unit_call_with_null_rejected",
        source: "part1:\n    fn p():\n        print(1)\n    fn f(c):\n        if c:\n            return null\n        return p()\n    print(f(true))\n",
        messages: &["вызов не возвращает значения: используйте отдельный вызов и пустой return"],
    },
    Broken {
        name: "p2026_generic_astar_rejects_non_hash_rect_index",
        source: "common:\n    fn solve_ord<T: Ord + Clone>(s: T, g: T) -> int:\n        return astar(s, g, v => [(g, 1)] if v == s else [], _ => 0)![0]\npart1:\n    r = RectIndex([(0, 0)])\n    print(solve_ord(r, r))\n",
        messages: &["не удовлетворяет ограничению «Hash»"],
    },
];
