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
];
