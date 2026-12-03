# Shared infrastructure of happycoder74/adventofcode (HEAD e4c1e40)

Read-only study of `/tmp/aoc-happycoder74/repo` (nothing was built or executed). Paths are relative to the repo root.
Usage counts = number of **solution units** in which the identifier occurs as a whole word (grep, library/tests excluded):
C = 72 day-units (74 files: `C/<year>/aoc_Y_D.c` plus the `main_2020_16/17.c` companions), C++ = 47 files,
Python = 91 files, Rust = 55 units (54 `Rust/<year>/dayNN/src` dirs + the 4 files of the 2024 crate).

## 1. Workflow per language

### 1.1 Input files, test input and the `data` submodule
- Real input lives in `data/<year>/<day>/input.txt`, the example in `data/<year>/<day>/test_input.txt`. `data` is a git submodule
  (`.gitmodules:1-5`, gitea `adventofcode-data`, branch `github-data`), so the checkout has an empty `data/` dir. The session cookie
  `data/.cookie` is git-ignored (`.gitignore:17,31`).
- **`AOC_DATA_LOCATION`** is the one environment variable every language honours: C `C/lib/aoc_io.c:88-94,176-181` and direct
  `snprintf("%s/%d/%02d/%s", getenv("AOC_DATA_LOCATION"), …)` in 28 files (e.g. `C/2024/aoc_2024_01.c:102`); C++
  `C++/include/aoc_io.hpp:31-38,66-73,95-99`; Python `python/common/Puzzle.py:28-30`; Rust `Rust/aoc_utils/src/input.rs:6-8`,
  `Rust/2016/aoc_utils/src/lib.rs:4`, `Rust/2025/aoc_utils/src/lib.rs:20` and *compile-time* `env!("AOC_DATA_LOCATION")` inside
  `aoc_get_data!` (`Rust/aoc_utils/src/aoc_macro.rs:46`). Only PHP ignores it (`PHP/common.php:7`, hard-coded `../data`).
- Fallbacks when the variable is unset: C uses `../../data/<y>/<d>/` relative to the build dir (`aoc_io.c:93,180`; the CMake
  `run_*` targets run in `${CMAKE_BINARY_DIR}`, `C/cmake/AocGenerateDays.cmake:18`) and can even download the file with libcurl
  (`aoc_io.c:193-203` → `download_input` `aoc_io.c:13-78`, reads `$AOC_DATA_LOCATION/.cookie`, SSL peer verification disabled at
  `aoc_io.c:56`). Python falls back to `<repo>/data` via `Path(__file__).parent.parent.parent` (`Puzzle.py:31-36`). C++ opens the
  bare filename relative to the cwd (`aoc_io.hpp:37,72`, i.e. it fails inside the build dir without the variable). Rust has **no
  fallback** (`input.rs:7-8` panics; `2016/…/lib.rs:4` returns an env error).
- Test vs real: C `get_data()` maps `--test` to `test_input.txt`, any other `argv[1]` to that file (`C/lib/aoc_utils.c:49-62`);
  C++ solutions check `argv[1] == "--test"` (`C++/2024/aoc_2024_01.cpp:65-73`); Python passes `filename="test_input.txt"` to the
  `Puzzle` constructor (`python/y2021/test_aoc_2021_01.py:8`) or `runner.py --test` (`python/common/aocrunner.py:42-43`);
  Rust tests embed the example as a `const DATA: &str` (`Rust/2022/day01/src/main.rs:70-83`) – only 2 units load `test_input.txt`,
  via `read_input(year, day, true)` (`Rust/2021/day03/src/main.rs:51,58`, `Rust/2023/day01/src/main.rs:95`).

### 1.2 Scaffolding: `start_aoc.sh` and `templates/`
- `./start_aoc.sh [-y year] [-d day] [-l lang] [-c cookiefile] [-i install_path] [-f] [-t] [-o] [-s]` (`start_aoc.sh:18-56`):
  validates 2015..2025 / day 1..25 (`:58-79`), downloads `data/<y>/<d>/input.txt` with curl and the session cookie (`:81-106`,
  refuses if the file exists unless `-f`), then copies a template (`make_templates`, `:109-154`). Only `python C C++` are
  accepted (`:16,37-40`); a PHP template exists but is unreachable, and there is **no Rust template** – Rust days are created by
  hand (`cargo new` style `Cargo.toml` + `src/`).
- Templates: `templates/C/aoc_year_day.c` is copied verbatim (`:142-143`; year/day are parsed from its own file name via
  `sscanf("aoc_%4d_%02d.c")`, `templates/C/aoc_year_day.c:36-37`); the others get `<YEAR>`, `<0DAY>`, `<DAY>` substituted (`:145`).
  Python additionally creates `test_aoc_<year>_<day>.py` (`:149-152`). Target dirs: `<Lang>/<y>/<dd>/aoc_<y>_<dd>.<ext>` and
  `python/y<y>/d<dd>/` (`:133-137`).
- Template bodies define the canonical shape of a solution: C `clean_input()` + `void *solve_part_1/2(AocData_t *)` +
  `solve_all` + `main` with `timer_func` (`templates/C/aoc_year_day.c:8-56`); C++ `std::string solve_part_1/2(std::vector<std::string>)`
  + `aoc::timer` (`templates/C++/aoc_year_day.cpp:15-43`); Python `class DayDD(Puzzle, year=, day=)` with `clean_input`,
  `@timer(part=1) solve_part_1`, `@timer(part=2) solve_part_2` (`templates/python/aoc_year_day.py:4-17`); PHP
  `solve_part_1/2($data)` + `\Common\timer('main', …, 0)` (`templates/PHP/aoc_year_day.php:4-27`).

### 1.3 C (C99, CMake ≥ 3.20, libcurl + PCRE2-POSIX required)
- Build: `cd C && cmake -B build .` (presets `ninja-release` → `C/build`, `ninja-debug` → `C/debug`, `C/CMakePresets.json:4-27`);
  `C/CMakeLists.txt:5-16` sets C99, `-mavx` in Release and the extra configs `MEMDEBUG`, `DEBUGVERBOSE`. One static library `aoc`
  (`C/lib/CMakeLists.txt:1-28`) and a tiny `aoclight` (timer + header only, `:30-37`); `C/lib/Makefile` is a legacy `libaoc.a`.
- Per day `aoc_generate(YEAR DAY)` in `C/cmake/AocGenerateDays.cmake:1-24` creates targets `aoc_Y_D`, `run_Y_D` and `test_Y_D`
  (= binary with `--test`); `aoc_generate_year` (`:47-102`) adds `run_Y`/`test_Y`. 2020/2024/2025 use `aoc_generate_year_light`
  (`:104-159`, links `aoclight` only). Quirk: `test_${AOC_YEAR}` in `aoc_generate_year` re-uses `custom_target_args`, i.e. it runs
  **without** `--test` (`:98-101`); the `_light` version is correct (`:155-158`).
- Run / test (from `C/build`): `make run_2021_01`, `make test_2021_01`, `make run_2021` (`C/README.md:11-23`). Exact commands:
  `cmake --build build --target aoc_2021_01 && ./2021/aoc_2021_01 [--test|<file>]`.
- Benchmark: `timer_func_bench(part, func, data, show, warmup, iterations)` (`C/lib/aoc_bench.c:41-107`, mean ± stddev) – used by 1 unit.
- Memory debugging: configure with `-DCMAKE_BUILD_TYPE=MEMDEBUG` (`C/CMakeLists.txt:14`; macros in `aoc_alloc.h:4-44`): malloc/free are interposed and `aoc_mem_gc()`
  reports leaked blocks at exit (`C/lib/aoc_alloc.c:297-314`). 43 old-style units end `main` with `return aoc_mem_gc();`
  (e.g. `C/2021/aoc_2021_01.c:67`); in normal builds it expands to `0` (`aoc_alloc.h:41`).
- Library unit tests: `C/tests/AocLib` (libcheck): each module is an OBJECT library with a `check_<mod>.c` Suite + per-type
  `check_test_*.c` files (`C/tests/AocLib/aoc_hash/CMakeLists.txt:1-19`, `check_aoc_hash.c:4-17`), linked into one
  `aoc_lib_test` executable and a `run_tests` target (`C/tests/AocLib/CMakeLists.txt:30-65`). `C/tests/intcode` is a plain Makefile.
- Two solution styles coexist: "old" (2015-2023, `get_data` → `AocData_t`, string results via `strdup_printf`, `timer_func`) and
  "light" (2020/2024/2025: plain structs/arrays, `AocTimer_t` + `aoc_timer_gen`, `timer_func_new/_uint64`,
  `C/2024/aoc_2024_01.c:84-125`).

### 1.4 C++ (C++23, CMake ≥ 3.20)
- Build: `make release` = `cmake -S . -B build -G Ninja -D CMAKE_BUILD_TYPE=Release && ninja -C build` (`C++/Makefile:5-7`;
  the `debug` target configures `debug/` but builds `build/`, `:9-11`). Library `aoc++` = `aoc_io.cpp` + `aoc_string.cpp`
  (`C++/lib/CMakeLists.txt:3-9`); templates live in headers. Per-year `AOC_GENERATE_YEAR` (`C++/cmake/AocGenerateDays.cmake:20-40`)
  makes `aoc_Y_D`, `run_Y_D`, `test_Y_D` (`--test`), `run_Y`.
- Run: `ninja -C build aoc_2024_01 && ./2024/aoc_2024_01 --test` (needs `AOC_DATA_LOCATION`).
- Bench: a single Google-Benchmark file `C++/bench/aoc_2023_04.cpp:82-101`, not referenced by any CMake file (orphan).

### 1.5 Python (3.10+: `match` in solutions, `int | None` in `Puzzle.py:9`)
- No packaging: `python/requirements.txt:1-15` pins black/flake8/pytest/ruff only. `common` is a plain package (`python/common/__init__.py:1-8`
  re-exports `AocRunner, Benchmark, Grid, Parser, get_input, progress_bar, Puzzle, timer, Helpers, sign`).
- Run from `python/`: `python runner.py [-y YEAR] [-d DAY[,a-b]] [-x DAY] [--test] [filename] [--data a,b]`
  (`python/runner.py:7-26`). `AocRunner.get_classes` imports `y<year>.aoc_<year>_<dd>` and takes the class `Day<dd>`
  (`python/common/aocrunner.py:80-89`); default year is `"2025"` (`:24-25`), so `-y` is mandatory in practice.
- Test: `python -m pytest y2021/test_aoc_2021_01.py` (tests import the bare module name `aoc_2021_01`, no `conftest.py`/`pytest.ini`
  exists). 80 `test_aoc_*.py` files follow `templates/python/test_aoc_year_day.py`: `setUp` builds `Day(filename="test_input.txt")`,
  `assertEqual(expected, day.solve_part_N())` (48 files). **Caveat:** `timer` now returns `(result, elapsed)`
  (`python/common/timer.py:33`), so these assertions compare a number with a tuple as written (0 tests index `[0]`).
- Bench: `python bench.py -y 2021 -d 1 [-n iterations] [-b bins] [-m max_solution_time] [-x max_benchmark_time]`
  (`python/bench.py:6-28`): reruns the whole `AocRunner` N times with stdout suppressed (`common/benchmark.py:31-60`) and prints
  min/max/avg/stddev plus a numpy histogram (`:81-158`); needs `numpy` which is not in `requirements.txt`.

### 1.6 Rust (edition 2024, no root workspace)
- `Rust/<year>/Cargo.toml` is an independent `[workspace] resolver = "2"` whose members are `dayNN` crates (and a local
  `aoc_utils` in 2016/2018/2025); `[workspace.dependencies] aoc_utils = { path = "../aoc_utils" }` (2015/2017/2021/2022/2023),
  `"aoc_utils"` (2016), none (2018: days use `path = "../aoc_utils"` directly, e.g. `Rust/2018/day04/Cargo.toml:9`; 2019: no helper).
  2024 is a single package `aoc_2024` built on `aoc-runner` 0.3 (`Rust/2024/Cargo.toml`). `Rust/.cargo/config.toml` only sets the
  author and `vcs = "none"`. `Cargo.lock` and `target/` are ignored (`Rust/.gitignore`).
- Run: `cd Rust/2025 && cargo run --release -p day01` (binary `src/main.rs`; the day is a lib+bin crate). `main` reads the input,
  times each part with `Instant::now()`/`elapsed()` and prints `Part 1: {result} - {duration:?}` (`Rust/2025/day01/src/main.rs:5-30`).
- Test: `cargo test -p day01` – `#[cfg(test)] mod tests` with inline `const` example input (61 files, 146 `#[test]`s).
- Bench: `Rust/2017/benches/bench_2017_01{,2}.rs` use criterion but reference crates/modules that no longer exist
  (`aoc_2017::mod_2017_01`, `aoc_utils::get_input`) and are not declared in `2017/Cargo.toml` – dead code.

### 1.7 PHP
Two solutions only (`PHP/2021/01`, `PHP/2022/07`). `PHP/common.php` (namespace `Common`): `get_data($fn, $year, $day)` → array of
  trimmed lines from `../data/$year/dd/$fn` (`:6-12`) and `timer($function, $args, $part, $title, $show_return)` → calls via
  `call_user_func_array`, prints `Part N answer: …` (`:14-31`). Run: `cd PHP && php 2021/01/aoc_2021_01.php [test_input.txt]`.

### 1.8 CI and pre-commit
- `.github/workflows/cmake.yml` (push/PR to `main`, ubuntu): installs `libcurl4-openssl-dev check libpcre2-posix3`, configures `C/`
  into `C/debug` (Debug), configures+builds the libcheck tests, builds **only the `aoc` library target**, runs `run_tests`
  (`:25-46`). Solutions, C++, Python and Rust are never built in CI. The test CMake also requires glib-2.0
  (`C/tests/AocLib/CMakeLists.txt:11`, used by `check_test_aoc_hash_table_from_glib.c`) and hard-codes `../../debug/lib/libaoc.a`
  (`:51`) and `$ENV{HOME}/projects/adventofcode-c/C/include` (`aoc_hash/CMakeLists.txt:18`).
- `resources/pre-commit/pre-commit-config.yaml` (+ pinned `requirements.txt`): trailing-whitespace, clang-format (C/C++, config in
  `C/.clang-format`, `C++/.clang-format`), a personal `rust-format` hook, `black -l 100`, `isort`, `cmake-format` (`:1-29`).

## 2. Python common library (`python/common/`)

| Item (file:line) | Signature | Purpose | Use |
|---|---|---|---|
| `Puzzle` (`Puzzle.py:8`) | `class Puzzle(object)` | Base class; `__init_subclass__(year=None, day=None, stripped=True)` captures `class Day01(Puzzle, year=2021, day=1)` (`:22-25`) | 78 |
| `Puzzle.__init__` (`:12-20`) | `(self, year=None, day=None, filename=None, data=None, stripped=True)` | loads input (unless `data` given) and stores `self.data = self.clean_input(data)` | 78 |
| `Puzzle.get_input` (`:27-55`) | `(self, mode=None, stripped=True) -> list[str]` | `$AOC_DATA_LOCATION/<y>/<dd>/{input,test_input}.txt` or repo `data/`; `read().strip().splitlines()`; `sys.exit(-1)` if missing | 78 (indirect) |
| `Puzzle.clean_input` (`:57-59`) | `@staticmethod (data) -> data` | parse hook, overridden per day | 88 override |
| `Puzzle.parse_input_groups` (`:61-74`) | `@staticmethod (data: list[str]) -> list[list[str]]` | split lines into blocks on `""` | 6 (`y2022/aoc_2022_01.py:10,16,21`, `y2021/aoc_2021_13.py:7`, `y2020/aoc_2020_06.py:7`, `y2022/aoc_2022_11.py:84`, `y2022/aoc_2022_13.py:12`, `y2023/aoc_2023_13.py:11`) |
| `Puzzle.parse_int_input` (`:76-78`) | `@staticmethod (data) -> list[int]` | `[int(d) for d in data]` | 0 |
| `Puzzle.solve_all` (`:80-84`) | `@timer(part="main", title="Total elapsed", show_return=False)` | runs both parts, returns `(p1, p2)` (each a `(result, time)` tuple) | 4 override |
| `Puzzle.solve_part_1/2` (`:86-94`) | `@timer(part=N) () -> int` | default stubs | 91/90 override |
| `timer` (`timer.py:8-37`) | `timer(part, show_result=True, title="", show_return=True) -> decorator` | wraps `f`, prints `Part N answer: <res> <ms/s>`, **returns `(result, elapsed_time)`** (`:33`) | 91 |
| `Timer` (`timer.py:40-55`) | context manager | prints elapsed ms/s | 0 |
| `Grid` (`Grid.py:1-25`) | `Grid(data: list[str])`; `get_column(col)`, `get_row(row)`, `get_column_tuple(col)`, `get_row_tuple(row)`, `get_tuple(i, kind="row")` | dict keyed `(r, c)` of chars; rows/columns as lists or `(index, char)` pairs | 1 (`y2023/aoc_2023_13.py:12,23-24`) |
| `Helpers` (`utils.py:1-12`) | `minmax(x, y) -> (min, max)`, `sign(n) -> 1 or -1`, `manhattan(pos) -> abs(x)+abs(y)` | static helpers | 2 (`y2023/aoc_2023_11.py:25-26`, `y2017/aoc_2017_03.py:54`) |
| `sign` (`utils.py:15-16`) | `sign(number) -> 1 or -1` | module-level duplicate (0 → -1!) | 1 (`y2022/aoc_2022_09.py:68-72`) |
| `get_input` (`io.py:27-33`) | `(filename, year, day) -> list[str]` | pre-`Puzzle` loader, `../../data/<y>/<dd>/` relative to `common/` | 13 (2015-2016, e.g. `y2016/aoc_2016_06.py:25`) |
| `Parser` (`io.py:4-24`) | `Parser(year, day, filename="input.txt", data_directory=None)` | oldest loader class (`self.data`, `clean_input(data, inplace)`) | 1 (import only) |
| `AocRunner` (`aocrunner.py:10-99`) | `(year=None, day=None, exclude=None, filename=None, data=None, test=False)`; `run()` | dynamic discovery + execution of `DayNN` classes | 0 (tool) |
| `Benchmark` (`benchmark.py:13-158`) | `(year="2015", day="1", iterations=None, bins=None, max_solution_time=None, max_benchmark_time=None)`; `run()`, `report()` | repeated runs, numpy histogram | 0 (tool) |
| `progress_bar` (`progress_bar.py:4-14`) | `(progress: float, width: int) -> str` | unicode bar | 0 |

Notes: `helpers` beyond `Puzzle` are almost unused – 2015-2021 solutions rely on the standard library instead (files importing:
`collections` 19, `itertools` 13, `re` 11, `numpy` 9, `functools` 7, `math` 6, `operator` 6; `Counter(` 8, `deque(` 6,
`defaultdict(` 4, `zip(` 16, `enumerate(` 33, `sorted(` 13, `set(` 19). No `lru_cache`, `heapq`, `bisect` anywhere.

## 3. C library (`C/include/*.h`, `C/lib/*.c`)

### aoc_types.h
| Item | Purpose / notes | Use |
|---|---|---|
| `AocType` enum (`aoc_types.h:7-20`) | `AOC_INT32, INT64, UINT32, UINT64, CHAR, STR, PTR, UCHAR, LINE, POINT, DOUBLE, AOC_COUNT` – runtime tag for arrays/hash/sets | `AOC_PTR` 6, `AOC_POINT` 5, `AOC_STR` 3, `AOC_INT32` 2, `AOC_CHAR`/`AOC_UINT32` 1 |
| `AocArray {type,length,free_segments}` (`:24-28`), `AocArrayPtr` | public header of the private `AocGenArray` (`aoc_array.c:14-22`) | 35 |
| `AocData_t {filename,year,day,free_segments,data,user_data}` (`:32-39`) | "loaded puzzle" record of the old-style solutions | 44 |
| `Point {int x,y}` (`:41-44`), `Line {Point p0,p1; int stepx,stepy}` (`:46-51`) | value types, passed by value | 6 / 2 |
| `AocSList {next,data}` (`:53-56`), `AocCompareFunc` (`:58`), `MAX` (`:60-61`) | singly linked list; qsort comparator | 0 / `MAX` 3 |

### aoc_array.h / aoc_array.c – type-tagged growable array (contiguous `uint8_t *data`, doubling, shrink at < ½)
| Item (line) | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `aoc_array_new` (`aoc_array.c:195-251`) | `AocArray *aoc_array_new(AocArrayType, size_t length)` | capacity `max(length,1)`; `AOC_STR`/`AOC_PTR` default `free_segments=1` (`:216,229`) | 4 (+ all typed macros) |
| `aoc_array_length` (`.h:14`), `aoc_array_sized_new` (`.h:15`) | macros | `->length`; alias of `_new` | 18 / 3 |
| typed macro families `.h:18-153` | `aoc_<T>_array_{new,index,append,prepend,sort,free,free_all}` for T = `int32 uint32 int64 uint64 str char uchar point line ptr double` (+ `int` alias `.h:127-130`, `last`, `contains`, `find`) | `index` = `*(T*)aoc_array_index(a,i)` (lvalue → writable); `append(v)` passes `&(v)` so the scalar is **copied**; `free` = `aoc_array_free(a,false)`, `free_all` = `…(a,true)` | `int32 new/append/index` 9/8/8; `int_array_*` 3/3; `ptr append/index` 11/11; `str index` 44, `str free` 8, `free_all` 2; `uint32 new/append/index` 2; `int64 new/append/index/sort` 1; `char`, `point`, `line` 1-2 each; `double` 0 |
| `aoc_str_array_append/prepend` (`:253-275`) | `void *(AocArrayPtr, char *str)` | **strdup**s the string (array owns the copy) | 3 (append) |
| `aoc_array_append/prepend` (`:327-374`) | `void *(AocArray *, void *value)` | memcpy of `element_size` bytes; `prepend` is O(n) memmove | 0 direct |
| `aoc_array_index` (`:376-388`) | `void *(AocArray *, size_t)` | interior pointer into the buffer (invalid after growth); `NULL` if out of range | 1 |
| `aoc_array_free` (`:390-415`) | `void (AocArray *, int free_segments)` | if `free_segments`, `free()`s every `char*`/`void*` element, then buffer + header | 4 |
| `aoc_array_sort` (`:159-163`) | `void (AocArrayPtr, AocCompareFunc)` | `qsort` over the raw buffer | via macros |
| `int32_compare/int64_compare/double_compare` (`:126-157`) | `int (const void *, const void *)` | comparators; `int32_compare` reads `int64_t` (`:127`) | `int64_compare` 1, others 0 |
| `aoc_array_contains/find` (`:24-124`) | `int (AocArrayPtr, void *value)` | linear scan; `find` returns index or -1 | `char_array_contains/find` 1 |
| `aoc_int32/64/uint32/uint64_array_set_index` (`:571-629`) | `AocArrayPtr (AocArrayPtr, size_t, T)` | unchecked write | `int32` 2 |
| `aoc_array_pop_index/remove_index` (`:475-541`) | `void *pop_index(...)`, `AocArrayPtr remove_index(...)` | memmove + shrink; `pop_index` returns an interior pointer that the following realloc may dangle (`:485,500`); `remove_index` frees `STR`/`PTR` elements | 1 / 2 |
| `aoc_array_copy/new_from_data/get_data/get_element_size/get_capacity/last/reverse/steal/print` (`:543-705`) | see header `.h:169-192` | shallow copy; `steal` hands the raw buffer to the caller; `reverse` allocates a new array | copy 2, last 1, reverse 1, others 0 |
| `aoc_double_array_mean/stddev` (`:646-671`) | `double (AocArrayPtr)` | statistics for `aoc_bench.c` | 0 |

### aoc_hash.h / aoc_hash.c – chained hash table (min 17 buckets, prime sizes, rehash at load 0.75)
`aoc_hash_light.h` is byte-identical (verified with `diff`; both 66 lines); `aoc_hash_light.c` is the same implementation minus
`get_keys/get_values/get_values_if`, is not part of `libaoc` (`C/lib/CMakeLists.txt:3-18`) and is compiled only into
`C/2020/aoc_2020_14.c` (`C/2020/CMakeLists.txt:14`).
| Item (aoc_hash.c line) | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `AocHashTable`, `AocHashTablePtr`, `AocHashEntry`, `AocHashIterator` (`.h:12-23`) | opaque; iterator snapshots `keys[]`/`values[]` (`:530-554`) | key type selected by `AocKeyType` = `AocType` | 8 / iterator 3 |
| `aoc_hash_table_create` (`:184-186`) | `AocHashTablePtr (AocKeyType)` | default hash/equality for `INT32/UINT32/INT64/UINT64/STR/PTR/POINT/CHAR` (`:113-180`) | 7 |
| `aoc_hash_table_create_custom` (`:108-182`) | `(uint32_t size, hash_function, free_func key_free, free_func value_free, AocKeyType)` | custom hash, optional free funcs | 4 |
| `aoc_hash_table_insert` (`:270-272`) | `bool (ht, const void *key, const void *obj)` | stores the **pointers** as given (`:241-242`) – caller must keep key/value alive; `false` if key exists | 4 |
| `aoc_hash_table_replace` (`:290-292`) | as above | upsert; frees old key/value if free funcs set (`:235-240`) | 2 |
| `aoc_hash_table_add` (`:458-460`) | `bool (ht, const void *key)` | set-style add; value is `&key`, a **stack address** (dangling) – only `contains`/`lookup != NULL` are meaningful | 5 |
| `aoc_hash_table_lookup` (`:347-351`) | `void *(ht, const void *key)` | value pointer or `NULL` | 6 |
| `aoc_hash_table_contains` (`:584-600`), `lookup_extended` (`.h:39`), `lookup_entry` | `bool` / `void **orig_key, **value` | membership | 3 / 0 / 0 |
| `aoc_hash_table_delete` (`:362-402`) | `void (ht, key)` | unlink + free entry (+key/value via free funcs); nothing returned | 0 |
| `aoc_hash_table_pop` (`:410-448`) | `void *(ht, key)` | unlinks and **returns the value** (ownership to caller), frees key | 0 |
| `aoc_hash_table_count/size` (`:450-456`) | `size_t (ht)` | entries / buckets | 2 / 0 |
| `aoc_hash_table_get_keys/get_values/get_values_if` (`:625-666`) | `AocArrayPtr (ht[, bool(cmp)(const void*)])` | `AOC_PTR` array of the **stored** pointers (not copies; created with `free_segments=1`) | values_if 1 |
| `aoc_hash_table_foreach/foreach_remove` (`:668-695`) | callbacks `(key, value, user_data)` / `bool` | iteration | 1 / 0 |
| `aoc_hash_table_iter_init/next/destroy` (`:530-582`) | `bool iter_next(AocHashIterator *, void **key, void **value)` | snapshot iterator | 3 |
| `aoc_hash_table_new_similar`, `set_key/value_free_function` (`:696-717`) | – | clone config / late free-func binding | 1 (set_*) |
| `aoc_hash_table_destroy` (`:188-211`) | `void (AocHashTablePtr *)` | frees entries (key/value via free funcs), buckets, table; sets `*ht = NULL` | 7 |
| hash functions (`:462-491`) | identity for 32-bit ints, 32^32 fold for 64-bit, djb2 for strings, xor-fold for points | | |

### aoc_sets.h / aoc_sets.c – set = hash table + type tag
| Item (aoc_sets.c line) | Signature | Notes / ownership | Use |
|---|---|---|---|
| `AocSet {AocHashTable *set; AocSetType settype}` (`.h:9-12`), `aoc_set_size` macro (`.h:14`) | | | 1 |
| `aoc_set_new` (`:11-20`) | `AocSet *(AocSetType)` | calloc'd wrapper + table | 1 |
| `aoc_set_new_with_data` (`:22-36`) | `(AocArrayPtr, AocSetType)` | keys are **interior pointers into the array** (`:31-32`) | 0 |
| `aoc_set_add` (`:139-141`), `aoc_set_in` (`:235-237`) | `int (AocSet *, const void *)`, `bool` | → `aoc_hash_table_add` / `_contains` | 1 / 1 |
| `aoc_set_intersect/difference/union` (`:38-63,112-137,143-171`) | `AocSet *(AocSet *, AocSet *)` | result is an `AOC_PTR` table of the *same* key pointers; the first table created in `aoc_set_new` is leaked (`:51,55`) | 0 |
| `aoc_set_get_values` (`:80-110`) | `AocArrayPtr (AocSet *)` | typed array of the key values (`INT32/INT64/UINT32/UINT64/CHAR`) | 0 |
| `aoc_set_free` (`:173-177`) | `void (AocSet *)` | destroys the table but **not** the `AocSet` struct | 1 |
| `set_print` (`:179-233`, not in header) | `void (AocSet *)` | debug print | 0 |

### aoc_stack.h / aoc_stack.c – `void*` stack
| Item | Signature | Notes | Use |
|---|---|---|---|
| `aoc_stack_new` (`:11-17`) | `AocStackPtr (void)` | `size` stays 0 | 1 |
| `aoc_stack_push` (`:19-35`) | `void (AocStackPtr, void *item)` | first push callocs 16 slots but never sets `size` (`:21`) → **overflows after 16 items** | 1 |
| `aoc_stack_pop/peek/free` (`:37-59`) | `void *(AocStackPtr)` / `void` | `free` leaves the struct allocated | 1 each |

### aoc_list.h / aoc_list.c – singly linked list (no free function)
| Item | Signature | Notes | Use |
|---|---|---|---|
| `aoc_slist_prepend` (`:21-28`) | `AocSList *(AocSList *, void *data)` | O(1), returns new head | 0 (only inside `get_input_list`) |
| `aoc_slist_append` (`:5-19`) | same | O(n) walk, **returns the last node instead of the head** (`:16`) | 0 |
| `aoc_slist_reverse` (`:30-41`) | `AocSList *(AocSList *)` | in place | 0 |

### aoc_string.h / aoc_string.c – "python-like" string helpers
| Item (aoc_string.c line) | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `aoc_str_split` (`.h:10-11`) → `str_split` (`:199-237`) | `char **str_split(const char *s, const char *delim, uint32_t max_tokens)` | NULL-terminated `char**`, each token `strndup`'d; free with `aoc_str_freev` | 10 / 2 |
| `aoc_str_freev` (`:239-246`) | `void (char **)` | frees every string + the vector | 11 |
| `str_trim` (`:52-74`) | `char *(char *s)` | trims in place, returns an **interior pointer** of `s` | 4 |
| `str_join` (`:76-100`) | `char *(const char *delim, char **list, size_t n)` | new string | 2 |
| `str_count` (`:102-118`) | `int (char *s, char needle, int start, int end)` | count occurrences | 1 |
| `substr` (`:120-143`) | `char *(char *s, unsigned start, unsigned end)` | new string `[start,end)`, `NULL` if invalid | 0 |
| `str_startswith/endswith` (`:145-166`) | `int (char *s, char *prefix)` | via `substr` | 1 / 0 |
| `strdup_printf/strdup_vprintf` (`:168-197`) | `char *(const char *fmt, ...)` | asprintf clone – the usual way to return a string result | 40 / 0 |
| `strconcat` (`:36-44`), `aoc_stpcpy` (`:262-268`) | `char *(const char *, const char *)` | new string / stpcpy port | 0 |

### aoc_io.h / aoc_io.c – input loading
| Item (aoc_io.c line) | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `get_input` (`:166-226`) | `AocArrayPtr (char *filename, int year, int day)` | `AOC_STR` array of trimmed lines (strings owned by array → free with `aoc_data_free`/`aoc_str_array_free`); auto-download on failure | via `get_data` 44 |
| `get_input_list` (`:80-118`) | `AocSList *(…)` | `aoc_slist_prepend(data, …)` result is discarded (`:111`) → returns `NULL` | 0 |
| `get_input_new` (`:120-164`) | `AocArrayPtr (…)` | like `get_input` without download; leaks the `FILE*` and may double-free `line` (`:154-157`) | 0 |
| `download_input` (`:13-78`) | `int (int year, int day)` | curl download into `$AOC_DATA_LOCATION/<y>/<dd>/input.txt` | 0 (called from `get_input`) |

### aoc_utils.h / aoc_utils.c – data record, CLI, points and lines
| Item (aoc_utils.c line) | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `get_data` (`:49-62`) | `AocData_t *get_data(int argc, char **argv, unsigned year, unsigned day, AocArrayPtr (*parse)(AocArrayPtr))` | `--test` → `test_input.txt`, else `argv[1]` or `input.txt` | 44 |
| `aoc_data_new_clean` (`:24-47`) | `AocData_t *(char *filename, int year, int day, AocArrayPtr (*clean)(AocArrayPtr))` | mallocs the record (`free_segments = 1`, `:32`), loads, applies parse fn | 0 direct |
| `aoc_data_new/get/length/has_data` (`.h:11-14`) | macros | `->data`, `->data->length` | 0 / 37 / 18 / 0 |
| `aoc_data_set_data` (`:16-22`), `aoc_data_free` (`:64-77`) | `AocData_t *(AocData_t *, AocArrayPtr)`, `void (AocData_t *)` | frees filename, array (+segments), user_data, record | 0 / 44 |
| `point_new` / `point_new_m` (`:292-299` / `:301-307`) | `Point point_new(int x, int y)`, `Point *point_new_m(int x, int y)` | value / **malloc'd** (for hash keys) | 0 / 5 |
| `point_manhattan_distance` (`:180-182`), `point_distance` (`:184-186`), `point_difference` (`:156-163`), `point_move` (`:173-178`), `point_print` (`:188-191`), `point_to_string` (`:193-196`) | `int (Point,Point)` / `void` / `char *(Point, char *, unsigned)` | | 1 / 0 / 0 / 1 / 0 / 0 |
| `point_hash` (`:205-214`), `point_equal` (`:216-221`) | `unsigned (const void *)`, `int (const void *, const void *)` | usable with `create_custom` | 1 (equal) |
| `line_new` (`:283-290`), `print_line` (`:139-154`), `line_print` (`:279-281`), `line_length` (`:362-364`), `line_array_print` (`:343-347`) | `Line (Point,Point)` … | | 0 / 0 / 0 / 2 / 0 |
| `is_horisontal/is_vertical/is_diagonal/is_parallel` (`:257-277`), `point_on_line` (`:349-360`), `line_intersection` (`:309-341`) | `bool (Line[, Line])`, `Point *(Line, Line, Point *out)` | `is_diagonal` uses integer division; intersection writes into caller's point | 2 / 1 / 1 / 0 / 0 / 1 |
| `int_array_max/min`, `min_non_zero` (`:103-137`), `max/min` (`:79-101`, not in header) | `int (int *, int)` | | 1 / 0 / 1 |
| `MIN/MAX/TRUE/FALSE` (`.h:50-80`), `basename_new`/`aoc_basename` (`.h:94-95`) | macros | `basename_new` returns an interior pointer | 4 / 3 / 7 / 7 / 0 |

### aoc_regex.h / aoc_regex.c – PCRE2 via the POSIX API (`regcomp/regexec`, needs `libpcre2-posix`)
| Item | Signature | Purpose / ownership | Use |
|---|---|---|---|
| `regex_error(errcode, regex)` (`.h:8-16`) | macro | prints `regerror` text and `exit(EXIT_FAILURE)` | 1 |
| `get_match_string` (`aoc_regex.c:9-16`) | `char *(regmatch_t *, const char *s)` | new string of **capture group 1** (`match_info[1]`) | 1 |
| `regex_match_count` (`:18-30`) | `uint32_t (regex_t *, const char *)` | non-overlapping matches | 0 |
| `regex_split` (`:46-95`) | `char **(const char *pattern, const char *s, unsigned n_splits)` | NULL-terminated, free with `aoc_str_freev`; growth path reallocs `split_len` **bytes instead of pointers** (`:71`) | 1 |

### aoc_alloc.h / aoc_alloc.c – optional allocation tracker (`-DMEMDEBUG`)
`malloc/calloc/realloc/free` are redefined to `aoc_*_internal` with optional function/file/line (`aoc_alloc.h:11-34`); the .c
interposes the libc symbols through `dlsym(RTLD_NEXT, …)` (`aoc_alloc.c:55-109`) and tracks live blocks in a pointer-keyed table.
`aoc_mem_gc()` (`:297-314`) prints remaining blocks and returns `EXIT_FAILURE`; `init_mem_table()` (`:55-72`). Use: `aoc_mem_gc` 43.

### aoc_timer.h / aoc_timer.c / aoc_bench.c / aoc_header – run-and-time wrappers
| Item (aoc_timer.c line) | Signature | Prints | Owns result | Use |
|---|---|---|---|---|
| `aoc_timer_new/start/stop/delete` (`:29-50`) | `AocTimer_t *(void)`, `void (AocTimer_t *)` | – | heap timer | 36 each |
| `aoc_timer_gen` (`:219-236`) | `void (char *title, AocTimer_t *, int border)` | `title … time (ns)` with `BORDER_TOP/BOTTOM` (`.h:9-12`) | – | 36 |
| `timer_func` (`:109-135`) | `void (int part, void *(func)(AocData_t *), AocData_t *, int show_res)` | `Part N answer: <str> <time>` | **frees** the returned `char*` (`:132-134`) | 43 |
| `timer_func_int` (`:137-160`) | `(int part, int (func)(AocData_t *), …)` | `Part N answer: <int> <time>` | – | 1 |
| `timer_func_new` (`:322-348`) | `(int part, int (func)(void *), void *input, int show_res)` | int result, `void *` payload | – | 26 |
| `timer_func_new_long` (`:191-216`), `timer_func_uint64` (`:238-264`, also stores via `uint64_t *out`) | `long`/`uint64_t` variants | | – | 0 / 6 |
| `timer_func_new_str` (`:162-188`), `timer_func_str_void` (`:266-292`) | string variants | | frees string | 2 / 1 |
| `timer_func_int_void` (`:294-320`) | `(int part, int (func)(void), int show_res)` | | – | 1 |
| `timer_void` (`:350-374`), `timer_return` (`:376-401`) | `void (void (func)(void *), void *, const char *msg)`, `void *…` | `msg <time>` | – | 6 / 1 |
| `timer_func_bench` (`aoc_bench.c:41-107`) | `(int part, void *(func)(AocData_t *), AocData_t *, int show_res, unsigned warmup, unsigned iterations)` | mean ± stddev | frees string | 1 |
| `aoc_header` (`aoc_header.h:4`, `aoc_header.c:3-7`) | `void (const int year, const int day)` | banner `Solution for Y, day D` | – | 72 |

### aoc_grid.h / aoc_grid.c (and the orphan aoc_grid_hash.c)
| Item (aoc_grid.c line) | Signature | Notes / ownership | Use |
|---|---|---|---|
| `AocGrid {void **grid; size_t rows, columns; int min/max_row, min/max_column}` (`.h:7-15`), `GridDimensions {rows, columns}` (`.h:17-20`) | | cells are `void*`; solutions store ints as `(void *)(int64_t)v` (`C/2022/aoc_2022_12.c:204`) | 2 |
| `aoc_grid_new` (`:11-25`) | `AocGrid *(GridDimensions *)` | calloc `rows*columns` | 2 |
| `aoc_grid_set/replace` (`:41-60`) | `bool (AocGrid *, int row, int col, void *)` | `set` updates min/max bounds but never grows the buffer; `set` returns "was occupied", `replace` inverts it (`:57`) | 2 / 0 |
| `aoc_grid_get` (`:62-65`), `aoc_grid_delete` (`:99-101`), `aoc_grid_elements` (`:89-97`) | `void *(…)`, `void`, `uint32_t` | no bounds check | 2 / 0 / 1 |
| `aoc_grid_row/column` (`:67-87`) | `AocArrayPtr (AocGrid *, int)` | `AOC_PTR` array aliasing the cells (`free_segments=1` by default → use `aoc_ptr_array_free`, not `_free_all`) | 0 |
| `aoc_grid_rotate_row/column` (`:103-130`) | `void (AocGrid *, int32_t, int32_t)` | column rotation leaks two buffers (`:128-129`) | 1 / 1 |
| `aoc_grid_free` (`:27-29`) | `void (AocGrid *)` | frees the cell buffer only, not the struct | 1 |
| `grid_hash_new/get` (`aoc_grid_hash.c:14-27`) | `GridH *`, `int (GridH *, Tuple *)` | unfinished n-dimensional hash grid; not in CMake, no header | 0 |

## 4. C++ library (`C++/include/*.hpp`, `C++/lib/*.cpp`) – header-only templates + two .cpp files

| Item (file:line) | Signature | Purpose | Use |
|---|---|---|---|
| `aoc::io::header` (`aoc_io.hpp:13-17`) | `inline void header(int year, int day)` | `std::format` banner | 42 |
| `aoc::io::get_input_list<T>` (`:57-84`) | `template<class T> std::vector<T> get_input_list(const std::string &fn, int year, int day)` | `$AOC_DATA_LOCATION/<y>/<dd>/fn` (else cwd-relative `fn`), one `T` per line (`T` = `std::string` → 35 files) | 35 |
| `get_input_list<int>` specialisation (`:86-109`) | explicit specialisation, `std::stoi` per line; `getenv` result not null-checked (`:95`) | | 1 |
| `aoc::io::get_input_groups<T>` (`:21-55`) | `std::vector<std::vector<T>>` | blocks separated by empty lines (also pushes a final block) | 2 |
| `aoc::io::get_input_bare` (`:19`, `aoc_io.cpp:7-15`) | `std::string (const std::string &)` | first line only | 0 |
| `aoc::io::get_input` (`aoc_io.cpp:17-27`, **not declared** in the header) | `std::vector<std::string> (const std::string &)` | cwd-relative lines | 0 |
| `aoc::timer` (`aoc_timer.hpp:38-45`) | `template<F, …Args> void timer(int part, F func, Args&&… args)` | runs `func(args…)`, prints `Part N answer: <result> <duration>` via `std::format` | 47 |
| `aoc::timer` (`:47-55`) / (`:57-66`) | `void timer(F, U data)` / `decltype(auto) timer(F, U, const std::string &&msg)` | `Time elapsed : …` / timed call returning the result | via same name |
| `aoc::convert_duration` (`:21-36`) | `std::string (chrono duration)` | picks s/ms/µs/ns | internal |
| `aoc::string::split` (`aoc_string.hpp:8`, `aoc_string.cpp:25-37`) | `std::vector<std::string> (const std::string &, char delim)` | trims tokens, **drops empty tokens** | 4 |
| `aoc::string::trim` (`aoc_string.cpp:9-23`) | `std::string (std::string &)` | in place ltrim/rtrim | 0 |
| `std::hash<std::pair<A,B>>` specialisation (`aoc_types.hpp:7-12`) | `size_t` = `first << 32 \| second` | makes `std::pair<int,int>` usable in `unordered_map/set` | 7 |
| `aoc::Grid<T>` (`aoc_types.hpp:17-44`) | sparse `unordered_map<pair<int,int>, T>` with 9 `deltas()` (8-neighbourhood + centre, `:24-26`), `insert`, `get_value` | | 1 |

Includes across the 47 solution files: `aoc_timer.hpp` 47, `aoc_io.hpp` 42, `aoc_string.hpp` 5, `aoc_types.hpp` 1. Standard library used
instead of helpers: `std::ranges`/`std::views` 33, `std::stoi` 15, `std::format` 10, `unordered_map` 10, `unordered_set` 7, `map` 5, `set` 4.

## 5. Rust helper crates

### 5.1 Crates and workspace layout
Four differently-shaped crates share the name `aoc_utils`: the root one (`Rust/aoc_utils`, edition 2021, **no dependencies**,
`Cargo.toml:11`), and year-local ones for 2016, 2018 and 2025 (all `[workspace.package]`-inheriting). Years 2015/2017/2021/2022/2023
depend on the root crate via `[workspace.dependencies]`; 2018 and 2025 list their own `aoc_utils` member; 2019 has no helper.
Day crates are `dayNN` lib+bin packages (`Rust/2025/day01/Cargo.toml:1-9`); extras pulled per day: `itertools` (6 days),
`thiserror` (3), `md5` (2015/day04, 2016/day05), `anyhow` (2018/day02, 2025/day12), `num` (2025/day09), `microlp` (2025/day10, LP solver).
2024 is one crate on `aoc-runner` 0.3 + `aoc-runner-derive` + `counter` + `regex`.

### 5.2 Root crate `Rust/aoc_utils` (`src/lib.rs:1-10` re-exports `AocResult, read_input, report, AocError, AocPartResult, AocReturn, Puzzle`)
| Item (file:line) | Signature | Purpose | Use (days) |
|---|---|---|---|
| `read_input` (`input.rs:5-20`) | `pub fn read_input(year: u32, day: u32, testcase: bool) -> String` | `$AOC_DATA_LOCATION/<year>/<dd>/{input,test_input}.txt`; **panics** if env unset or file missing | 31 (2015-2017, 2019, 2021, 2023 use this crate; 2016/2025 call their own `(day)` variant) |
| `report` (`output.rs:4-15`) | `pub fn report<T: Display, U: Display>(result: AocReturn<T, U>)` | prints `Part 1: <res> <Duration>` for both parts | 14 |
| `AocResult<T>` (`aoc_result.rs:4-34`) | `new(val)`, `Display`, `From<AocResult<u32\|i32\|usize>> for u32\|i32\|usize` | newtype around a part answer | 14 |
| `AocError` (`types.rs:4-27`) | `pub struct AocError { value: String }`, `new(&str)`, `Error`, `Display` | string error | 23 (imports) |
| `AocPartResult<T>` (`types.rs:43-46`) | `{ result: AocResult<T>, duration: Duration }` | timed part | 14 |
| `AocReturn<T,U>` (`types.rs:29-41`) | `{ part1: Result<AocPartResult<T>, AocError>, part2: … }`, `from_parts` | pair of parts | 14 |
| `Puzzle<T,U,V>` trait (`types.rs:48-53`) | `parse_input(&str) -> T`, `solve_part_1(&T) -> Result<AocPartResult<U>, AocError>`, `solve_part_2(&T) -> …`, `solve_all(self) -> AocReturn<U,V>` | the 2015 object-oriented pattern | 6 (2015 only; day01 declares a local copy) |
| macros `generate_day!`, `aoc_get_data!`, `aoc_get_bytes!` (`aoc_macro.rs`) | see 5.3 | | 1 / 19 / 1 |

### 5.3 `aoc_macro.rs` – precise description
All three are **declarative `macro_rules!` macros**, each defined twice under `#[cfg(windows)]` / `#[cfg(unix)]` and exported with
`#[macro_export]` (`aoc_macro.rs:2,18,41,66,89`). The crate is a normal library (`[dependencies]` is empty, no `syn`/`quote`), so
nothing here is a proc-macro. Usage is path-based: `use aoc_utils::aoc_get_data;` then `aoc_get_data!("2022", "01")`
(`Rust/2022/day01/src/main.rs:3,44`) or fully qualified `aoc_utils::aoc_get_data!("2021", "03")` (`Rust/2021/day03/src/main.rs:37`).
- `generate_day!()` (`:2-16`) – input: nothing. Expands to a private struct plus constructor that reads the **real** input at run time:
  ```rust
  struct Day { input: String }
  impl Day {
      fn new(year: u32, day: u32) -> Self {
          let input = aoc_utils::read_input(year, day, false);
          Self { input }
      }
  }
  ```
  Used once (`Rust/2015/day08/src/main.rs:4`, then `impl Puzzle<Vec<String>, u32, u32> for Day` at `:6` and `Day::new(2015, 8)` at `:60`).
- `aoc_get_data!(year, day)` / `aoc_get_data!(year, day, path)` (`:18-64`) – input: two or three token trees, each a literal such as
  `"2018"` / `"06"` (the first arm also works with bare integers because `$year:tt` accepts any token tree). Expands to a
  compile-time `include_str!` of the **real** input (the hand-written twin is visible in `Rust/2018/day03/src/main.rs:164-169`):
  ```rust
  // unix, 2-arg form (:43-53)
  include_str!(concat!(env!("AOC_DATA_LOCATION"), "/", $year, "/", $day, "/input.txt"))
  // unix, 3-arg form (:54-63)
  include_str!(concat!($path, "/", $year, "/", $day, "/input.txt"))
  // windows, 2-arg form (:21-29): hard-coded "/Local/msys64/home/yy11510/projects/adventofcode/data/"
  ```
  `env!` is evaluated by rustc at compile time, so the binary needs no file system at run time and `AOC_DATA_LOCATION` must be set
  when building. Type: `&'static str`. Used in 19 day-units (2017: 1, 2018: 5, 2021: 2, 2022: 10, 2023: 1).
- `aoc_get_bytes!(year, day[, path])` (`:66-112`) – same input syntax; the windows arm uses `include_bytes!` (`:70,79`) but the
  **unix arm is a copy-paste of `include_str!`** (`:93,103`), so on unix it yields `&str`, not `&[u8]`. Used once
  (`Rust/2015/day04/src/main.rs:61`, the MD5 puzzle).

### 5.4 Year-local `aoc_utils` crates
- `Rust/2016/aoc_utils/src/lib.rs:3-14` – `pub fn read_input(day: u32) -> Result<String, Box<dyn Error>>`: year hard-coded
  `"2016"` (`:7`), no test flag.
- `Rust/2018/aoc_utils/src/lib.rs:1-94` – only macros: `aoc_get_data!` (`#[macro_export]` on the windows arm `:1-2`, the unix arm
  `:25-47` has **no** `#[macro_export]`) and `aoc_get_bytes!` (`:49-94`, no `#[macro_export]` on either arm); windows path is
  `env!("USERPROFILE")/src/adventofcode/data` (`:5-13`). No `read_input`.
- `Rust/2025/aoc_utils/src/lib.rs` (deps `anyhow`, `num`, `thiserror`) – `NotImplementedError` unit error (`:7-16`),
  `pub fn read_input(day: u32) -> anyhow::Result<String>` with year `"2025"` (`:18-29`), and
  `pub struct Location<T: Integer> { pub x: T, pub y: T }` (`Hash + Eq + Copy`, `:31-35`) with
  `FromStr` for `"x,y"` (`:37-46`). Use: `NotImplementedError` 13 days (it is the error type of `Result<_, NotImplementedError>`
  in `part1.rs`/`part2.rs`, e.g. `Rust/2025/day01/src/part1.rs:5`), `Location` 1 day (`Rust/2025/day09/src/part1.rs:2,10`).

### 5.5 Day-module layout and tests (2016 and 2025 convention)
- `src/lib.rs`: `pub mod part1; pub mod part2;` plus the day's shared types and their `FromStr` impls
  (`Rust/2025/day01/src/lib.rs:1-21`: `enum Instruction { Left(i32), Right(i32) }`; `Rust/2016/day01/src/lib.rs:3-45` adds
  `enum Direction` and `struct Position { x, y }` with `manhattan_distance()` `:18-28`). Extra domain modules go here too
  (`Rust/2025/day08/src/lib.rs:1-8`: `connection`, `junctionbox`).
- `src/part1.rs` / `src/part2.rs`: `pub fn solve_part(input: &Parsed) -> Result<Answer, NotImplementedError>` + `#[cfg(test)] mod tests`
  with an inline example and `assert_eq!(super::solve_part(&input).unwrap(), 3)` (`Rust/2025/day01/src/part1.rs:5-37`).
- `src/main.rs` (bin): `read_input(day)` → parse (often inline, `x.lines().map(str::trim).collect()`, `main.rs:10`) → for each part
  `Instant::now()`, `match partN::solve_part(&data) { Ok(result) => println!("Part N: {result} - {duration:?}"), Err(e) => … }`
  (`Rust/2025/day01/src/main.rs:5-30`). The same `Instant`/`println!` block is hand-copied in 43 of 55 units; `report()` replaces it
  in 14 (2015). 2018 days keep everything in `lib.rs` (`parse_data` `:132`, `part1(&[LogEntry]) -> u32` `:166`, `part2` `:174`,
  `Rust/2018/day04/src/lib.rs`) and `main.rs` just times both (`Rust/2018/day04/src/main.rs:6-12`).
- Tests: inline (`#[cfg(test)]` in 61 files, 146 `#[test]`), example text as `const DATA: &str` (`Rust/2022/day01/src/main.rs:70-83`);
  only 2021/day03 and 2023/day01 read `test_input.txt` (`read_input(year, day, true)`, `Rust/2021/day03/src/main.rs:51`); no
  snapshot/`insta`. `cargo test -p dayNN` runs them.

### 5.6 2024: the `aoc-runner` experiment
`Rust/2024/src/lib.rs:1-6` declares `pub mod aoc_2024_0N;` and `aoc_runner_derive::aoc_lib! { year = 2024 }`; `src/main.rs:1` is
`aoc_runner_derive::aoc_main! { lib = aoc_2024 }`. Each day file uses the proc-macro attributes
`#[aoc_generator(day1)] pub fn parse_input(&str) -> (Vec<usize>, Vec<usize>)`, `#[aoc(day1, part1)] pub fn solve_part_1(&Parsed) -> usize`
(`Rust/2024/src/aoc_2024_01.rs:3-38`) with inline tests on a `const INPUT: &str` (`:43-67`). Run: `cd Rust/2024 && cargo run --release`
  (input loading and timing are delegated to the `aoc-runner` crate, which is not part of the repo). This is the only place real
  proc-macros appear, and they come from a crate, not from the author.

## 6. Cross-language comparison

| Concept (author's vocabulary) | C | C++ | Python | Rust |
|---|---|---|---|---|
| load lines by (year, day) + test switch | `get_data` 44 / `get_input`; direct env 28 | `aoc::io::get_input_list<T>` 35 | `Puzzle.get_input` 78, `get_input` 13 | `read_input` 31, `aoc_get_data!` 19, `include_str!` 1 |
| blocks separated by blank lines | – (no helper) | `get_input_groups<T>` 2 | `Puzzle.parse_input_groups` 6 | hand-rolled `split("\n\n")` |
| run both parts + timing | `timer_func*`/`timer_void`/`timer_return` 70 of 74 files, `aoc_timer_*` 36 | `aoc::timer` 47 | `@timer` 91 | hand-written `Instant` 43; `report` 14 |
| banner | `aoc_header` 72 | `aoc::io::header` 42 | runner header (`aocrunner.py:53-54`) | – |
| dynamic array | `aoc_<T>_array_*` macros (`int32` 9, `ptr` 11, `str` 44) | `std::vector` | `list` (`append` 50) | `Vec` (`push` 19) |
| string split (owned result) | `aoc_str_split` 10 + `aoc_str_freev` 11 | `aoc::string::split` 4 | `str.split` 44 | `str::split` 16 |
| formatted result string | `strdup_printf` 40 | `std::format` 10 | f-strings 15 | `format!`/`println!` |
| hash map / multiset | `aoc_hash_table_*` (create 7, lookup 6, add 5, destroy 7, insert 4, custom 4, iter 3, contains 3) | `unordered_map` 10, `std::hash<pair>` 7 | `dict` 15, `defaultdict` 4, `Counter` 8 | `HashMap` 11 |
| set | `aoc_hash_table_add` 5, `aoc_set_*` 1 | `unordered_set` 7 | `set` 19 | `HashSet` 10 |
| stack / deque / heap | `aoc_stack_*` 1 (defective) | – | `deque` 6 | `VecDeque` 6, `BinaryHeap` 1 |
| 2-D point / direction | `Point` 6, `point_new_m` 5, `point_manhattan_distance` 1, `Line`/`is_*` 2-3 | `std::pair` + `std::hash<pair>` 7, `aoc::Grid::deltas` | tuples + `Helpers.manhattan` 1, `sign` 1 | ad-hoc: `Position` (`Rust/2016/day01/src/lib.rs:18-28`), `Location` (`Rust/2025/day07/src/lib.rs:5-33`), crate `Location` 1 |
| grid | `aoc_grid_*` 2 (void* cells) | `aoc::Grid<T>` 1 | `common.Grid` 1 | **none** (HashMap/grid re-defined per day) |
| regex | `aoc_regex` 1 (PCRE2) | – | `re` 11 | `regex` 1 (2024) |
| parse numbers | `atoi` 22, `sscanf` 22 | `std::stoi` 15 | `int(` 62 | `.parse::<T>()` 34 |
| sort / max / min | `qsort` 4, `aoc_*_array_sort` ≤2 | `std::ranges`/`std::views` 33 | `sorted(` 13, `max(` 17 | `.sort` 6, `.max_by_key` 6 |
| benchmark | `timer_func_bench` 1 | Google Benchmark (orphan) | `Benchmark` (numpy) | criterion (orphan) |
| memory debugging | `aoc_alloc` MEMDEBUG, `aoc_mem_gc` 43 | – | – | – |
| scaffold | template + `aoc_generate_year` | template + `AOC_GENERATE_YEAR` | template + test template | none |

What the author re-implements across languages ("standard puzzle vocabulary"): *input-by-day with a test flag, a timed two-part
runner, line/block/number parsing, a typed growable array, string split/join/format, a hash map and set keyed by int/string/point,
2-D points with Manhattan distance and 8-neighbourhood, sort/max/min/sum, a stack/deque*.

**Missing in Rust relative to C/Python** (all evidenced above): no `Point`/`Grid` helpers (hence `Location`/`Grid` in
`Rust/2025/day07/src/lib.rs:5-80` and `Position` in `Rust/2016/day01/src/lib.rs:18-28` are redefined per day; the 2025 crate
`Location` is used once), no block splitter, no string helpers, no timing wrapper (43 hand-copied `Instant` blocks), no banner,
no `--test` convention (the `testcase` flag of `read_input(year, day, testcase)` exists only in the root crate, the 2016/2025 crates
dropped it, and just 2 units use it; everything else inlines the example), no set/counter helpers, no working benchmark, no scaffold,
and **three incompatible `read_input` signatures** (`(year, day, testcase) -> String` panicking vs `(day) -> Result<String>`).

## 7. DSL implications (prioritised; evidence = usage counts above / file:line)

1. **P0 – Day scaffold with input-by-day, test switch and timed parts.** Every unit (C 72, C++ 47, Py 91, Rs 55) loads
   `$AOC_DATA_LOCATION/<y>/<dd>/input.txt`, switches to `test_input.txt` on `--test`, runs two parts and prints
   `Part N answer: X  time`. The DSL should make this implicit: `day 2021, 1 { input = lines; part1 = …; part2 = …; test(input, 7, 5) }`,
   with `AOC_DATA_LOCATION` and `--test` handled by the generated `main` (C `get_data` `C/lib/aoc_utils.c:49-62`; Py
   `python/common/timer.py:22-33`; Rs `Rust/2025/day01/src/main.rs:11-26` hand-copied 43×).
2. **P0 – Input shapers.** `lines` (`aoc_str_array_index` 44, `.lines()` 40 Rs, `Puzzle.get_input` 78), `blocks` on blank lines
   (`parse_input_groups` 6, `get_input_groups` 2, `split("\n\n")` `Rust/2022/day01/src/main.rs:33`), `numbers per line`
   (`atoi` 22 / `sscanf` 22 C, `stoi` 15 C++, `int(` 62 Py, `.parse` 34 Rs; `Puzzle.parse_int_input` exists with 0 uses),
   `csv/tokens` (`strtok` 7, `aoc_str_split` 10, `split_whitespace` 13), `char grid` (grid types in 3 languages, direction/delta
   tables in 16 C files). Trim + drop trailing newline everywhere (`str_trim` 4, `.trim()` 21).
3. **P0 – 64-bit integer arithmetic and reductions.** `int64_t` 19 C, `i64/u64/usize` 37 Rs, `.sum` 24 Rs, `sum(` 37 Py, `max(` 17,
   `strdup_printf("%d")` 40. Provide `sum/product/max/min/count` over ranges with i64 default and no overflow surprises
   (`AocResult` newtype only exists to print, `aoc_result.rs:4-18`).
4. **P1 – Map/Set keyed by `int | str | (int,int)` with ergonomic upsert and iteration.** C's hash needs malloc'd keys and
   `(void*)(int64_t)v` values (`C/2021/aoc_2021_05.c:60-61`, `C/2016/aoc_2016_01.c:37-38`); Python uses `dict` 15 /
   `defaultdict` 4 / `Counter` 8 / `set` 19; Rust `HashMap` 11 / `HashSet` 10 / `entry` 5. DSL: `count[x] += 1`, `seen.add(p)`,
   `for (k, v) in m`, `m.get_or(k, default)`, `Counter`, `max_by_value`.
5. **P1 – 2-D points, directions, neighbourhoods, grids.** `Point` 6 + `point_new_m` 5 C, `Line`/`is_horisontal` 2, `aoc_grid_*` 2,
   `Helpers.manhattan` 1, `Grid` 1 Py, `aoc::Grid::deltas`/`std::hash<pair>` 7 C++, Rust re-definitions (`2025/day07/src/lib.rs:5-80`,
   `2016/day01/src/lib.rs:11-28`). DSL: `Point(x,y)` with `+ - *`, `manhattan`, `neighbours4/8`, `Dir {N,E,S,W}` with `turn(L/R)`,
   `Grid<char>` from lines (`rows()`, `cols()`, `get/set`, `in_bounds`, `find(c)`), sparse `dict<Point, T>` grids.
6. **P1 – Growables and sequences.** `aoc_int32_array_*` 9/8/8, `aoc_ptr_array_*` 11, `.append(` 50, `.push(` 19, `sorted(` 13,
   `zip(` 16, `enumerate(` 33, `.windows`/pairwise comparisons (`zip(data, data[1:])` `python/y2021/aoc_2021_01.py:10`).
   DSL: `Vec<T>`, `zip`, `enumerate`, `windows`, `sort_by(key)`, `rev`, `contains`, `index`, `count`.
7. **P2 – Deque / stack / priority queue.** `deque` 6 Py, `VecDeque` 6 Rs, `aoc_stack` 1 C (and broken, `aoc_stack.c:21-35`),
   `BinaryHeap` 1. DSL: `deque` with `push_front/pop_front`, `stack`, `heapq`-style `heappush/heappop` on `(cost, item)`.
8. **P2 – String utilities and regex.** `aoc_str_split` 10 / `str_split` 2 / `str_join` 2, `aoc::string::split` 4, `.join(` 25,
   `ord/chr` 5, `replace/startswith` 5, `re` 11 Py, `aoc_regex` 1 C, `regex` 1 Rs. DSL: `split/trim/join/replace/startswith/endswith`,
   `chars → ints`, `findall(pattern)` with capture groups.
9. **P2 – Memo tables and visited-state sets.** No `lru_cache`/`memo` anywhere (0 hits in all four languages); memoisation is a
   hand-rolled dict keyed by a tuple (`self.lookup[(stone, times)]`, `python/y2024/aoc_2024_11.py:24-34`) and "visited" is a
   `HashSet`/`aoc_hash_table_add` table (`Rust/2025/day07/src/part1.rs:12-19`, `C/2015/aoc_2015_03.c:23-28`). DSL: `memo(f)` /
   `cache[(a, b)]`, `Set<State>`, `iterate_until_repeat(state, step) -> (prefix, period)`.
10. **P2 – Combinatorics / number theory.** `itertools` 13 Py + 6 Rs days (`product` 3, `permutations` 2, `combinations` 1),
    `math.gcd/lcm` 5, `num::Integer` 1, `%`/`//` 14/9, `rem_euclid` 1, bit ops `&` 8 / `|` 17 / shifts 2. DSL: `product`,
    `permutations`, `combinations`, `gcd/lcm`, `modpow`, `popcount`, masks over small sets.
11. **P3 – Legacy C specifics worth dropping, not porting.** `aoc_slist` (0 uses, `append` returns wrong node), `aoc_set_*`
    (1 use, leaking), `aoc_grid` (void* cells), `aoc_hash_table_add` storing a stack address (`aoc_hash.c:458-460`),
    `AocData_t`/`timer_func` string-return protocol (`timer_func` frees the result, `aoc_timer.c:132-134`). The DSL target
    (Rust) gets ownership for free; only the *vocabulary* (split, map/set, point, grid, timer) should survive.
12. **P3 – Niche but recurring puzzle-specific machinery** that a DSL should leave to host code: Intcode VM (`C/2019/intcode/intcode.{c,h}`,
    used by `C/2019/aoc_2019_02.c` and `aoc_2019_05.c`; no Python/Rust counterpart), MD5 (`md5` crate, 2 days), linear programming
    (`microlp`, 1 day), hand-written grammars (`FromStr` impls in 14 Rs days, `enum` 17 / `match` 37).
