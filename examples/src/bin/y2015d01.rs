use aoclang::aoc;

aoc! { y2015d01 {
common:
    text = input().strip()

part1:
    floor = 0
    for c in text:
        if c == "(":
            floor += 1
        else:
            floor -= 1
    print(floor)

part2:
    floor = 0
    for i, c in text:
        if c == "(":
            floor += 1
        else:
            floor -= 1
        if floor < 0:
            print(i + 1)
            break
}}
