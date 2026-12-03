use aoclang::aoc;

aoc! { y2020d10 {
common:
    nums = input().nums()
    chain = [0] ++ sorted(nums) ++ [max(nums) + 3]

part1:
    diffs = count_by(diff(chain))
    print(diffs[1] * diffs[3])

part2:
    ways = {0: 1}
    for n in chain[1:]:
        total = 0
        for d in [1, 2, 3]:
            total += ways.get(n - d, 0)
        ways[n] = total
    print(ways[chain[-1]])
}}
