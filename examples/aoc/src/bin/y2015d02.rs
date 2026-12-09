use aoclang::aoc;

aoc! { y2015d02 {
common:
    boxes = [line.nums() for line in input().lines()]

part1:
    total = 0
    for l, w, h in boxes:
        areas = [l * w, w * h, h * l]
        total += 2 * sum(areas) + min(areas)
    print(total)

part2:
    total = 0
    for l, w, h in boxes:
        ribbons = [2 * (l + w), 2 * (w + h), 2 * (h + l)]
        total += l * w * h + min(ribbons)
    print(total)
}}
