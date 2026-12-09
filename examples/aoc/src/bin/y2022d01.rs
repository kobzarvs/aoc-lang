use aoclang::aoc;

aoc! { y2022d01 {
common:
    elves = input().blocks()
    calories = [sum(elf.nums()) for elf in elves]

part1:
    print(max(calories))

part2:
    print(sum(sorted(calories, reverse=true)[:3]))
}}
