use aoclang::aoc;

aoc! { y2021d01 {
common:
    depths = input().nums()

part1:
    print(sum([1 for a, b in pairs(depths) if a < b]))

part2:
    sums = [a + b + c for a, b, c in triples(depths)]
    print(sum([1 for a, b in pairs(sums) if a < b]))
}}
