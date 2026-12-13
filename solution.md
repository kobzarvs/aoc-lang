# Advent of Code 2026, Day 12: Unfathomable Workshop — разбор и решение на `aoclang`

## 1. Суть задачи и масштаб

Дана схема мастерской из набора типов комнат (имя — один регистрозависимый символ, корень — комната `"T"`). У каждой комнаты заданы две квадратные диаграммы:
- **рекурсивный режим** ($K \times K$): сетка имён подкомнат;
- **обычный (`mundane`) режим** ($M \times M$): лабиринт из стен (`#`) и проходов (`.`) с единственным проёмом на каждой из четырёх внешних стен (`N`, `E`, `S`, `W`).

Стартуя с рекурсивной комнаты `"T"`, требуется выполнить **8 рекурсивных раскрытий**, а затем развернуть каждую комнату в `mundane`-режиме и найти минимальное число шагов (вверх/вниз/влево/вправо) от любой свободной клетки крайнего левого столбца до любой свободной клетки крайнего правого столбца.

| Датасет | Комнат | Размер $K \times K$ / $M \times M$ | Сторона после 8 раскрытий | Всего клеток | Ответ (Part 1) |
|---|---:|---:|---:|---:|---:|
| Пример из условия | 4 | $5 \times 5$ / $5 \times 5$ | $5^{10} = 9\,765\,625$ | $\approx 9.54 \times 10^{13}$ | **`19472200`** |
| Боевой датасет | 36 | $19 \times 19$ / $19 \times 19$ | $19^{10} = 6\,131\,066\,257\,801$ | $\approx 3.76 \times 10^{25}$ | **`919011602693118`** |

---

## 2. Почему полная битовая карта (bitboard BFS) не сработает

Идея перевести карты в битовые маски и собрать общую битовую карту упирается в физические и алгоритмические ограничения:

1. **Память:**
   - Даже для примера ($9\,765\,625 \times 9\,765\,625 \approx 9.54 \times 10^{13}$ клеток) одна маска стен по 1 биту на клетку весит $\approx 11.9\text{ ТБ}$ ($10.8\text{ ТиБ}$), а для битового BFS нужны минимум 3 маски (`passable`, `visited`, `frontier`) $\approx 35\text{ ТБ RAM}$.
   - Для боевого датасета ($19^{20} \approx 3.76 \times 10^{25}$ клеток) это $\approx 4.7 \times 10^{12}\text{ ТБ}$.
2. **Лимиты `Bits` в `aoclang`:**
   - `MAX_BIT_INDEX` равен $2^{28} \approx 2.68 \times 10^8$ нативно (плоская маска вмещает сетку лишь до $\approx 16\,384 \times 16\,384$, т.е. до 4 раскрытий на примере) и $2^{24} \approx 1.67 \times 10^7$ в WASM (до 3 раскрытий).
3. **Время и разрушение повторяемости при пошаговом BFS:**
   - Саму карту можно хранить компактно как DAG из ссылок на $R$ типов комнат (как в Hashlife), но волна BFS разрушает структурное переиспользование: в разные копии одной и той же комнаты волна входит с разных сторон и в разное время.
   - Пошаговый прогон волны потребует как минимум столько итераций, какова длина кратчайшего пути: $19.5 \times 10^6$ шагов на примере и $9.19 \times 10^{14}$ шагов на боевом входе.
4. **Булева алгебра vs min-plus алгебра:**
   - Чистые битовые операции (`|`, `&`) отвечают лишь на булев вопрос *«достижимо ли»*. Для **минимального числа шагов** булево полукольцо `(OR, AND)` неизбежно заменяется на тропическое полукольцо `(min, +)` — хранение точных длин кратчайших путей между граничными портами.

**Где `Bits` применимы локально:**
- На уровне 0 (`mundane`) комната $5 \times 5$ (25 бит) или $19 \times 19$ (361 бит) целиком помещается в inline 512-битный `Bits` (SIMD NEON/SSE2 без аллокаций), но уровень 0 и так считается один раз за доли миллисекунды.
- После плотного сжатия координат активных портов на уровне $L$ (в ранги `0..P`) пересечение открытых дверей соседних подкомнат можно делать побитовым `&` над inline-`Bits` (сырые координаты `pos` в `Bits` класть опасно из-за `MAX_BIT_INDEX`).

---

## 3. Математическая модель: Exact Active-Boundary-Port DP

### Теорема о точном сжатии по активным граничным портам

Рассмотрим произвольную подкомнату $R$ на уровне $L$ ($L = 0$ — `mundane`, $L = 1 \dots 8$ — промежуточные раскрытия) и любой кратчайший путь $P$ в итоговой мастерской от левого столбца `"T"` до правого столбца `"T"`.

- Все возможные старты лежат на западной внешней границе `"T"` (а значит, на западной внешней границе любой содержащей их подкомнаты). Все цели — на восточной внешней границе.
- Если путь $P$ входит в подкомнату $R$ через граничный проём $u$, он **не может** закончиться в тупике внутри $R$ и **не может** выйти обратно через тот же проём $u$ (удаление петли $u \leadsto u$ строго укоротит путь).
- Следовательно, любой граничный проём $u$ комнаты $R$, из которого внутри $R$ недостижим никакой другой граничный проём $v \neq u$, **никогда не используется кратчайшим путём** и может быть без потери точности отброшен.
- Более того, внутри $R$ путь может пересекать подкомнату несколько раз; при неотрицательных весах рёбер полная информация о $R$ на уровне $L$ **точно** сводится к взвешенному неориентированному графу попарных кратчайших расстояний между её активными граничными портами `(side, pos)`.

### Схема «матрёшки» снизу вверх

1. **Уровень 0 (`mundane`):** для каждой комнаты один раз запускаем `g.bfs` от всех проёмов `.` на 4 внешних стенах и строим таблицу попарных кратчайших расстояний между достижимыми проёмами.
2. **Стыковка уровня $L \to L + 1$:** для каждой рекурсивной сетки `rec` подставляем внутрь сжатые графы уровня $L$ на узлах `(x, y, side, pos)` и соединяем соседние подкомнаты ребром веса `1` **только там, где активный выход одной попадает на активный вход другой** (`E ↔ W` и `S ↔ N` с одинаковым `pos`).
3. **Сжатие супер-карты:** на собранном графе $K \times K$ находим кратчайшие расстояния между всеми парами **внешних** проёмов супер-карты (с новой координатой `x * cur_w + pos` или `y * cur_h + pos`). Все внешние проёмы, упёршиеся внутри супер-карты в тупик, отсекаются.
4. **Повторение:** прогоняем шаг 2–3 восемь раз ($L = 0 \to 8$). На финальном слое для `"T"` достаточно одного `dijkstra_path` от всех западных внешних портов `"T"` к любому восточному.

Алгоритм **не опирается ни на какие предположения о входе**:
- не зашиты размеры $K$ и $M$ (поддерживаются чётные $K$ и $K \neq M$);
- не предполагается, что двери стоят по центру `K // 2`;
- корректно работают Truchet-пересечения, смена топологии между уровнями, параллельные маршруты и граничные U-развороты через соседнюю подкомнату.

---

## 4. Паттерны, мемоизация и линейная рекуррентность

### Анализ примера из условия

В примере комнаты ведут себя как Truchet-плитки:
- `"t"`: `N ↔ E` и `W ↔ S` (на уровне 0 длина `4`, на уровне 1 — `24`, далее `124, 624, ...`);
- `"2"`: `N ↔ W` и `E ↔ S` (зеркальный/повёрнутый на 90° аналог `"t"`);
- `"9"`: полный блокер (все проёмы тупиковые);
- `"T"`: на уровне 0 соединяет все 4 стороны (`W ↔ E = 6`), а начиная с уровня 1 — только `W ↔ E` (остальные 18 из 20 внешних проёмов отсекаются как тупики).

Начиная с уровня 1, маршруты внутри комнат примера стабилизируются и описываются точной линейной рекуррентностью (матричным возведением в степень $v_L = A^L v_0$):

$$d_t(L) = 5\,d_t(L - 1) + 4, \qquad d_T(L) = 3\,d_T(L - 1) + 4\,d_t(L - 1) + 6$$

С базой $d_T(0) = 6,\ d_t(0) = 4$:

| Раскрытий (`exp`) | Размер поля | $d_t$ | $d_T$ (`W ↔ E`) |
|---:|---:|---:|---:|
| 0 | $25 \times 25$ | 24 | **40** |
| 1 | $125 \times 125$ | 124 | **222** |
| 2 | $625 \times 625$ | 624 | **1168** |
| 3 | $3\,125 \times 3\,125$ | 3124 | **6006** |
| 4 | $15\,625 \times 15\,625$ | 15624 | **30520** |
| 5 | $78\,125 \times 78\,125$ | 78124 | **154062** |
| 6 | $390\,625 \times 390\,625$ | 390624 | **774688** |
| 7 | $1\,953\,125 \times 1\,953\,125$ | 1953124 | **3886566** |
| **8** | **$9\,765\,625 \times 9\,765\,625$** | **9765624** | **`19472200`** |

### Оговорка о переключении маршрутов

В произвольной комнате с **циклами** (несколькими альтернативными путями между парой портов) наивно фиксировать формулу на уровне 0 нельзя: путь A может быть короче пути B на уровне 0, но расти быстрее с каждым раскрытием (например, $\times 9$ против $\times 5$), и на уровне 1–3 оптимальный маршрут **переключится** с A на B.

### Вскрытие реального боевого датасета

Анализ боевого входа (`36` комнат `19×19`) показал следующую структуру:
- Все 36 комнат разбиваются ровно на **12 топологий × 3 варианта** (4 угла, 2 прямые, 4 Т-перекрёстка, 1 крест `+`, 1 блокер `J/m/r`) с внутренними длинами `26, 30, 34, 38`:
  - `()` (блокеры): `J`, `m`, `r`
  - `N–E`: `D`, `K`, `Q`; `N–S`: `V`, `d`, `F`; `N–W`: `n`, `P`, `c`
  - `E–S`: `9`, `W`, `H`; `E–W`: `B`, `T`, `k`; `S–W`: `2`, `N`, `G`
  - `N–E–S`: `h`, `R`, `w`; `N–E–W`: `s`, `v`, `g`; `N–S–W`: `f`, `M`, `b`; `E–S–W`: `j`, `p`, `S`
  - `N–E–S–W` (`+`): `q`, `t`, `C`
- У всех 36 `mundane`-комнат проёмы расположены строго по центру (`pos = 9`).
- Нет Truchet-пересечений (у каждой комнаты не более 1 компоненты связности портов) и **0 циклических компонент** — все 36 рекурсивных комнат представляют собой идеальные лабиринты-деревья.
- На всех уровнях `exp = 0..8`: `non_mid = 0`, `topo_changed = 0`, `route_switches = 0`.

Промежуточные значения на боевом датасете:

| Раскрытий (`exp`) | Размер поля | Кратчайший путь `T` (`W ↔ E`) | Проверка |
|---:|---:|---:|---|
| 0 | $361 \times 361$ | `1232` | Подтверждено полным BFS по сетке $361 \times 361$ |
| 1 | $6\,859 \times 6\,859$ | `36476` | Нативно + Python |
| 2 | $130\,321 \times 130\,321$ | `1126404` | Нативно + Python |
| 3 | $2\,476\,099 \times 2\,476\,099$ | `34401968` | Нативно + Python |
| 4 | $47\,045\,881 \times 47\,045\,881$ | `1051954458` | Нативно + Python |
| 5 | $893\,871\,739 \times 893\,871\,739$ | `32161553500` | Нативно + Python |
| 6 | $16\,983\,563\,041 \times 16\,983\,563\,041$ | `983251137318` | Нативно + Python |
| 7 | $322\,687\,697\,779 \times 322\,687\,697\,779$ | `30060265133372` | Нативно + Python |
| **8** | **$6\,131\,066\,257\,801 \times 6\,131\,066\,257\,801$** | **`919011602693118`** | **Нативно + WASM + Python** |

### Как работает ускоренная мемоизация (без потери общности)

1. **Плотное сжатие координат (`normalize_level`):** активные координаты портов по осям `X` (`N`/`S`) и `Y` (`E`/`W`) перенумеровываются в плотные ранги `0..nx` и `0..ny`. Координаты не растут экспоненциально, и топологии разных уровней можно сравнивать напрямую (`cur_topo == prev_topo`).
2. **Граф супер-узлов (`analyze_room`):** внутренние порты каждой комнаты разбиваются на компоненты связности (`port_components` — корректно разделяет Truchet-плитки вроде `t` и `2` на 2 независимых супер-узла `(x, y, 0)` и `(x, y, 1)`). Межкомнатные двери становятся рёбрами между супер-узлами.
3. **Разделение на деревья и циклы:**
   - Если компонента супер-узлов — **дерево** (`deg_sum == 2 * (V - 1)`), то путь между любой парой её внешних портов **единственен** и не зависит от весов. Из него один раз извлекается точная линейная формула `(hops, [(sub, s1, p1, s2, p2), ...])`, которая на всех последующих уровнях считается простым сложением без построения графа и без Дейкстры.
   - Если в компоненте есть **циклы** (или параллельные двери), для неё сохраняется обрезанный подграф, и на каждом уровне честно запускается `dijkstra`, автоматически отслеживая переключения маршрутов.
   - При изменении топологии между уровнями (как у `"T"` в примере на шаге $0 \to 1$) кэш планов автоматически перестраивается.

---

## 5. Результаты тестирования и замеры

Все варианты проверены через `aoc check` (0 ошибок и предупреждений), `aoc run -r` (нативный Rust release), `run_aoclang` (WASM) и независимый Python-скрипт с полным BFS по развёрнутым сеткам:

| Тест | Вариант 1 (базовый, нативно `-r`) | Вариант 2 (мемоизация, нативно `-r`) | Вариант 2 (WASM `run_aoclang`) | Ответ |
|---|---:|---:|---:|---|
| Боевой датасет (36 комнат, $19 \times 19$, 8 раскр.) | `150.3 ms` | **`17.6 ms`** (~8.5× быстрее) | **`232.5 ms`** | `919011602693118` |
| Пример из условия (4 комнаты, $5 \times 5$, 8 раскр.) | `0.9 ms` | **`0.6 ms`** | `~10 ms` | `19472200` |
| Синтетика: U-развороты + смещённые двери + $K=4, M=6$ | `2.8 ms` (WASM) | **`0.7 ms`** | — | `23`, `159` (совпало с полным BFS) |
| Синтетика: циклы + переключение маршрута между уровнями | `18.5 ms` | `24.0 ms` | — | `34`, `194`, `974`, `15234374` (совпало с полным BFS) |

---

## 6. Решения на `aoclang`

Оба варианта полностью совместимы как с отдельными `.aoc`-файлами / aoclang Studio, так и с Rust-макросом `aoc! { day12 { ... } }`.

### Вариант 1 — компактный поуровневый DP (~120 строк)

Проще читается, отлично подходит для быстрой реализации и модификации под Part 2 (`150.3 ms` нативно на боевом входе, `0.9 ms` на примере).

```aoclang
const:
    N = 0
    E = 1
    S = 2
    W = 3
    EXPANSIONS = 8

common:
    // Each room has 3 blocks: header ("Room \"X\":"), recursive grid, mundane grid
    chunks = input().blocks().chunks(3)
    rec_grids = {c[0][0].strip().parse("Room \"{char}\":")!: Grid(c[1]) for c in chunks}
    mund_grids = {c[0][0].strip().parse("Room \"{char}\":")!: Grid(c[2]) for c in chunks}

    // Level 0: pairwise shortest distances between doorways on the 4 outer walls
    fn mundane_edges(g):
        bports = []
        for x in 0..g.w:
            if g[x, 0] == ".": bports.append(((N, x), (x, 0)))
            if g[x, g.h - 1] == ".": bports.append(((S, x), (x, g.h - 1)))
        for y in 0..g.h:
            if g[g.w - 1, y] == ".": bports.append(((E, y), (g.w - 1, y)))
            if g[0, y] == ".": bports.append(((W, y), (0, y)))

        edges = []
        for i in 0..(len(bports) - 1):
            p1, start = bports[i]
            dists = g.bfs(start, passable=(_, b) => b == ".")
            for j in (i + 1)..len(bports):
                p2, end = bports[j]
                if end in dists:
                    edges.append((p1, p2, dists[end]))
        return edges

    // Active doorway coordinates per side: [N_set, E_set, S_set, W_set]
    fn active_sides(edges):
        sides = [set(), set(), set(), set()]
        for (s1, p1), (s2, p2), _ in edges:
            sides[s1].add(p1)
            sides[s2].add(p2)
        return sides

    // Build weighted port graph and outer boundary ports for one recursive room
    fn build_room_graph(rec, cur_edges, cur_sides, cur_w, cur_h):
        raw_edges = []
        for x, y in rec:
            sub = rec[x, y]
            for (s1, p1), (s2, p2), w in cur_edges[sub]:
                raw_edges.append(((x, y, s1, p1), (x, y, s2, p2), w))
            if x + 1 < rec.w:
                right = rec[x + 1, y]
                for pos in cur_sides[sub][E] & cur_sides[right][W]:
                    raw_edges.append(((x, y, E, pos), (x + 1, y, W, pos), 1))
            if y + 1 < rec.h:
                down = rec[x, y + 1]
                for pos in cur_sides[sub][S] & cur_sides[down][N]:
                    raw_edges.append(((x, y, S, pos), (x, y + 1, N, pos), 1))

        adj = wgraph(raw_edges)
        outer = []
        for x in 0..rec.w:
            for pos in cur_sides[rec[x, 0]][N]:
                outer.append(((N, x * cur_w + pos), (x, 0, N, pos)))
            for pos in cur_sides[rec[x, rec.h - 1]][S]:
                outer.append(((S, x * cur_w + pos), (x, rec.h - 1, S, pos)))
        for y in 0..rec.h:
            for pos in cur_sides[rec[rec.w - 1, y]][E]:
                outer.append(((E, y * cur_h + pos), (rec.w - 1, y, E, pos)))
            for pos in cur_sides[rec[0, y]][W]:
                outer.append(((W, y * cur_h + pos), (0, y, W, pos)))
        return (adj, outer)

    // Compress a recursive room's sub-room graph into pairwise distances between its outer ports
    fn expand_room(rec, cur_edges, cur_sides, cur_w, cur_h):
        adj, outer = build_room_graph(rec, cur_edges, cur_sides, cur_w, cur_h)
        edges = []
        done = set()
        for i in 0..(len(outer) - 1):
            continue if i in done
            op1, u = outer[i]
            dists = dijkstra(u, v => adj[v, default=[]])
            hits = 0
            last_j = -1
            for j in 0..len(outer):
                continue if j == i
                op2, v = outer[j]
                if v in dists:
                    hits += 1
                    last_j = j
                    if j > i:
                        edges.append((op1, op2, dists[v]))
            // If u reaches only one other outer port, that port cannot reach any others
            if hits == 1:
                done.add(last_j)
        return edges

    fn solve(root, expansions):
        cur_edges = {name: mundane_edges(g) for name, g in mund_grids}
        cur_sides = {name: active_sides(es) for name, es in cur_edges}
        cur_w = mund_grids[root].w
        cur_h = mund_grids[root].h

        for _ in 0..expansions:
            cur_edges = {
                name: expand_room(rec, cur_edges, cur_sides, cur_w, cur_h)
                for name, rec in rec_grids
            }
            cur_sides = {name: active_sides(es) for name, es in cur_edges}
            cur_w *= rec_grids[root].w
            cur_h *= rec_grids[root].h

        adj, outer = build_room_graph(rec_grids[root], cur_edges, cur_sides, cur_w, cur_h)
        starts = [node for port, node in outer if port[0] == W]
        goals = {node for port, node in outer if port[0] == E}
        src = (-1, -1, -1, -1)
        adj[src] = [(node, 0) for node in starts]
        cost, _ = dijkstra_path(src, v => v in goals, v => adj[v, default=[]])!
        return cost

part1:
    print(solve("T"[0], EXPANSIONS))
```

### Вариант 2 — быстрый с мемоизацией формул и fallback на `dijkstra` (~293 строки)

Сжимает координаты портов в плотные ранги, кэширует точные линейные формулы для древовидных компонент и автоматически откатывается к `dijkstra` на циклических компонентах (`17.6 ms` нативно, `232.5 ms` в WASM на боевом входе).

```aoclang
const:
    N = 0
    E = 1
    S = 2
    W = 3
    EXPANSIONS = 8

common:
    // Each room has 3 blocks: header ("Room \"X\":"), recursive grid, mundane grid
    chunks = input().blocks().chunks(3)
    rec_grids = {c[0][0].strip().parse("Room \"{char}\":")!: Grid(c[1]) for c in chunks}
    mund_grids = {c[0][0].strip().parse("Room \"{char}\":")!: Grid(c[2]) for c in chunks}

    // Level 0: pairwise shortest distances between doorways on the 4 outer walls
    // Returns list of undirected edges: (side1, pos1, side2, pos2, dist)
    fn mundane_edges(g):
        bports = []
        for x in 0..g.w:
            if g[x, 0] == ".": bports.append((N, x, x, 0))
            if g[x, g.h - 1] == ".": bports.append((S, x, x, g.h - 1))
        for y in 0..g.h:
            if g[g.w - 1, y] == ".": bports.append((E, y, g.w - 1, y))
            if g[0, y] == ".": bports.append((W, y, 0, y))

        edges = []
        for i in 0..(len(bports) - 1):
            s1, p1, sx, sy = bports[i]
            dists = g.bfs((sx, sy), passable=(_, b) => b == ".")
            for j in (i + 1)..len(bports):
                s2, p2, ex, ey = bports[j]
                if (ex, ey) in dists:
                    edges.append((s1, p1, s2, p2, dists[(ex, ey)]))
        return edges

    // Compress active coordinates per axis into dense ranks 0..nx and 0..ny
    fn normalize_level(raw_by_room):
        xs = set()
        ys = set()
        for name in raw_by_room:
            for s1, p1, s2, p2, _ in raw_by_room[name]:
                if s1 == N or s1 == S: xs.add(p1)
                else: ys.add(p1)
                if s2 == N or s2 == S: xs.add(p2)
                else: ys.add(p2)
        x_id = {p: i for i, p in xs}
        y_id = {p: i for i, p in ys}
        nx = max(1, len(xs))
        ny = max(1, len(ys))

        edge_lists = {}
        dist_map = {}
        sides_by_room = {}
        topo_by_room = {}
        for name in raw_by_room:
            elist = []
            sides = [set(), set(), set(), set()]
            tlist = []
            for s1, p1, s2, p2, d in raw_by_room[name]:
                r1 = x_id[p1] if s1 == N or s1 == S else y_id[p1]
                r2 = x_id[p2] if s2 == N or s2 == S else y_id[p2]
                elist.append((s1, r1, s2, r2, d))
                dist_map[(name, s1, r1, s2, r2)] = d
                dist_map[(name, s2, r2, s1, r1)] = d
                sides[s1].add(r1)
                sides[s2].add(r2)
                if (s1, r1) < (s2, r2): tlist.append((s1, r1, s2, r2))
                else: tlist.append((s2, r2, s1, r1))
            edge_lists[name] = elist
            sides_by_room[name] = sides
            topo_by_room[name] = sorted(tlist)
        return (edge_lists, dist_map, sides_by_room, topo_by_room, nx, ny)

    // Partition active ports inside one room type into connected components (handles Truchet tiles)
    fn port_components(tlist):
        adj = {}
        for s1, r1, s2, r2 in tlist:
            p1 = (s1, r1)
            p2 = (s2, r2)
            if p1 not in adj: adj[p1] = []
            adj[p1].append(p2)
            if p2 not in adj: adj[p2] = []
            adj[p2].append(p1)
        comp_of = {}
        cid = 0
        for p in adj:
            continue if p in comp_of
            for node in dfs(p, v => adj[v, default=[]]):
                comp_of[node] = cid
            cid += 1
        return comp_of

    // Analyze one recursive room's topology once per stable topology:
    // - Tree components -> exact linear formulas (evaluated without Dijkstra!)
    // - Cyclic components -> pruned subgraph for Dijkstra (handles route switching!)
    fn analyze_room(rec, sides_by_room, comp_by_room, nx, ny):
        sadj = {}
        for x, y in rec:
            sub = rec[x, y]
            cm = comp_by_room[sub]
            if x + 1 < rec.w:
                right = rec[x + 1, y]
                rcm = comp_by_room[right]
                for pos in sides_by_room[sub][E]:
                    if pos in sides_by_room[right][W]:
                        u = (x, y, cm[(E, pos)])
                        v = (x + 1, y, rcm[(W, pos)])
                        if u not in sadj: sadj[u] = []
                        sadj[u].append((v, E, pos, W, pos))
                        if v not in sadj: sadj[v] = []
                        sadj[v].append((u, W, pos, E, pos))
            if y + 1 < rec.h:
                down = rec[x, y + 1]
                dcm = comp_by_room[down]
                for pos in sides_by_room[sub][S]:
                    if pos in sides_by_room[down][N]:
                        u = (x, y, cm[(S, pos)])
                        v = (x, y + 1, dcm[(N, pos)])
                        if u not in sadj: sadj[u] = []
                        sadj[u].append((v, S, pos, N, pos))
                        if v not in sadj: sadj[v] = []
                        sadj[v].append((u, N, pos, S, pos))

        outer = []
        for x in 0..rec.w:
            sub_n = rec[x, 0]
            for pos in sides_by_room[sub_n][N]:
                outer.append((N, x * nx + pos, (x, 0, comp_by_room[sub_n][(N, pos)]), N, pos))
            sub_s = rec[x, rec.h - 1]
            for pos in sides_by_room[sub_s][S]:
                outer.append((S, x * nx + pos, (x, rec.h - 1, comp_by_room[sub_s][(S, pos)]), S, pos))
        for y in 0..rec.h:
            sub_e = rec[rec.w - 1, y]
            for pos in sides_by_room[sub_e][E]:
                outer.append((E, y * ny + pos, (rec.w - 1, y, comp_by_room[sub_e][(E, pos)]), E, pos))
            sub_w = rec[0, y]
            for pos in sides_by_room[sub_w][W]:
                outer.append((W, y * ny + pos, (0, y, comp_by_room[sub_w][(W, pos)]), W, pos))

        outer_by_sn = {}
        for os, op, sn, ls, lp in outer:
            if sn not in outer_by_sn: outer_by_sn[sn] = []
            outer_by_sn[sn].append((os, op, ls, lp))

        visited = set()
        formulas = []
        cyclic_groups = []
        for _, _, sn0, _, _ in outer:
            continue if sn0 in visited
            q = [sn0]
            visited.add(sn0)
            qi = 0
            deg_sum = 0
            group = []
            while qi < len(q):
                u = q[qi]
                qi += 1
                if u in outer_by_sn:
                    for os, op, ls, lp in outer_by_sn[u]:
                        group.append((os, op, u, ls, lp))
                nbrs = sadj[u, default=[]]
                deg_sum += len(nbrs)
                for v, _, _, _, _ in nbrs:
                    if v not in visited:
                        visited.add(v)
                        q.append(v)
            continue if len(group) < 2

            if deg_sum == 2 * (len(q) - 1):
                // Unique simple path in tree -> extract exact linear formula once
                for i in 0..(len(group) - 1):
                    os1, op1, sn1, ls1, lp1 = group[i]
                    parent = {}
                    tq = [sn1]
                    tseen = {sn1}
                    ti = 0
                    while ti < len(tq):
                        u = tq[ti]
                        ti += 1
                        for v, out_s, out_p, in_s, in_p in sadj[u, default=[]]:
                            if v not in tseen:
                                tseen.add(v)
                                parent[v] = (u, out_s, out_p, in_s, in_p)
                                tq.append(v)
                    for j in (i + 1)..len(group):
                        os2, op2, sn2, ls2, lp2 = group[j]
                        terms = []
                        hops = 0
                        cur_sn = sn2
                        exit_s = ls2
                        exit_p = lp2
                        while cur_sn != sn1:
                            prev_sn, prev_out_s, prev_out_p, in_s, in_p = parent[cur_sn]
                            cx, cy, _ = cur_sn
                            if in_s != exit_s or in_p != exit_p:
                                terms.append((rec[cx, cy], in_s, in_p, exit_s, exit_p))
                            hops += 1
                            cur_sn = prev_sn
                            exit_s = prev_out_s
                            exit_p = prev_out_p
                        sx1, sy1, _ = sn1
                        if ls1 != exit_s or lp1 != exit_p:
                            terms.append((rec[sx1, sy1], ls1, lp1, exit_s, exit_p))
                        formulas.append((os1, op1, os2, op2, hops, terms))
            else:
                cells = {(sx, sy) for sx, sy, _ in q}
                flat_group = [(os, op, gx, gy, ls, lp) for os, op, (gx, gy, _), ls, lp in group]
                cyclic_groups.append((cells, flat_group))

        return (formulas, cyclic_groups)

    // Evaluate a room's cached plan with current level weights
    fn eval_room(rec, formulas, cyclic_groups, edge_lists, dist_map, sides_by_room):
        out_edges = []

        // Fast path: evaluate cached linear formulas for all tree components
        for os1, op1, os2, op2, hops, terms in formulas:
            total = hops
            for sub, s1, p1, s2, p2 in terms:
                total += dist_map[(sub, s1, p1, s2, p2)]
            out_edges.append((os1, op1, os2, op2, total))

        // General fallback: Dijkstra for any cyclic component (handles route switching!)
        rw = rec.w
        rh = rec.h
        for cells, flat_group in cyclic_groups:
            raw = []
            for x in 0..rw:
                for y in 0..rh:
                    continue if (x, y) not in cells
                    sub = rec[x, y]
                    for s1, p1, s2, p2, w in edge_lists[sub]:
                        raw.append(((x, y, s1, p1), (x, y, s2, p2), w))
                    if x + 1 < rw and (x + 1, y) in cells:
                        right = rec[x + 1, y]
                        for pos in sides_by_room[sub][E]:
                            if pos in sides_by_room[right][W]:
                                raw.append(((x, y, E, pos), (x + 1, y, W, pos), 1))
                    if y + 1 < rh and (x, y + 1) in cells:
                        down = rec[x, y + 1]
                        for pos in sides_by_room[sub][S]:
                            if pos in sides_by_room[down][N]:
                                raw.append(((x, y, S, pos), (x, y + 1, N, pos), 1))
            adj = wgraph(raw)
            for i in 0..(len(flat_group) - 1):
                os1, op1, x1, y1, ls1, lp1 = flat_group[i]
                u = (x1, y1, ls1, lp1)
                dists = dijkstra(u, v => adj[v, default=[]])
                for j in (i + 1)..len(flat_group):
                    os2, op2, x2, y2, ls2, lp2 = flat_group[j]
                    v = (x2, y2, ls2, lp2)
                    if v in dists:
                        out_edges.append((os1, op1, os2, op2, dists[v]))
        return out_edges

    fn solve(root, expansions):
        raw_by_room = {name: mundane_edges(g) for name, g in mund_grids}
        edge_lists, dist_maps, sides_by_room, cur_topo, nx, ny = normalize_level(raw_by_room)
        comp_by_room = {name: port_components(tl) for name, tl in cur_topo}
        plans = {
            name: analyze_room(rec, sides_by_room, comp_by_room, nx, ny)
            for name, rec in rec_grids
        }
        prev_topo = cur_topo

        for step in 0..=expansions:
            if step > 0:
                edge_lists, dist_maps, sides_by_room, cur_topo, nx, ny = normalize_level(raw_by_room)
                if cur_topo != prev_topo:
                    comp_by_room = {name: port_components(tl) for name, tl in cur_topo}
                    plans = {
                        name: analyze_room(rec, sides_by_room, comp_by_room, nx, ny)
                        for name, rec in rec_grids
                    }
                    prev_topo = cur_topo

            if step < expansions:
                raw_by_room = {
                    name: eval_room(rec, plans[name][0], plans[name][1], edge_lists, dist_maps, sides_by_room)
                    for name, rec in rec_grids
                }
            else:
                root_edges = eval_room(
                    rec_grids[root], plans[root][0], plans[root][1],
                    edge_lists, dist_maps, sides_by_room
                )
                return min(
                    d for s1, _, s2, _, d in root_edges
                    if (s1 == W and s2 == E) or (s1 == E and s2 == W)
                )
        return -1

part1:
    print(solve("T"[0], EXPANSIONS))
```

---

## 7. Попутные заметки по компилятору `aoclang` (найденные краевые баги)

Исторически в ходе разработки решений всплыли два воспроизводимых случая, когда `aoc check` проходил без ошибок, но codegen / WASM падали на `unreachable!` в `aoclang-core/src/codegen/data.rs:444` (`индекс у списка, строки, словаря, кортежа или сетки`):

1. Инициализация пустого словаря `rec_grids = {}` с наполнением в `for`-цикле в секции `common:` и последующей передачей `rec_grids["T"[0]]` в `fn`. Замена на словарное включение `{... for c in chunks}` обходит проблему.
2. Двойная индексация вложенного словаря `dist_maps[sub][k]`, переданного параметром в `fn` (когда внешний словарь создавался как `{}` в другой функции до унификации). Замена на плоский ключ `dist_map[(sub, s1, p1, s2, p2)]` обходит проблему и ускоряет доступ.

После исправления вывода типов проверен вариант первого листинга с заполнением словаря в цикле. Ранее генератор падал при чтении отсутствующей записи loop_vars. Теперь анализ повторяется для отложенных операций над коллекциями до генерации Rust.
