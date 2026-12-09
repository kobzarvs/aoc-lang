use aoclang::aoc;

aoc! { y2021d02 {
common:
    lines = input().lines()

part1:
    x = 0
    depth = 0
    for line in lines:
        cmd, n = line.split()
        amount = n.int()
        if cmd == "forward":
            x += amount
        elif cmd == "down":
            depth += amount
        else:
            depth -= amount
    print(x * depth)

part2:
    x = 0
    depth = 0
    aim = 0
    for line in lines:
        cmd, n = line.split()
        amount = n.int()
        if cmd == "forward":
            x += amount
            depth += aim * amount
        elif cmd == "down":
            aim += amount
        else:
            aim -= amount
    print(x * depth)
}}
