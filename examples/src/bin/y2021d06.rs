use aoclang::aoc;

aoc! { y2021d06 {
common:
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
    print(evolve(fish, 256))
}}
