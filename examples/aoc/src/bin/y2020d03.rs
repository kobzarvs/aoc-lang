use aoclang::aoc;

aoc! { y2020d03 {
common:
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
    print(total)
}}
