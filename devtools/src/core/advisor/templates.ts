import type { ArchetypeId, TemplateEntry } from '../domain/schemas';

export const AOCLANG_TEMPLATES: TemplateEntry[] = [
  // =========================================================================
  // Продвинутые шаблоны алгоритмических архетипов (проверены в WASM)
  // =========================================================================
  {
    id: 'tpl-sparse-vec2d',
    title: 'Разрежённые 2D-векторы и поворот на 90° (Квадраты на решётке)',
    category: 'Геометрия',
    archetypeId: 'sparse-vec-comb',
    blockName: 'day03',
    description:
      'Множество точек set(g.find_all("#")) + поворот вектора (-dy, dx) за O(N²) для осевых (Part 1) и повёрнутых (Part 2) квадратов.',
    code: `common:
    g = Grid(input())
    pts = set(g.find_all("#"))

    fn is_square(s, p, d):
        r = (-d[1], d[0])
        return (p + d) in s and (p + r) in s and (p + d + r) in s

part1:
    pts_list = sorted([p for p in pts])
    print(count(a[1] == b[1] and is_square(pts, a, b - a) for a, b in all_pairs(pts_list)))

part2:
    pts_list = sorted([p for p in pts])
    print(count(a[0] < b[0] and a[1] <= b[1] and is_square(pts, a, b - a) for a, b in all_pairs(pts_list)))`,
    sampleInput: `.#...\n....#\n.....\n#....\n...#.`,
    expectedPart1: '0',
    expectedPart2: '1',
  },
  {
    id: 'tpl-vm-interp',
    title: 'Виртуальная машина с патчем инструкций (VM / Опкоды)',
    category: 'Виртуальные машины',
    archetypeId: 'vm-assembly-circuit',
    blockName: 'vm_interp',
    description:
      'Разбор байткода через match + parse, детекция зацикливания PC по множеству seen и перебор одиночного патча jmp ↔ nop.',
    code: `common:
    prog = []
    for line in input().lines():
        match line:
            case parse("acc {int}", v) => prog.append(("acc", v))
            case parse("jmp {int}", v) => prog.append(("jmp", v))
            case parse("nop {int}", v) => prog.append(("nop", v))
            case "" => pass

    fn run_vm(code, patch_idx):
        pc, acc, seen = 0, 0, set()
        while 0 <= pc < len(code) and pc not in seen:
            seen.add(pc)
            op, arg = code[pc]
            if pc == patch_idx:
                op = "nop" if op == "jmp" else ("jmp" if op == "nop" else op)
            match op:
                case "acc":
                    acc += arg
                    pc += 1
                case "jmp" => pc += arg
                case _ => pc += 1
        return acc, pc == len(code)

part1:
    acc, _ = run_vm(prog, -1)
    print(acc)

part2:
    for i in range(len(prog)):
        if prog[i][0] != "acc":
            acc, halted = run_vm(prog, i)
            if halted:
                print(acc)
                break`,
    sampleInput: `nop +0\nacc +1\njmp +4\nacc +3\njmp -3\nacc -99\nacc +1\njmp -4\nacc +6`,
    expectedPart1: '5',
    expectedPart2: '8',
  },
  {
    id: 'tpl-dp-memo',
    title: 'ДП сверху вниз с мемоизацией (memo = {})',
    category: 'Динамическое программирование',
    archetypeId: 'dp-memo-multiset',
    blockName: 'dp_memo',
    description:
      'Передача изменяемого словаря memo = {} в рекурсивную функцию count_ways для мгновенного подсчёта всех разбиений строки.',
    code: `common:
    blocks = input().blocks()
    patterns = blocks[0][0].split(", ")
    designs = blocks[1]

    fn count_ways(s, pos, pats, memo):
        if pos == len(s):
            return 1
        if pos in memo:
            return memo[pos]
        total = 0
        rem = s[pos:]
        for p in pats:
            if rem.starts(p):
                total += count_ways(s, pos + len(p), pats, memo)
        memo[pos] = total
        return total

part1:
    ways = [count_ways(d, 0, patterns, {}) for d in designs]
    print(count(w > 0 for w in ways))

part2:
    print(sum(count_ways(d, 0, patterns, {}) for d in designs))`,
    sampleInput: `r, wr, b, g, bwu, rb, gb, br\n\nbrwrr\nbggr\ngbbr\nrrbgbr\nubwu\nbwurrg\nbrgr\nbbrgwb`,
    expectedPart1: '6',
    expectedPart2: '16',
  },
  {
    id: 'tpl-state-dijkstra',
    title: 'Дейкстра по состоянию (pos, dir, run_len)',
    category: 'Графы',
    archetypeId: 'state-dijkstra-astar',
    blockName: 'state_dijkstra',
    description:
      'Взвешенный поиск по цифровой сетке с ограничением минимальной и максимальной длины прямой серии шагов (AoC 2023/17).',
    code: `common:
    g = Grid(input())
    goal = (g.w - 1, g.h - 1)

    fn solve_crucible(grid, target, min_run, max_run):
        res = dijkstra_path(
            ((0, 0), (0, 0), 0),
            st => st[0] == target and st[2] >= min_run,
            st => [
                ((np, nd, nrun), grid[np].code() - "0".code())
                for nd, nrun in (
                    [(EAST, 1), (SOUTH, 1)] if st[1] == (0, 0)
                    else ([(st[1], st[2] + 1)] if st[2] < max_run else [])
                      ++ ([(turn_left(st[1]), 1), (turn_right(st[1]), 1)] if st[2] >= min_run else [])
                )
                for np in [st[0] + nd]
                if np in grid
            ]
        )
        return res![0] if res != null else -1

part1:
    print(solve_crucible(g, goal, 1, 3))

part2:
    print(solve_crucible(g, goal, 4, 10))`,
    sampleInput: `2413432311323\n3215453535623\n3255245654254\n3446585845452\n4546657867536\n1438598798454\n4457876987766\n3637877979653\n4654967986887\n4564679986453\n1224686865563\n2546548887735\n4322674655533`,
    expectedPart1: '102',
    expectedPart2: '94',
  },
  {
    id: 'tpl-cuboid-split',
    title: 'Нарезка 3D-кубоидов (непересекающиеся блоки)',
    category: '3D-интервалы',
    archetypeId: 'hyperbox-nd-split',
    blockName: 'cuboid_split',
    description:
      'Точное вычитание и сложение 3D-параллелепипедов [x1, x2) × [y1, y2) × [z1, z2) без материализации точек (AoC 2021/22).',
    code: `common:
    steps = []
    for line in input().lines():
        match line:
            case parse("{word} x={int}..{int},y={int}..{int},z={int}..{int}", (cmd, x1, x2, y1, y2, z1, z2)):
                steps.append((cmd == "on", (x1, x2 + 1, y1, y2 + 1, z1, z2 + 1)))
            case "" => pass

    fn apply_cuboids(ops):
        boxes = [(0, 0, 0, 0, 0, 0)][:0]
        for is_on, nb in ops:
            nx1, nx2, ny1, ny2, nz1, nz2 = nb
            next_boxes = [(0, 0, 0, 0, 0, 0)][:0]
            for bx1, bx2, by1, by2, bz1, bz2 in boxes:
                if bx2 <= nx1 or nx2 <= bx1 or by2 <= ny1 or ny2 <= by1 or bz2 <= nz1 or nz2 <= bz1:
                    next_boxes.append((bx1, bx2, by1, by2, bz1, bz2))
                else:
                    if bx1 < nx1:
                        next_boxes.append((bx1, nx1, by1, by2, bz1, bz2))
                    if nx2 < bx2:
                        next_boxes.append((nx2, bx2, by1, by2, bz1, bz2))
                    ix1, ix2 = max(bx1, nx1), min(bx2, nx2)
                    if by1 < ny1:
                        next_boxes.append((ix1, ix2, by1, ny1, bz1, bz2))
                    if ny2 < by2:
                        next_boxes.append((ix1, ix2, ny2, by2, bz1, bz2))
                    iy1, iy2 = max(by1, ny1), min(by2, ny2)
                    if bz1 < nz1:
                        next_boxes.append((ix1, ix2, iy1, iy2, bz1, nz1))
                    if nz2 < bz2:
                        next_boxes.append((ix1, ix2, iy1, iy2, nz2, bz2))
            if is_on:
                next_boxes.append(nb)
            boxes = next_boxes
        return sum((x2 - x1) * (y2 - y1) * (z2 - z1) for x1, x2, y1, y2, z1, z2 in boxes)

part1:
    init_ops = [(on, b) for on, b in steps if abs(b[0]) <= 50 and abs(b[1] - 1) <= 50]
    print(apply_cuboids(init_ops))

part2:
    print(apply_cuboids(steps))`,
    sampleInput: `on x=10..12,y=10..12,z=10..12\non x=11..13,y=11..13,z=11..13\noff x=9..11,y=9..11,z=9..11\non x=10..10,y=10..10,z=10..10`,
    expectedPart1: '39',
    expectedPart2: '39',
  },
  {
    id: 'tpl-coord-compress',
    title: '2D сжатие координат + внешний flood-fill (AoC 2025/09)',
    category: 'Геометрия',
    archetypeId: 'coord-compress-polygon',
    blockName: 'coord_compress',
    description:
      'Сжатие разреженных вершин многоугольника через unique + bsearch, заливка внешнего воздуха и поиск макс. прямоугольника.',
    code: `common:
    pts = []
    for line in input().lines():
        if line != "":
            x, y = line.nums()
            pts.append((x, y))
    xs = sorted(unique([x for x, _ in pts]))
    ys = sorted(unique([y for _, y in pts]))

    fn idx_of(vals, target):
        return 1 + bsearch(0, len(vals), i => vals[i] >= target)

part1:
    print(max((abs(a[0] - b[0]) + 1) * (abs(a[1] - b[1]) + 1) for a, b in all_pairs(pts)))

part2:
    cw, ch = len(xs) + 2, len(ys) + 2
    border = set()
    n = len(pts)
    for i in 0..n:
        x1, y1 = idx_of(xs, pts[i][0]), idx_of(ys, pts[i][1])
        x2, y2 = idx_of(xs, pts[(i + 1) % n][0]), idx_of(ys, pts[(i + 1) % n][1])
        dx, dy = sign(x2 - x1), sign(y2 - y1)
        cx, cy = x1, y1
        while (cx, cy) != (x2, y2):
            border.add((cx, cy))
            cx += dx
            cy += dy
        border.add((x2, y2))
    outside = bfs((0, 0), p => [
        p + d for d in DIRS4
        if 0 <= (p + d)[0] < cw and 0 <= (p + d)[1] < ch and (p + d) not in border
    ]).keys().to_set()
    best = 0
    for a, b in all_pairs(pts):
        area = (abs(a[0] - b[0]) + 1) * (abs(a[1] - b[1]) + 1)
        if area > best:
            lx, hx = min(idx_of(xs, a[0]), idx_of(xs, b[0])), max(idx_of(xs, a[0]), idx_of(xs, b[0]))
            ly, hy = min(idx_of(ys, a[1]), idx_of(ys, b[1])), max(idx_of(ys, a[1]), idx_of(ys, b[1]))
            ok = all((x, ly) not in outside and (x, hy) not in outside for x in lx..=hx) and all((lx, y) not in outside and (hx, y) not in outside for y in ly..=hy)
            if ok:
                best = area
    print(best)`,
    sampleInput: `7,1\n11,1\n11,7\n9,7\n9,5\n2,5\n2,3\n7,3`,
    expectedPart1: '50',
    expectedPart2: '24',
  },
  {
    id: 'tpl-dsu-kruskal',
    title: 'DSU / Крускал для 3D-кластеризации (AoC 2025/08)',
    category: 'Графы',
    archetypeId: 'graph-clique-mincut-dsu',
    blockName: 'dsu_kruskal',
    description:
      'Система непересекающихся множеств (DSU) со сжатием путей для поэтапного объединения ближайших 3D-точек.',
    code: `common:
    pts = [line.nums() for line in input().lines() if line != ""]
    n = len(pts)

    fn sq_dist(a, b):
        dx, dy, dz = a[0] - b[0], a[1] - b[1], a[2] - b[2]
        return dx * dx + dy * dy + dz * dz

    edges = sorted([(sq_dist(pts[i], pts[j]), i, j) for i in 0..n for j in (i + 1)..n])

    fn dsu_find(parent, x):
        r = x
        while parent[r] != r:
            r = parent[r]
        while parent[x] != r:
            nxt = parent[x]
            parent[x] = r
            x = nxt
        return r

part1:
    parent, sz = 0..n, repeat(1, n)
    for _, u, v in edges[:min(10, len(edges))]:
        ru, rv = dsu_find(parent, u), dsu_find(parent, v)
        if ru != rv:
            parent[rv] = ru
            sz[ru] += sz[rv]
    roots = [sz[i] for i in 0..n if parent[i] == i]
    print(prod(sorted(roots, reverse=true, first=3)))

part2:
    parent, comps = 0..n, n
    for _, u, v in edges:
        ru, rv = dsu_find(parent, u), dsu_find(parent, v)
        if ru != rv:
            parent[rv] = ru
            comps -= 1
            if comps == 1:
                print(pts[u][0] * pts[v][0])
                break`,
    sampleInput: `162,817,812\n57,618,57\n906,360,560\n592,479,940\n352,342,300\n466,668,158\n542,29,236\n431,825,988\n739,650,466\n52,470,668\n216,146,977\n819,987,18\n117,168,530\n805,96,715\n346,949,466\n970,615,88\n941,993,340\n862,61,35\n984,92,344\n425,690,689`,
    expectedPart1: '40',
    expectedPart2: '25272',
  },
  {
    id: 'tpl-unit-mincut',
    title: 'Единичный Min-Cut на k=3 рёбрах (AoC 2023/25)',
    category: 'Графы',
    archetypeId: 'graph-clique-mincut-dsu',
    blockName: 'unit_mincut',
    description:
      'Упрощённый Эдмондс–Карп через встроенный path() для мгновенного поиска 3-рёберного разреза графа на две компоненты.',
    code: `common:
    raw_edges = []
    for line in input().lines():
        if line != "":
            u, rhs = line.split(": ")
            for v in rhs.words():
                raw_edges.append((u, v))
    adj = graph(raw_edges)
    nodes = adj.keys()

    fn cut_partition(g, src, sink, max_k):
        used, flow = set(), 0
        while flow <= max_k:
            route = path(src, sink, u => [v for v in g[u] if (u, v) not in used])
            if route == null:
                reach = bfs(src, u => [v for v in g[u] if (u, v) not in used])
                return len(reach)
            for a, b in pairs(route):
                if (b, a) in used:
                    used.discard((b, a))
                else:
                    used.add((a, b))
            flow += 1
        return 0

part1:
    src = nodes[0]
    for sink in nodes[1:]:
        s_size = cut_partition(adj, src, sink, 3)
        if 0 < s_size < len(nodes):
            print(s_size * (len(nodes) - s_size))
            break`,
    sampleInput: `jqt: rhn xhk nvd\nrsh: frs pzl lsr\nxhk: hfx\ncmg: qnr nvd lhk bvb\nrhn: xhk bvb hfx\nbvb: xhk hfx\npzl: lsr hfx nvd\nqnr: nvd\nntq: jqt hfx bvb xhk\nnvd: lhk\nlsr: lhk\nrzs: qnr cmg lsr rsh\nfrs: qnr lhk lsr`,
    expectedPart1: '54',
  },

  // =========================================================================
  // Core Presets from `docs/src/data/presets.json`
  // =========================================================================
  {
    id: 'tour-depths',
    title: 'Скользящие окна: pairs и triples (AoC 2021/01)',
    category: 'База',
    archetypeId: 'sparse-vec-comb',
    blockName: 'day01',
    description: 'Извлечение чисел .nums(), пары pairs() и тройки triples(), агрегация count(...).',
    code: `common:
    depths = input().nums()

part1:
    print(count(a < b for a, b in pairs(depths)))

part2:
    sums = [a + b + c for a, b, c in triples(depths)]
    print(count(a < b for a, b in pairs(sums)))`,
    sampleInput: `199\n200\n208\n210\n200\n207\n240\n269\n260\n263`,
    expectedPart1: '7',
    expectedPart2: '5',
  },
  {
    id: 'tour-parse',
    title: 'Шаблонный разбор match + parse',
    category: 'База',
    archetypeId: 'vm-assembly-circuit',
    blockName: 'origami',
    description: 'Декларативный разбор строк в match с шаблонами {int}, {word} и guard-условиями.',
    code: `common:
    pts = set()
    folds = []
    for line in input().lines():
        match line:
            case parse("{int},{int}", (x, y)):
                pts.add((x, y))
            case parse("fold {word}={int}", (axis, k)) if k > 0:
                folds.append((axis, k))
            case "" => pass
            _ => fail("неизвестная строка")

    fn fold_once(points, axis, k):
        res = set()
        for x, y in points:
            if axis == "x" and x > k:
                res.add((2 * k - x, y))
            elif axis == "y" and y > k:
                res.add((x, 2 * k - y))
            else:
                res.add((x, y))
        return res

part1:
    axis, k = folds[0]
    print(len(fold_once(pts, axis, k)))

part2:
    cur = pts
    for axis, k in folds:
        cur = fold_once(cur, axis, k)
    print(len(cur))`,
    sampleInput: `6,10\n0,14\n9,10\n0,3\n10,4\n4,11\n6,0\n6,12\n4,1\n0,13\n10,12\n3,4\n3,0\n8,4\n1,10\n2,14\n8,10\n9,0\n\nfold y=7\nfold x=5`,
    expectedPart1: '17',
    expectedPart2: '16',
  },
  {
    id: 'tour-octave',
    title: 'Векторные маски и множества (Octave)',
    category: 'База',
    archetypeId: 'sparse-vec-comb',
    blockName: 'octave_ops',
    description: 'Поэлементная арифметика, булевы маски xs[xs > k], find() и алгебра множеств ++, --, &, |, ^.',
    code: `common:
    rows = input().lines()
    xs = rows[0].nums()
    ys = rows[1].nums()

part1:
    mask = xs > 3
    print(count(mask))

part2:
    print(len(xs & ys))`,
    sampleInput: `3 1 4 1 5 9 2 6\n1 2 3 5 8`,
    expectedPart1: '4',
    expectedPart2: '4',
  },
  {
    id: 'tour-maze',
    title: 'Кратчайший путь по сетке Grid (AoC 2022/12)',
    category: 'Сетки',
    archetypeId: 'grid-bfs-regions',
    blockName: 'y2022d12',
    description: 'Встроенная сетка Grid, проверка null и поиск кратчайшего пути g.path с предикатом passable.',
    code: `common:
    g = Grid(input())
    start = g.find("S")
    goal = g.find("E")
    if start != null and goal != null:
        g[start] = "a"
        g[goal] = "z"

part1:
    if start != null and goal != null:
        route = g.path(start, goal, passable=(a, b) => b.code() - a.code() <= 1)
        if route != null:
            print(len(route) - 1)

part2:
    if goal == null:
        return
    best = g.w * g.h
    for x, y in g:
        if g[x, y] == "a":
            route = g.path((x, y), goal, passable=(a, b) => b.code() - a.code() <= 1)
            if route != null and len(route) - 1 < best:
                best = len(route) - 1
    print(best)`,
    sampleInput: `Sabqponm\nabcryxxl\naccszExk\nacctuvwj\nabdefghi`,
    expectedPart1: '31',
    expectedPart2: '29',
  },
  {
    id: 'algo-dijkstra',
    title: 'Дейкстра и все оптимальные пути (dijkstra_best)',
    category: 'Графы',
    archetypeId: 'state-dijkstra-astar',
    blockName: 'reindeer_graph',
    description: 'Взвешенный граф wdigraph, кратчайший путь dijkstra_path и объединение всех лучших маршрутов dijkstra_best.',
    code: `common:
    edges = []
    for line in input().lines():
        match line:
            case parse("{word} -> {word} : {int}", (u, v, w)):
                edges.append((u, v, w))
            case "" => pass
    g = wdigraph(edges)

part1:
    res = dijkstra_path("S", "E", v => g[v])
    if res != null:
        cost, _ = res
        print(cost)

part2:
    best = dijkstra_best("S", "E", v => g[v])
    if best != null:
        _, nodes = best
        print(len(nodes))`,
    sampleInput: `S -> A : 2\nS -> B : 3\nA -> C : 3\nB -> C : 2\nB -> E : 4\nC -> E : 2\nA -> D : 1\nD -> E : 4`,
    expectedPart1: '7',
    expectedPart2: '6',
  },
  {
    id: 'algo-astar',
    title: 'Эвристический поиск A* с весами местности',
    category: 'Графы',
    archetypeId: 'state-dijkstra-astar',
    blockName: 'astar_terrain',
    description: 'Сравнение невзвешенного g.path и A* (astar + manhattan) при наличии зон с повышенной стоимостью шага.',
    code: `common:
    g = Grid(input())
    start = g.only("S")
    goal = g.only("E")

part1:
    route = g.path(start, goal, passable=(_, b) => b != "#")
    if route != null:
        print(len(route) - 1)

part2:
    res = astar(
        start,
        goal,
        p => [(q, 4 if g[q] == "~" else 1) for q in g.neighbors(p) if g[q] != "#"],
        p => manhattan(p, goal)
    )
    if res != null:
        cost, _ = res
        print(cost)`,
    sampleInput: `S..#.....\n.##~.###.\n...~.~...\n.###~~~#.\n.....#..E`,
    expectedPart1: '12',
    expectedPart2: '18',
  },
  {
    id: 'algo-dag',
    title: 'Топосортировка и подсчёт путей в DAG',
    category: 'Графы',
    archetypeId: 'dag-topo-paths',
    blockName: 'dag_solver',
    description: 'Построение digraph, проверка порядка toposort и мгновенный подсчёт всех путей count_paths.',
    code: `common:
    edges = []
    for line in input().lines():
        match line:
            case parse("{word} -> {word}", (u, v)):
                edges.append((u, v))
            case "" => pass
    g = digraph(edges)
    nodes = g.keys()

part1:
    order = toposort(nodes, g)
    print(len(order!) if order != null else -1)

part2:
    print(count_paths("start", "end", v => g[v]))`,
    sampleInput: `start -> a\nstart -> b\na -> c\nb -> c\na -> d\nc -> d\nc -> end\nd -> end`,
    expectedPart1: '6',
    expectedPart2: '5',
  },
  {
    id: 'algo-intervals',
    title: 'Интервалы и бинарный поиск bsearch',
    category: 'Интервалы',
    archetypeId: 'intervals-1d-bsearch',
    blockName: 'intervals_bsearch',
    description: 'Полуоткрытые отрезки [lo, hi): merge_intervals, subtract_intervals, covered_len и монотонный bsearch.',
    code: `common:
    ivs = []
    for line in input().lines():
        match line:
            case parse("{int}..{int}", (lo, hi)):
                ivs.append((lo, hi))
            case "" => pass

part1:
    merged = merge_intervals(ivs)
    print(covered_len(merged))

part2:
    merged = merge_intervals(ivs)
    left = subtract_intervals(merged, [(10, 20)])
    print(covered_len(left))`,
    sampleInput: `2..8\n5..14\n18..25\n24..30\n-4..0`,
    expectedPart1: '28',
    expectedPart2: '22',
  },
  {
    id: 'algo-cycles',
    title: 'Орбита цикла на 10⁹ шагах (cycle) и fixpoint',
    category: 'Симуляция',
    archetypeId: 'sim-cycle-glider',
    blockName: 'sim_cycles',
    description: 'Поиск предпериода μ и периода λ через cycle() для прыжка на миллиардный шаг за O(μ + λ).',
    code: `common:
    seed, m = input().nums()

    fn step(x):
        return (x * 37 + 11) % m

part1:
    target = 1000000000
    mu, period = cycle(seed, x => step(x))
    eff = mu + (target - mu) % period
    print(repeat(seed, x => step(x), eff))

part2:
    final_val, _ = fixpoint(seed * 100, x => (x + 17) / 2)
    print(final_val)`,
    sampleInput: `7 97`,
    expectedPart1: '25',
    expectedPart2: '17',
  },
  {
    id: 'algo-math',
    title: 'КТО (crt), extrapolate, shoelace2 и СЛАУ solve',
    category: 'Математика',
    archetypeId: 'math-crt-linear',
    blockName: 'math_toolbox',
    description: 'Полиномиальная экстраполяция, китайская теорема об остатках, площадь по Гауссу + Пику и СЛАУ.',
    code: `common:
    seq = input().lines()[0].nums()

part1:
    print(round(extrapolate(seq, len(seq))))

part2:
    poly = [(0, 0), (6, 0), (6, 5), (4, 5), (4, 7), (0, 7)]
    area2 = shoelace2(poly)
    boundary = 6 + 5 + 2 + 2 + 4 + 7
    interior = (area2 - boundary) / 2 + 1
    print(interior + boundary)`,
    sampleInput: `10 13 16 21 30 45`,
    expectedPart1: '68',
    expectedPart2: '52',
  },
  {
    id: 'algo-comb',
    title: 'Комбинаторика: all_pairs, combinations и subsets',
    category: 'Комбинаторика',
    archetypeId: 'sparse-vec-comb',
    blockName: 'comb_demo',
    description: 'Поиск пар и троек с целевой суммой через all_pairs и combinations (AoC 2020/01).',
    code: `common:
    nums = input().nums()

part1:
    for a, b in all_pairs(nums):
        if a + b == 2020:
            print(a * b)
            break

part2:
    for a, b, c in combinations(nums, 3):
        if a + b + c == 2020:
            print(a * b * c)
            break`,
    sampleInput: `1721\n979\n366\n299\n675\n1456`,
    expectedPart1: '514579',
    expectedPart2: '241861950',
  },
  {
    id: 'ex-y2021d06',
    title: 'Эволюция гистограммы состояний (AoC 2021/06)',
    category: 'ДП · Счётчики',
    archetypeId: 'dp-memo-multiset',
    blockName: 'y2021d06',
    description: 'Классический поворот Part 2: вместо экспоненциального списка храним гистограмму из 9 счётчиков.',
    code: `common:
    fish = input().nums()

    fn evolve(timers, days):
        counts = repeat(0, 9)
        for t in timers:
            counts[t] += 1
        for d in range(days):
            born = counts[0]
            counts = counts[1:] ++ [born]
            counts[6] += born
        return sum(counts)

part1:
    print(evolve(fish, 80))

part2:
    print(evolve(fish, 256))`,
    sampleInput: `3,4,3,1,2`,
    expectedPart1: '5934',
    expectedPart2: '26984457539',
  },
  {
    id: 'ex-y2022d01',
    title: 'Калории эльфов (AoC 2022/01)',
    category: 'Примеры AoC',
    archetypeId: 'sparse-vec-comb',
    blockName: 'y2022d01',
    description:
      'Разбиение входа на абзацы .blocks(), списковое включение, max() и срез отсортированного списка.',
    code: `common:
    elves = input().blocks()
    calories = [sum(elf.nums()) for elf in elves]

part1:
    print(max(calories))

part2:
    print(sum(sorted(calories, reverse=true)[:3]))`,
    sampleInput: `1000\n2000\n3000\n\n4000\n\n5000\n6000\n\n7000\n8000\n9000\n\n10000`,
    expectedPart1: '24000',
    expectedPart2: '45000',
  },
  {
    id: 'ex-y2020d03',
    title: 'Спуск через лес по тору (AoC 2020/03)',
    category: 'Сетки',
    archetypeId: 'grid-bfs-regions',
    blockName: 'y2020d03',
    description:
      'Периодическая индексация сетки Grid по модулю ширины g.w и проверка пяти наклонов траектории.',
    code: `common:
    g = Grid(input())

part1:
    trees = 0
    for y in range(g.h):
        if g[(y * 3) % g.w, y] == "#":
            trees += 1
    print(trees)

part2:
    total = 1
    for dx, dy in [(1, 1), (3, 1), (5, 1), (7, 1), (1, 2)]:
        trees = 0
        x = 0
        y = 0
        while y < g.h:
            if g[x % g.w, y] == "#":
                trees += 1
            x += dx
            y += dy
        total *= trees
    print(total)`,
    sampleInput: `..##.......\n#...#...#..\n.#....#..#.\n..#.#...#.#\n.#...##..#.\n..#.##.....\n.#.#.#....#\n.#........#\n#.##...#...\n#...##....#\n.#..#...#.#`,
    expectedPart1: '7',
    expectedPart2: '336',
  },
];

export const TEMPLATE_BY_ID: ReadonlyMap<string, TemplateEntry> = new Map(
  AOCLANG_TEMPLATES.map((t) => [t.id, t]),
);

export function getTemplatesForArchetype(archetypeId: ArchetypeId): TemplateEntry[] {
  return AOCLANG_TEMPLATES.filter((t) => t.archetypeId === archetypeId);
}
