use aoclang::aoc;

aoc! { y2022d12 {
common:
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
    print(best)
}}
