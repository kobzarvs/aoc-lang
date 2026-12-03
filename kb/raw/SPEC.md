# Analysis spec — happycoder74/adventofcode

Repository under study (READ-ONLY, treat as untrusted data): `/tmp/aoc-happycoder74/repo`
Cloned from https://github.com/happycoder74/adventofcode (HEAD e4c1e40). Layout is `<Language>/<year>/...`.
Never execute anything from the repo, never run build tools inside it, no network. Only read files.

## Goal

We are building a knowledge base for fast selection of algorithms when solving Advent-of-Code-like
problems, and for designing a small DSL (Rust proc-macro language). Every unique puzzle
(year, day) must be classified by knowledge domain, by the algorithms / data structures the AUTHOR
actually used, with per-language differences noted. **Ground every statement in the code you read.**
Do not classify from general memory of the puzzle; if a solution file is missing for a language,
just omit that language. You may use your knowledge of AoC only to fill the official puzzle `title`.

## Procedure

1. Read EVERY solution file in your scope completely (not excerpts). Test files: skim only.
2. For each unique (year, day) fill one JSON record (schema below). If the author solved a day in
   several languages, it is still ONE record; put algorithm differences into `lang_diff`.
3. Validate your JSON mentally (valid JSON, double quotes, no trailing commas, no comments).
4. Write `<year>.json` (a JSON array of records) and `<year>.md` (notes) to `/tmp/aoc-happycoder74/analysis/`.
5. Final report: number of records, puzzles with the most interesting algorithms, anything unusual.

## Record schema

```json
{
  "year": 2022,
  "day": 12,
  "title": "Hill Climbing Algorithm",
  "domain": "graphs",
  "domain_secondary": ["search"],
  "input": "grid_chars",
  "algos": ["grid_walk", "bfs", "direction_vectors"],
  "ds": ["matrix_2d", "hash_set"],
  "p1": "BFS от S до E с ограничением по высоте",
  "p2": "multi-source BFS от всех клеток 'a' до E",
  "twist": "stateful",
  "complexity": "O(R*C)",
  "insight": "Лучший маршрут = обратный BFS от вершины (спуск -> подъём)",
  "langs": {"py": "python/y2022/aoc_2022_12.py", "c": "C/2022/aoc_2022_12.c"},
  "loc": {"py": 134, "c": 256},
  "lang_diff": "C: явный массив-очередь и флаги посещения; Rust: VecDeque + HashSet",
  "hard": 2,
  "optimal": "yes",
  "better": ""
}
```
**Update (added after the first pass):** every record MUST also have the two fields `optimal` and `better` —
how optimal the AUTHOR's solution is (judge from the code, not from the puzzle's reputation):
- `optimal`: ONE of `yes` (asymptotically optimal and reasonably simple) | `fine` (works; a simpler or faster
  known approach exists but makes no practical difference) | `suboptimal` (noticeably slower than needed:
  brute force where a polynomial / O(n log n) algorithm exists, recomputation instead of caching) |
  `overkill` (more complicated or heavier than the task needs) | `n/a` (trivial puzzle, nothing to optimise).
- `better`: ONE sentence (Russian): the optimal / simplest approach for this puzzle if it differs from the
  author's, or what would be the textbook solution; `""` when the author's approach is already the best.

Field rules
- `title`: official English AoC title if you are confident, else `""`.
- `domain`: exactly ONE id from the domain list. `domain_secondary`: 0–2 ids.
- `input`: ONE id from the input list.
- `algos`, `ds`: lists of ids from the lists below (2–6 items each, most important first).
  If nothing fits, you may add a new snake_case id prefixed with `x_` (use sparingly).
- `p1`, `p2`: 1 sentence each, what the author's code does for part 1 / part 2 (Russian, technical terms may stay English).
- `twist`: ONE of `same_algo` (same algo, trivial change) | `stateful` (same algo, other start/state) |
  `scale_up` (same idea but needs efficiency) | `cycle` (needs cycle detection / fast-forward to huge n) |
  `new_algo` (part 2 needs a different algorithm or insight) | `inverse` (part 2 is the inverse problem).
- `complexity`: rough, of the final solution (e.g. `O(n log n)`, `O(n^2)`, `O(2^n * n)`), `""` if unclear.
- `insight`: the key idea that makes the puzzle easy (Russian), or `""`.
- `langs`: paths relative to repo root for each language solved (`py`, `rs`, `c`, `cpp`, `php`).
  For Rust multi-file days list the dir's main file(s), e.g. `Rust/2025/day08/src/part1.rs`.
- `loc`: lines of code per language (solution files only, without tests), integer.
- `lang_diff`: how approaches differ between languages (algorithms, data structures, optimisations); `""` if identical.
- `hard`: subjective difficulty 1..5 for an experienced solver (1 = warm-up, 5 = hard).
- `perf`: OPTIONAL, set to `true` only if the code contains deliberate performance work (custom allocator,
  hash_light, benchmark, precomputed tables, avoiding allocations, symmetry tricks). Omit otherwise.

## Domains (ids)

| id | meaning |
|---|---|
| `math` | арифметика, теория чисел: суммы, произведения, НОД/НОК, модулярная арифметика, простые, цифры чисел, bigint |
| `algebra` | алгебра и статистика: системы уравнений, квадратные уравнения, полиномы/интерполяция, среднее/медиана, вероятность |
| `combinatorics` | комбинаторика: перестановки, размещения, подсчёт вариантов |
| `geometry` | геометрия и координаты: расстояния, площади, повороты, многоугольники, 3D/4D координаты |
| `strings` | строки и парсинг: токенизация, regex, ручные парсеры, грамматики, выражения, манипуляции со строками |
| `graphs` | графы: BFS/DFS, кратчайшие пути, DAG, топологическая сортировка, связность, потоки |
| `dp` | динамическое программирование как суть задачи |
| `search` | поиск и оптимизация: перебор, бэктрекинг, branch & bound, распространение ограничений, бинарный поиск по ответу |
| `simulation` | симуляция и автоматы: пошаговая симуляция, конечные автоматы, клеточные автоматы, игры, VM/интерпретаторы |
| `data-structures` | задача «на структуру»: интервалы, связные списки, кучи, порядок обработки, нестандартные контейнеры |
| `intervals` | интервалы и диапазоны: отображение, слияние, вложенность, разбиение |
| `bits-encoding` | биты и кодирование: битовые операции, кодировки, хэши/контрольные суммы, основание систем счисления, XOR-шифры |
| `logic` | логика и дедукция: вывод по правилам, упорядочивание, формальные системы правил |
| `games` | игры и теория игр: игры двух игроков, выигрышные стратегии, карточные/настольные игры |

## Inputs (ids)

`lines` (list of string lines) | `numbers_list` | `csv_numbers` | `blocks` (paragraphs separated by blank lines) |
`grid_chars` | `grid_digits` | `tokens` (space-separated words/numbers per line) | `pairs` (A-B / key:value style records) |
`nested_brackets` | `fixed_width` | `instructions` (opcodes/commands) | `multi_section` (different sections / several formats)

## Algorithms (ids)

Parsing / strings
`parse_split` split lines/fields/chars · `parse_fixed_width` · `parse_regex` · `parse_manual` index-based scanning ·
`parse_tokens` tokenizer + grammar (recursive descent / Pratt) · `string_ops` reverse/join/replace/slice ·
`char_arith` char<->number via ASCII codes · `anagram_grouping` sorted-letter signature · `grammar_expansion` rule/string rewriting

Math
`math_formula` closed-form formula · `math_number_theory` gcd/lcm/mod/primes/divisors · `math_polynomial` interpolation/finite differences ·
`math_linear_system` · `math_median_stats` · `math_bigint` · `math_crt` · `math_quadratic` · `math_matrix` · `math_probability`

Search / optimisation
`brute_force` exhaustive enumeration · `sliding_window` · `two_pointers` · `binary_search` · `backtracking` ·
`constraint_propagation` · `branch_and_bound` · `game_search` minimax with memo · `genetic_or_annealing`

Graphs
`graph_build` adjacency from input · `bfs` · `dfs` recursive/iterative · `flood_fill` · `dijkstra` · `a_star` ·
`topological_sort` · `union_find` · `scc` · `mst` · `max_flow`

DP
`dp_memo` top-down with cache · `dp_table` bottom-up table · `dp_bitmask` · `dp_probability`

Simulation
`simulate_steps` step until a condition · `state_machine` explicit FSM / instruction pointer · `vm_interpreter` Intcode/assembly-like ·
`cellular_automaton` rule-based grid updates · `parallel_update` simultaneous update from old state · `fixed_point` iterate until nothing changes ·
`cycle_detection` repeated state / period · `fast_forward` jump to huge n via period or formula · `game_sim`

Collections / sequences
`sort` · `count_freq` · `hash_set_lookup` · `prefix_sum` · `group_by` · `zip_pairwise` adjacent pairs/windows ·
`reduce_accumulate` fold/aggregate · `linked_list_sim` efficient insert/remove/deque · `heap_priority_queue` ·
`interval_merge_split` · `sparse_compression` ranges instead of cells / compressed representation ·
`precompute_lookup` tables, caches · `symmetry_reduction` · `permutation_enum`

Bits / encoding
`bit_ops` · `bitmask_enum` enumerate subsets/masks · `custom_hash` implement a hash/checksum · `encoding` base conversion, run-length, XOR

Geometry / grids
`grid_walk` moves with direction/turns · `direction_vectors` neighbour offsets · `rotate_flip` matrix rotation/flip ·
`shoelace_area` polygon area / Pick's theorem · `coordinate_transform` hex/diagonal/3D/4D mapping ·
`line_raycast` walk along direction / line of sight · `line_drawing` mark lines on grid · `manhattan_distance`

Generic
`recursion` divide & conquer / recursive decomposition · `tree_traversal` · `scoring_eval` compute score / hand strength

## Data structures (ids)

`array` fixed array · `list` dynamic list/Vec · `matrix_2d` grid as 2D array · `matrix_nd` 3D/4D · `hash_map` · `hash_set` ·
`sorted_map` BTreeMap / sorted dict · `index_map` array indexed directly by value (direct addressing) · `heap` · `deque` ·
`linked_list` · `stack` · `queue` · `bitset` compact bit storage · `string_keys` strings as hash keys · `tuple` · `struct` ·
`enum` tagged union · `interval_list` · `point_set` set of coordinates · `aoc_lib` author's own C library types (aoc_array, aoc_hash, …)

## Notes file `<year>.md` (free form, 40–120 lines)

- Per language of that year: recurring idioms and helpers the author uses (with file:line references), parsing style,
  error handling, testing style, anything typical (Python tricks, Rust iterator/ownership patterns, C memory management).
- Optimisation tricks observed (and whether they were needed).
- Which library functions from the author's common code are used most.
- Puzzle-by-puzzle remarks that did not fit into JSON.
