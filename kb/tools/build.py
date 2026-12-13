#!/usr/bin/env python3
"""Генератор производных файлов базы знаний.

Источник истины — aoc-lang/kb/tasks.json (одна запись на задачу). Скрипт проверяет теги по таксономии
и пересобирает: taxonomy.md, catalog.md, stats.md, tasks.csv и автосписки в algorithms.md.

Запуск:  python3 -I aoc-lang/kb/tools/build.py            # проверить + пересобрать
         python3 -I aoc-lang/kb/tools/build.py --fix      # заодно записать нормализованный tasks.json
"""
from __future__ import annotations

import argparse
import csv
import json
import re
import statistics
import sys
from collections import Counter, defaultdict
from pathlib import Path

# При запуске с -I Python исключает каталог самого скрипта из пути импорта.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from auto_markers import AUTO_LINE, CLOSE, marker_errors

KB = Path(__file__).resolve().parent.parent
COMMIT = "e4c1e40"  # коммит изученного репозитория, чтобы ссылки не «плыли»
BASE = f"https://github.com/happycoder74/adventofcode/blob/{COMMIT}"

LANGS = {"py": "Python", "rs": "Rust", "c": "C", "cpp": "C++", "php": "PHP"}

# id -> (название, в чём суть)
DOMAINS = {
    "math": ("Математика / теория чисел", "суммы и произведения, НОД/НОК, модулярная арифметика, цифры чисел, простые, большие числа"),
    "algebra": ("Алгебра / статистика", "системы уравнений, квадратные уравнения, полиномы и интерполяция, среднее/медиана, вероятность"),
    "combinatorics": ("Комбинаторика", "перестановки, размещения, подсчёт вариантов"),
    "geometry": ("Геометрия / координаты", "расстояния, площади, повороты, многоугольники, 3D/4D"),
    "strings": ("Строки / парсинг", "токенизация, regex, ручные парсеры, грамматики, выражения"),
    "graphs": ("Графы", "BFS/DFS, кратчайшие пути, DAG, топологическая сортировка, связность, потоки"),
    "dp": ("Динамическое программирование", "задача сводится к перекрывающимся подзадачам"),
    "search": ("Поиск / оптимизация", "перебор, бэктрекинг, отсечение, распространение ограничений, бинарный поиск по ответу"),
    "simulation": ("Симуляция / автоматы", "пошаговые процессы, конечные автоматы, клеточные автоматы, VM и интерпретаторы"),
    "data-structures": ("Структуры данных", "задача «на структуру»: связные списки, кучи, порядок обработки, нестандартные контейнеры"),
    "intervals": ("Интервалы", "отображение, слияние, вложенность и разбиение диапазонов"),
    "bits-encoding": ("Биты / кодирование", "битовые операции, хэши и контрольные суммы, системы счисления, XOR-шифры"),
    "logic": ("Логика / дедукция", "вывод по правилам, упорядочивание, формальные системы правил"),
    "games": ("Игры / теория игр", "игры двух игроков, выигрышные стратегии, настольные и карточные игры"),
}

# группы каталога алгоритмов; порядок внутри — как здесь
ALGO_GROUPS = [
    ("Парсинг и строки", [
        "parse_split", "parse_manual", "parse_regex", "parse_fixed_width", "parse_tokens",
        "char_arith", "string_ops", "anagram_grouping", "grammar_expansion",
    ]),
    ("Математика", [
        "math_formula", "math_number_theory", "math_median_stats", "math_bigint", "math_crt",
        "math_quadratic", "math_linear_system", "math_polynomial", "math_matrix", "math_probability",
    ]),
    ("Поиск и оптимизация", [
        "brute_force", "greedy", "sliding_window", "two_pointers", "binary_search", "backtracking",
        "constraint_propagation", "branch_and_bound", "game_search", "genetic_or_annealing",
    ]),
    ("Графы", [
        "graph_build", "bfs", "dfs", "flood_fill", "dijkstra", "a_star", "topological_sort",
        "union_find", "scc", "mst", "max_flow", "graph_contraction",
    ]),
    ("Динамическое программирование", ["dp_memo", "dp_table", "dp_bitmask", "dp_probability"]),
    ("Симуляция и автоматы", [
        "simulate_steps", "state_machine", "vm_interpreter", "cellular_automaton", "parallel_update",
        "fixed_point", "cycle_detection", "fast_forward", "game_sim",
    ]),
    ("Коллекции и последовательности", [
        "sort", "count_freq", "hash_set_lookup", "prefix_sum", "group_by", "zip_pairwise",
        "reduce_accumulate", "stack_cancel", "linked_list_sim", "heap_priority_queue", "interval_merge_split",
        "sparse_compression", "precompute_lookup", "symmetry_reduction", "permutation_enum",
    ]),
    ("Биты и кодирование", ["bit_ops", "bitmask_enum", "custom_hash", "encoding"]),
    ("Геометрия и сетки", [
        "grid_walk", "grid_traverse", "direction_vectors", "rotate_flip", "line_raycast",
        "line_drawing", "segment_intersection", "shoelace_area", "coordinate_transform", "manhattan_distance",
    ]),
    ("Прочее", ["recursion", "tree_traversal", "scoring_eval", "perf_tuning"]),
]

# id -> (название, когда применять)
ALGOS = {
    "parse_split": ("Разбиение строки", "поля разделены пробелом, запятой или другим разделителем"),
    "parse_manual": ("Ручной скан по индексам", "смешанный формат: ищем маркеры и режем подстроки"),
    "parse_regex": ("Регулярные выражения", "строка регулярно устроена, руками разбирать лень"),
    "parse_fixed_width": ("Позиционный парсинг", "значения стоят в фиксированных колонках"),
    "parse_tokens": ("Токены + грамматика", "выражения или вложенный синтаксис: рекурсивный спуск / Pratt"),
    "char_arith": ("Символ ↔ число через код", "'a'..'z' и '0'..'9' переводим вычитанием кода символа"),
    "string_ops": ("Строковые преобразования", "reverse, join, replace, срезы"),
    "anagram_grouping": ("Сигнатуры (анаграммы)", "группируем слова по отсортированным буквам"),
    "grammar_expansion": ("Переписывание по правилам", "система подстановок, раскрытие грамматики"),
    "math_formula": ("Готовая формула", "результат выражается замкнутой формулой"),
    "math_number_theory": ("Теория чисел", "НОД/НОК, остатки по модулю, делители, простые"),
    "math_median_stats": ("Статистика", "среднее, медиана, мода, перцентили"),
    "math_bigint": ("Большие числа", "результат не влезает в u64/i128"),
    "math_crt": ("КТО (китайская теорема об остатках)", "ответ определяется набором сравнений по модулю"),
    "math_quadratic": ("Квадратное уравнение", "параболическая зависимость: ищем максимум или корни"),
    "math_linear_system": ("Система линейных уравнений", "неизвестных мало, связи линейны"),
    "math_polynomial": ("Полиномы", "конечные разности, интерполяция Лагранжа"),
    "math_matrix": ("Матрицы", "умножение, определитель, быстрое возведение в степень"),
    "math_probability": ("Вероятность и дроби", "точные дроби, произведения вероятностей"),
    "brute_force": ("Полный перебор", "размер входа мал — перебираем всё"),
    "greedy": ("Жадный выбор", "локально лучший шаг даёт глобальный optimum; проверяется обменом"),
    "sliding_window": ("Скользящее окно", "свойство непрерывного отрезка"),
    "two_pointers": ("Два указателя", "данные отсортированы, сближаем края"),
    "binary_search": ("Бинарный поиск", "монотонный предикат: ищем границу"),
    "backtracking": ("Бэктрекинг", "строим решение по шагам с откатом"),
    "constraint_propagation": ("Распространение ограничений", "правила отсекают варианты, повторяем до неподвижной точки"),
    "branch_and_bound": ("Отсечение по границе", "перебор с отбрасыванием худших веток по оценке"),
    "game_search": ("Поиск по дереву игры", "минимакс с мемоизацией"),
    "genetic_or_annealing": ("Метаэвристики", "точный перебор невозможен, нужен приближённый поиск"),
    "graph_build": ("Построение графа", "из входа собираем список смежности"),
    "bfs": ("BFS", "минимальное число шагов при единичных весах"),
    "dfs": ("DFS", "обход, связность, порядок обработки, перебор путей"),
    "flood_fill": ("Заливка", "области на сетке: компоненты связности клеток"),
    "dijkstra": ("Дейкстра", "кратчайший путь с неотрицательными весами"),
    "a_star": ("A*", "как Дейкстра, но с эвристикой к цели"),
    "topological_sort": ("Топологическая сортировка", "зависимости без циклов: порядок обработки"),
    "union_find": ("DSU (union-find)", "компоненты связности при последовательном объединении"),
    "scc": ("Компоненты сильной связности", "ориентированный граф с циклами"),
    "mst": ("Минимальное остовное дерево", "соединить всё минимальным весом рёбер"),
    "max_flow": ("Максимальный поток", "пропускные способности рёбер"),
    "graph_contraction": ("Сжатие графа", "вершин много, важных мало: склеить цепочки, оставить развилки"),
    "dp_memo": ("ДП сверху (мемоизация)", "подзадачи повторяются — кэшируем по состоянию"),
    "dp_table": ("ДП снизу (таблица)", "состояние — индексы, заполняем таблицу по порядку"),
    "dp_bitmask": ("ДП по битовой маске", "состояние включает подмножество элементов"),
    "dp_probability": ("ДП по вероятностям", "распределение вероятностей по состояниям"),
    "simulate_steps": ("Пошаговая симуляция", "повторяем шаги до условия"),
    "state_machine": ("Конечный автомат", "поведение описывается состояниями и переходами"),
    "vm_interpreter": ("Интерпретатор / VM", "на входе программа для выдуманной машины"),
    "cellular_automaton": ("Клеточный автомат", "новое состояние клетки зависит от соседей"),
    "parallel_update": ("Параллельное обновление", "всё меняется одновременно по старому состоянию"),
    "fixed_point": ("Итерация до неизменности", "повторяем, пока состояние не перестанет меняться"),
    "cycle_detection": ("Поиск цикла", "состояние повторяется — ищем период"),
    "fast_forward": ("Быстрый переход к огромному n", "период или формула вместо n шагов"),
    "game_sim": ("Симуляция игры", "раунды и ходы по правилам"),
    "sort": ("Сортировка", "порядок элементов — ключ к ответу"),
    "count_freq": ("Подсчёт частот", "сколько раз встречается каждый элемент"),
    "hash_set_lookup": ("Множество", "проверка «уже видели», дедупликация"),
    "prefix_sum": ("Префиксные суммы", "много запросов суммы на отрезке"),
    "group_by": ("Группировка", "собираем элементы по ключу"),
    "zip_pairwise": ("Соседние элементы", "сравнение пар и окон: zip, windows"),
    "reduce_accumulate": ("Свёртка", "одним проходом агрегируем: sum, product, max"),
    "stack_cancel": ("Стек: отмена встречных пар", "соседние противоположности взаимно уничтожаются: скобки, Aa, реагенты"),
    "linked_list_sim": ("Связный список / дек", "массовые вставки и удаления в середине"),
    "heap_priority_queue": ("Куча (priority queue)", "нужен минимум/максимум при постоянных изменениях"),
    "interval_merge_split": ("Слияние / разбиение интервалов", "диапазоны пересекаются, их надо резать"),
    "sparse_compression": ("Сжатое представление", "храним диапазоны или компоненты вместо отдельных клеток"),
    "precompute_lookup": ("Предвычисления", "таблица или кэш вместо повторного счёта"),
    "symmetry_reduction": ("Симметрия", "считаем меньшую часть, остальное — отражением"),
    "permutation_enum": ("Перечисление перестановок", "порядок элементов влияет на результат"),
    "bit_ops": ("Битовые операции", "маска, флаги, XOR, сдвиги"),
    "bitmask_enum": ("Перебор масок", "подмножества не более чем ~20 элементов"),
    "custom_hash": ("Свой хэш", "нужно реализовать выдуманную хэш-функцию"),
    "encoding": ("Кодирование", "перевод между системами счисления, RLE, XOR-шифр"),
    "grid_walk": ("Ходьба по сетке", "перемещение с направлениями и поворотами"),
    "grid_traverse": ("Обход сетки", "посещаем все клетки по строкам и столбцам"),
    "direction_vectors": ("Векторы направлений", "соседи клетки: 4- или 8-связность"),
    "rotate_flip": ("Поворот / отражение", "ориентация матрицы"),
    "line_raycast": ("Луч по направлению", "идём от клетки до края или препятствия"),
    "line_drawing": ("Рисование линии на сетке", "прямые линии по координатам"),
    "segment_intersection": ("Пересечение отрезков", "ломаные пути: где пересекаются и где ближе всего"),
    "shoelace_area": ("Площадь многоугольника", "замкнутый контур: формула шнурования, теорема Пика"),
    "coordinate_transform": ("Преобразование координат", "шестиугольники, диагонали, 3D/4D, повороты на 90°"),
    "manhattan_distance": ("Манхэттенское расстояние", "|dx| + |dy|"),
    "recursion": ("Рекурсия / «разделяй и властвуй»", "структура естественно рекурсивна"),
    "tree_traversal": ("Обход дерева", "данные образуют дерево или вложенную структуру"),
    "scoring_eval": ("Подсчёт стоимости / силы", "оценка позиции, руки, слова"),
    "perf_tuning": ("Ручная оптимизация", "производительность — часть задачи"),
}

# синонимы, которые могли появиться при разборе; неизвестные теги скрипт печатает в stderr
ALIASES = {
    "cellular": "cellular_automaton", "cellular_automata": "cellular_automaton",
    "count_freq_map": "count_freq", "frequency_counting": "count_freq", "counter": "count_freq",
    "group_by_key": "group_by", "grouping": "group_by",
    "linked_list": "linked_list_sim", "deque_ops": "linked_list_sim",
    "sparse_set_compression": "sparse_compression", "sparse_representation": "sparse_compression",
    "memoization": "dp_memo", "memo": "dp_memo", "dp": "dp_memo",
    "bfs_grid": "bfs", "dfs_recursive": "dfs", "floodfill": "flood_fill", "shortest_path": "bfs",
    "gcd_lcm": "math_number_theory", "gcd": "math_number_theory", "lcm": "math_number_theory",
    "modular_arithmetic": "math_number_theory",
    "bigint": "math_bigint", "big_int": "math_bigint",
    "permutations": "permutation_enum", "permutation": "permutation_enum",
    "bitmask": "bitmask_enum", "bitmask_subsets": "bitmask_enum", "bitmask_state": "dp_bitmask",
    "binary_search_answer": "binary_search", "binary_search_on_answer": "binary_search",
    "line_of_sight": "line_raycast", "ray_casting": "line_raycast",
    "matrix_rotation": "rotate_flip", "rotate": "rotate_flip", "transpose": "rotate_flip",
    "char_to_int": "char_arith", "ascii_math": "char_arith",
    "regex": "parse_regex", "recursive_descent": "parse_tokens", "pratt_parser": "parse_tokens",
    "expression_parser": "parse_tokens",
    "simulation": "simulate_steps", "step_simulation": "simulate_steps", "simulate": "simulate_steps",
    "fsm": "state_machine", "vm": "vm_interpreter", "intcode": "vm_interpreter",
    "cycle_find": "cycle_detection", "period_detection": "cycle_detection",
    "nested_loops": "brute_force", "nested_loop": "brute_force", "exhaustive_search": "brute_force",
    "scan": "reduce_accumulate", "accumulate": "reduce_accumulate", "reduce": "reduce_accumulate",
    "fold": "reduce_accumulate", "windows": "zip_pairwise", "pairwise": "zip_pairwise",
    "matrix_ops": "math_matrix", "matrix_exponentiation": "math_matrix",
    "triangular_numbers": "math_formula", "closed_form": "math_formula",
    "arithmetic_series": "math_formula",
    "median": "math_median_stats", "mean": "math_median_stats", "statistics": "math_median_stats",
    "linear_algebra": "math_linear_system", "gaussian_elimination": "math_linear_system",
    "lagrange_interpolation": "math_polynomial", "finite_differences": "math_polynomial",
    "grid": "grid_traverse", "grid_scan": "grid_traverse",
    "neighbours": "direction_vectors", "neighbors": "direction_vectors", "directions": "direction_vectors",
    "manhattan": "manhattan_distance", "hex_grid": "coordinate_transform",
    "iterate_until_stable": "fixed_point", "parallel_sim": "parallel_update",
    "set_membership": "hash_set_lookup", "dedup": "hash_set_lookup", "hash_set": "hash_set_lookup",
    "sorting": "sort", "frequency": "count_freq", "prefix_sums": "prefix_sum",
    "priority_queue": "heap_priority_queue", "heap": "heap_priority_queue",
    "intervals": "interval_merge_split", "range_splitting": "interval_merge_split",
    "cache": "precompute_lookup", "lookup_table": "precompute_lookup", "precompute": "precompute_lookup",
    "symmetry": "symmetry_reduction",
    "xor": "bit_ops", "bitmask_flags": "bit_ops", "bitwise": "bit_ops", "bit_operations": "bit_ops",
    "md5": "custom_hash", "knot_hash": "custom_hash", "hashing": "custom_hash",
    "base_conversion": "encoding", "rle": "encoding", "xor_cipher": "encoding",
    "score": "scoring_eval", "scoring": "scoring_eval", "evaluate": "scoring_eval",
    "divide_and_conquer": "recursion", "recursive": "recursion",
    "tree": "tree_traversal", "expression_tree": "tree_traversal",
    "optimization": "perf_tuning", "performance": "perf_tuning", "perf": "perf_tuning", "bench": "perf_tuning",
    # теги, которые агенты ввели с префиксом x_ во время разбора
    "x_greedy": "greedy",
    "x_stack_cancellation": "stack_cancel",
    "x_segment_intersection": "segment_intersection",
    "x_graph_contraction": "graph_contraction",
}

DS = {
    "array": "массив",
    "list": "динамический список (Vec / list)",
    "matrix_2d": "2D-сетка (матрица)",
    "matrix_nd": "3D/4D-матрица",
    "hash_map": "хэш-таблица (словарь)",
    "hash_set": "хэш-множество",
    "sorted_map": "BTreeMap / отсортированный словарь",
    "index_map": "прямая адресация (массив, индексируемый значением)",
    "heap": "куча",
    "deque": "дек (VecDeque / deque)",
    "linked_list": "связный список",
    "stack": "стек",
    "queue": "очередь",
    "bitset": "битовое множество, компактные биты",
    "string_keys": "строки как ключи множества или словаря",
    "tuple": "кортежи (в том числе координаты)",
    "struct": "записи (struct / class)",
    "enum": "тегированное объединение (enum)",
    "interval_list": "список интервалов",
    "point_set": "множество координат",
    "aoc_lib": "типы библиотеки автора (aoc_array, aoc_hash, …)",
}
DS_ALIASES = {
    "list_of_lists": "list", "tuple_list": "tuple", "slices": "list", "string": "string_keys",
    "vec": "list", "hashmap": "hash_map", "hashset": "hash_set", "btreemap": "sorted_map",
    "set": "hash_set", "map": "hash_map", "dict": "hash_map", "class": "struct", "record": "struct",
    "binary_heap": "heap", "priority_queue": "heap", "vecdeque": "deque",
    "2d_array": "matrix_2d", "grid": "matrix_2d", "3d_array": "matrix_nd", "4d_array": "matrix_nd",
}

INPUTS = {
    "lines": "список строк",
    "numbers_list": "список чисел (по одному в строке)",
    "csv_numbers": "числа через запятую в одной строке",
    "blocks": "абзацы, разделённые пустой строкой",
    "grid_chars": "сетка символов",
    "grid_digits": "сетка цифр",
    "tokens": "слова или числа через пробел в каждой строке",
    "pairs": "записи вида «A-B» или «key: value»",
    "nested_brackets": "вложенные скобки / списки",
    "fixed_width": "фиксированные колонки",
    "instructions": "команды / опкоды",
    "multi_section": "несколько секций разного формата",
}
INPUT_ALIASES = {
    "list_of_numbers": "numbers_list", "number_list": "numbers_list", "numbers": "numbers_list",
    "words": "lines", "grid": "grid_chars", "char_grid": "grid_chars",
}

TWIST = {
    "same_algo": "тот же алгоритм, мелкое изменение",
    "stateful": "тот же алгоритм, другое начальное состояние",
    "scale_up": "та же идея, но нужен рост масштаба",
    "cycle": "нужен поиск цикла или скачок к огромному n",
    "new_algo": "нужен другой алгоритм или озарение",
    "inverse": "обратная задача",
}

# насколько оптимально решение АВТОРА
OPTIMAL = {
    "yes": "оптимально",
    "fine": "работает, но есть проще или быстрее (без практической разницы)",
    "suboptimal": "заметно медленнее нужного",
    "overkill": "сложнее, чем требует задача",
    "n/a": "тривиальная задача, оптимизировать нечего",
}
OPTIMAL_SHORT = {"yes": "да", "fine": "ок", "suboptimal": "нет", "overkill": "изб.", "n/a": "—"}

AUTO = re.compile(r"(<!-- AUTO:(\w+):([\w:-]+) -->[ \t]*\n)(.*?)(<!-- /AUTO -->)", re.S)
ITEM = r"\s*(pub(\(\w+\))? )?(fn|const|static|struct|enum|impl|type) {name}\b"  # шаблон строки, компилируется с именем


def cell(text: str) -> str:
    """Безопасный текст для ячейки markdown-таблицы."""
    return " ".join(str(text).split()).replace("|", "\\|")


def short(text: str, limit: int = 110) -> str:
    text = " ".join(str(text).split())
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "…"


def norm(tag: str, table: dict, aliases: dict, where: str, errors: list[str]) -> str:
    tag = str(tag).strip()
    tag = aliases.get(tag, tag)
    if tag not in table:
        errors.append(f"{where}: неизвестный тег {tag!r}")
    return tag


def norm_list(values, table, aliases, where, errors) -> list[str]:
    out: list[str] = []
    for value in values or []:
        tag = norm(value, table, aliases, where, errors)
        if tag not in out:
            out.append(tag)
    return out


def load_tasks(fix: bool, errors: list[str], repo: Path | None) -> list[dict]:
    path = KB / "tasks.json"
    tasks = json.loads(path.read_text(encoding="utf-8"))
    seen: set[tuple[int, int]] = set()
    for t in tasks:
        where = f"{t.get('year')}/{t.get('day')}"
        t["year"], t["day"] = int(t["year"]), int(t["day"])
        if (t["year"], t["day"]) in seen:
            errors.append(f"{where}: дубликат записи")
        seen.add((t["year"], t["day"]))
        t["title"] = str(t.get("title") or "")
        t["domain"] = norm(t.get("domain"), DOMAINS, {}, where, errors)
        t["domain_secondary"] = norm_list(t.get("domain_secondary"), DOMAINS, {}, where, errors)
        t["input"] = norm(t.get("input"), INPUTS, INPUT_ALIASES, where, errors)
        t["algos"] = norm_list(t.get("algos"), ALGOS, ALIASES, where, errors)
        t["ds"] = norm_list(t.get("ds"), DS, DS_ALIASES, where, errors)
        t["twist"] = norm(t.get("twist"), TWIST, {}, where, errors)
        # поля optimal/better появляются вторым проходом; пока их нет, считаем «не оценено»
        t["optimal"] = norm(t.get("optimal") or "", OPTIMAL, {}, where, errors) if t.get("optimal") else ""
        t["better"] = str(t.get("better") or "").strip()
        for key in ("p1", "p2", "insight", "lang_diff", "complexity"):
            t[key] = str(t.get(key) or "").strip()
        t["hard"] = int(t.get("hard") or 0)
        t["perf"] = bool(t.get("perf"))
        raw_langs = t.get("langs") or {}
        t["langs"] = {}
        t["lang_paths"] = {}
        for lang, rel in raw_langs.items():
            if lang not in LANGS:
                continue
            # в некоторых языках решение из нескольких файлов: они перечислены через запятую
            paths = [p.strip() for p in str(rel).split(",") if p.strip()]
            if paths:
                t["langs"][lang] = ", ".join(paths)
                t["lang_paths"][lang] = paths
        t["loc"] = {k: int(v) for k, v in (t.get("loc") or {}).items() if k in LANGS}
        if not t["langs"]:
            errors.append(f"{where}: нет ни одного файла решения")
        if repo is not None:
            for lang, paths in t["lang_paths"].items():
                for rel in paths:
                    if not (repo / rel).exists():
                        errors.append(f"{where}: нет файла {rel} ({lang})")
    tasks.sort(key=lambda t: (t["year"], t["day"]))
    if fix:
        clean = [{k: v for k, v in t.items() if k != "lang_paths"} for t in tasks]
        path.write_text(json.dumps(clean, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return tasks


def src(t: dict, lang: str) -> str:
    return f"[{lang}]({BASE}/{t['lang_paths'][lang][0]})"


def code_cell(t: dict) -> str:
    return " ".join(src(t, lang) for lang in LANGS if lang in t["langs"])


def algo_names(t: dict, limit: int = 4) -> str:
    names = [ALGOS[a][0] for a in t["algos"] if a in ALGOS]
    more = len(names) - limit
    return ", ".join(names[:limit] + ([f"+{more}"] if more > 0 else []))


def year_rows(tasks: list[dict]) -> list[tuple[int, list[dict]]]:
    by_year: dict[int, list[dict]] = defaultdict(list)
    for t in tasks:
        by_year[t["year"]].append(t)
    return sorted(by_year.items())


# --------------------------------------------------------------------------- taxonomy.md

def write_taxonomy(tasks: list[dict]) -> None:
    primary = Counter(t["domain"] for t in tasks)
    secondary = Counter(d for t in tasks for d in t["domain_secondary"])
    out = [
        "# Таксономия",
        "",
        "Сгенерировано `tools/build.py`; не править руками. Словарь тегов `tasks.json` с частотами по каталогу.",
        "",
        "## Области знаний (`domain`, `domain_secondary`)",
        "",
        "| id | Область | Что входит | Основная | +Вторичная |",
        "|---|---|---|---|---|",
    ]
    for d, (name, desc) in sorted(DOMAINS.items(), key=lambda kv: -primary[kv[0]]):
        out.append(f"| `{d}` | {name} | {desc} | {primary[d]} | +{secondary[d]} |")

    def algo_table(ids: list[str]) -> list[str]:
        rows = ["| id | Приём | Когда применять | Задач |", "|---|---|---|---|"]
        for a in sorted(ids, key=lambda x: (-algo_count[x], x)):
            label, when = ALGOS.get(a, (a, "тег вне словаря — добавьте в ALGO_GROUPS/ALGOS или синоним в ALIASES"))
            link = f"[`{a}`](algorithms.md#alg-{a})" if a in ALGOS else f"`{a}`"
            rows.append(f"| {link} | {label} | {when} | {algo_count[a]} |")
        return rows

    algo_count = Counter(a for t in tasks for a in t["algos"])
    known = {a for _, ids in ALGO_GROUPS for a in ids}
    missing = set(ALGOS) - known
    if missing:
        raise SystemExit(f"ALGO_GROUPS не покрывает теги: {sorted(missing)}")
    out += ["", "## Алгоритмы и приёмы (`algos`)", ""]
    for title, ids in ALGO_GROUPS:
        out += [f"### {title}", ""] + algo_table(ids) + [""]
    custom = sorted(set(algo_count) - set(ALGOS))
    if custom:
        out += ["### Вне словаря (теги `x_*`)", "", *algo_table(custom), ""]

    ds_count = Counter(d for t in tasks for d in t["ds"])
    out += ["## Структуры данных (`ds`)", "", "| id | Что это | Задач |", "|---|---|---|"]
    for d, name in sorted(DS.items(), key=lambda kv: -ds_count[kv[0]]):
        out.append(f"| `{d}` | {name} | {ds_count[d]} |")
    for d in sorted(set(ds_count) - set(DS)):
        out.append(f"| `{d}` | — | {ds_count[d]} |")

    in_count = Counter(t["input"] for t in tasks)
    out += ["", "## Формат ввода (`input`)", "", "| id | Формат | Задач |", "|---|---|---|"]
    for i, name in sorted(INPUTS.items(), key=lambda kv: -in_count[kv[0]]):
        out.append(f"| `{i}` | {name} | {in_count[i]} |")
    for i in sorted(set(in_count) - set(INPUTS)):
        out.append(f"| `{i}` | — | {in_count[i]} |")

    tw_count = Counter(t["twist"] for t in tasks)
    out += ["", "## Твист второй части (`twist`)", "", "| id | Что меняется во второй части | Задач |", "|---|---|---|"]
    for w, name in sorted(TWIST.items(), key=lambda kv: -tw_count[kv[0]]):
        out.append(f"| `{w}` | {name} | {tw_count[w]} |")

    opt_count = Counter(t["optimal"] for t in tasks)
    out += ["", "## Оптимальность решения автора (`optimal`)", "", "| id | Оценка | Задач |", "|---|---|---|"]
    for o, name in OPTIMAL.items():
        out.append(f"| `{o}` | {name} | {opt_count[o]} |")
    if opt_count[""]:
        out.append(f"| `` | не оценено | {opt_count['']} |")
    out += ["", f"Всего задач в каталоге: **{len(tasks)}**.", ""]
    (KB / "taxonomy.md").write_text("\n".join(out), encoding="utf-8")


# --------------------------------------------------------------------------- catalog.md

def write_catalog(tasks: list[dict]) -> None:
    out = [
        "# Каталог задач",
        "",
        "Сгенерировано `tools/build.py` из `tasks.json`; не править руками.",
        f"Номер дня — ссылка на условие; `[py] [rs] [c] [cpp]` — на решение автора (коммит `{COMMIT}`).",
        "`Сл.` — субъективная сложность 1–5, `Твист` — что меняется во второй части,",
        "`Опт.` — оптимально ли решение автора (да / ок / нет / изб. = избыточно).",
        "",
    ]
    twist_short = {
        "same_algo": "тот же", "stateful": "др. старт", "scale_up": "масштаб",
        "cycle": "цикл", "new_algo": "др. алгоритм", "inverse": "обратная",
    }
    for year, ts in year_rows(tasks):
        out += [f"## {year} — задач: {len(ts)}", "",
                "| День | Задача | Область | Алгоритмы | Твист | Сл. | Опт. | Код |",
                "|---|---|---|---|---|---|---|---|"]
        for t in ts:
            title = cell(t["title"]) or "—"
            link = f"[{t['day']}](https://adventofcode.com/{year}/day/{t['day']})"
            out.append(
                f"| {link} | {title} | {DOMAINS.get(t['domain'], (t['domain'],))[0]} | {cell(algo_names(t))} | "
                f"{twist_short.get(t['twist'], t['twist'])} | {t['hard'] or '—'} | "
                f"{OPTIMAL_SHORT.get(t['optimal'], '?')} | {code_cell(t)} |"
            )
        out += ["", "### Подробности", ""]
        for t in ts:
            name = f"**{year}/{t['day']:02d} {t['title']}**" if t["title"] else f"**{year}/{t['day']:02d}**"
            bits = [f"P1: {t['p1']}", f"P2: {t['p2']}"]
            if t["insight"]:
                bits.append(f"озарение: {t['insight']}")
            if t["complexity"]:
                bits.append(f"сложность {t['complexity']}")
            if t["lang_diff"]:
                bits.append(f"по языкам: {t['lang_diff']}")
            if t["better"]:
                bits.append(f"лучше: {t['better']}")
            out.append(f"- {name} — " + "; ".join(bits))
        out.append("")
    (KB / "catalog.md").write_text("\n".join(out), encoding="utf-8")


# --------------------------------------------------------------------------- stats.md

def write_stats(tasks: list[dict]) -> None:
    years = sorted({t["year"] for t in tasks})
    n = len(tasks)
    out = [
        "# Статистика",
        "",
        "Сгенерировано `tools/build.py`; не править руками. Считается по уникальным задачам (год, день),",
        "решение на другом языке ту же задачу второй раз не считает.",
        "",
        "## Объём",
        "",
        "| Год | Задач | Python | Rust | C | C++ | PHP |",
        "|---|---|---|---|---|---|---|",
    ]
    for year, ts in year_rows(tasks):
        counts = Counter(lang for t in ts for lang in t["langs"])
        cells = " | ".join(str(counts[lang]) for lang in LANGS)
        out.append(f"| {year} | {len(ts)} | {cells} |")
    counts = Counter(lang for t in tasks for lang in t["langs"])
    out.append(f"| **всего** | **{n}** | " + " | ".join(f"**{counts[l]}**" for l in LANGS) + " |")

    out += ["", "## Языки: сколько кода на одну задачу", "",
            "| Язык | Задач | Всего строк | Медиана строк/задачу |", "|---|---|---|---|"]
    locs: dict[str, list[int]] = defaultdict(list)
    for t in tasks:
        for lang, lines in t["loc"].items():
            if lines > 0:
                locs[lang].append(lines)
    for lang in LANGS:
        if locs[lang]:
            out.append(f"| {LANGS[lang]} | {len(locs[lang])} | {sum(locs[lang])} | {statistics.median(locs[lang]):.0f} |")

    out += ["", "Отношение строк на задачах, решённых обоими языками (медиана отношения):", ""]
    for a, b in (("py", "rs"), ("c", "rs"), ("cpp", "rs"), ("c", "py")):
        ratios = [t["loc"][a] / t["loc"][b] for t in tasks if t["loc"].get(a, 0) and t["loc"].get(b, 0)]
        if ratios:
            out.append(f"- {LANGS[a]} / {LANGS[b]}: ×{statistics.median(ratios):.2f} (задач: {len(ratios)})")

    primary = Counter(t["domain"] for t in tasks)
    secondary = Counter(d for t in tasks for d in t["domain_secondary"])
    out += ["", "## Области знаний", "",
            "| Область | Основная | Доля | +Вторичная | Итого упоминаний | Средняя сложность |",
            "|---|---|---|---|---|---|"]
    for d, (name, _) in sorted(DOMAINS.items(), key=lambda kv: -primary[kv[0]]):
        hard = [t["hard"] for t in tasks if t["domain"] == d and t["hard"]]
        avg = f"{statistics.mean(hard):.1f}" if hard else "—"
        out.append(f"| {name} | {primary[d]} | {100 * primary[d] / n:.0f}% | {secondary[d]} | {primary[d] + secondary[d]} | {avg} |")

    out += ["", "### Область × год (основная область)", "",
            "| Область | " + " | ".join(str(y) for y in years) + " |",
            "|---|" + "---|" * len(years)]
    for d, (name, _) in sorted(DOMAINS.items(), key=lambda kv: -primary[kv[0]]):
        row = [sum(1 for t in tasks if t["domain"] == d and t["year"] == y) for y in years]
        out.append(f"| {name} | " + " | ".join(str(c) if c else "·" for c in row) + " |")

    algo_count = Counter(a for t in tasks for a in t["algos"])
    out += ["", "## Самые частые приёмы (`algos`)", "",
            "| # | Приём | Задач | Доля | Годы |", "|---|---|---|---|---|"]
    for rank, (a, c) in enumerate(algo_count.most_common(35), 1):
        label = ALGOS[a][0] if a in ALGOS else a
        link = f"[{label}](algorithms.md#alg-{a})" if a in ALGOS else label
        yrs = sorted({t["year"] for t in tasks if a in t["algos"]})
        span = f"{yrs[0]}–{yrs[-1]}" if yrs else ""
        out.append(f"| {rank} | `{a}` {link} | {c} | {100 * c / n:.0f}% | {span} |")

    ds_count = Counter(d for t in tasks for d in t["ds"])
    out += ["", "## Структуры данных (`ds`)", "", "| Структура | Задач | Доля |", "|---|---|---|"]
    for d, c in ds_count.most_common():
        out.append(f"| {DS.get(d, d)} | {c} | {100 * c / n:.0f}% |")

    in_count = Counter(t["input"] for t in tasks)
    out += ["", "## Форматы ввода (`input`)", "", "| Формат | Задач | Доля |", "|---|---|---|"]
    for i, c in in_count.most_common():
        out.append(f"| {INPUTS.get(i, i)} | {c} | {100 * c / n:.0f}% |")

    tw_count = Counter(t["twist"] for t in tasks)
    out += ["", "## Твист второй части (`twist`)", "", "| Твист | Задач | Доля |", "|---|---|---|"]
    for w, c in tw_count.most_common():
        out.append(f"| {TWIST.get(w, w)} | {c} | {100 * c / n:.0f}% |")

    out += ["", "### Твист × область", "", "| Область | " + " | ".join(TWIST[w] for w in TWIST) + " |",
            "|---|" + "---|" * len(TWIST)]
    for d, (name, _) in sorted(DOMAINS.items(), key=lambda kv: -primary[kv[0]]):
        row = [sum(1 for t in tasks if t["domain"] == d and t["twist"] == w) for w in TWIST]
        out.append(f"| {name} | " + " | ".join(str(c) if c else "·" for c in row) + " |")

    hard_all = [t["hard"] for t in tasks if t["hard"]]
    out += ["", "## Сложность", ""]
    if hard_all:
        out += [f"Средняя по каталогу: **{statistics.mean(hard_all):.2f}**.", "",
                "| Сложность | Задач |", "|---|---|"]
        for h in range(1, 6):
            out.append(f"| {h} | {hard_all.count(h)} |")
    perf = [t for t in tasks if t["perf"]]
    out += ["", "## Задачи, где автор занимался оптимизацией (`perf`)", ""]
    out.append(", ".join(f"{t['year']}/{t['day']:02d}" for t in perf) or "—")

    opt_count = Counter(t["optimal"] for t in tasks)
    out += ["", "## Насколько оптимально решает автор (`optimal`)", "",
            "| Оценка | Задач | Доля |", "|---|---|---|"]
    for o, name in OPTIMAL.items():
        out.append(f"| {name} | {opt_count[o]} | {100 * opt_count[o] / n:.0f}% |")
    if opt_count[""]:
        out.append(f"| не оценено | {opt_count['']} | {100 * opt_count[''] / n:.0f}% |")
    better = [t for t in tasks if t["better"]]
    out += ["", "### Где есть решение лучше авторского (`better`)", "",
            "| Задача | Оценка | У автора | Лучше |", "|---|---|---|---|"]
    for t in better:
        first_lang = next((l for l in LANGS if l in t["lang_paths"]), None)
        url = (
            f"{BASE}/{t['lang_paths'][first_lang][0]}"
            if first_lang
            else f"https://adventofcode.com/{t['year']}/day/{t['day']}"
        )
        link = f"[{t['year']}/{t['day']:02d}]({url}) {cell(t['title'])}"
        out.append(f"| {link} | {OPTIMAL.get(t['optimal'], '?')} | {cell(short(t['p2'] or t['p1'], 90))} | {cell(t['better'])} |")
    out.append("")
    (KB / "stats.md").write_text("\n".join(out), encoding="utf-8")


# --------------------------------------------------------------------------- tasks.csv

def write_csv(tasks: list[dict]) -> None:
    fields = ["year", "day", "title", "domain", "domain_secondary", "input", "algos", "ds", "twist",
              "complexity", "hard", "optimal", "perf", "p1", "p2", "insight", "better", "lang_diff",
              *LANGS, *(f"loc_{l}" for l in LANGS)]
    with (KB / "tasks.csv").open("w", encoding="utf-8", newline="") as fh:
        writer = csv.writer(fh)
        writer.writerow(fields)
        for t in tasks:
            row = {**t, "domain_secondary": " ".join(t["domain_secondary"]), "algos": " ".join(t["algos"]),
                   "ds": " ".join(t["ds"]), "perf": int(t["perf"])}
            for lang in LANGS:
                row[lang] = t["langs"].get(lang, "")
                row[f"loc_{lang}"] = t["loc"].get(lang, "")
            writer.writerow([row.get(f, "") for f in fields])


def merge_from(directory: Path) -> int:
    """Собирает aoc-lang/kb/tasks.json из файлов YYYY.json каталога (результаты анализа по годам)."""
    records: list[dict] = []
    for path in sorted(directory.glob("20*.json")):
        records.extend(json.loads(path.read_text(encoding="utf-8")))
    overrides = KB / "tools" / "title_overrides.json"
    if overrides.exists():
        titles = {k: v for k, v in json.loads(overrides.read_text(encoding="utf-8")).items() if not k.startswith("_")}
        for record in records:
            title = titles.get(f"{record.get('year')}/{record.get('day')}")
            if title:
                record["title"] = title
    (KB / "tasks.json").write_text(json.dumps(records, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return len(records)


def _block(lines: list[str], first: int, start: int) -> list[str]:
    """Строки от `first` (doc-комментарии, атрибуты) до конца сущности, которая начинается на строке `start`."""
    out: list[str] = []
    depth, seen_brace = 0, False
    for line in lines[first:]:
        out.append(line)
        if len(out) <= start - first:
            continue  # doc-комментарий или атрибут: скобки не считаем
        code = line.split("//")[0]
        depth += code.count("{") - code.count("}")
        seen_brace = seen_brace or "{" in code
        if depth < 0:
            raise SystemExit(f"строка {first + len(out)}: лишняя закрывающая скобка")
        if depth == 0 and (seen_brace or code.rstrip().endswith(";")):
            break
    return out


def rust_source(module: str, item: str | None) -> str:
    """Код шаблона из aoc-lang/kb/rust/src/<module>.rs: весь файл без тестов или одна сущность
    (для struct/enum — вместе с их impl-блоками)."""
    path = KB / "rust" / "src" / f"{module}.rs"
    if not path.exists():
        raise SystemExit(f"{path}: нет такого модуля шаблонов")
    lines = path.read_text(encoding="utf-8").split("\n")
    if item is None:
        text = "\n".join(lines)
        return (text[: text.index("#[cfg(test)")] if "#[cfg(test)]" in text else text).rstrip() + "\n"
    pat = re.compile(ITEM.format(name=re.escape(item)))
    start = next((i for i, line in enumerate(lines) if pat.match(line)), None)
    if start is None:
        raise SystemExit(f"{path}: не найдена сущность {item}")
    kind = pat.match(lines[start]).group(3)
    first = start
    while first > 0 and lines[first - 1].lstrip().startswith(("///", "//", "#[")):
        first -= 1
    out = _block(lines, first, start)
    if kind in ("struct", "enum"):
        impl_re = re.compile(
            rf"\s*impl(<[^>]*>)?\s+(?:[\w:<>,\s]+\s+for\s+)?{re.escape(item)}(?:<[^>]*>)?(?:\s+where\b|\s*\{{)"
        )
        i = first + len(out)
        while (j := next((k for k in range(i, len(lines)) if impl_re.match(lines[k])), None)) is not None:
            jf = j
            while jf > 0 and lines[jf - 1].lstrip().startswith(("///", "//", "#[")):
                jf -= 1
            block = _block(lines, jf, j)
            out += [""] + block
            i = jf + len(block)
    return "\n".join(out) + "\n"


# --------------------------------------------------------------------------- авто-списки

def patch_auto_blocks(path: Path, tasks: list[dict]) -> bool:
    if not path.exists():
        return False
    text = path.read_text(encoding="utf-8")

    problems = marker_errors(path, text)
    if problems:
        raise SystemExit("\n".join(problems))

    def replace(match: re.Match) -> str:
        head, kind, ident = match.group(1), match.group(2), match.group(3)
        close = "<!-- /AUTO -->"  # закрывающий маркер обязателен: без него блок больше не обновится
        if kind == "code":
            module, _, item = ident.partition("::")
            return f"{head}```rust\n{rust_source(module, item or None)}```\n{close}"
        if kind == "algos":
            hits = [t for t in tasks if ident in t["algos"]]
        elif kind == "domain":
            hits = [t for t in tasks if t["domain"] == ident]
        elif kind == "twist":
            hits = [t for t in tasks if t["twist"] == ident]
        elif kind == "input":
            hits = [t for t in tasks if t["input"] == ident]
        elif kind == "optimal":
            hits = [t for t in tasks if t["optimal"] == ident]
        elif kind == "hard":
            hits = [t for t in tasks if (t["hard"] or 0) >= int(ident)]
        else:
            return match.group(0)
        if not hits:
            return f"{head}— в изученном репозитории не встречалось.\n{close}"
        LIMIT = 15
        if kind in ("twist", "input", "optimal"):
            # для этих списков важна не сложность, а рекомендация: показываем «лучше», а не озарение
            shown = sorted(hits, key=lambda t: (-(t["hard"] or 0), t["year"], t["day"]))[:LIMIT]
            lines = [
                f"- {t['year']}/{t['day']:02d} {t['title'] or ''} ({code_cell(t)}) — {short(t['p1'] or t['p2'], 90)}"
                + (f" **Лучше:** {short(t['better'], 220)}" if t["better"] else "")
                for t in shown
            ]
        else:
            shown = sorted(hits, key=lambda t: (-(t["hard"] or 0), t["year"], t["day"]))[:LIMIT]
            lines = []
            for t in shown:
                note = short(t["insight"] or t["p2"] or t["p1"], 120)
                lines.append(f"- {t['year']}/{t['day']:02d} {t['title'] or ''} ({code_cell(t)}) — {note}")
        if len(hits) > LIMIT:
            column = {"algos": f"`algos` содержит `{ident}`", "hard": f"`hard` не меньше {ident}"}.get(
                kind, f"`{kind}` равен `{ident}`")
            lines.append(f"- …и ещё {len(hits) - LIMIT} задач — полный список в [каталоге](catalog.md) "
                         f"или в `tasks.csv` (столбец {column})")
        return head + "\n".join(lines) + "\n" + close

    new = AUTO.sub(replace, text)

    # защита от битых маркеров: HTML-комментарий, который не является корректным открывающим
    # или закрывающим маркером (упоминание слова AUTO в прозе — не ошибка)
    def broken(line: str) -> bool:
        stripped = line.strip()
        if AUTO_LINE.fullmatch(stripped) or stripped == CLOSE:
            return False
        return "<!--" in stripped or "-->" in stripped

    leftovers = [line for line in new.split("\n") if broken(line)]
    if leftovers:
        raise SystemExit(f"{path.name}: битые маркеры AUTO:\n  " + "\n  ".join(leftovers))
    if new != text:
        path.write_text(new, encoding="utf-8")
    return True


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--fix", action="store_true", help="записать нормализованный tasks.json обратно")
    ap.add_argument("--repo", default="/tmp/aoc-happycoder74/repo", help="локальный клон для проверки путей (пустая строка — не проверять)")
    ap.add_argument("--merge-from", help="каталог с YYYY.json: собрать из них tasks.json перед сборкой")
    args = ap.parse_args()
    repo = Path(args.repo) if args.repo and Path(args.repo).is_dir() else None

    if args.merge_from:
        print(f"слито записей: {merge_from(Path(args.merge_from))}")
    errors: list[str] = []
    tasks = load_tasks(args.fix, errors, repo)
    write_taxonomy(tasks)
    write_catalog(tasks)
    write_stats(tasks)
    write_csv(tasks)
    for name in ("algorithms.md", "selector.md", "patterns.md", "author.md", "lang-brief.md", "README.md"):
        patch_auto_blocks(KB / name, tasks)

    print(f"задач: {len(tasks)}, годы: {min(t['year'] for t in tasks)}–{max(t['year'] for t in tasks)}")
    for e in errors:
        print("ОШИБКА:", e, file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
